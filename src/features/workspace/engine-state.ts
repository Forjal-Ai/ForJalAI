/**
 * Derivación del estado del motor que muestra la cabecera del AI Workspace
 * (Fase 2.1E.3B.5). Lógica pura y testable: recibe SOLO los DTOs reales de
 * las tres fuentes verificadas del frontend y devuelve una presentación sin
 * invención.
 *
 * Fuentes (nunca se mezcla con datos simulados ni se deduce nada de ellas):
 * - `supervisorStatus` (decisión 24/25): la única fuente del ciclo de vida
 *   del motor GESTIONADO (arrancado por esta app). Un motor externo nunca
 *   aparece aquí (no hay API de adopción).
 * - `managed` (decisión 27): el servicio gestionado SOLO es «verificado» si
 *   Rust demostró posesión del puerto + identidad Basalt para la generación
 *   consultada. `serviceVerified` ≠ «hay modelo listo»: el chat exige además
 *   al menos un modelo elegible en la lista (compatible con texto según lo
 *   declarado y cargado/despierto ahora mismo, decisión 34).
 * - `externalResult` (decisión 20): resultado de `engine_check` sobre el
 *   puerto configurado por el usuario. Es solo lectura: un Basalt externo
 *   accesible NO puede servir el chat (el frontend no aporta URL ni puerto).
 *
 * Invariantes de esta derivación:
 * - «Servicio disponible» nunca se presenta como «modelo listo» y viceversa.
 * - Sin datos frescos no hay afirmación: `unknown` hasta la primera lectura.
 * - `canChat` exige perfil vivo + servicio verificado + modelo resuelto: con
 *   un solo modelo elegible se resuelve solo; con varios exige elección
 *   explícita del usuario (el frontend no elige por su cuenta).
 */

import type { BadgeVariant } from "../../components";
import { formatCheckTime, type EngineCheckResultDto } from "../../lib/engine";
import { ES, type I18n } from "../../i18n";
import type { ExperimentalStatusDto } from "../../lib/experimentalIpc";
import type { ThinkingDto } from "../../lib/inference";
import type { WorkspaceRouteStatus } from "../../lib/workspaceIntegration";
import { isSpeedTestRun } from "../../lib/speedTest";
import { isChatModelReadyNow } from "../../lib/supervisor";
import type {
  ManagedEngineModelDto,
  ManagedEngineStatusDto,
  SupervisorStateDto,
  SupervisorStatusDto,
} from "../../lib/supervisor";
import { uiText } from "../../lib/uiText";

/** Estados cerrados de la cabecera del Workspace. Ninguno se inventa. */
export type WorkspaceEngineStatus =
  | "unsupported" // fuera de Tauri: no hay backend que consultar
  | "unknown" // primera lectura aún sin terminar
  | "error" // el supervisor o una consulta declararon un error real
  | "noEngine" // sin ejecución gestionada y sin motor externo accesible
  | "externalOnly" // solo hay un motor externo accesible (no puede chatear)
  | "speedTest" // ocupado con una prueba de velocidad (T7)
  | "starting" // ejecución gestionada arrancando
  | "stopping" // ejecución gestionada deteniéndose
  | "verifying" // ejecución viva cuyo servicio aún no está verificado
  | "unreachable" // el servicio gestionado no respondió o fue descartado
  | "serviceReady" // servicio verificado, pero sin modelo de chat
  | "modelChoice" // servicio verificado con varios modelos listos: falta elegir
  | "modelReady"; // servicio verificado con el modelo resuelto

