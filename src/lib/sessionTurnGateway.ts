/**
 * Puerta de acceso integrada de turnos de sesión — lado TypeScript
 * (T0.I3.2-D).
 *
 * **Cliente fino del contrato del backend.** Desde I3.2-D este módulo ya NO
 * mantiene una implementación paralela del dominio: todas las garantías
 * (autoridad de sesión, reserva de admisión, correlación del par
 * `(requestId, messageId)`, verificación del estado terminal, escritura
 * protegida, reconciliación preservante y liberación de recursos) viven en
 * Rust (`src-tauri/src/engines/chat_ipc/session_gateway.rs`), que es la
 * fuente única de verdad. El espejo TypeScript de I3.2-C (mapa de pares
 * rastreados, conjunto de escrituras sin confirmar, compensación y
 * verificaciones duplicadas aquí) era una duplicación arquitectónica
 * innecesaria y fue eliminado: dos implementaciones de las mismas garantías
 * podrían divergir, y la que manda es una sola.
 *
 * Lo que este módulo SÍ hace:
 *
 * 1. Serializa las operaciones del contrato hacia un `SessionGatewayTransport`
 *    inyectable (la producción lo cablea mediante adaptadores sobre el IPC de
 *    las rutas protegida (`protectedIpc.ts`) y experimental
 *    (`experimentalIpc.ts`); las pruebas de integración, el harness de
 *    pruebas local que ejecuta el Rust REAL —ver `src/testing/`—).
 * 2. Valida las respuestas con guardas tipadas: una respuesta del backend
 *    con forma no reconocida se declara (`malformedResponse`), nunca se
 *    interpreta a ciegas.
 * 3. Traduce los rechazos del contrato a `SessionTurnGatewayError`
 *    conservando su código estable original (los códigos los fija el
 *    backend: `untrackedTurn`, `attributionConflict`,
 *    `terminalWritePremature`, `terminalOutcomeMismatch` (el cierre terminal
 *    no puede contradecir el desenlace real del worker),
 *    `workerStillGenerating` (el abandono no libera la exclusión mientras el
 *    worker genera), `turnOperationPending` (linearización por par: otra
 *    operación sobre el mismo par está en curso), `terminalWritePending`,
 *    `inferenceActive`, `admissionPending`, los del almacén, los de
 *    autoridad…).
 *
 * Estado interno: ninguno de dominio. La única pieza de estado es la
 * identidad de sesión que el backend concedió (se aporta en cada operación
 * porque la autoridad la exige en cada una).
 *
 * **Cableada a producción desde T0.I6** (ruta protegida oficial,
 * predeterminada desde T0.I6-C) y desde T0.I4 (ruta experimental): los
 * adaptadores de cada ruta (`protectedIpc.ts` / `experimentalIpc.ts`) la
 * consumen sobre el IPC real de Tauri, con la resolución del destino desde el
 * supervisor en vez de `engineId` y la credencial de sesión sostenida por
 * Rust (el adaptador la elimina antes de invocar Tauri).
 */

import {
  contextReportOf,
  isChatCancelResult,
  isChatSendAck,
  type ChatCancelResultDto,
  type ContextReportDto,
  type ChatSendInputDto,
} from "./inference";
import {
  isMessageRecordDto,
  type MessageFinishInputDto,
  type MessageRecordDto,
  type NewMessageInputDto,
  type StoredErrorDto,
  type StoredMessageStatusDto,
} from "./storage";

/* ─────────────── Puerto de transporte inyectable ─────────────── */

/**
 * Transporte del contrato: una invocación por operación. El transporte
 * resuelve con el `result` del backend o rechaza con la forma
 * `{code, message}` del rechazo (o con un `Error` de transporte puro).
 *
 * Los eventos de inferencia NO pasan por este puerto: viajan por el canal de
 * eventos del propio transporte (`HarnessClient.subscribeEvents` en el
 * harness; el canal Tauri `basalt://inference` en la producción futura).
 */
export interface SessionGatewayTransport {
  invoke(op: string, params: unknown): Promise<unknown>;
}

/* ─────────────── Tipos públicos del contrato ─────────────── */

/**
 * Entrada de `beginTurn`. El par de mensajes del turno y la petición los
 * aporta el consumidor; `engineId`/`generation` identifican el servicio que
 * atiende (en el harness, el motor de pruebas registrado; en la producción
 * futura, el destino lo resolverá el backend desde el supervisor verificado
 * —el consumidor nunca aporta puerto—).
 */
export interface BeginTurnInput {
  /** Motor de pruebas que atiende (registro interno del harness). */
  engineId: string;
  /** Generación del servicio que atiende (reemplazo por cambio de generación). */
  generation: number;
  /** Conversación destino (debe existir; si no, el backend lo declara). */
  conversationId: string;
  /** Mensaje de usuario del turno (`status` ausente por contrato del store). */
  userMessage: NewMessageInputDto;
  /** Mensaje asistente placeholder: `status` presente y NO terminal. */
  assistantMessage: NewMessageInputDto;
  /** Petición de chat ya construida (perfil, historial, modelo…). */
  sendInput: ChatSendInputDto;
}

