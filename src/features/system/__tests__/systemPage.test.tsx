/**
 * Sistema (T6, fase 3): Ahora · Diagnóstico · Registros.
 *
 * Aceptación de la fase:
 * - ninguna cifra sin origen real: cada una sale del DTO de Rust, con su
 *   valor o con «no disponible» y el motivo;
 * - al salir de la pestaña (o con la ventana oculta) cesan las lecturas, y
 *   nunca se solapan dos;
 * - el informe se enseña entero antes de copiarlo y se copia ese mismo
 *   texto (que una frase del chat no entra lo prueba Rust: `report/tests.rs`
 *   y `supervisor/tests.rs`).
 *
 * Además: Registros solo en Avanzado, Sencillo sin jerga en los dos idiomas,
 * y lo que hacía el panel del supervisor (Detener, Reiniciar, último fallo,
 * servicio de Strata) en su sitio nuevo.
 */
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import liveGolden from "../../../lib/__tests__/fixtures/system_live_get.golden.json";
import reportGolden from "../../../lib/__tests__/fixtures/support_report_get.golden.json";
import diagnosticsGolden from "../../../lib/__tests__/fixtures/managed_run_diagnostics.golden.json";
import supervisorStatusGolden from "../../../lib/__tests__/fixtures/supervisor_status.golden.json";
import systemFactsGolden from "../../../lib/__tests__/fixtures/system_facts_get.golden.json";
import { EN, ES } from "../../../i18n";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { supportReportText, type SupportReportDto } from "../../../lib/supportReport";
import type { SystemFactsDto } from "../../../lib/systemFacts";
import { uiText, type UiTextDto } from "../../../lib/uiText";
import type { PageId } from "../../../pages";
import { CHAT_JARGON, CHAT_JARGON_EN } from "../../workspace/plainText";
import { driverFinding } from "../findings";
import { SystemPage } from "../SystemPage";
import { LIVE_INTERVAL_MS, RECENT_READINGS } from "../useSystemLive";
import {
  basaltProfile,
  callsOf,
  installBackend,
  mountWithApp,
  newScript,
  strataProfile,
  strataServiceRunning,
  type Script,
} from "./systemKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let script: Script;
let writeText: ReturnType<typeof vi.fn>;
let navigate: ReturnType<typeof vi.fn<(id: PageId) => void>>;

