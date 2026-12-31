/**
 * Capa React del controlador de conversaciones (Fase 2.1E.3B.4).
 *
 * Deliberadamente delgada: React solo CONSUME el controlador
 * (`inferenceController.ts`), que es framework-agnostic y dueño de todo el
 * estado. Ningún componente aquí contiene lógica de negocio ni toca Tauri.
 *
 * Garantías de esta capa:
 * - **Singleton de módulo**: el controlador real se crea una sola vez por
 *   carga de la aplicación. Navegar entre secciones desmonta y remonta
 *   providers y vistas sin duplicar listeners ni reiniciar conversaciones;
 *   el doble montaje de StrictMode comparte el mismo controlador y por tanto
 *   UNA sola suscripción al canal `basalt://inference`.
 * - **`useSyncExternalStore`**: el snapshot es una referencia estable entre
 *   emisiones; el controlador la reconstruye solo cuando hay cambio real.
 * - El consumidor es el AI Workspace (2.1E.3B.5): `ConversationProvider` y
 *   `SupervisorInferenceBridge` se montan en `App.tsx` para que el estado
 *   sobreviva a la navegación. Montar el provider no lanza inferencias ni
 *   consulta el motor: el singleton se limita a escuchar el canal.
 * - Controlador inyectable por prop para pruebas con transporte guionizado;
 *   un controlador inyectado JAMÁS es liberado por el provider (su dueño es
 *   el llamante).
 */

import {
  createContext,
  useContext,
  type ReactNode,
  useEffect,
  useMemo,
  useSyncExternalStore,
} from "react";
import {
  basaltChatCancel,
  basaltChatSend,
  createTauriEventSource,
} from "./inference";
import {
  ConversationController,
  type ConversationSnapshot,
  type InferenceTransport,
} from "./inferenceController";
import { pacedSubscribe } from "./pacedSnapshot";
import { useSupervisorStatus } from "./supervisorStatus";

/* ─────────────── Transporte real y singleton ─────────────── */

const realTransport: InferenceTransport = {
  send: basaltChatSend,
  cancel: basaltChatCancel,
  events: createTauriEventSource(),
};

let singletonController: ConversationController | null = null;

/**
 * Controlador de producción, uno solo por carga de la app. Sobrevive a
 * remontajes y navegación; su suscripción al canal es exactamente una.
 * No se libera nunca: su ciclo de vida es el de la ventana de la app.
 */
export function getSingletonController(): ConversationController {
  if (singletonController === null) {
    singletonController = new ConversationController({ transport: realTransport });
  }
  return singletonController;
}

/* ─────────────── Contexto ─────────────── */

const ControllerContext = createContext<ConversationController | null>(null);

export interface ConversationProviderProps {
  children: ReactNode;
  /**
   * Controlador alternativo (pruebas, dueños propios). Si se omite, se usa
   * el singleton de módulo. El provider nunca libera un controlador.
   */
  controller?: ConversationController;
}

export function ConversationProvider({
  children,
  controller,
}: ConversationProviderProps) {
  const active = controller ?? getSingletonController();
  return (
    <ControllerContext.Provider value={active}>
      {children}
    </ControllerContext.Provider>
  );
}

/** El controlador del contexto (lanzar envíos/cancelaciones por su API). */
export function useConversationController(): ConversationController {
  const controller = useContext(ControllerContext);
  if (controller === null) {
    throw new Error(
      "useConversationController debe usarse dentro de ConversationProvider",
    );
  }
  return controller;
}

/**
 * Snapshot observable del estado (conversaciones, turno activo, generación).
 * Referencia estable entre cambios: seguro para `useSyncExternalStore`.
 * Mientras el modelo escribe, el texto se pinta a ritmo de lectura y no con
 * cada palabra (`pacedSnapshot.ts`).
 */
export function useConversationSnapshot(): ConversationSnapshot {
  const controller = useConversationController();
  const subscribe = useMemo(() => pacedSubscribe(controller), [controller]);
  return useSyncExternalStore(
    subscribe,
    controller.getSnapshot,
    controller.getSnapshot,
  );
}

/* ─────────────── Puente con el supervisor ─────────────── */

/** El supervisor mira una vez por segundo si el proceso vive
 *  (`monitor_interval`, `supervisor.rs`): una respuesta se corta antes de que él
 *  lo sepa. Pasado esto, ya lo sabe. */
const SUPERVISOR_NOTICES_MS = 1_500;

/**
 * Conecta el estado del supervisor (motor gestionado) con el controlador:
 * - el `profileId` del servicio en ejecución alimenta los envíos (el único
 *   que el backend puede atender: el frontend nunca aporta URL ni puerto);
 * - parada, cambio de generación o pérdida del servicio cierran como
 *   `disconnected` cualquier turno en vuelo (el controlador conserva el
 *   parcial). Un motor disponible NO implica inferencia activa: aquí solo
 *   se observa; nunca se lanza ni se reinicia nada;
 * - y al revés: una respuesta que acaba mal hace volver a mirar el motor, que
 *   puede haberse parado solo (con el modelo listo nadie lo sondea).
 *
 * Debe montarse una sola vez dentro de `ConversationProvider` y de
 * `SupervisorStatusProvider`, ambos ya en el árbol de `App.tsx`/`main.tsx`
 * desde la fase 2.1E.3B.5.
 */
export function useSupervisorInferenceSync(): void {
  const controller = useConversationController();
  const { status, refresh } = useSupervisorStatus();
  useEffect(() => {
    let timer: number | undefined;
    const stop = controller.onTurnFailed(() => {
      window.clearTimeout(timer);
      void refresh().then((seen) => {
        if (seen?.state === "ready") {
          timer = window.setTimeout(() => void refresh(), SUPERVISOR_NOTICES_MS);
        }
      });
    });
    return () => {
      stop();
      window.clearTimeout(timer);
    };
  }, [controller, refresh]);
  useEffect(() => {
    if (status === null) return;
    if (status.active && status.profileId !== null) {
      controller.setProfileId(status.profileId);
    }
    controller.handleSupervisorStatus(status);
  }, [status, controller]);
}

/**
 * Componente pegamento (Fase 2.1E.3B.5): monta `useSupervisorInferenceSync`
 * en un único punto del árbol — dentro de `ConversationProvider` y de
 * `SupervisorStatusProvider`, montados ambos en la raíz de `App.tsx`. No
 * pinta nada, no lanza inferencias y no sondea: solo refleja el estado real
 * del supervisor en el controlador (lo que cierra como `disconnected` un
 * turno en vuelo si el motor se detiene, cambie o el usuario navegue a otra
 * sección). Bajo StrictMode se monta dos veces pero comparte el singleton,
 * así que sigue habiendo UNA suscripción al canal y `handleSupervisorStatus`
 * es idempotente para un mismo estado.
 */
export function SupervisorInferenceBridge() {
  useSupervisorInferenceSync();
  return null;
}
