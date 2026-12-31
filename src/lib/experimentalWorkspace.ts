/**
 * Runtime de integración del AI Workspace con la ruta experimental (T0.I4).
 *
 * **Infraestructura experimental, NO producción.** Cablea la interfaz real
 * de AI Workspace (`ConversationController` + `Workspace`) con la ruta IPC
 * protegida de T0.I3 (`experimental_*` sobre el ciclo de vida real de Tauri):
 * SQLite temporal/persistente de la ruta + motor de pruebas local. La
 * compilación normal no ve ningún comando ni módulo experimental.
 *
 * # T0.I6: núcleo compartido, adaptador de ruta
 *
 * Desde T0.I6 la lógica de integración vive en el núcleo compartido
 * (`lib/workspaceIntegration.ts`, [`WorkspaceIntegrationCore`]), que también
 * cablea la ruta protegida oficial de producción. Este módulo aporta TODO lo
 * específico de la ruta experimental: el adaptador IPC
 * ([`WorkspaceRouteAdapter`](../lib/workspaceIntegration) sobre
 * `ExperimentalIpcTransport` + los comandos `experimental_*`), el perfil que
 * la ruta declara para sus turnos, sus códigos propios y el desenlace
 * declarado de su recuperación. La API pública de este módulo (nombres,
 * formas del snapshot y mensajes) queda INTACTA: las pruebas de T0.I4/T0.I5
 * la consumen sin cambios.
 *
 * Las garantías del ciclo de vida del turno (admisión, correlación del par,
 * escritura terminal, recuperación, exclusión) las manda el backend
 * (`SessionMutationGateway` de Rust); el frontend consume el contrato a
 * través del núcleo compartido sin duplicarlas. Ver la documentación del
 * núcleo para el detalle del ciclo de vida automático del turno, la
 * linearización por epoch y la gestión completa de conversaciones.
 */

import type { IdFactory } from "./ids";
import {
  EXPERIMENTAL_INTERNAL_SESSION,
  ExperimentalIpcTransport,
  experimentalConversationCreate,
  experimentalConversationDelete,
  experimentalConversationGet,
  experimentalConversationRename,
  experimentalConversationsList,
  experimentalStatus,
  type ExperimentalIpc,
  type ExperimentalStatusDto,
} from "./experimentalIpc";
import {
  WorkspaceIntegrationCore,
  WorkspaceIntegrationError,
  type WorkspaceDeclaredError,
  type WorkspaceHistoryEntry,
  type WorkspaceIntegrationCodes,
  type WorkspaceIntegrationSnapshot,
  type WorkspaceRecoveryCandidate,
  type WorkspaceRouteAdapter,
  type WorkspaceTerminalKind,
  type WorkspaceTurnConfirmState,
} from "./workspaceIntegration";

/* ─────────────── Constantes propias de la integración experimental ─────────────── */

/** Desenlace local declarado de la recuperación de un turno interrumpido
 *  (T0.I4). El patrón es el de la reconciliación T4 —`failed` + `interrupted`
 *  (el motor nunca emitió esos valores; el cierre es local)— pero el error
 *  declara la causa REAL de ESTA ruta (la confirmación terminal no quedó
 *  verificada), no un cierre de aplicación (que sería falso aquí). */
export const EXPERIMENTAL_RECOVERY_ERROR_CODE = "experimentalTurnRecovered";
export const EXPERIMENTAL_RECOVERY_ERROR_MESSAGE =
  "Este turno se cerró localmente como interrumpido desde la ruta experimental: " +
  "su confirmación terminal no quedó verificada en la base. El turno no se " +
  "reanudó ni se volvió a enviar; los datos almacenados se preservan.";

/** Códigos propios de esta capa (integración experimental): no son del
 *  backend y así lo declaran. Los del backend (gateway, almacén, autoridad)
 *  se conservan íntegros tal cual llegan. */
export const EXPERIMENTAL_WORKSPACE_ERROR_CODES: WorkspaceIntegrationCodes = {
  /** La operación llegó sin el estado que exige (p. ej. recuperación de un
   *  mensaje que no es candidato). */
  notRecoverable: "experimentalNotRecoverable",
  /** La creación/resolución del turno interno falló (defecto de la propia
   *  integración: el contexto del turno no llegó al transporte). */
  internal: "experimentalWorkspaceInternal",
  /** La conversación leída no pudo admitirse en la memoria (desenlace de
   *  admisión inesperado para una fila recién creada). */
  adoptionFailed: "experimentalAdoptionFailed",
} as const;

