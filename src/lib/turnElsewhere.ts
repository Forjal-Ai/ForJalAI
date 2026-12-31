/**
 * El modelo contesta a una pregunta cada vez en toda la app. Chat y Programar
 * llevan cada uno sus conversaciones (T8, fase 2), así que cada uno tiene que
 * saber si el modelo está ocupado con el otro.
 */
import { useSyncExternalStore } from "react";
import type { ConversationController } from "./inferenceController";

/** Dónde están esas conversaciones: el Chat o Programar. */
export type TurnSection = "playground" | "coding";

const controllers = new Map<ConversationController, TurnSection>();
const listeners = new Set<() => void>();

const notify = (): void => {
  for (const listener of [...listeners]) listener();
};

/** Apunta las conversaciones de una sección. Devuelve cómo quitarlas. */
export function watchTurns(controller: ConversationController, section: TurnSection): () => void {
  controllers.set(controller, section);
  const stop = controller.subscribe(notify);
  notify();
  return () => {
    stop();
    controllers.delete(controller);
    notify();
  };
}

const subscribe = (listener: () => void): (() => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};

/** ¿Está contestando en otra sección que no es la de `mine`? */
export function useTurnElsewhere(mine: ConversationController): boolean {
  const read = (): boolean =>
    [...controllers.keys()].some((controller) => controller !== mine && controller.answering);
  return useSyncExternalStore(subscribe, read);
}

/** ¿Está contestando en alguna sección? */
export function useAnyTurn(): boolean {
  const read = (): boolean => [...controllers.keys()].some((controller) => controller.answering);
  return useSyncExternalStore(subscribe, read);
}

/** La sección en la que una aplicación espera permiso (T9, fase 2c); `null` = en ninguna. */
export function usePermissionSection(): TurnSection | null {
  const read = (): TurnSection | null => {
    for (const [controller, section] of controllers) {
      if (controller.waitingPermissionIn !== null) return section;
    }
    return null;
  };
  return useSyncExternalStore(subscribe, read);
}
