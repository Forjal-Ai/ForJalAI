/**
 * Pruebas de INTEGRACIÓN del runtime del AI Workspace con la ruta
 * experimental (T0.I4).
 *
 * Alcance DECLARADO: atraviesan los componentes REALES de la capa TypeScript
 * de la integración —`ExperimentalWorkspaceRuntime` (confirmación automática,
 * historial de verificación, recuperación, guardas), `ConversationController`
 * (modo memoria: correlación de eventos, fases del turno, exclusividad),
 * `SessionTurnGateway` (cliente fino del contrato), `ExperimentalIpcTransport`
 * (mapeo + guardas + `Channel` por petición) y el mapeo/admisión puros
 * (`mapStoredConversation` + `admitHydratedConversation`)—. La ÚNICA pieza
 * simulada es la frontera IPC: un backend falso en memoria que replica el
 * comportamiento OBSERVABLE de la ruta experimental (par de mensajes del
 * turno, exclusión de admisión, rastreo del par, vínculo terminal↔desenlace
 * real, abandono con re-lectura, reconciliación preservante, persister de
 * progreso del backend durante el streaming).
 *
 * Las GARANTÍAS de dominio del backend (autoridad, admisión, terminal,
 * persistencia incremental real, reconciliación preservante, progreso tardío
 * sobre registros terminales) viven en Rust y se demuestran con SQLite real y
 * el motor HTTP/SSE de pruebas en `src-tauri/src/experimental/tests.rs` y en
 * la suite del harness (`sessionTurnGateway.integration.test.ts`). Aquí se
 * fija el CONTRATO DE LA INTEGRACIÓN: qué llama el frontend, con qué datos y
 * en qué orden, y qué declara ante cada desenlace.
 *
 * Escenarios de aceptación de T0.I4:
 *  1. varias conversaciones independientes → «conversaciones…»
 *  2. persistencia durante streaming → «persistencia…»
 *  3. cancelación y posterior admisión → «cancelación…»
 *  4. recuperación de contenido parcial → «recuperación…»
 *  5. cambio de conversación sin contaminación → «cambio de conversación…»
 *  6. fallos de escritura explícitos → «fallos de escritura…»
 *  7. protección frente a duplicados y progreso tardío → «operaciones
 *     duplicadas…» / «el progreso…».
 */

import { describe, expect, it } from "vitest";

import { EXPERIMENTAL_RECOVERY_ERROR_CODE } from "../experimentalWorkspace";
import {
  completed as completedEvent,
  delta,
  TEST_MODEL_ID,
} from "./inferenceTestKit";
import {
  isTerminalStoredStatus,
  type MessageRecordDto,
  type StoredMessageStatusDto,
} from "../storage";
import {
  FAKE_PROFILE_ID,
  type FakeExperimentalIpc,
  fakeStatus,
  flush,
  makeRuntime,
  memoryAssistant,
  restartOn,
  until,
  waitForRoute,
  waitForStoredLoad,
} from "./experimentalWorkspaceTestKit";
import { deriveExperimentalEngineView } from "../../features/workspace/engine-state";

describe("ExperimentalWorkspaceRuntime — ciclo de vida y ruta (T0.I4)", () => {
  it("start() lee el estado declarado una sola vez y fija el perfil", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    // Doble lectura (StrictMode): idempotente, un solo invoke de estado.
    runtime.start();
    await waitForRoute(runtime);
    const snapshot = runtime.getSnapshot();
    expect(snapshot.route?.turnProfileId).toBe(FAKE_PROFILE_ID);
    expect(snapshot.routeError).toBeNull();
    expect(snapshot.routeLoading).toBe(false);
    expect(backend.callCount("experimental_status")).toBe(1);
    runtime.dispose();
  });

  it("refreshStatus() propaga el rechazo del estado con su código íntegro", async () => {
    const { runtime } = makeRuntime({
      statusReject: { code: "authorityInvalidated", message: "documento no vigente" },
    });
    runtime.start();
    await until(() => runtime.getSnapshot().routeError !== null, "error de estado");
    const snapshot = runtime.getSnapshot();
    expect(snapshot.route).toBeNull();
    expect(snapshot.routeError).toEqual({
      code: "authorityInvalidated",
      message: "documento no vigente",
    });
    runtime.dispose();
  });

  it("sin lectura de estado no hay perfil declarado: el envío se rechaza", async () => {
    const { runtime } = makeRuntime();
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId;
    expect(conversationId).not.toBeNull();
    await expect(
      runtime.controller.sendMessage({ text: "hola" }),
    ).rejects.toMatchObject({ code: "invalidProfile" });
    // El rechazo NO dejó turno ni eventos: la ruta no fue invocada.
    expect(runtime.getSnapshot().turnConfirm).toBeNull();
    runtime.dispose();
  });

  it("createConversation persiste, admite, activa y declara historial vacío", async () => {
    const { runtime, backend } = makeRuntime();
    await runtime.createConversation("Charla A");
    const conversationId = runtime.controller.getSnapshot().activeConversationId;
    expect(conversationId).not.toBeNull();
    // Persistido en la base (mutación protegida por la autoridad de Rust).
    const record = backend.conversations.get(conversationId!)!.record;
    expect(record.title).toBe("Charla A");
    // Admitido en la memoria como conversación vacía y activo.
    const controllerSnapshot = runtime.controller.getSnapshot();
    const conversation = controllerSnapshot.conversations.find(
      (c) => c.id === conversationId,
    );
    expect(conversation).toBeDefined();
    expect(conversation?.messages).toHaveLength(0);
    expect(controllerSnapshot.activeConversationId).toBe(conversationId);
    // Verificación de historial: la fila existe y está vacía.
    await runtime.refreshHistory(conversationId!);
    expect(runtime.getSnapshot().history[conversationId!]).toEqual({
      status: "empty",
    });
    runtime.dispose();
  });

  it("un fallo de creación se declara sin dejar estado parcial", async () => {
    const { runtime, backend } = makeRuntime({
      createReject: { code: "storageUnavailable", message: "base no disponible" },
    });
    await expect(runtime.createConversation()).rejects.toMatchObject({
      code: "storageUnavailable",
    });
    expect(runtime.getSnapshot().lastError).toEqual({
      code: "storageUnavailable",
      message: "base no disponible",
    });
    // Ninguna conversación fantasma en memoria ni en la base.
    expect(runtime.controller.getSnapshot().conversations).toHaveLength(0);
    expect(backend.conversations.size).toBe(0);
    expect(runtime.getSnapshot().busy).toBe(false);
    runtime.dispose();
  });
});

