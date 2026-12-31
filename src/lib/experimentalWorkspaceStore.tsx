/**
 * Capa React del runtime de integración experimental del AI Workspace (T0.I4).
 *
 * Deliberadamente delgada (mismo patrón que `inferenceStore.tsx`): React solo
 * CONSUME el runtime (`experimentalWorkspace.ts`), que es framework-agnostic y
 * dueño de todo el estado de la ruta. Ningún componente aquí contiene lógica
 * de negocio ni toca Tauri.
 *
 * Garantías de esta capa:
 * - **Singleton de módulo**: el runtime real se crea una sola vez por carga de
 *   la aplicación (sobrevive a remontajes, StrictMode y navegación; `start()`
 *   es idempotente, así que el doble montaje no duplica la lectura de estado).
 * - **`ConversationProvider` anidado**: el árbol de conversaciones lo sirve el
 *   `controller` del runtime, de modo que `Workspace` consume
 *   `useConversationController`/`useConversationSnapshot` exactamente igual que
 *   en producción —la única diferencia es el transporte puente (gateway
 *   experimental) y las operaciones de ruta de este contexto—.
 * - **`useSyncExternalStore`**: el snapshot de la ruta es una referencia
 *   estable entre emisiones.
 * - `useExperimentalWorkspaceOptional` devuelve `null` fuera de este provider:
 *   la rama de producción de la UI no se entera de la existencia de la ruta
 *   experimental (compilación normal intacta).
 */

import {
  createContext,
  useContext,
  useEffect,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { ConversationProvider } from "./inferenceStore";
import {
  ExperimentalWorkspaceRuntime,
  type ExperimentalWorkspaceSnapshot,
} from "./experimentalWorkspace";
import { createTauriExperimentalIpc } from "./experimentalIpc";

/* ─────────────── Singleton de módulo ─────────────── */

let singletonRuntime: ExperimentalWorkspaceRuntime | null = null;

/**
 * Runtime experimental, uno solo por carga de la aplicación. Se crea perezoso
 * (la ventana de producción y el navegador puro nunca lo instancian) y no se
 * libera: su ciclo de vida es el de la ventana experimental.
 */
export function getExperimentalRuntime(): ExperimentalWorkspaceRuntime {
  if (singletonRuntime === null) {
    singletonRuntime = new ExperimentalWorkspaceRuntime({
      ipc: createTauriExperimentalIpc(),
    });
  }
  return singletonRuntime;
}

/**
 * EXCLUSIVO DE PRUEBAS: libera el singleton de módulo (descarta el runtime
 * en curso) para que cada prueba comience con una ruta fresca. La aplicación
 * real NUNCA lo llama: el ciclo de vida del runtime es el de la ventana
 * experimental (ver `getExperimentalRuntime`). Equivale a la propiedad
 * «controlador inyectable por prop para pruebas» de `ConversationProvider`,
 * pero para el singleton de módulo de la ruta experimental.
 */
export function resetExperimentalRuntimeForTests(): void {
  singletonRuntime?.dispose();
  singletonRuntime = null;
}

/* ─────────────── Contexto ─────────────── */

const RuntimeContext = createContext<ExperimentalWorkspaceRuntime | null>(null);

export interface ExperimentalWorkspaceProviderProps {
  children: ReactNode;
}

/**
 * Provider de la ruta experimental: monta el runtime como contexto y sirve su
 * `controller` al `ConversationProvider` (la UI de conversaciones no sabe qué
 * transporte hay debajo). El runtime se inicia al montar (idempotente).
 */
export function ExperimentalWorkspaceProvider({
  children,
}: ExperimentalWorkspaceProviderProps) {
  const runtime = getExperimentalRuntime();
  useEffect(() => {
    runtime.start();
  }, [runtime]);
  return (
    <RuntimeContext.Provider value={runtime}>
      <ConversationProvider controller={runtime.controller}>
        {children}
      </ConversationProvider>
    </RuntimeContext.Provider>
  );
}

/** El runtime de la integración experimental (lanza fuera del provider). */
export function useExperimentalWorkspace(): ExperimentalWorkspaceRuntime {
  const runtime = useContext(RuntimeContext);
  if (runtime === null) {
    throw new Error(
      "useExperimentalWorkspace debe usarse dentro de ExperimentalWorkspaceProvider",
    );
  }
  return runtime;
}

/** El runtime si hay provider; `null` en la rama de producción (nunca lanza):
 *  es la única vía con la que `Workspace` detecta el modo experimental. */
export function useExperimentalWorkspaceOptional(): ExperimentalWorkspaceRuntime | null {
  return useContext(RuntimeContext);
}

/** Snapshot observable del estado de la ruta (referencia estable entre
 *  cambios: seguro para `useSyncExternalStore`). */
export function useExperimentalWorkspaceSnapshot(): ExperimentalWorkspaceSnapshot {
  const runtime = useExperimentalWorkspace();
  return useSyncExternalStore(
    runtime.subscribe,
    runtime.getSnapshot,
    runtime.getSnapshot,
  );
}

/* ─────────────── Variante opcional (rama de producción) ─────────────── */

/** Suscripción y snapshot neutros de la rama de producción: fuera del
 *  provider no hay runtime, y el hook opcional devuelve `null` sin suscribir
 *  nada (referencias estables de módulo: `useSyncExternalStore` exige
 *  identidades estables entre renders). */
const NEVER_SUBSCRIBE = (): (() => void) => () => undefined;
const NULL_SNAPSHOT = (): ExperimentalWorkspaceSnapshot | null => null;

/** Como `useExperimentalWorkspaceSnapshot`, pero `null` fuera del provider
 *  (nunca lanza): es la variante que consume `Workspace`, que se renderiza en
 *  las dos ramas y solo ramifica su derivación cuando hay ruta experimental. */
export function useExperimentalWorkspaceSnapshotOptional(): ExperimentalWorkspaceSnapshot | null {
  const runtime = useExperimentalWorkspaceOptional();
  return useSyncExternalStore(
    runtime === null ? NEVER_SUBSCRIBE : runtime.subscribe,
    runtime === null ? NULL_SNAPSHOT : runtime.getSnapshot,
    runtime === null ? NULL_SNAPSHOT : runtime.getSnapshot,
  );
}
