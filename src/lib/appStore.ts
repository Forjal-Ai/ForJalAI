/**
 * Las aplicaciones que tiene el usuario (T9, fase 2): una sola lista para su pestaña y
 * para el cuadro de escribir. Se lee al entrar y al abrir el panel. Solo se vuelve a
 * mirar sola mientras algo se está instalando o hay alguna en marcha a la vista; en
 * reposo, nada.
 */
import { useEffect, useSyncExternalStore } from "react";
import { appsList, type AppsDto } from "./apps";

export interface AppsSnapshot {
  /** `null` = todavía no se han leído. */
  readonly value: AppsDto | null;
  /** Por qué no se han podido leer. */
  readonly error: unknown;
}

const EMPTY: AppsSnapshot = { value: null, error: null };
/** Cada cuánto se mira cómo va una instalación, y lo que usa la que está en marcha. */
const INSTALLING_MS = 500;
const RUNNING_MS = 10_000;

export class AppStore {
  private snapshot = EMPTY;
  private readonly listeners = new Set<() => void>();
  /** Solo cuenta la última lectura: una más antigua no pisa lo que se acaba de hacer. */
  private latest = 0;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): AppsSnapshot => this.snapshot;

  private set(snapshot: AppsSnapshot): void {
    this.snapshot = snapshot;
    for (const listener of [...this.listeners]) listener();
  }

  async load(): Promise<void> {
    const mine = (this.latest += 1);
    let next: AppsSnapshot;
    try {
      next = { value: await appsList(), error: null };
    } catch (error) {
      next = { value: this.snapshot.value, error };
    }
    if (this.latest === mine) this.set(next);
  }

  /** Lo que contesta Rust tras un cambio: es la lista como ha quedado. */
  put(value: AppsDto): void {
    this.latest += 1;
    this.set({ value, error: null });
  }
}

let store: AppStore | null = null;
/** Uno solo por carga de la aplicación. */
export function getAppStore(): AppStore {
  store ??= new AppStore();
  return store;
}

/** EXCLUSIVO DE PRUEBAS. */
export function resetAppStoreForTests(): void {
  store = null;
}

export function useApps(): AppsSnapshot {
  const current = getAppStore();
  return useSyncExternalStore(current.subscribe, current.getSnapshot);
}

/** Mientras se ve la pestaña: cómo va lo que se instala, y qué hay en marcha. */
export function useAppsWatch(enabled: boolean): void {
  const { value } = useApps();
  const installing = value?.apps.some(({ state }) => state === "installing") === true;
  const running = value?.apps.some(({ ramBytes }) => ramBytes !== null) === true;
  const every = !enabled ? null : installing ? INSTALLING_MS : running ? RUNNING_MS : null;
  useEffect(() => {
    if (every === null) return undefined;
    const timer = setInterval(() => {
      if (!document.hidden) void getAppStore().load();
    }, every);
    return () => clearInterval(timer);
  }, [every]);
}