describe("ExperimentalWorkspaceRuntime — conversaciones múltiples", () => {
  it("varias conversaciones independientes: creación, selección y envío", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    await waitForRoute(runtime);

    await runtime.createConversation("A");
    const conversationA = runtime.controller.getSnapshot().activeConversationId!;
    await runtime.createConversation("B");
    const conversationB = runtime.controller.getSnapshot().activeConversationId!;
    expect(conversationA).not.toBe(conversationB);
    expect(backend.conversations.size).toBe(2);

    // Envío en A (aunque B quede activa): el turno pertenece a SU conversación.
    runtime.selectConversation(conversationB);
    await runtime.controller.sendMessage({
      conversationId: conversationA,
      text: "mensaje en A",
    });
    await until(
      () =>
        runtime.getSnapshot().turnConfirm?.phase === "confirmed" &&
        runtime.getSnapshot().turnConfirm?.conversationId === conversationA,
      "turno de A confirmado",
    );

    // A tiene el par de mensajes; B sigue vacía (sin contaminación).
    const messagesA = backend.conversations.get(conversationA)!.messages;
    expect(messagesA.filter((m) => m.role === "user")).toHaveLength(1);
    expect(messagesA.filter((m) => m.role === "assistant")).toHaveLength(1);
    expect(backend.conversations.get(conversationB)!.messages).toHaveLength(0);
    const controllerSnapshot = runtime.controller.getSnapshot();
    expect(
      controllerSnapshot.conversations.find((c) => c.id === conversationA)?.messages,
    ).toHaveLength(2);
    expect(
      controllerSnapshot.conversations.find((c) => c.id === conversationB)?.messages,
    ).toHaveLength(0);
    runtime.dispose();
  });

  it("cambio de conversación durante el streaming: los eventos siguen a SU turno", async () => {
    const { runtime } = makeRuntime({ interFragmentTicks: 4 });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation("A");
    const conversationA = runtime.controller.getSnapshot().activeConversationId!;
    await runtime.createConversation("B");
    const conversationB = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ conversationId: conversationA, text: "a" });
    // Medio flujo: cambiar de conversación NO debe desviar el turno.
    await until(
      () => (memoryAssistant(runtime, conversationA)?.content.length ?? 0) > 0,
      "parcial de A",
    );
    runtime.selectConversation(conversationB);
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación de A",
    );
    // El terminal de A se confirmó en A; B no recibió nada.
    expect(runtime.getSnapshot().turnConfirm?.conversationId).toBe(conversationA);
    expect(memoryAssistant(runtime, conversationB)).toBeNull();
    runtime.dispose();
  });
});

describe("ExperimentalWorkspaceRuntime — streaming y finalización", () => {
  it("persistencia durante el streaming: el backend escribe el progreso", async () => {
    const { runtime, backend } = makeRuntime({
      persistProgress: true,
      interFragmentTicks: 6,
    });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ text: "hola" });
    // A mitad del flujo: la base YA lleva progreso no terminal (lo escribe
    // exclusivamente el persister del backend, bajo autoridad).
    await until(
      () => {
        const assistant = backend
          .conversations.get(conversationId)!
          .messages.find((m) => m.role === "assistant");
        return (
          assistant !== undefined &&
          assistant.content.length > 0 &&
          assistant.status !== null &&
          !isTerminalStoredStatus(assistant.status)
        );
      },
      "progreso persistido a mitad del flujo",
    );
    const partial = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    const full = "Hola, mundo experimental.";
    expect(partial.content.length).toBeGreaterThan(0);
    expect(partial.content.length).toBeLessThan(full.length);
    expect(full.startsWith(partial.content)).toBe(true);

    // Desenlace: cierre terminal automático con el contenido agregado.
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación terminal",
    );
    const final = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(final.status).toBe("completed");
    expect(final.content).toBe(full);
    expect(final.reasoningContent).toBe("razonando paso a paso ");
    runtime.dispose();
  });

  it("turno completado: confirmación automática única con métricas reales", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación terminal",
    );

    // El usuario NO confirmó nada: la confirmación fue automática y ÚNICA.
    expect(backend.callCount("experimental_turn_confirm")).toBe(1);
    const confirmCall = backend.lastCall("experimental_turn_confirm");
    const finish = (confirmCall.args.input as { finish: Record<string, unknown> }).finish;
    // El estado declarado se deriva del terminal REAL (vínculo E2) y las
    // métricas viajan del agregado en memoria (nunca inventadas).
    expect(finish.status).toBe("completed");
    expect(finish.modelId).toBe(TEST_MODEL_ID);
    expect(finish.finishReason).toBe("stop");
    expect(finish.usage).toEqual({
      promptTokens: 12,
      completionTokens: 34,
      totalTokens: 46,
    });
    expect(finish.timings).not.toBeNull();
    expect(finish.requestId).toBeNull(); // el gateway sella con el id rastreado

    const assistant = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(assistant.status).toBe("completed");
    expect(assistant.content).toBe("Hola, mundo experimental.");
    expect(assistant.requestId).toMatch(/^req-/);
    expect(assistant.usage?.totalTokens).toBe(46);

    // Liberación efectiva: la exclusión quedó liberada y el historial
    // verificado refleja la base (sin candidatos de recuperación).
    expect(backend.hasActiveTurn).toBe(false);
    await until(
      () => {
        const entry = runtime.getSnapshot().history[conversationId];
        return entry !== undefined && entry.status === "ready";
      },
      "historial verificado",
    );
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    const snapshot = runtime.getSnapshot();
    expect(snapshot.turnConfirm?.terminal).toBe("completed");
    expect(snapshot.turnConfirm?.error).toBeNull();
    expect(snapshot.lastError).toBeNull();
    runtime.dispose();
  });

  it("terminal `failed` del worker: cierre declarado con el error real", async () => {
    const { runtime, backend } = makeRuntime({ engineError: true });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación del fallo",
    );
    const snapshot = runtime.getSnapshot();
    expect(snapshot.turnConfirm?.terminal).toBe("failed");
    const assistant = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(assistant.status).toBe("failed");
    expect(assistant.error).toEqual({
      code: "streamAborted",
      message: "el flujo de pruebas se abortó",
    });
    runtime.dispose();
  });
});

