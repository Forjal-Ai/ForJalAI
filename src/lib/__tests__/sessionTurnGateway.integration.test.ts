// @vitest-environment node
/**
 * Suite de INTEGRACIÓN VERTICAL del gateway de turnos (T0.I3.2-D).
 *
 * Esta NO es una suite de mocks: cada prueba atraviesa la ruta real
 * `TypeScript → contrato de comunicación de prueba (stdio) → Rust
 * (SessionMutationGateway + SessionAuthority + InferenceManager) → SQLite
 * real (base temporal aislada) → respuesta a TypeScript`, con un servidor
 * HTTP/SSE efímero como motor de pruebas (el cliente de inferencia de
 * producción habla por sockets reales). Las garantías las fija el Rust de
 * producción; el cliente TS (`sessionTurnGateway.ts`) es fino y sólo
 * serializa/valida.
 *
 * Aislamiento: cada prueba recibe una generación nueva (`harness.reset`:
 * autoridad + base + manager vírgenes). Los escenarios de concurrencia
 * verdadera (carreras intercaladas) se demuestran en la suite Rust
 * (`session_gateway/tests.rs`); aquí se fija el contrato observable.
 *
 * Mapeo de los 14 escenarios de aceptación (§6 de T0.I3.2-D):
 *  1. múltiples turnos            → «conversaciones con múltiples turnos…»
 *  2. streaming contenido+razon.  → «streaming con contenido y razonamiento…»
 *  3. progreso y terminal         → «persistencia del progreso y del terminal…»
 *  4. cancelación antes/durante   → «cancelación antes…» / «…durante…»
 *  5. invalidación preparación    → «invalidación…»
 *  6. terminal prematura          → «escritura terminal prematura…»
 *  7. correlación contradictoria  → «correlación contradictoria…»
 *  8. fallos SQLite+recuperación  → «un fallo de inserción…» / «terminalConflict…» / «cierre inválido…»
 *  9. reintentos sin duplicación  → «reintentos…»
 * 10. reconciliación concurrente  → «la exclusión de reconciliación…»
 * 11. preservación exacta         → «preservación exacta…»
 * 12. sustitución de generación   → «sustitución de generación…»
 * 13. liberación de recursos      → «liberación de recursos…»
 * 14. integración TS+Rust         → «ciclo completo integrado…» (y toda la suite)
 */

import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";

import {
  getHarness,
  stopHarness,
  type HarnessClient,
} from "../../testing/harnessClient";
import { SessionTurnGateway } from "../sessionTurnGateway";
import {
  TERMINAL_EVENT_TYPES,
  type ChatMessageInputDto,
  type InferenceEventDto,
} from "../inference";
import {
  isTerminalStoredStatus,
  type ConversationWithMessagesDto,
  type MessageFinishInputDto,
  type MessageRecordDto,
  type StoredMessageStatusDto,
} from "../storage";

/* ─────────────── Estado compartido de la suite ─────────────── */

let harness: HarnessClient;
let gateway: SessionTurnGateway;
/** Contador de ids por prueba (la base es nueva en cada `beforeEach`). */
let idSeq = 0;

const sleep = (ms: number): Promise<void> =>
  new Promise((resolve) => setTimeout(resolve, ms));

function nextId(prefix: string): string {
  idSeq += 1;
  return `${prefix}-${idSeq}`;
}

beforeAll(async () => {
  // El primer arranque incluye la construcción del binario (cargo): el
  // límite cubre el build en frío. Un fallo se declara ruidosamente.
  harness = await getHarness();
}, 300_000);

afterAll(() => {
  stopHarness();
});

beforeEach(async () => {
  idSeq = 0;
  const reset = await harness.invoke<{ sessionId: string; epoch: number }>(
    "harness.reset",
    {},
  );
  harness.adoptReset(reset);
  gateway = new SessionTurnGateway(harness, harness.sessionId);
});

/* ─────────────── Ayudantes de la suite ─────────────── */

interface EventLog {
  events: InferenceEventDto[];
  unsubscribe: () => void;
}

/** Suscripción a los eventos de inferencia (debe abrirse ANTES del envío:
 *  el `started` se emite durante la propia admisión). */
function collectEvents(): EventLog {
  const events: InferenceEventDto[] = [];
  const unsubscribe = harness.subscribeEvents((event) => {
    events.push(event);
  });
  return { events, unsubscribe };
}

async function waitForEvent(
  log: EventLog,
  requestId: string,
  predicate: (event: InferenceEventDto) => boolean,
  what: string,
  timeoutMs = 15_000,
): Promise<InferenceEventDto> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const found = log.events.find(
      (event) => event.requestId === requestId && predicate(event),
    );
    if (found !== undefined) return found;
    await sleep(10);
  }
  const seen =
    log.events
      .filter((event) => event.requestId === requestId)
      .map((event) => event.type)
      .join(",") || "(ninguno)";
  throw new Error(`timeout esperando «${what}» de ${requestId}; vistos: ${seen}`);
}

async function waitForTerminal(
  log: EventLog,
  requestId: string,
): Promise<InferenceEventDto> {
  return waitForEvent(
    log,
    requestId,
    (event) =>
      TERMINAL_EVENT_TYPES.includes(
        event.type as (typeof TERMINAL_EVENT_TYPES)[number],
      ),
    "el terminal",
  );
}

interface EngineChunkSpec {
  text?: string;
  reasoning?: string;
  delayMs?: number;
}

async function spawnEngine(engineId: string, scenario: unknown): Promise<void> {
  await harness.invoke("engine.spawn", { engineId, scenario });
}

/** Motor SSE normal: fragmentos + cierre + `[DONE]`. */
async function spawnStreamEngine(
  engineId: string,
  chunks: EngineChunkSpec[],
  options?: {
    meta?: boolean;
    finishReason?: string | null;
    usage?: { promptTokens: number; completionTokens: number } | null;
  },
): Promise<void> {
  await spawnEngine(engineId, {
    kind: "stream",
    meta: options?.meta ?? false,
    chunks,
    finishReason: options?.finishReason ?? "stop",
    usage: options?.usage ?? null,
  });
}

/** Motor SSE que emite los primeros `stallAfter` fragmentos y se queda
 *  bloqueado (generación viva determinista). */
async function spawnStallEngine(
  engineId: string,
  chunks: EngineChunkSpec[],
  stallAfter: number,
): Promise<void> {
  await spawnEngine(engineId, { kind: "stall", chunks, stallAfter });
}

async function createConversation(
  id: string,
  title = "Conversación",
): Promise<void> {
  await harness.invoke("storage.createConversation", {
    id,
    title,
    systemPrompt: null,
    profileId: null,
    modelId: null,
    createdAtMs: 1000,
    updatedAtMs: 1000,
  });
}

interface BeginTurnOptions {
  conversationId: string;
  engineId: string;
  prompt: string;
  /** Historial COMPLETO previo (sin el mensaje actual; se añade solo). */
  history?: ChatMessageInputDto[];
  generation?: number;
  stream?: boolean;
  userId?: string;
  assistantId?: string;
}

/** Arranca un turno con ids únicos de la prueba y el contrato de historial
 *  nuevo (`messages`: historial + turno actual como último `user`). */
