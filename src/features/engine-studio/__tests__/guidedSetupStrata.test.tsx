/**
 * Pruebas del asistente «Configurar y arrancar» con Strata (T1.7B-3).
 *
 * Ningún motor real se consulta, se lanza ni se detiene: el puente IPC está
 * guionizado (invoke + Channel doblados). Se comprueban las promesas del
 * asistente con Strata:
 * - Paso 1: instalaciones de Basalt Y de Strata (la nota «disponible
 *   próximamente» se retiró); si solo hay una instalación, se elige sola.
 * - Paso 2: modelos ya presentes + catálogo documentado con encaje y
 *   tamaño de descarga (los que caben primero ordenados por tamaño; los que
 *   no caben, plegados); sin espacio la descarga NO se ofrece.
 * - Descarga: confirmación explícita (tamaño + carpeta destino), progreso
 *   REAL en bytes, cancelación y —al terminar— el modelo queda elegido.
 * - Paso 3: propuesta solo con lo documentado; «Crear y arrancar» crea un
 *   perfil de Strata NUEVO (nunca sobrescribe) y lo arranca; fase «en
 *   marcha» con «Detener» y «Abrir chat»; fallo con frase llana.
 * - Basalt NO cambia (sus pruebas viven en `guidedSetup.test.tsx`).
 *
 * T1.8: la fase «en marcha» del asistente pasó a «Tu motor» (cabecera de
 * Engine Studio). Las pruebas montan la cabecera real (`EngineHome`: «Tu
 * motor» + asistente); «Tu motor» consulta además los perfiles y el estado
 * del motor gestionado (guionizados abajo).
 */
import {
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un backend guionizado. El
// progreso de la descarga viaja por un `Channel` de Tauri —también doblado
// (el guion emite los eventos de progreso a demanda).
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class {
    constructor(readonly onMessage: (message: unknown) => void) {}
    toJSON() {
      return "__CHANNEL__:prueba";
    }
  },
}));

import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import type { SupervisorStatusDto } from "../../../lib/supervisor";
import type {
  StrataCardPlanDto,
  StrataDownloadPhaseDto,
  StrataDownloadProgressDto,
} from "../../../lib/strataModels";
import strataCatalogGolden from "../../../lib/__tests__/fixtures/strata_model_catalog.golden.json";
import strataScanRealGolden from "../../../lib/__tests__/fixtures/strata_models_scan_real.golden.json";
import { citations, frontText, spanishBits, ui } from "../../../i18n/__tests__/englishKit";
import { readLastLaunch } from "../../../lib/lastLaunch";
import { managedStatusFor, renderEngineHome, renderEngineHomeI18n } from "./engineHomeKit";

