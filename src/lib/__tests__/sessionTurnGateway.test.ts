/**
 * Pruebas del cliente fino del gateway de turnos (T0.I3.2-D).
 *
 * Alcance DECLARADO: este módulo prueba al cliente TS como SERIALIZADOR y
 * VALIDADOR del contrato del backend (forma de los parámetros, guardas de
 * las respuestas, traducción de rechazos). Las GARANTÍAS de dominio (autoridad,
 * admisión, correlación, terminal, reconciliación, exclusión) NO se prueban
 * aquí: viven en Rust y se demuestran en `session_gateway/tests.rs` (SQLite
 * real) y en la suite de integración vertical
 * `sessionTurnGateway.integration.test.ts` (TS → Rust → SQLite reales).
 *
 * Antes de I3.2-D este archivo probaba una implementación paralela del
 * dominio en TypeScript (espejo del gateway backend); esa duplicación
 * arquitectónica fue eliminada: las garantías las fija una sola fuente.
 */

import { describe, expect, it } from "vitest";

import {
  SessionTurnGateway,
  SessionTurnGatewayError,
  type BeginTurnInput,
  type ConfirmTerminalWriteInput,
  type ReconcileInterruptedTurnInput,
  type SessionGatewayTransport,
} from "../sessionTurnGateway";
import type { MessageRecordDto } from "../storage";

/* ─────────────── Doble de transporte (guionizado) ─────────────── */

interface FakeBehavior {
  result?: unknown;
  rejection?: unknown;
}

class FakeTransport implements SessionGatewayTransport {
  readonly calls: Array<{ op: string; params: unknown }> = [];
  private readonly behaviors = new Map<string, FakeBehavior>();

  guionizar(op: string, behavior: FakeBehavior): void {
    this.behaviors.set(op, behavior);
  }

  async invoke(op: string, params: unknown): Promise<unknown> {
    this.calls.push({ op, params });
    const behavior = this.behaviors.get(op);
    if (behavior === undefined) {
      throw new Error(`comportamiento no guionizado para «${op}»`);
    }
    if ("rejection" in behavior && behavior.rejection !== undefined) {
      throw behavior.rejection;
    }
    return behavior.result;
  }

  lastParams(op: string): Record<string, unknown> {
    const call = [...this.calls].reverse().find((c) => c.op === op);
    expect(call, `la operación «${op}» fue invocada`).toBeDefined();
    return call!.params as Record<string, unknown>;
  }
}

const SESSION = "sesion-de-prueba";

function recordFixture(overrides?: Partial<MessageRecordDto>): MessageRecordDto {
  return {
    id: "msg-a1",
    conversationId: "conv-1",
    seq: 2,
    role: "assistant",
    content: "contenido",
    reasoningContent: null,
    status: "completed",
    requestId: "inf-1",
    profileId: null,
    modelId: null,
    finishReason: "stop",
    error: null,
    usage: null,
    timings: null,
    createdAtMs: 1000,
    ...overrides,
  };
}

function beginTurnFixture(): BeginTurnInput {
  return {
    engineId: "eng-1",
    generation: 2,
    conversationId: "conv-1",
    userMessage: {
      id: "msg-u1",
      role: "user",
      content: "hola",
      reasoningContent: null,
      status: null,
      requestId: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1000,
    },
    assistantMessage: {
      id: "msg-a1",
      role: "assistant",
      content: "",
      reasoningContent: null,
      status: "streaming",
      requestId: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1001,
    },
    sendInput: {
      profileId: "perfil-1",
      messages: [{ role: "user", content: "hola" }],
      model: "modelo-1",
      stream: true,
    },
  };
}

function confirmFixture(): ConfirmTerminalWriteInput {
  return {
    conversationId: "conv-1",
    requestId: "inf-1",
    messageId: "msg-a1",
    finish: {
      status: "completed",
      content: "contenido",
      reasoningContent: null,
      requestId: null,
      profileId: null,
      modelId: null,
      finishReason: "stop",
      error: null,
      usage: null,
      timings: null,
    },
  };
}

function reconcileFixture(): ReconcileInterruptedTurnInput {
  return {
    conversationId: "conv-1",
    messageId: "msg-a1",
    interruptedRequestId: "inf-1",
    outcome: {
      status: "disconnected",
      finishReason: null,
      error: { code: "recuperacion", message: "cierre" },
    },
  };
}

/* ─────────────── Serialización del contrato ─────────────── */