async function beginTurn(
  options: BeginTurnOptions,
): Promise<{ requestId: string }> {
  const userId = options.userId ?? nextId("msg-u");
  const assistantId = options.assistantId ?? nextId("msg-a");
  const history: ChatMessageInputDto[] = [
    ...(options.history ?? []),
    { role: "user", content: options.prompt },
  ];
  return gateway.beginTurn({
    engineId: options.engineId,
    generation: options.generation ?? 1,
    conversationId: options.conversationId,
    userMessage: {
      id: userId,
      role: "user",
      content: options.prompt,
      reasoningContent: null,
      status: null,
      requestId: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1000 + idSeq,
    },
    assistantMessage: {
      id: assistantId,
      role: "assistant",
      content: "",
      reasoningContent: null,
      status: "streaming",
      requestId: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1000 + idSeq,
    },
    sendInput: {
      profileId: "perfil-harness",
      messages: history,
      model: "harness-model",
      stream: options.stream ?? true,
    },
  });
}

function finishDto(
  status: StoredMessageStatusDto,
  content: string,
  extra?: Partial<MessageFinishInputDto>,
): MessageFinishInputDto {
  return {
    status,
    content,
    reasoningContent: null,
    requestId: null,
    profileId: null,
    modelId: null,
    finishReason: null,
    error: null,
    usage: null,
    timings: null,
    ...extra,
  };
}

async function readConversation(
  id: string,
): Promise<ConversationWithMessagesDto | null> {
  return harness.invoke<ConversationWithMessagesDto | null>(
    "storage.getConversation",
    { conversationId: id },
  );
}

function assistantsOf(
  conversation: ConversationWithMessagesDto,
): MessageRecordDto[] {
  return conversation.messages.filter(
    (message) => message.role === "assistant",
  );
}

/** Espera el rechazo con el código estable esperado: la operación puede
 *  provenir del cliente fino (`SessionTurnGatewayError`) o directo del
 *  harness (rechazo `{code, message}`); lo que se fija es el código. */
async function expectCode(
  code: string,
  operation: Promise<unknown>,
): Promise<void> {
  try {
    await operation;
  } catch (error) {
    const rejection = error as { code?: unknown };
    expect(rejection.code).toBe(code);
    return;
  }
  throw new Error(`se esperaba el rechazo «${code}», la operación resolvió`);
}

interface TerminalOutcomeRecord {
  requestId: string;
  outcome: string;
}

interface Snapshot {
  epoch: number;
  active: string | null;
  pendingAdmission: string | null;
  unconfirmed: string[];
  reconciliationTicket: number | null;
  finished: string[];
  /** Evidencia positiva del terminal real de cada turno rastreado
   *  (T0.I3.2-E), ordenada por requestId. */
  terminalOutcomes: TerminalOutcomeRecord[];
  engines: number;
}

async function snapshot(): Promise<Snapshot> {
  return harness.invoke<Snapshot>("harness.snapshot", {});
}

/* ─────────────── Escenarios 1-3 ─────────────── */

describe("integración vertical: ciclo de turnos", () => {
  it(
    "conversaciones con múltiples turnos: historial, orden y sellado",
    async () => {
      await createConversation("conv-1");
      await spawnStreamEngine("eng-1", [
        { text: "respuesta-1" },
        { text: "-2" },
        { text: "-3" },
      ]);

      // Turno 1.
      const log1 = collectEvents();
      const turn1 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "uno",
        userId: "msg-u1",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log1, turn1.requestId);
      log1.unsubscribe();
      await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn1.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "respuesta-1-2-3", {
          finishReason: "stop",
          usage: { promptTokens: 5, completionTokens: 7, totalTokens: 12 },
        }),
      });

      // Turno 2: el historial acumula el turno 1 completo.
      const log2 = collectEvents();
      const turn2 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "dos",
        userId: "msg-u2",
        assistantId: "msg-a2",
        history: [
          { role: "user", content: "uno" },
          { role: "assistant", content: "respuesta-1-2-3" },
        ],
      });
      await waitForTerminal(log2, turn2.requestId);
      log2.unsubscribe();
      await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn2.requestId,
        messageId: "msg-a2",
        finish: finishDto("completed", "respuesta-2"),
      });

      // Turno 3.
      const log3 = collectEvents();
      const turn3 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "tres",
        userId: "msg-u3",
        assistantId: "msg-a3",
        history: [
          { role: "user", content: "uno" },
          { role: "assistant", content: "respuesta-1-2-3" },
          { role: "user", content: "dos" },
          { role: "assistant", content: "respuesta-2" },
        ],
      });
      await waitForTerminal(log3, turn3.requestId);
      log3.unsubscribe();
      await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn3.requestId,
        messageId: "msg-a3",
        finish: finishDto("completed", "respuesta-3"),
      });

      // Estado final: 6 mensajes, orden por `seq`, sellado por turno.
      const conversation = await readConversation("conv-1");
      expect(conversation).not.toBeNull();
      const messages = conversation!.messages;
      expect(messages.map((message) => message.seq)).toEqual([1, 2, 3, 4, 5, 6]);
      expect(messages.map((message) => message.role)).toEqual([
        "user",
        "assistant",
        "user",
        "assistant",
        "user",
        "assistant",
      ]);
      expect(messages.map((message) => message.content)).toEqual([
        "uno",
        "respuesta-1-2-3",
        "dos",
        "respuesta-2",
        "tres",
        "respuesta-3",
      ]);
      for (const message of assistantsOf(conversation!)) {
        expect(isTerminalStoredStatus(message.status!)).toBe(true);
      }
      // Sellado: cada asistente lleva el requestId rastreado de su turno.
      const assistants = assistantsOf(conversation!);
      expect(assistants[0].requestId).toBe(turn1.requestId);
      expect(assistants[1].requestId).toBe(turn2.requestId);
      expect(assistants[2].requestId).toBe(turn3.requestId);
      // Métricas reales conservadas (no inventadas).
      expect(assistants[0].usage).toEqual({
        promptTokens: 5,
        completionTokens: 7,
        totalTokens: 12,
      });
      expect(assistants[1].usage).toBeNull();
    },
    60_000,
  );

  it(
    "streaming con contenido y razonamiento separados (eventos y persistencia)",
    async () => {
      await createConversation("conv-1");
      await spawnStreamEngine("eng-1", [
        { reasoning: "pienso" },
        { text: "Hola" },
        { text: " mundo", reasoning: "sigo" },
      ]);

      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log, turn.requestId);
      const deltas = log.events.filter(
        (event): event is Extract<InferenceEventDto, { type: "delta" }> =>
          event.type === "delta" && event.requestId === turn.requestId,
      );
      log.unsubscribe();

      // Separación estructural: cada delta trae lo que el motor dio —ni más
      // ni menos—; el razonamiento NUNCA se fusiona con el contenido.
      expect(deltas).toHaveLength(3);
      expect(deltas[0]).toMatchObject({ reasoningContent: "pienso" });
      expect((deltas[0] as { text?: string }).text).toBeUndefined();
      expect(deltas[1]).toMatchObject({ text: "Hola" });
      expect(
        (deltas[1] as { reasoningContent?: string }).reasoningContent,
      ).toBeUndefined();
      expect(deltas[2]).toMatchObject({ text: " mundo", reasoningContent: "sigo" });

      // Persistencia: contenido y razonamiento íntegros y separados.
      const record = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "Hola mundo", {
          reasoningContent: "pienso sigo",
        }),
      });
      expect(record.content).toBe("Hola mundo");
      expect(record.reasoningContent).toBe("pienso sigo");
    },
    60_000,
  );

  it(
    "persistencia del progreso y del terminal (COALESCE y sobreescritura)",
    async () => {
      await createConversation("conv-1");
      await spawnStreamEngine("eng-1", [
        { text: "parcial", delayMs: 60 },
        { text: " final", delayMs: 60 },
      ]);

      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      // Primer delta recibido: el turno está en vuelo.
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );

      // Progreso parcial escrito por el consumidor mientras genera.
      await harness.invoke("storage.progress", {
        messageId: "msg-a1",
        progress: {
          content: "parcial",
          reasoningContent: null,
          status: "streaming",
          requestId: null,
          profileId: "perfil-progress",
          modelId: null,
          usage: null,
          timings: null,
        },
      });
      let conversation = await readConversation("conv-1");
      let assistant = assistantsOf(conversation!)[0];
      expect(assistant.content).toBe("parcial");
      expect(assistant.profileId).toBe("perfil-progress");
      expect(isTerminalStoredStatus(assistant.status!)).toBe(false);

      // Terminal: el cierre legítimo sobreescribe el contenido parcial y
      // conserva lo que el progreso enlazó (COALESCE del store).
      await waitForTerminal(log, turn.requestId);
      log.unsubscribe();
      const record = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "parcial final", {
          finishReason: "stop",
          usage: { promptTokens: 3, completionTokens: 4, totalTokens: 7 },
        }),
      });
      expect(record.status).toBe("completed");
      expect(record.content).toBe("parcial final");
      expect(record.profileId).toBe("perfil-progress");
      expect(record.usage).toEqual({
        promptTokens: 3,
        completionTokens: 4,
        totalTokens: 7,
      });

      // Un progreso tardío NO puede corromper el terminal (regla del store).
      await expectCode(
        "terminalConflict",
        harness.invoke("storage.progress", {
          messageId: "msg-a1",
          progress: {
            content: "corrupción",
            reasoningContent: null,
            status: "streaming",
            requestId: null,
            profileId: null,
            modelId: null,
            usage: null,
            timings: null,
          },
        }),
      );
      conversation = await readConversation("conv-1");
      expect(assistantsOf(conversation!)[0].content).toBe("parcial final");
    },
    60_000,
  );
});

