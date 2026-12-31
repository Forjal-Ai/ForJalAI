/**
 * Pruebas de regresiÃƒÂ³n de la sincronizaciÃƒÂ³n supervisor Ã¢â€ â€ motor gestionado
 * (defectos A y B de la Fase 2.1E.3A, corregidos en la 2.1E.3A.1).
 *
 * Se ejercitan los dos contextos reales (SupervisorStatusProvider y
 * ManagedEngineStatusProvider) bajo StrictMode con un puente IPC falso:
 * ningÃƒÂºn puerto real se consulta y ningÃƒÂºn proceso se lanza.
 */
import { StrictMode, type ReactNode } from "react";
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un backend guionizado: las pruebas
// verifican la lÃƒÂ³gica de estado del frontend sin tocar processes reales.
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import {
  ManagedEngineStatusProvider,
  useManagedEngineStatus,
} from "../managedEngineStatus";
import { SupervisorStatusProvider, useSupervisorStatus } from "../supervisorStatus";
import {
  SUPERVISOR_POLL_INTERVAL_MS,
  SUPERVISOR_WATCH_DEADLINE_MS,
} from "../supervisorStatus";
import type {
  ManagedEngineModelDto,
  ManagedEngineStatusDto,
  SupervisorStatusDto,
} from "../supervisor";

beforeAll(() => {
  // DetecciÃƒÂ³n de runtime de escritorio (isTauriRuntime).
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

afterEach(() => {
  cleanup();
  invokeMock.mockReset();
});

/* Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬ Backend falso guionizado Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬ */

function supervisorStatus(overrides: Partial<SupervisorStatusDto> = {}): SupervisorStatusDto {
  return {
    state: "stopped",
    generation: 1,
    pid: null,
    exitCode: null,
    uptimeMs: null,
    lastError: null,
    profileId: null,
    startRequests: 0,
    stopRequests: 0,
    restartRequests: 0,
    readyCount: 0,
    unexpectedTerminations: 0,
    active: false,
    ...overrides,
  };
}

function managedStatus(overrides: Partial<ManagedEngineStatusDto> = {}): ManagedEngineStatusDto {
  return {
    present: false,
    state: "stopped",
    generation: null,
    profileId: null,
    // Sin ejecución no hay motor que declarar (T1.7B): `null`, nunca un
    // motor inventado.
    engine: null,
    port: null,
    url: null,
    checkedAtMs: Date.now(),
    httpStatus: null,
    identity: "notChecked",
    serviceVerified: false,
    models: [],
    errorCode: null,
    error: null,
    ...overrides,
  };
}

/**
 * guion: cola de respuestas por comando. La ÃƒÂºltima respuesta se mantiene
 * ("sticky") para llamadas adicionales, como harÃƒÂ­a un backend estable.
 */
type Script = {
  supervisorStatus: SupervisorStatusDto[];
  managedServiceStatus: ManagedEngineStatusDto[];
  supervisorStart?: SupervisorStatusDto[];
  supervisorStop?: SupervisorStatusDto[];
};

function installScript(script: Script): void {
  const queues = new Map<string, unknown[]>();
  let started: SupervisorStatusDto | undefined;
  let stopped: SupervisorStatusDto | undefined;
  queues.set(
    "supervisor_status",
    [...(script.supervisorStatus ?? [])],
  );
  queues.set(
    "managed_service_status",
    [...(script.managedServiceStatus ?? [])],
  );
  if (script.supervisorStart !== undefined) {
    const [first, ...rest] = script.supervisorStart;
    started = first;
    queues.set("supervisor_status_after_start", rest);
  }
  if (script.supervisorStop !== undefined) {
    const [first, ...rest] = script.supervisorStop;
    stopped = first;
    queues.set("supervisor_status_after_stop", rest);
  }
  const sticky = new Map<string, unknown>();

  invokeMock.mockImplementation(async (command: string) => {
    // PequeÃƒÂ±a asÃƒÂ­ncrona: el IPC real nunca resuelve de forma sincrÃƒÂ³nica, asÃƒÂ­
    // la respuesta siempre llega despuÃƒÂ©s del ciclo de montaje (StrictMode).
    await new Promise((resolve) => setTimeout(resolve, 10));
    if (command === "supervisor_start") {
      if (started !== undefined) sticky.set("supervisor_status", started);
      const rest = queues.get("supervisor_status_after_start");
      if (rest !== undefined && rest.length > 0) {
        sticky.set("supervisor_status", rest.shift());
      }
      return started ?? sticky.get("supervisor_status");
    }
    if (command === "supervisor_stop") {
      if (stopped !== undefined) sticky.set("supervisor_status", stopped);
      const rest = queues.get("supervisor_status_after_stop");
      if (rest !== undefined && rest.length > 0) {
        sticky.set("supervisor_status", rest.shift());
      }
      return stopped ?? sticky.get("supervisor_status");
    }
    if (command === "supervisor_status") {
      const queue = queues.get("supervisor_status");
      if (queue !== undefined && queue.length > 0) {
        const next = queue.shift();
        sticky.set("supervisor_status", next);
      }
      return sticky.get("supervisor_status") ?? supervisorStatus();
    }
    if (command === "managed_service_status") {
      const queue = queues.get("managed_service_status");
      if (queue !== undefined && queue.length > 0) {
        const next = queue.shift();
        sticky.set("managed_service_status", next);
      }
      return sticky.get("managed_service_status") ?? managedStatus();
    }
    throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
  });
}

function commandCounts(): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const call of invokeMock.mock.calls) {
    const command = String(call[0]);
    counts[command] = (counts[command] ?? 0) + 1;
  }
  return counts;
}

/* Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬ ArnÃƒÂ©s de doble contexto Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬ */

function wrapper({ children }: { children: ReactNode }) {
  return (
    <StrictMode>
      <SupervisorStatusProvider>
        <ManagedEngineStatusProvider>{children}</ManagedEngineStatusProvider>
      </SupervisorStatusProvider>
    </StrictMode>
  );
}

function useBoth() {
  return {
    sup: useSupervisorStatus(),
    managed: useManagedEngineStatus(),
  };
}

/* Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬ Pruebas Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬Ã¢â€â‚¬ */

describe("motor gestionado: ciclo de vida de las consultas", () => {
  it("se autodetecta al montar y publica la primera respuesta (bajo StrictMode)", async () => {
    installScript({
      supervisorStatus: [supervisorStatus()],
      managedServiceStatus: [managedStatus()],
    });
    const { result } = renderHook(useBoth, { wrapper });

    // SÃƒÂ­ntoma del defecto A: `mountedRef` quedaba en false para siempre, la
    // primera respuesta se descartaba y `checking` no se cerraba nunca.
    await waitFor(() => {
      expect(result.current.managed.result).not.toBeNull();
    });
    expect(result.current.managed.checking).toBe(false);
    expect(result.current.managed.result?.present).toBe(false);
    expect(result.current.sup.status?.state).toBe("stopped");
  });

  it("descarta la respuesta caducada cuando el estado cambia con una consulta en vuelo", async () => {
    // CONTRATO (2.1E.3B.6.5): `managed_service_status` es single-flight —
    // nunca dos consultas simultáneas. Esta prueba sustituye a la que exigía
    // «dos consultas solapadas» (imposible bajo el nuevo contrato sin perder
    // cobertura): ahora el cambio de generación con una consulta pendiente
    // invalida el resultado AL INSTANTE y encadena la lectura nueva al fin de
    // la pendiente. La cobertura se conserva: la respuesta de la generación
    // vieja (899) sigue sin poder pintar nunca, y se añade la garantía de que
    // jamás se solapan dos lecturas del mismo servicio.
    let releaseFirst: ((value: ManagedEngineStatusDto) => void) | null = null;
    let managedCalls = 0;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return supervisorStatus();
      if (command === "managed_service_status") {
        managedCalls += 1;
        if (managedCalls === 1) {
          // Primera consulta (la del montaje) se queda en vuelo.
          return new Promise<ManagedEngineStatusDto>((resolve) => {
            releaseFirst = resolve;
          });
        }
        return managedStatus({
          present: true,
          state: "ready",
          generation: 7,
          serviceVerified: true,
          identity: "verified",
          models: [],
        });
      }
      throw new Error(`comando no guionizado: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });

    // La consulta del montaje está lanzada y pendiente (nunca resuelve sola).
    await waitFor(() => {
      expect(managedCalls).toBe(1);
    });

    // El supervisor publica una generación nueva con la consulta en vuelo.
    act(() => {
      result.current.sup.publish(
        supervisorStatus({
          state: "ready",
          generation: 7,
          active: true,
          profileId: "p1",
          pid: 4242,
          readyCount: 1,
        }),
      );
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
    });
    // Invalidación inmediata: el resultado pendiente ya no representa a nadie.
    expect(result.current.managed.invalidated).toBe(true);
    expect(result.current.managed.result).toBeNull();
    // Single-flight: la lectura nueva se ENCADENA, no se lanza en paralelo.
    expect(managedCalls, "dos consultas de managed_service_status nunca se solapan").toBe(1);

    // La consulta vieja llega tarde y con datos de otra generación (899):
    // su respuesta se descarta y su continuación dispara la lectura vigente.
    await act(async () => {
      (releaseFirst as (value: ManagedEngineStatusDto) => void)(
        managedStatus({
          present: true,
          state: "ready",
          generation: 899,
          serviceVerified: true,
          identity: "verified",
          models: [],
        }),
      );
    });
    await waitFor(() => {
      expect(result.current.managed.result?.generation).toBe(7);
    });
    expect(result.current.managed.invalidated).toBe(false);
    expect(managedCalls).toBe(2);
  });

  it("Ã‚Â«RefrescarÃ‚Â» sigue funcionando tras desmontar y montar de nuevo", async () => {
    installScript({
      supervisorStatus: [supervisorStatus()],
      managedServiceStatus: [managedStatus(), managedStatus({ errorCode: "unreachable" })],
    });
    const first = renderHook(useBoth, { wrapper });
    await waitFor(() => {
      expect(first.result.current.managed.result).not.toBeNull();
    });
    first.unmount();

    const second = renderHook(useBoth, { wrapper });
    await waitFor(() => {
      expect(second.result.current.managed.result).not.toBeNull();
    });
    await act(async () => {
      await second.result.current.managed.refresh();
    });
    expect(second.result.current.managed.checking).toBe(false);
    expect(second.result.current.managed.error).toBe(null);
    expect(
      (commandCounts()["managed_service_status"] ?? 0) >= 2,
      "el segundo montaje debe poder volver a consultar",
    ).toBe(true);
  });
});

describe("reacciones supervisor Ã¢â€ â€™ motor gestionado (defecto B)", () => {
  it("iniciar desde el panel propaga el motor gestionado verificado sin tocar Ã‚Â«RefrescarÃ‚Â»", async () => {
    installScript({
      supervisorStatus: [supervisorStatus()],
      // Tras el arranque, la primera consulta gestionada ve el servicio vivo
      // pero aÃƒÂºn sin verificar; la de la generaciÃƒÂ³n lista ya lo verifica.
      managedServiceStatus: [
        managedStatus(),
        managedStatus({
          present: true,
          state: "starting",
          generation: 2,
          profileId: "p1",
          port: 8091,
          identity: "notChecked",
        }),
        managedStatus({
          present: true,
          state: "ready",
          generation: 2,
          profileId: "p1",
          port: 8091,
          url: "http://127.0.0.1:8091",
          httpStatus: 200,
          identity: "verified",
          serviceVerified: true,
          models: [{ id: "qwen", created: null, ownedBy: null, status: "loaded", asleep: null, contextTokens: null, inputModalities: null, outputModalities: null }],
        }),
      ],
      supervisorStart: [
        supervisorStatus({ state: "starting", generation: 2, active: true, profileId: "p1", pid: 4242 }),
        supervisorStatus({ state: "ready", generation: 2, active: true, profileId: "p1", pid: 4242, readyCount: 1 }),
      ],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await waitFor(() => {
      expect(result.current.managed.result).not.toBeNull();
    });
    const queriesBefore = commandCounts()["managed_service_status"] ?? 0;

    await act(async () => {
      await result.current.sup.command("start", "p1");
    });

    // La transiciÃƒÂ³n la vigila el contexto (no el panel), con lecturas acotadas.
    // CONTRATO (2.1E.3B.6.5): la vigía se acota por plazo en reloj real, no
    // por conteo; el plazo debe cubrir como mínimo el `ready_timeout` de 300 s
    // del supervisor en Rust (`supervisor.rs`), que es lo que el frontend
    // admite esperar. La aserción anterior (`SUPERVISOR_MAX_POLLS > 0`) se
    // sustituye por esta, más fuerte y alineada con el backend: el conteo fijo
    // de lecturas fue precisamente el defecto corregido.
    expect(SUPERVISOR_POLL_INTERVAL_MS).toBeGreaterThan(0);
    expect(SUPERVISOR_WATCH_DEADLINE_MS).toBeGreaterThanOrEqual(300_000);
    await waitFor(
      () => {
        expect(result.current.sup.status?.state).toBe("ready");
        expect(result.current.managed.result?.serviceVerified).toBe(true);
      },
      { timeout: 5000 },
    );
    expect(result.current.managed.result?.present).toBe(true);
    expect(result.current.managed.result?.generation).toBe(2);
    expect(result.current.managed.invalidated).toBe(false);
    // La propagaciÃƒÂ³n fue automÃƒÂ¡tica: se consultÃƒÂ³ el servicio gestionado mÃƒÂ¡s
    // veces que antes de la orden (invalidaciÃƒÂ³n + sondeo fresco por transiciÃƒÂ³n).
    expect(
      (commandCounts()["managed_service_status"] ?? 0) > queriesBefore,
      "el cambio del supervisor debe re-consultar el servicio gestionado",
    ).toBe(true);
  });

  it("detener invalida el resultado verificado y muestra la ausencia real", async () => {
    installScript({
      supervisorStatus: [
        supervisorStatus({
          state: "ready",
          generation: 3,
          active: true,
          profileId: "p1",
          pid: 4242,
          readyCount: 1,
        }),
      ],
      managedServiceStatus: [
        managedStatus({
          present: true,
          state: "ready",
          generation: 3,
          profileId: "p1",
          port: 8091,
          url: "http://127.0.0.1:8091",
          httpStatus: 200,
          identity: "verified",
          serviceVerified: true,
          models: [{ id: "qwen", created: null, ownedBy: null, status: "loaded", asleep: null, contextTokens: null, inputModalities: null, outputModalities: null }],
        }),
        // Respuesta real del backend tras la parada: sin ejecuciÃƒÂ³n.
        managedStatus(),
      ],
      supervisorStop: [
        supervisorStatus({ state: "stopping", generation: 3, active: true, profileId: "p1" }),
        supervisorStatus({ state: "stopped", generation: 3, active: false, profileId: null }),
      ],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await waitFor(() => {
      expect(result.current.managed.result?.serviceVerified).toBe(true);
    });

    await act(async () => {
      // `stop` no usa el identificador de perfil (siempre detiene la ejecución
      // en curso); se pasa por coherencia con la firma del contexto.
      await result.current.sup.command("stop", "p1");
    });

    // Todo a la vez: al pararse se comprueba otra vez, y entre las dos lecturas no hay resultado.
    await waitFor(
      () => {
        expect(result.current.sup.status?.state).toBe("stopped");
        expect(result.current.managed.result?.present).toBe(false);
        expect(result.current.managed.result?.serviceVerified).toBe(false);
        expect(result.current.managed.result?.models.length).toBe(0);
      },
      { timeout: 5000 },
    );
  });

  it("un rechazo de la orden se propaga al llamante y re-consulta el estado", async () => {
    installScript({
      supervisorStatus: [supervisorStatus()],
      managedServiceStatus: [managedStatus()],
    });
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_start") {
        throw new Error("puerto en uso");
      }
      if (command === "supervisor_status") return supervisorStatus();
      if (command === "managed_service_status") return managedStatus();
      throw new Error(`comando no guionizado: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await waitFor(() => {
      expect(result.current.sup.status).not.toBeNull();
    });
    const queriesBefore = commandCounts()["supervisor_status"] ?? 0;

    await expect(
      act(async () => {
        await result.current.sup.command("start", "p1");
      }),
    ).rejects.toThrow("puerto en uso");

    // El estado pudo cambiar aunque la orden fallara: se vuelve a consultar.
    await waitFor(() => {
      expect(
        (commandCounts()["supervisor_status"] ?? 0) > queriesBefore,
        "el fallo de la orden debe provocar una re-consulta del estado",
      ).toBe(true);
    });
  });
});

/* ─────────── Vigilancia de carga del modelo (mismo ciclo de vida) ─────────── */

/**
 * REGRESIÓN (Fase 2.1E.3B.6.5, causa principal del atasco «sin modelo de
 * chat»): con el supervisor en `ready` y el servicio gestionado verificado
 * declarando el modelo todavía `loading`, el motor pasa a `loaded` sin
 * modificar ninguna clave observable del supervisor. Antes de esta fase la
 * tarjeta y el AI Workspace no volvían a consultar NUNCA: el modelo cargado
 * solo aparecía si el usuario pulsaba «Actualizar» o el motor paraba.
 */
function managedModel(
  id: string,
  status: string | null,
  overrides: Partial<ManagedEngineModelDto> = {},
): ManagedEngineModelDto {
  return {
    id,
    created: null,
    ownedBy: null,
    status,
    asleep: null,
    contextTokens: null,
    inputModalities: null,
    outputModalities: null,
    ...overrides,
  };
}

function readyManagedLoading(loading: boolean): ManagedEngineStatusDto {
  return managedStatus({
    present: true,
    state: "ready",
    generation: 5,
    profileId: "p1",
    port: 8091,
    url: "http://127.0.0.1:8091",
    httpStatus: 200,
    identity: "verified",
    serviceVerified: true,
    models: [managedModel("qwen-real", loading ? "loading" : "loaded")],
  });
}

function readySupervisor(): SupervisorStatusDto {
  return supervisorStatus({
    state: "ready",
    generation: 5,
    active: true,
    profileId: "p1",
    pid: 4242,
    readyCount: 1,
  });
}

describe("vigilancia de carga del modelo dentro de una misma generación", () => {
  it("ready + «loading» → «loaded» se publica solo, sin cambio de generación ni «Refrescar»", async () => {
    installScript({
      supervisorStatus: [readySupervisor()],
      managedServiceStatus: [readyManagedLoading(true)],
    });
    const { result } = renderHook(useBoth, { wrapper });

    await waitFor(() => {
      expect(result.current.managed.result?.serviceVerified).toBe(true);
    });
    // El único estado observable del supervisor es `ready`: ninguna de las
    // claves que disparaban la re-consulta antigua va a cambiar aquí.
    expect(result.current.sup.status?.state).toBe("ready");
    expect(result.current.managed.result?.models[0]?.status).toBe("loading");

    // El motor termina de cargar: la única señal de eso es la respuesta
    // gestionada (el supervisor no cambia ni de estado ni de generación).
    invokeMock.mockImplementation(async (command: string) => {
      await new Promise((resolve) => setTimeout(resolve, 10));
      if (command === "supervisor_status") return readySupervisor();
      if (command === "managed_service_status") return readyManagedLoading(false);
      throw new Error(`comando IPC no guionizado: ${command}`);
    });

    // Sin vigilancia, el resultado quedaría en `loading` para siempre.
    await waitFor(
      () => {
        const models = result.current.managed.result?.models ?? [];
        expect(models.some((model) => model.status === "loaded")).toBe(true);
      },
      { timeout: 15_000 },
    );
    expect(result.current.managed.result?.generation).toBe(5);
    expect(result.current.managed.invalidated).toBe(false);
  }, 20_000);
});