export interface WorkspaceEngineViewInput {
  /** `useSupervisorStatus().unsupported` (runtime de navegador). */
  readonly supervisorUnsupported: boolean;
  /** Error real de la última consulta al supervisor (rechazo IPC). */
  readonly supervisorError: string | null;
  /** Última instantánea del supervisor (`null` = ninguna terminada aún). */
  readonly supervisorStatus: SupervisorStatusDto | null;
  /** Resultado de la última consulta verificada del servicio gestionado. */
  readonly managed: ManagedEngineStatusDto | null;
  /** Error de la última consulta gestionada (rechazo IPC). */
  readonly managedError: string | null;
  /** Puerto externo configurado por el usuario (`null` = sin configurar). */
  readonly enginePort: number | null;
  /** Último resultado de `engine_check` sobre ese puerto. */
  readonly externalResult: EngineCheckResultDto | null;
  /**
   * Modelo elegido por el usuario entre varios elegibles (2.1E.3B.5.1).
   * `null` = sin elección; con un único modelo elegible no se necesita.
   */
  readonly selectedModelId?: string | null;
}

/** Presentación derivada: etiqueta, variante del badge y bloqueo honesto. */
export interface WorkspaceEngineView {
  readonly status: WorkspaceEngineStatus;
  readonly label: string;
  /** Detalle verificado (motivo del error u otro dato real); `null` si no hay. */
  readonly detail: string | null;
  /** Por qué no se puede chatear ahora mismo; `null` si se puede. */
  readonly blockReason: string | null;
  /** Único valor que habilita el envío de mensajes. */
  readonly canChat: boolean;
  readonly profileId: string | null;
  /** Id del modelo de chat verificado; `null` si no lo hay todavía. */
  readonly modelId: string | null;
  /** Modelos elegibles ahora mismo (compatibles + cargados y despiertos). */
  readonly chatModels: readonly ManagedEngineModelDto[];
  /** Contexto declarado por el motor para ese modelo; `null` = no disponible. */
  readonly contextTokens: number | null;
  /** Qué se le puede pedir a ese modelo al pensar, aparte de lo normal. */
  readonly thinking: readonly ThinkingDto[];
  /** ¿Sabe usar herramientas? Ausente = el motor no lo dice. */
  readonly tools?: boolean;
  /** Ve imágenes: el motor ha arrancado con lo que hace falta (T13). */
  readonly sees?: boolean;
  readonly generation: number | null;
  /** Hay un motor externo accesible por el puerto configurado. */
  readonly externalReachable: boolean;
}

const seesImages = ({ inputModalities }: ManagedEngineModelDto): boolean =>
  inputModalities?.includes("image") === true;

/** Una sola lista vacía: la vista no cambia de una lectura a otra. */
const NO_THINKING: readonly ThinkingDto[] = [];

export const WORKSPACE_STATUS_VARIANT: Record<WorkspaceEngineStatus, BadgeVariant> = {
  unsupported: "neutral",
  unknown: "neutral",
  error: "danger",
  noEngine: "neutral",
  externalOnly: "warning",
  speedTest: "info",
  starting: "info",
  stopping: "info",
  verifying: "info",
  unreachable: "danger",
  serviceReady: "info",
  modelChoice: "warning",
  modelReady: "success",
};

/** Motor externo accesible: solo si `engine_check` lo afirmó sin error. */
export function isExternalReachable(
  port: number | null,
  result: EngineCheckResultDto | null,
): boolean {
  return port !== null && result !== null && result.errorCode === null;
}

/**
 * El motor declara chat de texto si sus modalidades lo permiten. `null` = el
 * motor no reporta `architecture`: se desconocen, **nunca** se declaran
 * incompatibles (muchas versiones de Basalt no las exponen). Espejo exacto de
 * `chat_ipc::chat_compatible` en Rust. La definición vive en `lib/supervisor`
 * (capa de DTOs) porque la comparten también la vigilancia de carga del
 * contexto gestionado; aquí se reexporta para el consumidor del Workspace.
 */
export { isChatCompatible, isModelReadyNow } from "../../lib/supervisor";

/** Modelos que pueden servir el chat ahora mismo (elegibles). */
export function listChatModels(
  managed: ManagedEngineStatusDto,
): ManagedEngineModelDto[] {
  return managed.models.filter(isChatModelReadyNow);
}

/**
 * Deriva la vista de la cabecera. Un solo recorrido, sin efectos secundarios:
 * las prioridades son honestas —un error declarado manda sobre cualquier
 * interpretación, y ninguna transición se da por terminada antes de tiempo—.
 */
