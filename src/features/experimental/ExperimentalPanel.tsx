/**
 * Panel experimental de IPC (T0.I3.3, correcciones T0.I3.3-D) —
 * INFRAESTRUCTURA DE PRUEBAS.
 *
 * **No es producción.** Este panel solo se monta en la ventana experimental
 * (etiqueta `experimental`, creada por Rust bajo la feature `experimental-ipc`).
 * Verifica el mecanismo IPC real de Tauri (React/TS → `invoke` → gateway →
 * SQLite temporal) contra el motor de pruebas local (HTTP/SSE efímero). Nunca
 * lanza un motor real ni toca la base del usuario.
 *
 * Reutiliza el cliente fino del gateway de turnos (`SessionTurnGateway`)
 * sobre el adaptador `ExperimentalIpcTransport`: la credencial de sesión y los
 * campos del harness (`engineId`/`generation`) se eliminan antes de IPC y el
 * destino lo resuelve Rust. Los eventos del turno viajan por un `Channel` de
 * Tauri por petición (sin canal global, sin ACL).
 *
 * **Ciclo de vida del turno (T0.I3.3-D).** Los controles reflejan el estado
 * REAL de la operación: `Iniciar turno` solo sin turno activo; `Cancelar` solo
 * mientras el turno genera y la cancelación no se ha solicitado;
 * `Confirmar terminal`/`Abandonar` solo con desenlace terminal observado y el
 * turno sin resolver; tras confirmar o abandonar, los controles del turno se
 * deshabilitan (una operación duplicada provocaba `untrackedTurn` /
 * `requestUnknown`). Una admisión rechazada CONSERVA el turno anterior (el
 * estado del turno solo cambia con la admisión confirmada). El historial se
 * recarga tras cada operación que puede haber cambiado la base (crear,
 * confirmar, abandonar, reconciliar) y puede refrescarse a mano para verificar
 * el progreso persistido durante el streaming. La reconciliación ofrece los
 * mensajes del asistente REALMENTE recuperables (no terminales) en vez de la
 * selección manual de identificadores. La persistencia incremental del
 * progreso la realiza el backend (`experimental/progress.rs`): este panel solo
 * la OBSERVA (no promete persistencia de fragmentos no confirmados por
 * SQLite).
 */

import { useCallback, useMemo, useRef, useState } from "react";
import {
  Badge,
  Button,
  Card,
  PageHeader,
  Select,
} from "../../components";
import {
  EXPERIMENTAL_INTERNAL_SESSION,
  ExperimentalIpcTransport,
  createTauriExperimentalIpc,
  experimentalConversationCreate,
  experimentalConversationGet,
  experimentalStatus,
  type ExperimentalStatusDto,
} from "../../lib/experimentalIpc";
import {
  SessionTurnGateway,
  type BeginTurnInput,
} from "../../lib/sessionTurnGateway";
import {
  isTerminalEventType,
  type ChatUsageDto,
  type InferenceEventDto,
} from "../../lib/inference";
import { createSecureIdFactory } from "../../lib/ids";
import {
  isTerminalStoredStatus,
  type ConversationWithMessagesDto,
  type MessageFinishInputDto,
  type StoredMessageStatusDto,
} from "../../lib/storage";
import "./experimental.css";

/** Campos del harness que el adaptador ELIMINA antes de IPC (el destino lo
 *  resuelve Rust; aquí nunca se aporta motor, puerto ni generación). */
const STRIPPED_ENGINE_ID = "experimental-stripped";
const STRIPPED_GENERATION = 0;

/** Desenlace terminal de un evento → estado persistido coherente (vínculo
 *  E2: la escritura terminal no puede contradecir el desenlace real). */
function terminalStatus(event: InferenceEventDto): StoredMessageStatusDto {
  switch (event.type) {
    case "completed":
      return "completed";
    case "cancelled":
      return "cancelled";
    case "failed":
      return "failed";
    default:
      return "disconnected";
  }
}

/** Turno en exhibición: el par `(requestId, messageId)` que el backend
 *  rastrea. Solo cambia con una admisión CONFIRMADA (una admisión rechazada
 *  conserva el turno anterior). */
interface DisplayedTurn {
  requestId: string;
  assistantMessageId: string;
  conversationId: string;
}

/** Resolución de un turno: `confirmed` (escritura terminal verificada) o
 *  `abandoned` (abandono declarado; `confirmed: false` deja el mensaje
 *  recuperable). Tras resolver, los controles del turno se deshabilitan. */
