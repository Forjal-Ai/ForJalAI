/**
 * Pruebas de la capa React de la ruta protegida oficial (T0.I6/T0.I6-A):
 * detección de modo, singleton de módulo y contrato de los hooks de contexto.
 *
 * Se ejercitan con React real (y StrictMode) y el IPC de Tauri sustituido por
 * un mock: ningún comando real se invoca. Lo que se fija aquí:
 *
 * 1. **Detección de modo** (`useProtectedWorkspaceMode`, T0.I6-A
 *    fail-closed): el frontend no lee la variable de entorno de arranque; el
 *    modo lo DECLARA el backend en su estado (`active`). `detecting` hasta la
 *    primera lectura; después `protected` (activo) o `legacy` (inactivo
 *    AUTORIZADO). Un rechazo o una forma no reconocida NO selecciona
 *    silenciosamente la arquitectura antigua: se declara `error` con su
 *    código/mensaje. Fuera del runtime de Tauri no hay backend que consulte
 *    (no hay transporte IPC): rige `legacy` sin invocar ningún comando.
 * 2. **Single-flight de módulo**: la detección se consulta UNA sola vez por
 *    carga de app (StrictMode: el doble montaje comparte la consulta; no se
 *    duplica el comando).
 * 3. **Singleton de módulo**: el runtime protegido se crea una sola vez y
 *    sobrevive a remontajes; `resetProtectedRuntimeForTests` lo libera.
 * 4. **Hooks de contexto**: `useProtectedWorkspaceOptional` devuelve `null`
 *    fuera del provider (rama anterior, nunca lanza); `useProtectedWorkspace`
 *    lanza fuera del provider.
 */

import { StrictMode, type ReactNode } from "react";
import { act, cleanup, renderHook } from "@testing-library/react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";

// El IPC de Tauri se sustituye por un mock: `detectProtectedMode` llama a
// `protectedStatus(createTauriProtectedIpc())`, que usa `invoke`.
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class FakeChannel {
    constructor(_onMessage: (message: unknown) => void) {
      // La detección de modo no crea canales: solo turn.begin lo haría.
    }
    toJSON(): string {
      return "__CHANNEL__:0";
    }
  },
}));

import {
  getProtectedRuntime,
  ProtectedWorkspaceProvider,
  resetProtectedModeForTests,
  resetProtectedRuntimeForTests,
  useProtectedWorkspace,
  useProtectedWorkspaceMode,
  useProtectedWorkspaceOptional,
} from "../protectedWorkspaceStore";
import { fakeProtectedStatus, flush } from "./protectedWorkspaceTestKit";