export function deriveWorkspaceEngineView(
  input: WorkspaceEngineViewInput,
  i18n: I18n = ES,
): WorkspaceEngineView {
  // T3b · fase 4a: textos del idioma activo (español por defecto).
  const t = i18n.t.engineView;
  const base: WorkspaceEngineView = {
    status: "unknown",
    label: t.checking,
    detail: null,
    blockReason: null,
    canChat: false,
    profileId: null,
    modelId: null,
    chatModels: [],
    contextTokens: null,
    thinking: NO_THINKING,
    generation: null,
    externalReachable: isExternalReachable(input.enginePort, input.externalResult),
  };

  if (input.supervisorUnsupported) {
    return {
      ...base,
      status: "unsupported",
      label: t.desktopOnly,
      blockReason: t.desktopOnlyBlock,
    };
  }

  if (input.supervisorError !== null) {
    return {
      ...base,
      status: "error",
      label: t.queryError,
      detail: input.supervisorError,
      blockReason: t.queryErrorBlock,
    };
  }

  if (input.supervisorStatus === null) {
    return {
      ...base,
      status: "unknown",
      label: t.checking,
      blockReason: t.noReadingBlock,
    };
  }

  const status = input.supervisorStatus;
  const withStatus = { ...base, profileId: status.profileId, generation: status.generation };

  if (status.state === "error") {
    return {
      ...withStatus,
      status: "error",
      label: t.error,
      detail: status.lastError === null ? null : uiText(status.lastError, i18n),
      blockReason: t.errorBlock,
    };
  }

  if (isSpeedTestRun(status)) {
    return { ...withStatus, status: "speedTest", label: t.speedTest, blockReason: t.speedTestBlock };
  }
  if (status.state === "stopping") {
    return {
      ...withStatus,
      status: "stopping",
      label: t.stopping,
      blockReason: t.stoppingBlock,
    };
  }

  if (!status.active) {
    // Sin ejecución gestionada: ¿queda solo el motor externo accesible?
    if (isExternalReachable(input.enginePort, input.externalResult)) {
      return {
        ...withStatus,
        status: "externalOnly",
        label: t.externalOnly,
        // T0.I6-A: el resultado externo es la ÚLTIMA comprobación (nunca una
        // afirmación en vivo): se declara su fecha/hora para que un resultado
        // antiguo no se confunda con el estado actual del motor. El motor
        // gestionado manda siempre que exista ejecución (esta rama solo se
        // alcanza sin ejecución gestionada).
        detail: t.externalDetail(
          input.externalResult!.url,
          formatCheckTime(input.externalResult!.checkedAtMs, i18n.language),
        ),
        blockReason: t.externalBlock,
      };
    }
    return {
      ...withStatus,
      status: "noEngine",
      label: t.noEngine,
      blockReason: t.noEngineBlock,
    };
  }

  if (status.state === "starting") {
    return {
      ...withStatus,
      status: "starting",
      label: t.starting,
      blockReason: t.startingBlock,
    };
  }

  // Ejecución viva y en `ready`: la palabra la tiene la consulta verificada.
  if (input.managed === null) {
    return {
      ...withStatus,
      status: "verifying",
      label: t.verifying,
      blockReason: t.verifyingBlock,
    };
  }

  if (!input.managed.serviceVerified) {
    if (input.managedError !== null || input.managed.error !== null) {
      return {
        ...withStatus,
        status: "unreachable",
        label: t.unreachable,
        detail:
          (input.managed.error === null ? null : uiText(input.managed.error, i18n)) ??
          input.managed.errorCode ??
          input.managedError,
        blockReason: t.unreachableBlock,
      };
    }
    return {
      ...withStatus,
      status: "verifying",
      label: t.verifying,
      blockReason: t.verifyingAliveBlock,
    };
  }

  const candidates = listChatModels(input.managed);
  const linked = status.profileId !== null;
  const baseModels = { ...withStatus, chatModels: candidates };

  if (candidates.length === 0) {
    return {
      ...baseModels,
      status: "serviceReady",
      label: t.noChatModel,
      blockReason: t.noChatModelBlock,
    };
  }

  if (candidates.length > 1) {
    // Varios modelos listos: el frontend NO elige por su cuenta (decisión
    // 34). Solo se habilita el chat si el usuario ya eligió uno válido.
    const chosenId = input.selectedModelId ?? null;
    const chosen = candidates.find((model) => model.id === chosenId);
    if (chosen === undefined) {
      return {
        ...baseModels,
        status: "modelChoice",
        label: t.modelChoice,
        blockReason: t.modelChoiceBlock(candidates.length),
      };
    }
    return {
      ...baseModels,
      status: "modelReady",
      label: t.modelReady,
      modelId: chosen.id,
      contextTokens: chosen.contextTokens,
      thinking: chosen.thinking ?? NO_THINKING,
      tools: chosen.tools,
      sees: seesImages(chosen),
      canChat: linked,
      blockReason: linked
        ? null
        : t.unlinkedBlock,
    };
  }

  // Un único modelo elegible: el backend lo resolvería igual (auto-select
  // honesto); la interfaz lo muestra tal cual, sin fingir un selector.
  const model = candidates[0];
  return {
    ...baseModels,
    status: "modelReady",
    label: t.modelReady,
    modelId: model.id,
    contextTokens: model.contextTokens,
    thinking: model.thinking ?? NO_THINKING,
    tools: model.tools,
    sees: seesImages(model),
    canChat: linked,
    blockReason: linked
      ? null
      : t.unlinkedBlock,
  };
}

