/**
 * Pruebas de la tarjeta del motor gestionado (Fase 2.1E.3B.6.5.1, defecto B).
 *
 * El contexto ya exponía `modelWatching`/`modelWatchExhausted`, pero ninguna
 * pantalla los mostraba: el usuario veía «sin modelo de chat» sin saber que la
 * app estaba volviendo a comprobar, o que había dejado de comprobar. Aquí se
 * verifica que la tarjeta REAL declara la observación y su agotamiento, que el
 * agotamiento NO se pinta como fallo del motor, y que «Refrescar» reabre la
 * comprobación. Ningún motor real se consulta: el puente IPC está guionizado.
 */
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un backend guionizado.
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import {
  MODEL_WATCH_DEADLINE_MS,
  MODEL_WATCH_INTERVAL_MS,
  ManagedEngineStatusProvider,
} from "../../../lib/managedEngineStatus";
import type { ManagedEngineStatusDto } from "../../../lib/supervisor";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { ManagedServiceCard } from "../ManagedServiceCard";
import { ui } from "../../../i18n/__tests__/englishKit";

beforeAll(() => {
  // Detección de runtime de escritorio: sin esto el contexto se comporta como
  // «navegador» y la tarjeta nunca llega a mostrar el servicio.
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/* ─────────────────── Backend IPC falso guionizado ─────────────────── */

/** Servicio verificado, modelo declarado todavía `loading` (nunca `loaded`). */
function loadingService(): ManagedEngineStatusDto {
  return {
    present: true,
    state: "ready",
    generation: 1,
    profileId: "profile-a",
    // Escenario de Basalt: el motor viaja en el DTO desde T1.7B (la
    // tarjeta etiqueta la identidad con el nombre del motor).
    engine: "basalt",
    port: 8080,
    url: "http://127.0.0.1:8080",
    checkedAtMs: Date.now(),
    httpStatus: 200,
    identity: "verified",
    serviceVerified: true,
    models: [
      {
        id: "Qwen3.8-Flash-Next UD-IQ2_XS",
        created: null,
        ownedBy: null,
        status: "loading",
        asleep: null,
        contextTokens: null,
        inputModalities: ["text"],
        outputModalities: ["text"],
      },
    ],
    errorCode: null,
    error: null,
  };
}

function installScript(): void {
  installScriptFor(loadingService);
}

/** Variante guionizada: cualquier servicio gestionado (T1.7B: la tarjeta
 * también se prueba con una ejecución de STRATA). */
function installScriptFor(service: () => ManagedEngineStatusDto): void {
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "supervisor_status") return supervisorStatus();
    if (command === "managed_service_status") return service();
    throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
  });
}

/** T1.7B corrección: servicio de STRATA VERIFICADO (la forma REAL de su
 * `/v1/models` parseada por el parser compartido: `owned_by "strata"`,
 * `status.value "loaded"`, `meta.n_ctx`). La tarjeta debe etiquetar la
 * identidad con el nombre de Strata, NUNCA con el de Basalt. */
function strataVerifiedService(): ManagedEngineStatusDto {
  return {
    present: true,
    state: "ready",
    generation: 1,
    profileId: "perfil-strata-1",
    engine: "strata",
    port: 8080,
    url: "http://127.0.0.1:8080",
    checkedAtMs: Date.now(),
    httpStatus: 200,
    identity: "verified",
    serviceVerified: true,
    models: [
      {
        id: "modelo-strata",
        created: 1795899167,
        ownedBy: "strata",
        status: "loaded",
        asleep: false,
        contextTokens: 32768,
        inputModalities: ["text"],
        outputModalities: ["text"],
      },
    ],
    errorCode: null,
    error: null,
  };
}

function mountCard() {
  return render(
    <StrictMode>
      <SupervisorStatusProvider>
        <ManagedEngineStatusProvider>
          <ManagedServiceCard />
        </ManagedEngineStatusProvider>
      </SupervisorStatusProvider>
    </StrictMode>,
  );
}

/** Avanza el reloj falso drenando también las promesas del IPC guionizado. */
async function advance(ms: number): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

function managedQueries(): number {
  return invokeMock.mock.calls.filter(([command]) => command === "managed_service_status")
    .length;
}

function clickRefreshButton(): void {
  fireEvent.click(screen.getByRole("button", { name: /Refrescar/ }));
}

