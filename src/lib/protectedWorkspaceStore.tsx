/**
 * Capa React del runtime de integración de la ruta protegida oficial
 * (T0.I6).
 *
 * Deliberadamente delgada (mismo patrón que `inferenceStore.tsx` y
 * `experimentalWorkspaceStore.tsx`): React solo CONSUME el runtime
 * (`protectedWorkspace.ts`), que es framework-agnostic y dueño de todo el
 * estado de la ruta. Ningún componente aquí contiene lógica de negocio ni
 * toca Tauri.
 *
 * Garantías de esta capa:
 * - **Singleton de módulo**: el runtime real se crea una sola vez por carga
 *   de la aplicación (sobrevive a remontajes, StrictMode y navegación;
 *   `start()` es idempotente, así que el doble montaje no duplica la lectura
 *   de estado).
 * - **`ConversationProvider` anidado**: el árbol de conversaciones lo sirve
 *   el `controller` del runtime, de modo que `Workspace` consume
 *   `useConversationController`/`useConversationSnapshot` exactamente igual
 *   que en la rama anterior —la única diferencia es el transporte puente
 *   (gateway protegido) y las operaciones de ruta de este contexto—.
 * - **`useSyncExternalStore`**: el snapshot de la ruta es una referencia
 *   estable entre emisiones.
 * - **Detección de modo (T0.I6-A: fail-closed; T0.I6-C: predeterminado
 *   oficial)**:
 *   el frontend NO puede leer la variable de entorno de arranque; el modo lo
 *   DECLARA el backend en su estado (`active`). Desde T0.I6-C la ruta
 *   protegida es el comportamiento PREDDETERMINADO (un arranque normal la
 *   declara activa sin variables); [`useProtectedWorkspaceMode`] lo consulta
 *   una sola vez por carga de app (single-flight de módulo, StrictMode-safe)
 *   y distingue EXPLÍCITAMENTE los cuatro estados exigidos:
 *   - `detecting`: inicialización pendiente (primera lectura sin terminar).
 *   - `legacy`: modo antiguo AUTORIZADO — el backend lo declara inactivo
 *     (reversión temporal explícita `LAWA_PROTECTED_WORKSPACE=0`), o bien no
 *     hay runtime de Tauri (fuera de la app de escritorio no existe backend
 *     que consulte: la consulta IPC no «falla», no hay transporte; todas las
 *     superficies de motor lo declaran honestamente).
 *   - `protected`: modo protegido AUTORIZADO (el backend lo declara activo;
 *     es el predeterminado desde T0.I6-C).
 *   - `error`: error de inicialización — estando en el runtime de Tauri, la
 *     consulta IPC se rechazó o devolvió una forma no reconocida. NO hay
 *     selección silenciosa de la arquitectura antigua: las operaciones
 *     incompatibles quedan bloqueadas (no se monta ninguna arquitectura) y la
 *     UI exhibe la explicación con su código y solicita un reinicio
 *     explícito de la aplicación.
 */

