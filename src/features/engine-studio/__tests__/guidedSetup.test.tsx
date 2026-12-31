/**
 * Pruebas del asistente de configuración guiada (T1.6).
 *
 * Ningún motor real se consulta, se lanza ni se detiene: el puente IPC está
 * guionizado. Se comprueban las promesas del asistente:
 * - Se muestra cuando NO hay motor gestionado en marcha y cede cuando hay
 *   una ejecución de otra parte.
 * - Los 3 pasos (instalación → modelo → revisar) piden los datos reales por
 *   IPC y muestran la propuesta (frases llanas en sencillo; explicación,
 *   certeza y evidencia por valor en avanzado).
 * - «Crear y arrancar» crea el perfil NUEVO (id vacío: lo asigna el store
 *   con nombre único) y lo lanza por el supervisor existente.
 * - El fallo de arranque muestra el diagnóstico existente (frase llana en
 *   sencillo) con «Reintentar» y «Detener» siempre disponibles.
 * - Un rechazo de CREACIÓN no lanza el motor y se declara tal cual.
 *
 * T1.8: la fase «en marcha» del asistente pasó a «Tu motor» (cabecera de
 * Engine Studio). Las pruebas montan la cabecera real (`EngineHome`: «Tu
 * motor» + asistente) para seguir comprobando el flujo completo; «Tu motor»
 * consulta además los perfiles y el estado del motor gestionado (guionizados
 * abajo).
 */
import { cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un backend guionizado.
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
// Diálogo seguro de archivos (elegir un `.basalt` ya descargado).
const { dialogOpenMock } = vi.hoisted(() => ({ dialogOpenMock: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: dialogOpenMock }));

import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import type { SupervisorStatusDto } from "../../../lib/supervisor";
import suggestionGolden from "../../../lib/__tests__/fixtures/guided_setup_suggest.golden.json";
import suggestionUnrecognizedGolden from "../../../lib/__tests__/fixtures/guided_setup_suggest_unrecognized.golden.json";
import suggestionExcludedGolden from "../../../lib/__tests__/fixtures/guided_setup_suggest_excluded_gpus.golden.json";
import modelsScanGolden from "../../../lib/__tests__/fixtures/guided_models_scan.golden.json";
import { citations, frontText, spanishBits, ui } from "../../../i18n/__tests__/englishKit";
import { readLastLaunch } from "../../../lib/lastLaunch";
import { managedStatusFor, renderEngineHome, renderEngineHomeI18n, strataServiceFor } from "./engineHomeKit";

beforeAll(() => {
  // Detección de runtime de escritorio: sin esto el asistente se comporta
  // como «navegador» (no hay backend que consultar).
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/* ─────────────────── Backend IPC falso guionizado ─────────────────── */

/** Opción del paso 1 de la instalación viva (T1.8: en Sencillo es solo
 *  «Basalt 0.7.2»; en Avanzado, versión + ruta + procedencia). */
const BASALT_OPTION = /^Basalt 0\.7\.2$|Basalt · versión 0\.7\.2/;

const EXE = "C:\\ficticio\\engines\\basalt\\0.7.2\\bin\\basalt.exe";
const MODEL = "C:\\ficticio\\modelos\\qwen.basalt";
const GIB20 = 20 * 1024 ** 3;

/** Estado del supervisor que devuelve `supervisor_status` (mutable entre
 * pasos: las órdenes lo actualizan como haría el supervisor real). */
let currentStatus: SupervisorStatusDto;
/** Comportamiento guionizado de `supervisor_start`. */
let startBehavior: { ok: boolean; message?: string };
/** Comportamiento guionizado de `guided_setup_confirm`. */
let confirmBehavior: { ok: boolean; message?: string };
/** La sugerencia se guioniza CON familia reconocida (plan de memoria en 3
 * niveles + entradas family/pleIo) o sin ella (camino T1.6). */
let suggestBehavior: { recognized: boolean; doesNotFit: boolean };
/** Perfiles de Basalt del almacén (los crea `guided_setup_confirm`). */
let storedProfiles: unknown[];

function stoppedStatus(): SupervisorStatusDto {
  return supervisorStatus({
    state: "stopped",
    active: false,
    profileId: null,
    pid: null,
    generation: 0,
  });
}

/** Instalaciones añadidas por una prueba al escaneo (T1.8). */
let extraInstallations: unknown[] = [];

function installationsReport() {
  return {
    installations: [
      ...extraInstallations,
      {
        id: "inst-viva",
        engineId: "basalt",
        exePath: EXE,
        version: "0.7.2",
        versionBasis: "known",
        platform: "windows",
        verification: "exeExists",
        compatibility: "unknown",
        source: "appInstallation",
      },
      {
        // Instalación con ejecutable ausente: NO se ofrece (no se puede
        // proponer una configuración sobre un exe muerto).
        id: "inst-muerta",
        engineId: "basalt",
        exePath: "C:\\ficticio\\muerto\\basalt.exe",
        version: null,
        versionBasis: "unknown",
        platform: "windows",
        verification: "exeMissing",
        compatibility: "unknown",
        source: "profile",
      },
    ],
    warnings: [],
    scannedAtMs: 1_700_000_000_000,
    truncated: false,
  };
}

function modelsReport(warnings: unknown[] = []) {
  return {
    models: [
      {
        name: "qwen.basalt",
        path: MODEL,
        folder: "C:\\ficticio\\modelos",
        sizeBytes: 20 * 1024 * 1024 * 1024,
      },
    ],
    warnings,
    scannedAtMs: 1_700_000_000_000,
    truncated: false,
  };
}

function suggestionFixture() {
  return {
    engineId: "basalt",
    engineName: "Basalt",
    installation: {
      exePath: EXE,
      version: "0.7.2",
      appManaged: true,
      ready: true,
      pending: [],
    },
    model: {
      name: "qwen.basalt",
      path: MODEL,
      folder: "C:\\ficticio\\modelos",
      sizeBytes: 20 * 1024 * 1024 * 1024,
    },
    profile: {
      id: "",
      name: "Basalt 0.7.2 · qwen",
      exePath: EXE,
      pythonPath: "C:\\ficticio\\engines\\basalt\\0.7.2\\.venv\\Scripts\\python.exe",
      modelPath: MODEL,
      port: 8080,
      maxContext: 8192,
      gpu: { kind: "auto" },
      gpuMode: null,
      gpuShare: [],
      peerReserveMib: 0,
      kv: "fp16",
      kvResident: 0,
      expertCache: { mode: "auto" },
      vramReserveMib: 700,
      ramReserveMib: 2048,
      residentExperts: false,
      parallel: 1,
      slotFullContext: false,
    },
    entries: [
      {
        field: "name",
        label: ui("guided.label.name"),
        value: ui("guided.value.text", { text: "Basalt 0.7.2 · qwen" }),
        explanation: ui("guided.explain.name"),
        certainty: "prudentDefault",
        evidence: ui("common.data.literal", { text: "Decisión de la app sobre el store de perfiles." }),
      },
      {
        field: "port",
        label: ui("guided.label.port"),
        value: ui("guided.value.text", { text: "8080" }),
        explanation: ui("guided.explain.port"),
        certainty: "prudentDefault",
        evidence: ui("common.data.literal", { text: "Tabla TCP del kernel." }),
      },
      {
        field: "maxContext",
        label: ui("guided.label.maxContext"),
        value: ui("guided.value.tokens", { tokens: 8192 }),
        explanation: ui("guided.explain.contextDefault"),
        certainty: "documented",
        evidence: ui("common.data.literal", { text: "docs/configuration/index.md §Context and KV cache." }),
      },
      {
        field: "fit",
        label: ui("guided.label.fit"),
        value: ui("guided.value.fits"),
        explanation: ui("guided.estimate.byFile", { weightsBytes: GIB20, vramReserveMib: 700, ramReserveMib: 2048 }),
        certainty: "estimated",
        evidence: ui("common.data.literal", { text: "Hechos del sistema (T1.4B)." }),
      },
    ],
    fit: {
      fits: true,
      weightsBytes: 20 * 1024 * 1024 * 1024,
      vramTotalBytes: null,
      ramAvailableBytes: 64 * 1024 * 1024 * 1024,
      ramSlots: null,
      usableBytes: 60 * 1024 * 1024 * 1024,
      kvPerTokenKnown: false,
      summary: ui("guided.fit.ram", { bytes: GIB20 }),
      estimate: ui("guided.estimate.byFile", { weightsBytes: GIB20, vramReserveMib: 700, ramReserveMib: 2048 }),
    },
    excludedGpus: [],
    simpleSummary: [
      ui("guided.summary.cardsUnknown"),
      ui("guided.fit.ram", { bytes: GIB20 }),
      ui("guided.summary.context", { tokens: 8192, pages: 12 }),
    ],
    warnings: [],
    suggestedAtMs: 1_700_000_000_000,
  };
}

/** Sugerencia guionizada CON familia reconocida (T1.6B, CORREGIDO): entradas
 * `family`/`pleIo`, KV recomendado, contexto por escalones, kv-resident
 * propuesto y reparto de memoria en 3 niveles. Cifras ficticias (la máquina
 * de pruebas: 2×16 GB + 64 GB, modelo de 20 GB — las mismas del golden
 * `guided_setup_suggest`). */
function suggestionFixtureWithPlan() {
  const base = suggestionFixture();
  const verdictSimple = ui("guided.verdict.cardsRamDisk", {
    cards: 2,
    ramBytes: 809511360,
    disk: ui("guided.verdict.diskSsd"),
  });
  return {
    ...base,
    profile: {
      ...base.profile,
      maxContext: 1048576,
      kv: "int8" as const,
      kvResident: 979740,
      pleIo: null,
    },
    entries: [
      {
        field: "family",
        label: ui("guided.label.family"),
        value: ui("guided.value.family", { model: "Qwen4-35B-A3B", architecture: "qwen4exp" }),
        explanation: ui("guided.explain.family", { model: "Qwen4-35B-A3B" }),
        certainty: "documented" as const,
        evidence: ui("common.data.literal", { text: "docs/models/qwen4-35b-a3b.md; tabla embebida (versión basalt-0.7.2)." }),
      },
      ...base.entries,
      {
        field: "pleIo",
        label: ui("guided.label.pleIo"),
        value: ui("guided.value.pleIoDefault"),
        explanation: ui("guided.explain.pleIo"),
        certainty: "documented" as const,
        evidence: ui("common.data.literal", { text: "docs/configuration/index.md §Expert cache and memory." }),
      },
    ],
    fit: {
      ...base.fit,
      kvPerTokenKnown: true,
      summary: verdictSimple,
      estimate: ui("guided.estimate.noSections"),
    },
    memoryPlan: {
      levels: [
        {
          level: "vram" as const,
          description: ui("guided.level.vramUnknown"),
          bytes: 32996578880,
          evidence: ui("common.data.literal", { text: "docs/configuration/index.md §Expert cache and memory." }),
          certainty: "estimated" as const,
        },
        {
          level: "ram" as const,
          description: ui("guided.level.ramUnknown"),
          bytes: 7251962304,
          evidence: ui("common.data.literal", { text: "docs/configuration/index.md §Expert cache and memory." }),
          certainty: "estimated" as const,
        },
        {
          level: "ssd" as const,
          description: ui("guided.level.ssdNgram"),
          bytes: 536870912000,
          evidence: ui("common.data.literal", { text: "docs/models/qwen4-35b-a3b.md §Pack." }),
          certainty: "estimated" as const,
        },
      ],
      verdict: "cardsRamDisk" as const,
      verdictSimple,
      estimate: ui("guided.estimate.noSections"),
    },
    simpleSummary: [
      verdictSimple,
      ui("guided.summary.context", { tokens: 1048576, pages: 1573 }),
    ],
  };
}

/** Sugerencia guionizada con veredicto «claramente no cabe» (CORRECCIÓN 2
 * de T1.6B): en el modo sencillo NO se ofrece «Crear y arrancar»; en el
 * avanzado exige confirmación explícita. Cifras ficticias. */
function suggestionDoesNotFitFixture() {
  const base = suggestionFixture();
  const doesNotFit = ui("guided.verdict.coreTooBig");
  return {
    ...base,
    fit: {
      ...base.fit,
      fits: false,
      summary: doesNotFit,
    },
    simpleSummary: [doesNotFit],
  };
}

function diagnosticsFixture() {
  return {
    generation: 2,
    findings: [
      {
        code: "PORT_IN_USE",
        severity: "error",
        title: ui("common.data.literal", { text: "El puerto ya está ocupado" }),
        observation: ui("common.data.literal", { text: "el motor no pudo escuchar porque el puerto ya estaba en uso" }),
        possibleCause: ui("common.data.literal", { text: "posible causa: otra instancia tiene el puerto." }),
        recommendation: ui("common.data.literal", { text: "detén el otro servicio desde la app." }),
        generation: 2,
        evidence: [12],
        evidenceTotal: 1,
        evidenceIncomplete: false,
      },
    ],
    recordsAnalyzed: 5,
    recordsInBuffer: 5,
    snapshotCapped: false,
    bufferDiscontinuity: false,
    droppedRecords: 0,
    clearedRecords: 0,
    truncatedRecords: 0,
  };
}

function storedFixture(id: string, name: string) {
  const fixture = suggestionFixture();
  return {
    schemaVersion: 1,
    createdAtMs: 1_700_000_000_000,
    updatedAtMs: 1_700_000_000_000,
    profile: { ...fixture.profile, id, name },
  };
}

function installScript(): void {
  invokeMock.mockImplementation(async (command: string) => {
    switch (command) {
      case "supervisor_status":
        return currentStatus;
      case "engine_installations_scan":
        return installationsReport();
      case "guided_models_scan":
        return modelsReport();
      case "guided_setup_suggest":
        if (suggestBehavior.doesNotFit) return suggestionDoesNotFitFixture();
        return suggestBehavior.recognized
          ? suggestionFixtureWithPlan()
          : suggestionFixture();
      case "guided_setup_confirm": {
        if (!confirmBehavior.ok) {
          // T3b 4b-3 (D6 A): el mensaje del rechazo es un texto con código.
          throw { code: "invalidProfile", message: ui("common.data.literal", { text: confirmBehavior.message ?? "fallo" }), issues: [] };
        }
        const stored = storedFixture("perfil-guiado", "Basalt 0.7.2 · qwen");
        storedProfiles = [stored];
        return stored;
      }
      case "supervisor_start": {
        if (!startBehavior.ok) {
          throw {
            code: "spawnFailed",
            message: ui("common.data.literal", { text: startBehavior.message ?? "No se pudo crear el proceso." }),
            issues: [],
          };
        }
        // El arranque aceptado publica la ejecución en marcha. (Se guioniza
        // directamente `ready`: el ciclo de vida del supervisor ya tiene sus
        // propias pruebas; aquí importa la reacción del asistente.)
        currentStatus = supervisorStatus({
          state: "ready",
          active: true,
          generation: 2,
          profileId: "perfil-guiado",
          pid: 999,
        });
        return currentStatus;
      }
      case "supervisor_stop": {
        currentStatus = stoppedStatus();
        return currentStatus;
      }
      case "managed_run_diagnostics":
        return diagnosticsFixture();
      // T1.8 — «Tu motor»: perfiles de los dos almacenes y estado del motor
      // gestionado / del servicio (coherentes con el supervisor guionizado).
      case "profiles_list":
        return storedProfiles;
      case "strata_profiles_list":
        return [];
      case "managed_service_status":
        return managedStatusFor(currentStatus, "basalt");
      case "strata_service_status":
        return strataServiceFor(currentStatus, "basalt");
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
}

/** T1.8 — Auditoría de jerga: nada de esto en lo que pinta Sencillo. */
const SIMPLE_JARGON = /\bKV\b|puerto|venv|\bserve\b|run config|jsonl|\bfeed\b|supervisor/i;
function expectNoJargon(): void {
  expect(document.body.textContent ?? "").not.toMatch(SIMPLE_JARGON);
}

function mountWizard(userMode: "simple" | "advanced" = "simple") {
  if (userMode === "advanced") {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ theme: "dark", userMode: "advanced", sidebarCollapsed: false }),
    );
  }
  const navigate = vi.fn();
  renderEngineHome(navigate);
  return navigate;
}

function calls(command: string): Array<Record<string, unknown> | undefined> {
  return invokeMock.mock.calls
    .filter(([name]) => name === command)
    .map(([, args]) => args as Record<string, unknown> | undefined);
}

/** Avanza el asistente hasta el paso 3 (instalación + modelo elegidos). */
async function advanceToStep3(): Promise<void> {
  // Paso 1: la instalación viva (la muerta no se ofrece).
  await waitFor(() => expect(screen.getByLabelText(BASALT_OPTION)).toBeTruthy());
  expect(screen.queryByText(/muerto/)).toBeNull();
  fireEvent.click(screen.getByLabelText(BASALT_OPTION));
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  // Paso 2: el modelo descubierto.
  await waitFor(() => expect(screen.getByText(/qwen\.basalt/)).toBeTruthy());
  fireEvent.click(screen.getByLabelText(/qwen\.basalt/));
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  // Paso 3: la sugerencia llega por IPC.
  await waitFor(() => expect(calls("guided_setup_suggest")).toHaveLength(1));
  await waitFor(() => expect(screen.getByRole("button", { name: /Crear y arrancar/ })).toBeTruthy());
}

/** Avanza hasta el paso 3 SIN esperar «Crear y arrancar» (caso en que el
 * veredicto es «claramente no cabe» y el modo sencillo no lo ofrece). */
async function advanceToStep3WithoutLaunchButton(): Promise<void> {
  await waitFor(() => expect(screen.getByLabelText(BASALT_OPTION)).toBeTruthy());
  fireEvent.click(screen.getByLabelText(BASALT_OPTION));
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  await waitFor(() => expect(screen.getByText(/qwen\.basalt/)).toBeTruthy());
  fireEvent.click(screen.getByLabelText(/qwen\.basalt/));
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  await waitFor(() => expect(calls("guided_setup_suggest")).toHaveLength(1));
  await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
}

beforeEach(() => {
  localStorage.clear();
  currentStatus = stoppedStatus();
  startBehavior = { ok: true };
  confirmBehavior = { ok: true };
  suggestBehavior = { recognized: false, doesNotFit: false };
  storedProfiles = [];
  extraInstallations = [];
  invokeMock.mockReset();
  installScript();
});

afterEach(() => {
  cleanup();
});

describe("GuidedSetup — configuración guiada (T1.6)", () => {
  it("se muestra sin motor gestionado y guía los 3 pasos hasta crear y arrancar", async () => {
    const navigate = mountWizard();

    // Visible con el supervisor en reposo: paso 1.
    expect(screen.getByText("Configurar y arrancar")).toBeTruthy();
    expect(screen.getByText("Paso 1 de 3")).toBeTruthy();
    await waitFor(() => expect(screen.getByLabelText(BASALT_OPTION)).toBeTruthy());
    expectNoJargon();

    await advanceToStep3();
    expectNoJargon();

    // Modo sencillo (por defecto): frases llanas de la propuesta.
    expect(screen.getByText("El modelo ocupa unos 20 GB y cabe en la memoria del equipo.")).toBeTruthy();
    // Sin jerga en el modo sencillo.
    expect(screen.queryByText(/Documentado por el motor/)).toBeNull();

    // «Crear y arrancar»: crea el perfil NUEVO (id vacío: el store asigna el
    // único) y lanza por el supervisor existente.
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("guided_setup_confirm")).toHaveLength(1));
    const confirmArgs = calls("guided_setup_confirm")[0];
    const sentProfile = confirmArgs?.profile as Record<string, unknown>;
    expect(sentProfile.id).toBe("");
    expect(sentProfile.name).toBe("Basalt 0.7.2 · qwen");
    await waitFor(() => expect(calls("supervisor_start")).toHaveLength(1));
    expect(calls("supervisor_start")[0]).toEqual({ profileId: "perfil-guiado" });

    // Ejecución en marcha: se ve arriba (T1.8) con el motor, el
    // modelo y «Abrir chat» / «Detener»; los pasos del asistente ceden.
    await waitFor(() => expect(screen.getByRole("button", { name: /Abrir chat/ })).toBeTruthy());
    expect(screen.getByRole("region", { name: "En marcha" })).toBeTruthy();
    // Motor con la versión de la instalación que usa el perfil (T1.8).
    await waitFor(() => expect(screen.getByText("Basalt 0.7.2")).toBeTruthy());
    expect(screen.getByText("qwen")).toBeTruthy();
    expectNoJargon();
    expect(screen.queryByText("Configurar y arrancar")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Abrir chat/ }));
    expect(navigate).toHaveBeenCalledWith("playground");

    // «Detener»: ya no hay nada en marcha, y el Chat ofrecerá el perfil creado (el
    // asistente no vuelve a salir ni crea otro).
    fireEvent.click(screen.getByRole("button", { name: /Detener/ }));
    await waitFor(() => expect(calls("supervisor_stop")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByRole("region", { name: "En marcha" })).toBeNull());
    expect(readLastLaunch()).toEqual({ engine: "basalt", profileId: "perfil-guiado" });
    expect(screen.queryByText("Configurar y arrancar")).toBeNull();
    expect(calls("supervisor_start")).toHaveLength(1);
    expect(calls("guided_setup_confirm")).toHaveLength(1);
  });

  it("con un perfil equivalente ya guardado, «Crear y arrancar» lo reutiliza y no crea otro (ajuste 11)", async () => {
    // Mismos valores que la propuesta, con otro id y otro nombre.
    storedProfiles = [storedFixture("perfil-ya-guardado", "Basalt 0.7.2 · qwen")];
    mountWizard();
    await advanceToStep3WithoutLaunchButton();
    // Se parte de la guardada; también si se pide la propuesta, que es igual.
    const setup = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Con qué configuración" });
    expect(setup.value).toBe("perfil-ya-guardado");
    fireEvent.change(setup, { target: { value: "" } });
    fireEvent.click(await screen.findByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("supervisor_start")).toHaveLength(1));
    expect(calls("supervisor_start")[0]).toEqual({ profileId: "perfil-ya-guardado" });
    expect(calls("guided_setup_confirm")).toHaveLength(0);
  });

  it("cede el paso cuando hay otra ejecución gestionada en marcha", async () => {
    currentStatus = supervisorStatus({
      state: "ready",
      active: true,
      generation: 1,
      profileId: "otro-perfil",
      pid: 1,
    });
    mountWizard();
    // Hasta la primera lectura del supervisor el asistente no sabe si hay
    // ejecución; con la ejecución ajena confirmada, los pasos ceden al
    // supervisor y a la ficha del motor gestionado.
    await waitFor(() => expect(screen.queryByText("Configurar y arrancar")).toBeNull());
  });

  it("el fallo de arranque muestra el diagnóstico llano con Reintentar y Detener", async () => {
    startBehavior = { ok: false, message: "No se pudo crear el proceso." };
    mountWizard();
    await advanceToStep3();

    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    // El rechazo se declara y se consulta el diagnóstico existente.
    await waitFor(() => expect(screen.getByText(/el arranque falló/i)).toBeTruthy());
    await waitFor(() => expect(calls("managed_run_diagnostics").length).toBeGreaterThanOrEqual(1));
    // Modo sencillo: frase llana del diagnóstico (título del hallazgo).
    expect(screen.getByText(/El puerto ya está ocupado/)).toBeTruthy();
    // El mensaje real del rechazo se conserva (jamás se simula).
    expect(screen.getByText(/No se pudo crear el proceso/)).toBeTruthy();
    // «Detener» siempre disponible; «Reintentar» vuelve a lanzar.
    expect(screen.getByRole("button", { name: /Detener/ })).toBeTruthy();
    startBehavior = { ok: true };
    fireEvent.click(screen.getByRole("button", { name: /Reintentar/ }));
    await waitFor(() => expect(calls("supervisor_start")).toHaveLength(2));
    // El relanzamiento NO crea un segundo perfil (el ya creado se reutiliza).
    expect(calls("guided_setup_confirm")).toHaveLength(1);
    await waitFor(() => expect(screen.getByRole("button", { name: /Abrir chat/ })).toBeTruthy());
  });

  it("en avanzado el fallo muestra el detalle técnico del diagnóstico", async () => {
    startBehavior = { ok: false, message: "fallo de prueba" };
    mountWizard("advanced");
    await advanceToStep3();

    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(screen.getByText(/el arranque falló/i)).toBeTruthy());
    // El detalle completo está disponible (código del hallazgo + evidencia).
    const detail = screen.getByText("Detalle técnico del diagnóstico");
    fireEvent.click(detail);
    expect(screen.getByText(/PORT_IN_USE/)).toBeTruthy();
    expect(screen.getByText(/secuencias 12/)).toBeTruthy();
  });

  it("un rechazo de CREACIÓN no lanza el motor y se declara tal cual", async () => {
    confirmBehavior = { ok: false, message: "El perfil no es válido." };
    mountWizard();
    await advanceToStep3();

    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() =>
      expect(screen.getByText(/No se pudo crear el perfil: El perfil no es válido/)).toBeTruthy(),
    );
    // No hay ejecución que diagnosticar: el motor no se lanza.
    expect(calls("supervisor_start")).toHaveLength(0);
    expect(calls("managed_run_diagnostics")).toHaveLength(0);
  });

  it("el modo avanzado explica cada valor con certeza y evidencia, y lo hace editable", async () => {
    mountWizard("advanced");
    await advanceToStep3();

    // Cada valor propuesto: explicación + certeza + fuente.
    expect(screen.getByText("Documentado por el motor")).toBeTruthy();
    expect(screen.getByText("Estimación")).toBeTruthy();
    // Dos valores comparten la certeza «prudente» (nombre y puerto).
    expect(
      screen.getAllByText("Valor por defecto prudente").length,
    ).toBeGreaterThanOrEqual(2);
    expect(screen.getByText(/docs\/configuration\/index\.md/)).toBeTruthy();
    // La declaración de la estimación (lo que no se pudo calcular).
    expect(screen.getAllByText(/los pesos se aproximan al tamaño del archivo del modelo \(20 GB\)/)[0]).toBeTruthy();

    // El puerto es editable: cambiarlo viaja en el perfil de la confirmación.
    fireEvent.change(screen.getByLabelText("Puerto"), { target: { value: "9090" } });
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("guided_setup_confirm")).toHaveLength(1));
    const sentProfile = calls("guided_setup_confirm")[0]?.profile as Record<string, unknown>;
    expect(sentProfile.port).toBe(9090);
  });

  it("en avanzado con familia reconocida el reparto de memoria se muestra por niveles (estimación) y el ple-io es editable", async () => {
    suggestBehavior = { recognized: true, doesNotFit: false };
    mountWizard("advanced");
    await advanceToStep3();

    // El plan de memoria existe: veredicto llano + etiqueta de estimación.
    expect(screen.getByText("Reparto de memoria")).toBeTruthy();
    expect(screen.getByText("Tarjetas + memoria + lectura del disco")).toBeTruthy();
    expect(
      screen.getByText(
        "El modelo se repartirá entre tus 2 tarjetas gráficas y unos 0,8 GB de memoria; algunos datos se leerán del disco rápido.",
      ),
    ).toBeTruthy();
    // La tabla por niveles: VRAM / RAM / SSD con su cifra estimada.
    expect(screen.getByText("Tarjetas gráficas (VRAM)")).toBeTruthy();
    expect(screen.getByText("Memoria del equipo (RAM)")).toBeTruthy();
    expect(screen.getByText("Disco del modelo (SSD)")).toBeTruthy();
    // 32.996.578.880 B ≈ 31 GB (estimación, nunca medida).
    expect(screen.getByText("31 GB")).toBeTruthy();
    // Las entradas de familia y ple-io se explican con certeza y evidencia.
    expect(screen.getByText("Familia del modelo")).toBeTruthy();
    expect(
      screen.getAllByText("Lectura de la tabla de n-gramas").length,
    ).toBeGreaterThanOrEqual(1);

    // El ple-io es editable: cambiarlo a «ram» viaja en la confirmación.
    fireEvent.change(screen.getByLabelText("Lectura de la tabla de n-gramas"), {
      target: { value: "ram" },
    });
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("guided_setup_confirm")).toHaveLength(1));
    const sentProfile = calls("guided_setup_confirm")[0]?.profile as Record<string, unknown>;
    expect(sentProfile.pleIo).toBe("ram");
    expect(sentProfile.kv).toBe("int8");
    expect(sentProfile.maxContext).toBe(1048576);
  });

  it("en sencillo con familia reconocida la frase llana del reparto se muestra sin jerga", async () => {
    suggestBehavior = { recognized: true, doesNotFit: false };
    mountWizard();
    await advanceToStep3();

    // Modo sencillo: la frase llana del veredicto (sin tabla ni jerga).
    expect(
      screen.getByText(
        "El modelo se repartirá entre tus 2 tarjetas gráficas y unos 0,8 GB de memoria; algunos datos se leerán del disco rápido.",
      ),
    ).toBeTruthy();
    expect(screen.queryByText("Reparto de memoria")).toBeNull();
    expect(screen.queryByText(/Documentado por el motor/)).toBeNull();
  });

  it("con veredicto «claramente no cabe» el modo sencillo NO ofrece «Crear y arrancar»", async () => {
    suggestBehavior = { recognized: false, doesNotFit: true };
    mountWizard();
    await advanceToStep3WithoutLaunchButton();

    // El veredicto llano se muestra y el asistente SE NIEGA a lanzar.
    expect(
      screen.getByText(/Claramente no cabe: ni el núcleo del modelo/),
    ).toBeTruthy();
    expect(
      screen.getByText(/Este modelo claramente no cabe en este equipo: no te lo ofrecemos/),
    ).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Crear y arrancar/ })).toBeNull();
    // La navegación hacia atrás sigue disponible (el veredicto puede cambiar).
    expect(screen.getByRole("button", { name: "Atrás" })).toBeTruthy();
    // No se crea ni se lanza nada.
    expect(calls("guided_setup_confirm")).toHaveLength(0);
    expect(calls("supervisor_start")).toHaveLength(0);
  });

  it("en avanzado «claramente no cabe» exige confirmación explícita antes de intentar", async () => {
    suggestBehavior = { recognized: false, doesNotFit: true };
    mountWizard("advanced");
    await advanceToStep3();

    // El botón existe pero está DESACTIVADO hasta la confirmación explícita.
    expect(
      (screen.getByRole("button", { name: /Crear y arrancar/ }) as HTMLButtonElement).disabled,
    ).toBe(true);
    // La casilla de confirmación explícita se declara con su consecuencia.
    const checkbox = screen.getByLabelText(/Entiendo que este modelo claramente no cabe/);

    // Sin confirmar, no se crea ni se lanza.
    expect(calls("guided_setup_confirm")).toHaveLength(0);

    // Con la confirmación explícita, «Crear y arrancar» se habilita y funciona.
    fireEvent.click(checkbox);
    await waitFor(() =>
      expect(
        (screen.getByRole("button", { name: /Crear y arrancar/ }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("guided_setup_confirm")).toHaveLength(1));
    await waitFor(() => expect(calls("supervisor_start")).toHaveLength(1));
  });

  it("los avisos parciales del descubrimiento de modelos se declaran", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return currentStatus;
      if (command === "engine_installations_scan") return installationsReport();
      if (command === "guided_models_scan") {
        return modelsReport([
          {
            source: "userDirectory",
            path: "C:\\protegida",
            code: "scopeBlocked",
            message: ui("guided.scan.folderOutOfScope", {
              path: "C:\\protegida",
              reason: ui("scope.reason.network"),
            }),
          },
        ]);
      }
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    mountWizard();
    await waitFor(() => expect(screen.getByLabelText(BASALT_OPTION)).toBeTruthy());
    fireEvent.click(screen.getByLabelText(BASALT_OPTION));
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    // El aviso no descarta lo encontrado: se declara y el modelo aparece.
    await waitFor(() =>
      expect(
        screen.getByText(/queda fuera del ámbito autorizado/),
      ).toBeTruthy(),
    );
    expect(screen.getByText(/qwen\.basalt/)).toBeTruthy();
  });
});