beforeEach(() => {
  localStorage.clear();
  script = newScript();
  navigate = vi.fn();
  invokeMock.mockReset();
  installBackend(invokeMock, script);
  writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const mount = (mode: "simple" | "advanced", language: "es" | "en" = "es") =>
  mountWithApp(<SystemPage navigate={navigate} />, mode, language);
const gets = () => callsOf(invokeMock, "system_live_get").length;
const stops = () => callsOf(invokeMock, "system_live_stop").length;
const tabNames = () => screen.getAllByRole("tab").map((tab) => tab.textContent);
const openTab = (name: string) => fireEvent.click(screen.getByRole("tab", { name }));
/** Avanza el reloj falso y deja correr las promesas pendientes. */
const tick = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

describe("pestañas", () => {
  it("Sencillo: Ahora y Diagnóstico; Avanzado añade Registros", async () => {
    mount("simple");
    expect(tabNames()).toEqual(["Ahora", "Diagnóstico"]);
    cleanup();
    mount("advanced");
    expect(tabNames()).toEqual(["Ahora", "Diagnóstico", "Registros"]);
    // Nada de lo de las otras pestañas se consulta al entrar en Ahora.
    await waitFor(() => expect(gets()).toBeGreaterThan(0));
    expect(callsOf(invokeMock, "managed_run_logs")).toHaveLength(0);
    expect(callsOf(invokeMock, "support_report_get")).toHaveLength(0);
  });
});

/* ─────────────── Ahora ─────────────── */

/** Cada cifra de las tarjetas: o un número, o «no disponible» con su motivo. */
function expectEveryFigureExplained(): void {
  const figures = [
    ...document.querySelectorAll(
      ".law-room__free, .law-room__part dd, .law-working__now > :last-child, .law-working__extra dd",
    ),
  ];
  expect(figures.length).toBeGreaterThan(3);
  for (const figure of figures) {
    const text = figure.textContent ?? "";
    if (text.startsWith(ES.t.common.notAvailable)) {
      expect(figure.querySelector(".law-live__reason")?.textContent?.trim(), text).not.toBe("");
    } else {
      expect(text, text).toMatch(/\d/);
    }
  }
}
const region = (name: string) => screen.getByRole("region", { name });
/** Los dos bloques: cuánto queda libre de cada cosa, y cuánto trabaja. */
const ROOM = "Cuánto sitio queda";
const WORK = "Qué está trabajando";
const inside = (block: string, name: string) => within(region(block)).getByRole("group", { name });
const roomOf = (name: string) => screen.findAllByRole("group", { name }).then(() => inside(ROOM, name));
const GIB = 1024 ** 3;
const read = (value: number) => ({ value, reason: null });
/** Una tarjeta de 12 GiB, 16 de memoria y un disco, con lo que diga la prueba. */
const machine = (more: Record<string, unknown> = {}) => ({
  ...liveGolden[0]!,
  gpus: [{ ...liveGolden[0]!.gpus[0]!, memoryUsedBytes: read(11 * GIB), memoryTotalBytes: read(12 * GIB) }],
  ram: { usedBytes: read(10 * GIB), totalBytes: read(16 * GIB) },
  disks: [liveGolden[0]!.disks[0]!],
  engine: { engine: "llama-cpp", state: "ready", ramBytes: read(4 * GIB), vramBytes: read(10 * GIB) },
  ...more,
});

describe("Ahora: cifras reales o «no disponible» con su motivo", () => {
  it("con dos tarjetas, una sin datos, y el motor en marcha", async () => {
    mount("simple");
    await screen.findByText("NVIDIA GeForce RTX 3060");
    const [first, second] = [inside(ROOM, "Tarjeta gráfica 1"), inside(ROOM, "Tarjeta gráfica 2")];
    const [working, idle] = [inside(WORK, "Tarjeta gráfica 1"), inside(WORK, "Tarjeta gráfica 2")];
    expect(first.textContent).toContain("10,0 GiB libres de 12,0 GiB");
    expect(within(working).getByText("7 %")).toBeTruthy();
    expect(working.textContent).toContain("41 °C");
    // El consumo solo en Avanzado.
    expect(working.textContent).not.toContain("Consumo");
    // Cada cifra con SU motivo: «no da este dato» (uso y memoria) y un fallo
    // con su error (temperatura), sin el error del controlador en lo primero.
    const missing = liveGolden[0]!.gpus[1]!;
    const notSupported = uiText(missing.loadPercent.reason as UiTextDto);
    expect(notSupported).toBe("La tarjeta no da este dato.");
    expect(uiText(missing.memoryUsedBytes.reason as UiTextDto)).toBe(notSupported);
    expect(within(second).getAllByText(notSupported)).toHaveLength(1);
    expect(within(idle).getAllByText(notSupported)).toHaveLength(1);
    expect(
      within(idle).getByText(uiText(missing.temperatureC.reason as UiTextDto)).textContent,
    ).toBe("No se pudo leer este dato de la tarjeta: Unknown Error");
    // Con dos tarjetas no se sabe cuánto usa el motor en cada una: va aparte.
    expect(first.textContent).not.toContain("El motor");
    expect(inside(ROOM, "Motor en marcha").textContent).toContain(
      uiText(liveGolden[0]!.engine!.vramBytes.reason as UiTextDto),
    );
    expect(inside(ROOM, "Memoria del equipo").textContent).toContain("El motor9,0 GiB");
    const disk = inside(ROOM, "Disco C:\\");
    expect(disk.textContent).toContain("200 GiB libres de 1000 GiB");
    // Lo ocupado también se dibuja, aunque no se reparta.
    const drawn = within(disk).getByRole("img", { name: /^Disco C:\\: En uso: 800 GiB; 200 GiB libres/ });
    expect([...drawn.children].map((part) => part.getAttribute("data-part"))).toEqual(["used", "free"]);
    expect(disk.textContent).toContain("Aquí están tus motores, modelos y conversaciones");
    // Cuánto trabaja el disco, no solo cuánto cabe.
    expect(within(inside(WORK, "Disco C:\\")).getByText("12 %")).toBeTruthy();
    expect(inside(WORK, "Disco C:\\").textContent).toContain("Lee 350 MB/s · escribe 0 MB/s");
    // El que no está conectado lo dice una vez, sin una actividad inventada.
    expect(inside(ROOM, "Disco Z:\\modelos").textContent).toContain(
      uiText(liveGolden[0]!.disks[1]!.freeBytes.reason as UiTextDto),
    );
    expect(within(region(WORK)).queryByRole("group", { name: "Disco Z:\\modelos" })).toBeNull();
    expectEveryFigureExplained();
  });

  it("en Avanzado se ve también el consumo de la tarjeta", async () => {
    mount("advanced");
    await screen.findByText("NVIDIA GeForce RTX 3060");
    expect(inside(WORK, "Tarjeta gráfica 1").textContent).toContain("Consumo18 W");
    // Lo que una tarjeta no da nunca no se nombra (las Radeon, el consumo); lo que ha fallado, sí.
    expect(inside(WORK, "Tarjeta gráfica 2").textContent).not.toContain("Consumo");
    expect(inside(WORK, "Tarjeta gráfica 2").textContent).toContain("Temperatura");
    expectEveryFigureExplained();
  });

  it("sin tarjeta legible ni otras cifras, dice por qué cada una", async () => {
    script.answers.system_live_get = () => liveGolden[1];
    mount("simple");
    const gpu = await roomOf("Tarjeta gráfica");
    expect(gpu.textContent).toContain(ES.t.common.notAvailable);
    expect(gpu.textContent).toContain(uiText(liveGolden[1]!.gpusReason as UiTextDto));
    expect(screen.queryByRole("group", { name: "Motor en marcha" })).toBeNull();
    expect(screen.queryByRole("group", { name: /^Disco/ })).toBeNull();
    // De la que no se ve, tampoco se dice cuánto trabaja.
    expect(within(region(WORK)).getAllByRole("group").map((one) => one.getAttribute("aria-label"))).toEqual(["Procesador"]);
    const missing = [ROOM, WORK].flatMap((block) => [...region(block).querySelectorAll(".law-live__none")]);
    expect(missing.length).toBeGreaterThan(1);
    for (const figure of missing) {
      expect(figure.querySelector(".law-live__reason")?.textContent?.trim()).toBeTruthy();
    }
  });

  it("dice quién usa la memoria: el motor y lo demás, con su dibujo contado en palabras", async () => {
    script.answers.system_live_get = () => machine();
    mount("simple");
    const gpu = await roomOf("Tarjeta gráfica");
    expect(gpu.textContent).toContain("1,0 GiB libres de 12,0 GiB");
    expect(gpu.textContent).toContain("El motor10,0 GiB");
    expect(gpu.textContent).toContain("Otros programas1,0 GiB");
    const bar = within(gpu).getByRole("img", {
      name: "Tarjeta gráfica: El motor: 10,0 GiB, Otros programas: 1,0 GiB; 1,0 GiB libres de 12,0 GiB",
    });
    const grows = [...bar.children].map((part) => [
      part.getAttribute("data-part"),
      Math.round((Number((part as HTMLElement).style.flexGrow) * 12) / 100),
    ]);
    expect(grows).toEqual([["engine", 10], ["others", 1], ["free", 1]]);
    expect(inside(ROOM, "Memoria del equipo").textContent).toContain("Otros programas6,0 GiB");
  });

  it("el motor nunca suma más que lo usado", async () => {
    script.answers.system_live_get = () =>
      machine({ engine: { engine: "llama-cpp", state: "ready", ramBytes: read(12 * GIB), vramBytes: read(13 * GIB) } });
    mount("simple");
    const gpu = await roomOf("Tarjeta gráfica");
    expect(gpu.textContent).toContain("El motor11,0 GiB");
    expect(gpu.textContent).toContain("Otros programas0,0 GiB");
  });

  it("si va a faltar memoria o disco, lo dice arriba; si no, no", async () => {
    script.answers.system_live_get = () => machine();
    mount("simple");
    await roomOf("Tarjeta gráfica");
    expect(region("Cómo está").textContent).not.toMatch(/Quedan|quedan/);
    cleanup();
    script.answers.system_live_get = () =>
      machine({
        ram: { usedBytes: read(15 * GIB), totalBytes: read(16 * GIB) },
        disks: [{ ...liveGolden[0]!.disks[0]!, freeBytes: read(8 * GIB) }],
      });
    mount("simple");
    await roomOf("Tarjeta gráfica");
    const standing = region("Cómo está");
    expect(within(standing).getAllByRole("img", { name: "Aviso" })).toHaveLength(2);
    expect(standing.textContent).toContain("Quedan 1,0 GiB de memoria libres");
    expect(standing.textContent).toContain("En C:\\ quedan 8,0 GiB libres");
  });

  it("arriba, el motor en una frase, con «Abrir chat» y «Detener»", async () => {
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    script.engine = "strata";
    script.status = supervisorStatus({ state: "ready", active: true, generation: 2, profileId: "perfil-strata-1", pid: 4242 });
    script.answers.strata_service_status = () => strataServiceRunning();
    script.answers.supervisor_stop = () => supervisorStatus({ state: "stopping", active: true, generation: 2, profileId: "perfil-strata-1" });
    mount("simple");
    const standing = await screen.findByRole("region", { name: "Cómo está" });
    await waitFor(() => expect(standing.textContent).toMatch(/\(Strata 0\.2\.29\) está listo desde hace/));
    fireEvent.click(within(standing).getByRole("button", { name: "Abrir chat" }));
    expect(navigate).toHaveBeenCalledWith("playground");
    fireEvent.click(within(standing).getByRole("button", { name: "Detener" }));
    await waitFor(() => expect(callsOf(invokeMock, "supervisor_stop")).toHaveLength(1));
  });

  it("parado, lo dice y no ofrece detener nada", async () => {
    mount("simple");
    const standing = await screen.findByRole("region", { name: "Cómo está" });
    expect(standing.textContent).toContain("No hay ningún motor en marcha.");
    expect(within(standing).queryByRole("button", { name: "Detener" })).toBeNull();
  });

  it("el dibujo del uso es de lo leído: crece con cada lectura, y donde faltó una se parte", async () => {
    const uses: (number | null)[] = [10, 90, null, 40];
    let count = 0;
    script.answers.system_live_get = () => {
      const value = uses[Math.min(count, uses.length - 1)]!;
      count += 1;
      const loadPercent = value === null ? liveGolden[0]!.gpus[1]!.loadPercent : read(value);
      return machine({ gpus: [{ ...liveGolden[0]!.gpus[0]!, loadPercent }] });
    };
    vi.useFakeTimers();
    mount("simple");
    await tick(0);
    const lines = () => [...inside(WORK, "Tarjeta gráfica").querySelectorAll(".law-spark__line")];
    expect(lines()).toHaveLength(1);
    await tick(LIVE_INTERVAL_MS);
    // Dos puntos: el segundo, más arriba.
    const [low, high] = lines()[0]!.getAttribute("d")!.slice(2).split(" L ").map((p) => Number(p.split(" ")[1]));
    expect(high!).toBeLessThan(low!);
    await tick(LIVE_INTERVAL_MS);
    await tick(LIVE_INTERVAL_MS);
    expect(lines()).toHaveLength(2);
    // Solo el último minuto.
    await tick(LIVE_INTERVAL_MS * RECENT_READINGS * 2);
    expect(lines()).toHaveLength(1);
    expect(lines()[0]!.getAttribute("d")!.split(" L ")).toHaveLength(RECENT_READINGS + 1);
  });

  it("«Hacer sitio» va con la memoria, en sus mismas unidades, y mira otra vez si cambia mucho", async () => {
    let used = 10;
    script.answers.system_live_get = () => machine({ ram: { usedBytes: read(used * GIB), totalBytes: read(16 * GIB) } });
    vi.useFakeTimers();
    mount("simple");
    await tick(0);
    const looks = () => callsOf(invokeMock, "room_programs").length;
    const programs = within(region(ROOM)).getByRole("list");
    // 2,5 GB del programa, contados como la memoria de arriba.
    expect(programs.textContent).toContain("Estudio2,3 GiB");
    const first = looks();
    // Que se mueva un poco es lo normal.
    used = 10.6;
    await tick(LIVE_INTERVAL_MS);
    expect(looks()).toBe(first);
    // Se ha cerrado algo por fuera, o se ha cargado un modelo: la lista ya no vale.
    used = 7;
    await tick(LIVE_INTERVAL_MS);
    expect(looks()).toBe(first + 1);
    await tick(LIVE_INTERVAL_MS * 3);
    expect(looks()).toBe(first + 1);
  });

  it("nada se dice dos veces: «Este equipo» es lo que no cambia", async () => {
    mount("advanced");
    await screen.findByText("CPU de prueba 9000X");
    const page = document.body.textContent!;
    expect(page).not.toMatch(/disponible en la detección|Disco libre|· libre:/);
    expect(page).toContain("total: 64,0 GiB");
  });

  it("un fallo de lectura se dice y no deja cifras viejas a la vista", async () => {
    let fail = false;
    script.answers.system_live_get = () => {
      if (fail) throw { code: "live.error.failed", params: { error: "os error 5" } };
      return liveGolden[0];
    };
    vi.useFakeTimers();
    mount("simple");
    await tick(0);
    expect(screen.getByText("NVIDIA GeForce RTX 3060")).toBeTruthy();
    fail = true;
    await tick(LIVE_INTERVAL_MS);
    expect(screen.getByRole("alert")).toBeTruthy();
    expect(screen.queryByText("NVIDIA GeForce RTX 3060")).toBeNull();
  });
});

describe("Ahora: se lee solo mientras se mira", () => {
  it("cada 2 segundos, como dice la pantalla", () => {
    expect(LIVE_INTERVAL_MS).toBe(2_000);
    expect(ES.t.system.workDescription).toContain("cada 2 segundos");
    expect(EN.t.system.workDescription).toContain("every 2 seconds");
  });

  it("una lectura lenta no deja otras esperando: al terminar, la siguiente es a los 2 s", async () => {
    let release: (() => void) | null = null;
    let count = 0;
    script.answers.system_live_get = () => {
      count += 1;
      if (count !== 2) return liveGolden[0];
      return new Promise((resolve) => {
        release = () => resolve(liveGolden[0]);
      });
    };
    vi.useFakeTimers();
    mount("simple");
    await tick(0);
    await tick(LIVE_INTERVAL_MS);
    expect(gets()).toBe(2);
    await tick(LIVE_INTERVAL_MS * 5);
    release!();
    await tick(0);
    // Nada se quedó en cola mientras tanto.
    expect(gets()).toBe(2);
    await tick(LIVE_INTERVAL_MS - 1);
    expect(gets()).toBe(2);
    await tick(1);
    expect(gets()).toBe(3);
  });

  it("una lectura cada 2 s, nunca dos a la vez, y al salir de la pestaña se suelta tras la que está en curso", async () => {
    let release: (() => void) | null = null;
    let count = 0;
    script.answers.system_live_get = () => {
      count += 1;
      if (count !== 2) return liveGolden[0];
      return new Promise((resolve) => {
        release = () => resolve(liveGolden[0]);
      });
    };
    vi.useFakeTimers();
    mount("simple");
    await tick(0);
    expect(gets()).toBe(1);
    const stopsBefore = stops();
    await tick(LIVE_INTERVAL_MS - 1);
    expect(gets()).toBe(1);
    await tick(1);
    expect(gets()).toBe(2);
    // La segunda no ha terminado: no se pide otra.
    await tick(LIVE_INTERVAL_MS * 5);
    expect(gets()).toBe(2);
    openTab("Diagnóstico");
    await tick(0);
    // «Soltar» espera a la lectura en curso…
    expect(stops()).toBe(stopsBefore);
    release!();
    await tick(0);
    // …y después ya no se lee nada.
    expect(stops()).toBe(stopsBefore + 1);
    await tick(LIVE_INTERVAL_MS * 5);
    expect(gets()).toBe(2);
  });

  it("si se abre con la ventana oculta, no lee hasta que se muestra", async () => {
    let state: DocumentVisibilityState = "hidden";
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
    try {
      vi.useFakeTimers();
      mount("simple");
      await tick(LIVE_INTERVAL_MS * 3);
      expect(gets()).toBe(0);
      state = "visible";
      document.dispatchEvent(new Event("visibilitychange"));
      await tick(0);
      expect(gets()).toBe(1);
    } finally {
      delete (document as unknown as Record<string, unknown>).visibilityState;
    }
  });

  it("con la ventana oculta deja de leer y vuelve al mostrarse; al cerrar la página suelta", async () => {
    let state: DocumentVisibilityState = "visible";
    const descriptor = Object.getOwnPropertyDescriptor(Document.prototype, "visibilityState");
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
    try {
      vi.useFakeTimers();
      mount("simple");
      await tick(0);
      const before = { gets: gets(), stops: stops() };
      state = "hidden";
      document.dispatchEvent(new Event("visibilitychange"));
      await tick(0);
      expect(stops()).toBe(before.stops + 1);
      await tick(LIVE_INTERVAL_MS * 5);
      expect(gets()).toBe(before.gets);
      state = "visible";
      document.dispatchEvent(new Event("visibilitychange"));
      await tick(0);
      expect(gets()).toBe(before.gets + 1);
      cleanup();
      await tick(0);
      expect(stops()).toBe(before.stops + 2);
      await tick(LIVE_INTERVAL_MS * 5);
      expect(gets()).toBe(before.gets + 1);
    } finally {
      delete (document as unknown as Record<string, unknown>).visibilityState;
      if (descriptor !== undefined) expect(document.visibilityState).toBe("visible");
    }
  });
});

/* ─────────────── Diagnóstico ─────────────── */

const FACTS = systemFactsGolden[0]!.facts as unknown as SystemFactsDto;

async function openDiagnosis(mode: "simple" | "advanced", language: "es" | "en" = "es"): Promise<HTMLElement> {
  mount(mode, language);
  openTab(language === "es" ? "Diagnóstico" : "Diagnosis");
  return screen.findByRole("list", { name: language === "es" ? "Cómo está todo" : "How everything is" });
}

describe("Diagnóstico en frases", () => {
  it("parado: lo dice, y también si el controlador de la tarjeta responde", async () => {
    const list = await openDiagnosis("simple");
    await waitFor(() => expect(list.textContent).toContain("No hay ningún motor en marcha."));
    await waitFor(() => expect(list.textContent).toContain(driverFinding(FACTS, ES).text));
    expect(driverFinding(FACTS, ES).text).toBe("El controlador de la tarjeta gráfica responde.");
    expect(driverFinding(systemFactsGolden[1]!.facts as unknown as SystemFactsDto, ES).tone).toBe("warning");
    expect(screen.queryByRole("button", { name: /Detener/ })).toBeNull();
    expect(screen.queryByText("Detalles técnicos")).toBeNull();
  });

  // T11: de una AMD, el controlador contesta si dice su memoria.
  it("con una Radeon, sin NVIDIA y sin ninguna", () => {
    const [, , radeon] = FACTS.gpus;
    const facing = (gpus: SystemFactsDto["gpus"]) => driverFinding({ ...FACTS, gpus }, ES).text;
    expect(radeon!.vendor).toBe("amd");
    expect(facing([radeon!])).toBe("El controlador de la tarjeta gráfica responde.");
    expect(facing([{ ...radeon!, memoryKind: "unified" }])).toBe(
      "No se ha encontrado una tarjeta gráfica con memoria propia en este equipo.",
    );
  });

  it("si la tarjeta rechaza el trabajo, no dice a la vez que responde", async () => {
    script.answers.managed_run_diagnostics = () => ({
      ...diagnosticsGolden,
      findings: [{ ...diagnosticsGolden.findings[0]!, code: "CARD_NOT_RESPONDING" }],
    });
    const list = await openDiagnosis("simple");
    await waitFor(() => expect(list.textContent).toContain("La tarjeta gráfica no responde. Reinicia el equipo"));
    expect(list.textContent).not.toContain("El controlador de la tarjeta gráfica responde");
  });

  it("lo que encuentran los registros: en Sencillo, en llano; en Avanzado, con qué hacer", async () => {
    script.answers.managed_run_diagnostics = () => diagnosticsGolden;
    const finding = diagnosticsGolden.findings[0]!;
    const simple = await openDiagnosis("simple");
    await waitFor(() => expect(simple.textContent).toContain(ES.t.system.logFinding.PORT_IN_USE));
    expect(simple.textContent).toContain(ES.t.system.logFindingHelp);
    // La recomendación técnica (cita `netstat` y el PID) no sale en Sencillo.
    expect(simple.textContent).not.toContain(uiText(finding.recommendation as UiTextDto));
    cleanup();
    const advanced = await openDiagnosis("advanced");
    await waitFor(() => expect(advanced.textContent).toContain(uiText(finding.title as UiTextDto)));
    expect(advanced.textContent).toContain(uiText(finding.recommendation as UiTextDto));
    expect(advanced.textContent).not.toContain(ES.t.system.logFindingHelp);
  });

  const DIAGNOSIS_CODES = [
    "PORT_IN_USE", "OUT_OF_MEMORY", "CUDA_INIT_FAILED", "NO_CUDA_DEVICE", "CARD_NOT_RESPONDING", "MODEL_NOT_FOUND",
    "PERMISSION_DENIED", "MODEL_FORMAT_INCOMPATIBLE", "UNRECOGNIZED_ARGUMENT", "MODEL_LOAD_FAILED",
  ] as const;

  it("hay frase llana para cada tipo de fallo que conoce el diagnóstico, en los dos idiomas", () => {
    expect(Object.keys(ES.t.system.logFinding).sort()).toEqual([...DIAGNOSIS_CODES].sort());
    expect(Object.keys(EN.t.system.logFinding).sort()).toEqual([...DIAGNOSIS_CODES].sort());
  });

  it.each(["es", "en"] as const)("todos los tipos de fallo, en Sencillo y sin jerga (%s)", async (language) => {
    script.answers.managed_run_diagnostics = () => ({
      ...diagnosticsGolden,
      findings: DIAGNOSIS_CODES.map((code) => ({ ...diagnosticsGolden.findings[0]!, code })),
    });
    const i18n = language === "es" ? ES : EN;
    const list = await openDiagnosis("simple", language);
    for (const code of DIAGNOSIS_CODES) {
      await waitFor(() => expect(list.textContent).toContain(i18n.t.system.logFinding[code]));
    }
    const text = list.textContent ?? "";
    const jargon = language === "es" ? [T2_SIMPLE_JARGON, CHAT_JARGON] : [CHAT_JARGON_EN];
    for (const pattern of jargon) expect(pattern.exec(text), text.slice(0, 300)).toBeNull();
    expect(text).not.toMatch(/CUDA|PID|netstat/);
  });

  it.each(
    supervisorStatusGolden
      .filter((status) => status.lastError !== null)
      .map((status) => [status.lastError!.code, status] as const),
  )("el último fallo «%s» se cuenta en inglés", async (_, status) => {
    script.status = status as unknown as Script["status"];
    const list = await openDiagnosis("simple", "en");
    const expected = uiText(status.lastError as UiTextDto, EN);
    await waitFor(() => expect(list.textContent).toContain(expected));
    expect(list.textContent).toContain("The last time an engine was started, it ended with a failure");
  });

  it("con Strata en marcha: listo, «Detener» y sin «Reiniciar»", async () => {
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    script.engine = "strata";
    script.status = supervisorStatus({ state: "ready", active: true, generation: 2, profileId: "perfil-strata-1", pid: 4242 });
    script.answers.strata_service_status = () => strataServiceRunning();
    script.answers.supervisor_stop = () => supervisorStatus({ state: "stopping", active: true, generation: 2, profileId: "perfil-strata-1" });
    const list = await openDiagnosis("simple");
    await waitFor(() => expect(list.textContent).toMatch(/\(Strata 0\.2\.29\) está listo desde hace \d+ s\./));
    expect(screen.queryByRole("button", { name: /Reiniciar/ })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Detener/ }));
    await waitFor(() => expect(callsOf(invokeMock, "supervisor_stop")).toHaveLength(1));
  });

  it("con Basalt en marcha, «Reiniciar» relanza ese mismo perfil", async () => {
    script.basalt = [basaltProfile("perfil-1", "Perfil Uno")];
    script.status = supervisorStatus({ state: "ready", active: true, generation: 1, profileId: "perfil-1", pid: 111 });
    script.answers.supervisor_restart = () => supervisorStatus({ state: "starting", active: true, generation: 2, profileId: "perfil-1" });
    await openDiagnosis("simple");
    const restart = (await screen.findByRole("button", { name: /Reiniciar/ })) as HTMLButtonElement;
    await waitFor(() => expect(restart.disabled).toBe(false));
    fireEvent.click(restart);
    await waitFor(() => expect(callsOf(invokeMock, "supervisor_restart")).toHaveLength(1));
    expect(callsOf(invokeMock, "supervisor_restart")[0]![1]).toEqual({ profileId: "perfil-1" });
  });
});

