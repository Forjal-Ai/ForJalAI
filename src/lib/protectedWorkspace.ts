/**
 * Runtime de integración del AI Workspace con la ruta protegida oficial
 * (T0.I6).
 *
 * Cablea la interfaz real de AI Workspace (`ConversationController` +
 * `Workspace`) con la ruta IPC protegida de producción (`protected_*` sobre
 * el ciclo de vida real de la ventana de producción): la base SQLite de
 * producción + el destino resuelto desde el backend contra el supervisor de
 * motores y los perfiles (Basalt como primer motor real).
 *
 * # T0.I6: núcleo compartido, adaptador de ruta
 *
 * Toda la lógica de integración vive en el núcleo compartido
 * (`lib/workspaceIntegration.ts`, [`WorkspaceIntegrationCore`]) —el mismo
 * que cablea la ruta experimental—: estado de la ruta, hidratación del
 * listado almacenado, confirmación terminal automática, recuperación de
 * turnos interrumpidos y linearización por epoch de las lecturas de
 * historial. Este módulo aporta TODO lo específico de la ruta protegida:
 * el adaptador IPC (comandos `protected_*` + transporte que conserva el
 * perfil gestionado), el desenlace declarado de su recuperación y sus
 * códigos propios. La ruta NO duplica garantías: las consume del contrato
 * del backend.
 *
 * Diferencias con la ruta experimental (declaradas):
 *
 * - **El perfil del turno lo alimenta el supervisor**: la ruta protegida no
 *   estampa un perfil propio; el puente de producción
 *   (`SupervisorInferenceBridge`, montado en el árbol protegido) fija el
 *   perfil del servicio en ejecución en el controlador, y el backend lo
 *   verifica contra el store y la vinculación viva al admitir el turno. Por
 *   eso [`ProtectedRouteAdapter`] no fija perfil desde el estado declarado.
 * - **La vista del motor la derivan las fuentes reales de producción**
 *   (supervisor, servicio gestionado, `engine_check`): en el modo protegido
 *   esos comandos SÍ están registrados (la ruta solo retira los heredados
 *   incompatibles con sus garantías). El estado declarado de la ruta
 *   (`document`, almacenamiento, recuperación) se superpone como puerta
 *   honesta (`applyProtectedRouteGate` en `engine-state.ts`).
 * - **Cancelación**: la del contrato heredado (local, sin confirmación del
 *   motor) —la ruta la declara igual que el backend.
 */

import type { IdFactory } from "./ids";
import {
  createTauriProtectedIpc,
  protectedConversationCreate,
  protectedConversationDelete,
  protectedConversationGet,
  protectedConversationInstructions,
  protectedConversationRename,
  protectedConversationShowVersion,
  protectedConversationsList,
  protectedStatus,
  projectConversationCreate,
  projectConversationsList,
  ProtectedIpcTransport,
  type ProtectedIpc,
  type ProtectedStatusDto,
} from "./protectedIpc";
import {
  WorkspaceIntegrationCore,
  type WorkspaceRouteAdapter,
} from "./workspaceIntegration";

/* ─────────────── Constantes propias de la integración protegida ─────────────── */

/** Desenlace local declarado de la recuperación de un turno interrumpido por
 *  la ruta protegida (T0.I6). El patrón es el de la reconciliación T4 —
 *  `failed` + `interrupted` (el motor nunca emitió esos valores; el cierre es
 *  local)— y el error declara la causa REAL de ESTA ruta (la ejecución
 *  anterior terminó sin cerrar el turno), no un cierre de aplicación. */
export const PROTECTED_RECOVERY_ERROR_CODE = "protectedTurnRecovered";
export const PROTECTED_RECOVERY_ERROR_MESSAGE =
  "Este turno se cerró localmente como interrumpido desde la ruta protegida: " +
  "su confirmación terminal no quedó verificada en la base. El turno no se " +
  "reanudó ni se volvió a enviar; los datos almacenados se preservan.";

/** Códigos propios de esta capa (integración protegida): no son del backend
 *  y así lo declaran. Los del backend (gateway, almacén, autoridad) se
 *  conservan íntegros tal cual llegan. */