/* ─────────── T1.8: paso 1 sin rutas ni jerga en Sencillo ─────────── */

describe("GuidedSetup — paso 1 en Sencillo y en Avanzado (T1.8)", () => {
  const DETECTED = "C:\\Herramientas\\basalt\\bin\\basalt.exe";

  beforeEach(() => {
    extraInstallations = [
      {
        id: "inst-detectada",
        engineId: "basalt",
        exePath: DETECTED,
        version: "0.6.9",
        versionBasis: "inferred",
        platform: "windows",
        verification: "exeExists",
        compatibility: "unknown",
        source: "systemPath",
      },
    ];
  });

  it("Sencillo ofrece solo «Basalt 0.7.2» (de la app), sin rutas, «candidata» ni procedencia, y la elige sola", async () => {
    mountWizard("simple");
    await waitFor(() => expect(screen.getByLabelText(/^Basalt 0\.7\.2$/)).toBeTruthy());
    const step = screen.getByText("Elige el motor").closest("fieldset") as HTMLElement;
    expect(step.textContent).not.toMatch(/ficticio|Herramientas|\.exe|candidata|perfil guardado|instalación de la app|PATH/);
    expect(screen.queryByText(/0\.6\.9/)).toBeNull();
    expect(screen.queryByRole("button", { name: /Elegir ejecutable/ })).toBeNull();
    // Única opción ofrecida: elegida sola (efecto tras pintar la lista).
    await waitFor(() =>
      expect(
        (screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
    expect((screen.getByLabelText(/^Basalt 0\.7\.2$/) as HTMLInputElement).checked).toBe(true);
  });

  it("Avanzado ofrece también las detectadas fuera de la app, con ruta, versión candidata y procedencia", async () => {
    mountWizard("advanced");
    await waitFor(() => expect(screen.getByText("Instalaciones detectadas (solo lectura)")).toBeTruthy());
    expect(screen.getByLabelText(/Basalt · versión 0\.7\.2 · C:\\ficticio/)).toBeTruthy();
    expect(screen.getByLabelText(/versión 0\.6\.9 \(candidata\) · C:\\Herramientas/)).toBeTruthy();
    expect(screen.getByText(/PATH del sistema/)).toBeTruthy();
    // Con dos opciones nadie elige por el usuario.
    expect(
      (screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });
});

/* ════════ T3b · 4b-2: la propuesta de Basalt en inglés (JSON real de Rust) ════════ */

describe("el asistente de Basalt en inglés (T3b, 4b-2)", () => {
  async function openProposal(
    userMode: "simple" | "advanced",
    suggestion: unknown,
    warnings: unknown[] = [],
  ): Promise<void> {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language: "en" }),
    );
    const scripted = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "guided_setup_suggest") return suggestion;
      if (command === "guided_models_scan") return modelsReport(warnings);
      return scripted(command);
    });
    renderEngineHomeI18n(vi.fn());
    const option = /^Basalt 0\.7\.2$|Basalt · version 0\.7\.2/;
    await waitFor(() => expect(screen.getByLabelText(option)).toBeTruthy());
    fireEvent.click(screen.getByLabelText(option));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(screen.getByLabelText(/qwen\.basalt/)).toBeTruthy());
    if (warnings.length > 0) {
      expect(
        screen.getByText(/The folder “C:\\protegida” is outside the authorised scope: it is a network resource\./),
      ).toBeTruthy();
    }
    fireEvent.click(screen.getByLabelText(/qwen\.basalt/));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(screen.getByRole("button", { name: /Create and start/ })).toBeTruthy());
  }

  const CODES = /\b(guided|strata|scope)\.\w+\.\w/;

  it("Sencillo: resumen llano en inglés, sin nada de español", async () => {
    await openProposal("simple", suggestionGolden, [
      {
        code: "scopeBlocked",
        message: ui("guided.scan.folderOutOfScope", { path: "C:\\protegida", reason: ui("scope.reason.network") }),
        path: "C:\\protegida",
      },
    ]);
    expect(
      screen.getByText("The model will go in your 2 graphics cards; some data will be read from the fast disk."),
    ).toBeTruthy();
    expect(screen.getByText(/conversations of up to 1,048,576 tokens/)).toBeTruthy();
    const body = document.body.textContent ?? "";
    expect(spanishBits(body)).toEqual([]);
    expect(body).not.toMatch(CODES);
  });

  it.each([
    ["con familia reconocida", suggestionGolden],
    ["sin familia reconocida", suggestionUnrecognizedGolden],
  ])("Avanzado %s: solo las citas siguen en español", async (_, suggestion) => {
    await openProposal("advanced", suggestion);
    expect(screen.getAllByText("Simultaneous requests").length).toBeGreaterThan(0);
    expect(screen.getAllByText(/the weights are taken as roughly the size of the model file/).length).toBeGreaterThan(0);
    expect(spanishBits(frontText(citations(suggestion)))).toEqual([]);
    expect(document.body.textContent).not.toMatch(CODES);
  });
});