beforeEach(() => {
  invokeMock.mockReset();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("aviso de carga en la tarjeta del motor gestionado", () => {
  it("mientras el modelo carga, la tarjeta dice que se comprobará automáticamente", async () => {
    installScript();
    mountCard();

    const note = await screen.findByText(/Cargando modelo/);
    expect(note.getAttribute("role")).toBe("status");
    expect(note.textContent).toMatch(/disponibilidad se comprobará automáticamente/);
    // Es observación, no avería: la tarjeta sigue afirmando el estado real.
    expect(note.textContent).not.toMatch(/error|fallo|ca[íi]do|no responde/i);
    expect(screen.getByText("Conectado (motor propio)")).toBeTruthy();
    // La cadencia existe de verdad detrás del aviso.
    expect(managedQueries(), "primera lectura").toBeGreaterThanOrEqual(1);
  });
});

describe("identidad POR MOTOR en la tarjeta (T1.7B corrección)", () => {
  it("una ejecución de Strata verificada se etiqueta «Strata verificado», NUNCA «Basalt verificado»", async () => {
    installScriptFor(strataVerifiedService);
    mountCard();

    // La identidad lleva el nombre del motor que lanzó la ejecución.
    const identity = await screen.findByText("Strata verificado");
    expect(identity).toBeTruthy();
    // El defecto corregido: la etiqueta de Basalt NO aparece para Strata.
    expect(screen.queryByText("Basalt verificado")).toBeNull();
    // Los modelos fiables son los del servicio verificado (dato REAL).
    expect(screen.getByText("Modelos fiables").parentElement?.textContent).toContain("1");
  });

  it("una ejecución de Basalt verificada conserva su etiqueta «Basalt verificado»", async () => {
    installScript(); // loadingService: motor basalt verificado (modelo cargando).
    mountCard();

    const identity = await screen.findByText("Basalt verificado");
    expect(identity).toBeTruthy();
    expect(screen.queryByText("Strata verificado")).toBeNull();
  });

  it("el descarte «notStrata» explica su motivo con el nombre del motor", async () => {
    installScriptFor(() => ({
      ...strataVerifiedService(),
      serviceVerified: false,
      identity: "notChecked",
      models: [],
      errorCode: "notStrata",
      error:
        ui("common.data.literal", { text: "El servicio respondió en el puerto gestionado pero no se identificó como Strata; los modelos se han descartado." }),
    }));
    mountCard();

    // El hint propio de Strata (T1.7B): el descarte se explica, no se oculta.
    const hint = await screen.findByText(/no declaró ser Strata/);
    expect(hint).toBeTruthy();
    // Sin verificación no se publican modelos.
    expect(screen.getByText("Modelos fiables").parentElement?.textContent).toContain(
      "descartados",
    );
  });
});

describe("agotamiento del plazo de comprobación en la tarjeta", () => {
  beforeEach(() => {
    // 300 s de plazo real no se esperan en una prueba: el reloj falso recorre
    // el episodio y fija el instante exacto del agotamiento.
    vi.useFakeTimers();
  });

  it("la tarjeta declara el agotamiento sin pintarlo como fallo del motor", async () => {
    installScript();
    mountCard();
    await advance(50);
    expect(screen.getByText(/Cargando modelo/)).toBeTruthy();

    // Recorrido completo del plazo: ningún modelo afirmado por el motor.
    await advance(MODEL_WATCH_DEADLINE_MS - 5_000);
    expect(screen.getByText(/Cargando modelo/)).toBeTruthy();
    expect(screen.queryByText(/agotado el tiempo de comprobación/)).toBeNull();
    expect(managedQueries(), "la vigilancia sondeó durante todo el plazo").toBeGreaterThan(100);

    await advance(10_000);
    const exhausted = screen.getByText(/agotado el tiempo de comprobación/);
    expect(exhausted.getAttribute("role")).toBe("status");
    expect(exhausted.textContent).toMatch(/puede seguir cargándose/);
    expect(exhausted.textContent).toMatch(/Refrescar/);
    // El aviso de observación se retira: ya no hay comprobación automática.
    expect(screen.queryByText(/Cargando modelo/)).toBeNull();

    // El estado real se conserva tal cual lo afirmó el backend: ni «error», ni
    // ausencia inventada, ni badge de avería.
    expect(screen.getByText("Conectado (motor propio)")).toBeTruthy();
    expect(exhausted.textContent).not.toMatch(/error|fallo|ca[íi]do|no responde/i);
    expect(document.body.textContent).not.toMatch(/fallo del motor/i);

    // Reposo real: ningún temporizador sigue consultando.
    const atEnd = managedQueries();
    await advance(60_000);
    expect(managedQueries(), "plazo agotado: sin temporizadores sondeando").toBe(atEnd);
  });

  it("«Refrescar» tras el agotamiento reabre la observación desde cero", async () => {
    installScript();
    mountCard();
    // Primera lectura: hasta que el estado `loading` no está publicado, el
    // plazo no ha empezado a contar (empieza al observar la carga).
    await advance(50);
    expect(screen.getByText(/Cargando modelo/)).toBeTruthy();

    await advance(MODEL_WATCH_DEADLINE_MS + 10_000);
    expect(screen.getByText(/agotado el tiempo de comprobación/)).toBeTruthy();

    clickRefreshButton();
    await advance(50);
    expect(screen.queryByText(/agotado el tiempo de comprobación/)).toBeNull();
    expect(screen.getByText(/Cargando modelo/)).toBeTruthy();

    // La vigilancia nueva vuelve a sondear de verdad (no solo cambia el texto).
    const live = managedQueries();
    await advance(MODEL_WATCH_INTERVAL_MS * 2);
    expect(managedQueries()).toBeGreaterThan(live);
  });
});