/* ─────────────── Vista experimental (T0.I4) ─────────────── */

/** Error declarado para la derivación experimental (misma forma que la
 *  integración: `{code, message}`). */
export interface ExperimentalViewError {
  readonly code: string;
  readonly message: string;
}

/**
 * Deriva la vista de la cabecera del Workspace desde el ESTADO DECLARADO de
 * la ruta experimental (T0.I4), en vez de las tres fuentes de producción
 * (supervisor, servicio gestionado y `engine_check`), que en la compilación
 * experimental no existen (sus comandos ni siquiera están registrados).
 *
 * Invariantes (las mismas de la derivación de producción):
 * - Sin lectura terminada no hay afirmación: `unknown` hasta la primera.
 * - «Documento activo» no se presenta como «modelo listo»: la ruta NO reporta
 *   lista de modelos ni contexto (el id real llega en el `meta` del primer
 *   fragmento del turno), así que esos campos quedan «no disponible».
 * - `canChat` exige documento enlazado (autoridad adquirida) + almacenamiento
 *   disponible + perfil declarado por la ruta.
 * - La autoridad invalidada es terminal: se declara y exige reinicio completo
 *   de la aplicación (no se finge ninguna recuperación).
 */
export function deriveExperimentalEngineView(
  route: ExperimentalStatusDto | null,
  routeError: ExperimentalViewError | null,
): WorkspaceEngineView {
  const base: WorkspaceEngineView = {
    status: "unknown",
    label: "Consultando el estado de la ruta experimental…",
    detail: null,
    blockReason: null,
    canChat: false,
    profileId: null,
    modelId: null,
    chatModels: [],
    contextTokens: null,
    thinking: NO_THINKING,
    generation: null,
    externalReachable: false,
  };

  if (routeError !== null) {
    return {
      ...base,
      status: "error",
      label: "Error al consultar la ruta experimental",
      detail: `${routeError.code}: ${routeError.message}`,
      blockReason:
        "No se pudo leer el estado declarado de la ruta experimental: " +
        "corrígelo y pulsa «Actualizar».",
    };
  }

  if (route === null) {
    return {
      ...base,
      blockReason: "Aún no hay una lectura terminada del estado de la ruta.",
    };
  }

  // T0.I5: el modo de almacenamiento lo DECLARA Rust (temporal / persistente);
  // se presenta tal cual (un modo desconocido se nombra sin traducir).
  const storageLabel =
    route.storageMode === "persistent" ? "persistente" : "temporal";
  const withRoute: WorkspaceEngineView = {
    ...base,
    profileId: route.turnProfileId,
    detail: `Motor de pruebas local · escenario «${route.testEngine.scenario}» · puerto ${route.testEngine.port} · base ${storageLabel}: ${route.dbPath}`,
  };

  if (route.document === "invalidated") {
    return {
      ...withRoute,
      status: "error",
      label: "Autoridad experimental invalidada",
      blockReason:
        "El documento legítimo dejó de ser vigente (recarga o destrucción de la " +
        "ventana): todas las operaciones se rechazan hasta reiniciar " +
        "completamente la aplicación.",
    };
  }

  if (route.document === "pending") {
    return {
      ...withRoute,
      status: "verifying",
      label: "Enlazando el documento experimental…",
      blockReason:
        "La autoridad de sesión aún no se ha adquirido: el documento legítimo " +
        "no ha enlazado (adquisición cerrada, fail-closed).",
    };
  }

  // Documento activo: el chat exige además almacenamiento disponible.
  if (!route.storageAvailable) {
    return {
      ...withRoute,
      status: "error",
      label: "Almacenamiento experimental no disponible",
      detail:
        route.storageError !== null
          ? `${route.storageError.code}: ${route.storageError.message}`
          : withRoute.detail,
      blockReason: `La base SQLite ${storageLabel} no está disponible: no se puede persistir ni ` +
        "recuperar conversaciones.",
    };
  }

  return {
    ...withRoute,
    status: "modelReady",
    label: "Ruta experimental lista",
    canChat: route.turnProfileId.length > 0,
    blockReason:
      route.turnProfileId.length > 0
        ? null
        : "La ruta no declaró el perfil de sus turnos: no hay destino para el envío.",
  };
}