/* ════════ Regresión T3b (app real): de Rust a la pantalla, en inglés ════════ */

/**
 * Lo que vio el usuario con Rust a medio cambiar: «El backend devolvió una
 * sugerencia con forma inesperada. (code: internalError)» en el paso 3, y
 * tampoco podía seguir tras elegir un `.basalt` ya descargado (el paso 3
 * pide la misma sugerencia). Aquí el descubrimiento y la sugerencia son la
 * salida REAL de Rust (`guided_models_scan`, `guided_setup_suggest_excluded_gpus`,
 * con tarjetas excluidas), en inglés, por los dos caminos del paso 2.
 */
describe("Basalt de extremo a extremo con la salida real de Rust (regresión T3b)", () => {
  const MODEL = "C:\\ficticio\\modelos\\Qwen4-35B-A3B-NVFP4\\Qwen4-35B-A3B-NVFP4.basalt";
  // Nombres de los golden (datos ficticios, no textos de la interfaz).
  const DATA = ["pequeño.basalt", "Tarjeta ficticia de otro fabricante"];

  async function openStep2(suggestion: unknown): Promise<void> {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ theme: "dark", userMode: "advanced", sidebarCollapsed: false, language: "en" }),
    );
    const scripted = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "guided_models_scan") return modelsScanGolden;
      if (command === "guided_setup_suggest") return suggestion;
      return scripted(command);
    });
    renderEngineHomeI18n(vi.fn());
    const option = /^Basalt 0\.7\.2$|Basalt · version 0\.7\.2/;
    await waitFor(() => expect(screen.getByLabelText(option)).toBeTruthy());
    fireEvent.click(screen.getByLabelText(option));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(screen.getByLabelText(/Qwen4-35B-A3B-NVFP4\.basalt/)).toBeTruthy());
  }

  async function toStep3(): Promise<void> {
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(screen.getByRole("button", { name: /Create and start/ })).toBeTruthy());
  }

  function expectEnglishProposal(): void {
    // Las tres tarjetas excluidas, cada una con su motivo en inglés.
    expect(screen.getByText(/Card 1 \(Tarjeta ficticia de otro fabricante\): it is not an NVIDIA GPU/)).toBeTruthy();
    expect(screen.getByText(/Card 2 \(NVIDIA GeForce RTX 3060\):/)).toBeTruthy();
    expect(screen.getByText(/Card 3 \(NVIDIA GeForce RTX 5060 Ti\):/)).toBeTruthy();
    const body = document.body.textContent ?? "";
    expect(body).not.toMatch(/unexpected shape|forma inesperada|internalError/);
    expect(spanishBits(frontText(DATA, citations(suggestionExcludedGolden), modelsScanGolden))).toEqual([]);
  }

  it("con el modelo descubierto: aviso del descubrimiento y propuesta en inglés", async () => {
    await openStep2(suggestionExcludedGolden);
    expect(screen.getByText(/is outside the authorised scope/)).toBeTruthy();
    fireEvent.click(screen.getByLabelText(/Qwen4-35B-A3B-NVFP4\.basalt/));
    await toStep3();
    expectEnglishProposal();
  });

  it("con un .basalt ya descargado elegido en el diálogo: la misma propuesta", async () => {
    dialogOpenMock.mockResolvedValueOnce(MODEL);
    await openStep2(suggestionExcludedGolden);
    fireEvent.click(screen.getByRole("button", { name: "Choose model file…" }));
    await waitFor(() => expect(dialogOpenMock).toHaveBeenCalledTimes(1));
    await toStep3();
    const suggested = calls("guided_setup_suggest");
    expect(suggested[suggested.length - 1]).toMatchObject({ modelPath: MODEL });
    expectEnglishProposal();
  });

  it("una sugerencia con forma inesperada se declara en inglés (antes, en español)", async () => {
    await openStep2({ ...suggestionExcludedGolden, entries: "no es una lista" });
    fireEvent.click(screen.getByLabelText(/Qwen4-35B-A3B-NVFP4\.basalt/));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() =>
      expect(
        screen.getByText(
          "The backend returned a suggestion with an unexpected shape. (code: internalError)",
        ),
      ).toBeTruthy(),
    );
    expect(document.body.textContent).not.toMatch(/forma inesperada/);
  });
});