interface TurnResolution {
  outcome: "confirmed" | "abandoned";
  confirmed: boolean;
}

export function ExperimentalPanel() {
  const ipc = useRef(createTauriExperimentalIpc()).current;
  const newId = useRef(createSecureIdFactory()).current;

  const [status, setStatus] = useState<ExperimentalStatusDto | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);

  /* ─── Conversaciones experimentales (registro de la sesión) ─── */
  const [conversations, setConversations] = useState<
    Array<{ id: string; title: string }>
  >([]);
  const [selectedConversationId, setSelectedConversationId] = useState<
    string | null
  >(null);
  const [conversation, setConversation] =
    useState<ConversationWithMessagesDto | null>(null);

  const [prompt, setPrompt] = useState("mensaje de prueba del panel experimental");

  /* ─── Turno en exhibición + resolución ─── */
  const [turn, setTurn] = useState<DisplayedTurn | null>(null);
  const [events, setEvents] = useState<InferenceEventDto[]>([]);
  const [cancelRequested, setCancelRequested] = useState(false);
  const [resolution, setResolution] = useState<TurnResolution | null>(null);

  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Guardas de reentrancia SÍNCRONAS: un doble clic dentro del mismo tick no
  // puede lanzar dos operaciones (el estado `busy` se aplica en el siguiente
  // render; estas referencias cortan la duplicación en el propio clic).
  const busyRef = useRef(false);

  // El transporte y el gateway se crean UNA vez: el transporte entrega los
  // eventos de cada turno (Channel por petición) a este callback. Los eventos
  // se correlacionan por `requestId` con el turno en exhibición.
  const transportRef = useRef<ExperimentalIpcTransport | null>(null);
  if (transportRef.current === null) {
    transportRef.current = new ExperimentalIpcTransport(ipc, (event) => {
      setEvents((prev) => [...prev, event]);
    });
  }
  const transport = transportRef.current;
  const gateway = useRef(
    new SessionTurnGateway(transport, EXPERIMENTAL_INTERNAL_SESSION),
  ).current;

  /* ─── Derivados del registro de eventos del turno en exhibición ─── */
  const activeEvents = useMemo(
    () =>
      turn === null
        ? []
        : events.filter((event) => event.requestId === turn.requestId),
    [events, turn],
  );
  const derived = useMemo(() => {
    let content = "";
    let reasoning = "";
    let usage: ChatUsageDto | null = null;
    let finishReason: string | null = null;
    let terminal: InferenceEventDto | null = null;
    for (const event of activeEvents) {
      switch (event.type) {
        case "delta":
          if (event.text !== undefined) content += event.text;
          if (event.reasoningContent !== undefined) {
            reasoning += event.reasoningContent;
          }
          break;
        case "result":
          content = event.content;
          reasoning = event.reasoningContent ?? "";
          usage = event.usage;
          finishReason = event.finishReason;
          break;
        case "metrics":
          usage = event.usage ?? usage;
          break;
        case "finish":
          finishReason = event.reason;
          break;
        default:
          if (isTerminalEventType(event.type)) terminal = event;
          break;
      }
    }
    return { content, reasoning, usage, finishReason, terminal };
  }, [activeEvents]);
  const terminal = derived.terminal;

  /* ─── Fases del ciclo de vida del turno (estado REAL de la operación) ─── */
  const turnActive = turn !== null && resolution === null;
  const streaming = turnActive && terminal === null;
  const terminalPhase = turnActive && terminal !== null;
  // Operaciones incompatibles pendientes: admisión en vuelo (busy), turno
  // generando o desenlace sin resolver. Sin ellas, se pueden crear y
  // seleccionar conversaciones.
  const pendingOperations = busy || turnActive;
  const canBegin =
    !busy && (turn === null || resolution !== null) && selectedConversationId !== null;
  const canCancel = streaming && !cancelRequested && !busy;
  const canConfirm = terminalPhase && !busy;
  const canAbandon = terminalPhase && !busy;
  // Mensajes del asistente REALMENTE recuperables: no terminales. El mensaje
  // del turno en exhibición se excluye mientras el turno esté activo (su
  // worker puede seguir generando; la reconciliación sería incompatible).
  const recoverableMessages = useMemo(() => {
    if (conversation === null) return [];
    return conversation.messages.filter((message) => {
      if (message.role !== "assistant") return false;
      if (message.status === null || isTerminalStoredStatus(message.status)) {
        return false;
      }
      if (
        turnActive &&
        turn !== null &&
        message.id === turn.assistantMessageId
      ) {
        return false;
      }
      return true;
    });
  }, [conversation, turnActive, turn]);

  const reportError = useCallback((err: unknown): void => {
    if (typeof err === "object" && err !== null && "code" in err && "message" in err) {
      const { code, message } = err as { code: string; message: string };
      setError(`${code}: ${message}`);
    } else {
      setError(String(err));
    }
  }, []);

  const refreshStatus = useCallback(async (): Promise<void> => {
    setStatusError(null);
    try {
      setStatus(await experimentalStatus(ipc));
    } catch (err) {
      setStatusError(err instanceof Error ? err.message : String(err));
    }
  }, [ipc]);

  // Carga inicial del estado declarado (lectura, no requiere autoridad).
  const loadedRef = useRef(false);
  if (!loadedRef.current) {
    loadedRef.current = true;
    void refreshStatus();
  }

  /** Recarga el historial de una conversación (la base es la verdad: se
   *  recarga tras cada operación que puede haberla cambiado y a mano para
   *  verificar el progreso persistido durante el streaming). */
  const loadConversation = useCallback(
    async (conversationId: string): Promise<void> => {
      const loaded = await experimentalConversationGet(ipc, conversationId);
      setConversation(loaded);
    },
    [ipc],
  );

  const handleCreateConversation = useCallback(async (): Promise<void> => {
    if (busyRef.current || pendingOperations) return;
    busyRef.current = true;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const id = newId();
      const now = Date.now();
      const title = `Conversación experimental ${id.slice(0, 8)}`;
      const record = await experimentalConversationCreate(ipc, {
        id,
        title,
        systemPrompt: null,
        profileId: null,
        modelId: null,
        createdAtMs: now,
        updatedAtMs: now,
      });
      setConversations((prev) => [...prev, { id: record.id, title }]);
      setSelectedConversationId(record.id);
      setConversation(null);
      // Conversión nueva: el turno anterior (si lo había) ya no se exhibe.
      setTurn(null);
      setEvents([]);
      setCancelRequested(false);
      setResolution(null);
      await loadConversation(record.id);
      setNotice(`Conversación «${record.id}» creada en la base temporal.`);
    } catch (err) {
      reportError(err);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [ipc, newId, loadConversation, pendingOperations, reportError]);

  const handleSelectConversation = useCallback(
    async (conversationId: string): Promise<void> => {
      if (busyRef.current || pendingOperations) return;
      if (conversationId === selectedConversationId) return;
      busyRef.current = true;
      setBusy(true);
      setError(null);
      setNotice(null);
      try {
        setSelectedConversationId(conversationId);
        setConversation(null);
        // El turno anterior pertenece a otra conversación: deja de exhibirse.
        setTurn(null);
        setEvents([]);
        setCancelRequested(false);
        setResolution(null);
        await loadConversation(conversationId);
      } catch (err) {
        reportError(err);
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [loadConversation, pendingOperations, reportError, selectedConversationId],
  );

  const handleRefreshHistory = useCallback(async (): Promise<void> => {
    if (busyRef.current || selectedConversationId === null) return;
    busyRef.current = true;
    setBusy(true);
    setError(null);
    try {
      await loadConversation(selectedConversationId);
      setNotice("Historial recargado desde la base temporal.");
    } catch (err) {
      reportError(err);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [loadConversation, reportError, selectedConversationId]);

  const handleBeginTurn = useCallback(async (): Promise<void> => {
    if (busyRef.current || !canBegin || selectedConversationId === null) {
      return;
    }
    busyRef.current = true;
    setBusy(true);
    setError(null);
    setNotice(null);
    const assistantId = newId();
    const now = Date.now();
    const input: BeginTurnInput = {
      // Campos del harness: el adaptador los elimina (destino lo resuelve Rust).
      engineId: STRIPPED_ENGINE_ID,
      generation: STRIPPED_GENERATION,
      conversationId: selectedConversationId,
      userMessage: {
        id: newId(),
        role: "user",
        content: prompt,
        reasoningContent: null,
        status: null,
        requestId: null,
        profileId: null,
        modelId: null,
        createdAtMs: now,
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
        createdAtMs: now,
      },
      sendInput: {
        // El destino es SIEMPRE el motor de pruebas local (T0.I3.3-A:
        // aislamiento completo): el adaptador elimina `profileId` antes de
        // IPC y Rust resuelve el puerto; aquí nunca se aporta destino.
        profileId: "",
        messages: [{ role: "user", content: prompt }],
        model: null,
        stream: true,
      },
    };
    try {
      const result = await gateway.beginTurn(input);
      // La admisión se CONFIRMÓ: el turno en exhibición pasa al nuevo (los
      // eventos se correlacionan por `requestId`; una admisión rechazada no
      // llega hasta aquí y conserva el turno anterior intacto).
      setTurn({
        requestId: result.requestId,
        assistantMessageId: assistantId,
        conversationId: selectedConversationId,
      });
      setCancelRequested(false);
      setResolution(null);
      setEvents((prev) =>
        prev.filter((event) => event.requestId === result.requestId),
      );
      setNotice(
        `Turno admitido (requestId ${result.requestId}); esperando eventos.`,
      );
    } catch (err) {
      // Admisión rechazada: el turno anterior se CONSERVA (ni su vista, ni su
      // estado: la reserva del backend es previa a toda escritura).
      reportError(err);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [canBegin, gateway, newId, prompt, reportError, selectedConversationId]);

  const handleCancel = useCallback(async (): Promise<void> => {
    if (busyRef.current || !canCancel || turn === null) return;
    busyRef.current = true;
    setBusy(true);
    setError(null);
    // La cancelación se solicita UNA vez: el botón queda deshabilitado hasta
    // el desenlace (una cancelación duplicada sobre una petición finalizada
    // clasificaba `requestUnknown`).
    setCancelRequested(true);
    try {
      const result = await gateway.cancelTurn(turn.requestId);
      // La interfaz distingue los estados (T0.I3.3-C): cancelar es una
      // SOLICITUD; la finalización EFECTIVA del worker llega con el terminal
      // `cancelled` (que solo se emite tras el desmontaje real) y la
      // disponibilidad para un nuevo turno con la admisión posterior.
      setNotice(
        result.outcome === "cancelled"
          ? "Cancelación SOLICITADA: el worker interrumpe su espera; la finalización efectiva llegará con el terminal «cancelled»."
          : `Cancelación: la petición ya había terminado (clasificación «${result.outcome}»).`,
      );
    } catch (err) {
      // El comando no se completó: la solicitud se puede reintentar.
      setCancelRequested(false);
      reportError(err);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [canCancel, gateway, reportError, turn]);

  const handleConfirm = useCallback(async (): Promise<void> => {
    if (busyRef.current || !canConfirm || turn === null || terminal === null) {
      return;
    }
    const finish: MessageFinishInputDto = {
      status: terminalStatus(terminal),
      content: derived.content,
      reasoningContent: derived.reasoning === "" ? null : derived.reasoning,
      // El gateway sella con el id rastreado: aquí nunca se aporta.
      requestId: null,
      profileId: null,
      modelId: null,
      finishReason: derived.finishReason,
      error:
        terminal.type === "failed"
          ? { code: terminal.code, message: terminal.message }
          : null,
      usage: derived.usage,
      timings: null,
    };
    busyRef.current = true;
    setBusy(true);
    setError(null);
    try {
      const record = await gateway.confirmTerminalWrite({
        conversationId: turn.conversationId,
        requestId: turn.requestId,
        messageId: turn.assistantMessageId,
        finish,
      });
      // Disponibilidad para otro turno (T0.I3.3-C): la escritura terminal
      // verificada levanta la exclusión del par; el turno queda RESUELTO y
      // sus controles se deshabilitan (una confirmación duplicada provocaba
      // `untrackedTurn`).
      setResolution({ outcome: "confirmed", confirmed: true });
      setNotice(
        `Terminal confirmado: mensaje «${record.id}» estado ${record.status}. ` +
          "La ruta está disponible para un nuevo turno.",
      );
      await loadConversation(turn.conversationId);
    } catch (err) {
      reportError(err);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [canConfirm, derived, gateway, loadConversation, reportError, terminal, turn]);

  const handleAbandon = useCallback(async (): Promise<void> => {
    if (busyRef.current || !canAbandon || turn === null) return;
    busyRef.current = true;
    setBusy(true);
    setError(null);
    try {
      const result = await gateway.abandonTerminalWrite({
        conversationId: turn.conversationId,
        requestId: turn.requestId,
        messageId: turn.assistantMessageId,
      });
      // El turno queda RESUELTO (controles deshabilitados: un abandono
      // duplicado provocaba `untrackedTurn`). Con `confirmed: false` el
      // mensaje sigue NO terminal: pasa a la lista de recuperables.
      setResolution({ outcome: "abandoned", confirmed: result.confirmed });
      setNotice(
        result.confirmed
          ? "Abandono: la escritura terminal ya estaba confirmada en la base."
          : "Abandono: el mensaje sigue NO terminal; la exclusión se liberó. Puede reconciliarlo desde la lista de recuperables.",
      );
      // El historial ya NO puede quedar desactualizado tras abandonar: se
      // recarga desde la base.
      await loadConversation(turn.conversationId);
    } catch (err) {
      reportError(err);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [canAbandon, gateway, loadConversation, reportError, turn]);

  const handleReconcile = useCallback(
    async (messageId: string): Promise<void> => {
      if (busyRef.current || selectedConversationId === null) return;
      busyRef.current = true;
      setBusy(true);
      setError(null);
      try {
        const result = await gateway.reconcileInterruptedTurn({
          conversationId: selectedConversationId,
          messageId,
          // El panel conoce el `requestId` del turno abandonado, pero es solo
          // una pista: la exclusión la decide el backend del estado real.
          interruptedRequestId:
            turn !== null && turn.assistantMessageId === messageId
              ? turn.requestId
              : null,
          outcome: {
            status: "disconnected",
            finishReason: null,
            error: {
              code: "recoveredByPanel",
              message: "Desenlace declarado por el panel experimental.",
            },
          },
        });
        setNotice(
          result.written
            ? `Reconciliación: terminal escrito en «${result.record.id}».`
            : `Reconciliación: «${result.record.id}» ya era terminal (sin escritura).`,
        );
        await loadConversation(selectedConversationId);
      } catch (err) {
        reportError(err);
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [gateway, loadConversation, reportError, selectedConversationId, turn],
  );

  const phaseBadge = (() => {
    if (turn === null) return <Badge variant="neutral">sin turno</Badge>;
    if (resolution !== null) {
      return (
        <Badge variant={resolution.outcome === "confirmed" ? "success" : "info"}>
          {resolution.outcome === "confirmed"
            ? "resuelto: confirmado"
            : resolution.confirmed
              ? "resuelto: abandono confirmado"
              : "resuelto: abandono (recuperable)"}
        </Badge>
      );
    }
    if (terminalPhase) return <Badge variant="warning">terminal observado</Badge>;
    if (cancelRequested) return <Badge variant="info">cancelación solicitada</Badge>;
    return <Badge variant="accent" dot>generando</Badge>;
  })();

  return (
    <main className="law-experimental">
      <PageHeader
        title="Panel experimental de IPC"
        description="Infraestructura de pruebas (T0.I3.3): verifica el mecanismo IPC real de Tauri. NO es producción."
      />

      <div className="law-experimental__banner" role="status">
        <Badge variant="warning" dot>
          EXPERIMENTAL
        </Badge>
        <span>
          Base SQLite temporal aislada · motor de pruebas local (HTTP/SSE
          efímero) · nunca se lanza un motor real ni se toca la base del
          usuario · esta ruta no toca ni ofrece persistencia de producción
          (que rige por defecto en la compilación normal vía la ruta
          protegida).
        </span>
      </div>

      {error !== null && (
        <div className="law-experimental__error" role="alert">
          {error}
        </div>
      )}
      {notice !== null && (
        <div className="law-experimental__notice" role="status">
          {notice}
        </div>
      )}

      <Card
        title="Estado declarado de la ruta"
        actions={
          <Button size="sm" onClick={() => void refreshStatus()} disabled={busy}>
            Refrescar
          </Button>
        }
      >
        {statusError !== null ? (
          <p className="law-experimental__muted">
            El estado no pudo leerse: {statusError}
          </p>
        ) : status === null ? (
          <p className="law-experimental__muted">Cargando estado…</p>
        ) : (
          <dl className="law-experimental__status">
            <div>
              <dt>Ruta</dt>
              <dd>{status.route}</dd>
            </div>
            <div>
              <dt>Ventana</dt>
              <dd>{status.windowLabel}</dd>
            </div>
            <div>
              <dt>Entrega de eventos</dt>
              <dd>{status.eventDelivery}</dd>
            </div>
            <div>
              <dt>Documento</dt>
              <dd>
                <Badge
                  variant={
                    status.document === "active"
                      ? "success"
                      : status.document === "invalidated"
                        ? "danger"
                        : "warning"
                  }
                >
                  {status.document}
                </Badge>
              </dd>
            </div>
            <div>
              <dt>URL legítima</dt>
              <dd>{status.legitimateUrl}</dd>
            </div>
            <div>
              <dt>Base {status.storageMode === "persistent" ? "persistente" : "temporal"}</dt>
              <dd>
                {status.dbPath}{" "}
                {status.storageMode === "persistent"
                  ? "(persistente: sobrevive entre ejecuciones)"
                  : "(temporal)"}
              </dd>
            </div>
            <div>
              <dt>Almacenamiento</dt>
              <dd>
                {status.storageAvailable
                  ? `disponible (esquema ${status.storageSchemaVersion ?? "?"})`
                  : `no disponible${status.storageError ? `: ${status.storageError.code}` : ""}`}
              </dd>
            </div>
            <div>
              <dt>Recuperación de arranque (T0.I5)</dt>
              <dd>
                {status.startupRecovery.state === "failed"
                  ? `falló${status.startupRecovery.error ? `: ${status.startupRecovery.error.code}` : ""}`
                  : `${status.startupRecovery.state} · ${status.startupRecovery.reconciledCount} registro(s) procesado(s)`}
              </dd>
            </div>
            <div>
              <dt>Motor de pruebas</dt>
              <dd>
                escenario «{status.testEngine.scenario}» · puerto{" "}
                {status.testEngine.port}
              </dd>
            </div>
          </dl>
        )}
      </Card>

      <Card title="Conversación experimental">
        <div className="law-experimental__row">
          <Button
            variant="primary"
            onClick={() => void handleCreateConversation()}
            disabled={pendingOperations}
          >
            Crear conversación
          </Button>
          {conversations.length > 0 && (
            <div className="law-experimental__select">
              <Select
                label="Conversación"
                value={selectedConversationId ?? ""}
                onValueChange={(value) => void handleSelectConversation(value)}
                disabled={pendingOperations}
                options={conversations.map((item) => ({
                  value: item.id,
                  label: `${item.title} (${item.id.slice(0, 8)}…)`,
                }))}
              />
            </div>
          )}
          {selectedConversationId !== null && (
            <Button
              size="sm"
              onClick={() => void handleRefreshHistory()}
              disabled={busy}
            >
              Actualizar historial
            </Button>
          )}
        </div>
        {selectedConversationId !== null && (
          <p className="law-experimental__muted">
            Conversación vigente: <code>{selectedConversationId}</code>
            {turnActive && " · no se cambia de conversación con un turno activo"}
          </p>
        )}
        {conversation !== null && (
          <div className="law-experimental__messages">
            {conversation.messages.map((message) => (
              <div key={message.id} className="law-experimental__message">
                <div className="law-experimental__message-head">
                  <strong>{message.role}</strong>{" "}
                  <Badge variant="neutral">
                    {message.status ?? "sin estado"}
                  </Badge>{" "}
                  <span className="law-experimental__muted">
                    id <code>{message.id}</code>
                  </span>
                </div>
                <div className="law-experimental__message-body">
                  {message.content === "" ? "(vacío)" : message.content}
                </div>
                {message.role === "assistant" && (
                  <div className="law-experimental__message-meta">
                    {message.reasoningContent !== null && (
                      <div>
                        <strong>Razonamiento persistido:</strong>{" "}
                        {message.reasoningContent === ""
                          ? "(vacío)"
                          : message.reasoningContent}
                      </div>
                    )}
                    <div>
                      requestId:{" "}
                      {message.requestId === null
                        ? "(sin asociar)"
                        : message.requestId}
                      {message.modelId !== null && (
                        <> · modelo: <code>{message.modelId}</code></>
                      )}
                    </div>
                    {message.finishReason !== null && (
                      <div>finishReason: {message.finishReason}</div>
                    )}
                    {message.error !== null && (
                      <div className="law-experimental__message-error">
                        error {message.error.code}: {message.error.message}
                      </div>
                    )}
                    {message.usage !== null && (
                      <div>
                        métricas: {message.usage.promptTokens} prompt ·{" "}
                        {message.usage.completionTokens} completion ·{" "}
                        {message.usage.totalTokens} total
                      </div>
                    )}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </Card>

      <Card title="Turno (motor de pruebas local)">
        <div className="law-experimental__row">
          <input
            className="law-experimental__input"
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder="Mensaje del usuario"
            disabled={busy}
          />
          <Button
            variant="primary"
            onClick={() => void handleBeginTurn()}
            disabled={!canBegin}
          >
            Iniciar turno
          </Button>
          <Button onClick={() => void handleCancel()} disabled={!canCancel}>
            {cancelRequested ? "Cancelación solicitada" : "Cancelar"}
          </Button>
        </div>
        <p className="law-experimental__muted">
          La persistencia incremental del progreso la realiza el backend bajo
          autoridad; el historial recargado muestra lo realmente almacenado.
        </p>

        {turn !== null && (
          <div className="law-experimental__turn-state">
            {phaseBadge}
            <span className="law-experimental__muted">
              requestId <code>{turn.requestId}</code> · mensaje asistente{" "}
              <code>{turn.assistantMessageId}</code>
            </span>
          </div>
        )}

        {activeEvents.length > 0 && (
          <div className="law-experimental__stream">
            <div className="law-experimental__stream-block">
              <strong>Contenido (streaming)</strong>
              <pre>
                {derived.content === "" ? "(sin contenido aún)" : derived.content}
              </pre>
            </div>
            <div className="law-experimental__stream-block">
              <strong>Razonamiento (streaming)</strong>
              <pre>
                {derived.reasoning === "" ? "(sin razonamiento aún)" : derived.reasoning}
              </pre>
            </div>
            {derived.usage !== null && (
              <div className="law-experimental__stream-block">
                <strong>Métricas del motor</strong>
                <div>
                  {derived.usage.promptTokens} prompt ·{" "}
                  {derived.usage.completionTokens} completion ·{" "}
                  {derived.usage.totalTokens} total
                </div>
              </div>
            )}
            <div className="law-experimental__stream-block">
              <strong>Eventos ({activeEvents.length})</strong>
              <pre>{activeEvents.map((e) => e.type).join(", ")}</pre>
            </div>
            {transport.discarded > 0 && (
              <p className="law-experimental__muted">
                Eventos descartados por forma no reconocida: {transport.discarded}
              </p>
            )}
          </div>
        )}

        {terminal !== null && (
          <div className="law-experimental__terminal">
            <Badge
              variant={
                terminal.type === "completed"
                  ? "success"
                  : terminal.type === "failed"
                    ? "danger"
                    : "warning"
              }
            >
              terminal: {terminal.type}
            </Badge>
            {terminal.type === "failed" && (
              // El error de inferencia se muestra COMPLETO (código + mensaje
              // del desenlace real): no basta con el discriminante.
              <div className="law-experimental__message-error" role="alert">
                {terminal.code}: {terminal.message}
              </div>
            )}
            <div className="law-experimental__row">
              <Button
                variant="primary"
                size="sm"
                onClick={() => void handleConfirm()}
                disabled={!canConfirm}
              >
                Confirmar terminal
              </Button>
              <Button size="sm" onClick={() => void handleAbandon()} disabled={!canAbandon}>
                Abandonar
              </Button>
            </div>
          </div>
        )}
      </Card>

      <Card title="Reconciliación de turno interrumpido">
        {recoverableMessages.length === 0 ? (
          <p className="law-experimental__muted">
            {conversation === null
              ? "Crea o selecciona una conversación para ver los mensajes recuperables."
              : "No hay mensajes del asistente recuperables (no terminales) en esta conversación."}
          </p>
        ) : (
          <div className="law-experimental__messages">
            {recoverableMessages.map((message) => (
              <div key={message.id} className="law-experimental__message">
                <div className="law-experimental__message-head">
                  <Badge variant="warning">{message.status ?? "sin estado"}</Badge>{" "}
                  <span className="law-experimental__muted">
                    id <code>{message.id}</code>
                  </span>
                </div>
                <div className="law-experimental__message-body">
                  {message.content === "" ? "(vacío)" : message.content}
                </div>
                <div className="law-experimental__row">
                  <Button
                    size="sm"
                    onClick={() => void handleReconcile(message.id)}
                    disabled={busy}
                  >
                    Reconciliar
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
        <p className="law-experimental__muted">
          La reconciliación solo aporta el desenlace; los datos almacenados se
          preservan estructuralmente en el backend.
        </p>
      </Card>
    </main>
  );
}