describe("cliente fino: serialización del contrato", () => {
  it("beginTurn aporta la sesión y el par de mensajes con forma camelCase", async () => {
    const transport = new FakeTransport();
    transport.guionizar("turn.begin", { result: { requestId: "inf-1" } });
    const client = new SessionTurnGateway(transport, SESSION);

    const result = await client.beginTurn(beginTurnFixture());

    expect(result).toEqual({ requestId: "inf-1" });
    const params = transport.lastParams("turn.begin");
    expect(params.sessionId).toBe(SESSION);
    expect(params.engineId).toBe("eng-1");
    expect(params.generation).toBe(2);
    expect(params.conversationId).toBe("conv-1");
    expect(params.userMessage).toMatchObject({ id: "msg-u1", role: "user" });
    expect(params.assistantMessage).toMatchObject({
      id: "msg-a1",
      status: "streaming",
    });
    expect(params.sendInput).toMatchObject({
      profileId: "perfil-1",
      model: "modelo-1",
      stream: true,
    });
  });

  it("confirmTerminalWrite, reconcileInterruptedTurn, abandonTerminalWrite y cancelTurn serializan su contrato", async () => {
    const transport = new FakeTransport();
    transport.guionizar("turn.confirm", { result: recordFixture() });
    transport.guionizar("turn.reconcile", {
      result: { record: recordFixture(), written: true },
    });
    transport.guionizar("turn.abandon", {
      result: { record: recordFixture({ status: "streaming" }), confirmed: false },
    });
    transport.guionizar("turn.cancel", {
      result: { requestId: "inf-1", outcome: "cancelled" },
    });
    const client = new SessionTurnGateway(transport, SESSION);

    const confirmed = await client.confirmTerminalWrite(confirmFixture());
    expect(confirmed.id).toBe("msg-a1");
    const confirmParams = transport.lastParams("turn.confirm");
    expect(confirmParams).toMatchObject({
      sessionId: SESSION,
      conversationId: "conv-1",
      requestId: "inf-1",
      messageId: "msg-a1",
    });
    expect((confirmParams.finish as { status: string }).status).toBe("completed");

    const reconciled = await client.reconcileInterruptedTurn(reconcileFixture());
    expect(reconciled.written).toBe(true);
    const reconcileParams = transport.lastParams("turn.reconcile");
    expect(reconcileParams).toMatchObject({
      sessionId: SESSION,
      conversationId: "conv-1",
      messageId: "msg-a1",
      interruptedRequestId: "inf-1",
    });
    expect(reconcileParams.outcome).toMatchObject({ status: "disconnected" });

    const abandoned = await client.abandonTerminalWrite({
      conversationId: "conv-1",
      requestId: "inf-1",
      messageId: "msg-a1",
    });
    expect(abandoned.confirmed).toBe(false);
    const abandonParams = transport.lastParams("turn.abandon");
    expect(abandonParams).toMatchObject({
      sessionId: SESSION,
      conversationId: "conv-1",
      requestId: "inf-1",
      messageId: "msg-a1",
    });

    const cancelled = await client.cancelTurn("inf-1");
    expect(cancelled.outcome).toBe("cancelled");
    // La cancelación es de admisión (manager): no lleva sesión.
    expect(transport.lastParams("turn.cancel")).toEqual({ requestId: "inf-1" });
  });

  it("la identidad de sesión expuesta es la concedida", () => {
    const client = new SessionTurnGateway(new FakeTransport(), SESSION);
    expect(client.session).toBe(SESSION);
  });
});

/* ─────────────── Validación de respuestas ─────────────── */

describe("cliente fino: validación de respuestas", () => {
  it("declara malformedResponse cuando el backend responde con forma no reconocida", async () => {
    const transport = new FakeTransport();
    transport.guionizar("turn.begin", { result: { requestId: 42 } });
    transport.guionizar("turn.confirm", { result: { id: "incompleto" } });
    transport.guionizar("turn.reconcile", {
      result: { record: recordFixture(), written: "sí" },
    });
    transport.guionizar("turn.abandon", { result: null });
    transport.guionizar("turn.cancel", { result: { requestId: "inf-1" } });
    const client = new SessionTurnGateway(transport, SESSION);

    for (const operation of [
      client.beginTurn(beginTurnFixture()),
      client.confirmTerminalWrite(confirmFixture()),
      client.reconcileInterruptedTurn(reconcileFixture()),
      client.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: "inf-1",
        messageId: "msg-a1",
      }),
      client.cancelTurn("inf-1"),
    ]) {
      await expect(operation).rejects.toBeInstanceOf(SessionTurnGatewayError);
      await expect(operation).rejects.toMatchObject({
        code: "malformedResponse",
      });
    }
  });

  it("acepta las respuestas completas con forma reconocida", async () => {
    const transport = new FakeTransport();
    transport.guionizar("turn.reconcile", {
      result: { record: recordFixture(), written: false },
    });
    const client = new SessionTurnGateway(transport, SESSION);
    const reconciled = await client.reconcileInterruptedTurn(reconcileFixture());
    expect(reconciled).toEqual({ record: recordFixture(), written: false });
  });
});

/* ─────────────── Traducción de rechazos ─────────────── */

describe("cliente fino: traducción de rechazos", () => {
  it("los rechazos del backend conservan su código estable", async () => {
    const transport = new FakeTransport();
    transport.guionizar("turn.confirm", {
      rejection: {
        code: "untrackedTurn",
        message: "El par no es el que el gateway registró",
      },
    });
    const client = new SessionTurnGateway(transport, SESSION);

    const error = await client
      .confirmTerminalWrite(confirmFixture())
      .catch((e: unknown) => e);
    expect(error).toBeInstanceOf(SessionTurnGatewayError);
    expect((error as SessionTurnGatewayError).code).toBe("untrackedTurn");
    expect((error as SessionTurnGatewayError).message).toBe(
      "El par no es el que el gateway registró",
    );
  });

  it("los errores puros del transporte se declaran transportFailure", async () => {
    const transport = new FakeTransport();
    transport.guionizar("turn.begin", { rejection: new Error("boom") });
    const client = new SessionTurnGateway(transport, SESSION);

    const error = await client
      .beginTurn(beginTurnFixture())
      .catch((e: unknown) => e);
    expect(error).toBeInstanceOf(SessionTurnGatewayError);
    expect((error as SessionTurnGatewayError).code).toBe("transportFailure");
  });

  it("un SessionTurnGatewayError del transporte pasa intacto", async () => {
    const original = new SessionTurnGatewayError(
      "terminalWritePremature",
      "el worker aún genera",
    );
    const transport = new FakeTransport();
    transport.guionizar("turn.confirm", { rejection: original });
    const client = new SessionTurnGateway(transport, SESSION);

    const error = await client
      .confirmTerminalWrite(confirmFixture())
      .catch((e: unknown) => e);
    expect(error).toBe(original);
  });
});