describe("ExperimentalWorkspaceRuntime — cancelación y recuperación", () => {
  it("cancelación: solicitada → terminal recibido → cierre confirmado → admisión posterior", async () => {
    const { runtime, backend } = makeRuntime({ interFragmentTicks: 6 });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ text: "hola" });
    // Cancelación SOLICITADA a mitad del flujo (la fase `cancelling` es del
    // turno en memoria; la cancelación NO se confirma aquí).
    await until(
      () => (memoryAssistant(runtime, conversationId)?.content.length ?? 0) > 0,
      "parcial antes de cancelar",
    );
    runtime.controller.cancelActive();
    // TERMINAL RECIBIDO: el worker lo emite al desmontarse (T0.I3.3-C).
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "cierre de la cancelación",
    );
    expect(runtime.getSnapshot().turnConfirm?.terminal).toBe("cancelled");
    const assistant = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.role === "assistant")!;
    expect(assistant.status).toBe("cancelled");
    expect(assistant.content.length).toBeGreaterThan(0);
    expect(assistant.content.length).toBeLessThan("Hola, mundo experimental.".length);

    // LIBERACIÓN EFECTIVA: la exclusión se liberó y un turno posterior se
    // admite y completa (la cancelación no dejó la ruta bloqueada).
    expect(backend.hasActiveTurn).toBe(false);
    await runtime.controller.sendMessage({ text: "otra vez" });
    await until(
      () => {
        const confirm = runtime.getSnapshot().turnConfirm;
        return confirm !== null && confirm.phase === "confirmed" && confirm.terminal === "completed";
      },
      "segundo turno completado",
    );
    const messages = backend.conversations.get(conversationId)!.messages;
    expect(messages.filter((m) => m.role === "user")).toHaveLength(2);
    const assistants = messages.filter((m) => m.role === "assistant");
    const second = assistants[assistants.length - 1];
    expect(second.status).toBe("completed");
    runtime.dispose();
  });

  it("fallo de confirmación terminal: declarado, recuperable y cerrado con abandono + reconciliación", async () => {
    const { runtime, backend } = makeRuntime({
      confirmReject: { code: "storageBusy", message: "la base rechazó el cierre" },
      // Fallo transitorio: sólo la primera confirmación (la del turno que se
      // recupera); la del turno posterior se resuelve con éxito.
      confirmRejectOnce: true,
      // El persister del backend escribió el progreso durante el streaming:
      // la recuperación debe PRESERVARLO (el cierre sólo aporta el desenlace).
      persistProgress: true,
    });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ text: "hola" });
    // La confirmación automática FALLA: se declara (código + mensaje) y el
    // mensaje puede quedar NO terminal en la base.
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "failed",
      "fallo de confirmación declarado",
    );
    const failedSnapshot = runtime.getSnapshot();
    expect(failedSnapshot.turnConfirm?.error).toEqual({
      code: "storageBusy",
      message: "la base rechazó el cierre",
    });
    expect(failedSnapshot.lastError?.code).toBe("storageBusy");
    // Candidato de recuperación: el parcial REALMENTE persistido.
    await until(
      () => runtime.getSnapshot().recovery.length > 0,
      "candidato de recuperación",
    );
    const candidate = runtime.getSnapshot().recovery[0];
    expect(candidate.conversationId).toBe(conversationId);
    expect(candidate.hasFailedConfirmPair).toBe(true);
    // El estado persistido leído NO es terminal (es el turno interrumpido).
    expect(
      candidate.status === null || !isTerminalStoredStatus(candidate.status),
    ).toBe(true);
    // La puerta de historial bloquea nuevos turnos sobre esta conversación.
    await expect(
      runtime.controller.sendMessage({ conversationId, text: "otro" }),
    ).rejects.toMatchObject({ code: "historyNeedsReconciliation" });

    // RECUPERACIÓN explícita: abandono honesto (la base sigue NO terminal →
    // `confirmed: false`) + reconciliación con desenlace LOCAL declarado.
    await runtime.recoverTurn(candidate.messageId);
    const recovered = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.id === candidate.messageId)!;
    expect(recovered.status).toBe("failed");
    expect(recovered.finishReason).toBe("interrupted");
    expect(recovered.error?.code).toBe(EXPERIMENTAL_RECOVERY_ERROR_CODE);
    // Los datos almacenados se PRESERVAN (el cierre solo aportó el desenlace).
    expect(recovered.content.length).toBeGreaterThan(0);
    // El rastreador refleja la base: sin candidatos, historial legible.
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    expect(runtime.getSnapshot().history[conversationId]?.status).toBe("ready");
    // Y un turno posterior vuelve a ser admisible.
    await runtime.controller.sendMessage({ conversationId, text: "otra vez" });
    await until(
      () => {
        const confirm = runtime.getSnapshot().turnConfirm;
        return confirm !== null && confirm.phase === "confirmed";
      },
      "turno posterior admisible",
    );
    runtime.dispose();
  });

  it("abandono con base ya terminal por un cierre equivalente: resuelto CONFIRMADO sin reconciliar", async () => {
    const { runtime, backend } = makeRuntime({
      confirmReject: { code: "storageBusy", message: "la base rechazó el cierre" },
    });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().recovery.length > 0,
      "candidato de recuperación",
    );
    const candidate = runtime.getSnapshot().recovery[0];
    // Entre la lectura del candidato y su recuperación, un cierre EQUIVALENTE
    // efectó en la base (otro actor): el abandono debe re-ler y resolverlo
    // como CONFIRMADO, sin escribir nada.
    const row = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.id === candidate.messageId)!;
    row.status = "completed";
    row.content = "cierre equivalente ya en la base";

    await runtime.recoverTurn(candidate.messageId);
    // Cero reconciliaciones: la fila queda exactamente como el cierre la dejó.
    expect(backend.callCount("experimental_turn_reconcile")).toBe(0);
    expect(backend.callCount("experimental_turn_abandon")).toBe(1);
    expect(row.status).toBe("completed");
    expect(row.content).toBe("cierre equivalente ya en la base");
    // El rastreador refleja la base: sin candidatos pendientes.
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    expect(runtime.getSnapshot().history[conversationId]?.status).toBe("ready");
    runtime.dispose();
  });
});