/* ─────────────── Puerta de la ruta protegida (T0.I6) ─────────────── */

/**
 * Superpone el estado declarado de la ruta protegida sobre la vista del
 * motor derivada de las fuentes reales de producción (supervisor, servicio
 * gestionado, `engine_check` —en el modo protegido sus comandos SÍ están
 * registrados). La puerta solo BLOQUEA (nunca habilita): la disponibilidad
 * del chat la manda la derivación de producción; la autoridad de sesión y el
 * almacenamiento de producción pueden retirarla de forma honesta.
 *
 * Invariantes:
 * - Sin lectura terminada del estado de la ruta no hay afirmación: la vista
 *   queda `unknown` hasta la primera.
 * - La autoridad invalidada es terminal: se declara y exige reinicio
 *   completo de la aplicación (no se finge ninguna recuperación).
 * - Sin almacenamiento disponible NO hay degradación silenciosa a un modo
 *   sin persistencia: el chat se bloquea con el código real del almacén.
 */
export function applyProtectedRouteGate(
  view: WorkspaceEngineView,
  route: WorkspaceRouteStatus | null,
  routeError: ExperimentalViewError | null,
  i18n: I18n = ES,
): WorkspaceEngineView {
  const t = i18n.t.engineView;
  if (routeError !== null) {
    return {
      ...view,
      status: "error",
      label: t.gateError,
      detail: `${routeError.code}: ${routeError.message}`,
      blockReason: t.gateErrorBlock,
      canChat: false,
    };
  }

  if (route === null) {
    return {
      ...view,
      status: "unknown",
      label: t.gateChecking,
      blockReason: t.gateCheckingBlock,
      canChat: false,
    };
  }

  if (route.document === "invalidated") {
    return {
      ...view,
      status: "error",
      label: t.gateInvalidated,
      blockReason: t.gateInvalidatedBlock,
      canChat: false,
    };
  }

  if (route.document !== "active") {
    // `inactive` no debe darse en el árbol protegido (la detección de modo
    // ya lo descartó); se bloquea honestamente por si acaso.
    return {
      ...view,
      status: "verifying",
      label: t.gateInactive,
      blockReason: t.gateInactiveBlock,
      canChat: false,
    };
  }

  if (!route.storageAvailable) {
    return {
      ...view,
      status: "error",
      label: t.storageUnavailable,
      detail:
        route.storageError !== null
          ? `${route.storageError.code}: ${route.storageError.message}`
          : view.detail,
      blockReason: t.storageUnavailableBlock,
      canChat: false,
    };
  }

  return view;
}

