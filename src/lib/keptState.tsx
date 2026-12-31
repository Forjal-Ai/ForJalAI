/**
 * Estado que sobrevive a cambiar de sección (T6, fase 5b).
 *
 * `App` solo monta la página que se mira: lo que hubiera en las demás se
 * pierde. Aquí vive, por encima de ellas, lo que el usuario espera encontrar
 * como lo dejó: dónde estaba, lo escrito a medias y lo que se está calculando.
 * Dura lo que la app abierta; nada se guarda en disco.
 *
 * Sin `KeptStateProvider` (pruebas de una pieza suelta) se comporta como un
 * estado normal del componente.
 */
import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

class Kept {
  private values = new Map<string, unknown>();
  private listeners = new Set<() => void>();

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  get<T>(key: string, missing: T): T {
    return this.values.has(key) ? (this.values.get(key) as T) : missing;
  }
  set(key: string, value: unknown) {
    this.values.set(key, value);
    for (const listener of [...this.listeners]) listener();
  }
}

const KeptContext = createContext<Kept | null>(null);

export function KeptStateProvider({ children }: { children: ReactNode }) {
  const [kept] = useState(() => new Kept());
  return <KeptContext.Provider value={kept}>{children}</KeptContext.Provider>;
}

function useStore(): Kept {
  const [own] = useState(() => new Kept());
  return useContext(KeptContext) ?? own;
}

/** Como `useState`, pero el valor sigue ahí al volver. Se puede escribir
 *  también desde una respuesta que llega con la página ya cerrada. */
export function useKeptState<T>(key: string, initial: T): [T, (next: T | ((current: T) => T)) => void] {
  const store = useStore();
  const first = useRef(initial);
  const value = useSyncExternalStore(store.subscribe, () => store.get(key, first.current));
  const set = useCallback(
    (next: T | ((current: T) => T)) =>
      store.set(
        key,
        typeof next === "function" ? (next as (current: T) => T)(store.get(key, first.current)) : next,
      ),
    [store, key],
  );
  return [value, set];
}

/** Lo mismo sin volver a pintar al cambiar: para apuntar un borrador. */
export function useKeptNote<T>(key: string): { read: () => T | undefined; write: (value: T) => void } {
  const store = useStore();
  return useMemo(() => {
    const own = `note:${key}`;
    // Nadie pinta con esta clave: avisar no cambia ninguna pantalla.
    return {
      read: () => store.get<T | undefined>(own, undefined),
      write: (value: T) => store.set(own, value),
    };
  }, [store, key]);
}
