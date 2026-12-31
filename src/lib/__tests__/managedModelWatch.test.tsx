/**
 * Pruebas de vigilancia con timers falsos (Fase 2.1E.3B.6.5 y 2.1E.3B.6.5.1).
 *
 * Cubren las dos vigías acotadas del frontend —la de carga del modelo del motor
 * gestionado y la de transición del supervisor— porque comparten el mismo
 * arnés: plazos largos (300 s de vigilancia, 10 minutos de reposo) recorridos
 * en milisegundos reales sin esperas artificiales, avanzando el reloj y
 * drenando el microtask queue en el mismo paso. Ningún motor real se consulta y
 * ningún proceso se lanza: el puente IPC de Tauri está sustituido.
 */
import { StrictMode, type ReactNode } from "react";
import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import {
  ManagedEngineStatusProvider,
  MODEL_WATCH_DEADLINE_MS,
  MODEL_WATCH_INTERVAL_MS,
  useManagedEngineStatus,
} from "../managedEngineStatus";
import {
  SUPERVISOR_WATCH_DEADLINE_MS,
  SUPERVISOR_WATCH_MAX_INTERVAL_MS,
  SupervisorStatusProvider,
  useSupervisorStatus,
} from "../supervisorStatus";
import { isChatModelReadyNow, isModelReadyNow } from "../supervisor";
import type {
  ManagedEngineModelDto,
  ManagedEngineStatusDto,
  SupervisorStatusDto,
} from "../supervisor";
import { ui } from "../../i18n/__tests__/englishKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  cleanup();
  invokeMock.mockReset();
  vi.useRealTimers();
});

/* ─────────────────────────── Fábricas de estado ─────────────────────────── */

function model(
  status: string | null,
  id = "qwen-real",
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

function sup(overrides: Partial<SupervisorStatusDto> = {}): SupervisorStatusDto {
  return {
    state: "ready",
    generation: 5,
    pid: 4242,
    exitCode: null,
    uptimeMs: 1000,
    lastError: null,
    profileId: "p1",
    startRequests: 1,
    stopRequests: 0,
    restartRequests: 0,
    readyCount: 1,
    unexpectedTerminations: 0,
    active: true,
    ...overrides,
  };
}

function managed(overrides: Partial<ManagedEngineStatusDto> = {}): ManagedEngineStatusDto {
  return {
    present: true,
    state: "ready",
    generation: 5,
    profileId: "p1",
    // Escenario de Basalt: el motor viaja en el DTO desde T1.7B.
    engine: "basalt",
    port: 8091,
    url: "http://127.0.0.1:8091",
    checkedAtMs: Date.now(),
    httpStatus: 200,
    identity: "verified",
    serviceVerified: true,
    models: [model("loading")],
    errorCode: null,
    error: null,
    ...overrides,
  };
}

const ABSENT = managed({
  present: false,
  state: "stopped",
  generation: null,
  profileId: null,
  // Sin ejecución no hay motor que declarar (T1.7B): `null`.
  engine: null,
  port: null,
  url: null,
  httpStatus: null,
  identity: "notChecked",
  serviceVerified: false,
  models: [],
});

/* ─────────────────────────── Backend falso ─────────────────────────── */

type Script = {
  supervisorStatus?: SupervisorStatusDto[];
  managedServiceStatus?: ManagedEngineStatusDto[];
};

function installScript(script: Script): void {
  const queues = new Map<string, unknown[]>([
    ["supervisor_status", [...(script.supervisorStatus ?? [])]],
    ["managed_service_status", [...(script.managedServiceStatus ?? [])]],
  ]);
  const sticky = new Map<string, unknown>();
  invokeMock.mockImplementation(async (command: string) => {
    const queue = queues.get(command);
    if (queue === undefined) {
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
    if (queue.length > 0) sticky.set(command, queue.shift());
    return sticky.get(command);
  });
}

function calls(command: string): number {
  return invokeMock.mock.calls.filter(([c]) => String(c) === command).length;
}

/* ─────────────────────────── Arnés ─────────────────────────── */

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
  return { sup: useSupervisorStatus(), managed: useManagedEngineStatus() };
}

/** Drena microtareas (IPC inmediato) y timers ya vencidos. */
async function drain(): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
}

/** Avanza el reloj controlado y drena lo que ese tramo despierte. */
async function advance(ms: number): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

/**
 * Variante en tramos cortos del avance anterior. Un salto largo solo drena
 * microtareas entre temporizadores, pero React programa el trabajo de prioridad
 * normal en una tarea de `MessageChannel` que el reloj falso no llega a correr:
 * así los efectos de un estado recién publicado (rearmar la vigilancia, por
 * ejemplo) se quedan pendientes hasta el final del salto y el estado intermedio
 * no es observable. Avanzar de en en tramo deja a React commitar entre medias,
 * que es lo que hace el reloj real.
 */
