/**
 * Núcleo de integración del AI Workspace con una ruta protegida (T0.I6).
 *
 * # Objeto (ámbito declarado)
 *
 * Conecta la interfaz real de AI Workspace (`ConversationController` +
 * `Workspace`) con la capa IPC protegida de T0 (autoridad de sesión +
 * gateway de turnos + persistencia protegida + recuperación de arranque).
 * Es el núcleo COMPARTIDO por las dos rutas que cablean un turno:
 *
 * - la **ruta experimental** (T0.I4/T0.I5: infraestructura de pruebas con
 *   motor de pruebas local y base SQLite temporal/persistente propia), que
 *   cablea este núcleo con el adaptador experimental
 *   (`lib/experimentalWorkspace.ts`);
 * - la **ruta protegida oficial** (T0.I6: el AI Workspace real sobre el
 *   supervisor de motores, los perfiles y la base SQLite de producción),
 *   que lo cablea con el adaptador protegido (`lib/protectedWorkspace.ts`).
 *
 * La ruta aporta TODO lo específico de su superficie (nombres de comandos,
 * mapeos de argumentos, código de perfil, códigos y desenlaces propios) a
 * través de [`WorkspaceRouteAdapter`]; este núcleo no conoce ninguna de las
 * dos rutas: no duplica garantías (las consume del contrato del backend a
 * través del cliente fino `SessionTurnGateway`) y no las reinventa.
 *
 * # Arquitectura de la integración (una sola fuente de verdad por turno)
 *
 * - **El backend manda en el ciclo de vida del turno**: la admisión, la
 *   correlación del par `(requestId, messageId)`, la escritura terminal, la
 *   recuperación y la exclusión las garantiza el `SessionMutationGateway` de
 *   Rust. El frontend NO duplica ninguna de esas garantías: consume el
 *   contrato a través del cliente fino (`SessionTurnGateway`) sobre el
 *   adaptador de transporte de la ruta.
 * - **El frontend manda en el estado de UI**: el `ConversationController`
 *   (modo memoria) mantiene el árbol de conversaciones, la correlación de
 *   eventos del canal y la máquina de fases del turno, exactamente igual
 *   que en la rama sin ruta. La integración le inyecta un transporte puente
 *   (`InferenceTransport`) cuyo `send` admite el turno por el gateway y
 *   cuyo `cancel` cancela por el gateway, y un observador de arranque de
 *   turno (`turnStartObserver`) que le entrega el contexto EXACTO del turno
 *   (conversación + los dos mensajes) porque el contrato del transporte solo
 *   lleva la petición.
 * - **La persistencia incremental la posee el backend**: el progreso lo
 *   escribe exclusivamente el `TurnProgressPersister` de Rust bajo
 *   autoridad. El frontend NUNCA escribe progreso (no existe ningún comando
 *   de progreso en ninguna ruta) y nunca escribe terminales por su cuenta:
 *   el cierre terminal lo confirma el gateway automáticamente al observarse
 *   el terminal real (ciclo de vida automático: el usuario no introduce ids,
 *   confirmaciones ni credenciales).
 * - **Las lecturas son la vía de verificación**: el historial se recupera
 *   con la lectura de conversación de la ruta (solo lectura) y se
 *   mapea/admite con las piezas puras existentes (`mapStoredConversation` +
 *   `admitHydratedConversation`); lo que la fila declara se presenta tal
 *   cual y los turnos no terminales quedan como candidatos de recuperación.
 *
 * # Ciclo de vida automático del turno (sin intervención del usuario)
 *
 * 1. `sendMessage` del controlador genera los dos mensajes y activa el
 *    turno; el observador captura su contexto.
 * 2. El transporte puente admite el turno por el gateway (`turn.begin`): el
 *    backend persiste ambos mensajes bajo autoridad, reserva la admisión y
 *    arranca el worker contra el destino de la ruta con el persister de
 *    progreso envolviendo el sink.
 * 3. Los eventos llegan por el `Channel` por petición: se reenvían al
 *    controlador (correlación estándar) y el terminal REAL se registra.
 * 4. Al observarse el terminal, la integración CONFIRMA automáticamente la
 *    escritura terminal por el gateway con el estado agregado del mensaje en
 *    memoria (parcial conservado, métricas reales, motivo y error si los
 *    hay). El estado declarado por el terminal coincide con el desenlace
 *    real (vínculo E2 del backend), así que el cierre es legítimo.
 * 5. Si la confirmación FALLA se declara (código + mensaje): el par queda
 *    rastreado sin confirmar y el mensaje puede quedar NO terminal en la
 *    base. La recuperación es una acción explícita (`recoverTurn`): abandono
 *    honesto (cero escrituras, re-lectura de la base) + reconciliación con
 *    el desenlace local declarado; los datos almacenados se preservan
 *    estructuralmente en el backend.
 *
 * Se distinguen los tres estados que la tarea exige no confundir:
 * **cancelación solicitada** (fase `cancelling` del turno / resultado del
 * comando de cancelación), **terminal recibido** (fase terminal del mensaje,
 * solo tras el desmontaje real del worker) y **liberación efectiva**
 * (confirmación terminal verificada: `turnConfirm` en `confirmed` y nueva
 * admisión posible). La emisión de `cancelled` NO demuestra por sí sola la
 * finalización del motor remoto (contrato heredado de cancelación local,
 * declarado por la ruta).
 *
 * # Gestión completa de conversaciones
 *
 * - **Listado, creación, renombrado y borrado persistentes**: SQLite es la
 *   fuente de verdad. El arranque carga el listado almacenado
 *   (`loadStoredConversations`) e hidrata cada conversación en la memoria
 *   (reutilizando el lector de verificación: mapeo → admisión → adopción).
 *   El renombrado y el borrado son mutaciones protegidas por la autoridad
 *   interna de Rust: la base se muta PRIMERO y la memoria solo se actualiza
 *   si el backend confirma.
 * - **Recuperación de arranque automática**: el backend reconcilia
 *   automáticamente los turnos interrumpidos de ejecuciones anteriores; el
 *   listado se lineariza con ella (nunca lee un estado previo a la
 *   reconciliación). El estado declarado de la recuperación
 *   (`route.startupRecovery`) se exhibe tal cual.
 * - **Título**: el de la base es el de la creación o el del último
 *   renombrado. Desde T6 (fase 5) la app crea la conversación al enviar, ya
 *   con el título de su primera pregunta; si la fila existía sin preguntas,
 *   lo guarda `saveTitle`. En la ventana experimental, que crea antes de
 *   escribir, el título derivado del primer mensaje sigue solo en memoria.
 *
 * # Reglas de esta capa
 *
 * - La credencial de sesión nunca viaja por IPC (la sostiene Rust); el
 *   adaptador de la ruta la elimina del contrato.
 * - Ninguna respuesta se asume válida: todo pasa por las guardas existentes
 *   (`isConversationRecordDto`, `isConversationWithMessagesDto`,
 *   `isInferenceEvent`, …); lo que no encaja se declara.
 * - Los errores se declaran con su código estable original (gateway,
 *   almacén, autoridad); no se fabrican códigos ajenos. Los códigos propios
 *   de cada capa de integración los aporta el adaptador de la ruta ( están
 *   prefixados y documentados por ella).
 * - Sin sondeos en segundo plano: el estado de la ruta se lee al arrancar,
 *   bajo demanda y tras las operaciones que pueden haber cambiado la base.
 */

import {
  isTerminalEventType,
  type ChatCancelResultDto,
  type ChatSendAckDto,
  type ChatSendInputDto,
  type InferenceEventDto,
  type InferenceEventSource,
} from "./inference";
import {
  ConversationController,
  type AssistantMessageDto,
  type HistoryVerdict,
  type InferenceTransport,
  type TurnStartContext,
} from "./inferenceController";
import {
  SessionTurnGateway,
  type BeginTurnInput,
  type SessionGatewayTransport,
} from "./sessionTurnGateway";
import {
  RECOVERED_FINISH_REASON,
  RECOVERED_FINISH_STATUS,
} from "./storageReconciliation";
import {
  admitHydratedConversation,
  mapStoredConversation,
  type HydratedConversationDto,
} from "./storageMapping";
import {
  asStorageError,
  type ConversationRecordDto,
  type ConversationSummaryDto,
  type ConversationWithMessagesDto,
  type MessageFinishInputDto,
  type NewConversationInputDto,
  type NewMessageInputDto,
  type StoredMessageStatusDto,
  type StorageCommandErrorDto,
} from "./storage";
import { createSecureIdFactory, type IdFactory } from "./ids";