/** Resultado de un turno admitido: sólo el `requestId` rastreado por el
 *  backend (el registro persistido del asistente se lee de la conversación). */
export interface BeginTurnResult {
  requestId: string;
  /** Qué se ha enviado de la conversación; ausente si el backend no lo dice. */
  context?: ContextReportDto;
}

/** Entrada de `confirmTerminalWrite`: el par rastreado + el cierre terminal.
 *  El campo `requestId` del DTO de cierre se IGNORA en el backend: sella con
 *  el id rastreado. */
export interface ConfirmTerminalWriteInput {
  conversationId: string;
  requestId: string;
  messageId: string;
  finish: MessageFinishInputDto;
}

/** Desenlace terminal honesto de una reconciliación: sólo el desenlace —ni
 *  contenido, ni métricas, ni atribución— (la preservación de los datos
 *  almacenados es estructural en el backend). */
export interface RecoveredTurnOutcome {
  /** Estado terminal del cierre (el backend lo exige terminal). */
  status: StoredMessageStatusDto;
  /** Motivo de fin declarado (`null` conserva el almacenado). */
  finishReason: string | null;
  /** Error local de recuperación (`null` conserva el almacenado). */
  error: StoredErrorDto | null;
}

/** Entrada de `reconcileInterruptedTurn`. */
export interface ReconcileInterruptedTurnInput {
  conversationId: string;
  /** Mensaje asistente interrumpido (no terminal) a cerrar. */
  messageId: string;
  /** Pista de la petición interrumpida (nunca autoriza ni relaja la
   *  exclusión: la decisión la lee el backend del estado real). */
  interruptedRequestId?: string | null;
  /** Desenlace terminal honesto del turno interrumpido. */
  outcome: RecoveredTurnOutcome;
}

/** Resultado de una reconciliación exitosa. */
export interface ReconciledTurn {
  /** Registro del mensaje tal como quedó en el almacén. */
  record: MessageRecordDto;
  /** `true`: el backend escribió el terminal en esta operación; `false`: el
   *  mensaje ya era terminal (éxito idempotente, sin escritura). */
  written: boolean;
}

/** Entrada de `abandonTerminalWrite`: declara fallida y no reintentada la
 *  escritura terminal de un par rastreado. El backend re-lee la base y
 *  resuelve honestamente (ver `AbandonTerminalWriteResult`). */
export interface AbandonTerminalWriteInput {
  conversationId: string;
  requestId: string;
  messageId: string;
}

/** Desenlace de `abandonTerminalWrite`. */
export interface AbandonTerminalWriteResult {
  /** Registro del mensaje tal como está en el almacén (misma re-lectura que
   *  produjo el veredicto). */
  record: MessageRecordDto;
  /** `true`: la re-lectura encontró el mensaje terminal —la escritura
   *  efectió o un cierre equivalente ya está en la base—: resuelta como
   *  CONFIRMADA. `false`: el mensaje sigue NO terminal —la escritura falló de
   *  verdad—: la exclusión se liberó y la recuperación puede cerrarlo. */
  confirmed: boolean;
}

/* ─────────────── Error del contrato ─────────────── */

/** Rechazo del gateway de turnos: el código lo fija el backend (códigos
 *  estables camelCase de autoridad, almacén, admisión, reconciliación y del
 *  propio gateway); el transporte añade los suyos (`transportFailure`).
 *  `malformedResponse` declara una respuesta del backend con forma no
 *  reconocida por las guardas (regresión de contrato, no se maquilla). */
export class SessionTurnGatewayError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "SessionTurnGatewayError";
    this.code = code;
  }
}

/* ─────────────── Cliente fino ─────────────── */

/**
 * Cliente del contrato de turnos de sesión: serializa, valida y traduce.
 * Toda decisión de dominio la toma el backend Rust; esta clase no duplica
 * ninguna garantía (ni rastreo de pares, ni exclusión, ni compensación, ni
 * verificaciones de preservación: son del gateway).
 */
export class SessionTurnGateway {
  private readonly transport: SessionGatewayTransport;
  private readonly sessionId: string;

  constructor(transport: SessionGatewayTransport, sessionId: string) {
    this.transport = transport;
    this.sessionId = sessionId;
  }

  /** Identidad de sesión que el backend concedió a esta instancia. */
  get session(): string {
    return this.sessionId;
  }

