/**
 * Estado compartido de la conexión con el motor (Fase 2.0).
 *
 * Mantiene el último resultado real de `engine_check` para que Dashboard y
 * Engine Studio muestren siempre la misma información, obtenida una sola vez.
 * Al montar (y al cambiar el puerto configurado) lanza una comprobación
 * automática, solo cuando hay puerto configurado y runtime de Tauri. La
 * comprobación automática se puede desactivar (`autoQuery={false}`, T0.I4):
 * la ventana experimental no consulta este comando porque en esa compilación
 * ni siquiera está registrado.
 */

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { engineCheck, isTauriRuntime, type EngineCheckResultDto } from "./engine";
import { usePreferences } from "./preferences";

export interface EngineStatusValue {
  /** Última comprobación terminada, o `null` si nunca se ha completado. */
  readonly result: EngineCheckResultDto | null;
  /** Una comprobación está en curso. */
  readonly checking: boolean;
  /** El entorno permite consultar el backend (dentro de Tauri). */
  readonly runtimeAvailable: boolean;
  /** Comprueba el puerto indicado (el que aporta el formulario de Engine Studio). */
  readonly check: (port: number) => Promise<void>;
  /** Repite la comprobación del puerto configurado. */
  readonly refresh: () => Promise<void>;
}

const EngineStatusContext = createContext<EngineStatusValue | null>(null);

export interface EngineStatusProviderProps {
  children: ReactNode;
  /**
   * Comprobación automática al montar (y al cambiar el puerto configurado).
   * `true` por defecto (comportamiento de producción). La ventana
   * experimental lo pone a `false`: en esa compilación el comando
   * `engine_check` ni siquiera está registrado y consultarlo solo
   * produciría un rechazo declarado sin información (T0.I4).
   */
  autoQuery?: boolean;
}

export function EngineStatusProvider({
  children,
  autoQuery = true,
}: EngineStatusProviderProps) {
  const { enginePort } = usePreferences();
  const [result, setResult] = useState<EngineCheckResultDto | null>(null);
  const [checking, setChecking] = useState(false);
  const runtimeAvailable = isTauriRuntime();

  // Secuencia de peticiones: si dos comprobaciones se solapan, solo gana la
  // última; así el resultado mostrado nunca pertenece a una petición obsoleta.
  const sequence = useRef(0);
  // Evita repetir la comprobación automática (también bajo StrictMode).
  const autoCheckedPort = useRef<number | null>(null);

  const check = useCallback(async (port: number) => {
    if (!runtimeAvailable) return;
    const request = ++sequence.current;
    setChecking(true);
    try {
      const response = await engineCheck(port);
      if (request === sequence.current) setResult(response);
    } finally {
      if (request === sequence.current) setChecking(false);
    }
  }, [runtimeAvailable]);

  const refresh = useCallback(async () => {
    if (enginePort === null) return;
    await check(enginePort);
  }, [check, enginePort]);

  useEffect(() => {
    if (!autoQuery) return;
    if (!runtimeAvailable || enginePort === null) return;
    if (autoCheckedPort.current === enginePort) return;
    autoCheckedPort.current = enginePort;
    void check(enginePort);
  }, [autoQuery, check, enginePort, runtimeAvailable]);

  const value: EngineStatusValue = { result, checking, runtimeAvailable, check, refresh };

  return (
    <EngineStatusContext.Provider value={value}>
      {children}
    </EngineStatusContext.Provider>
  );
}

/** Acceso al estado real del motor; lanza si se usa fuera del proveedor. */
export function useEngineStatus(): EngineStatusValue {
  const ctx = useContext(EngineStatusContext);
  if (ctx === null) {
    throw new Error("useEngineStatus debe usarse dentro de EngineStatusProvider");
  }
  return ctx;
}