import {
  createContext,
  useContext,
  useEffect,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { isTauriRuntime } from "./engine";
import { ConversationProvider } from "./inferenceStore";
import {
  createTauriProtectedIpc,
  protectedStatus,
} from "./protectedIpc";
import { ProtectedWorkspaceRuntime } from "./protectedWorkspace";
import { watchTurns } from "./turnElsewhere";

/* ─────────────── Detección de modo (single-flight de módulo) ─────────────── */

/** Modo de trabajo de la aplicación (T0.I6-A): `detecting` (inicialización
 *  pendiente) · `legacy` (modo antiguo autorizado) · `protected` (modo
 *  protegido autorizado) · `error` (error de inicialización: ni una
 *  arquitectura ni la otra se montan a ciegas). */
export type ProtectedWorkspaceMode =
  | "detecting"
  | "legacy"
  | "protected"
  | "error";

/** Error declarado de la detección de modo (solo en `error`): código estable
 *  si el rechazo lo traía + mensaje legible. */
export interface ProtectedModeError {
  code: string | null;
  message: string;
}

/** Desenlace de la detección: modo autorizado o error declarado. */
type DetectionOutcome =
  | { kind: "legacy" }
  | { kind: "protected" }
  | { kind: "error"; error: ProtectedModeError };

/** Traduce un rechazo de detección a su forma declarada (conserva el código
 *  estable del origen cuando existe). */
function asModeError(rejection: unknown): ProtectedModeError {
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
  return {
    code: null,
    message: "La consulta del modo de trabajo rechazó sin un código declarado.",
  };
}

/** Promesa de detección única por carga de app (StrictMode: el doble montaje
 *  comparte la misma consulta; no se duplica el comando). */
let modePromise: Promise<DetectionOutcome> | null = null;

/** Consulta el estado declarado de la ruta protegida: `active` declara si el
 *  modo protegido rige esta ejecución. Desde T0.I6-C es el comportamiento
 *  predeterminado (un arranque normal lo declara activo). T0.I6-A
 *  (fail-closed):
 *  - Fuera del runtime de Tauri no hay backend que consulte (no hay
 *    transporte IPC): rige el modo anterior con degradación honesta. NO es un
 *    fallo de detección.
 *  - Un rechazo o una forma no reconocida se declaran como `error` (ya NO se
 *  selecciona silenciosamente la arquitectura antigua): la aplicación debe
 *  bloquear las operaciones incompatibles y solicitar un reinicio explícito. */
function detectProtectedMode(): Promise<DetectionOutcome> {
  if (modePromise === null) {
    modePromise = (async (): Promise<DetectionOutcome> => {
      if (!isTauriRuntime()) return { kind: "legacy" };
      try {
        const status = await protectedStatus(createTauriProtectedIpc());
        return status.active ? { kind: "protected" } : { kind: "legacy" };
      } catch (rejection) {
        return { kind: "error", error: asModeError(rejection) };
      }
    })();
  }
  return modePromise;
}

/** Estado observable de la detección de modo: el modo + el error declarado
 *  (solo en `error`). */
export interface ProtectedWorkspaceModeState {
  mode: ProtectedWorkspaceMode;
  error: ProtectedModeError | null;
}

/** Hook de detección de modo: `detecting` hasta la primera lectura terminada;
 *  después el modo autorizado (`legacy`/`protected`) o el error declarado. */
export function useProtectedWorkspaceMode(): ProtectedWorkspaceModeState {
  const [state, setState] = useState<ProtectedWorkspaceModeState>({
    mode: "detecting",
    error: null,
  });
  useEffect(() => {
    let cancelled = false;
    void detectProtectedMode().then((outcome) => {
      if (cancelled) return;
      setState(
        outcome.kind === "error"
          ? { mode: "error", error: outcome.error }
          : { mode: outcome.kind, error: null },
      );
    });
    return () => {
      cancelled = true;
    };
  }, []);
  return state;
}

/** EXCLUSIVO DE PRUEBAS: libera la detección de modo para que cada prueba
 *  vuelva a consultar el backend. La aplicación real NUNCA lo llama. */
export function resetProtectedModeForTests(): void {
  modePromise = null;
}

/* ─────────────── Singleton de módulo ─────────────── */

let singletonRuntime: ProtectedWorkspaceRuntime | null = null;

/**
 * Runtime protegido, uno solo por carga de la aplicación. Se crea perezoso
 * (la rama anterior y el navegador puro nunca lo instancian) y no se libera:
 * su ciclo de vida es el de la ventana de la app.
 */
export function getProtectedRuntime(): ProtectedWorkspaceRuntime {
  if (singletonRuntime === null) {
    singletonRuntime = new ProtectedWorkspaceRuntime();
  }
  return singletonRuntime;
}

/**
 * EXCLUSIVO DE PRUEBAS: libera el singleton de módulo (descarta el runtime en
 * curso) para que cada prueba comience con una ruta fresca. La aplicación
 * real NUNCA lo llama.
 */
export function resetProtectedRuntimeForTests(): void {
  singletonRuntime?.dispose();
  singletonRuntime = null;
}

/* ─────────────── Contexto ─────────────── */

const RuntimeContext = createContext<ProtectedWorkspaceRuntime | null>(null);

export interface ProtectedWorkspaceProviderProps {
  children: ReactNode;
  /** Las conversaciones de un proyecto (T8, fase 2); si falta, las del Chat. */
  runtime?: ProtectedWorkspaceRuntime;
}

/**
 * Provider de la ruta protegida: monta el runtime como contexto y sirve su
 * `controller` al `ConversationProvider` (la UI de conversaciones no sabe qué
 * transporte hay debajo). El runtime se inicia al montar (idempotente).
 */
export function ProtectedWorkspaceProvider({
  children,
  runtime: own,
}: ProtectedWorkspaceProviderProps) {
  const runtime = own ?? getProtectedRuntime();
  useEffect(() => {
    runtime.start();
    // Las de un proyecto las apunta quien lo abre.
    return own === undefined ? watchTurns(runtime.controller, "playground") : undefined;
  }, [runtime, own]);
  return (
    <RuntimeContext.Provider value={runtime}>
      <ConversationProvider controller={runtime.controller}>
        {children}
      </ConversationProvider>
    </RuntimeContext.Provider>
  );
}

/** El runtime de la integración protegida (lanza fuera del provider). */
export function useProtectedWorkspace(): ProtectedWorkspaceRuntime {
  const runtime = useContext(RuntimeContext);
  if (runtime === null) {
    throw new Error(
      "useProtectedWorkspace debe usarse dentro de ProtectedWorkspaceProvider",
    );
  }
  return runtime;
}

/** El runtime si hay provider; `null` en la rama anterior (nunca lanza): es
 *  la vía con la que `Workspace` detecta el modo protegido. */
export function useProtectedWorkspaceOptional(): ProtectedWorkspaceRuntime | null {
  return useContext(RuntimeContext);
}

/** Snapshot observable del estado de la ruta protegida (referencia estable
 *  entre cambios: seguro para `useSyncExternalStore`). */
export function useProtectedWorkspaceSnapshot() {
  const runtime = useProtectedWorkspace();
  return useSyncExternalStore(
    runtime.subscribe,
    runtime.getSnapshot,
    runtime.getSnapshot,
  );
}

/* ─────────────── Variante opcional (rama anterior) ─────────────── */

/** Suscripción y snapshot neutros de la rama anterior: fuera del provider no
 *  hay runtime, y el hook opcional devuelve `null` sin suscribir nada
 *  (referencias estables de módulo: `useSyncExternalStore` exige identidades
 *  estables entre renders). */
const NEVER_SUBSCRIBE = (): (() => void) => () => undefined;
const NULL_SNAPSHOT = () => null;

/** Como `useProtectedWorkspaceSnapshot`, pero `null` fuera del provider
 *  (nunca lanza): es la variante que consume `Workspace`, que se renderiza en
 *  las ramas y solo ramifica su derivación cuando hay ruta protegida. */
export function useProtectedWorkspaceSnapshotOptional() {
  const runtime = useProtectedWorkspaceOptional();
  return useSyncExternalStore(
    runtime === null ? NEVER_SUBSCRIBE : runtime.subscribe,
    runtime === null ? NULL_SNAPSHOT : runtime.getSnapshot,
    runtime === null ? NULL_SNAPSHOT : runtime.getSnapshot,
  );
}