/* ─────────────── Constantes propias de la integración ─────────────── */

/** Campos del contrato del gateway que el adaptador de la ruta ELIMINA
 *  antes de IPC (el destino lo resuelve Rust; aquí nunca se aporta motor,
 *  puerto ni generación). */
const STRIPPED_ENGINE_ID = "integration-stripped";
const STRIPPED_GENERATION = 0;

/** Título por defecto de una conversación creada desde la integración (el
 *  mismo del controlador en la rama sin ruta). */
const DEFAULT_CONVERSATION_TITLE = "Nueva conversación";

/** Códigos de almacén que declaran persistencia NO disponible (no
 *  recuperables por reintento de lectura): se distinguen de un fallo
 *  transitorio, igual que la hidratación T3. */
const HISTORY_UNAVAILABLE_CODES: readonly string[] = [
  "storageUnavailable",
  "incompatibleSchema",
  "storageOccupied",
  "storageLockUnavailable",
];

/* ─────────────── Tipos públicos del snapshot de la integración ─────────────── */

/** Error declarado por la integración o propagado íntegro del backend. */
export interface WorkspaceDeclaredError {
  code: string;
  message: string;
}

/** Estado declarado de la recuperación de arranque (lo que la ruta hizo con
 *  los turnos interrumpidos de ejecuciones anteriores; espejo del DTO del
 *  backend de cada ruta). */
export interface WorkspaceStartupRecovery {
  /** `pending` (la autoridad aún no se adquirió: la recuperación no ha
   *  empezado) · `running` (en curso) · `done` (terminada) · `failed`
   *  (rechazo declarado). */
  state: string;
  /** Registros procesados por la recuperación (cerrados o ya terminales). */
  reconciledCount: number;
  /** Rechazo declarado (sólo en `failed`): código + mensaje íntegros. */
  error: StorageCommandErrorDto | null;
}

/** Subconjunto MÍNIMO del estado declarado de una ruta que consume este
 *  núcleo (lo satisfacen estructuralmente los DTOs de las dos rutas). */
export interface WorkspaceRouteStatus {
  /** Estado del documento: `inactive`/`pending`/`active`/`invalidated`
   *  (cada ruta declara las suyas). */
  document: string;
  storageAvailable: boolean;
  storageSchemaVersion: number | null;
  storageError: StorageCommandErrorDto | null;
  dbPath: string;
  /** Modo de almacenamiento declarado por la ruta (lo presenta tal cual). */
  storageMode: string;
  startupRecovery: WorkspaceStartupRecovery;
}

/** Estado de recuperación del historial de UNA conversación (lectura de
 *  verificación, solo lectura: la memoria viva manda sobre lo leído). */
export type WorkspaceHistoryEntry =
  /** La fila no existe en la base (lectura confirmada). */
  | { status: "missing" }
  /** Lectura en curso. */
  | { status: "loading" }
  /** Leída y admitida: sin turnos interrumpidos pendientes. */
  | { status: "ready"; messageCount: number }
  /** Leída: conversación vacía confirmada por lectura. */
  | { status: "empty" }
  /** Admisión rechazada (defectos estructurales de la fila): se listan. */
  | { status: "rejected"; defects: string[] }
  /** La fila trae asistentes NO terminales: candidatos de recuperación.
   *  Bloquea nuevos turnos sobre esta conversación hasta resolverlos. */
  | { status: "needsReconciliation"; candidateIds: string[] }
  /** Lectura fallida de forma recuperable. */
  | { status: "error"; error: WorkspaceDeclaredError }
  /** Persistencia no disponible (códigos de almacén no recuperables). */
  | { status: "unavailable"; error: WorkspaceDeclaredError };

/** Candidato de recuperación: mensaje asistente NO terminal declarado por la
 *  última lectura de su conversación (el contenido es el parcial REALMENTE
 *  persistido: la reconciliación lo preserva estructuralmente). */
export interface WorkspaceRecoveryCandidate {
  conversationId: string;
  messageId: string;
  /** Estado persistido leído (no terminal por construcción). */
  status: StoredMessageStatusDto | null;
  /** Parcial persistido (progreso del persister del backend). */
  content: string;
  createdAtMs: number;
  /** `true` si existe un par rastreado cuya confirmación terminal falló: la
   *  recuperación pasa por el abandono honesto antes de reconciliar. */
  hasFailedConfirmPair: boolean;
}

/** Fases del terminal de un turno (espejo de los terminales del contrato de
 *  eventos y de los estados terminales del almacén). */
export type WorkspaceTerminalKind =
  | "completed"
  | "cancelled"
  | "failed"
  | "disconnected";

/** Ciclo de vida de la confirmación terminal AUTOMÁTICA del último turno.
 *  `pending` = terminal recibido, escribiendo el cierre en la base;
 *  `confirmed` = cierre verificado (liberación efectiva: la ruta admite un
 *  nuevo turno); `failed` = cierre rechazado (declared: código + mensaje);
 *  el mensaje puede quedar NO terminal en la base y es recuperable. */
export interface WorkspaceTurnConfirmState {
  conversationId: string;
  requestId: string;
  messageId: string;
  phase: "pending" | "confirmed" | "failed";
  /** Terminal REAL observado (nunca se declara otro). */
  terminal: WorkspaceTerminalKind;
  /** Rechazo declarado del cierre (solo en `failed`); `null` si no hubo. */
  error: WorkspaceDeclaredError | null;
}

/** Snapshot observable de la integración (referencia estable entre
 *  emisiones: seguro para `useSyncExternalStore`). El árbol de conversaciones
 *  y los turnos viven en el `ConversationController` (snapshot propio);
 *  esto es el estado de la RUTA: lectura de estado, carga del listado
 *  almacenado, historial verificado, recuperación y confirmación automática. */
export interface WorkspaceIntegrationSnapshot<TStatus extends WorkspaceRouteStatus> {
  /** Estado declarado de la ruta (`null` = primera lectura sin terminar). */
  route: TStatus | null;
  /** Error de la última lectura de estado (rechazo declarado). */
  routeError: WorkspaceDeclaredError | null;
  /** Hay una lectura de estado en curso. */
  routeLoading: boolean;
  /** Carga del listado de conversaciones almacenadas en curso: el
   *  arranque lista e hidrata las conversaciones de la base. */
  conversationsLoading: boolean;
  /** Error declarado de la última carga del listado almacenado. */
  conversationsError: WorkspaceDeclaredError | null;
  /** Estado de recuperación del historial por conversación. */
  history: Readonly<Record<string, WorkspaceHistoryEntry>>;
  /** Candidatos de recuperación de todas las conversaciones verificadas. */
  recovery: readonly WorkspaceRecoveryCandidate[];
  /** Ciclo de vida de la confirmación automática del último turno. */
  turnConfirm: WorkspaceTurnConfirmState | null;
  /** Último error declarado de una operación (se re-declara en cada intento). */
  lastError: WorkspaceDeclaredError | null;
  /** Hay una operación de escritura en curso (guarda de reentrancia). */
  busy: boolean;
}

/** Identidad de la ruta que cablea el núcleo (la discrimina la UI para sus
 *  derivaciones específicas; el núcleo no ramifica por ella). */
export type WorkspaceRouteKind = "experimental" | "protected";

/** Códigos propios de la capa de integración de una ruta: no son del
 *  backend y así lo declaran. Los del backend (gateway, almacén, autoridad)
 *  se conservan íntegros tal cual llegan. */
export interface WorkspaceIntegrationCodes {
  /** La operación llegó sin el estado que exige (p. ej. recuperación de un
   *  mensaje que no es candidato). */
  notRecoverable: string;
  /** La creación/resolución del turno interno falló (defecto de la propia
   *  integración: el contexto del turno no llegó al transporte). */
  internal: string;
  /** La conversación leída no pudo admitirse en la memoria (desenlace de
   *  admisión inesperado para una fila recién creada). */
  adoptionFailed: string;
}