async function advanceStepwise(total: number, step = 1_000): Promise<void> {
  for (let elapsed = 0; elapsed < total; elapsed += step) {
    await advance(Math.min(step, total - elapsed));
  }
}

/* ─────────────────────────── Pruebas ─────────────────────────── */

describe("vigilancia de carga: cadencia, cese y plazo", () => {
  it("un solo temporizador bajo StrictMode: una lectura por cadencia, y cesa al aparecer un modelo elegible", async () => {
    installScript({
      supervisorStatus: [sup()],
      managedServiceStatus: [managed(), managed({ models: [model("loaded")] })],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    expect(result.current.managed.result?.models[0]?.status).toBe("loading");
    expect(result.current.managed.modelWatching).toBe(true);
    expect(calls("managed_service_status")).toBe(1);

    // Un tick de la cadencia = UNA sola lectura. Si StrictMode duplicara el
    // temporizador, aquí habría 3 consultas (dos temporizadores + montaje).
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status"), "una lectura por cadencia").toBe(2);

    // Modelo cargado: el chat ya está desbloqueado y no hay nada que vigilar.
    expect(result.current.managed.result?.models[0]?.status).toBe("loaded");
    expect(result.current.managed.modelWatching).toBe(false);

    // Reposo con modelo listo: ni un sondeo más, pase el tiempo que pase.
    await advance(120_000);
    expect(calls("managed_service_status")).toBe(2);
  });

  it("agota el plazo sin inventar disponibilidad: lo declara y deja de sondear", async () => {
    installScript({
      supervisorStatus: [sup()],
      managedServiceStatus: [managed()], // el motor nunca afirma `loaded`
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    // Toda la ventana de observación del plazo.
    await advance(MODEL_WATCH_DEADLINE_MS + 1_000);

    // Agotamiento DECLARADO, sin disponibilidad inventada ni fallo del motor.
    expect(result.current.managed.modelWatchExhausted).toBe(true);
    expect(result.current.managed.modelWatching).toBe(false);
    expect(result.current.managed.result?.models[0]?.status).toBe("loading");
    expect(result.current.managed.error).toBe(null);

    // Declarado el agotamiento, no queda ningún temporizador que sondee.
    const callsAtExhaustion = calls("managed_service_status");
    expect(callsAtExhaustion).toBeGreaterThan(50); // cadencia moderada, no infinita
    await advance(60_000);
    expect(calls("managed_service_status")).toBe(callsAtExhaustion);

    // «Actualizar» reabre la observación honestamente.
    await act(async () => {
      await result.current.managed.refresh();
    });
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    expect(result.current.managed.modelWatching).toBe(true);
    const afterRefresh = calls("managed_service_status");
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status")).toBe(afterRefresh + 1);
  });

  it("no hay sondeo en reposo: motor parado y sin carga que vigilar", async () => {
    installScript({
      supervisorStatus: [sup({ state: "stopped", active: false, pid: null, profileId: null })],
      managedServiceStatus: [ABSENT],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    expect(result.current.managed.modelWatching).toBe(false);
    await advance(600_000); // 10 minutos de reposo

    // Ni el supervisor (fuera de transición) ni el gestionado se sondean solos.
    expect(calls("supervisor_status"), "sin transición no hay vigía").toBe(1);
    expect(calls("managed_service_status"), "sin carga no hay vigilancia").toBe(1);
  });
});

describe("vigía de transición del supervisor (plazo en reloj real)", () => {
  it("un arranque de más de 16 s NO agota la vigía: sigue leyendo y se cierra sola", async () => {
    installScript({ supervisorStatus: [sup({ state: "starting", readyCount: 0 })] });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.sup.status?.state).toBe("starting");

    // El contrato anterior (40 lecturas × 400 ms = 16 s) declaraba agotamiento
    // justo aquí mientras el backend seguía arrancando (su `ready_timeout` es
    // de 300 s). Con el plazo nuevo la vigía sigue viva y leyendo.
    await advance(16_100);
    expect(result.current.sup.pollExhausted).toBe(false);
    const pollsAt16s = calls("supervisor_status");
    expect(pollsAt16s, "debe seguir sondeando más allá de los 16 s antiguos").toBeGreaterThan(1);

    // El cierre real de la transición (el backend lo afirma) sigue llegando
    // solo, sin pulsar «Actualizar».
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      throw new Error(`comando IPC no guionizado: ${command}`);
    });
    await advance(16_000);
    expect(result.current.sup.status?.state).toBe("ready");
    expect(result.current.sup.pollExhausted).toBe(false);
    expect(calls("supervisor_status")).toBeGreaterThan(pollsAt16s);
  });

  it("el plazo declarado en el frontend cubre el ready_timeout del backend (300 s)", () => {
    // Rust tolera arranques hasta 300 s (`ready_timeout` en supervisor.rs);
    // el frontend no puede abandonar la observación antes que él.
    expect(SUPERVISOR_WATCH_DEADLINE_MS).toBeGreaterThanOrEqual(300_000);
    expect(SUPERVISOR_WATCH_MAX_INTERVAL_MS).toBeGreaterThan(0);
    expect(SUPERVISOR_WATCH_MAX_INTERVAL_MS).toBeLessThanOrEqual(SUPERVISOR_WATCH_DEADLINE_MS / 10);
  });

  /**
   * Vigía con IPC de retardo nulo: así el reloj consumido por el bucle es
   * EXACTAMENTE la cadencia y el agotamiento cae en el instante 300 000 ms,
   * comprobable en el límite exacto (no solo en las constantes).
   */
  function installInstantTransitionBackend(): void {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup({ state: "starting", readyCount: 0 });
      if (command === "managed_service_status") return ABSENT;
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
  }

  it("agota el plazo de 300 s: declara pollExhausted en el límite, conserva el estado real y deja de sondear", async () => {
    installInstantTransitionBackend();
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    expect(result.current.sup.status?.state).toBe("starting");
    expect(result.current.sup.pollExhausted).toBe(false);

    // Toda la ventana salvo el último tick: la vigía sigue viva y leyendo.
    await advance(SUPERVISOR_WATCH_DEADLINE_MS - 1);
    expect(
      result.current.sup.pollExhausted,
      "antes del plazo no se declara nada",
    ).toBe(false);
    const beforeLimit = calls("supervisor_status");
    expect(
      beforeLimit,
      "la cadencia no se detiene antes del plazo",
    ).toBeGreaterThan(1);

    // El límite exacto: se DECLARA el agotamiento. Nunca se inventa el cierre
    // de la transición ni se presenta como fallo del motor.
    await advance(1);
    expect(result.current.sup.pollExhausted).toBe(true);

    // El último estado real se conserva intacto: ni `ready` inventado, ni
    // `error`, ni `null` que borre lo que el backend afirmó.
    expect(result.current.sup.status?.state).toBe("starting");
    expect(result.current.sup.status?.generation).toBe(5);
    expect(result.current.sup.error).toBe(null);

    // Sin vigía viva: ninguna lectura nueva.
    const atExhaustion = calls("supervisor_status");
    await advance(120_000);
    expect(
      calls("supervisor_status"),
      "plazo agotado: ningún temporizador sondea",
    ).toBe(atExhaustion);

    // «Actualizar» reabre la observación honestamente.
    await act(async () => {
      await result.current.sup.refresh();
    });
    expect(result.current.sup.pollExhausted).toBe(false);
    const afterRefresh = calls("supervisor_status");
    expect(afterRefresh, "la lectura del «Actualizar» se produce").toBeGreaterThan(atExhaustion);
    await advance(SUPERVISOR_WATCH_MAX_INTERVAL_MS * 2);
    expect(
      calls("supervisor_status"),
      "la vigía nueva vuelve a leer",
    ).toBeGreaterThan(afterRefresh);
  });

  it("al desmontar en plena vigía no queda ningún temporizador que consulte", async () => {
    installInstantTransitionBackend();
    const { result, unmount } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.sup.status?.state).toBe("starting");

    const before = calls("supervisor_status");
    unmount();
    await advance(SUPERVISOR_WATCH_DEADLINE_MS + 10_000);
    expect(
      calls("supervisor_status"),
      "desmontado: la vigía no sigue consultando el backend",
    ).toBe(before);
  });
});

describe("cese de la vigilancia ante cambios del motor", () => {
  it("al parar el motor se corta la vigilancia y no se consulta más", async () => {
    installScript({
      supervisorStatus: [sup()],
      managedServiceStatus: [managed(), ABSENT], // la parada real declara ausencia
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.modelWatching).toBe(true);

    act(() => {
      result.current.sup.publish(
        sup({ state: "stopped", active: false, pid: null, profileId: null }),
      );
    });
    await drain();

    // Invalidación + una sola re-consulta (que declara la ausencia) y cese.
    expect(result.current.managed.result?.present).toBe(false);
    expect(result.current.managed.modelWatching).toBe(false);
    const afterStop = calls("managed_service_status");
    await advance(60_000);
    expect(calls("managed_service_status"), "motor parado: sin vigilancia").toBe(afterStop);
  });

  it("un reinicio (generación nueva) reabre el plazo de vigilancia desde cero", async () => {
    // El estado del motor se controla por variable: así cada lectura devuelve
    // SIEMPRE el estado vigente del backend (como haría un backend real), y
    // los sondeos del episodio viejo no pueden «consumir» los estados de la
    // generación nueva.
    let current: ManagedEngineStatusDto = managed(); // gen 5, cargando
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      if (command === "managed_service_status") return current;
      throw new Error(`comando IPC no guionizado: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.result?.generation).toBe(5);

    // El primer episodio acumula casi todo su plazo...
    await advance(MODEL_WATCH_DEADLINE_MS - 10_000);
    // ...y justo antes de agotarse llega el reinicio con generación nueva.
    current = managed({ generation: 6 });
    act(() => {
      result.current.sup.publish(sup({ generation: 6 }));
    });
    await drain();
    expect(result.current.managed.result?.generation).toBe(6);
    expect(result.current.managed.result?.models[0]?.status).toBe("loading");
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    expect(result.current.managed.modelWatching).toBe(true);

    // El plazo del episodio viejo no puede agotar el nuevo: faltan aún 295 s.
    await advance(MODEL_WATCH_DEADLINE_MS - 5_000);
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    expect(result.current.managed.modelWatching).toBe(true);

    // Y al cubrir el plazo del episodio nuevo, se declara el agotamiento.
    await advance(10_000);
    expect(result.current.managed.modelWatchExhausted).toBe(true);
  });
});

/* ──── Pérdida temporal de información fiable durante la vigilancia ──── */

/**
 * DEFECTO D (2.1E.3B.6.5.2): `modelLoading` dependía **directamente** del último
 * resultado, así que una sola lectura que no afirmara nada —DTO descartado por
 * el backend (`serviceVerified === false`: el adaptador HTTP o la verificación
 * fallan mientras el motor está ocupado cargando el modelo), forma inválida, o
 * la primera comprobación tras alcanzar `ready` aún sin verificar— hacía cesar
 * la vigilancia y cerraba su temporizador. Como ninguna clave observable del
 * supervisor cambiaba, nada volvía a consultar: el AI Workspace quedaba
 * bloqueado hasta pulsar «Actualizar», exactamente el atasco que la fase
 * 2.1E.3B.6.5 venía a eliminar.
 *
 * El contrato del backend (decisión 27) dice que una comprobación fallida
 * **descarta** los datos de red y viaja dentro del DTO con `errorCode`: no es
 * información sobre los modelos, así que no puede cerrar nada.
 */

/** Comprobación verificada que temporalmente no dice nada de los modelos. */
function unverifiedSnapshot(errorCode: string): ManagedEngineStatusDto {
  return managed({
    identity: "notChecked",
    httpStatus: null,
    serviceVerified: false,
    models: [],
    errorCode,
    error: ui("common.data.literal", { text: `El servicio gestionado no completó la comprobación verificada (${errorCode}).` }),
  });
}

/** Respuesta de forma imposible: el validador del frontend debe descartarla. */
function malformedSnapshot(): ManagedEngineStatusDto {
  return { present: "sí", state: "listo" } as unknown as ManagedEngineStatusDto;
}

/** Carga real del motor con una sola lectura poco fiable intercalada. */
function scriptWithTransientDrop(transient: ManagedEngineStatusDto): void {
  installScript({
    supervisorStatus: [sup()],
    managedServiceStatus: [
      managed(), // verificada: el modelo sigue `loading`
      transient, // lectura poco fiable (descartada / inválida)
      managed(), // verificada: sigue cargando
      managed({ models: [model("loaded")] }), // verificada: modelo afirmado
    ],
  });
}

describe("cese de la vigilancia por pérdida temporal de información (defecto D)", () => {
  it("una lectura sin verificar a mitad de la carga no corta la vigilancia: «loaded» aparece solo", async () => {
    scriptWithTransientDrop(unverifiedSnapshot("timeout"));
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.modelWatching).toBe(true);
    expect(calls("managed_service_status")).toBe(1);

    // Cadencia avanzada de un en un tick: así el cierre del efecto vigía (si
    // existiera) aterriza entre medias y la prueba puede observarlo.
    // Tick 1: llega la lectura poco fiable. No afirma nada sobre los modelos,
    // así que la vigilancia tiene que seguir viva (con el defecto moría aquí).
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status")).toBe(2);
    expect(result.current.managed.result?.serviceVerified).toBe(false);
    expect(
      result.current.managed.modelWatching,
      "una lectura que no afirma nada no puede cerrar la vigilancia",
    ).toBe(true);
    expect(result.current.managed.modelWatchExhausted).toBe(false);

    // Ticks 2 y 3: la cadencia sobrevivió y el motor llega a afirmar el modelo.
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status"), "la vigilancia siguió consultando").toBe(3);
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(result.current.managed.result?.models[0]?.status, "el motor afirmó su modelo").toBe(
      "loaded",
    );
    expect(result.current.managed.modelWatching).toBe(false);
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    expect(calls("managed_service_status"), "una lectura por cadencia").toBe(4);

    // Y con el modelo listo vuelve el reposo real: ningún temporizador residual.
    const settled = calls("managed_service_status");
    await advance(60_000);
    expect(calls("managed_service_status"), "modelo listo: reposo real").toBe(settled);
  });

  it("una lectura con forma inválida a mitad de la carga no corta la vigilancia", async () => {
    scriptWithTransientDrop(malformedSnapshot());
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.modelWatching).toBe(true);

    // Tick 1: la forma inválida se declara como error (no se inventa estado) y
    // descarta el resultado, pero NO cierra la vigilancia (con el defecto, sí).
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status")).toBe(2);
    expect(result.current.managed.error).toBe("El backend devolvió un estado gestionado inválido.");
    expect(result.current.managed.result).toBeNull();
    expect(
      result.current.managed.modelWatching,
      "un resultado descartado no puede cerrar la vigilancia",
    ).toBe(true);

    // La lectura siguiente vuelve a ser fiable y el modelo cargado aparece solo.
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status"), "la vigilancia siguió consultando").toBe(3);
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(result.current.managed.result?.models[0]?.status).toBe("loaded");
    expect(result.current.managed.modelWatching).toBe(false);
    expect(calls("managed_service_status"), "una lectura por cadencia").toBe(4);
  });

  it("la primera comprobación tras `ready` sin verificar tampoco deja al motor sin vigilar", async () => {
    // Montaje con el motor aún arrancando y sin verificación posterior: la
    // primera lectura de la generación `ready` es poco fiable. Sin tolerancia,
    // aquí no vuelve a consultarse nunca (ninguna clave del supervisor cambia).
    installScript({
      supervisorStatus: [
        sup({ state: "starting", readyCount: 0 }),
        sup(), // el backend afirma `ready`
      ],
      managedServiceStatus: [
        ABSENT, // lectura del montaje: aún sin servicio vinculado
        unverifiedSnapshot("unreachable"), // primera tras `ready`: sin verificar
        managed(), // verificada: modelo `loading`
        managed({ models: [model("loaded")] }), // verificada: modelo afirmado
      ],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.modelWatching).toBe(false);

    await advanceStepwise(16_000); // holgado para la cadencia del vigía de transición

    expect(result.current.sup.status?.state).toBe("ready");
    expect(result.current.managed.result?.models[0]?.status, "el motor afirmó su modelo").toBe(
      "loaded",
    );
    expect(result.current.managed.modelWatching).toBe(false);
    expect(result.current.managed.modelWatchExhausted).toBe(false);
  });

  it("las pérdidas repetidas de información no reinician el plazo: se agota dentro de los 300 s", async () => {
    // Alternancia verificada / descartada indefinida: si cada lectura poco
    // fiable reabriera el plazo, la vigía nunca terminaría.
    let flip = false;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      if (command === "managed_service_status") {
        flip = !flip;
        return flip ? managed() : unverifiedSnapshot("unreachable");
      }
      throw new Error(`comando IPC no guionizado: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.modelWatching).toBe(true);

    // Primero: la vigía sobrevive a varias lecturas poco fiables seguidas (de
    // un en un tick, para poder observar si se apagara).
    for (let tick = 1; tick <= 4; tick += 1) {
      await advance(MODEL_WATCH_INTERVAL_MS);
      expect(calls("managed_service_status"), "una lectura por cadencia").toBe(tick + 1);
      expect(
        result.current.managed.modelWatching,
        "ninguna lectura poco fiable cierra la vigía",
      ).toBe(true);
    }

    await advanceStepwise(MODEL_WATCH_DEADLINE_MS);

    expect(result.current.managed.modelWatchExhausted).toBe(true);
    expect(result.current.managed.modelWatching).toBe(false);
    // La última lectura puede ser de las poco fiables (el backend descarta sus
    // datos de red): lo que no puede aparecer es una disponibilidad inventada.
    expect(result.current.managed.result?.models.some(isChatModelReadyNow), "sin disponibilidad inventada").toBe(false);
    const atEnd = calls("managed_service_status");
    await advance(60_000);
    expect(calls("managed_service_status"), "plazo agotado: ningún sondeo").toBe(atEnd);
  });

  it("una generación entera sin una sola lectura fiable también declara el agotamiento", async () => {
    installScript({
      supervisorStatus: [sup()],
      managedServiceStatus: [unverifiedSnapshot("portNotOwned")],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    // Nunca hubo datos fiables: no hay carga que afirmar y el chat sigue sin
    // habilitarse, pero la app vuelve a comprobar dentro del plazo.
    await advance(MODEL_WATCH_DEADLINE_MS + 10_000);

    expect(result.current.managed.modelWatchExhausted).toBe(true);
    expect(result.current.managed.modelWatching).toBe(false);
    expect(result.current.managed.result?.serviceVerified).toBe(false);
    const atEnd = calls("managed_service_status");
    expect(atEnd, "la verificación se reintentó durante el plazo").toBeGreaterThan(20);
    await advance(60_000);
    expect(calls("managed_service_status"), "plazo agotado: ningún sondeo").toBe(atEnd);
  });

  it("un descarte terminal del backend (`runStopped`) cesa la vigilancia sin reabrir el plazo", async () => {
    installScript({
      supervisorStatus: [sup()],
      managedServiceStatus: [managed(), unverifiedSnapshot("runStopped")],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.modelWatching).toBe(true);

    // Tick 1: el propio backend afirma que la ejecución se detuvo durante la
    // consulta. No es una lectura poco fiable: es una generación que ya no
    // existe, así que la vigía cesa en vez de aferrarse al plazo.
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status")).toBe(2);
    expect(result.current.managed.modelWatching, "la ejecución ya no existe").toBe(false);
    expect(result.current.managed.modelWatchExhausted).toBe(false);

    await advance(60_000);
    expect(calls("managed_service_status"), "ejecución terminada: sin más sondeos").toBe(2);
  });
});

/* ─────── El plazo se corta también si el temporizador vence tarde ─────── */

/**
 * DEFECTO E (2.1E.3B.6.5.2): el temporizador se arma con el tiempo restante
 * medido **al armarlo**, y `tick()` pedía la lectura antes de volver a mirar el
 * plazo. Tras una suspensión de Windows el reloj real avanza sin que el
 * temporizador llegue a vencer; al reanudar, dispara muy fuera del plazo y el
 * frontend lanzaba una consulta además del límite de observación declarado.
 */
describe("temporizadores vencidos fuera del plazo (suspensión/reanudación)", () => {
  it("el vigía del modelo no consulta cuando su temporizador vence fuera del plazo", async () => {
    installScript({ supervisorStatus: [sup()], managedServiceStatus: [managed()] });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    // Ventana casi completa: el temporizador queda armado y pendiente.
    await advance(MODEL_WATCH_DEADLINE_MS - 1_000);
    const beforeSleep = calls("managed_service_status");
    expect(beforeSleep, "la vigilancia sondeó durante su plazo").toBeGreaterThan(50);

    // Suspensión: el reloj real avanza de golpe sin que el temporizador venza.
    vi.setSystemTime(Date.now() + 600_000);

    // Reanudación: el temporizador vencido se dispara ahora, muy fuera del plazo.
    await advance(10_000);
    expect(
      calls("managed_service_status"),
      "leer fuera del plazo declarado sería incumplir el contrato temporal",
    ).toBe(beforeSleep);
    expect(result.current.managed.modelWatchExhausted).toBe(true);
  });

  it("la vigía de transición del supervisor tampoco consulta cuando su espera vence fuera del plazo", async () => {
    installScript({ supervisorStatus: [sup({ state: "starting", readyCount: 0 })] });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.sup.status?.state).toBe("starting");

    await advance(SUPERVISOR_WATCH_DEADLINE_MS - 5_000);
    expect(result.current.sup.pollExhausted).toBe(false);
    const beforeSleep = calls("supervisor_status");
    expect(beforeSleep, "la vigía sondeó durante su plazo").toBeGreaterThan(50);

    vi.setSystemTime(Date.now() + 600_000);
    await advance(5_000);

    expect(
      calls("supervisor_status"),
      "leer fuera del plazo declarado sería incumplir el contrato temporal",
    ).toBe(beforeSleep);
    expect(result.current.sup.pollExhausted).toBe(true);
    expect(result.current.sup.status?.state, "el último estado real se conserva").toBe("starting");
  });
});

/* ─────────── Actualización manual durante la vigilancia (defecto A) ─────────── */

/**
 * DEFECTO A (2.1E.3B.6.5.1): `refresh()` dejaba `watchStartRef.current = null`
 * sin cambiar ninguna dependencia del efecto vigía. Si la vigilancia ya estaba
 * activa, el efecto no se re-ejecutaba; el temporizador pendiente hacía un
 * último `tick()` y `schedule()` encontraba el inicio nulo y retornaba sin
 * rearmar. Resultado: `modelWatching` seguía afirmando `true` mientras no
 * quedaba ningún temporizador que consultara, y el modelo cargado no aparecía
 * nunca salvo con un cambio de generación.
 */
describe("actualización manual durante la vigilancia (defecto A)", () => {
  it("«Actualizar» a mitad del episodio no corta la vigilancia: sigue sondeando y detecta «loaded»", async () => {
    // Backend controlado por variable: cada lectura devuelve el estado vigente
    // del motor (como haría un backend real), nunca un estado «consumido».
    let current: ManagedEngineStatusDto = managed();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      if (command === "managed_service_status") return current;
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    expect(result.current.managed.modelWatching).toBe(true);
    expect(calls("managed_service_status")).toBe(1);

    // Un tick normal de la cadencia, con la vigilancia recién nacida.
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status")).toBe(2);

    // El usuario pulsa «Actualizar» con la vigilancia en curso y el modelo
    // todavía `loading`: debe leer una vez más y dejar la vigilancia viva.
    await act(async () => {
      await result.current.managed.refresh();
    });
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    expect(result.current.managed.modelWatching).toBe(true);
    expect(result.current.managed.result?.models[0]?.status).toBe("loading");
    const afterRefresh = calls("managed_service_status");
    expect(afterRefresh, "«Actualizar» aporta su propia lectura").toBe(3);

    // La vigilancia debe seguir viva varios intervalos después (el defecto:
    // aquí moría el temporizador y `modelWatching` seguía en `true`).
    await advance(4 * MODEL_WATCH_INTERVAL_MS);
    expect(
      calls("managed_service_status"),
      "la vigilancia sigue viva tras «Actualizar»: una lectura por cadencia",
    ).toBe(afterRefresh + 4);
    expect(result.current.managed.modelWatching).toBe(true);
    expect(result.current.managed.modelWatchExhausted).toBe(false);

    // Y el motor puede terminar de cargar en cualquier momento: se detecta
    // solo, sin más intervención del usuario.
    current = managed({ models: [model("loaded")] });
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(result.current.managed.result?.models[0]?.status).toBe("loaded");
    expect(result.current.managed.modelWatching).toBe(false);

    // Modelo listo: reposo real, ningún temporizador residual.
    const settled = calls("managed_service_status");
    await advance(120_000);
    expect(calls("managed_service_status"), "modelo listo: reposo real").toBe(settled);
  });

  it("varias actualizaciones manuales consecutivas no duplican temporizadores ni lecturas", async () => {
    let current: ManagedEngineStatusDto = managed();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      if (command === "managed_service_status") return current;
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.modelWatching).toBe(true);
    expect(calls("managed_service_status")).toBe(1);

    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status")).toBe(2);

    // Tres pulsaciones consecutivas, cada una terminada antes de la siguiente:
    // tres lecturas, y un solo temporizador vivo detrás.
    for (let i = 0; i < 3; i += 1) {
      await act(async () => {
        await result.current.managed.refresh();
      });
    }
    const afterRefreshes = calls("managed_service_status");
    expect(afterRefreshes, "cada pulsación terminada aporta una lectura").toBe(5);
    expect(result.current.managed.modelWatching).toBe(true);

    // Un intervalo = UNA lectura: si cada «Actualizar» hubiera dejado su
    // temporizador, aquí habría tres sondeos simultáneos.
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(
      calls("managed_service_status"),
      "un solo temporizador vivo tras varias pulsaciones",
    ).toBe(afterRefreshes + 1);

    // Tres pulsaciones simultáneas con el single-flight ocupado: se consolidan.
    await act(async () => {
      void result.current.managed.refresh();
      void result.current.managed.refresh();
      void result.current.managed.refresh();
      await vi.advanceTimersByTimeAsync(0);
    });
    const afterBurst = calls("managed_service_status");
    expect(
      afterBurst,
      "las tres pulsaciones simultáneas se consolidan en una sola lectura",
    ).toBe(afterRefreshes + 2);
    expect(result.current.managed.modelWatching).toBe(true);
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status"), "seguimos con un solo temporizador").toBe(
      afterBurst + 1,
    );

    // Y la vigilancia sigue llegando al final del plazo si el motor no afirma
    // el modelo: el plazo es un episodio, no una cuenta de pulsaciones.
    await advance(MODEL_WATCH_DEADLINE_MS + 10_000);
    expect(result.current.managed.modelWatchExhausted).toBe(true);
    const exhausted = calls("managed_service_status");
    await advance(60_000);
    expect(calls("managed_service_status"), "agotado el plazo: ningún sondeo").toBe(exhausted);
    expect(current.models[0]?.status).toBe("loading");
  });

  it("«Actualizar» reabre el plazo de observación desde cero, a mitad del episodio", async () => {
    let current: ManagedEngineStatusDto = managed();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      if (command === "managed_service_status") return current;
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    // El episodio acumula casi todo su plazo original...
    await advance(MODEL_WATCH_DEADLINE_MS - 30_000);
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    expect(result.current.managed.modelWatching).toBe(true);

    // ...y una pulsación reinicia la observación desde cero.
    await act(async () => {
      await result.current.managed.refresh();
    });
    expect(result.current.managed.modelWatchExhausted).toBe(false);

    // Muy pasado el plazo ORIGINAL (330 s desde el montaje): el nuevo episodio
    // sigue vivo y consultando.
    await advance(60_000);
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    expect(result.current.managed.modelWatching).toBe(true);
    const live = calls("managed_service_status");
    await advance(MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status"), "la vigilancia nueva sigue sondeando").toBe(live + 1);

    // Cubierto el plazo del episodio nuevo, se declara el agotamiento (el
    // plazo no es infinito ni depende del número de pulsaciones).
    await advance(MODEL_WATCH_DEADLINE_MS + 5_000);
    expect(result.current.managed.modelWatchExhausted).toBe(true);
    expect(result.current.managed.modelWatching).toBe(false);
    expect(result.current.managed.result?.models[0]?.status, "sin disponibilidad inventada").toBe(
      "loading",
    );
  });
});

/* ───────────── Elegibilidad del modelo vigilado (defecto C) ───────────── */

/**
 * DEFECTO C (2.1E.3B.6.5.1): la condición de vigilancia comparaba con
 * `isModelReadyNow` a secas. Un modelo cargado pero incompatible con el chat
 * de texto (p. ej. solo visión/embeddings) hacía cesar la vigilancia del
 * modelo conversacional que aún estaba `loading`. La elegibilidad debe ser la
 * misma del AI Workspace: compatible + listo ahora.
 */
describe("elegibilidad del modelo vigilado (defecto C)", () => {
  it("un modelo cargado pero incompatible con el chat no corta la vigilancia del conversacional", async () => {
    const incompatibleLoaded: ManagedEngineModelDto = {
      ...model("loaded", "vision-only"),
      asleep: false,
      inputModalities: ["image"],
      outputModalities: ["image"],
    };
    const chatLoading: ManagedEngineModelDto = model("loading", "qwen-chat");
    const chatLoaded: ManagedEngineModelDto = { ...chatLoading, status: "loaded" };

    let current: ManagedEngineStatusDto = managed({
      models: [incompatibleLoaded, chatLoading],
    });
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      if (command === "managed_service_status") return current;
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    // Ningún modelo de chat elegible todavía: hay carga que vigilar, aunque el
    // motor ya haya afirmado un modelo (incompatible).
    expect(result.current.managed.result?.models.some(isModelReadyNow)).toBe(true);
    expect(result.current.managed.modelWatching, "el conversacional sigue cargando").toBe(true);

    // La vigilancia sigue consultando (con el defecto: cero lecturas más).
    await advance(3 * MODEL_WATCH_INTERVAL_MS);
    expect(calls("managed_service_status"), "la vigilancia sigue viva").toBeGreaterThan(1);
    expect(result.current.managed.modelWatchExhausted).toBe(false);

    // El motor termina de cargar el conversacional: se publica y la vigilancia
    // cesa porque YA existe un modelo elegible para el chat.
    current = managed({ models: [incompatibleLoaded, chatLoaded] });
    await advance(MODEL_WATCH_INTERVAL_MS);
    const models = result.current.managed.result?.models ?? [];
    expect(models.find((m) => m.id === "qwen-chat")?.status).toBe("loaded");
    expect(result.current.managed.modelWatching).toBe(false);
    const quiet = calls("managed_service_status");
    await advance(120_000);
    expect(calls("managed_service_status"), "modelo de chat listo: reposo").toBe(quiet);
  });

  it("un modelo incompatible en carga no despierta la vigilancia: el motor no declara carga de chat", async () => {
    // Solo hay un modelo declarando `loading` y el motor afirma que no puede
    // servir texto: no es una carga del modelo conversacional, no hay nada
    // que vigilar (y ningún estado se inventa).
    installScript({
      supervisorStatus: [sup()],
      managedServiceStatus: [
        managed({
          models: [model("loading", "embed-only", { outputModalities: [] })],
        }),
      ],
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();

    expect(result.current.managed.modelWatching).toBe(false);
    expect(result.current.managed.modelWatchExhausted).toBe(false);
    const polls = calls("managed_service_status");
    await advance(MODEL_WATCH_DEADLINE_MS + 10_000);
    expect(calls("managed_service_status"), "sin carga de chat no hay vigilancia").toBe(polls);
  });
});

describe("single-flight de managed_service_status", () => {
  it("varias peticiones con una consulta en vuelo se consolidan en una sola lectura", async () => {
    let release: ((value: ManagedEngineStatusDto) => void) | null = null;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return sup();
      if (command === "managed_service_status") {
        return new Promise<ManagedEngineStatusDto>((resolve) => {
          release = resolve;
        });
      }
      throw new Error(`comando IPC no guionizado: ${command}`);
    });
    const { result } = renderHook(useBoth, { wrapper });
    await drain();
    expect(calls("managed_service_status"), "la del montaje").toBe(1);
    expect(result.current.managed.checking).toBe(true);

    // Tres peticiones más (usuario + vigilancia) con la primera pendiente.
    act(() => {
      void result.current.managed.refresh();
      void result.current.managed.refresh();
      void result.current.managed.refresh();
    });
    await drain();
    expect(calls("managed_service_status"), "consolidadas en la pendiente").toBe(1);

    await act(async () => {
      (release as (value: ManagedEngineStatusDto) => void)(managed({ models: [model("loaded")] }));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(result.current.managed.result?.models[0]?.status).toBe("loaded");
    expect(result.current.managed.checking).toBe(false);
    expect(calls("managed_service_status")).toBe(1);
  });
});

describe("limpieza del ciclo de vida", () => {
  it("al desmontar desaparece la vigilancia: ningún temporizador consulta tras el desmontaje", async () => {
    installScript({ supervisorStatus: [sup()], managedServiceStatus: [managed()] });
    const { result, unmount } = renderHook(useBoth, { wrapper });
    await drain();
    expect(result.current.managed.result?.models[0]?.status).toBe("loading");

    const before = calls("managed_service_status");
    unmount();
    await advance(60_000);
    expect(
      calls("managed_service_status"),
      "desmontado: ningún temporizador vivo",
    ).toBe(before);
  });
});