beforeAll(() => {
  // Detección de runtime de escritorio: sin esto el asistente se comporta
  // como «navegador» (no hay backend que consultar).
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/* ─────────────────── Backend IPC falso guionizado ─────────────────── */

/** Opciones del paso 1 (T1.8: en Sencillo, solo «motor versión»; en
 *  Avanzado, versión + ruta + procedencia). */
const BASALT_OPTION = /^Basalt 0\.7\.2$|Basalt · versión 0\.7\.2/;
const STRATA_OPTION = /^Strata 0\.2\.29$|Strata · versión 0\.2\.29/;

const BASALT_EXE = "C:\\ficticio\\engines\\basalt\\0.7.2\\bin\\basalt.exe";
const STRATA_EXE = "C:\\ficticio\\engines\\strata\\0.2.29\\bin\\strata.cmd";
const STRATA_ROOT = "C:\\ficticio\\engines\\strata\\0.2.29";
const STRATA_INSTALL_ID = "app-strata-0123456789abcdef";
const STRATA_PROFILE_ID = "perfil-strata-guiado";
/** Perfiles de Strata del almacén (los crea `strata_profiles_create`). */
let storedStrataProfiles: unknown[] = [];
const DOWNLOADED_RUN_CONFIG =
  "C:\\ficticio\\Strata\\install\\strata-hy4-flash-sq-10.json";

/** Estado del supervisor que devuelve `supervisor_status` (mutable). */
let currentStatus: SupervisorStatusDto;
/** Comportamiento guionizado de `strata_service_start`. */
let startBehavior: { ok: boolean; message?: string };
/** Comportamiento guionizado de `strata_profiles_create`. */
let createBehavior: { ok: boolean; message?: string };
/** Descarga en curso: el guion emite progreso y resuelve/rechaza a demanda. */
let downloadScript: {
  behavior: { ok: boolean; code?: string; message?: string; runConfig?: string | null };
  channel: { onMessage: (message: unknown) => void } | null;
  resolve: ((value: unknown) => void) | null;
  reject: ((reason: unknown) => void) | null;
} | null;

function stoppedStatus(): SupervisorStatusDto {
  return supervisorStatus({
    state: "stopped",
    active: false,
    profileId: null,
    pid: null,
    generation: 0,
  });
}

function installationsReport(withStrata = true) {
  const installations = [
    {
      id: "inst-basalt",
      engineId: "basalt",
      exePath: BASALT_EXE,
      version: "0.7.2",
      versionBasis: "known",
      platform: "windows",
      verification: "exeExists",
      compatibility: "unknown",
      source: "appInstallation",
    },
  ];
  if (withStrata) {
    installations.push({
      id: STRATA_INSTALL_ID,
      engineId: "strata",
      exePath: STRATA_EXE,
      version: "0.2.29",
      versionBasis: "known",
      platform: "windows",
      verification: "exeExists",
      compatibility: "supported",
      source: "appInstallation",
    });
  }
  return {
    installations,
    warnings: [],
    scannedAtMs: 1_700_000_000_000,
    truncated: false,
  };
}

/** Plan de tarjetas ficticio por defecto (CORRECCIÓN 2 T1.7B): una tarjeta
 *  principal (índice 1, la que recomienda Strata para tarjetas idénticas). */
const DEFAULT_CARD_PLAN: StrataCardPlanDto = {
  mode: "single",
  gpuIndex: 1,
  gpuName: "RTX ficticia",
  gpuVramGb: 16,
  requirementGb: 12,
  reason: ui("strata.cards.primary", {
    requirementGb: 12,
    card: ui("strata.card.named", { name: "RTX ficticia", number: 2 }),
    vramGb: 16,
  }),
  certainty: "machineFact",
};

function strataRow(
  family: string,
  model: string,
  label: string,
  totalGb: number,
  fit: "fits" | "doesNotFit" | "unverified",
  space: "fits" | "doesNotFit" | "unverified" = "fits",
  cardPlan: StrataCardPlanDto = DEFAULT_CARD_PLAN,
  shared: unknown = null,
) {
  return {
    family,
    model,
    label,
    provider: "Proveedor ficticio",
    downloadGb: totalGb,
    extraDownloadGb: null,
    downloadTotalGb: totalGb,
    memoryCriterion: "ram:34",
    nvidiaOnly: false,
    note: ui("strata.note.qwenQ20"),
    source: ui("common.data.literal", { text: "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata)" }),
    cardPlan,
    fit: {
      fit,
      fitDetail:
        fit === "fits"
          ? ui("strata.fit.ramFits", { neededGb: 34, ramGb: 64 })
          : fit === "doesNotFit"
            ? ui("strata.fit.ramLacks", { neededGb: 136, ramGb: 64 })
            : ui("strata.fit.ramUnknown", { neededGb: 72 }),
      shared,
      space,
      spaceDetail:
        space === "doesNotFit"
          ? ui("strata.space.lacks", { totalGb, freeGb: 50 })
          : ui("strata.space.fits", { totalGb, freeGb: 500 }),
      downloadTotalGb: totalGb,
    },
  };
}

/** Catálogo ficticio: dos que caben (orden por tamaño), uno sin verificar,
 *  uno que no cabe, uno SIN ESPACIO (la descarga no se ofrece) y el que
 *  identifica al modelo ya presente del escaneo. */
function strataCatalogReport() {
  return {
    schemaVersion: 1,
    rows: [
      strataRow("qwen", "Q2_0", "Qwen3.8-Flash-Next Q2_0", 71.6, "fits"),
      strataRow("hy4-flash", "SQ-10", "Tencent Hy4-Flash SQ-10", 10.5, "fits"),
      strataRow("unsloth", "UD-IQ4_XS", "Qwen3.8-Flash-Next (Unsloth) UD-IQ4_XS", 94, "unverified", "unverified"),
      strataRow("unsloth", "Q8_0", "Qwen3.8-Flash-Next (Unsloth) Q8_0", 188, "doesNotFit"),
      strataRow("gyro", "Gyro-M", "Qwen3.8-Flash-Next (Gyro) Gyro-M", 92, "fits", "doesNotFit"),
      strataRow("gyro", "Gyro-S", "Qwen3.8-Flash-Next (Gyro) Gyro-S", 58.5, "fits"),
    ],
    facts: {
      ramTotalBytes: 64 * 1024 * 1024 * 1024,
      vramTotalBytes: 16 * 1024 * 1024 * 1024,
      unifiedTotalBytes: null,
      unifiedAvailable: false,
      nvidiaGpus: true,
      nvidiaDetectionConclusive: true,
      diskFreeBytes: 500 * 1024 * 1024 * 1024,
    },
    catalogAtMs: 1_700_000_000_000,
  };
}

function strataScanReport(extraRunConfigs: unknown[] = []) {
  return {
    schemaVersion: 1,
    places: [
      { path: "C:\\ficticio\\Strata\\install", source: "app", configCount: 1 },
    ],
    runConfigs: [
      {
        tag: "gyro-s",
        path: "C:\\ficticio\\Strata\\install\\strata-gyro-s.json",
        placeSource: "app",
        modelName: "Gyro-S",
        arch: "qwen35",
        port: 8090,
        gpu: null,
      },
      ...extraRunConfigs,
    ],
    mainInstall: {
      path: "C:\\ficticio\\Strata\\install",
      source: "app",
      configCount: 1,
    },
    dataFolder: { path: "C:\\ficticio\\Strata-data", source: "default" },
    warnings: [],
    scannedAtMs: 1_700_000_000_000,
  };
}

function downloadStatusIdle() {
  return {
    inProgress: false,
    installationId: null,
    family: null,
    model: null,
    startedAtMs: null,
    progress: null,
  };
}

function strataProfileEnvelope(id: string, name: string) {
  return {
    schemaVersion: 1,
    createdAtMs: 1_700_000_000_000,
    updatedAtMs: 1_700_000_000_000,
    profile: {
      id,
      name,
      installRoot: STRATA_ROOT,
      runConfig: DOWNLOADED_RUN_CONFIG,
      family: "hy4-flash",
      model: "SQ-10",
      contextTokens: 32768,
      port: 8080,
    },
  };
}

function strataServiceFailure() {
  return {
    state: "error",
    generation: 2,
    engine: "strata",
    profileId: STRATA_PROFILE_ID,
    pid: null,
    exitCode: 6,
    uptimeMs: null,
    lastError: ui("common.data.literal", { text: "El servicio terminó con error." }),
    lifecycle: null,
    failure: {
      phase: "startup",
      exitCode: 6,
      phrase: ui("common.data.literal", { text: "Strata no pudo arrancar el modelo. Revisa que la instalación siga completa." }),
    },
    // T1.8: clave obligatoria del contrato (subestado del arranque).
    startingDetail: null,
  };
}

function diagnosticsFixture() {
  return {
    generation: 2,
    findings: [],
    recordsAnalyzed: 0,
    recordsInBuffer: 0,
    snapshotCapped: false,
    bufferDiscontinuity: false,
    droppedRecords: 0,
    clearedRecords: 0,
    truncatedRecords: 0,
  };
}

/** Implementación guionizada actual (referencia captura: las pruebas que
 *  re-mockean delegan en ella; `getImplementation` no existe en este
 *  vitest). */
let scriptedImplementation:
  | ((command: string, args?: Record<string, unknown>) => Promise<unknown>)
  | null = null;

function installScript(): void {
  scriptedImplementation = async (
    command: string,
    args?: Record<string, unknown>,
  ): Promise<unknown> => {
    switch (command) {
      case "supervisor_status":
        return currentStatus;
      case "engine_installations_scan":
        return installationsReport();
      case "strata_models_scan":
        return strataScanReport();
      case "strata_model_catalog":
        return strataCatalogReport();
      case "strata_model_download_status":
        return downloadStatusIdle();
      case "strata_model_download": {
        const channel = args?.onProgress as { onMessage: (message: unknown) => void } | undefined;
        downloadScript = {
          behavior: {
            ok: true,
            runConfig: DOWNLOADED_RUN_CONFIG,
          },
          channel: channel ?? null,
          resolve: null,
          reject: null,
        };
        return new Promise((resolve, reject) => {
          if (downloadScript !== null) {
            downloadScript.resolve = resolve as (value: unknown) => void;
            downloadScript.reject = reject;
          }
        });
      }
      case "strata_model_download_cancel":
        return true;
      case "strata_model_cards":
        // Reescritura de tarjetas (CORRECCIÓN 2 T1.7B): mismo informe que
        // una descarga (la lógica propia de Strata conserva lo que existe).
        return {
          installationId: STRATA_INSTALL_ID,
          family: typeof args?.family === "string" ? args.family : "gyro",
          model: typeof args?.model === "string" ? args.model : "Gyro-S",
          contextTokens:
            typeof args?.contextTokens === "number" ? args.contextTokens : 32768,
          runConfig: "C:\\ficticio\\Strata\\install\\strata-gyro-s.json",
          finishedAtMs: 1_700_000_000_000,
        };
      case "strata_profiles_create": {
        if (!createBehavior.ok) {
          // T3b 4b-3 (D6 A): el mensaje del rechazo es un texto con código.
          throw { code: "invalidProfile", message: ui("common.data.literal", { text: createBehavior.message ?? "fallo" }), issues: [] };
        }
        const profile = args?.profile as Record<string, unknown>;
        const envelope = strataProfileEnvelope(
          STRATA_PROFILE_ID,
          typeof profile.name === "string" ? profile.name : "Strata ficticio",
        );
        storedStrataProfiles = [envelope];
        return envelope;
      }
      case "strata_service_start": {
        if (!startBehavior.ok) {
          throw {
            code: "portOccupied",
            message: ui("common.data.literal", { text: startBehavior.message ?? "El puerto ya está en uso." }),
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
          profileId: STRATA_PROFILE_ID,
          pid: 888,
        });
        return currentStatus;
      }
      case "supervisor_stop":
        currentStatus = stoppedStatus();
        return currentStatus;
      case "strata_service_status":
        return strataServiceFailure();
      case "managed_run_diagnostics":
        return diagnosticsFixture();
      // T1.8 — «Tu motor»: perfiles de los dos almacenes y estado del motor
      // gestionado (coherente con el supervisor guionizado).
      case "profiles_list":
        return [];
      case "strata_profiles_list":
        return storedStrataProfiles;
      case "managed_service_status":
        return managedStatusFor(currentStatus, "strata");
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  };
  invokeMock.mockImplementation(scriptedImplementation);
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

/** Elige el motor Strata en el paso 1 (hay Basalt Y Strata: no hay
 *  elección automática) y avanza al paso 2. */
async function chooseStrataEngine(): Promise<void> {
  await waitFor(() => expect(screen.getByLabelText(STRATA_OPTION)).toBeTruthy());
  fireEvent.click(screen.getByLabelText(STRATA_OPTION));
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
}

/** T1.8 — Auditoría de jerga: nada de esto en lo que pinta Sencillo. */
const SIMPLE_JARGON = /\bKV\b|puerto|venv|\bserve\b|run config|jsonl|\bfeed\b|supervisor/i;
function expectNoJargon(): void {
  expect(document.body.textContent ?? "").not.toMatch(SIMPLE_JARGON);
}

/** Espera la carga del paso 2 de Strata y abre la lista para descargar. */
async function waitForStrataStep2(): Promise<void> {
  fireEvent.click(await screen.findByRole("button", { name: "Descargar otro modelo…" }));
  await screen.findByRole("group", { name: "Modelos para descargar que caben en este equipo" });
  await waitFor(() => expect(screen.queryByText("Preparando el catálogo…")).toBeNull());
}

/** Abre la confirmación de descarga de una fila del catálogo y la confirma. */
function confirmDownload(rowLabel: string): void {
  const row = screen.getByText(rowLabel).closest(".law-guided__catalog-row");
  expect(row).not.toBeNull();
  fireEvent.click(within(row as HTMLElement).getByRole("button", { name: /Descargar…/ }));
  // Confirmación EXPLÍCITA: tamaño + carpeta destino antes de lanzar.
  const dialog = screen.getByRole("group", { name: "Confirmación de descarga" });
  fireEvent.click(within(dialog).getByRole("button", { name: "Descargar" }));
}

/** Emite un evento de progreso por el canal de la descarga en curso
 *  (CORRECCIÓN 3 T1.7B: la instantánea completa del medidor del backend —
 *  estado, procedencia y medición del sistema—; los campos que la prueba
 *  no fija llevan sus valores por defecto declarados). */
function emitDownloadProgress(
  doneBytes: number,
  totalBytes: number,
  phase: StrataDownloadPhaseDto = "downloading",
  observedAtMs: number = Date.now(),
  overrides: Partial<StrataDownloadProgressDto> = {},
): void {
  expect(downloadScript).not.toBeNull();
  expect(downloadScript!.channel).not.toBeNull();
  const progress: StrataDownloadProgressDto = {
    phase,
    state: phase === "verifying" ? "verifying" : "active",
    label: "Archivo del modelo",
    doneBytes,
    totalBytes,
    doneSource: "strataEvent",
    observedAtMs,
    lastEventDoneBytes: doneBytes,
    lastEventAtMs: observedAtMs,
    measuredWriteBytes: doneBytes,
    measuredReadBytes: 0,
    measuredAtMs: observedAtMs,
    writeSpeedBytesPerSec: 0,
    readSpeedBytesPerSec: 0,
    lastActivityMs: observedAtMs,
    ...overrides,
  };
  downloadScript!.channel!.onMessage(progress);
}

/** Resuelve la descarga en curso con el informe guionizado. */
function settleDownload(): void {
  expect(downloadScript).not.toBeNull();
  expect(downloadScript!.resolve).not.toBeNull();
  downloadScript!.resolve!({
    installationId: STRATA_INSTALL_ID,
    family: "hy4-flash",
    model: "SQ-10",
    contextTokens: 32768,
    runConfig: downloadScript!.behavior.runConfig ?? DOWNLOADED_RUN_CONFIG,
    finishedAtMs: 1_700_000_000_000,
  });
}

/** Rechaza la descarga en curso con un rechazo guionizado. */
function rejectDownload(code: string, message: string): void {
  expect(downloadScript).not.toBeNull();
  expect(downloadScript!.reject).not.toBeNull();
  downloadScript!.reject!({ code, message });
}

beforeEach(() => {
  localStorage.clear();
  storedStrataProfiles = [];
  currentStatus = stoppedStatus();
  startBehavior = { ok: true };
  createBehavior = { ok: true };
  downloadScript = null;
  invokeMock.mockReset();
  installScript();
});

afterEach(() => {
  cleanup();
});

describe("GuidedSetup — Strata en el asistente (T1.7B-3)", () => {
  it("el paso 1 ofrece Basalt Y Strata (sin «disponible próximamente») y elige solo si hay una instalación", async () => {
    const navigate = mountWizard();

    // Las dos listas de instalaciones conviven en el paso 1.
    await waitFor(() => expect(screen.getByLabelText(BASALT_OPTION)).toBeTruthy());
    expect(screen.getByLabelText(STRATA_OPTION)).toBeTruthy();
    // La nota «disponible próximamente» de T1.7A se RETIRÓ.
    expect(screen.queryByText(/disponible próximamente/i)).toBeNull();
    // Con dos instalaciones nadie elige por el usuario: «Continuar» está
    // deshabilitado hasta elegir.
    expect(
      (screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled,
    ).toBe(true);

    // Elige Strata y avanza.
    fireEvent.click(screen.getByLabelText(STRATA_OPTION));
    expect(
      (screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled,
    ).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 2 de 3")).toBeTruthy());
    expect(navigate).not.toHaveBeenCalled();
  });

  it("si solo hay una instalación, se elige sola", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return currentStatus;
      if (command === "engine_installations_scan") return installationsReport(false);
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    mountWizard();
    await waitFor(() => expect(screen.getByLabelText(BASALT_OPTION)).toBeTruthy());
    // Única instalación (Basalt): elegida sola — «Continuar» habilitado sin
    // ningún clic (T1.8: la elección la hace un efecto tras pintar la lista
    // ofrecida, que en Sencillo filtra las instalaciones ajenas).
    await waitFor(() =>
      expect(
        (screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
  });

  it("el paso 2 muestra los que ya hay y, aparte, los que faltan y caben, por tamaño; en avanzado, también los que no caben, plegados", async () => {
    mountWizard("advanced");
    await chooseStrataEngine();
    await screen.findByRole("group", { name: "Modelos que ya tienes" });
    // La lista para descargar no se abre sola si ya hay alguno.
    expect(document.querySelector(".law-guided__catalog-row")).toBeNull();
    await waitForStrataStep2();

    // Modelos ya presentes (escaneo de solo lectura): el Gyro-S identificado
    // en el catálogo muestra su veredicto.
    const present = within(screen.getByRole("group", { name: "Modelos que ya tienes" }));
    const option = await present.findByLabelText(/^Qwen3\.8-Flash-Next \(Gyro\) Gyro-S/);
    expect(option.closest("label")!.textContent).toMatch(/58,5 GB \(según su autor\).*Cabe en tu equipo/);
    expect(present.getByText(/arquitectura qwen35/)).toBeTruthy();
    // El único que hay sale elegido, y no se ofrece para descargar otra vez.
    await waitFor(() => expect((option as HTMLInputElement).checked).toBe(true));
    const rows = Array.from(document.querySelectorAll(".law-guided__catalog-row .law-guided__entry-label"));
    expect(rows.map((row) => row.textContent)).not.toContain("Qwen3.8-Flash-Next (Gyro) Gyro-S");

    // Veredictos de encaje del catálogo (frases llanas exigidas).
    expect(screen.getByText("Sin verificar")).toBeTruthy();
    expect(screen.getByText("No cabe")).toBeTruthy();

    // Los que NO caben van PLEGADOS (details) y se declaran por conteo.
    const collapsed = screen.getByText(/Los que no caben en tu equipo \(1\)/);
    expect(collapsed.closest("details")).not.toBeNull();

    // Orden por tamaño dentro de los que caben: 10,5 → 71,6 → 92 GB.
    const sizes = screen
      .getAllByText(/^Descarga: .* GB$/)
      .map((element) => element.textContent);
    expect(sizes.slice(0, 3)).toEqual([
      "Descarga: 10,5 GB",
      "Descarga: 71,6 GB",
      "Descarga: 92,0 GB",
    ]);

    // En sencillo, los que no caben no estorban.
    cleanup();
    localStorage.clear();
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    expect(screen.queryByText(/Los que no caben/)).toBeNull();
    expect(screen.queryByText("No cabe")).toBeNull();
    expect(screen.queryByText(/arquitectura/)).toBeNull();
  });

  it("sin espacio la descarga NO se ofrece (se declara el motivo)", async () => {
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();

    // La fila Gyro-M (espacio doesNotFit) no ofrece descarga y dice por qué.
    const row = screen.getByText("Qwen3.8-Flash-Next (Gyro) Gyro-M").closest(
      ".law-guided__catalog-row",
    );
    expect(row).not.toBeNull();
    expect(
      within(row as HTMLElement).queryByRole("button", { name: /Descargar…/ }),
    ).toBeNull();
    expect(within(row as HTMLElement).getByText(/No se ofrece descarga/)).toBeTruthy();
    expect(
      within(row as HTMLElement).getByText(/el destino tiene solo ~50 GB libres: la descarga no cabe/),
    ).toBeTruthy();
    // Las demás filas sí la ofrecen.
    expect(screen.getAllByRole("button", { name: /Descargar…/ }).length).toBe(3);
  });

  it("flujo completo: descargar con confirmación → progreso real → elegido → propuesta → crear y arrancar → listo → abrir chat", async () => {
    const navigate = mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    expectNoJargon();

    // Confirmación EXPLÍCITA: primero se abre el diálogo (tamaño + carpeta
    // destino); NADA se descarga sin confirmar.
    const row = screen.getByText("Tencent Hy4-Flash SQ-10").closest(
      ".law-guided__catalog-row",
    );
    expect(row).not.toBeNull();
    fireEvent.click(within(row as HTMLElement).getByRole("button", { name: /Descargar…/ }));
    const dialog = screen.getByRole("group", { name: "Confirmación de descarga" });
    expect(within(dialog).getByText(/Tamaño de descarga: 10,5 GB/)).toBeTruthy();
    expectNoJargon();
    expect(within(dialog).getByText(/Carpeta destino:/)).toBeTruthy();
    // CORRECCIÓN 2 T1.7B: el plan de tarjetas se declara en la confirmación.
    expect(within(dialog).getByText(/Tarjetas:/)).toBeTruthy();
    expect(dialog.textContent).toContain("C:\\ficticio\\Strata-data");
    expect(calls("strata_model_download")).toHaveLength(0);

    // Confirmar: la descarga viaja con `confirmed: true` y el contexto
    // prudente documentado.
    fireEvent.click(within(dialog).getByRole("button", { name: "Descargar" }));
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    const downloadArgs = calls("strata_model_download")[0];
    expect(downloadArgs?.installationId).toBe(STRATA_INSTALL_ID);
    expect(downloadArgs?.family).toBe("hy4-flash");
    expect(downloadArgs?.model).toBe("SQ-10");
    expect(downloadArgs?.confirmed).toBe(true);
    expect(downloadArgs?.contextTokens).toBe(32768);
    // CORRECCIÓN 2 T1.7B: el plan propone UNA tarjeta (la principal que
    // recomienda Strata) → la descarga viaja con ese índice (el backend
    // añade el flag documentado `--gpu N`).
    expect(downloadArgs?.gpuIndex).toBe(1);

    // Progreso REAL en bytes (nunca porcentajes inventados).
    emitDownloadProgress(5_250_000_000, 10_500_000_000);
    await waitFor(() => expect(screen.getByText(/5,3 de 10,5 GB/)).toBeTruthy());

    // Al terminar, el modelo queda elegido con la ruta que informó el
    // instalador.
    settleDownload();
    await waitFor(() =>
      expect(screen.getByText(/La descarga ha terminado: el modelo queda elegido/)).toBeTruthy(),
    );
    expect(screen.getByText("Elegido")).toBeTruthy();

    // Continuar → propuesta del paso 3 (modo sencillo: frases llanas).
    const continueButton = screen.getByRole("button", { name: "Continuar" });
    expect((continueButton as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(continueButton);
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    expect(
      screen.getByText("El modelo «Tencent Hy4-Flash SQ-10» ya está en tu equipo."),
    ).toBeTruthy();
    expect(screen.getByText(/este equipo tiene 64 GB/)).toBeTruthy();
    expect(
      screen.getByText(/conversaciones de hasta 32\.768 tokens/),
    ).toBeTruthy();
    expect(screen.getByText("El servicio estará disponible solo en este equipo.")).toBeTruthy();
    expectNoJargon();
    // Sin jerga en el modo sencillo.
    expect(screen.queryByText(/serve|jsonl|run config|HIP/i)).toBeNull();

    // «Crear y arrancar»: perfil de Strata NUEVO (id vacío: lo asigna el
    // backend; nunca sobrescribe) + arranque gestionado.
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("strata_profiles_create")).toHaveLength(1));
    const createdProfile = calls("strata_profiles_create")[0]?.profile as Record<
      string,
      unknown
    >;
    expect(createdProfile.id).toBe("");
    expect(createdProfile.name).toBe("Strata 0.2.29 · Tencent Hy4-Flash SQ-10");
    expect(createdProfile.installRoot).toBe(STRATA_ROOT);
    expect(createdProfile.runConfig).toBe(DOWNLOADED_RUN_CONFIG);
    expect(createdProfile.family).toBe("hy4-flash");
    expect(createdProfile.model).toBe("SQ-10");
    expect(createdProfile.contextTokens).toBe(32768);
    expect(createdProfile.port).toBe(8080);
    await waitFor(() => expect(calls("strata_service_start")).toHaveLength(1));
    expect(calls("strata_service_start")[0]).toEqual({ profileId: STRATA_PROFILE_ID });

    // En marcha: la muestra «Tu motor» (T1.8) con el motor de la ejecución
    // y «Abrir chat» / «Detener»; los pasos del asistente ceden.
    await waitFor(() => expect(screen.getByRole("button", { name: /Abrir chat/ })).toBeTruthy());
    // Motor con la versión de la instalación que usa el perfil (T1.8).
    await waitFor(() => expect(screen.getByText("Strata 0.2.29")).toBeTruthy());
    expect(screen.queryByText("Configurar y arrancar")).toBeNull();
    expectNoJargon();
    fireEvent.click(screen.getByRole("button", { name: /Abrir chat/ }));
    expect(navigate).toHaveBeenCalledWith("playground");

    // «Detener»: ya no hay nada en marcha, y el Chat ofrecerá el perfil creado (el
    // asistente no vuelve a salir ni crea otro).
    fireEvent.click(screen.getByRole("button", { name: /Detener/ }));
    await waitFor(() => expect(calls("supervisor_stop")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByRole("region", { name: "En marcha" })).toBeNull());
    expect(readLastLaunch()).toEqual({ engine: "strata", profileId: STRATA_PROFILE_ID });
    expectNoJargon();
    expect(screen.queryByText("Configurar y arrancar")).toBeNull();
    expect(calls("strata_service_start")).toHaveLength(1);
    expect(calls("strata_profiles_create")).toHaveLength(1);
  });

  it("cancelar la descarga la detiene y lo declara", async () => {
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();

    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    emitDownloadProgress(1_000_000_000, 10_500_000_000);
    await waitFor(() => expect(screen.getByText(/1,0 de 10,5 GB/)).toBeTruthy());

    // Cancelar: orden al backend + rechazo `cancelled` declarado (no es un
    // fallo: se anuncia como cancelación).
    fireEvent.click(screen.getByRole("button", { name: /Cancelar descarga/ }));
    await waitFor(() => expect(calls("strata_model_download_cancel")).toHaveLength(1));
    rejectDownload("cancelled", "La descarga fue cancelada.");
    await waitFor(() =>
      expect(screen.getByText(/La descarga se ha cancelado: no se ha completado/)).toBeTruthy(),
    );
    // El cancelado no queda elegido: sigue el que ya había.
    expect(screen.queryByText("Elegido")).toBeNull();
    expect((screen.getByLabelText(/Gyro-S/) as HTMLInputElement).checked).toBe(true);
  });

  it("el progreso visible declara la fase, el porcentaje, la velocidad y el tiempo restante (estimaciones etiquetadas)", async () => {
    // CORRECCIÓN 3 T1.7B: la interfaz NO se queda congelada en «Descargando…»:
    // muestra la fase llana del instalador + porcentaje + la velocidad que
    // MIDE el backend (media móvil de ~5 s de los contadores de E/S del job
    // de la descarga) y el tiempo restante a esa velocidad —todo
    // etiquetado como estimación; nunca se inventa una cifra.
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));

    // La instantánea medida: 500 MB descargados a 100 MB/s → ~1 min 40 s
    // de resto a esa velocidad.
    const t0 = Date.now();
    emitDownloadProgress(0, 10_500_000_000, "downloading", t0);
    emitDownloadProgress(500_000_000, 10_500_000_000, "downloading", t0 + 5_000, {
      writeSpeedBytesPerSec: 100_000_000,
    });
    await waitFor(() => expect(screen.getByText("Descargando el modelo")).toBeTruthy());
    expect(screen.getByText(/0,5 de 10,5 GB/)).toBeTruthy();
    expect(screen.getByText(/100 MB\/s \(estimado\)/)).toBeTruthy();
    expect(screen.getByText(/quedan ~1 min 40 s \(estimado\)/)).toBeTruthy();
    // Porcentaje de los bytes mostrados (500 MB de 10,5 GB → 5 %).
    expect(screen.getByText(/5%/)).toBeTruthy();

    // Las fases POSTERIORES a la descarga se declaran con su etiqueta llana
    // (las observó el instalador real de Strata tras el 100 %).
    emitDownloadProgress(10_000_000_000, 10_500_000_000, "verifying", t0 + 10_000);
    await waitFor(() => expect(screen.getByText("Comprobando el archivo")).toBeTruthy());
    emitDownloadProgress(2_000_000_000, 2_100_000_000, "draft", t0 + 15_000);
    await waitFor(() => expect(screen.getByText("Bajando el acelerador")).toBeTruthy());
    emitDownloadProgress(300_000, 300_000, "preparing", t0 + 20_000);
    await waitFor(() => expect(screen.getByText("Preparando")).toBeTruthy());

    settleDownload();
    await waitFor(() =>
      expect(
        screen.getByText(/La descarga ha terminado: el modelo queda elegido/),
      ).toBeTruthy(),
    );
  });

  it("el tramo final lento y la espera al servidor se muestran con su frase llana (CORRECCIÓN 3 T1.7B)", async () => {
    // Evidencia real 2026-12-13: dos descargas se quedaron largo rato en el
    // 97–98 % (una sola conexión en los últimos trozos, ~13,6 Mbps): el
    // estado lo deriva el backend de datos reales y la interfaz lo muestra
    // en llano —distinto de «Comprobando el archivo» (lectura alta) y de
    // «Esperando al servidor» (sin actividad).
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));

    // Tramo final: progreso alto con la velocidad medida muy por debajo del
    // pico de la sesión (el backend lo deriva; la interfaz lo muestra).
    emitDownloadProgress(10_000_000_000, 10_500_000_000, "downloading", Date.now(), {
      state: "finishing",
      writeSpeedBytesPerSec: 1_700_000,
    });
    await waitFor(() =>
      expect(
        screen.getByText("Terminando la descarga (últimos trozos, va más lento)"),
      ).toBeTruthy(),
    );
    expect(screen.getByText(/1,7 MB\/s \(estimado\)/)).toBeTruthy();

    // Espera al servidor: sin actividad medida. La interfaz muestra la
    // frase llana + el detalle medido (nunca propone reanudar mientras
    // haya actividad real: aquí la falta de actividad está MEDIDA).
    emitDownloadProgress(10_000_000_000, 10_500_000_000, "downloading", Date.now(), {
      state: "waiting",
      lastActivityMs: Date.now() - 15_000,
      writeSpeedBytesPerSec: 0,
    });
    await waitFor(() => expect(screen.getByText("Esperando al servidor")).toBeTruthy());
    expect(screen.getByText(/sin actividad medida desde hace 1[4-6] s/)).toBeTruthy();
  });

  it("el silencio del descargador se DECLARA solo sin actividad medida (2 min)", async () => {
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));

    // Sin actividad MEDIDA desde hace 2 min y 5 s (los contadores del
    // sistema quietos: `lastActivityMs` viejo) y no llega nada nuevo: el
    // aviso se DECLARA en vez de quedarse congelado en la última cifra.
    const stale = Date.now() - 125_000;
    emitDownloadProgress(1_000_000_000, 10_500_000_000, "downloading", stale);
    await waitFor(() =>
      expect(
        screen.getByText(/Sin noticias del descargador desde hace 2 min/),
      ).toBeTruthy(),
    );
    // Los últimos números reales siguen visibles (no se borran).
    expect(screen.getByText(/1,0 de 10,5 GB/)).toBeTruthy();

    // CORRECCIÓN 3 T1.7B: si los contadores AVANZAN (actividad medida
    // reciente), NUNCA se muestra «sin noticias» —aunque el último evento
    // de Strata fuera viejo (la descarga puede avanzar a plena velocidad
    // con el instalador callado: evidencia real 2026-12-12/13).
    emitDownloadProgress(2_000_000_000, 10_500_000_000, "downloading", Date.now() - 300_000, {
      lastActivityMs: Date.now(),
      measuredWriteBytes: 2_000_000_000,
      writeSpeedBytesPerSec: 45_000_000,
    });
    await waitFor(() => expect(screen.getByText(/2,0 de 10,5 GB/)).toBeTruthy());
    expect(screen.queryByText(/Sin noticias del descargador/)).toBeNull();
  });

  it("en avanzado la procedencia del progreso viaja con sus cifras (CORRECCIÓN 3 T1.7B + 3b)", async () => {
    // Avanzado: los TRES valores con la regla aplicada —bytes del último
    // evento REAL de Strata, bytes medidos por el sistema (contadores de
    // E/S del job de la descarga) y el progreso MOSTRADO (máximo entre
    // evento y medida, monotónico)—.
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    emitDownloadProgress(12_300_000_000, 17_600_000_000, "downloading", Date.now(), {
      doneSource: "estimated",
      lastEventDoneBytes: 300_000_000,
      measuredWriteBytes: 12_400_000_000,
      measuredReadBytes: 100_000_000,
    });
    await waitFor(() =>
      expect(screen.getByText("Procedencia del progreso")).toBeTruthy(),
    );
    // Bytes CRUDOS del último evento REAL de Strata.
    expect(
      screen.getByText(/Último evento de Strata: 0,3 de 17,6 GB/),
    ).toBeTruthy();
    // Bytes medidos por el sistema (job del proceso: todo el árbol).
    expect(screen.getByText(/Medido por el sistema/)).toBeTruthy();
    expect(screen.getByText(/12,4 GB escritos/)).toBeTruthy();
    // Progreso MOSTRADO (CORRECCIÓN 3b): máximo entre evento y medida,
    // acotado al total; la barra nunca retrocede.
    expect(
      screen.getByText(/Progreso mostrado: 12,3 de 17,6 GB/),
    ).toBeTruthy();
    expect(screen.getByText(/manda la medida del sistema/)).toBeTruthy();
    expect(screen.getByText(/la barra nunca retrocede/)).toBeTruthy();
  });

  it("en avanzado la confirmación de descarga ofrece una tarjeta / todas y la elección viaja con la descarga", async () => {
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    const row = screen
      .getByText("Tencent Hy4-Flash SQ-10")
      .closest(".law-guided__catalog-row");
    expect(row).not.toBeNull();
    fireEvent.click(within(row as HTMLElement).getByRole("button", { name: /Descargar…/ }));
    const dialog = screen.getByRole("group", { name: "Confirmación de descarga" });
    // El plan propone UNA tarjeta: la elección por defecto es «Una tarjeta».
    const single = within(dialog).getByLabelText(/Una tarjeta/);
    expect((single as HTMLInputElement).checked).toBe(true);
    // Anulación «Todas las tarjetas»: la descarga viaja SIN índice (el
    // instalador aplica su política documentada).
    fireEvent.click(within(dialog).getByLabelText(/Todas las tarjetas/));
    fireEvent.click(within(dialog).getByRole("button", { name: "Descargar" }));
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    expect(calls("strata_model_download")[0]?.gpuIndex).toBeNull();
  });

  /** Guion con una run config de Gyro-S con tarjetas concretas (para las
   *  pruebas de reescritura del lanzamiento). */
  function scanWithGpu(gpu: number[] | null) {
    return {
      ...strataScanReport(),
      runConfigs: [
        {
          tag: "gyro-s",
          path: "C:\\ficticio\\Strata\\install\\strata-gyro-s.json",
          placeSource: "app",
          modelName: "Gyro-S",
          arch: "qwen35",
          port: 8090,
          gpu,
        },
      ],
    };
  }

  /** Guion IPC para las pruebas del paso 3 con reescritura de tarjetas. */
  function installCardsScript(gpu: number[] | null): void {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return currentStatus;
      if (command === "engine_installations_scan") return installationsReport();
      if (command === "strata_models_scan") return scanWithGpu(gpu);
      if (command === "strata_model_catalog") return strataCatalogReport();
      if (command === "strata_model_download_status") return downloadStatusIdle();
      if (command === "strata_profiles_create") {
        return strataProfileEnvelope(STRATA_PROFILE_ID, "Strata ficticio");
      }
      if (command === "strata_service_start") {
        currentStatus = supervisorStatus({
          state: "ready",
          active: true,
          generation: 2,
          profileId: STRATA_PROFILE_ID,
          pid: 888,
        });
        return currentStatus;
      }
      if (command === "strata_model_cards") {
        return {
          installationId: STRATA_INSTALL_ID,
          family: "gyro",
          model: "Gyro-S",
          contextTokens: 32768,
          runConfig: "C:\\ficticio\\Strata\\install\\strata-gyro-s.json",
          finishedAtMs: 1_700_000_000_000,
        };
      }
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
  }

  it("lanzar reescribe las tarjetas de la run config cuando la elección difiere (comando documentado, sin descargar)", async () => {
    // La config del modelo ya presente usa la tarjeta [0]; el plan propone
    // UNA (principal, índice 1): desajuste → reescritura ANTES de lanzar.
    installCardsScript([0]);
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    fireEvent.click(screen.getByLabelText(/Gyro-S/));
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());

    // La propuesta declara las tarjetas con el motivo del plan (la entrada
    // y su control de edición repiten el motivo: ambas cuentan).
    expect(screen.getByText("Tarjetas")).toBeTruthy();
    expect(
      screen.getAllByText(/Usaremos una tarjeta/).length,
    ).toBeGreaterThanOrEqual(1);

    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("strata_model_cards")).toHaveLength(1));
    const cardsArgs = calls("strata_model_cards")[0];
    expect(cardsArgs?.installationId).toBe(STRATA_INSTALL_ID);
    expect(cardsArgs?.family).toBe("gyro");
    expect(cardsArgs?.model).toBe("Gyro-S");
    expect(cardsArgs?.gpuIndex).toBe(1);
    expect(cardsArgs?.confirmed).toBe(true);
    // Sin volver a descargar: el modelo ya está (la config se reescribe).
    expect(calls("strata_model_download")).toHaveLength(0);
    await waitFor(() => expect(calls("strata_profiles_create")).toHaveLength(1));
    await waitFor(() => expect(calls("strata_service_start")).toHaveLength(1));
  });

  it("con un perfil equivalente ya guardado, «Crear y arrancar» lo reutiliza y no crea otro (ajuste 11)", async () => {
    installCardsScript([1]);
    const gyro = (id: string, name: string, contextTokens: number) => ({
      schemaVersion: 1,
      createdAtMs: 1_700_000_000_000,
      updatedAtMs: 1_700_000_000_000,
      profile: {
        id,
        name,
        // Misma ruta con otras mayúsculas: es la misma carpeta en Windows.
        installRoot: STRATA_ROOT.toUpperCase(),
        runConfig: "C:\\ficticio\\Strata\\install\\strata-gyro-s.json",
        family: "gyro",
        model: "Gyro-S",
        contextTokens,
        port: 8080,
      },
    });
    storedStrataProfiles = [
      gyro("perfil-gyro-otro-contexto", "Strata · Gyro-S (8K)", 8192),
      gyro("perfil-gyro-existente", "Strata 0.2.29 · Gyro-S", 32768),
    ];
    // El guion de tarjetas, más la lista de perfiles de los dos almacenes.
    const cardsScript = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "strata_profiles_list") return storedStrataProfiles;
      if (command === "profiles_list") return [];
      return cardsScript(command, args);
    });
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    fireEvent.click(screen.getByLabelText(/Gyro-S/));
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    // Las dos guardadas se ofrecen; la propuesta es igual que una de ellas.
    const setup = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Con qué configuración" });
    expect(setup.options).toHaveLength(3);
    fireEvent.change(setup, { target: { value: "" } });
    fireEvent.click(await screen.findByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("strata_service_start")).toHaveLength(1));
    expect(calls("strata_service_start")[0]).toEqual({ profileId: "perfil-gyro-existente" });
    expect(calls("strata_profiles_create")).toHaveLength(0);
  });

  it("si la config ya usa la tarjeta propuesta, lanzar NO reescribe; la anulación «todas» sí (config de una tarjeta)", async () => {
    // Config [1] = la tarjeta principal del plan → sin desajuste.
    installCardsScript([1]);
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    fireEvent.click(screen.getByLabelText(/Gyro-S/));
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("strata_profiles_create")).toHaveLength(1));
    expect(calls("strata_model_cards")).toHaveLength(0);

    // Anulación «Todas las tarjetas» sobre una config de UNA tarjeta:
    // desajuste → reescritura sin índice (política documentada de Strata).
    // La ejecución «en marcha» de la fase anterior se detiene primero: con
    // una ejecución gestionada activa el asistente cede la pantalla.
    cleanup();
    currentStatus = stoppedStatus();
    installCardsScript([0]);
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    fireEvent.click(screen.getByLabelText(/Gyro-S/));
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    fireEvent.click(screen.getByLabelText(/Todas las tarjetas/));
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("strata_model_cards")).toHaveLength(1));
    expect(calls("strata_model_cards")[0]?.gpuIndex).toBeNull();
  });

  it("un modelo ya presente no identificable en el catálogo se declara y no se puede configurar", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return currentStatus;
      if (command === "engine_installations_scan") return installationsReport();
      if (command === "strata_models_scan") {
        return strataScanReport([
          {
            tag: "modelo-raro",
            path: "C:\\ficticio\\Strata\\install\\strata-modelo-raro.json",
            placeSource: "app",
            modelName: "Modelo Raro",
            arch: null,
            port: null,
            gpu: null,
          },
        ]);
      }
      if (command === "strata_model_catalog") return strataCatalogReport();
      if (command === "strata_model_download_status") return downloadStatusIdle();
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();

    // El modelo raro aparece y se DECLARA como no identificable.
    await waitFor(() => expect(screen.getByText(/Modelo Raro/)).toBeTruthy());
    expect(screen.getByText(/no lo reconocemos/)).toBeTruthy();

    // Al elegirlo: el asistente SE NIEGA a configurarlo (frase llana) y
    // «Continuar» queda deshabilitado.
    fireEvent.click(screen.getByLabelText(/Modelo Raro/));
    await waitFor(() =>
      expect(
        screen.getByText(/Este modelo no se puede identificar en el catálogo documentado/),
      ).toBeTruthy(),
    );
    expect(
      (screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it("si va a ir muy despacio, lo pregunta antes y no lo cuenta como un fallo (decisión 199)", async () => {
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    settleDownload();
    await waitFor(() => expect(screen.getByText(/La descarga ha terminado/)).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    const original = scriptedImplementation!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "strata_service_start" && args?.accepted === undefined) {
        throw { code: "slowStart", message: ui("strataServe.slow.someOnDisk"), issues: [] };
      }
      return original(command, args);
    });
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    expect(await screen.findByText("Antes de arrancarlo")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("una parte se leerá del disco mientras escribe");
    // No hay nada que detener, ni que reintentar, ni un registro que mirar.
    expect(screen.queryByRole("button", { name: /Detener|Reintentar/ })).toBeNull();
    expect(document.body.textContent).not.toMatch(/falló|diagnóstico/i);
    expectNoJargon();
    fireEvent.click(screen.getByRole("button", { name: "Arrancarlo igual" }));
    await waitFor(() => expect(screen.getByRole("button", { name: /Abrir chat/ })).toBeTruthy());
    expect(calls("strata_service_start")).toEqual([
      { profileId: STRATA_PROFILE_ID },
      { profileId: STRATA_PROFILE_ID, accepted: "strataServe.slow.someOnDisk" },
    ]);
    expect(calls("strata_profiles_create")).toHaveLength(1);
  });

  it("también se puede elegir otro modelo (decisión 199)", async () => {
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    settleDownload();
    await waitFor(() => expect(screen.getByText(/La descarga ha terminado/)).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    const original = scriptedImplementation!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "strata_service_start") {
        throw { code: "slowStart", message: ui("strataServe.slow.allOnDisk"), issues: [] };
      }
      return original(command, args);
    });
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await screen.findByText("Antes de arrancarlo");
    fireEvent.click(screen.getByRole("button", { name: /Cambiar/ }));
    expect(await screen.findByText("Paso 1 de 3")).toBeTruthy();
    expect(screen.queryByText("Antes de arrancarlo")).toBeNull();
    expect(calls("strata_service_start")).toHaveLength(1);
  });

  it("el fallo de arranque con frase llana del servicio se muestra en sencillo (y el detalle, en avanzado)", async () => {
    // El arranque se acepta (`starting`) y la ejecución termina en ERROR:
    // la frase llana la compone el backend (`strata_service_status`).
    startBehavior = { ok: true };
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    settleDownload();
    await waitFor(() =>
      expect(screen.getByText(/La descarga ha terminado/)).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());

    // Arranque aceptado en `starting`; después la ejecución cae en error.
    // (El guion original se delega desde la referencia capturada: el wrapper
    // NO puede resolver su propia implementación.)
    const original = scriptedImplementation;
    expect(original).not.toBeNull();
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "strata_service_start") {
        currentStatus = supervisorStatus({
          state: "starting",
          active: true,
          generation: 2,
          profileId: STRATA_PROFILE_ID,
          pid: 888,
        });
        return currentStatus;
      }
      return (original as NonNullable<typeof original>)(command, args);
    });
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("strata_service_start")).toHaveLength(1));
    // La ejecución observada cae en error (la vigía del contexto sondea).
    currentStatus = supervisorStatus({
      state: "error",
      active: false,
      generation: 2,
      profileId: STRATA_PROFILE_ID,
      pid: null,
      lastError: ui("common.data.literal", { text: "El servicio terminó con error." }),
    });

    // Modo sencillo: la frase llana del backend (no la técnica).
    await waitFor(
      () =>
        expect(
          screen.getByText(/Strata no pudo arrancar el modelo\. Revisa que la instalación siga completa/),
        ).toBeTruthy(),
      { timeout: 4_000 },
    );
    expect(screen.queryByText(/terminó en la fase/)).toBeNull();
    // «Detener» siempre disponible.
    expect(screen.getByRole("button", { name: /Detener/ })).toBeTruthy();
  });

  it("en avanzado la propuesta explica cada valor con certeza y lo hace editable (puerto y contexto)", async () => {
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    confirmDownload("Tencent Hy4-Flash SQ-10");
    await waitFor(() => expect(calls("strata_model_download")).toHaveLength(1));
    settleDownload();
    await waitFor(() =>
      expect(screen.getByText(/La descarga ha terminado/)).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());

    // Cada valor propuesto: explicación + certeza + fuente.
    expect(screen.getAllByText("Documentado por el motor").length).toBeGreaterThanOrEqual(2);
    expect(
      screen.getAllByText("Valor por defecto prudente").length,
    ).toBeGreaterThanOrEqual(3);
    expect(screen.getByText(/docs\/MODELS\.md de la release v0\.2\.29/)).toBeTruthy();
    // El acceso solo local está documentado.
    expect(screen.getByText("Solo este equipo (127.0.0.1)")).toBeTruthy();

    // El puerto y el contexto son editables: sus valores viajan en el
    // perfil de la confirmación. (Las etiquetas llevan su pista debajo:
    // la consulta usa expresiones regulares.)
    fireEvent.change(screen.getByLabelText(/Puerto/), { target: { value: "9090" } });
    fireEvent.change(screen.getByLabelText(/Contexto \(tokens\)/), {
      target: { value: "16384" },
    });
    fireEvent.click(screen.getByRole("button", { name: /Crear y arrancar/ }));
    await waitFor(() => expect(calls("strata_profiles_create")).toHaveLength(1));
    const sentProfile = calls("strata_profiles_create")[0]?.profile as Record<
      string,
      unknown
    >;
    expect(sentProfile.port).toBe(9090);
    expect(sentProfile.contextTokens).toBe(16384);
  });

  it("con veredicto «no cabe» el modo sencillo NO ofrece «Crear y arrancar» y el avanzado exige confirmación explícita", async () => {
    // El catálogo se guioniza con UNA fila que claramente no cabe (y la
    // identificación del modelo ya presente apunta a ella).
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return currentStatus;
      if (command === "engine_installations_scan") return installationsReport();
      if (command === "strata_models_scan") {
        return strataScanReport([
          {
            tag: "q8_0",
            path: "C:\\ficticio\\Strata\\install\\strata-q8_0.json",
            placeSource: "app",
            modelName: "Q8_0",
            arch: null,
            port: null,
            gpu: null,
          },
        ]);
      }
      if (command === "strata_model_catalog") {
        const catalog = strataCatalogReport();
        return {
          ...catalog,
          rows: catalog.rows.filter(
            (row: { model: string }) => row.model === "Q8_0",
          ),
        };
      }
      if (command === "strata_model_download_status") return downloadStatusIdle();
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });

    // Sencillo: el veredicto se muestra y el asistente SE NIEGA a lanzar.
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    fireEvent.click(screen.getByLabelText(/Q8_0/));
    // El veredicto «No cabe» se muestra (la opción elegida y la fila del
    // catálogo plegada llevan su badge).
    await waitFor(() =>
      expect(screen.getAllByText("No cabe").length).toBeGreaterThanOrEqual(1),
    );
    const continueButton = screen.getByRole("button", { name: "Continuar" });
    expect((continueButton as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(continueButton);
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    expect(
      screen.getByText(/claramente no cabe en este equipo: no te lo ofrecemos/),
    ).toBeTruthy();
    expect(
      screen.queryByRole("button", { name: /Crear y arrancar/ }),
    ).toBeNull();
    cleanup();

    // Avanzado: el botón existe pero exija confirmación explícita.
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    fireEvent.click(screen.getByLabelText(/Q8_0/));
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    expect(
      (screen.getByRole("button", { name: /Crear y arrancar/ }) as HTMLButtonElement).disabled,
    ).toBe(true);
    const checkbox = screen.getByLabelText(/Entiendo que este modelo claramente no cabe/);
    fireEvent.click(checkbox);
    await waitFor(() =>
      expect(
        (screen.getByRole("button", { name: /Crear y arrancar/ }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
  });

  it("un modelo que no cabe entero pero va repartido con la RAM vale si ya está en el equipo; para descargar, no", async () => {
    // Como en una tarjeta de 8 GB: Inkling pide 12, y «Modelos» ya lo daba por bueno.
    const shared = ui("strata.fit.gpuShared", { neededGb: 12, vramGb: 8.6, ramGb: 17.1 });
    const inkling = (model: string) =>
      strataRow("inkling-2-mini", model, `Inkling-2-Mini ${model}`, 11.7, "doesNotFit", "fits", DEFAULT_CARD_PLAN, shared);
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "supervisor_status") return currentStatus;
      if (command === "engine_installations_scan") return installationsReport();
      if (command === "strata_models_scan") {
        const scan = strataScanReport();
        const runConfigs = [{ ...scan.runConfigs[0]!, tag: "inkling-sq-10", modelName: "Inkling-2-Mini SQ-10" }];
        return { ...scan, runConfigs };
      }
      if (command === "strata_model_catalog") {
        return { ...strataCatalogReport(), rows: [inkling("SQ-10"), inkling("GSQ-RCO-IQ3_S")] };
      }
      if (command === "strata_model_download_status") return downloadStatusIdle();
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    mountWizard();
    await chooseStrataEngine();
    await waitForStrataStep2();
    const option = (await screen.findByLabelText(/Inkling-2-Mini SQ-10/)).closest("label")!;
    expect(option.textContent).toContain("Cabe en tu equipo");
    expect(screen.queryByText("No cabe")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
    await waitFor(() => expect(screen.getByText("Paso 3 de 3")).toBeTruthy());
    expect(screen.getByRole("button", { name: /Crear y arrancar/ })).toBeTruthy();
    expect(screen.queryByText(/claramente no cabe/)).toBeNull();
    cleanup();

    // El que no está sigue entre los que no caben: no se propone bajarlo.
    mountWizard("advanced");
    await chooseStrataEngine();
    await waitForStrataStep2();
    expect(await screen.findByText(/Los que no caben en tu equipo \(1\)/)).toBeTruthy();
  });
});


/* ════════ T3b · 4b-2: el asistente de Strata en inglés (JSON real de Rust) ════════ */

describe("el asistente de Strata en inglés (T3b, 4b-2)", () => {
  async function openStrata(userMode: "simple" | "advanced"): Promise<void> {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language: "en" }),
    );
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "strata_model_catalog") return strataCatalogGolden;
      if (command === "strata_models_scan") {
        return { ...strataScanReport(), warnings: [ui("strata.scan.truncated")] };
      }
      return scriptedImplementation!(command, args);
    });
    renderEngineHomeI18n(vi.fn());
    const option = /^Strata 0\.2\.29$|Strata · version 0\.2\.29/;
    await waitFor(() => expect(screen.getByLabelText(option)).toBeTruthy());
    fireEvent.click(screen.getByLabelText(option));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    fireEvent.click(await screen.findByRole("button", { name: "Download another model…" }));
    await waitFor(() => expect(document.querySelector(".law-guided__catalog-row")).not.toBeNull());
  }

  const CODES = /\b(guided|strata|scope)\.\w+\.\w/;
  // Nombres de proveedor y etiquetas del catálogo: datos, no textos.
  const data = [strataCatalogGolden.rows.map((row) => [row.label, row.provider]), "RTX ficticia"];

  it("Sencillo: encaje, avisos y motivo de las tarjetas en inglés", async () => {
    await openStrata("simple");
    expect(screen.getByText(/there are more run configs than the listing limit/)).toBeTruthy();
    // La regla con sus cifras es de Avanzado.
    expect(screen.queryByText(/^Documented rule/)).toBeNull();
    const body = frontText(data);
    expect(spanishBits(body)).toEqual([]);
    expect(body).not.toMatch(CODES);
  });

  it("Avanzado: notas del catálogo y confirmación de descarga; solo las citas siguen en español", async () => {
    await openStrata("advanced");
    expect(screen.getAllByText(/^Documented rule: RAM ≥ 34 GB of experts in shard 1 \+ ~10 GB of headroom = 44 GB; this computer has 64 GB of RAM\.$/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/^Model RAM\+VRAM: 37\.6 GB\. With little RAM/).length).toBe(1);
    fireEvent.click(screen.getAllByRole("button", { name: /Download…/ })[0]!);
    expect(screen.getByRole("group", { name: "Download confirmation" }).textContent).toMatch(
      /choice of cards is left to Strata's installer|We will use/,
    );
    const body = frontText(data, citations(strataCatalogGolden));
    expect(spanishBits(body)).toEqual([]);
    expect(document.body.textContent).not.toMatch(CODES);
  });
});