/** Adaptador de ruta: TODO lo específico de la superficie de cada ruta
 *  (comandos, mapeos, perfil, códigos y desenlaces). El núcleo lo consume
 *  sin conocer la ruta. */
export interface WorkspaceRouteAdapter<TStatus extends WorkspaceRouteStatus> {
  /** Identidad de la ruta (la consume la UI para sus derivaciones). */
  readonly kind: WorkspaceRouteKind;
  /** Placeholder de sesión del cliente fino del gateway (el adaptador lo
   *  ELIMINA antes de IPC: la credencial nunca viaja por IPC). */
  readonly sessionPlaceholder: string;
  /** Etiqueta de la base para los mensajes de la puerta de historial
   *  (declara sobre qué base opera la ruta). */
  readonly baseLabel: string;
  /** Al terminar de leer la lista, ¿se abre sola la conversación más
   *  reciente? La app no lo hace (T6, fase 5): enseña una conversación nueva,
   *  donde quizá ya se está escribiendo. La ventana experimental, sí. */
  readonly opensLatest: boolean;
  /** Códigos propios de la integración de esta ruta. */
  readonly codes: WorkspaceIntegrationCodes;
  /** Desenlace local declarado de la recuperación de un turno interrumpido
   *  (el motor nunca emitió esos valores: el cierre es local y así se
   *  declara). */
  readonly recoveryError: WorkspaceDeclaredError;
  /** Transporte del contrato del gateway (los eventos viajan por el canal
   *  por petición de la ruta; el adaptador los entrega a este callback). */
  createTransport(onEvent: (event: InferenceEventDto) => void): SessionGatewayTransport;
  /** Estado declarado de la ruta (la guarda de forma la valida el
   *  adaptador; el núcleo la consume tal cual). */
  readStatus(): Promise<TStatus>;
  /** Listado de conversaciones almacenadas (orden del store). */
  listConversations(): Promise<ConversationSummaryDto[]>;
  /** Lectura de verificación de una conversación (o `null` declarada). */
  getConversation(conversationId: string): Promise<ConversationWithMessagesDto | null>;
  /** Creación protegida de una conversación. */
  createConversation(input: NewConversationInputDto): Promise<ConversationRecordDto>;
  /** Renombrado protegido (`true` si cambió). */
  renameConversation(conversationId: string, newTitle: string): Promise<boolean>;
  /** Instrucciones de una conversación; `null` = las quita. La ventana
   *  experimental no las tiene. */
  setInstructions?(conversationId: string, instructions: string | null): Promise<boolean>;
  /** Pone a la vista la rama que pasa por un mensaje y la devuelve (T8, fase
   *  1c). La ventana experimental no la tiene. */
  showVersion?(
    conversationId: string,
    messageId: string,
  ): Promise<ConversationWithMessagesDto | null>;
  /** Borrado protegido (idempotente a nivel de fila). */
  deleteConversation(conversationId: string): Promise<boolean>;
  /** Perfil que la ruta estampa en sus turnos, o `null` si no lo declara
   *  (la ruta protegida lo recibe del supervisor: el núcleo no lo fija). */
  routeProfileId(status: TStatus): string | null;
}

/** Error propio de la integración (código prefixado de la ruta + mensaje).
 *  Los rechazos del backend se propagan íntegros (`SessionTurnGatewayError`,
 *  errores del adaptador IPC, errores del almacén): no se re-mapean. */
export class WorkspaceIntegrationError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "WorkspaceIntegrationError";
    this.code = code;
  }
}

/** Traduce un rechazo arbitrario a la forma declarada `{code, message}`,
 *  conservando íntegro el código estable del origen cuando existe. */
function asDeclaredError(rejection: unknown): WorkspaceDeclaredError {
  if (
    typeof rejection === "object" &&
    rejection !== null &&
    typeof (rejection as { code?: unknown }).code === "string" &&
    typeof (rejection as { message?: unknown }).message === "string"
  ) {
    const { code, message } = rejection as { code: string; message: string };
    return { code, message };
  }
  if (typeof rejection === "string") {
    return { code: "ipcRejected", message: rejection };
  }
  return asStorageError(rejection);
}

/** Terminal REAL observado → estado terminal coherente para el cierre
 *  (vínculo E2: la escritura terminal no puede contradecir el desenlace real;
 *  el estado declarado se deriva DEL terminal, jamás se elige). */
function terminalKindOf(event: InferenceEventDto): WorkspaceTerminalKind | null {
  switch (event.type) {
    case "completed":
      return "completed";
    case "cancelled":
      return "cancelled";
    case "failed":
      return "failed";
    case "disconnected":
      return "disconnected";
    default:
      return null;
  }
}

/* ─────────────── Runtime de integración ─────────────── */

/** Estado interno del envío en curso (lo captura el observador de arranque
 *  de turno y lo completa el pipeline de eventos). */
interface InflightSend {
  context: TurnStartContext;
  /** `requestId` del ack del gateway (`null` hasta que resuelve). */
  requestId: string | null;
  /** Terminal REAL ya registrado (atribuido por exclusividad pre-ack o por
   *  coincidencia de `requestId`). */
  terminalEvent: InferenceEventDto | null;
  /** La confirmación automática ya fue programada (una sola vez por envío). */
  confirmScheduled: boolean;
  /** El envío resolvió o rechazó: sin confirmación pendiente de programar. */
  settled: boolean;
}

/** Lectura de historial en vuelo: la epoch con que se despachó. Solo aplica
 *  su resultado si la epoch sigue vigente al resolver (las mutaciones del
 *  frontend elevan la epoch; una lectura despachada antes de una mutación no
 *  puede aplicar resultados obsoletos sobre turnos posteriores). */
interface HistoryFlight {
  epoch: number;
  promise: Promise<void>;
}

/**
 * Runtime de la integración del AI Workspace con una ruta protegida.
 *
 * Posee: el estado de la ruta (lectura declarada), el registro de conversaciones
 * de la sesión (hidratación de verificación), los candidatos de recuperación y
 * el ciclo de vida de la confirmación terminal automática. El árbol de
 * conversaciones y los turnos los posee el `ConversationController` (expuesto
 * como `controller`: la UI lo consume con los hooks existentes).
 *
 * Ciclo de vida: `start()` lee el estado declarado una vez (idempotente,
 * StrictMode-safe); `dispose()` cierra la suscripción de eventos y libera el
 * estado observable. Las escrituras ya en vuelo no son cancelables (el
 * contrato del gateway no tiene `AbortController`): se declaran como tales.
 *
 * **Linearización de las lecturas de historial:** cada conversación lleva una
 * epoch monotónica que se eleva antes de cada mutación que el runtime
 * despacha (arranque de turno, escritura terminal, recuperación) y, cuando la
 * mutación ya escritó, antes de su verificación posterior. Una lectura cuyo
 * resultado se resuelve con una epoch ya elevada se DESCARTA: su snapshot
 * dejó de describir la base vigente. Así una lectura de fondo (verificación
 * tras confirmar/recuperar) nunca pisa el estado de un turno posterior, y la
 * recuperación no puede consolidar en una lectura obsoleta en vuelo. La
 * consolidación single-flight solo une lecturas de la MISMA epoch.
 */
export class WorkspaceIntegrationCore<TStatus extends WorkspaceRouteStatus> {
  readonly controller: ConversationController;

  private readonly adapter: WorkspaceRouteAdapter<TStatus>;
  private readonly gateway: SessionTurnGateway;
  private readonly now: () => number;
  private readonly idFactory: IdFactory;
  private readonly listeners = new Set<() => void>();

  /** Suscriptores del canal de eventos (los alimenta el `Channel` por
   *  petición del adaptador; el controlador es el consumidor principal). */
  private readonly eventListeners = new Set<(event: unknown) => void>();
  /** Envío en curso (contexto capturado por el observador de arranque). */
  private currentSend: InflightSend | null = null;
  /** Pares rastreados cuya confirmación terminal falló (por `messageId`). */
  private readonly failedConfirmPairs = new Map<
    string,
    { conversationId: string; requestId: string; messageId: string }
  >();