beforeAll(() => {
  // Detección de runtime de escritorio (isTauriRuntime): sin esto, la
  // detección se comporta como "navegador" (sin backend que consultar) y no
  // invoca el comando. Las pruebas que ejercitan el navegador lo retiran.
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

beforeEach(() => {
  // Detección y runtime son estado de módulo: cada prueba empieza en limpio.
  resetProtectedModeForTests();
  resetProtectedRuntimeForTests();
  invokeMock.mockReset();
});

afterEach(() => {
  cleanup();
  resetProtectedModeForTests();
  resetProtectedRuntimeForTests();
  // El runtime de escritorio se restaura (el navegador lo retira puntual).
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

describe("useProtectedWorkspaceMode — detección declarada por el backend", () => {
  it("empieza en `detecting` y pasa a `protected` cuando el backend lo declara activo", async () => {
    invokeMock.mockResolvedValue(fakeProtectedStatus({ active: true }));
    const { result } = renderHook(() => useProtectedWorkspaceMode());
    // Primera renderización: la lectura aún no resuelve.
    expect(result.current.mode).toBe("detecting");
    expect(result.current.error).toBeNull();
    await act(async () => {
      await flush();
    });
    expect(result.current.mode).toBe("protected");
    expect(result.current.error).toBeNull();
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith("protected_status", {});
  });

  it("pasa a `legacy` cuando el backend declara el modo inactivo", async () => {
    invokeMock.mockResolvedValue(fakeProtectedStatus({ active: false }));
    const { result } = renderHook(() => useProtectedWorkspaceMode());
    expect(result.current.mode).toBe("detecting");
    await act(async () => {
      await flush();
    });
    // Modo inactivo AUTORIZADO: la aplicación conserva su comportamiento anterior.
    expect(result.current.mode).toBe("legacy");
    expect(result.current.error).toBeNull();
  });

  it("T0.I6-A: un rechazo (comando no registrado) se declara como `error` (NO como `legacy`)", async () => {
    invokeMock.mockRejectedValue({
      code: "notFound",
      message: "comando no registrado",
    });
    const { result } = renderHook(() => useProtectedWorkspaceMode());
    await act(async () => {
      await flush();
    });
    // Fail-closed: ante un fallo de detección NO se selecciona en silencio la
    // arquitectura antigua; se declara el error con su código y mensaje.
    expect(result.current.mode).toBe("error");
    expect(result.current.error).toEqual({
      code: "notFound",
      message: "comando no registrado",
    });
  });

  it("T0.I6-A: una forma no reconocida del estado también se declara como `error`", async () => {
    invokeMock.mockResolvedValue({ route: "protected-workspace" }); // incompleto
    const { result } = renderHook(() => useProtectedWorkspaceMode());
    await act(async () => {
      await flush();
    });
    expect(result.current.mode).toBe("error");
    expect(result.current.error?.code).toBe("malformedResponse");
  });

  it("T0.I6-A: un rechazo sin forma declarada también produce `error`", async () => {
    invokeMock.mockRejectedValue("caída del transporte IPC");
    const { result } = renderHook(() => useProtectedWorkspaceMode());
    await act(async () => {
      await flush();
    });
    expect(result.current.mode).toBe("error");
    expect(result.current.error?.code).toBe("ipcRejected");
  });

  it("T0.I6-A: fuera del runtime de Tauri rige `legacy` SIN consultar (no hay transporte IPC)", async () => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    const { result } = renderHook(() => useProtectedWorkspaceMode());
    expect(result.current.mode).toBe("detecting");
    await act(async () => {
      await flush();
    });
    // No hay backend que consultar: la consulta IPC no «falla», no existe el
    // transporte. La arquitectura anterior rige con degradación honesta.
    expect(result.current.mode).toBe("legacy");
    expect(result.current.error).toBeNull();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("single-flight de módulo: el doble montaje NO duplica la consulta", async () => {
    invokeMock.mockResolvedValue(fakeProtectedStatus({ active: true }));
    // Dos instancias del hook montadas a la vez (StrictMode): comparten la
    // MISMA consulta de módulo (un solo `protected_status`).
    const first = renderHook(() => useProtectedWorkspaceMode());
    const second = renderHook(() => useProtectedWorkspaceMode());
    await act(async () => {
      await flush();
    });
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(first.result.current.mode).toBe("protected");
    expect(second.result.current.mode).toBe("protected");
  });

  it("single-flight: el error de detección también se comparte (no se reintenta en silencio)", async () => {
    invokeMock.mockRejectedValue({
      code: "notFound",
      message: "comando no registrado",
    });
    const first = renderHook(() => useProtectedWorkspaceMode());
    const second = renderHook(() => useProtectedWorkspaceMode());
    await act(async () => {
      await flush();
    });
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(first.result.current.mode).toBe("error");
    expect(second.result.current.mode).toBe("error");
  });
});

describe("singleton de módulo del runtime protegido", () => {
  it("getProtectedRuntime devuelve la MISMA instancia (sobrevive a remontajes)", () => {
    const first = getProtectedRuntime();
    const second = getProtectedRuntime();
    expect(second).toBe(first);
  });

  it("resetProtectedRuntimeForTests libera el singleton (ruta fresca después)", () => {
    const first = getProtectedRuntime();
    resetProtectedRuntimeForTests();
    const second = getProtectedRuntime();
    expect(second).not.toBe(first);
  });
});

describe("hooks de contexto de la ruta protegida", () => {
  it("useProtectedWorkspaceOptional devuelve null fuera del provider (rama anterior)", () => {
    const { result } = renderHook(() => useProtectedWorkspaceOptional());
    expect(result.current).toBeNull();
  });

  it("useProtectedWorkspace lanza fuera del provider", () => {
    expect(() => renderHook(() => useProtectedWorkspace())).toThrow(
      /ProtectedWorkspaceProvider/,
    );
  });
});

describe("ProtectedWorkspaceProvider bajo StrictMode", () => {
  it("el provider sirve el runtime del singleton (doble montaje, un runtime)", async () => {
    // El provider monta el runtime del singleton y llama a `start()` (que lee
    // el estado declarado). Con el IPC mockeado, `start()` despacha la lectura
    // de estado sin tocar Tauri real. El doble montaje de StrictMode NO crea
    // un segundo runtime (singleton de módulo + `start()` idempotente).
    invokeMock.mockImplementation((command: string) => {
      if (command === "protected_status") {
        return Promise.resolve(fakeProtectedStatus({ active: true }));
      }
      // Listado de conversaciones: base vacía (arreglo válido).
      return Promise.resolve([]);
    });
    function ProviderWrapper({ children }: { children: ReactNode }) {
      return (
        <StrictMode>
          <ProtectedWorkspaceProvider>{children}</ProtectedWorkspaceProvider>
        </StrictMode>
      );
    }
    const { result } = renderHook(() => useProtectedWorkspaceOptional(), {
      wrapper: ProviderWrapper,
    });
    await act(async () => {
      await flush();
    });
    // El runtime del contexto es el singleton de módulo (uno solo).
    expect(result.current).toBe(getProtectedRuntime());
    // La lectura de estado se despachó (una sola vez: idempotente).
    expect(invokeMock).toHaveBeenCalledWith("protected_status", {});
  });
});