describe("ExperimentalWorkspaceRuntime — puertas, duplicados y rechazos", () => {
  it("historial con turno interrumpido: la puerta bloquea y la recuperación conserva el parcial", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // Un turno interrumpido ya persistido (asistente NO terminal) en la base.
    const conversation = backend.conversations.get(conversationId)!;
    conversation.messages.push({
      id: "msg-interrumpido",
      conversationId,
      seq: 1,
      role: "assistant",
      content: "parcial de un turno que murió",
      reasoningContent: null,
      status: "submitting",
      requestId: "req-muerto",
      profileId: FAKE_PROFILE_ID,
      modelId: null,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
      createdAtMs: 1_700_000_000_000,
    });
    await runtime.refreshHistory(conversationId);
    expect(runtime.getSnapshot().history[conversationId]).toMatchObject({
      status: "needsReconciliation",
    });
    // La puerta bloquea el envío con el código EXACTO de T3.
    await expect(
      runtime.controller.sendMessage({ conversationId, text: "otro" }),
    ).rejects.toMatchObject({ code: "historyNeedsReconciliation" });
    // El candidato está declarado con su parcial REAL.
    const candidate = runtime.getSnapshot().recovery[0];
    expect(candidate.messageId).toBe("msg-interrumpido");
    expect(candidate.content).toBe("parcial de un turno que murió");
    expect(candidate.hasFailedConfirmPair).toBe(false);

    // RECUPERACIÓN del parcial: no hay par de confirmación fallida (la app
    // murió a mitad del flujo), así que la recuperación sólo reconcilia y
    // PRESERVA el contenido persistido (el cierre aporta sólo el desenlace).
    await runtime.recoverTurn("msg-interrumpido");
    const recovered = backend
      .conversations.get(conversationId)!
      .messages.find((m) => m.id === "msg-interrumpido")!;
    expect(recovered.status).toBe("failed");
    expect(recovered.finishReason).toBe("interrupted");
    expect(recovered.error?.code).toBe(EXPERIMENTAL_RECOVERY_ERROR_CODE);
    expect(recovered.content).toBe("parcial de un turno que murió");
    // El rastreador refleja la base: sin candidatos pendientes.
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    runtime.dispose();
  });

  it("envío concurrente: el controlador rechaza un segundo turno en vuelo", async () => {
    const { runtime } = makeRuntime({ interFragmentTicks: 8 });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    await runtime.controller.sendMessage({ text: "primero" });
    // El primer turno sigue en vuelo (streaming): un segundo envío se
    // rechaza SIN tocar la ruta (exclusividad del turno en memoria).
    await expect(runtime.controller.sendMessage({ text: "segundo" })).rejects.toMatchObject({
      code: "inferenceActive",
    });
    // El primer turno completa igualmente.
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "primer turno confirmado",
    );
    runtime.dispose();
  });

  it("terminal duplicado en el canal: la confirmación sigue siendo única", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "confirmación inicial",
    );
    expect(backend.callCount("experimental_turn_confirm")).toBe(1);
    // Un terminal DUPLICADO (y un delta tardío) del turno ya cerrado: se
    // descartan, no re-confirman ni alteran el estado terminal.
    const before = memoryAssistant(runtime, conversationId);
    backend.emit(backend.lastChannelIndex, completedEvent("req-1"));
    backend.emit(backend.lastChannelIndex, delta("req-1", 99, "tardío"));
    await flush();
    expect(backend.callCount("experimental_turn_confirm")).toBe(1);
    const after = memoryAssistant(runtime, conversationId);
    expect(after?.content).toBe(before?.content);
    expect(after?.phase).toBe("completed");
    runtime.dispose();
  });

  it("admisión rechazada por la ruta: el turno falla sin confirmar nada", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // La conversación desaparece de la base antes del envío (guion): la
    // admisión la rechaza (`conversationNotFound`).
    backend.conversations.delete(conversationId);
    await runtime.controller.sendMessage({ text: "hola" });
    // Sin turno admitido NO hay par que confirmar: la confirmación queda
    // en `null` y el mensaje falla con el código íntegro del backend.
    await until(
      () => memoryAssistant(runtime, conversationId)?.phase === "failed",
      "turno fallado",
    );
    expect(runtime.getSnapshot().turnConfirm).toBeNull();
    expect(backend.callCount("experimental_turn_confirm")).toBe(0);
    const conversation = runtime.controller
      .getSnapshot()
      .conversations.find((c) => c.id === conversationId);
    const assistant = conversation?.messages.find((m) => m.role === "assistant");
    expect(assistant?.error?.code).toBe("conversationNotFound");
    runtime.dispose();
  });
});

describe("ExperimentalWorkspaceRuntime — estados de ruta declarados", () => {
  it("el estado declarado se propaga tal cual (documento, base, motor)", async () => {
    const { runtime } = makeRuntime({
      statusOverrides: {
        document: "invalidated",
        storageAvailable: false,
        storageError: { code: "storageUnavailable", message: "base no disponible" },
      },
    });
    runtime.start();
    await waitForRoute(runtime);
    const route = runtime.getSnapshot().route;
    expect(route?.document).toBe("invalidated");
    expect(route?.storageAvailable).toBe(false);
    expect(route?.storageError?.code).toBe("storageUnavailable");
    expect(route?.turnProfileId).toBe(FAKE_PROFILE_ID);
    runtime.dispose();
  });

  it("lecturas de historial: la fila ausente se declara (`missing`) y bloquea", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // La fila desaparece de la base: la lectura de verificación la declara
    // ausente (no se finge un historial que la base no tiene).
    backend.conversations.delete(conversationId);
    await runtime.refreshHistory(conversationId);
    expect(runtime.getSnapshot().history[conversationId]).toEqual({
      status: "missing",
    });
    // La puerta bloquea el envío sobre un historial ausente.
    await expect(
      runtime.controller.sendMessage({ conversationId, text: "x" }),
    ).rejects.toMatchObject({ code: "historyRecordMissing" });
    runtime.dispose();
  });
});