  /* ─── Estado observable de la ruta ─── */
  private routeValue: TStatus | null = null;
  private routeErrorValue: WorkspaceDeclaredError | null = null;
  private routeLoading = false;
  private started = false;
  /** Carga del listado almacenado en curso / último error declarado. */
  private conversationsLoadingValue = false;
  private conversationsErrorValue: WorkspaceDeclaredError | null = null;
  private historyValue: Record<string, WorkspaceHistoryEntry> = {};
  private recoveryValue: WorkspaceRecoveryCandidate[] = [];
  private turnConfirmValue: WorkspaceTurnConfirmState | null = null;
  private lastErrorValue: WorkspaceDeclaredError | null = null;
  private busyValue = false;
  /** Single-flight de lecturas de historial por conversación (con su epoch). */
  private readonly historyInFlight = new Map<string, HistoryFlight>();
  /** Epoch de historial por conversación: se eleva antes de cada mutación
   *  que el runtime despacha y, cuando la mutación ya escritó, antes de su
   *  verificación. Une epoch ⇒ lectura vigente; epoch superada ⇒ resultado
   *  obsoleto que se descarta (ver la doc de la clase). */
  private readonly historyEpoch = new Map<string, number>();
  private snapshotValue: WorkspaceIntegrationSnapshot<TStatus>;

  constructor(options: {
    adapter: WorkspaceRouteAdapter<TStatus>;
    now?: () => number;
    idFactory?: IdFactory;
  }) {
    this.adapter = options.adapter;
    this.now = options.now ?? Date.now;
    this.idFactory = options.idFactory ?? createSecureIdFactory();

    // El adaptador entrega los eventos válidos de cada turno (canal por
    // petición) a este callback; los de forma no reconocida los cuenta y
    // descarta (nunca se interpretan).
    const transport = this.adapter.createTransport((event) => {
      this.handleRoutedEvent(event);
    });
    this.gateway = new SessionTurnGateway(
      transport,
      this.adapter.sessionPlaceholder,
    );

    // Puerta de historial: los veredictos reutilizan los códigos existentes
    // de T3 (no se fabrican códigos nuevos). Una conversación SIN entrada
    // declarada no se bloquea (las creadas en esta sesión siguen enviando).
    const historyGate = (conversationId: string): HistoryVerdict | null => {
      const entry = this.historyValue[conversationId];
      if (entry === undefined) return null;
      switch (entry.status) {
        case "loading":
          return {
            code: "historyLoading",
            message:
              "El historial de esta conversación se está leyendo de la base " +
              this.adapter.baseLabel +
              ": espera a que la lectura termine.",
          };
        case "missing":
          return {
            code: "historyRecordMissing",
            message:
              "La lectura de la base declaró que esta conversación no existe; " +
              "no se puede escribir sobre un historial ausente.",
          };
        case "rejected":
          return {
            code: "historyRejected",
            message:
              `La fila leída de esta conversación fue rechazada por la admisión ` +
              `(${entry.defects.join(", ")}): no se admite escribir sobre ella.`,
          };
        case "needsReconciliation":
          return {
            code: "historyNeedsReconciliation",
            message:
              "Esta conversación tiene turnos interrumpidos sin resolver en la " +
              "base " +
              this.adapter.baseLabel +
              ": recupéralos antes de iniciar un nuevo turno.",
          };
        case "error":
          return {
            code: "historyReadFailed",
            message: `La lectura del historial falló (${entry.error.code}): ${entry.error.message}`,
          };
        case "unavailable":
          return {
            code: "historyStorageUnavailable",
            message: `La persistencia ${this.adapter.baseLabel} no está disponible (${entry.error.code}): ${entry.error.message}`,
          };
        default:
          // `ready` / `empty`: historial declarado legible.
          return null;
      }
    };

    this.controller = new ConversationController({
      transport: this.buildBridgeTransport(),
      historyGate,
      // El perfil lo fija la ruta si lo declara (`routeProfileId`) o el
      // supervisor en la ruta protegida (puente de producción). Hasta que
      // exista perfil no hay envío (el controlador lo rechaza: `invalidProfile`,
      // estado que la UI bloquea).
      profileId: null,
      now: this.now,
      idFactory: this.idFactory,
      turnStartObserver: (context) => this.observeTurnStart(context),
    });

    this.snapshotValue = this.buildSnapshot();
  }

  /** Identidad de la ruta que cablea este núcleo (la consume la UI). */
  get routeKind(): WorkspaceRouteKind {
    return this.adapter.kind;
  }