describe("Diagnóstico › Detalles técnicos (Avanzado)", () => {
  async function openDetails(): Promise<HTMLElement> {
    await openDiagnosis("advanced");
    const section = screen.getByRole("region", { name: "Detalles técnicos" });
    fireEvent.click(within(section).getAllByRole("button")[0]!);
    return section;
  }

  it("servicio de Strata: motor, modelo, puerto y estado, y su perfil", async () => {
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    script.engine = "strata";
    script.status = supervisorStatus({ state: "ready", active: true, generation: 2, profileId: "perfil-strata-1", pid: 4242 });
    script.answers.strata_service_status = () => strataServiceRunning();
    const section = await openDetails();
    await waitFor(() => expect(within(section).getByText("Motor del servicio")).toBeTruthy());
    const block = within(section).getByText("Motor del servicio").closest("dl")!;
    expect(block.textContent).toContain("Qwen3.8-Flash-Next");
    expect(block.textContent).toContain("8080");
    expect(block.textContent).toContain("Servicio disponible");
    expect(within(section).getByText(/perfil-strata-1 \(perfil de Strata\)/)).toBeTruthy();
    expect(within(section).queryByText(/perfil ya no existe/)).toBeNull();
    for (const title of ["Supervisor de procesos", "Motor gestionado (esta app)", "Modelos cargados"]) {
      expect(within(section).getByText(title, { selector: ".law-card__title" })).toBeTruthy();
    }
    expect(within(section).getByText("Terminaciones inesperadas")).toBeTruthy();
  });

  it("una ejecución de Basalt no muestra el bloque de Strata", async () => {
    script.basalt = [basaltProfile("perfil-1", "Perfil Uno")];
    script.status = supervisorStatus({ state: "ready", active: true, generation: 1, profileId: "perfil-1", pid: 111 });
    script.answers.strata_service_status = () => ({ ...strataServiceRunning(1, "perfil-1"), engine: "basalt" });
    const section = await openDetails();
    await waitFor(() => expect(within(section).getByText(/Perfil Uno \(perfil-1\)/)).toBeTruthy());
    expect(within(section).queryByText("Motor del servicio")).toBeNull();
  });
});