/* ─────────────── Escenario 4: cancelación ─────────────── */

describe("integración vertical: cancelación", () => {
  it(
    "cancelación antes y durante la generación (clasificación y cierre)",
    async () => {
      await createConversation("conv-1");

      // ANTES de la generación: el motor demora su primer fragmento; la
      // cancelación llega antes de cualquier contenido.
      await spawnStallEngine("eng-tardio", [{ text: "tarde", delayMs: 4000 }], 1);
      const logAntes = collectEvents();
      const turnoAntes = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-tardio",
        prompt: "uno",
        userId: "msg-u1",
        assistantId: "msg-a1",
      });
      const cancelAntes = await gateway.cancelTurn(turnoAntes.requestId);
      expect(cancelAntes.outcome).toBe("cancelled");
      await waitForEvent(
        logAntes,
        turnoAntes.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      // Ningún fragmento llegó a emitirse antes del cierre.
      const deltasAntes = logAntes.events.filter(
        (event) =>
          event.requestId === turnoAntes.requestId && event.type === "delta",
      );
      expect(deltasAntes).toHaveLength(0);
      // Un segundo cancel clasifica `alreadyCompleted` (la petición quedó
      // recordada como terminada).
      const segundoAntes = await gateway.cancelTurn(turnoAntes.requestId);
      expect(segundoAntes.outcome).toBe("alreadyCompleted");
      logAntes.unsubscribe();

      // DURANTE la generación: dos fragmentos recibidos y el motor se queda
      // bloqueado; se cancela con parcial persistido.
      await spawnStallEngine("eng-vivo", [
        { text: "parcial", delayMs: 10 },
        { text: "-uno", delayMs: 10 },
      ], 2);
      const logDurante = collectEvents();
      const turnoDurante = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-vivo",
        prompt: "dos",
        userId: "msg-u2",
        assistantId: "msg-a2",
      });
      await waitForEvent(
        logDurante,
        turnoDurante.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      await harness.invoke("storage.progress", {
        messageId: "msg-a2",
        progress: {
          content: "parcial",
          reasoningContent: null,
          status: "streaming",
          requestId: null,
          profileId: null,
          modelId: null,
          usage: null,
          timings: null,
        },
      });
      const cancelDurante = await gateway.cancelTurn(turnoDurante.requestId);
      expect(cancelDurante.outcome).toBe("cancelled");
      await waitForEvent(
        logDurante,
        turnoDurante.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      logDurante.unsubscribe();

      // Cierre del turno cancelado: legítimo (el worker emitió su terminal).
      const record = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turnoDurante.requestId,
        messageId: "msg-a2",
        finish: finishDto("cancelled", "parcial", {
          error: { code: "cancelacionLocal", message: "cancelado por el usuario" },
        }),
      });
      expect(record.status).toBe("cancelled");
      expect(record.content).toBe("parcial");

      // Consecuencia declarada de la confirmación verificada: la memoria de
      // clasificación expiró de forma consciente → un cancel tardío recibe
      // `requestUnknown` (la exclusión ya se levantó con la confirmación).
      await expectCode("requestUnknown", gateway.cancelTurn(turnoDurante.requestId));
      // Y una petición inexistente también.
      await expectCode("requestUnknown", gateway.cancelTurn("inf-inexistente"));
    },
    60_000,
  );
});

/* ─────────────── Escenario 5: invalidación ─────────────── */

describe("integración vertical: autoridad", () => {
  it(
    "invalidación durante la preparación y tras admitir (cero efectos)",
    async () => {
      await createConversation("conv-1");
      await spawnStallEngine("eng-1", [{ text: "x", delayMs: 20 }], 1);

      // (a) Invalidación ANTES de preparar el turno: el circuito ni se
      // ejecuta; cero filas. El intercalado verdadero (invalidación dentro
      // del circuito) lo demuestra la suite Rust con hilos reales.
      await harness.invoke("authority.invalidate", {});
      await expectCode(
        "authorityInvalidated",
        beginTurn({ conversationId: "conv-1", engineId: "eng-1", prompt: "hola" }),
      );
      let conversation = await readConversation("conv-1");
      expect(conversation!.messages).toHaveLength(0);

      // Generación nueva para el segundo tramo (la autoridad de (a) murió).
      const reset = await harness.invoke<{ sessionId: string; epoch: number }>(
        "harness.reset",
        {},
      );
      harness.adoptReset(reset);
      gateway = new SessionTurnGateway(harness, harness.sessionId);
      await createConversation("conv-1");
      await spawnStreamEngine("eng-1", [{ text: "listo" }]);

      // (b) Turno admitido Y terminado (determinista: se espera el evento
      // terminal del worker); invalidación posterior: la confirmación y el
      // abandono quedan rechazados por la autoridad y el mensaje NO se toca.
      // El intercalado verdadero (invalidación dentro del circuito de
      // preparación) lo demuestra la suite Rust con hilos reales:
      // `invalidacion_concurrente_con_begin_turn_desempata_de_forma_coherente`.
      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log, turn.requestId);
      log.unsubscribe();
      await harness.invoke("authority.invalidate", {});
      await expectCode(
        "authorityInvalidated",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("completed", "listo"),
        }),
      );
      await expectCode(
        "authorityInvalidated",
        gateway.abandonTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
        }),
      );
      // Cero efectos: el mensaje sigue NO terminal sin atribución.
      const conversationB = await readConversation("conv-1");
      const assistant = assistantsOf(conversationB!)[0];
      expect(isTerminalStoredStatus(assistant.status!)).toBe(false);
      expect(assistant.requestId).toBeNull();
    },
    60_000,
  );
});