/* ─────────────── Nombres históricos (alias del núcleo compartido) ─────────────── */

/** Error declarado por la integración o propagado íntegro del backend. */
export type ExperimentalDeclaredError = WorkspaceDeclaredError;

/** Estado de recuperación del historial de UNA conversación. */
export type ExperimentalHistoryEntry = WorkspaceHistoryEntry;

/** Candidato de recuperación de un turno interrumpido. */
export type ExperimentalRecoveryCandidate = WorkspaceRecoveryCandidate;

/** Fases del terminal de un turno. */
export type ExperimentalTerminalKind = WorkspaceTerminalKind;

/** Ciclo de vida de la confirmación terminal automática del último turno. */
export type ExperimentalTurnConfirmState = WorkspaceTurnConfirmState;

/** Snapshot observable de la integración experimental (referencia estable
 *  entre emisiones: seguro para `useSyncExternalStore`). */
export type ExperimentalWorkspaceSnapshot =
  WorkspaceIntegrationSnapshot<ExperimentalStatusDto>;

/** Error propio de la integración experimental (misma clase del núcleo,
 *  código prefixado de ESTA ruta). */
export { WorkspaceIntegrationError as ExperimentalWorkspaceError };

/* ─────────────── Adaptador de la ruta experimental ─────────────── */

/** Adaptador del núcleo compartido sobre la superficie IPC experimental:
 *  comandos `experimental_*`, el perfil que la ruta declara para sus turnos
 *  y sus códigos/desenlaces propios. El núcleo no conoce esta ruta. */
function createExperimentalAdapter(
  ipc: ExperimentalIpc,
): WorkspaceRouteAdapter<ExperimentalStatusDto> {
  return {
    kind: "experimental",
    sessionPlaceholder: EXPERIMENTAL_INTERNAL_SESSION,
    baseLabel: "experimental",
    opensLatest: true,
    codes: EXPERIMENTAL_WORKSPACE_ERROR_CODES,
    recoveryError: {
      code: EXPERIMENTAL_RECOVERY_ERROR_CODE,
      message: EXPERIMENTAL_RECOVERY_ERROR_MESSAGE,
    },
    createTransport: (onEvent) => new ExperimentalIpcTransport(ipc, onEvent),
    readStatus: () => experimentalStatus(ipc),
    listConversations: () => experimentalConversationsList(ipc),
    getConversation: (conversationId) =>
      experimentalConversationGet(ipc, conversationId),
    createConversation: (input) => experimentalConversationCreate(ipc, input),
    renameConversation: (conversationId, newTitle) =>
      experimentalConversationRename(ipc, conversationId, newTitle),
    deleteConversation: (conversationId) =>
      experimentalConversationDelete(ipc, conversationId),
    // El perfil que la ruta estampa en sus turnos lo DECLARA Rust en su
    // estado (`turnProfileId`): el núcleo lo fija en el controlador.
    routeProfileId: (status) => status.turnProfileId,
  };
}

/* ─────────────── Runtime de integración experimental ─────────────── */

/**
 * Runtime de la integración del AI Workspace con la ruta experimental.
 *
 * Thin subclass del núcleo compartido (`WorkspaceIntegrationCore`) cableado
 * con el adaptador experimental: toda la lógica de integración (estado de la
 * ruta, hidratación, confirmación automática, recuperación, linearización
 * por epoch) vive en el núcleo —compartido con la ruta protegida oficial— y
 * aquí solo se aporta la superficie IPC de esta ruta. La API pública
 * (constructor `{ipc, now?, idFactory?}`, métodos y snapshot) es la
 * histórica: las pruebas de T0.I4/T0.I5 la consumen sin cambios.
 */
export class ExperimentalWorkspaceRuntime extends WorkspaceIntegrationCore<ExperimentalStatusDto> {
  constructor(options: {
    ipc: ExperimentalIpc;
    now?: () => number;
    idFactory?: IdFactory;
  }) {
    super({
      adapter: createExperimentalAdapter(options.ipc),
      now: options.now,
      idFactory: options.idFactory,
    });
  }
}