describe("Informe para soporte", () => {
  it("no se pide hasta pulsar; se enseña entero y se copia exactamente lo que se ve", async () => {
    await openDiagnosis("simple");
    expect(callsOf(invokeMock, "support_report_get")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Copiar informe para soporte…" }));
    const preview = await screen.findByRole("region", { name: "Informe para soporte" });
    const expected = supportReportText(reportGolden as unknown as SupportReportDto, ES);
    expect(preview.textContent).toBe(expected);
    // Aún no se ha copiado nada: primero se mira.
    expect(writeText).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Copiar el informe" }));
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    expect(writeText).toHaveBeenCalledWith(expected);
    // Solo se pidió el informe: ni conversaciones ni nada del chat.
    expect(callsOf(invokeMock, "support_report_get")).toEqual([["support_report_get"]]);
    expect(invokeMock.mock.calls.some(([command]) => /conversation|chat/i.test(String(command)))).toBe(false);
  });

  it("un fallo al prepararlo se dice", async () => {
    script.answers.support_report_get = () => {
      throw { code: "report.error.failed", params: { error: "os error 5" } };
    };
    await openDiagnosis("simple");
    fireEvent.click(screen.getByRole("button", { name: "Copiar informe para soporte…" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.queryByRole("region", { name: "Informe para soporte" })).toBeNull();
  });
});

/* ─────────────── Registros ─────────────── */

describe("Registros (Avanzado)", () => {
  it("se leen al abrir la pestaña y con «Volver a leer», nunca solos; «Copiar» copia lo que se ve", async () => {
    script.answers.managed_run_diagnostics = () => diagnosticsGolden;
    script.answers.managed_run_logs = () => ({
      generation: 4,
      records: [
        { sequence: 12, timestampMs: 1, generation: 4, source: "stderr", severity: "error", message: "address already in use", truncated: false },
      ],
      recordsInBuffer: 1,
      snapshotCapped: false,
      bufferDiscontinuity: false,
      droppedRecords: 0,
      clearedRecords: 0,
      truncatedRecords: 0,
    });
    mount("advanced");
    await waitFor(() => expect(gets()).toBeGreaterThan(0));
    expect(callsOf(invokeMock, "managed_run_logs")).toHaveLength(0);
    openTab("Registros");
    await screen.findByText(/address already in use/);
    const reads = callsOf(invokeMock, "managed_run_logs").length;
    expect(reads).toBeGreaterThan(0);
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(callsOf(invokeMock, "managed_run_logs")).toHaveLength(reads);
    fireEvent.click(screen.getByRole("button", { name: /Volver a leer/ }));
    await waitFor(() => expect(callsOf(invokeMock, "managed_run_logs")).toHaveLength(reads + 1));
    fireEvent.click(screen.getByRole("button", { name: "Copiar registros" }));
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    const copied = String(writeText.mock.calls[0]![0]);
    expect(copied).toContain("[#12] stderr/error: address already in use");
    expect(copied).toContain("[PORT_IN_USE]");
    // Leer Registros no deja a Ahora leyendo.
    const live = gets();
    await new Promise((resolve) => setTimeout(resolve, LIVE_INTERVAL_MS + 200));
    expect(gets()).toBe(live);
  });
});

/* ─────────────── Sencillo sin jerga ─────────────── */

/** Textos de la zona que solo se ven en Avanzado. */
const ADVANCED_ONLY = new Set(["externalEngineAt", "power", "technical", "technicalSummary"]);

function zoneTexts(zone: unknown, path = ""): [string, string][] {
  if (typeof zone === "string") return [[path, zone]];
  if (typeof zone === "function") {
    const args = Array.from({ length: zone.length }, () => "X");
    return [[path, String((zone as (...xs: unknown[]) => unknown)(...args))]];
  }
  return Object.entries(zone as Record<string, unknown>)
    .filter(([key]) => !ADVANCED_ONLY.has(key))
    .flatMap(([key, value]) => zoneTexts(value, path === "" ? key : `${path}.${key}`));
}

describe("Sencillo sin jerga", () => {
  it("ningún texto de la zona de Sencillo usa jerga, en español ni en inglés", () => {
    const es = zoneTexts(ES.t.system);
    const en = zoneTexts(EN.t.system);
    expect(es.length).toBeGreaterThan(40);
    for (const [path, text] of es) {
      expect(T2_SIMPLE_JARGON.exec(text), path).toBeNull();
      expect(CHAT_JARGON.exec(text), path).toBeNull();
    }
    for (const [path, text] of en) {
      expect(CHAT_JARGON_EN.exec(text), path).toBeNull();
      expect(text, path).not.toMatch(/[áéíóúñ¿¡«»]/i);
    }
  });

  it.each(["es", "en"] as const)("lo que se ve en Ahora y Diagnóstico (%s)", async (language) => {
    const jargon = language === "es" ? [T2_SIMPLE_JARGON, CHAT_JARGON] : [CHAT_JARGON_EN];
    mount("simple", language);
    await screen.findByText("NVIDIA GeForce RTX 3060");
    const now = document.body.textContent ?? "";
    openTab(language === "es" ? "Diagnóstico" : "Diagnosis");
    await screen.findByRole("list", { name: language === "es" ? "Cómo está todo" : "How everything is" });
    fireEvent.click(
      screen.getByRole("button", { name: language === "es" ? "Copiar informe para soporte…" : "Copy report for support…" }),
    );
    await screen.findByRole("region", { name: language === "es" ? "Informe para soporte" : "Report for support" });
    const report = screen.getByRole("region", { name: language === "es" ? "Informe para soporte" : "Report for support" });
    // El informe es para soporte: se enseña tal cual, con su detalle.
    const diagnosis = (document.body.textContent ?? "").replace(report.textContent ?? "", "");
    for (const text of [now, diagnosis]) {
      for (const pattern of jargon) expect(pattern.exec(text), text.slice(0, 200)).toBeNull();
    }
    if (language === "en") {
      expect(spanishBits(frontText(liveGolden, systemFactsGolden, reportGolden).replace(report.textContent ?? "", ""))).toEqual([]);
    }
  });
});