/* ─────────────── Escenario 6: escritura terminal prematura ─────────────── */

describe("integración vertical: ciclo terminal verificable", () => {
  it(
    "escritura terminal prematura rechazada; legítima tras el terminal",
    async () => {
      await createConversation("conv-1");
      await spawnStreamEngine(
        "eng-1",
        [
          { text: "a", delayMs: 10 },
          { text: "b", delayMs: 700 },
        ],
        { finishReason: "stop" },
      );

      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      // El worker genera (primer delta recibido, segundo en camino).
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );

      // Cierre prematura: par rastreado pero el worker sigue generando.
      await expectCode(
        "terminalWritePremature",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("completed", "a"),
        }),
      );
      // Cero efectos: el mensaje sigue NO terminal y la exclusión mantiene.
      let conversation = await readConversation("conv-1");
      expect(isTerminalStoredStatus(assistantsOf(conversation!)[0].status!)).toBe(false);
      let estado = await snapshot();
      expect(estado.unconfirmed).toContain(turn.requestId);

      // Cuando el motor termina, la MISMA operación confirma.
      await waitForTerminal(log, turn.requestId);
      log.unsubscribe();
      const record = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "ab"),
      });
      expect(record.status).toBe("completed");
      expect(record.requestId).toBe(turn.requestId);
      estado = await snapshot();
      expect(estado.unconfirmed).not.toContain(turn.requestId);
    },
    60_000,
  );
});

/* ────────── Escenarios nuevos de T0.I3.2-E: integridad ────────── */

describe("integración vertical: vínculo al resultado real (I3.2-E)", () => {
  it(
    "el cierre terminal se vincula al desenlace real del worker: contradictorio rechazado, legítimo confirmado",
    async () => {
      await createConversation("conv-1");
      await spawnStreamEngine("eng-1", [{ text: "respuesta real" }]);

      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      // El worker completa de verdad: su terminal REAL es `completed`.
      const terminal = await waitForTerminal(log, turn.requestId);
      expect(terminal.type).toBe("completed");
      log.unsubscribe();

      // Declarar `cancelled` contradice el desenlace real: rechazo SIN
      // escribir (paridad con la evidencia: ni la base ni las huellas se
      // tocan) y el par sigue rastreado (reintentable).
      await expectCode(
        "terminalOutcomeMismatch",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("cancelled", "respuesta real"),
        }),
      );
      let conversation = await readConversation("conv-1");
      expect(
        isTerminalStoredStatus(assistantsOf(conversation!)[0].status!),
      ).toBe(false);
      let estado = await snapshot();
      expect(estado.unconfirmed).toContain(turn.requestId);

      // El cierre con el desenlace REAL confirma (y olvida la evidencia).
      const record = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "respuesta real"),
      });
      expect(record.status).toBe("completed");
      estado = await snapshot();
      expect(estado.unconfirmed).toEqual([]);
      expect(estado.terminalOutcomes).toEqual([]);
    },
    60_000,
  );

  it(
    "el abandono no libera la exclusión mientras el worker genera; tras su terminal el turno recupera",
    async () => {
      await createConversation("conv-1");
      await spawnStallEngine(
        "eng-1",
        [
          { text: "parcial", delayMs: 10 },
          { text: "-nunca", delayMs: 10 },
        ],
        1,
      );

      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      // El consumidor persiste el parcial recibido (el motor se queda
      // bloqueado tras el primer fragmento: el turno sigue en vuelo).
      await harness.invoke("storage.progress", {
        messageId: "msg-a1",
        progress: {
          content: "parcial",
          reasoningContent: null,
          status: "streaming",
          requestId: null,
          profileId: null,
          modelId: null,
          usage: null,
          timings: null,
        },
      });

      // Worker GENERANDO (stall): abandonar liberaría la exclusión de forma
      // indebida → rechazo con cero efectos.
      await expectCode(
        "workerStillGenerating",
        gateway.abandonTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
        }),
      );
      let conversation = await readConversation("conv-1");
      expect(
        isTerminalStoredStatus(assistantsOf(conversation!)[0].status!),
      ).toBe(false);
      let estado = await snapshot();
      expect(estado.unconfirmed).toContain(turn.requestId);

      // Cancelación: el worker emite su terminal y se desmonta; el abandono
      // se admite (veredicto de la re-lectura: NO terminal → liberada).
      await gateway.cancelTurn(turn.requestId);
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      log.unsubscribe();
      const abandon = await gateway.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
      });
      expect(abandon.confirmed).toBe(false);
      expect(abandon.record.status).toBe("streaming");

      // Recuperación honesta: la reconciliación cierra el turno preservando
      // el parcial almacenado.
      const reconciled = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a1",
        interruptedRequestId: turn.requestId,
        outcome: { status: "disconnected", finishReason: null, error: null },
      });
      expect(reconciled.written).toBe(true);
      expect(reconciled.record.status).toBe("disconnected");
      expect(reconciled.record.content).toBe("parcial");
      // Todas las exclusiones liberadas.
      estado = await snapshot();
      expect(estado.unconfirmed).toEqual([]);
      expect(estado.terminalOutcomes).toEqual([]);
    },
    60_000,
  );
});

/* ─────────────── Escenario 7: correlación contradictoria ─────────────── */