  /** Persiste la intención del turno y admite la inferencia (reserva →
   *  persistir → confirmar bajo autoridad, todo en el backend). Con la
   *  admisión confirmada, el par `(requestId, messageId)` queda rastreado
   *  por el backend: sólo ese par puede confirmar su escritura terminal. */
  async beginTurn(input: BeginTurnInput): Promise<BeginTurnResult> {
    const result = await this.call(
      "turn.begin",
      {
        sessionId: this.sessionId,
        engineId: input.engineId,
        generation: input.generation,
        conversationId: input.conversationId,
        userMessage: input.userMessage,
        assistantMessage: input.assistantMessage,
        sendInput: input.sendInput,
      },
      isChatSendAck,
    );
    const context = contextReportOf(result);
    return { requestId: result.requestId, ...(context === null ? {} : { context }) };
  }

  /** Confirma la escritura terminal de un par rastreado y levanta su
   *  exclusión. El estado del worker debe permitir el cierre (una escritura
   *  prematura se rechaza con `terminalWritePremature` sin escribir). */
  async confirmTerminalWrite(
    input: ConfirmTerminalWriteInput,
  ): Promise<MessageRecordDto> {
    return this.call(
      "turn.confirm",
      {
        sessionId: this.sessionId,
        conversationId: input.conversationId,
        requestId: input.requestId,
        messageId: input.messageId,
        finish: input.finish,
      },
      isMessageRecordDto,
    );
  }

  /** Recupera un turno interrumpido bajo reserva de reconciliación: el
   *  consumidor sólo aporta el desenlace; el cierre se deriva DEL REGISTRO
   *  ALMACENADO (preservación estructural en el backend). */
  async reconcileInterruptedTurn(
    input: ReconcileInterruptedTurnInput,
  ): Promise<ReconciledTurn> {
    const result = await this.call(
      "turn.reconcile",
      {
        sessionId: this.sessionId,
        conversationId: input.conversationId,
        messageId: input.messageId,
        interruptedRequestId: input.interruptedRequestId ?? null,
        outcome: input.outcome,
      },
      isReconciledTurn,
    );
    return { record: result.record, written: result.written };
  }

  /** Cancela una petición en curso (clasificación local del manager:
   *  `cancelled` o `alreadyCompleted`; `requestUnknown` si no existe). */
  async cancelTurn(requestId: string): Promise<ChatCancelResultDto> {
    return this.call(
      "turn.cancel",
      { requestId },
      isChatCancelResult,
    );
  }

  /** Declara fallida y no reintentada la escritura terminal de un par
   *  rastreado: el backend re-lee la base y resuelve honestamente (el
   *  mensaje terminal se resuelve CONFIRMADO; el NO terminal libera la
   *  exclusión y deja el turno recuperable). Cero escrituras. */
  async abandonTerminalWrite(
    input: AbandonTerminalWriteInput,
  ): Promise<AbandonTerminalWriteResult> {
    const result = await this.call(
      "turn.abandon",
      {
        sessionId: this.sessionId,
        conversationId: input.conversationId,
        requestId: input.requestId,
        messageId: input.messageId,
      },
      isAbandonResult,
    );
    return { record: result.record, confirmed: result.confirmed };
  }

  /* ─────────────── Núcleo de invocación validada ─────────────── */

  private async call<T>(
    op: string,
    params: unknown,
    check: (value: unknown) => value is T,
  ): Promise<T> {
    let result: unknown;
    try {
      result = await this.transport.invoke(op, params);
    } catch (rejection) {
      throw asGatewayError(rejection);
    }
    if (!check(result)) {
      throw new SessionTurnGatewayError(
        "malformedResponse",
        `La operación «${op}» devolvió una respuesta con forma no reconocida; ` +
          "no se interpreta a ciegas.",
      );
    }
    return result;
  }
}

/** Traduce un rechazo del transporte: los rechazos del contrato viajan con
 *  su forma `{code, message}` intacta; el resto se declara como fallo de
 *  transporte tipado. */
function asGatewayError(rejection: unknown): SessionTurnGatewayError {
  if (rejection instanceof SessionTurnGatewayError) return rejection;
  if (
    typeof rejection === "object" &&
    rejection !== null &&
    typeof (rejection as { code?: unknown }).code === "string" &&
    typeof (rejection as { message?: unknown }).message === "string"
  ) {
    const { code, message } = rejection as { code: string; message: string };
    return new SessionTurnGatewayError(code, message);
  }
  return new SessionTurnGatewayError(
    "transportFailure",
    `El transporte rechazó la operación sin una forma reconocible: ${String(rejection)}`,
  );
}

/* ─────────────── Guardas de las respuestas compuestas ─────────────── */

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isReconciledTurn(value: unknown): value is ReconciledTurn {
  return (
    isRecord(value) &&
    isMessageRecordDto(value.record) &&
    typeof value.written === "boolean"
  );
}

function isAbandonResult(
  value: unknown,
): value is AbandonTerminalWriteResult {
  return (
    isRecord(value) &&
    isMessageRecordDto(value.record) &&
    typeof value.confirmed === "boolean"
  );
}