export const PROTECTED_WORKSPACE_ERROR_CODES = {
  /** La operación llegó sin el estado que exige (p. ej. recuperación de un
   *  mensaje que no es candidato). */
  notRecoverable: "protectedNotRecoverable",
  /** La creación/resolución del turno interno falló (defecto de la propia
   *  integración: el contexto del turno no llegó al transporte). */
  internal: "protectedWorkspaceInternal",
  /** La conversación leída no pudo admitirse en la memoria (desenlace de
   *  admisión inesperado para una fila recién creada). */
  adoptionFailed: "protectedAdoptionFailed",
} as const;

/* ─────────────── Adaptador de la ruta protegida ─────────────── */

/** Adaptador del núcleo compartido sobre la superficie IPC protegida:
 *  comandos `protected_*`, el perfil lo aporta el supervisor (el adaptador no
 *  lo fija) y sus códigos/desenlaces propios. El núcleo no conoce esta ruta. */
function createProtectedAdapter(
  ipc: ProtectedIpc,
): WorkspaceRouteAdapter<ProtectedStatusDto> {
  return {
    kind: "protected",
    // Placeholder de sesión del cliente fino del gateway: el adaptador lo
    // ELIMINA antes de IPC (la credencial nunca viaja por IPC; la autoridad
    // la sostiene Rust).
    sessionPlaceholder: "protected-internal",
    baseLabel: "protegida",
    opensLatest: false,
    codes: PROTECTED_WORKSPACE_ERROR_CODES,
    recoveryError: {
      code: PROTECTED_RECOVERY_ERROR_CODE,
      message: PROTECTED_RECOVERY_ERROR_MESSAGE,
    },
    createTransport: (onEvent) => new ProtectedIpcTransport(ipc, onEvent),
    readStatus: () => protectedStatus(ipc),
    listConversations: () => protectedConversationsList(ipc),
    getConversation: (conversationId) =>
      protectedConversationGet(ipc, conversationId),
    createConversation: (input) => protectedConversationCreate(ipc, input),
    renameConversation: (conversationId, newTitle) =>
      protectedConversationRename(ipc, conversationId, newTitle),
    setInstructions: (conversationId, instructions) =>
      protectedConversationInstructions(ipc, conversationId, instructions),
    showVersion: (conversationId, messageId) =>
      protectedConversationShowVersion(ipc, conversationId, messageId),
    deleteConversation: (conversationId) =>
      protectedConversationDelete(ipc, conversationId),
    // La ruta protegida NO estampa perfil propio: lo alimenta el supervisor
    // (puente de producción) y lo verifica el backend al admitir.
    routeProfileId: () => null,
  };
}

/* ─────────────── Runtime de integración protegida ─────────────── */

/**
 * Runtime de la integración del AI Workspace con la ruta protegida oficial.
 *
 * Thin subclass del núcleo compartido cableada con el adaptador protegido:
 * toda la lógica de integración vive en el núcleo (compartido con la ruta
 * experimental). El ciclo de vida es el de la ventana de producción:
 * `start()` lee el estado declarado una vez (idempotente, StrictMode-safe);
 * el runtime es un singleton de módulo (ver `protectedWorkspaceStore.tsx`).
 */
export class ProtectedWorkspaceRuntime extends WorkspaceIntegrationCore<ProtectedStatusDto> {
  constructor(options: {
    ipc?: ProtectedIpc;
    now?: () => number;
    idFactory?: IdFactory;
    /** Las conversaciones de un proyecto, en vez de las del Chat. */
    projectId?: string;
  } = {}) {
    const ipc = options.ipc ?? createTauriProtectedIpc();
    const { projectId } = options;
    super({
      adapter: {
        ...createProtectedAdapter(ipc),
        ...(projectId === undefined
          ? {}
          : {
              listConversations: () => projectConversationsList(ipc, projectId),
              createConversation: (input) => projectConversationCreate(ipc, projectId, input),
            }),
      },
      now: options.now,
      idFactory: options.idFactory,
    });
  }
}

/**
 * Las conversaciones de un proyecto de Programar (T8, fase 2): la misma pieza que
 * el Chat, con otra lista. Que el modelo pueda leer el proyecto lo decide Rust,
 * que sabe de cuál es cada conversación.
 */
export function createProjectRuntime(projectId: string): ProtectedWorkspaceRuntime {
  return new ProtectedWorkspaceRuntime({ projectId });
}