describe("integración vertical: correlación", () => {
  it(
    "correlación contradictoria rechazada sin efectos (tres frentes)",
    async () => {
      await createConversation("conv-1");
      await createConversation("conv-2");
      await spawnStreamEngine("eng-1", [{ text: "x" }]);
      // Mensaje ajeno dentro de la propia conversación (para el frente (b)).
      await harness.invoke("storage.appendMessage", {
        conversationId: "conv-1",
        message: {
          id: "msg-ajena",
          role: "assistant",
          content: "ajena",
          reasoningContent: null,
          status: "streaming",
          requestId: null,
          profileId: null,
          modelId: null,
          createdAtMs: 999,
        },
      });

      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        userId: "msg-u1",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log, turn.requestId);
      log.unsubscribe();

      // (a) requestId no rastreado.
      await expectCode(
        "untrackedTurn",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: "inf-999",
          messageId: "msg-a1",
          finish: finishDto("completed", "x"),
        }),
      );
      // (b) messageId ajeno al par rastreado.
      await expectCode(
        "untrackedTurn",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-ajena",
          finish: finishDto("completed", "x"),
        }),
      );
      // (c) conversationId ajena al par rastreado.
      await expectCode(
        "untrackedTurn",
        gateway.confirmTerminalWrite({
          conversationId: "conv-2",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("completed", "x"),
        }),
      );
      // Cero efectos en los tres frentes: el mensaje sigue NO terminal.
      const conversation = await readConversation("conv-1");
      const assistant = assistantsOf(conversation!).find(
        (message) => message.id === "msg-a1",
      )!;
      expect(isTerminalStoredStatus(assistant.status!)).toBe(false);
      // La exclusión del par rastreado sigue intacta.
      const estado = await snapshot();
      expect(estado.unconfirmed).toContain(turn.requestId);

      // (d) Atribución almacenada contradictoria: el progreso enlazó el
      // mensaje a OTRA petición; confirmar con la rastreada se rechaza sin
      // escribir (no se re-atribuye un mensaje ajeno).
      await harness.invoke("storage.progress", {
        messageId: "msg-a1",
        progress: {
          content: null,
          reasoningContent: null,
          status: null,
          requestId: "otra-peticion",
          profileId: null,
          modelId: null,
          usage: null,
          timings: null,
        },
      });
      await expectCode(
        "attributionConflict",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("completed", "x"),
        }),
      );
      const despues = await readConversation("conv-1");
      const trasConflicto = assistantsOf(despues!).find(
        (message) => message.id === "msg-a1",
      )!;
      expect(trasConflicto.requestId).toBe("otra-peticion");
      expect(isTerminalStoredStatus(trasConflicto.status!)).toBe(false);
    },
    60_000,
  );
});

/* ─────────────── Escenario 8: fallos de SQLite y recuperación ─────────────── */

describe("integración vertical: fallos de persistencia", () => {
  it(
    "un fallo de inserción aborta la admisión y deja el turno recuperable",
    async () => {
      await createConversation("conv-a");
      await createConversation("conv-b");
      // Id de mensaje ya ocupado por otra conversación (unicidad global).
      await harness.invoke("storage.appendMessage", {
        conversationId: "conv-a",
        message: {
          id: "msg-colision",
          role: "assistant",
          content: "ocupado",
          reasoningContent: null,
          status: "streaming",
          requestId: null,
          profileId: null,
          modelId: null,
          createdAtMs: 999,
        },
      });
      await spawnStreamEngine("eng-1", [{ text: "x" }]);

      // El segundo insert falla (id ya existe): la admisión se aborta.
      await expectCode(
        "messageIdAlreadyExists",
        beginTurn({
          conversationId: "conv-b",
          engineId: "eng-1",
          prompt: "hola",
          userId: "msg-u-b",
          assistantId: "msg-colision",
        }),
      );
      // Granularidad declarada: el mensaje de usuario quedó persistido
      // (commits separados), el asistente no, y NO hay admisión alguna.
      const convB = await readConversation("conv-b");
      expect(convB!.messages).toHaveLength(1);
      expect(convB!.messages[0].role).toBe("user");
      const estado = await snapshot();
      expect(estado.active).toBeNull();
      expect(estado.unconfirmed).toEqual([]);
      expect(estado.pendingAdmission).toBeNull();

      // Recuperación posterior: un turno con ids frescos funciona.
      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-b",
        engineId: "eng-1",
        prompt: "hola de nuevo",
        userId: "msg-u-c",
        assistantId: "msg-a-c",
      });
      await waitForTerminal(log, turn.requestId);
      log.unsubscribe();
      await gateway.confirmTerminalWrite({
        conversationId: "conv-b",
        requestId: turn.requestId,
        messageId: "msg-a-c",
        finish: finishDto("completed", "x"),
      });
      const finalB = await readConversation("conv-b");
      expect(finalB!.messages.map((message) => message.role)).toEqual([
        "user",
        "user",
        "assistant",
      ]);
      expect(finalB!.messages.map((message) => message.seq)).toEqual([1, 2, 3]);
    },
    60_000,
  );

  it(
    "terminalConflict de otro escritor: el terminal persistido se respeta y el turno queda resuelto",
    async () => {
      await createConversation("conv-1");
      await spawnStallEngine(
        "eng-1",
        [{ text: "parcial", delayMs: 10 }],
        1,
      );
      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );

      // El worker sigue vivo (stall): se cancela y se desmonta ANTES de
      // intentar el cierre (la confirmación exige que el estado del worker
      // permita el cierre: cerrar durante la generación es prematuro).
      await gateway.cancelTurn(turn.requestId);
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      log.unsubscribe();

      // Otro escritor autorizado cierra el mensaje con un terminal DISTINTO.
      await harness.invoke("storage.finish", {
        messageId: "msg-a1",
        finish: {
          status: "failed",
          content: "parcial",
          reasoningContent: null,
          requestId: null,
          profileId: null,
          modelId: null,
          finishReason: null,
          error: { code: "cierre-ajeno", message: "cierre de otro escritor" },
          usage: null,
          timings: null,
        },
      });
      // La confirmación propia choca: el terminal guardado NO se
      // sobrescribe. El estado declarado es el del desenlace REAL del worker
      // (`cancelled`: el vínculo de I3.2-E exige que un cierre terminal no
      // contradiga el resultado real de la inferencia); el conflicto lo
      // produce el terminal AJENO (`failed`) guardado entre medianas.
      await expectCode(
        "terminalConflict",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("cancelled", "parcial"),
        }),
      );
      const conversation = await readConversation("conv-1");
      const assistant = assistantsOf(conversation!)[0];
      expect(assistant.status).toBe("failed");
      expect(assistant.error?.code).toBe("cierre-ajeno");

      // La escritura fallida queda identificable: el abandono resuelve
      // contra la base (el mensaje YA está terminal → confirmada).
      const abandon = await gateway.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
      });
      expect(abandon.confirmed).toBe(true);
      // La exclusión se levantó: la reconciliación es idempotente y NO Pisa
      // el terminal ajeno.
      const reconciled = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a1",
        outcome: { status: "disconnected", finishReason: null, error: null },
      });
      expect(reconciled.written).toBe(false);
      expect(reconciled.record.status).toBe("failed");
    },
    60_000,
  );

  it(
    "cierre inválido → abandono liberado → reconciliación honesta preservando el parcial",
    async () => {
      await createConversation("conv-1");
      await spawnStallEngine(
        "eng-1",
        [
          { text: "parcial", delayMs: 10 },
          { text: "-dos", delayMs: 10 },
        ],
        1,
      );
      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      // Progreso con parcial + razonamiento persistidos.
      await harness.invoke("storage.progress", {
        messageId: "msg-a1",
        progress: {
          content: "parcial",
          reasoningContent: "pienso",
          status: "streaming",
          requestId: null,
          profileId: null,
          modelId: null,
          usage: null,
          timings: null,
        },
      });

      // Se cancela el worker y se desmonta antes de intentar el cierre
      // (cerrar durante la generación es prematuro: el estado del worker
      // debe permitirlo).
      await gateway.cancelTurn(turn.requestId);
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      log.unsubscribe();

      // Cierre inválido (estado NO terminal): el store lo declara; el
      // mensaje no se toca y la exclusión mantiene.
      await expectCode(
        "invalidInput",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("streaming", "parcial"),
        }),
      );

      // Se abandona la escritura fallida.
      const abandon = await gateway.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
      });
      // La escritura falló de verdad: mensaje NO terminal → liberada.
      expect(abandon.confirmed).toBe(false);
      expect(abandon.record.status).toBe("streaming");

      // Recuperación: la reconciliación cierra con el desenlace honesto
      // preservando el parcial almacenado.
      const reconciled = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a1",
        interruptedRequestId: turn.requestId,
        outcome: {
          status: "disconnected",
          finishReason: null,
          error: { code: "recuperacion", message: "cierre de recuperación" },
        },
      });
      expect(reconciled.written).toBe(true);
      expect(reconciled.record.status).toBe("disconnected");
      expect(reconciled.record.content).toBe("parcial");
      expect(reconciled.record.reasoningContent).toBe("pienso");
      expect(reconciled.record.error?.code).toBe("recuperacion");
    },
    60_000,
  );
});