/* ════════ Regresión T3b (app real): de Rust a la pantalla, en inglés ════════ */

/**
 * Lo que vio el usuario con Rust a medio cambiar: «catálogo de Strata con
 * forma inesperada», sus modelos descargados como «not identifiable» y sin
 * poder seguir. Aquí el escaneo y el catálogo son la salida REAL de Rust
 * (golden `strata_models_scan_real`, de `scan_with_env` sobre run configs de
 * Inkling y Ornith, y `strata_model_catalog`), sin ningún fixture escrito a
 * mano, y el asistente se recorre hasta el paso 3.
 */
describe("Strata de extremo a extremo con la salida real de Rust (regresión T3b)", () => {
  const MODELS = [
    "Inkling-2-Mini GSQ-RCO-IQ3_S",
    "Inkling-2-Mini SQ-10",
    "Inkling-2-Mini SQ-15",
    "Inkling-2-Mini SQ-20",
    "Inkling-2-Mini UD-Q4_K_XL",
    "Ornith-1.5-35B-A3B Q4_K_M",
  ];

  async function openStep2(scan: unknown, catalog: unknown): Promise<void> {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ theme: "dark", userMode: "simple", sidebarCollapsed: false, language: "en" }),
    );
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "strata_models_scan") return scan;
      if (command === "strata_model_catalog") return catalog;
      return scriptedImplementation!(command, args);
    });
    renderEngineHomeI18n(vi.fn());
    const option = /^Strata 0\.2\.29$|Strata · version 0\.2\.29/;
    await waitFor(() => expect(screen.getByLabelText(option)).toBeTruthy());
    fireEvent.click(screen.getByLabelText(option));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  }

  it("los modelos descargados se identifican en el catálogo, el aviso sale en inglés y se llega al paso 3", async () => {
    await openStep2(strataScanRealGolden, strataCatalogGolden);
    const present = await screen.findByRole("group", {
      name: "Models you already have",
    });
    await waitFor(() => expect(within(present).getByText(MODELS[0]!)).toBeTruthy());
    for (const name of MODELS) {
      const option = within(present).getByText(name).closest("label");
      expect(option, name).not.toBeNull();
      // Identificado: lleva el encaje de su fila del catálogo.
      expect(option!.textContent, name).toMatch(/Fits your computer|Does not fit|Not verified/);
    }
    const body = document.body.textContent ?? "";
    expect(body).not.toMatch(/do not recognize|unexpected shape|forma inesperada/);
    expect(
      screen.getByText(
        /the run config C:\\ficticio\\install\\strata-mala\.json could not be read as a JSON object/,
      ),
    ).toBeTruthy();
    fireEvent.click(within(present).getByLabelText(/Inkling-2-Mini SQ-10/));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(screen.getByText("Step 3 of 3")).toBeTruthy());
    expect(screen.getByRole("button", { name: /Create and start/ })).toBeTruthy();
    const data = [strataCatalogGolden.rows.map((row) => [row.label, row.provider]), MODELS];
    expect(spanishBits(frontText(data, strataScanRealGolden))).toEqual([]);
  });

  it("una respuesta con forma inesperada se declara en inglés (antes, en español)", async () => {
    await openStep2(strataScanRealGolden, { schemaVersion: 1, rows: "no es una lista" });
    await waitFor(() =>
      expect(
        screen.getByText(/The backend returned a Strata catalog with an unexpected shape\./),
      ).toBeTruthy(),
    );
    expect(document.body.textContent).not.toMatch(/forma inesperada/);
  });

  it("4b-3: si el escaneo o el catálogo fallan, el motivo de Rust sale en inglés", async () => {
    // `UiText` suelto: así rechazan estos dos comandos.
    const failure = ui("strata.scan.truncated");
    const reject = () => {
      throw failure;
    };
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ theme: "dark", userMode: "simple", sidebarCollapsed: false, language: "en" }),
    );
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "strata_models_scan" || command === "strata_model_catalog") return reject();
      return scriptedImplementation!(command, args);
    });
    renderEngineHomeI18n(vi.fn());
    const option = /^Strata 0\.2\.29$|Strata · version 0\.2\.29/;
    await waitFor(() => expect(screen.getByLabelText(option)).toBeTruthy());
    fireEvent.click(screen.getByLabelText(option));
    fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() =>
      expect(
        (document.body.textContent ?? "").split("there are more run configs than the listing limit").length,
      ).toBe(3),
    );
    expect(spanishBits(document.body.textContent ?? "")).toEqual([]);
  });
});
