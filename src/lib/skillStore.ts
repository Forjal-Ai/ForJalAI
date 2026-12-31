/**
 * Las habilidades que tiene el usuario (T9, fase 1): una sola lista para su sección y
 * para el cuadro de escribir. Se lee al entrar y al abrir el panel; en reposo, nada.
 */
import { useSyncExternalStore } from "react";
import { skillsList, type SkillDto } from "./skills";

export interface SkillsSnapshot {
  /** `null` = todavía no se han leído. */
  readonly list: readonly SkillDto[] | null;
  /** Por qué no se han podido leer. */
  readonly error: unknown;
}

const EMPTY: SkillsSnapshot = { list: null, error: null };

export class SkillStore {
  private value = EMPTY;
  private readonly listeners = new Set<() => void>();
  /** Solo cuenta la última lectura: una más antigua no pisa lo que se acaba de hacer. */
  private latest = 0;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): SkillsSnapshot => this.value;

  private set(value: SkillsSnapshot): void {
    this.value = value;
    for (const listener of [...this.listeners]) listener();
  }

  /** `compare`: también se mira si las originales han cambiado. */
  async load(compare: boolean): Promise<void> {
    const mine = (this.latest += 1);
    let next: SkillsSnapshot;
    try {
      next = { list: await skillsList(compare), error: null };
    } catch (error) {
      next = { list: this.value.list, error };
    }
    if (this.latest === mine) this.set(next);
  }

  /** Lo que contesta Rust tras un cambio: es la lista como ha quedado. */
  put(list: readonly SkillDto[]): void {
    this.latest += 1;
    this.set({ list, error: null });
  }
}

let store: SkillStore | null = null;
/** Uno solo por carga de la aplicación. */
export function getSkillStore(): SkillStore {
  store ??= new SkillStore();
  return store;
}

/** EXCLUSIVO DE PRUEBAS. */
export function resetSkillStoreForTests(): void {
  store = null;
}

export function useSkills(): SkillsSnapshot {
  const current = getSkillStore();
  return useSyncExternalStore(current.subscribe, current.getSnapshot);
}