/* ─────────────── Estado contextual del campo de escritura (T0.I6-A) ─────────────── */

/** Estados contextuales del campo de escritura (Objetivo 3 de T0.I6-A): la
 *  indicación junto al composer distingue explícitamente la situación real
 *  del motor/ruta. Ninguno se inventa: cada estado se deriva de las fuentes
 *  existentes (supervisor, servicio gestionado, snapshot del controlador y
 *  estado declarado de la ruta) y se actualiza automáticamente con ellas.
 *  NUNCA hay porcentajes de progreso: los plazos de observación son
 *  declaraciones, no mediciones. */
export type ComposerContextKind =
  /** Error de inicialización: la detección/ruta falló o la autoridad fue
   *  invalidada (terminal: reinicio explícito de la aplicación). */
  | "initError"
  /** Almacenamiento no disponible: la base de la ruta no está accesible. */
  | "storageUnavailable"
  /** Cancelación solicitada: la parada es local (el motor no la confirma). */
  | "cancellationRequested"
  /** Generación activa: hay un turno en vuelo. */
  | "generationActive"
  /** Recuperación de conversaciones: carga del listado o recuperación de
   *  arranque en curso. */
  | "conversationsRecovering"
  /** Motor iniciándose (o deteniéndose): el supervisor está en transición. */
  | "engineStarting"
  /** Modelo cargándose: el motor declara carga de un modelo de chat. */
  | "modelLoading"
  /** Motor detenido: no hay ejecución gestionada. */
  | "engineStopped"
  /** Modelo disponible: el chat puede enviar. */
  | "modelReady"
  /** Primera lectura sin terminar: no hay afirmación posible. */
  | "checking";

/** Presentación del estado contextual del composer. */
export interface ComposerContextState {
  readonly kind: ComposerContextKind;
  /** Etiqueta corta y honesta (la diferencia visible junto al campo). */
  readonly label: string;
  /** Detalle real (código/mensaje del fallo o indicación útil); `null` si no
   *  hay nada que declarar. */
  readonly detail: string | null;
}

/** Variante del badge para cada estado contextual (coherente con la cabecera
 *  y con «Motores»: danger para bloqueos, info para actividad y transiciones
 *  —arrancar, cargar o detener no es un problema—, success para disponible,
 *  neutral para reposo/comprobación). */
export const COMPOSER_CONTEXT_VARIANT: Record<
  ComposerContextKind,
  BadgeVariant
> = {
  initError: "danger",
  storageUnavailable: "danger",
  cancellationRequested: "info",
  generationActive: "info",
  conversationsRecovering: "info",
  engineStarting: "info",
  modelLoading: "info",
  engineStopped: "neutral",
  modelReady: "success",
  checking: "neutral",
};

/** Entradas del estado contextual del composer: TODO viene de las fuentes
 *  existentes (nunca se deduce nada de ellas). `null` = fuente sin lectura
 *  terminada todavía (no se afirma nada). */