/* ─────────────── Escenario 9: reintentos sin duplicación ─────────────── */

describe("integración vertical: reintentos", () => {
  it(
    "reintentos sin duplicación: fallo→éxito, re-confirmación y begin duplicado",
    async () => {
      await createConversation("conv-1");
      await spawnStreamEngine("eng-1", [{ text: "x" }]);

      // (a) Reintento tras fallo: un cierre inválido falla sin consumir el
      // rastreo; el reintento válido confirma; el mensaje se escribe UNA vez.
      const log1 = collectEvents();
      const turn1 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "uno",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log1, turn1.requestId);
      log1.unsubscribe();
      await expectCode(
        "invalidInput",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn1.requestId,
          messageId: "msg-a1",
          finish: finishDto("streaming", "x"),
        }),
      );
      // El fallo no escribió ni consumió el rastreo: la exclusión mantiene.
      let conversation = await readConversation("conv-1");
      expect(
        isTerminalStoredStatus(assistantsOf(conversation!)[0].status!),
      ).toBe(false);
      let estado = await snapshot();
      expect(estado.unconfirmed).toContain(turn1.requestId);
      // Reintento válido: confirma.
      const record = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn1.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "x"),
      });
      expect(record.status).toBe("completed");

      // (b) Re-confirmación del par verificado: par no rastreado (el
      // rastreo se consumió); el mensaje no se duplica ni se corrompe.
      await expectCode(
        "untrackedTurn",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn1.requestId,
          messageId: "msg-a1",
          finish: finishDto("completed", "x"),
        }),
      );
      conversation = await readConversation("conv-1");
      expect(assistantsOf(conversation!)).toHaveLength(1);
      expect(assistantsOf(conversation!)[0].content).toBe("x");

      // (c) Begin duplicado con inferencia activa: rechazado SIN filas
      // (la reserva de admisión es previa a toda escritura).
      await spawnStallEngine(
        "eng-2",
        [{ text: "vivo", delayMs: 20 }],
        1,
      );
      const log2 = collectEvents();
      const turnoVivo = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-2",
        prompt: "dos",
        userId: "msg-u2",
        assistantId: "msg-a2",
      });
      await waitForEvent(
        log2,
        turnoVivo.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      await expectCode(
        "inferenceActive",
        beginTurn({
          conversationId: "conv-1",
          engineId: "eng-2",
          prompt: "tres",
          userId: "msg-u3",
          assistantId: "msg-a3",
        }),
      );
      log2.unsubscribe();
      // Cero filas del turno rechazado: solo los dos turnos anteriores.
      conversation = await readConversation("conv-1");
      expect(conversation!.messages).toHaveLength(4);
      // Limpieza: se cancela el turno vivo.
      await gateway.cancelTurn(turnoVivo.requestId);
    },
    60_000,
  );
});

/* ─────────────── Escenario 10: reconciliación concurrente ─────────────── */

describe("integración vertical: exclusión de reconciliación", () => {
  it(
    "la exclusión excluye mientras haya estado pendiente; sólo la confirmación o el abandono la levantan",
    async () => {
      await createConversation("conv-1");

      // (a) Escritura terminal esperada sin confirmar: la reconciliación
      // queda fuera (ni el tiempo la levanta).
      await spawnStreamEngine("eng-1", [{ text: "x" }]);
      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log, turn.requestId);
      log.unsubscribe();
      await expectCode(
        "terminalWritePending",
        gateway.reconcileInterruptedTurn({
          conversationId: "conv-1",
          messageId: "msg-a1",
          outcome: { status: "disconnected", finishReason: null, error: null },
        }),
      );

      // (b) La confirmación verificada levanta la exclusión: la
      // reconciliación es idempotente sobre el mensaje ya terminal (no pisa
      // el terminal guardado con un desenlace distinto).
      await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "x"),
      });
      const reconciled = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a1",
        outcome: { status: "disconnected", finishReason: null, error: null },
      });
      expect(reconciled.written).toBe(false);
      expect(reconciled.record.status).toBe("completed");

      // (c) Inferencia activa: la reconciliación queda fuera
      // (`inferenceActive`). Cancelar y abandonar libera la exclusión.
      await spawnStallEngine(
        "eng-2",
        [{ text: "vivo", delayMs: 20 }],
        1,
      );
      const log2 = collectEvents();
      const turnoVivo = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-2",
        prompt: "dos",
        userId: "msg-u2",
        assistantId: "msg-a2",
      });
      await waitForEvent(
        log2,
        turnoVivo.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      await expectCode(
        "inferenceActive",
        gateway.reconcileInterruptedTurn({
          conversationId: "conv-1",
          messageId: "msg-a2",
          outcome: { status: "disconnected", finishReason: null, error: null },
        }),
      );
      await gateway.cancelTurn(turnoVivo.requestId);
      await waitForEvent(
        log2,
        turnoVivo.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      log2.unsubscribe();
      await gateway.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: turnoVivo.requestId,
        messageId: "msg-a2",
      });
      const reconciled2 = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a2",
        outcome: { status: "disconnected", finishReason: null, error: null },
      });
      expect(reconciled2.written).toBe(true);
      expect(reconciled2.record.status).toBe("disconnected");

      // (d) Segunda reconciliación del mismo mensaje: idempotente; un
      // desenlace distinto NO se estampa sobre el guardado.
      const reconciled3 = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a2",
        outcome: { status: "completed", finishReason: null, error: null },
      });
      expect(reconciled3.written).toBe(false);
      expect(reconciled3.record.status).toBe("disconnected");
    },
    60_000,
  );
});

/* ─────────────── Escenario 11: preservación exacta ─────────────── */