describe("ExperimentalWorkspaceRuntime — concurrencia determinista de historial (T0.I4)", () => {
  /** Inserta un mensaje asistente INTERRUMPIDO (NO terminal) en la base
   *  falsa: el escenario que la lectura de historial declara como
   *  candidato de recuperación. */
  function pushInterruptedMessage(
    backend: FakeExperimentalIpc,
    conversationId: string,
    messageId: string,
    content = "parcial de un turno que murió",
  ): void {
    const conversation = backend.conversations.get(conversationId);
    expect(conversation, "la conversación existe en la base").toBeDefined();
    let seq = 0;
    for (const existing of conversation!.messages) seq = Math.max(seq, existing.seq);
    conversation!.messages.push({
      id: messageId,
      conversationId,
      seq: seq + 1,
      role: "assistant",
      content,
      reasoningContent: null,
      status: "submitting",
      requestId: "req-muerto",
      profileId: FAKE_PROFILE_ID,
      modelId: null,
      finishReason: null,
      error: null,
      usage: null,
      timings: null,
      createdAtMs: 1_700_000_000_000,
    });
  }

  it("una lectura de historial obsoleta en vuelo NO aplica su resultado tras recuperar un turno", async () => {
    const { runtime, backend } = makeRuntime();
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // Un turno interrumpido ya persistido en la base.
    pushInterruptedMessage(backend, conversationId, "msg-interrumpido");
    // Primera lectura (resuelve con normalidad): declara el candidato.
    await runtime.refreshHistory(conversationId);
    expect(runtime.getSnapshot().history[conversationId]).toMatchObject({
      status: "needsReconciliation",
    });
    const candidate = runtime.getSnapshot().recovery[0];
    expect(candidate.messageId).toBe("msg-interrumpido");

    // Segunda lectura en vuelo con snapshot OBSOLETO: se despacha ANTES de
    // la recuperación y se RETIENE (su snapshot se tomó antes de que la
    // reconciliación escribiera el desenlace).
    backend.holdNextGets = 1;
    const staleRead = runtime.refreshHistory(conversationId);
    await until(() => backend.heldGetCount === 1, "lectura retenida despachada");

    // Recuperación mientras la lectura obsoleta está en vuelo: la
    // reconciliación escribe el desenlace en la base. La verificación
    // posterior NO puede consolidar en la lectura retenida (su epoch ya no
    // es vigente): despacha una lectura nueva que refleja la base actual.
    const recovery = runtime.recoverTurn(candidate.messageId);
    await until(
      () => backend.callCount("experimental_turn_reconcile") === 1,
      "reconciliación despachada",
    );
    // Se deja resolver la reconciliación (el IPC falso consume macrotasks):
    // sin epoch, la verificación de la recuperación se consolida AQUÍ en la
    // lectura retenida (aún en vuelo). La liberación posterior aplica el
    // snapshot obsoleto SOBRE el resultado de la recuperación: es justo la
    // carrera que esta prueba demuestra.
    await flush();
    await flush();
    backend.releaseHeldGets();
    await recovery;
    await staleRead;

    // El resultado obsoleto NO se aplicó: el rastreador refleja la base
    // reconciliada (candidato resuelto, historial legible).
    expect(runtime.getSnapshot().recovery).toHaveLength(0);
    expect(runtime.getSnapshot().history[conversationId]?.status).toBe("ready");
    // Y un turno posterior vuelve a ser admisible: la puerta no bloquea.
    await runtime.controller.sendMessage({ conversationId, text: "otra vez" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "turno posterior admisible",
    );
    runtime.dispose();
  });

  it("una lectura de fondo despachada antes de un turno no aplica su resultado sobre él", async () => {
    const { runtime, backend } = makeRuntime({
      // Turno 1 confirma con éxito; la confirmación del turno 2 FALLA: su
      // mensaje asistente queda NO terminal en la base.
      confirmScript: [
        null,
        { code: "storageBusy", message: "la base rechazó el cierre" },
      ],
    });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    // La primera lectura se RETIENE: será la verificación de fondo de la
    // confirmación del turno 1 (snapshot: base limpia, turno 1 terminal).
    backend.holdNextGets = 1;
    await runtime.controller.sendMessage({ text: "primero" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "confirmed",
      "turno 1 confirmado",
    );
    await until(() => backend.heldGetCount === 1, "lectura de fondo retenida");

    // Turno 2 arranca MIENTRAS la lectura obsoleta está en vuelo: la puerta
    // lo permite (una lectura de fondo no entra en `loading`) y la epoch
    // invalida la lectura en vuelo.
    await runtime.controller.sendMessage({ text: "segundo" });
    // La confirmación del turno 2 falla: su asistente queda NO terminal y
    // la verificación que dispara lee la base VIGENTE: declara el
    // candidato del turno 2 (el snapshot obsoleto ni siquiera lo conoce).
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "failed",
      "fallo del turno 2 declarado",
    );
    await until(
      () => runtime.getSnapshot().recovery.length > 0,
      "candidato del turno 2",
    );
    // El candidato declarado es EXACTAMENTE el asistente del turno 2 (el
    // snapshot obsoleto ni siquiera lo conoce: su lectura es anterior al
    // turno 2).
    const beginCalls = backend.calls.filter(
      (call) => call.command === "experimental_turn_begin",
    );
    expect(beginCalls).toHaveLength(2);
    const secondAssistantId = (
      beginCalls[1].args.input as { assistantMessage: { id: string } }
    ).assistantMessage.id;
    expect(runtime.getSnapshot().recovery[0].messageId).toBe(secondAssistantId);
    expect(runtime.getSnapshot().history[conversationId]).toMatchObject({
      status: "needsReconciliation",
    });

    // La lectura obsoleta se libera (su snapshot es anterior al turno 2:
    // base limpia). NO puede aplicarse sobre el estado vigente: el
    // candidato del turno 2 y el bloqueo de la puerta se conservan.
    backend.releaseHeldGets();
    await flush();
    await flush();
    expect(runtime.getSnapshot().history[conversationId]).toMatchObject({
      status: "needsReconciliation",
    });
    expect(runtime.getSnapshot().recovery).toHaveLength(1);
    // La puerta sigue bloqueando un turno nuevo sobre esta conversación.
    await expect(
      runtime.controller.sendMessage({ conversationId, text: "tercero" }),
    ).rejects.toMatchObject({ code: "historyNeedsReconciliation" });
    runtime.dispose();
  });

  it("la consolidación single-flight sólo une lecturas de la misma epoch", async () => {
    const { runtime, backend } = makeRuntime({
      confirmReject: { code: "storageBusy", message: "la base rechazó el cierre" },
    });
    runtime.start();
    await waitForRoute(runtime);
    await runtime.createConversation();
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    // Dos lecturas sin mutación intermedia: se CONSOLIDAN en una sola
    // llamada IPC (single-flight intacto).
    backend.holdNextGets = 1;
    const first = runtime.refreshHistory(conversationId);
    await until(() => backend.heldGetCount === 1, "primera lectura despachada");
    const second = runtime.refreshHistory(conversationId);
    await flush();
    expect(backend.callCount("experimental_conversation_get")).toBe(1);
    backend.releaseHeldGets();
    await Promise.all([first, second]);
    expect(runtime.getSnapshot().history[conversationId]?.status).toBe("empty");

    // Con una mutación intermedia la epoch cambia: la verificación de fondo
    // que dispara el fallo de confirmación NO se consolida en una lectura
    // anterior y despacha una lectura nueva de su propia epoch.
    backend.holdNextGets = 1;
    await runtime.controller.sendMessage({ text: "turno" });
    await until(
      () => runtime.getSnapshot().turnConfirm?.phase === "failed",
      "fallo de confirmación declarado",
    );
    await until(() => backend.heldGetCount === 1, "lectura del fallo retenida");
    // Turno nuevo: la epoch sube; la lectura retenida ya está sentenciada.
    const firstFailedMessageId = runtime.getSnapshot().turnConfirm!.messageId;
    await runtime.controller.sendMessage({ text: "segundo turno" });
    await until(
      () => {
        const confirm = runtime.getSnapshot().turnConfirm;
        return (
          confirm !== null &&
          confirm.phase === "failed" &&
          confirm.messageId !== firstFailedMessageId
        );
      },
      "fallo del segundo turno declarado",
    );
    // La lectura del segundo fallo (epoch nueva) se despachó por separado:
    // tres llamadas IPC en total (la consolidada + una por fallo).
    expect(backend.callCount("experimental_conversation_get")).toBe(3);
    // Los dos asistentes quedaron NO terminal: dos candidatos. La lectura
    // vieja (snapshot anterior al segundo turno) perdería uno al aplicarse.
    await until(
      () => runtime.getSnapshot().recovery.length === 2,
      "dos candidatos declarados",
    );
    backend.releaseHeldGets();
    await flush();
    await flush();
    // La lectura vieja se descartó: los candidatos se conservan.
    expect(runtime.getSnapshot().recovery).toHaveLength(2);
    expect(runtime.getSnapshot().history[conversationId]).toMatchObject({
      status: "needsReconciliation",
    });
    runtime.dispose();
  });
});

describe("deriveExperimentalEngineView — vista de la cabecera experimental", () => {
  it("sin lectura terminada: `unknown` y bloqueo (sin afirmación)", () => {
    const view = deriveExperimentalEngineView(null, null);
    expect(view.status).toBe("unknown");
    expect(view.canChat).toBe(false);
    expect(view.blockReason).not.toBeNull();
  });

  it("error de lectura: se declara con su código", () => {
    const view = deriveExperimentalEngineView(
      null,
      { code: "authorityInvalidated", message: "documento no vigente" },
    );
    expect(view.status).toBe("error");
    expect(view.detail).toContain("authorityInvalidated");
    expect(view.canChat).toBe(false);
  });

  it("autoridad invalidada: terminal, exige reinicio completo", () => {
    const view = deriveExperimentalEngineView(
      fakeStatus({ document: "invalidated" }),
      null,
    );
    expect(view.status).toBe("error");
    expect(view.blockReason).toContain("reiniciar");
    expect(view.canChat).toBe(false);
  });

  it("documento pendiente: bloqueo «autoridad no adquirida»", () => {
    const view = deriveExperimentalEngineView(fakeStatus({ document: "pending" }), null);
    expect(view.status).toBe("verifying");
    expect(view.blockReason).toContain("autoridad");
    expect(view.canChat).toBe(false);
  });

  it("almacenamiento no disponible: error con el código del almacén", () => {
    const view = deriveExperimentalEngineView(
      fakeStatus({
        storageAvailable: false,
        storageError: { code: "storageOccupied", message: "base ocupada" },
      }),
      null,
    );
    expect(view.status).toBe("error");
    expect(view.detail).toContain("storageOccupied");
    expect(view.canChat).toBe(false);
  });

  it("ruta lista: `modelReady`, perfil declarado y chat habilitado", () => {
    const view = deriveExperimentalEngineView(fakeStatus(), null);
    expect(view.status).toBe("modelReady");
    expect(view.canChat).toBe(true);
    expect(view.profileId).toBe(FAKE_PROFILE_ID);
    expect(view.blockReason).toBeNull();
  });
});

/* ─────────────── T0.I5 — conversaciones persistentes ─────────────── */

/** Fila de mensaje sembrada en la base (la hidratación la consume tal cual;
 *  el `seq` lo asigna el sembrador en orden de inserción, como el store). */
function seededMessage(
  conversationId: string,
  id: string,
  role: "user" | "assistant",
  content: string,
  createdAtMs: number,
  overrides: Partial<MessageRecordDto> = {},
): MessageRecordDto {
  return {
    id,
    conversationId,
    seq: 0,
    role,
    content,
    reasoningContent: null,
    status: role === "assistant" ? ("completed" satisfies StoredMessageStatusDto) : null,
    requestId: null,
    profileId: null,
    modelId: null,
    finishReason: null,
    error: null,
    usage: null,
    timings: null,
    createdAtMs,
    ...overrides,
  };
}

describe("ExperimentalWorkspaceRuntime — gestión persistente de conversaciones (T0.I5)", () => {
  it("start() carga el listado almacenado, hidrata y selecciona la más reciente", async () => {
    const { runtime, backend } = makeRuntime();
    backend.seedConversation(
      {
        id: "conv-una",
        title: "Conversación una",
        systemPrompt: null,
        profileId: null,
        modelId: null,
        createdAtMs: 1000,
        updatedAtMs: 2000,
      },
      [
        seededMessage("conv-una", "conv-una-user", "user", "hola", 1000),
        seededMessage("conv-una", "conv-una-assistant", "assistant", "respuesta anterior", 1001, {
          reasoningContent: "razonamiento anterior",
          requestId: "req-anterior",
          profileId: FAKE_PROFILE_ID,
          modelId: TEST_MODEL_ID,
          finishReason: "stop",
        }),
      ],
    );
    backend.seedConversation(
      {
        id: "conv-dos",
        title: "Conversación dos",
        systemPrompt: null,
        profileId: null,
        modelId: null,
        createdAtMs: 2500,
        updatedAtMs: 3000,
      },
      [],
    );

    runtime.start();
    await waitForRoute(runtime);
    await waitForStoredLoad(runtime, backend);

    // Ambas conversaciones hidratadas en la memoria (orden del listado:
    // la más reciente primero —orden del store—).
    const controllerSnapshot = runtime.controller.getSnapshot();
    expect(controllerSnapshot.conversations.map((c) => c.id)).toEqual([
      "conv-dos",
      "conv-una",
    ]);
    // La primera del listado está activa (ninguna lo estaba).
    expect(controllerSnapshot.activeConversationId).toBe("conv-dos");
    // El historial se hidrató exactamente (contenido, razonamiento,
    // atribución y motivo conservados tal cual los declaró la base).
    const convUna = controllerSnapshot.conversations.find((c) => c.id === "conv-una");
    expect(convUna?.messages).toHaveLength(2);
    expect(convUna?.messages[0]).toMatchObject({
      id: "conv-una-user",
      role: "user",
      content: "hola",
    });
    expect(convUna?.messages[1]).toMatchObject({
      id: "conv-una-assistant",
      role: "assistant",
      content: "respuesta anterior",
      reasoningContent: "razonamiento anterior",
      phase: "completed",
      finishReason: "stop",
    });
    // Verificación de historial: conversación legible.
    expect(runtime.getSnapshot().history["conv-una"]).toEqual({
      status: "ready",
      messageCount: 2,
    });
    expect(runtime.getSnapshot().conversationsError).toBeNull();
    // Un solo listado por arranque (StrictMode: `start()` idempotente).
    runtime.start();
    await flush();
    expect(backend.callCount("experimental_conversations_list")).toBe(1);
    runtime.dispose();
  });

  it("las conversaciones y sus turnos sobreviven a un reinicio sobre la misma base", async () => {
    const { runtime, backend } = makeRuntime();
    // Arranque de la integración: el perfil declarado lo fija la lectura de
    // estado (sin él el envío se rechaza `invalidProfile`).
    runtime.start();
    await waitForRoute(runtime);
    await waitForStoredLoad(runtime, backend);
    await runtime.createConversation("Charla persistente");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // Un turno completo (el worker automático lo cierra; la confirmación
    // terminal automática sella el registro en la base).
    await runtime.controller.sendMessage({ text: "hola" });
    await until(
      () => memoryAssistant(runtime, conversationId)?.phase === "completed",
      "turno completado",
    );
    await until(
      () => {
        const conversation = backend.conversations.get(conversationId);
        const assistant = conversation?.messages.find((m) => m.role === "assistant");
        return (
          assistant !== undefined &&
          assistant.status !== null &&
          isTerminalStoredStatus(assistant.status)
        );
      },
      "terminal confirmado en la base",
    );
    runtime.dispose();

    // Reinicio sobre la MISMA base: runtime nuevo, backend intacto.
    const restarted = restartOn(backend);
    restarted.start();
    await waitForRoute(restarted);
    await waitForStoredLoad(restarted, backend);

    const controllerSnapshot = restarted.controller.getSnapshot();
    const conversation = controllerSnapshot.conversations.find(
      (c) => c.id === conversationId,
    );
    expect(conversation).toBeDefined();
    expect(conversation?.title).toBe("Charla persistente");
    expect(conversation?.messages).toHaveLength(2);
    expect(conversation?.messages[0]).toMatchObject({
      role: "user",
      content: "hola",
    });
    expect(conversation?.messages[1]).toMatchObject({
      role: "assistant",
      phase: "completed",
    });
    // Seleccionada al arrancar (la única conversación almacenada).
    expect(controllerSnapshot.activeConversationId).toBe(conversationId);
    restarted.dispose();
  });

  it("renameConversation renombra en la base y actualiza la memoria", async () => {
    const { runtime, backend } = makeRuntime();
    await runtime.createConversation("Título original");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.renameConversation(conversationId, "Título nuevo");

    // SQLite es la fuente de verdad: la fila lleva el nuevo título…
    expect(backend.conversations.get(conversationId)!.record.title).toBe(
      "Título nuevo",
    );
    // …y la memoria lo refleja (mutación protegida por la autoridad de Rust).
    expect(
      runtime.controller.getSnapshot().conversations.find((c) => c.id === conversationId)
        ?.title,
    ).toBe("Título nuevo");
    expect(backend.lastCall("experimental_conversation_rename")?.args).toMatchObject({
      conversationId,
      newTitle: "Título nuevo",
    });
    expect(runtime.getSnapshot().lastError).toBeNull();
    runtime.dispose();
  });

  it("un rechazo del renombrado se declara y la memoria queda intacta", async () => {
    const { runtime, backend } = makeRuntime({
      renameReject: {
        code: "authorityInvalidated",
        message: "la autoridad de sesión fue invalidada",
      },
    });
    await runtime.createConversation("Título original");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await expect(
      runtime.renameConversation(conversationId, "Título nuevo"),
    ).rejects.toBeTruthy();

    expect(runtime.getSnapshot().lastError).toMatchObject({
      code: "authorityInvalidated",
    });
    // Ni la base ni la memoria cambiaron.
    expect(backend.conversations.get(conversationId)!.record.title).toBe(
      "Título original",
    );
    expect(
      runtime.controller.getSnapshot().conversations.find((c) => c.id === conversationId)
        ?.title,
    ).toBe("Título original");
    expect(runtime.getSnapshot().busy).toBe(false);
    runtime.dispose();
  });

  it("deleteConversation borra en la base y en la memoria", async () => {
    const { runtime, backend } = makeRuntime();
    await runtime.createConversation("Para borrar");
    await runtime.createConversation("Se queda");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await runtime.deleteConversation(conversationId);

    // La fila desapareció de la base (fuente de verdad) y de la memoria.
    expect(backend.conversations.has(conversationId)).toBe(false);
    expect(runtime.controller.getSnapshot().conversations).toHaveLength(1);
    expect(
      runtime.controller.getSnapshot().conversations[0].id,
    ).not.toBe(conversationId);
    // El estado de verificación y los candidatos de la borrada se limpiaron.
    expect(runtime.getSnapshot().history[conversationId]).toBeUndefined();
    expect(
      runtime.getSnapshot().recovery.filter((c) => c.conversationId === conversationId),
    ).toHaveLength(0);
    runtime.dispose();
  });

  it("el borrado con un turno activo se rechaza y declara (exclusividad)", async () => {
    const { runtime, backend } = makeRuntime({ manualWorker: true });
    runtime.start();
    await waitForRoute(runtime);
    await waitForStoredLoad(runtime, backend);
    await runtime.createConversation("Con turno");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;
    // Turno en vuelo (worker manual: no se completa solo).
    await runtime.controller.sendMessage({ text: "hola" });

    await expect(runtime.deleteConversation(conversationId)).rejects.toMatchObject({
      code: "inferenceActive",
    });
    expect(runtime.getSnapshot().lastError).toMatchObject({ code: "inferenceActive" });
    // Cero efectos: la fila sigue en la base y en la memoria.
    expect(backend.conversations.has(conversationId)).toBe(true);
    expect(runtime.controller.getSnapshot().conversations).toHaveLength(1);

    // Limpieza: cerrar el turno manual.
    backend.emitTerminalForActiveTurn("completed");
    await flush();
    runtime.dispose();
  });

  it("un rechazo del borrado se declara y la memoria queda intacta", async () => {
    const { runtime, backend } = makeRuntime({
      deleteReject: { code: "storageOccupied", message: "base ocupada" },
    });
    await runtime.createConversation("No borrar");
    const conversationId = runtime.controller.getSnapshot().activeConversationId!;

    await expect(runtime.deleteConversation(conversationId)).rejects.toBeTruthy();

    expect(runtime.getSnapshot().lastError).toMatchObject({
      code: "storageOccupied",
    });
    expect(backend.conversations.has(conversationId)).toBe(true);
    expect(runtime.controller.getSnapshot().conversations).toHaveLength(1);
    runtime.dispose();
  });

  it("un rechazo del listado se declara sin romper la sesión", async () => {
    const { runtime } = makeRuntime({
      listReject: {
        code: "storageOccupied",
        message: "la base está ocupada por otra instancia",
      },
    });
    runtime.start();
    await waitForRoute(runtime);
    await until(
      () => runtime.getSnapshot().conversationsError !== null,
      "error del listado",
    );
    expect(runtime.getSnapshot().conversationsError).toMatchObject({
      code: "storageOccupied",
    });
    // La ruta sigue declarada (el fallo es del listado, no de la ruta).
    expect(runtime.getSnapshot().route).not.toBeNull();
    expect(runtime.getSnapshot().conversationsLoading).toBe(false);
    runtime.dispose();
  });

  it("una conversación con turno interrumpido queda candidata (no se hidrata)", async () => {
    // Con la recuperación de arranque automática esto sólo ocurre si la
    // recuperación FALLÓ (declarado en el estado de la ruta): el asistente no
    // terminal no se admite en la memoria (sería fingir una inferencia viva)
    // y queda como candidato de recuperación con su parcial declarado.
    const { runtime, backend } = makeRuntime();
    backend.seedConversation(
      {
        id: "conv-interrumpida",
        title: "Interrumpida",
        systemPrompt: null,
        profileId: null,
        modelId: null,
        createdAtMs: 1000,
        updatedAtMs: 2000,
      },
      [
        seededMessage("conv-interrumpida", "conv-int-user", "user", "hola", 1000),
        seededMessage(
          "conv-interrumpida",
          "conv-int-assistant",
          "assistant",
          "parcial persistido",
          1001,
          { status: "streaming", requestId: "req-interrumpida" },
        ),
      ],
    );
    runtime.start();
    await waitForRoute(runtime);
    await waitForStoredLoad(runtime, backend);

    expect(runtime.controller.hasConversation("conv-interrumpida")).toBe(false);
    expect(runtime.getSnapshot().history["conv-interrumpida"]).toMatchObject({
      status: "needsReconciliation",
    });
    const candidates = runtime
      .getSnapshot()
      .recovery.filter((c) => c.conversationId === "conv-interrumpida");
    expect(candidates).toHaveLength(1);
    expect(candidates[0]).toMatchObject({
      messageId: "conv-int-assistant",
      content: "parcial persistido",
      status: "streaming",
    });
    runtime.dispose();
  });

  it("el arranque no carga el listado si el almacenamiento no está disponible", async () => {
    const { runtime, backend } = makeRuntime({
      statusOverrides: {
        storageAvailable: false,
        storageError: { code: "storageOccupied", message: "base ocupada" },
      },
    });
    runtime.start();
    await waitForRoute(runtime);
    await flush();
    // Sin almacenamiento no hay listado que cargar: la cabecera declara el
    // fallo (nunca se intenta una operación incompatible).
    expect(backend.callCount("experimental_conversations_list")).toBe(0);
    expect(runtime.getSnapshot().conversationsError).toBeNull();
    runtime.dispose();
  });
});