export interface ComposerContextInput {
  /** Error de la última lectura del estado de la ruta (rechazo declarado). */
  readonly routeError: ExperimentalViewError | null;
  /** Estado declarado del documento de la ruta (`null` = sin ruta o sin
   *  lectura): `inactive`/`pending`/`active`/`invalidated`. */
  readonly routeDocument: string | null;
  /** Disponibilidad del almacenamiento de la ruta (`null` = sin ruta). */
  readonly storageAvailable: boolean | null;
  /** Error declarado del almacenamiento de la ruta (si lo hay). */
  readonly storageError: ExperimentalViewError | null;
  /** Carga del listado almacenado en curso. */
  readonly conversationsLoading: boolean;
  /** Estado declarado de la recuperación de arranque (`null` = sin ruta). */
  readonly startupRecoveryState: string | null;
  /** Estado del supervisor (`null` = primera lectura sin terminar). */
  readonly supervisorState: SupervisorStateDto | null;
  /** Hay ejecución gestionada en curso (`null` = primera lectura). */
  readonly supervisorActive: boolean | null;
  /** El motor gestionado declara carga de un modelo de chat (vigilancia). */
  readonly modelWatching: boolean;
  /** El chat puede enviar ahora mismo (`view.canChat`). */
  readonly canChat: boolean;
  /** Hay un turno en vuelo (cualquier conversación). */
  readonly turnActive: boolean;
  /** Hay un turno en fase `cancelling` (cancelación SOLICITADA). */
  readonly cancelling: boolean;
}

/** Deriva la indicación contextual del campo de escritura. Prioridad
 *  honesta: los bloqueos de la ruta y del turno mandan sobre la situación del
 *  motor; sin lectura terminada no hay afirmación (`checking`). */
export function deriveComposerContextState(
  input: ComposerContextInput,
  i18n: I18n = ES,
): ComposerContextState {
  const t = i18n.t.engineView;
  const label = t.composer;
  // 1) Error de inicialización (la ruta falló o la autoridad es terminal).
  if (input.routeError !== null) {
    return {
      kind: "initError",
      label: label.initError,
      detail: `${input.routeError.code}: ${input.routeError.message}`,
    };
  }
  if (input.routeDocument === "invalidated") {
    return {
      kind: "initError",
      label: label.initError,
      detail: t.composerInvalidated,
    };
  }
  // 2) Almacenamiento no disponible (sin degradación silenciosa).
  if (input.storageAvailable === false) {
    return {
      kind: "storageUnavailable",
      label: label.storageUnavailable,
      detail:
        input.storageError !== null
          ? `${input.storageError.code}: ${input.storageError.message}`
          : t.composerStorage,
    };
  }
  // 3) Cancelación SOLICITADA (la parada es local: el motor no la confirma).
  if (input.cancelling) {
    return {
      kind: "cancellationRequested",
      label: label.cancellationRequested,
      detail: t.composerCancelling,
    };
  }
  // 4) Generación activa (turno en vuelo).
  if (input.turnActive) {
    return {
      kind: "generationActive",
      label: label.generationActive,
      detail: null,
    };
  }
  // 5) Recuperación de conversaciones (carga del listado o arranque).
  if (input.conversationsLoading || input.startupRecoveryState === "running") {
    return {
      kind: "conversationsRecovering",
      label: label.conversationsRecovering,
      detail: null,
    };
  }
  // 6) Motor iniciándose (o deteniéndose): el supervisor está en transición.
  if (
    input.supervisorState === "starting" ||
    input.supervisorState === "stopping"
  ) {
    return {
      kind: "engineStarting",
      label: label.engineStarting,
      detail: null,
    };
  }
  // 7) Modelo cargándose (el motor lo declara: es evidencia real, no una
  // estimación; el plazo de observación es una declaración, no un progreso).
  if (input.modelWatching) {
    return {
      kind: "modelLoading",
      label: label.modelLoading,
      detail: t.composerModelLoading,
    };
  }
  // 8) Motor detenido (sin ejecución gestionada). El motivo completo lo
  // aporta la explicación de bloqueo de la cabecera/composer (`blockReason`):
  // aquí sólo se distingue la situación, sin repetir texto.
  if (
    input.supervisorState !== null &&
    (input.supervisorActive === false || input.supervisorState === "stopped")
  ) {
    return {
      kind: "engineStopped",
      label: label.engineStopped,
      detail: null,
    };
  }
  // 9) Modelo disponible (el chat puede enviar).
  if (input.canChat) {
    return {
      kind: "modelReady",
      label: label.modelReady,
      detail: null,
    };
  }
  // 10) Sin lectura terminada: no se afirma nada.
  return {
    kind: "checking",
    label: label.checking,
    detail: null,
  };
}