  /* ─── Contrato de store externo (useSyncExternalStore) ─── */

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): WorkspaceIntegrationSnapshot<TStatus> => this.snapshotValue;

  private emit(): void {
    this.snapshotValue = this.buildSnapshot();
    for (const listener of [...this.listeners]) listener();
  }

  private buildSnapshot(): WorkspaceIntegrationSnapshot<TStatus> {
    return {
      route: this.routeValue,
      routeError: this.routeErrorValue,
      routeLoading: this.routeLoading,
      conversationsLoading: this.conversationsLoadingValue,
      conversationsError: this.conversationsErrorValue,
      history: { ...this.historyValue },
      recovery: [...this.recoveryValue],
      turnConfirm: this.turnConfirmValue,
      lastError: this.lastErrorValue,
      busy: this.busyValue,
    };
  }

  /* ─── Ciclo de vida y estado de la ruta ─── */

  /** Arranque de la integración (idempotente: el doble montaje de StrictMode
   *  no lo duplica): lee el estado declarado y —si el almacenamiento está
   *  disponible— carga e hidrata el listado de conversaciones almacenadas.
   *  La UI bloquea el envío hasta que el estado exista (sin él no hay
   *  documento vigente declarado). */
  start(): void {
    if (this.started) return;
    this.started = true;
    void this.startup();
  }

  /** Flujo de arranque: estado declarado → listado almacenado (solo si hay
   *  almacenamiento disponible; sin él la cabecera ya declara el fallo). */
  private async startup(): Promise<void> {
    await this.refreshStatus();
    const route = this.routeValue;
    if (route === null || !route.storageAvailable) return;
    await this.loadStoredConversations();
  }

  /** Carga el listado de conversaciones almacenadas e hidrata cada una en
   *  la memoria. El backend lo lineariza con la recuperación de arranque
   *  (la lista nunca lee un estado previo a la reconciliación automática de
   *  turnos interrumpidos). La hidratación reutiliza el lector de
   *  verificación existente (mapeo → admisión → adopción si la conversación
   *  no vive en memoria; candidatos/defectos/errores se declaran). Al
   *  terminar, en las rutas que abren la última (`opensLatest`), selecciona
   *  la primera conversación admitida del listado si ninguna está activa
   *  (orden del store: la más reciente primero).
   *
   *  Las que ya viven en memoria no se vuelven a leer: una conversación
   *  creada mientras se carga la lista está en uso, y releerla le cerraría el
   *  envío (`historyLoading`). */
  async loadStoredConversations(): Promise<void> {
    if (this.conversationsLoadingValue) return; // single-flight (sin duplicar)
    this.conversationsLoadingValue = true;
    this.conversationsErrorValue = null;
    this.emit();
    try {
      const summaries = await this.adapter.listConversations();
      for (const summary of summaries) {
        if (this.controller.hasConversation(summary.id)) continue;
        await this.verifyHistory(summary.id);
      }
      const snapshot = this.controller.getSnapshot();
      if (
        this.adapter.opensLatest &&
        snapshot.activeConversationId === null &&
        summaries.length > 0
      ) {
        const first = summaries.find((summary) =>
          this.controller.hasConversation(summary.id),
        );
        if (first !== undefined) {
          this.controller.setActiveConversation(first.id);
        }
      }
    } catch (rejection) {
      this.conversationsErrorValue = asDeclaredError(rejection);
    } finally {
      this.conversationsLoadingValue = false;
      this.emit();
    }
  }

  /** Relee el estado declarado (botón «Actualizar» y detección de cambios
   *  del documento). Fija en el controlador el perfil que la ruta declara
   *  (si lo declara: la ruta protegida lo recibe del supervisor). */
  async refreshStatus(): Promise<void> {
    this.routeLoading = true;
    this.emit();
    try {
      const status = await this.adapter.readStatus();
      this.routeValue = status;
      this.routeErrorValue = null;
      // El perfil que la ruta estampa en sus turnos lo DECLARA Rust: el
      // controlador lo usa tal cual (sin duplicar la constante del backend).
      const profileId = this.adapter.routeProfileId(status);
      if (profileId !== null) {
        this.controller.setProfileId(profileId);
      }
    } catch (rejection) {
      this.routeErrorValue = asDeclaredError(rejection);
    } finally {
      this.routeLoading = false;
      this.emit();
    }
  }

  /** Libera la suscripción de eventos y el estado observable. Las escrituras
   *  ya en vuelo no son cancelables (contrato del gateway): se declaran. */
  dispose(): void {
    this.eventListeners.clear();
    this.listeners.clear();
    this.historyInFlight.clear();
    this.currentSend = null;
  }

  /* ─── Transporte puente (InferenceTransport para el controlador) ─── */

  /** Fuente de eventos multiplexada: el canal por petición del adaptador
   *  entrega a UN callback; el controlador se suscribe aquí una sola vez
   *  (igual que en la rama sin ruta con el canal global). */
  private buildBridgeTransport(): InferenceTransport {
    return {
      send: (input: ChatSendInputDto): Promise<ChatSendAckDto> =>
        this.bridgeSend(input),
      cancel: (requestId: string): Promise<ChatCancelResultDto> =>
        this.gateway.cancelTurn(requestId),
      events: {
        subscribe: (onEvent: (event: unknown) => void): (() => void) => {
          this.eventListeners.add(onEvent);
          return () => {
            this.eventListeners.delete(onEvent);
          };
        },
      } satisfies InferenceEventSource,
    };
  }

  /** Observador de arranque de turno (costura T0.I4 del controlador):
   *  captura el contexto EXACTO antes de activar el turno y de enviarlo. */
  private observeTurnStart(context: TurnStartContext): void {
    // Un turno nuevo invalida las lecturas de historial en vuelo: su
    // snapshot es anterior a los dos mensajes que el gateway va a persistir
    // (una lectura de fondo no puede aplicar resultados obsoletos sobre
    // turnos posteriores).
    this.bumpHistoryEpoch(context.conversationId);
    const previous = this.currentSend;
    if (
      previous !== null &&
      !previous.settled &&
      previous.terminalEvent !== null &&
      !previous.confirmScheduled
    ) {
      // Defensivo (inellegible con el controlador: un turno activo bloquea
      // otro arranque): no se pierde una confirmación programable.
      this.scheduleAutoConfirm(previous);
    }
    this.currentSend = {
      context,
      requestId: null,
      terminalEvent: null,
      confirmScheduled: false,
      settled: false,
    };
    // Un turno nuevo reemplaza al anterior en el ciclo de confirmación.
    this.turnConfirmValue = null;
    this.lastErrorValue = null;
  }

  /** `send` del puente: admite el turno por el gateway con el contexto
   *  capturado. El contrato del controlador solo lleva la petición; el par
   *  conversación/mensajes lo aporta el observador (el destino lo resuelve
   *  Rust: el adaptador elimina los campos de harness del contrato). */
  private async bridgeSend(input: ChatSendInputDto): Promise<ChatSendAckDto> {
    const send = this.currentSend;
    if (send === null) {
      throw new WorkspaceIntegrationError(
        this.adapter.codes.internal,
        "El envío llegó al transporte sin contexto de turno: la integración " +
          "no puede admitirlo (defecto interno de la integración).",
      );
    }
    const context = send.context;
    const beginInput: BeginTurnInput = {
      // Campos del contrato del gateway: el adaptador los elimina antes de
      // IPC (el destino lo resuelve Rust).
      engineId: STRIPPED_ENGINE_ID,
      generation: STRIPPED_GENERATION,
      conversationId: context.conversationId,
      userMessage: {
        id: context.userMessage.id,
        role: "user",
        content: context.userMessage.content,
        // Detrás de lo que se ve, aunque la base hubiera guardado algo más.
        follows: { after: context.follows },
        reasoningContent: null,
        status: null,
        requestId: null,
        profileId: null,
        modelId: null,
        createdAtMs: context.userMessage.createdAtMs,
      } satisfies NewMessageInputDto,
      assistantMessage: {
        id: context.assistantMessage.id,
        role: "assistant",
        content: "",
        reasoningContent: null,
        // Placeholder NO terminal (el store lo exige; el turno va en vuelo).
        status: "submitting",
        requestId: null,
        profileId: context.assistantMessage.profileId,
        modelId: null,
        createdAtMs: context.assistantMessage.createdAtMs,
      } satisfies NewMessageInputDto,
      sendInput: {
        // El perfil del turno lo aporta el controlador (lo fija la ruta o el
        // supervisor según la ruta); el adaptador lo conserva o lo elimina
        // según lo que la ruta resuelva.
        profileId: this.controller.profileId ?? "",
        messages: input.messages,
        model: input.model ?? null,
        ...(input.thinking === undefined ? {} : { thinking: input.thinking }),
        ...(input.skills === undefined ? {} : { skills: input.skills }),
        ...(input.apps === undefined ? {} : { apps: input.apps }),
        ...(input.attachments === undefined ? {} : { attachments: input.attachments }),
        stream: input.stream,
      },
    };
    try {
      const result = await this.gateway.beginTurn(beginInput);
      if (this.currentSend === send) {
        send.requestId = result.requestId;
        // Terminal pre-ack (el backend registra el par antes de devolver el
        // ack): si ya se observó, la confirmación puede programarse ya.
        this.scheduleAutoConfirm(send);
      }
      return result;
    } catch (rejection) {
      if (this.currentSend === send) {
        // Admisión rechazada: el gateway no registró par rastreado (o lo
        // compensó como `failed`): NO hay confirmación que programar. El
        // controlador falla el turno con el error íntegro.
        send.settled = true;
      }
      throw rejection;
    }
  }

  /* ─── Pipeline de eventos y confirmación automática ─── */

  /** Evento válido entregado por el canal del turno en curso: se atribuye,
   *  se reenvía a los suscriptores (el controlador lo aplica de forma
   *  síncrona) y, si es el terminal REAL del envío en curso, se registra
   *  para la confirmación automática. */
  private handleRoutedEvent(event: InferenceEventDto): void {
    const send = this.currentSend;
    let recorded = false;
    if (
      send !== null &&
      !send.settled &&
      send.terminalEvent === null &&
      isTerminalEventType(event.type)
    ) {
      // Atribución: con `requestId` conocido, coincidencia estricta; sin él
      // (pre-ack), exclusividad —el backend sostiene UNA sola inferencia y
      // los terminales se emiten exactamente una vez por petición, así que
      // ningún terminal ajeno puede llegar aquí—.
      const attributable =
        send.requestId === null || send.requestId === event.requestId;
      if (attributable) {
        send.terminalEvent = event;
        recorded = true;
      }
    }
    // Reenvío a los suscriptores (el controlador correlaciona y aplica; lo
    // que no cuadra con su turno lo descarta y cuenta, como en la rama sin
    // ruta).
    for (const listener of [...this.eventListeners]) listener(event);
    // La confirmación se programa DESPUÉS del reenvío: el controlador ya
    // aplicó el terminal y el estado en memoria es el agregado final.
    if (recorded && send !== null) this.scheduleAutoConfirm(send);
  }

  private scheduleAutoConfirm(send: InflightSend): void {
    if (send.confirmScheduled || send.terminalEvent === null) return;
    send.confirmScheduled = true;
    void this.autoConfirm(send);
  }

  /** Confirmación terminal AUTOMÁTICA de un turno ya terminalizado: el
   *  usuario no confirma nada a mano. El estado declarado del cierre se
   *  deriva del terminal REAL (vínculo E2) y los datos viajan del agregado en
   *  memoria (parcial conservado, métricas reales, motivo y error si los
   *  hay). Un fallo se DECLARA (par rastreado sin confirmar → mensaje
   *  posiblemente NO terminal → recuperación explícita disponible). */
  private async autoConfirm(send: InflightSend): Promise<void> {
    const terminalEvent = send.terminalEvent;
    if (terminalEvent === null) return;
    const terminal = terminalKindOf(terminalEvent);
    if (terminal === null) return;
    const { conversationId, assistantMessage } = send.context;
    const messageId = assistantMessage.id;
    const requestId = terminalEvent.requestId;

    // La escritura terminal va a cambiar la base: las lecturas de historial
    // en vuelo (y las despachadas antes de que la escritura resuelva) no
    // pueden aplicar resultados obsoletos después.
    this.bumpHistoryEpoch(conversationId);

    this.turnConfirmValue = {
      conversationId,
      requestId,
      messageId,
      phase: "pending",
      terminal,
      error: null,
    };
    this.emit();

    let confirmSucceeded = false;
    try {
      const message = this.findAssistantMessage(conversationId, messageId);
      if (message === null) {
        throw new WorkspaceIntegrationError(
          this.adapter.codes.internal,
          `El mensaje asistente del turno (${messageId}) ya no existe en memoria: ` +
            "la confirmación terminal no tiene agregado que sellar.",
        );
      }
      await this.gateway.confirmTerminalWrite({
        conversationId,
        requestId,
        messageId: message.id,
        finish: this.buildFinishFromMessage(message, terminal),
      });
      confirmSucceeded = true;
      if (this.turnConfirmValue?.messageId === messageId) {
        this.turnConfirmValue = {
          ...this.turnConfirmValue,
          phase: "confirmed",
        };
      }
      // Liberación efectiva demostrada: la base lleva el cierre verificado.
      this.failedConfirmPairs.delete(messageId);
    } catch (rejection) {
      const error = asDeclaredError(rejection);
      this.failedConfirmPairs.set(messageId, { conversationId, requestId, messageId });
      if (this.turnConfirmValue?.messageId === messageId) {
        this.turnConfirmValue = {
          ...this.turnConfirmValue,
          phase: "failed",
          error,
        };
      }
      this.lastErrorValue = {
        code: error.code,
        message: `La confirmación terminal del turno falló: ${error.message}`,
      };
    }
    // Epoch post-escritura: un cierre que EFECTÓ invalida además los
    // snapshots tomados mientras la escritura estaba en vuelo. Un cierre
    // rechazado no cambió la base: no se eleva (esos snapshots siguen
    // siendo válidos y la verificación final los lee de todos modos).
    if (confirmSucceeded) this.bumpHistoryEpoch(conversationId);
    this.emit();
    // Verificación de verdad (solo lectura, de fondo): el rastreador refleja
    // lo que la base declara tras el desenlace (limpio si se confirmó;
    // candidato de recuperación si el mensaje quedó NO terminal). No bloquea
    // el envío siguiente: la conversación ya es utilizable.
    void this.verifyHistory(conversationId, true);
  }

  /** Cierre terminal construido del agregado EN MEMORIA del turno: el
   *  parcial conservado, el razonamiento separado, las métricas reales del
   *  motor (nunca inventadas), el motivo de cierre y el error del terminal.
   *  `requestId`/`profileId` viajan `null`: el gateway sella con el id
   *  rastreado y el COALESCE del store conserva lo que el persister enlazó. */
  private buildFinishFromMessage(
    message: AssistantMessageDto,
    terminal: WorkspaceTerminalKind,
  ): MessageFinishInputDto {
    return {
      status: terminal,
      content: message.content,
      reasoningContent: message.reasoningContent,
      requestId: null,
      profileId: null,
      modelId: message.meta?.model ?? null,
      finishReason: message.finishReason,
      error: message.error,
      usage: message.usage,
      timings: message.timings,
    };
  }

  private findAssistantMessage(
    conversationId: string,
    messageId: string,
  ): AssistantMessageDto | null {
    const snapshot = this.controller.getSnapshot();
    const conversation = snapshot.conversations.find((c) => c.id === conversationId);
    if (conversation === undefined) return null;
    for (const message of conversation.messages) {
      if (message.id === messageId && message.role === "assistant") return message;
    }
    return null;
  }

  /* ─── Conversaciones: creación, selección e historial ─── */

  /** Crea una conversación en la base de la ruta (mutación protegida por la
   *  autoridad interna de Rust) y la admite en la memoria como conversación
   *  vacía CONFIRMADA por la creación. La identidad la genera la fábrica de
   *  ids de la integración (UUID v4 criptográficos: el usuario nunca los
   *  introduce). Un fallo se declara y no deja estado parcial.
   *
   *  Devuelve el id de la conversación creada, o `null` si NO se ha creado
   *  porque hay otra operación en curso (guarda de reentrancia: doble clic).
   *
   *  `ifNoneActive`: solo pasa a ser la activa si al terminar no hay otra. Quien
   *  cambió de conversación mientras se creaba se queda donde está.
   *  `instructions`: las que se escribieron antes de la primera pregunta. */
  async createConversation(
    title?: string,
    {
      ifNoneActive = false,
      instructions = "",
    }: { ifNoneActive?: boolean; instructions?: string } = {},
  ): Promise<string | null> {
    if (this.busyValue) return null;
    this.busyValue = true;
    this.lastErrorValue = null;
    this.emit();
    try {
      const id = this.newId();
      const now = this.now();
      const record = await this.adapter.createConversation({
        id,
        title: title ?? DEFAULT_CONVERSATION_TITLE,
        systemPrompt: instructions === "" ? null : instructions,
        profileId: null,
        modelId: null,
        createdAtMs: now,
        updatedAtMs: now,
      });
      const dto: HydratedConversationDto = {
        id: record.id,
        title: record.title,
        system: record.systemPrompt,
        messages: [],
        createdAtMs: record.createdAtMs,
        updatedAtMs: record.updatedAtMs,
        persisted: true,
        profileId: record.profileId,
        modelId: record.modelId,
        needsReconciliation: [],
        anomalies: [],
      };
      // Epoch actual del id recién creado (0: nunca visto por la memoria).
      const outcome = this.controller.adoptHydratedConversation(
        dto,
        this.controller.conversationEpoch(record.id),
      );
      // «Ya admitida»: la carga de la lista leyó la fila recién escrita antes
      // de que llegara esta respuesta. Está creada: no es un fallo.
      if (outcome !== "adopted" && outcome !== "alreadyAdopted") {
        throw new WorkspaceIntegrationError(
          this.adapter.codes.adoptionFailed,
          `La conversación creada (${record.id}) no pudo admitirse en la memoria ` +
            `(${outcome}): la fila existe en la base pero no entró al árbol vivo.`,
        );
      }
      if (!ifNoneActive || this.controller.getSnapshot().activeConversationId === null) {
        this.controller.setActiveConversation(record.id);
      }
      // Una lectura de esta fila que siga en vuelo (la de la lista) ya no
      // puede cerrar el envío: vacía es lo que la creación acaba de confirmar.
      this.bumpHistoryEpoch(record.id);
      this.setHistoryState(record.id, { status: "empty" });
      return record.id;
    } catch (rejection) {
      this.lastErrorValue = asDeclaredError(rejection);
      this.emit();
      throw rejection instanceof Error
        ? rejection
        : new WorkspaceIntegrationError(
            this.lastErrorValue.code,
            this.lastErrorValue.message,
          );
    } finally {
      this.busyValue = false;
      this.emit();
    }
  }

  /** Renombrado persistente: mutación protegida por la autoridad interna de
   *  Rust. SQLite es la fuente de verdad: primero se renombra la fila en la
   *  base y la memoria solo se actualiza si el backend lo confirma. Un fallo
   *  declarado deja la memoria intacta. La validación del título (vacío,
   *  límites) la hace el store: no se duplica aquí. */
  async renameConversation(conversationId: string, title: string): Promise<void> {
    if (this.busyValue) return; // guarda de reentrancia síncrona (doble clic)
    this.busyValue = true;
    this.lastErrorValue = null;
    this.emit();
    try {
      // El renombrado muta la base: las lecturas de historial en vuelo no
      // pueden aplicar resultados obsoletos después (misma linearización por
      // epoch que el resto de mutaciones del runtime).
      this.bumpHistoryEpoch(conversationId);
      const changed = await this.adapter.renameConversation(
        conversationId,
        title.trim(),
      );
      if (!changed) {
        // Desenlace imposible por contrato del comando (el store rechaza el
        // NotFound con `conversationNotFound`); se declara por si acaso.
        this.lastErrorValue = {
          code: "conversationNotFound",
          message: `La base declaró que la conversación ${conversationId} no existe.`,
        };
        this.emit();
        return;
      }
      // Memoria: el controlador actualiza el título (modo memoria: sin puerto,
      // sin doble escritura —la persistencia la hizo el backend arriba).
      this.controller.renameConversation(conversationId, title.trim());
    } catch (rejection) {
      this.lastErrorValue = asDeclaredError(rejection);
      this.emit();
      throw rejection;
    } finally {
      this.busyValue = false;
      this.emit();
    }
  }

  /** Instrucciones de una conversación (T8, fase 1b): como renombrar, primero
   *  la base y solo entonces la memoria. Vacías = las quita. Devuelve `false`
   *  si hay otra operación en curso: no se han guardado, y quien llama lo dice. */
  async setInstructions(conversationId: string, text: string): Promise<boolean> {
    if (this.busyValue || this.adapter.setInstructions === undefined) return false;
    this.busyValue = true;
    this.lastErrorValue = null;
    this.emit();
    try {
      this.bumpHistoryEpoch(conversationId);
      const instructions = text === "" ? null : text;
      await this.adapter.setInstructions(conversationId, instructions);
      this.controller.setInstructions(conversationId, instructions);
      return true;
    } catch (rejection) {
      this.lastErrorValue = asDeclaredError(rejection);
      throw rejection;
    } finally {
      this.busyValue = false;
      this.emit();
    }
  }

  /** Enseña otra versión de una pregunta (T8, fase 1c): primero la pone a la
   *  vista la base, y la memoria pasa a tener lo que ella devuelve. Devuelve
   *  `false` si hay otra operación en curso o no se puede enseñar. */
  async showVersion(conversationId: string, messageId: string): Promise<boolean> {
    if (
      this.busyValue ||
      this.adapter.showVersion === undefined ||
      this.controller.hasActiveTurnFor(conversationId)
    ) {
      return false;
    }
    this.busyValue = true;
    this.lastErrorValue = null;
    this.emit();
    try {
      this.bumpHistoryEpoch(conversationId);
      const record = await this.adapter.showVersion(conversationId, messageId);
      if (record === null) return false;
      const admission = admitHydratedConversation(mapStoredConversation(record), conversationId);
      return admission.admitted && this.controller.showBranch(admission.conversation);
    } catch (rejection) {
      this.lastErrorValue = asDeclaredError(rejection);
      throw rejection;
    } finally {
      this.busyValue = false;
      this.emit();
    }
  }

  /** Guarda en la base el título que la app pone a una conversación que ya
   *  existía sin preguntas (el controlador lo enseña desde el envío). No es
   *  una acción del usuario: no usa `busy`, así que ni se salta por otra
   *  operación en curso ni bloquea las suyas. Si falla se declara; el título
   *  queda entonces solo en pantalla, hasta reiniciar. */
  async saveTitle(conversationId: string, title: string): Promise<void> {
    try {
      await this.adapter.renameConversation(conversationId, title);
    } catch (rejection) {
      this.lastErrorValue = asDeclaredError(rejection);
      this.emit();
    }
  }

  /** Borrado persistente: mutación protegida por la autoridad interna de
   *  Rust. SQLite es la fuente de verdad: primero se borra la fila (y sus
   *  mensajes, por FK en cascada) en la base y la memoria solo se borra si el
   *  backend lo confirma. La exclusividad del controlador se respeta: una
   *  conversación con inferencia o reconciliación en curso no se borra. La
   *  confirmación de la UI es responsabilidad del frontend. */
  async deleteConversation(conversationId: string): Promise<void> {
    if (this.busyValue) return; // guarda de reentrancia síncrona (doble clic)
    // Exclusividad de la conversación (defensiva: la UI deshabilita el
    // borrado con un turno en curso en ESA conversación).
    if (this.controller.hasActiveTurnFor(conversationId)) {
      const error = {
        code: "inferenceActive",
        message:
          "No se puede eliminar una conversación con inferencia o " +
          "reconciliación en curso.",
      };
      this.lastErrorValue = error;
      this.emit();
      throw new WorkspaceIntegrationError(error.code, error.message);
    }
    this.busyValue = true;
    this.lastErrorValue = null;
    this.emit();
    try {
      // El borrado muta la base: las lecturas de historial en vuelo no pueden
      // aplicar resultados obsoletos después (linearización por epoch).
      this.bumpHistoryEpoch(conversationId);
      await this.adapter.deleteConversation(conversationId);
      // Memoria: el controlador la elimina (modo memoria: sin puerto, sin
      // doble escritura —el borrado de la base ya ocurrió arriba).
      this.controller.deleteConversation(conversationId);
      // Estado de verificación y candidatos de la conversación eliminada:
      // dejan de describir una fila viva.
      const { [conversationId]: _descartado, ...resto } = this.historyValue;
      this.historyValue = resto;
      this.recoveryValue = this.recoveryValue.filter(
        (candidate) => candidate.conversationId !== conversationId,
      );
    } catch (rejection) {
      this.lastErrorValue = asDeclaredError(rejection);
      this.emit();
      throw rejection;
    } finally {
      this.busyValue = false;
      this.emit();
    }
  }

  /** Selecciona una conversación de la memoria y verifica en segundo plano
   *  su historial persistido (solo lectura). Un turno en vuelo NO cambia de
   *  dueño al seleccionar (el controlador lo garantiza): los eventos siguen
   *  correlacionados por `requestId` con SU conversación. */
  selectConversation(conversationId: string): void {
    // Lanza `invalidConversation` si la conversación no existe en memoria
    // (la UI solo lista conversaciones de la memoria).
    this.controller.setActiveConversation(conversationId);
    void this.verifyHistory(conversationId);
  }

  /** Relee el historial persistido de una conversación (verificación del
   *  progreso almacenado durante el streaming y de los desenlaces). */
  refreshHistory(conversationId: string): Promise<void> {
    return this.verifyHistory(conversationId);
  }

  /** Lectura de verificación single-flight por conversación: mapeo y admisión
   *  con las piezas puras existentes; lo declarado se presenta tal cual.
   *
   *  `background` marca las lecturas de VERIFICACIÓN posterior a una operación
   *  (tras confirmar/recuperar un turno): no entran en el estado `loading`
   *  (que bloquea el envío), porque la conversación ya es utilizable y una
   *  re-verificación de fondo no debe competir con la siguiente acción del
   *  usuario. El estado final (`ready`/`empty`/`needsReconciliation`/…) sí se
   *  declara igual: si la base trae un turno interrumpido, la puerta bloquea.
   *
   *  La consolidación single-flight solo une lecturas de la MISMA epoch: una
   *  lectura despachada antes de una mutación (epoch superada) está ya
   *  sentenciada al descarte, así que en vez de esperar por ella se despacha
   *  una lectura nueva de la epoch vigente. */
  private verifyHistory(conversationId: string, background = false): Promise<void> {
    const epoch = this.historyEpoch.get(conversationId) ?? 0;
    const existing = this.historyInFlight.get(conversationId);
    if (existing !== undefined && existing.epoch === epoch) {
      return existing.promise;
    }
    const promise = this.readHistory(conversationId, background, epoch);
    const flight: HistoryFlight = { epoch, promise };
    this.historyInFlight.set(conversationId, flight);
    void promise.finally(() => {
      // Comprobación de identidad: una lectura vieja reemplazada en el mapa
      // no debe borrar la lectura nueva de la epoch vigente.
      if (this.historyInFlight.get(conversationId) === flight) {
        this.historyInFlight.delete(conversationId);
      }
    });
    return promise;
  }

  /** ¿La epoch capturada al despachar una lectura sigue vigente? Si una
   *  mutación elevó la epoch después, el resultado de la lectura es
   *  obsoleto: se descarta sin aplicar. */
  private isHistoryEpochCurrent(conversationId: string, epoch: number): boolean {
    return (this.historyEpoch.get(conversationId) ?? 0) === epoch;
  }

  /** Eleva la epoch de una conversación: invalida las lecturas de historial
   *  despachadas antes de la llamada (su resultado ya no puede aplicarse). */
  private bumpHistoryEpoch(conversationId: string): void {
    this.historyEpoch.set(
      conversationId,
      (this.historyEpoch.get(conversationId) ?? 0) + 1,
    );
  }

  private async readHistory(
    conversationId: string,
    background: boolean,
    epoch: number,
  ): Promise<void> {
    if (!background) {
      this.setHistoryState(conversationId, { status: "loading" });
    }
    let record: ConversationWithMessagesDto | null;
    try {
      record = await this.adapter.getConversation(conversationId);
    } catch (rejection) {
      // Un rechazo también es un resultado: solo se aplica con la epoch
      // vigente (una lectura obsoleta no declara errores sobre una base que
      // ya cambió).
      if (!this.isHistoryEpochCurrent(conversationId, epoch)) return;
      const error = asDeclaredError(rejection);
      const unavailable = HISTORY_UNAVAILABLE_CODES.includes(error.code);
      this.setHistoryState(conversationId, {
        status: unavailable ? "unavailable" : "error",
        error,
      });
      return;
    }
    // Snapshot obsoleto: una mutación del runtime se despachó después de
    // esta lectura. Su resultado no describe la base vigente: se descarta
    // calladamente (la lectura nueva de la epoch vigente aplica, si la hubo).
    if (!this.isHistoryEpochCurrent(conversationId, epoch)) return;
    if (record === null) {
      this.setHistoryState(conversationId, { status: "missing" });
      return;
    }
    const mapped = mapStoredConversation(record);
    const admission = admitHydratedConversation(mapped, conversationId);
    if (!admission.admitted) {
      this.setHistoryState(conversationId, {
        status: "rejected",
        defects: admission.defects.map((defect) => defect.code),
      });
      return;
    }
    // Candidatos: asistentes NO terminales de la fila, EXCLUYENDO el mensaje
    // del turno en curso mientras su desenlace no esté resuelto (su worker
    // puede seguir generando: reconciliarlo sería incompatible).
    const activeAssistantId =
      this.currentSend !== null &&
      !this.confirmResolvedFor(this.currentSend.context.assistantMessage.id)
        ? this.currentSend.context.assistantMessage.id
        : null;
    const candidates = admission.conversation.needsReconciliation.filter(
      (messageId) => messageId !== activeAssistantId,
    );
    if (candidates.length > 0) {
      const records = new Map(
        record.messages.map((message) => [message.id, message]),
      );
      this.recoveryValue = [
        ...this.recoveryValue.filter(
          (candidate) =>
            candidate.conversationId !== conversationId ||
            !candidates.includes(candidate.messageId),
        ),
        ...candidates.map((messageId): WorkspaceRecoveryCandidate => {
          const stored = records.get(messageId);
          return {
            conversationId,
            messageId,
            status: stored?.status ?? null,
            content: stored?.content ?? "",
            createdAtMs: stored?.createdAtMs ?? mapped.createdAtMs,
            hasFailedConfirmPair: this.failedConfirmPairs.has(messageId),
          };
        }),
      ];
      this.setHistoryState(conversationId, {
        status: "needsReconciliation",
        candidateIds: candidates,
      });
      return;
    }
    // Historial limpio: si la conversación no vive en memoria (fila leída de
    // una conversación conocida pero no admitida), se intenta admitir.
    if (!this.controller.hasConversation(conversationId)) {
      const outcome = this.controller.adoptHydratedConversation(
        admission.conversation,
        this.controller.conversationEpoch(conversationId),
      );
      if (outcome !== "adopted" && outcome !== "alreadyAdopted") {
        this.setHistoryState(conversationId, {
          status: "error",
          error: {
            code: this.adapter.codes.adoptionFailed,
            message: `La conversación leída no pudo admitirse en la memoria (${outcome}).`,
          },
        });
        return;
      }
    }
    this.recoveryValue = this.recoveryValue.filter(
      (candidate) => candidate.conversationId !== conversationId,
    );
    if (mapped.messages.length === 0) {
      this.setHistoryState(conversationId, { status: "empty" });
    } else {
      this.setHistoryState(conversationId, {
        status: "ready",
        messageCount: mapped.messages.length,
      });
    }
  }

  /** ¿El desenlace de la confirmación de este mensaje ya está resuelto
   *  (confirmado o fracasado)? Mientras no, su fila no es candidata: el
   *  turno puede seguir generando. */
  private confirmResolvedFor(messageId: string): boolean {
    const state = this.turnConfirmValue;
    if (state !== null && state.messageId === messageId) return true;
    return this.failedConfirmPairs.has(messageId);
  }

  private setHistoryState(
    conversationId: string,
    entry: WorkspaceHistoryEntry,
  ): void {
    this.historyValue = { ...this.historyValue, [conversationId]: entry };
    this.emit();
  }

  /* ─── Recuperación de turnos interrumpidos ─── */

  /** Recupera un candidato de recuperación (mensaje asistente NO terminal
   *  declarado por la última lectura). Acciones honestas por el gateway, en
   *  este orden:
   *  1. Si existe un par rastreado cuya confirmación falló: ABANDONO
   *     (cero escrituras; re-lectura de la base). Si la base ya llevaba el
   *     terminal, el par se resuelve CONFIRMADO y no hay nada que cerrar.
   *  2. Reconciliación con el desenlace LOCAL declarado de la ruta (error
   *     prefixado de esta integración): el backend preserva
   *     estructuralmente contenido, razonamiento, atribución y métricas
   *     almacenados; el consumidor solo aporta el desenlace.
   *  3. Verificación de verdad: se relee la conversación (el rastreador y la
   *     lista de recuperación reflejan la base).
   *
   * Los rechazos del backend (autoridad, exclusión, almacén) se propagan
   * íntegros: se declaran, no se ocultan ni se reintentan a ciegas. */
  async recoverTurn(messageId: string): Promise<void> {
    const candidate = this.recoveryValue.find((item) => item.messageId === messageId);
    if (candidate === undefined) {
      throw new WorkspaceIntegrationError(
        this.adapter.codes.notRecoverable,
        `El mensaje ${messageId} no es un candidato de recuperación declarado ` +
          "por la última lectura de su conversación.",
      );
    }
    if (this.busyValue) return; // guarda de reentrancia síncrona (doble clic)
    this.busyValue = true;
    this.lastErrorValue = null;
    this.emit();
    try {
      // La recuperación muta la base (abandono + reconciliación): las
      // lecturas de historial en vuelo no pueden aplicar resultados
      // obsoletos después. Una lectura despachada antes de la reconciliación
      // que resuelva después queda descartada por epoch.
      this.bumpHistoryEpoch(candidate.conversationId);
      const pair = this.failedConfirmPairs.get(messageId);
      const interruptedRequestId = pair?.requestId ?? null;
      if (pair !== undefined) {
        const abandoned = await this.gateway.abandonTerminalWrite({
          conversationId: pair.conversationId,
          requestId: pair.requestId,
          messageId,
        });
        this.failedConfirmPairs.delete(messageId);
        if (abandoned.confirmed) {
          // La base YA llevaba el terminal (la escritura efectó o un cierre
          // equivalente está): par resuelto, sin reconciliación. El abandono
          // no escribió: los snapshots en vuelo siguen siendo válidos.
          await this.verifyHistory(candidate.conversationId, true);
          return;
        }
      }
      await this.gateway.reconcileInterruptedTurn({
        conversationId: candidate.conversationId,
        messageId,
        // Pista de la petición interrumpida (la exclusión la decide el
        // backend del estado real, nunca esta pista).
        interruptedRequestId,
        outcome: {
          status: RECOVERED_FINISH_STATUS,
          finishReason: RECOVERED_FINISH_REASON,
          error: {
            code: this.adapter.recoveryError.code,
            message: this.adapter.recoveryError.message,
          },
        },
      });
      // Epoch post-escritura: la reconciliación EFFECTÓ un desenlace, así
      // que los snapshots tomados mientras estaba en vuelo (previos al
      // cierre) también quedan invalidados.
      this.bumpHistoryEpoch(candidate.conversationId);
      // El desenlace ya está resuelto: el estado de confirmación fallida de
      // este mensaje deja de describir una situación pendiente.
      if (
        this.turnConfirmValue !== null &&
        this.turnConfirmValue.messageId === messageId
      ) {
        this.turnConfirmValue = null;
      }
      await this.verifyHistory(candidate.conversationId, true);
    } catch (rejection) {
      this.lastErrorValue = asDeclaredError(rejection);
      this.emit();
      throw rejection;
    } finally {
      this.busyValue = false;
      this.emit();
    }
  }

  /* ─── Auxiliares ─── */

  private newId(): string {
    return this.idFactory();
  }
}