describe("integración vertical: recuperación segura", () => {
  it(
    "preservación exacta de la información recuperada (contenido, razonamiento, identidades, metadatos, métricas, orden)",
    async () => {
      await createConversation("conv-1");
      await spawnStallEngine(
        "eng-1",
        [
          { text: "parcial", reasoning: "pienso", delayMs: 10 },
          { text: "-dos", delayMs: 10 },
        ],
        1,
      );
      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        userId: "msg-u1",
        assistantId: "msg-a1",
      });
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      // El consumidor enlaza metadatos y métricas vía progreso (todo se
      // guarda antes de la interrupción).
      await harness.invoke("storage.progress", {
        messageId: "msg-a1",
        progress: {
          content: "parcial",
          reasoningContent: "pienso",
          status: "streaming",
          requestId: "enlace-1",
          profileId: "perfil-1",
          modelId: "modelo-1",
          usage: { promptTokens: 11, completionTokens: 13, totalTokens: 24 },
          timings: {
            promptMs: 100,
            promptPerSecond: 50,
            promptPerTokenMs: 2,
            predictedMs: 200,
            predictedPerSecond: 60,
            predictedPerTokenMs: 3,
          },
        },
      });

      // Interrupción: cancelar el worker y abandonar la escritura (el
      // mensaje queda NO terminal → liberada para la recuperación).
      await gateway.cancelTurn(turn.requestId);
      await waitForEvent(
        log,
        turn.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      log.unsubscribe();
      await gateway.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
      });

      // Reconciliación: el consumidor SÓLO aporta el desenlace; todo lo
      // demás se toma del registro almacenado.
      const reconciled = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a1",
        interruptedRequestId: turn.requestId,
        outcome: {
          status: "disconnected",
          finishReason: "length",
          error: { code: "recuperacion", message: "cierre de recuperación" },
        },
      });
      expect(reconciled.written).toBe(true);
      const record = reconciled.record;
      // Desenlace aplicado.
      expect(record.status).toBe("disconnected");
      expect(record.finishReason).toBe("length");
      expect(record.error).toEqual({
        code: "recuperacion",
        message: "cierre de recuperación",
      });
      // Preservación EXACTA: contenido, razonamiento, identidades,
      // metadatos y métricas del registro (nada se destruye con el cierre).
      expect(record.id).toBe("msg-a1");
      expect(record.conversationId).toBe("conv-1");
      expect(record.seq).toBe(2);
      expect(record.role).toBe("assistant");
      expect(record.content).toBe("parcial");
      expect(record.reasoningContent).toBe("pienso");
      expect(record.requestId).toBe("enlace-1");
      expect(record.profileId).toBe("perfil-1");
      expect(record.modelId).toBe("modelo-1");
      expect(record.usage).toEqual({
        promptTokens: 11,
        completionTokens: 13,
        totalTokens: 24,
      });
      expect(record.timings).toEqual({
        promptMs: 100,
        promptPerSecond: 50,
        promptPerTokenMs: 2,
        predictedMs: 200,
        predictedPerSecond: 60,
        predictedPerTokenMs: 3,
      });
      expect(record.createdAtMs).toBe(1000);
    },
    60_000,
  );
});

/* ─────────────── Escenario 12: sustitución de generación ─────────────── */

describe("integración vertical: sustitución de generación", () => {
  it(
    "sustitución de generación: el turno antiguo se cancela y su cierre sigue siendo legítimo",
    async () => {
      await createConversation("conv-1");
      // Generación 1: turno vivo (stall).
      await spawnStallEngine(
        "eng-1",
        [{ text: "vivo", delayMs: 10 }],
        1,
      );
      const log1 = collectEvents();
      const turnoGen1 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "uno",
        userId: "msg-u1",
        assistantId: "msg-a1",
        generation: 1,
      });
      await waitForEvent(
        log1,
        turnoGen1.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );

      // Generación 2: el reemplazo cancela la antigua (su terminal se emite
      // ANTES de aceptar la nueva) y admite la nueva.
      await spawnStreamEngine("eng-2", [{ text: "nuevo" }]);
      const log2 = collectEvents();
      const turnoGen2 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-2",
        prompt: "dos",
        userId: "msg-u2",
        assistantId: "msg-a2",
        generation: 2,
      });
      await waitForEvent(
        log1,
        turnoGen1.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado de la generación 1",
      );
      await waitForTerminal(log2, turnoGen2.requestId);
      log1.unsubscribe();
      log2.unsubscribe();

      // Generación 1: su worker fue reemplazado (terminal ya emitido): el
      // cierre con `cancelled` es legítimo.
      const recordGen1 = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turnoGen1.requestId,
        messageId: "msg-a1",
        finish: finishDto("cancelled", "vivo"),
      });
      expect(recordGen1.status).toBe("cancelled");
      // Generación 2 completó con normalidad.
      const recordGen2 = await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turnoGen2.requestId,
        messageId: "msg-a2",
        finish: finishDto("completed", "nuevo"),
      });
      expect(recordGen2.status).toBe("completed");

      // Estado final: 4 mensajes en orden, cada asistente sellado con el
      // requestId de SU turno.
      const conversation = await readConversation("conv-1");
      expect(conversation!.messages.map((message) => message.seq)).toEqual([
        1, 2, 3, 4,
      ]);
      const assistants = assistantsOf(conversation!);
      expect(assistants[0].status).toBe("cancelled");
      expect(assistants[0].requestId).toBe(turnoGen1.requestId);
      expect(assistants[1].status).toBe("completed");
      expect(assistants[1].requestId).toBe(turnoGen2.requestId);
      // Las dos exclusiones quedaron levantadas.
      const estado = await snapshot();
      expect(estado.unconfirmed).toEqual([]);
    },
    60_000,
  );
});

/* ─────────────── Escenario 13: liberación de recursos ─────────────── */

describe("integración vertical: liberación de recursos", () => {
  it(
    "liberación de recursos tras errores: exclusión, ventanas y reset",
    async () => {
      await createConversation("conv-1");

      // (a) Escritura fallida: la exclusión MANTIENE (sin escritura
      // verificada no se levanta nada: política conservadora).
      await spawnStreamEngine("eng-1", [{ text: "x" }]);
      const log = collectEvents();
      const turn = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "hola",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log, turn.requestId);
      log.unsubscribe();
      await expectCode(
        "invalidInput",
        gateway.confirmTerminalWrite({
          conversationId: "conv-1",
          requestId: turn.requestId,
          messageId: "msg-a1",
          finish: finishDto("streaming", "x"),
        }),
      );
      let estado = await snapshot();
      expect(estado.unconfirmed).toContain(turn.requestId);

      // (b) Abandono: las dos huellas se olvidan y el rastreo se consume.
      await gateway.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: turn.requestId,
        messageId: "msg-a1",
      });
      estado = await snapshot();
      expect(estado.unconfirmed).toEqual([]);
      expect(estado.finished).toEqual([]);
      expect(estado.active).toBeNull();
      expect(estado.pendingAdmission).toBeNull();

      // (c) Terminal de error del motor (HTTP 500): la petición se registra
      // como terminada y su escritura confirmada libera todo.
      await harness.invoke("engine.spawn", {
        engineId: "eng-fallo",
        scenario: { kind: "fail", status: 500, message: "fallo de prueba" },
      });
      const logFallo = collectEvents();
      const turnoFallo = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-fallo",
        prompt: "fallar",
        userId: "msg-u2",
        assistantId: "msg-a2",
      });
      const terminalFallo = await waitForTerminal(logFallo, turnoFallo.requestId);
      expect(terminalFallo.type).toBe("failed");
      logFallo.unsubscribe();
      await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turnoFallo.requestId,
        messageId: "msg-a2",
        finish: finishDto("failed", "", {
          error: { code: "httpStatus", message: "fallo de prueba" },
        }),
      });
      estado = await snapshot();
      expect(estado.unconfirmed).toEqual([]);
      expect(estado.finished).toEqual([]);

      // (d) Reset: generación nueva con estado completo desde cero (la
      // epoch sube; los eventos tardíos de la generación vieja llevan su
      // epoch vieja y el transporte los descarta).
      const epochAntes = estado.epoch;
      const sessionAntes = gateway.session;
      const reset = await harness.invoke<{ sessionId: string; epoch: number }>(
        "harness.reset",
        {},
      );
      harness.adoptReset(reset);
      gateway = new SessionTurnGateway(harness, harness.sessionId);
      expect(reset.epoch).toBe(epochAntes + 1);
      expect(reset.sessionId).not.toBe(sessionAntes);
      const limpio = await snapshot();
      expect(limpio.epoch).toBe(epochAntes + 1);
      expect(limpio.active).toBeNull();
      expect(limpio.pendingAdmission).toBeNull();
      expect(limpio.unconfirmed).toEqual([]);
      expect(limpio.finished).toEqual([]);
      expect(limpio.reconciliationTicket).toBeNull();
    },
    60_000,
  );
});

/* ─────────────── Escenario 14: ciclo completo integrado ─────────────── */

describe("integración vertical: ciclo completo", () => {
  it(
    "ciclo completo integrado TS→Rust→SQLite: tres turnos, tres desenlaces y estado final exacto",
    async () => {
      await createConversation("conv-1", "Ciclo completo");

      // Turno 1: completado con métricas y razonamiento.
      await spawnStreamEngine(
        "eng-1",
        [
          { reasoning: "pienso", delayMs: 10 },
          { text: "respuesta", delayMs: 10 },
        ],
        {
          meta: true,
          finishReason: "stop",
          usage: { promptTokens: 9, completionTokens: 11 },
        },
      );
      const log1 = collectEvents();
      const turno1 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-1",
        prompt: "uno",
        userId: "msg-u1",
        assistantId: "msg-a1",
      });
      await waitForTerminal(log1, turno1.requestId);
      // Metadatos del motor recibidos por el canal (no se inventan: solo
      // los que el motor informó).
      const meta = log1.events.find(
        (event) =>
          event.requestId === turno1.requestId && event.type === "meta",
      );
      expect(meta).toBeDefined();
      log1.unsubscribe();
      await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turno1.requestId,
        messageId: "msg-a1",
        finish: finishDto("completed", "respuesta", {
          reasoningContent: "pienso",
          finishReason: "stop",
          usage: { promptTokens: 9, completionTokens: 11, totalTokens: 20 },
        }),
      });

      // Turno 2: cancelado durante la generación (parcial conservado).
      await spawnStallEngine(
        "eng-2",
        [
          { text: "parcial-2", delayMs: 10 },
          { text: "-mas", delayMs: 10 },
        ],
        1,
      );
      const log2 = collectEvents();
      const turno2 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-2",
        prompt: "dos",
        userId: "msg-u2",
        assistantId: "msg-a2",
        history: [
          { role: "user", content: "uno" },
          { role: "assistant", content: "respuesta" },
        ],
      });
      await waitForEvent(
        log2,
        turno2.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      await gateway.cancelTurn(turno2.requestId);
      await waitForEvent(
        log2,
        turno2.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      log2.unsubscribe();
      await gateway.confirmTerminalWrite({
        conversationId: "conv-1",
        requestId: turno2.requestId,
        messageId: "msg-a2",
        finish: finishDto("cancelled", "parcial-2", {
          error: { code: "cancelacionLocal", message: "cancelado por el usuario" },
        }),
      });

      // Turno 3: interrumpido (progreso persistido, sin confirmar) →
      // abandono → reconciliación honesta preservando el parcial.
      await spawnStallEngine(
        "eng-3",
        [
          { text: "parcial-3", delayMs: 10 },
          { text: "-mas", delayMs: 10 },
        ],
        1,
      );
      const log3 = collectEvents();
      const turno3 = await beginTurn({
        conversationId: "conv-1",
        engineId: "eng-3",
        prompt: "tres",
        userId: "msg-u3",
        assistantId: "msg-a3",
        history: [
          { role: "user", content: "uno" },
          { role: "assistant", content: "respuesta" },
          { role: "user", content: "dos" },
          { role: "assistant", content: "parcial-2" },
        ],
      });
      await waitForEvent(
        log3,
        turno3.requestId,
        (event) => event.type === "delta",
        "el primer delta",
      );
      await harness.invoke("storage.progress", {
        messageId: "msg-a3",
        progress: {
          content: "parcial-3",
          reasoningContent: null,
          status: "streaming",
          requestId: null,
          profileId: null,
          modelId: null,
          usage: null,
          timings: null,
        },
      });
      await gateway.cancelTurn(turno3.requestId);
      await waitForEvent(
        log3,
        turno3.requestId,
        (event) => event.type === "cancelled",
        "el terminal cancelado",
      );
      log3.unsubscribe();
      await gateway.abandonTerminalWrite({
        conversationId: "conv-1",
        requestId: turno3.requestId,
        messageId: "msg-a3",
      });
      const reconciled = await gateway.reconcileInterruptedTurn({
        conversationId: "conv-1",
        messageId: "msg-a3",
        interruptedRequestId: turno3.requestId,
        outcome: {
          status: "disconnected",
          finishReason: null,
          error: { code: "turnoInterrumpido", message: "motor parado" },
        },
      });
      expect(reconciled.written).toBe(true);

      // Estado final exacto: 6 mensajes en orden, cada uno con su desenlace.
      const conversation = await readConversation("conv-1");
      expect(conversation!.messages.map((message) => message.seq)).toEqual([
        1, 2, 3, 4, 5, 6,
      ]);
      const assistants = assistantsOf(conversation!);
      expect(assistants.map((message) => message.status)).toEqual([
        "completed",
        "cancelled",
        "disconnected",
      ]);
      expect(assistants.map((message) => message.content)).toEqual([
        "respuesta",
        "parcial-2",
        "parcial-3",
      ]);
      expect(assistants[0].reasoningContent).toBe("pienso");
      expect(assistants[0].usage).toEqual({
        promptTokens: 9,
        completionTokens: 11,
        totalTokens: 20,
      });
      expect(assistants[1].error?.code).toBe("cancelacionLocal");
      expect(assistants[2].error?.code).toBe("turnoInterrumpido");
      // Sellado: cada asistente conserva la atribución de su turno.
      expect(assistants[0].requestId).toBe(turno1.requestId);
      expect(assistants[1].requestId).toBe(turno2.requestId);
      // El turno reconciliado nunca fue confirmado por el consumidor: su
      // registro conserva la atribución que tuviera (ninguna aquí).
      expect(assistants[2].requestId).toBeNull();
      // Todas las exclusiones liberadas.
      const estado = await snapshot();
      expect(estado.unconfirmed).toEqual([]);
      expect(estado.finished).toEqual([]);
      expect(estado.active).toBeNull();
    },
    90_000,
  );
});
