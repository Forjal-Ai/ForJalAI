/**
 * Motores (antes Engine Studio) en modo Sencillo y Avanzado (T1.8, T6).
 *
 * Ningún motor real se consulta, se lanza ni se detiene: el puente IPC está
 * guionizado. Se comprueban las promesas de Sencillo:
 * - Solo lo que está en marcha, el motor elegido y el asistente (cuando
 *   procede); nada del supervisor, los perfiles ni los registros (eso es de
 *   Avanzado).
 * - «En marcha» con Basalt y con Strata: motor, modelo y estado
 *   llano de ESA ejecución (nada del otro motor), incluido «Cargando el
 *   modelo…» (Strata por el subestado del servicio; Basalt por la carga
 *   que declara su API).
 * - Parado no hay tarjeta: «Tu motor» está en el Chat y en Programar (T10, fase 2).
 * - Panel del motor elegido (T6): su versión, su estado y lo que se puede
 *   hacer; lo pendiente de los demás se avisa; solo cuentan las
 *   instalaciones de la app; sin evidencia no se afirma nada.
 * - «Instalar de todos modos…» (T6, 1c): solo si Rust lo permite, con
 *   confirmación, y sin cambiar lo recomendado.
 * - Avanzado: lo mismo y la pestaña «Perfiles» del motor (los de la app y,
 *   aparte, externos), que no se monta hasta abrirla.
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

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

import enginesListGolden from "../../../lib/__tests__/fixtures/engines_list.golden.json";
import catalogGolden from "../../../lib/__tests__/fixtures/engine_catalog_get.golden.json";
import compatibilityGolden from "../../../lib/__tests__/fixtures/engine_compatibility.golden.json";
import dependenciesGolden from "../../../lib/__tests__/fixtures/engine_installation_dependencies.golden.json";
import strataCatalogGolden from "../../../lib/__tests__/fixtures/strata_model_catalog.golden.json";
import { PreferencesProvider } from "../../../lib/preferences";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import type { ManagedEngineStatusDto, SupervisorStatusDto } from "../../../lib/supervisor";
import type { StrataServiceStatusDto } from "../../../lib/strataService";
import type { CompatibilityOverviewDto } from "../../../lib/engineCompatibility";
import type { EngineInstallationDto } from "../../../lib/engineInstallations";
import type { LlamaVersionsDto } from "../../../lib/llamaVersions";
import { LAST_LAUNCH_STORAGE_KEY } from "../../../lib/lastLaunch";
import { PROFILE_USAGE_STORAGE_KEY } from "../../../lib/profileUsage";
import { newProfileDraft } from "../../../lib/profiles";
import { formatDateTime } from "../../../lib/format";
import { EngineStudio } from "../EngineStudio";
import { EnginePanel } from "../EnginePanel";
import { useEngineChoice } from "../useEngineChoice";
import { useEngineOffers } from "../useEngineOffers";
import installReportGolden from "../../../lib/__tests__/fixtures/engine_install_report.golden.json";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { ui } from "../../../i18n/__tests__/englishKit";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { CHAT_JARGON, CHAT_JARGON_EN } from "../../workspace/plainText";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/* ─────────────────── Backend IPC falso guionizado ─────────────────── */

const BASALT_PROFILE = {
  schemaVersion: 1,
  createdAtMs: 1_700_000_000_000,
  updatedAtMs: 1_700_000_000_000,
  profile: {
    id: "perfil-basalt",
    name: "Basalt 0.7.1 · qwen",
    modelPath: "C:\\ficticio\\modelos\\qwen.basalt",
  },
};

const STRATA_PROFILE = {
  schemaVersion: 1,
  createdAtMs: 1_700_000_000_000,
  updatedAtMs: 1_700_000_000_000,
  profile: {
    id: "perfil-strata",
    name: "Strata 0.2.29 · Hy4-Flash",
    installRoot: "C:\\ficticio\\Strata",
    runConfig: "C:\\ficticio\\Strata\\hy4.json",
    family: "hy4-flash",
    model: "SQ-10",
    contextTokens: 32768,
    port: 8080,
  },
};

/** Perfil de Basalt completo (como lo guarda el almacén). */
const FULL_BASALT_PROFILE = {
  schemaVersion: 1,
  createdAtMs: 1_700_000_000_000,
  updatedAtMs: 1_700_000_000_000,
  profile: {
    ...newProfileDraft(),
    id: "perfil-basalt-completo",
    name: "Basalt 0.7.1 · qwen",
    exePath: "C:\\ficticio\\basalt\\bin\\basalt.exe",
    modelPath: "C:\\ficticio\\modelos\\qwen.basalt",
    maxContext: 16384,
  },
};

/** Perfil de Strata del caso real (Inkling GSQ). */
const INKLING_PROFILE = {
  ...STRATA_PROFILE,
  profile: {
    ...STRATA_PROFILE.profile,
    id: "perfil-inkling",
    name: "Strata 0.2.29 · Inkling-2-Mini GSQ-RCO-IQ3_S",
    family: "inkling-2-mini",
    model: "GSQ-RCO-IQ3_S",
  },
};

/** Instalación de Strata cuya raíz usan los perfiles de Strata. */
const STRATA_INSTALLATION = {
  id: "inst-strata",
  engineId: "strata",
  exePath: "C:\\ficticio\\Strata\\bin\\strata.cmd",
  version: "0.2.29",
  versionBasis: "known" as const,
  platform: "windows" as const,
  verification: "exeExists" as const,
  compatibility: "unknown" as const,
  source: "appInstallation" as const,
};

let currentStatus: SupervisorStatusDto;
/** Catálogo documentado de Strata (`null` = el comando falla). */
let strataCatalog: unknown;
let basaltProfiles: unknown[];
let strataProfiles: unknown[];
let managedStatus: ManagedEngineStatusDto | null;
let strataStatus: StrataServiceStatusDto | null;
let installations: EngineInstallationDto[];
/** Lo que se dice de las versiones de llama.cpp. */
let versions: LlamaVersionsDto;
/** Dependencias por ruta de ejecutable: `ready` y `appManaged`. */
let dependencyState: Record<string, { ready: boolean; appManaged: boolean }>;
/** Panorama de compatibilidad por motor. */
let compatibility: Record<string, CompatibilityOverviewDto>;
/** Orientación de lo que falta y debe poner el usuario (`null` = nada). */
let missingGuidanceText: string | null = null;
/** Motores que no son para la tarjeta de este equipo (T11). */
let cardFits: unknown[] = [];
/** Versiones que publica la fuente (por defecto, ninguna en detalle). */
let catalogReleases: unknown[] = [];
/** Hallazgos de `paths_check`. */
let pathIssues: unknown[] = [];
/** Memoria del catálogo: `true` = consultado alguna vez. */
let catalogFetched: boolean;
/** Ajuste 10 — Memoria del catálogo POR MOTOR en el backend, con la
 *  consulta a la fuente oficial lenta (como la red real): `null` = modo
 *  simple de siempre (`catalogFetched` para todos). */
let slowCatalog: Map<string, boolean> | null = null;
/** La memoria, vacía, y una fuente oficial que no contesta hasta que la prueba quiere:
 *  `answers.get(motor)!(true)`, o `false` si no hubo respuesta. */
let answers: Map<string, (fetched: boolean) => void> | null = null;
/** Registro de motores (`engines_list`). */
let engines: () => unknown;
/** Resultado de `engine_install` (`null` = la prueba no instala). */
let installOutcome: (() => unknown) | null = null;

function stoppedStatus(): SupervisorStatusDto {
  return supervisorStatus({
    state: "stopped",
    active: false,
    profileId: null,
    pid: null,
    generation: 0,
  });
}

function compat(index: number, engineId: string): CompatibilityOverviewDto {
  const overview = structuredClone(
    (compatibilityGolden as unknown[])[index],
  ) as CompatibilityOverviewDto;
  overview.engineId = engineId;
  return overview;
}

/** La de llama.cpp: su versión y el paquete CUDA con sus bibliotecas. */
function llamaCompat(): CompatibilityOverviewDto {
  const overview = compat(0, "llama-cpp");
  const release = overview.releases[0]!;
  release.version = "1.2.0";
  release.recommended = { ...release.recommended!, companions: ["cudart.zip"] };
  return overview;
}

/** Variante sin paquete recomendado por el eje de hardware, sin tarjetas
 *  NVIDIA detectadas (`conclusive` decide si se puede afirmar). */
function hardwareRejected(engineId: string, conclusive: boolean): CompatibilityOverviewDto {
  const overview = compat(0, engineId);
  for (const release of overview.releases) {
    release.recommended = null;
    for (const asset of release.assets) {
      if (asset.hardware !== null) {
        asset.status = "incompatible";
        asset.hardware = { status: "incompatible", detail: ui("common.data.literal", { text: "Hardware: no cumple." }) };
      }
    }
  }
  overview.facts.gpus = [];
  overview.facts.nvidiaDetectionConclusive = conclusive;
  return overview;
}

function installation(
  engineId: string,
  version: string,
  source: EngineInstallationDto["source"] = "appInstallation",
): EngineInstallationDto {
  return {
    id: `inst-${engineId}-${version}`,
    engineId,
    exePath: `C:\\ficticio\\engines\\${engineId}\\${version}\\bin\\${engineId}.exe`,
    version,
    versionBasis: "known",
    platform: "windows",
    verification: "exeExists",
    compatibility: "unknown",
    source,
  };
}

function catalogReport(engineId: string) {
  const fetched = catalogFetched ? 1_700_000_000_000 : null;
  return {
    engineId,
    fetchedAtMs: fetched,
    lastAttemptMs: fetched,
    stale: false,
    outdated: fetched === null,
    truncated: false,
    skippedReleases: 0,
    skippedAssets: 0,
    error: null,
    releases: catalogReleases,
    localScan: null,
    updates: [],
  };
}

function missingCheck(guidance: string) {
  return {
    ...structuredClone(dependenciesGolden.reports[0]!.checks[0]!),
    status: "missing",
    guidance: ui("common.data.literal", { text: guidance }),
  };
}

function dependencyReports(exePaths: string[]) {
  const template = dependenciesGolden.reports[0];
  return {
    reports: exePaths.map((exePath) => {
      const state = dependencyState[exePath] ?? { ready: true, appManaged: true };
      return {
        ...structuredClone(template),
        exePath,
        appManaged: state.appManaged,
        ready: state.ready,
        pendingCount: state.ready ? 0 : 1,
        checks: missingGuidanceText === null ? [] : [missingCheck(missingGuidanceText)],
      };
    }),
    searchNotes: [],
  };
}

function strataServiceStatus(): StrataServiceStatusDto {
  return {
    state: currentStatus.state,
    generation: currentStatus.generation,
    engine: currentStatus.active ? "basalt" : null,
    profileId: currentStatus.profileId,
    pid: currentStatus.pid,
    exitCode: null,
    uptimeMs: null,
    lastError: null,
    lifecycle: null,
    failure: null,
    startingDetail: null,
  };
}

function managedServiceStatus(): ManagedEngineStatusDto {
  return {
    present: currentStatus.active,
    state: currentStatus.state,
    generation: currentStatus.active ? currentStatus.generation : null,
    profileId: currentStatus.profileId,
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
  };
}

function installScript(): void {
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "supervisor_status":
        return currentStatus;
      case "supervisor_stop":
        currentStatus = stoppedStatus();
        return currentStatus;
      case "profiles_list":
        return basaltProfiles;
      case "strata_profiles_list":
        return strataProfiles;
      case "managed_service_status":
        return managedStatus ?? managedServiceStatus();
      case "strata_service_status":
        return strataStatus ?? strataServiceStatus();
      case "engines_list":
        return engines();
      case "engine_card_fit":
        return cardFits;
      case "llama_versions":
        return versions;
      case "engine_installations_scan":
        return {
          installations,
          warnings: [],
          scannedAtMs: 1_700_000_000_000,
          truncated: false,
        };
      case "engine_installation_dependencies":
        return dependencyReports((args?.exePaths as string[] | undefined) ?? []);
      case "engine_catalog_get":
      case "engine_catalog_refresh": {
        const engineId = String(args?.engineId);
        if (answers !== null) {
          const fetched =
            command === "engine_catalog_refresh" &&
            (await new Promise<boolean>((resolve) => answers!.set(engineId, resolve)));
          return { ...catalogReport(engineId), fetchedAtMs: fetched ? 1_700_000_000_000 : null, outdated: !fetched };
        }
        if (slowCatalog !== null) {
          if (command === "engine_catalog_refresh") {
            await new Promise((resolve) => setTimeout(resolve, 40));
            slowCatalog.set(engineId, true);
          }
          const report = catalogReport(engineId);
          const fetched = slowCatalog.get(engineId) === true ? 1_700_000_000_000 : null;
          return { ...report, fetchedAtMs: fetched, lastAttemptMs: fetched, outdated: fetched === null };
        }
        return catalogReport(engineId);
      }
      case "engine_compatibility": {
        const overview = compatibility[String(args?.engineId)];
        if (overview === undefined) throw new Error("sin compatibilidad guionizada");
        return overview;
      }
      case "paths_check":
        return pathIssues;
      // «Iniciar…» de cada perfil (T6, fase 3) lo comprueba al desplegarlo;
      // aquí no se prueba esa comprobación (está en `profileLaunch.test.tsx`).
      case "profiles_validate":
        return { ok: true, issues: [] };
      case "strata_model_catalog":
        if (strataCatalog === null) throw new Error("sin catálogo guionizado");
        return strataCatalog;
      case "engine_install":
        if (installOutcome === null) throw new Error("instalación no guionizada");
        return installOutcome();
      case "engine_install_status":
        return { inProgress: false, engineId: null, version: null, startedAtMs: null, progress: null };
      case "engine_prepare_status":
        return { inProgress: false, installationId: null, startedAtMs: null, progress: null };
      case "strata_profiles_delete": {
        const id = String(args?.id);
        const removed = (strataProfiles as typeof STRATA_PROFILE[]).find(
          (envelope) => envelope.profile.id === id,
        );
        strataProfiles = strataProfiles.filter((envelope) => envelope !== removed);
        return removed ?? null;
      }
      case "managed_run_logs":
        return {
          generation: 4,
          records: [
            {
              sequence: 7,
              timestampMs: 1_700_000_000_000,
              generation: 4,
              source: "stderr",
              severity: "error",
              message: "no se pudo abrir el modelo",
              truncated: false,
            },
          ],
          recordsInBuffer: 1,
          snapshotCapped: false,
          bufferDiscontinuity: false,
          droppedRecords: 0,
          clearedRecords: 0,
          truncatedRecords: 0,
        };
      case "managed_run_diagnostics":
        return {
          generation: 4,
          findings: [],
          recordsAnalyzed: 1,
          recordsInBuffer: 1,
          snapshotCapped: false,
          bufferDiscontinuity: false,
          droppedRecords: 0,
          clearedRecords: 0,
          truncatedRecords: 0,
        };
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
}

function setMode(userMode: "simple" | "advanced"): void {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false }),
  );
}

function mountStudio(userMode: "simple" | "advanced" = "simple") {
  setMode(userMode);
  const navigate = vi.fn();
  render(
    <StrictMode>
      <PreferencesProvider>
        <EngineStatusProvider>
          <SupervisorStatusProvider>
            <ManagedEngineStatusProvider>
              <EngineStudio navigate={navigate} />
            </ManagedEngineStatusProvider>
          </SupervisorStatusProvider>
        </EngineStatusProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  return navigate;
}

function Cards() {
  const offers = useEngineOffers();
  return <EnginePanel offers={offers} choice={useEngineChoice(offers.rows)} />;
}

function mountCards() {
  setMode("simple");
  render(
    <StrictMode>
      <PreferencesProvider>
        <Cards />
      </PreferencesProvider>
    </StrictMode>,
  );
}

function calls(command: string): Array<Record<string, unknown> | undefined> {
  return invokeMock.mock.calls
    .filter(([name]) => name === command)
    .map(([, args]) => args as Record<string, unknown> | undefined);
}

/** Botones de «Resumen» de un motor (las pestañas no son botones). */
function actions(name: string): string[] {
  return within(engineRow(name))
    .queryAllByRole("button")
    .map((button) => button.textContent ?? "");
}

function openTab(panel: HTMLElement, name: string): void {
  fireEvent.click(within(panel).getByRole("tab", { name }));
}

/** Panel del motor elegido, cuando ya se leyeron los motores. */
async function panelReady(): Promise<HTMLElement> {
  await screen.findByRole("combobox", { name: /^(Motor|Engine)$/ });
  return document.querySelector<HTMLElement>(".law-engines__row")!;
}

/** Lo que está en marcha. */
function runningCard(): HTMLElement {
  return screen.getByRole("region", { name: "En marcha" });
}

/** Panel de un motor: lo elige en el desplegable si se está mirando otro. */
function engineRow(name: string): HTMLElement {
  const select = screen.getByRole<HTMLSelectElement>("combobox", { name: /^(Motor|Engine)$/ });
  const id = name.toLowerCase().replace(".", "-");
  expect([...select.options].map((option) => option.value)).toContain(id);
  if (select.value !== id) fireEvent.change(select, { target: { value: id } });
  return screen.getByRole("group", { name });
}

beforeEach(() => {
  localStorage.clear();
  currentStatus = stoppedStatus();
  basaltProfiles = [];
  strataProfiles = [];
  managedStatus = null;
  strataStatus = null;
  installations = [];
  versions = { installed: [], models: [] };
  dependencyState = {};
  compatibility = {
    basalt: compat(0, "basalt"),
    strata: compat(0, "strata"),
    "llama-cpp": llamaCompat(),
  };
  catalogFetched = true;
  slowCatalog = null;
  answers = null;
  missingGuidanceText = null;
  cardFits = [];
  catalogReleases = [];
  pathIssues = [];
  installOutcome = null;
  engines = () => enginesListGolden;
  strataCatalog = null;
  invokeMock.mockReset();
  installScript();
});

afterEach(async () => {
  cleanup();
  // Ninguna pregunta queda en el aire para la prueba siguiente.
  for (const answer of answers?.values() ?? []) answer(false);
  await new Promise((resolve) => setTimeout(resolve));
});

/* ─────────────────────────── Composición ─────────────────────────── */

describe("Motores en Sencillo", () => {
  it("parado: el panel del motor y el asistente, sin «Tu motor», nada de Avanzado ni jerga", async () => {
    mountStudio("simple");
    await waitFor(() => expect(screen.getByText("Configurar y arrancar")).toBeTruthy());
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    expect(engineRow("Strata")).toBeTruthy();
    expect(screen.queryByText(/Tu motor/)).toBeNull();
    expect(screen.queryByRole("region", { name: "En marcha" })).toBeNull();

    for (const advanced of [
      "Conexión con el motor externo",
      "Supervisor de procesos",
      "Motor gestionado (esta app)",
      "Modelos cargados",
      "Este equipo",
      "Perfiles",
      "Perfiles guardados",
    ]) {
      expect(screen.queryByText(advanced)).toBeNull();
    }
    // Sin jerga en lo que se ve.
    const text = document.body.textContent ?? "";
    expect(text).not.toMatch(/\bKV\b|puerto|venv|\bserve\b|run config|jsonl|\bfeed\b|supervisor/i);
  });

  it.each(["basalt", "strata"] as const)("«Versiones» de %s tampoco tiene jerga", async (id) => {
    installations = [installation(id, "0.7.1"), installation(id, "0.6.2")];
    mountStudio("simple");
    const name = id === "basalt" ? "Basalt" : "Strata";
    await waitFor(() => expect(engineRow(name)).toBeTruthy());
    openTab(engineRow(name), "Versiones");
    await waitFor(() => expect(screen.getByText(`Versiones de ${name}`)).toBeTruthy());
    await waitFor(() => expect(screen.getByText("Compatibilidad con este equipo")).toBeTruthy());
    const shown = engineRow(name).textContent ?? "";
    expect(T2_SIMPLE_JARGON.exec(shown)).toBeNull();
    expect(CHAT_JARGON.exec(shown)).toBeNull();
    for (const node of engineRow(name).querySelectorAll("[title]")) {
      expect(T2_SIMPLE_JARGON.exec(node.getAttribute("title") ?? "")).toBeNull();
    }
  });
});

/* ─────────────────────────── Avanzado ─────────────────────────── */

// T1.8 (ajuste 13): la sección «Conexión con un Basalt externo» se retira
// de la interfaz a petición del usuario; las pruebas que la esperaban
// (sección, «Solo Basalt», su tarjeta al abrir todo) pasan a comprobar
// que NO aparece.
// T6 (1b): «Instalaciones locales» y «Catálogo de versiones» pasan a la
// pestaña «Versiones» de cada motor.
// T6 (fase 3): «Este equipo» y «Supervisor y diagnóstico» pasan a Sistema
// (sus pruebas, a `system/__tests__`); aquí se comprueba que ya no están.
// T6 (selector de motor): la sección plegable «Perfiles» pasa a pestaña del
// motor. Ya no se recuerda abierta: se entra siempre por «Resumen», que dice
// qué conviene hacer; lo que se recuerda es el motor.
const MOVED_TO_SYSTEM = [
  "Este equipo",
  "Supervisor de procesos",
  "Motor gestionado (esta app)",
  "Modelos cargados",
  "Registros de la ejecución",
];

describe("Motores en Avanzado", () => {
  it("entra por «Resumen»; lo de las otras pestañas no se monta hasta abrirlas", async () => {
    mountStudio("advanced");
    const panel = await panelReady();
    expect(within(panel).getAllByRole("tab").map((tab) => tab.textContent)).toEqual([
      "Resumen",
      "Versiones",
      "Perfiles",
    ]);
    expect(within(panel).getByRole("tab", { name: "Resumen" }).getAttribute("aria-selected")).toBe("true");
    // La conexión con un Basalt externo ya no se ofrece (ajuste 13).
    expect(screen.queryByText("Conexión con un Basalt externo")).toBeNull();
    expect(screen.queryByText("Solo Basalt")).toBeNull();
    for (const card of ["Versiones de Basalt", "Perfiles guardados", "Crear o editar un perfil", ...MOVED_TO_SYSTEM]) {
      expect(screen.queryByText(card, { selector: ".law-card__title" })).toBeNull();
    }
    expect(calls("strata_profiles_list").length).toBeGreaterThan(0); // La cabecera sí lee
  });

  it("en las pestañas sigue accesible todo lo de antes", async () => {
    mountStudio("advanced");
    await panelReady();
    openTab(engineRow("Basalt"), "Versiones");
    await waitFor(() =>
      expect(screen.getByText("Versiones de Basalt", { selector: ".law-card__title" })).toBeTruthy(),
    );
    openTab(engineRow("Basalt"), "Perfiles");
    await waitFor(() =>
      expect(screen.getByText("Perfiles guardados", { selector: ".law-card__title" })).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole("button", { name: "Nuevo perfil" }));
    await waitFor(() =>
      expect(screen.getByText("Crear o editar un perfil", { selector: ".law-card__title" })).toBeTruthy(),
    );
    // Lo que pasó a Sistema no se repite aquí, ni aparece la conexión externa.
    for (const card of MOVED_TO_SYSTEM) {
      expect(screen.queryByText(card, { selector: ".law-card__title" })).toBeNull();
    }
    expect(screen.queryByText("Conexión con el motor externo")).toBeNull();
  });

  // Los registros están en Sistema › Registros (`systemPage.test.tsx`).
  it("Motores ya no lee los registros, ni con las secciones antiguas recordadas", async () => {
    localStorage.setItem(
      "law.engineStudio.openSections.v1",
      JSON.stringify(["installations", "catalog", "machine", "supervisor", "profiles"]),
    );
    mountStudio("advanced");
    await panelReady();
    await waitFor(() => expect(calls("strata_profiles_list").length).toBeGreaterThan(0));
    expect(screen.queryByText("Registros de la ejecución")).toBeNull();
    expect(calls("managed_run_logs")).toHaveLength(0);
  });

  it("un perfil a medio escribir no se pierde al mirar otra pestaña u otro motor", async () => {
    mountStudio("advanced");
    await panelReady();
    openTab(engineRow("Basalt"), "Perfiles");
    fireEvent.click(await screen.findByRole("button", { name: "Nuevo perfil" }));
    const name = () => screen.getByRole<HTMLInputElement>("textbox", { name: /^Nombre del perfil/ });
    await waitFor(() => expect(name()).toBeTruthy());
    fireEvent.change(name(), { target: { value: "A medias" } });
    openTab(engineRow("Basalt"), "Resumen");
    expect(screen.queryByRole("textbox", { name: /^Nombre del perfil/ })).toBeNull();
    engineRow("Strata");
    openTab(engineRow("Basalt"), "Perfiles");
    expect(name().value).toBe("A medias");
  });

  // T1.8 (ajuste 12): «Perfiles de Strata» se sustituye por «Perfiles
  // guardados» (los dos motores en una lista compacta). Lo que comprobaba
  // aquella prueba —listado y eliminar solo tras confirmar— se mantiene.
  it("«Perfiles guardados»: una línea por perfil, los de la app y aparte los externos, sin redundancia, detalle plegado y eliminar tras confirmar", async () => {
    basaltProfiles = [{ ...FULL_BASALT_PROFILE, origin: "external" }];
    strataProfiles = [{ ...INKLING_PROFILE, origin: "app" }];
    strataCatalog = strataCatalogGolden;
    installations = [STRATA_INSTALLATION];
    const usedAt = new Date(2026, 11, 13, 9, 30, 0).getTime();
    localStorage.setItem(
      PROFILE_USAGE_STORAGE_KEY,
      JSON.stringify({ "strata:perfil-inkling": usedAt }),
    );
    mountStudio("advanced");
    openTab((await panelReady(), engineRow("Strata")), "Perfiles");
    const card = (await screen.findByText("Perfiles guardados", {
      selector: ".law-card__title",
    })).closest(".law-profiles-overview") as HTMLElement;

    const strataGroup = within(card).getByRole("region", { name: "Creados por la app" });
    await waitFor(() =>
      expect(within(strataGroup).getByText("Inkling-2-Mini GSQ-RCO-IQ3_S")).toBeTruthy(),
    );
    expect(
      within(strataGroup).getByText(
        `32.768 tokens · Strata 0.2.29 · usado ${formatDateTime(usedAt)}`,
      ),
    ).toBeTruthy();
    expect(within(card).getByRole("region", { name: "Externos" }).textContent).toContain("No hay ninguno.");
    // Los de Basalt están en Basalt, no aquí.
    expect(card.textContent).not.toMatch(/Basalt|qwen/);
    expect(card.textContent).not.toMatch(/Strata · Strata/);

    // Detalle plegado: identificador y rutas solo al desplegar.
    expect(within(card).queryByText("perfil-inkling")).toBeNull();
    const line = within(strataGroup).getByRole("button", { name: /Inkling-2-Mini GSQ-RCO-IQ3_S/ });
    expect(line.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(line);
    expect(within(card).getByText("perfil-inkling")).toBeTruthy();
    expect(within(card).getByText("C:\\ficticio\\Strata\\hy4.json")).toBeTruthy();

    fireEvent.click(within(card).getByRole("button", { name: /Eliminar…/ }));
    expect(calls("strata_profiles_delete")).toHaveLength(0);
    fireEvent.click(within(card).getByRole("button", { name: "Sí, eliminar" }));
    await waitFor(() => expect(calls("strata_profiles_delete")).toEqual([{ id: "perfil-inkling" }]));
    await waitFor(() =>
      expect(within(strataGroup).getByText(/Todavía no hay ninguno/)).toBeTruthy(),
    );
  });

  it("los perfiles externos de Basalt, en Basalt", async () => {
    basaltProfiles = [{ ...FULL_BASALT_PROFILE, origin: "external" }];
    strataProfiles = [{ ...INKLING_PROFILE, origin: "app" }];
    mountStudio("advanced");
    openTab((await panelReady(), engineRow("Basalt")), "Perfiles");
    const external = await screen.findByRole("region", { name: "Externos" });
    expect(await within(external).findByText("qwen")).toBeTruthy();
    expect(within(external).getByText(/16\.384 tokens · Basalt · sin uso registrado/)).toBeTruthy();
    expect(external.closest(".law-profiles-overview")!.textContent).not.toMatch(/Basalt · Basalt|Strata/);
  });

  it("un perfil sin procedencia reconocible va a «Externos»: no se da por nuestro (T6)", async () => {
    strataProfiles = [STRATA_PROFILE, { ...INKLING_PROFILE, origin: "otro" }];
    mountStudio("advanced");
    openTab((await panelReady(), engineRow("Strata")), "Perfiles");
    const external = await screen.findByRole("region", { name: "Externos" });
    await waitFor(() => expect(within(external).getAllByRole("listitem")).toHaveLength(2));
    expect(
      within(screen.getByRole("region", { name: "Creados por la app" })).queryAllByRole("listitem"),
    ).toHaveLength(0);
  });

  it("«Añadir motor o modelo externo…» abre un perfil nuevo en el editor y le da el foco", async () => {
    basaltProfiles = [{ ...FULL_BASALT_PROFILE, origin: "app" }];
    mountStudio("advanced");
    openTab((await panelReady(), engineRow("Basalt")), "Perfiles");
    const external = await screen.findByRole("region", { name: "Externos" });
    fireEvent.click(within(external).getByRole("button", { name: "Añadir motor o modelo externo…" }));
    await screen.findByRole("textbox", { name: "Ejecutable del motor (basalt.exe)" });
    // En blanco: no el perfil guardado.
    expect(screen.queryByDisplayValue("C:\\ficticio\\modelos\\qwen.basalt")).toBeNull();
    expect(document.activeElement?.contains(
      screen.getByText("Crear o editar un perfil", { selector: ".law-card__title" }),
    )).toBe(true);
    expect(calls("profiles_save")).toHaveLength(0);
  });

  it("al desplegar un perfil de Basalt avisa de los archivos que ya no están", async () => {
    basaltProfiles = [{ ...FULL_BASALT_PROFILE, origin: "external" }];
    pathIssues = [
      {
        target: "modelPath",
        code: "missing",
        path: "C:\\ficticio\\modelos\\qwen.basalt",
        message: ui("common.data.literal", { text: "No existe el modelo." }),
      },
    ];
    mountStudio("advanced");
    openTab((await panelReady(), engineRow("Basalt")), "Perfiles");
    const external = await screen.findByRole("region", { name: "Externos" });
    fireEvent.click(await within(external).findByRole("button", { name: /^qwen/ }));
    expect((await within(external).findByRole("alert")).textContent).toContain("No existe el modelo.");
  });

  it("«Quitar perfiles repetidos» confirma qué borra y nunca borra el último usado (ajuste 11)", async () => {
    const copy = (id: string, createdAtMs: number) => ({
      ...INKLING_PROFILE,
      createdAtMs,
      profile: { ...INKLING_PROFILE.profile, id, name: `${INKLING_PROFILE.profile.name} (${id})` },
    });
    strataProfiles = [copy("inkling-a", 1), copy("inkling-b", 2), copy("inkling-c", 3), STRATA_PROFILE];
    localStorage.setItem(
      LAST_LAUNCH_STORAGE_KEY,
      JSON.stringify({ engine: "strata", profileId: "inkling-b" }),
    );
    mountStudio("advanced");
    openTab((await panelReady(), engineRow("Strata")), "Perfiles");
    const button = await screen.findByRole("button", { name: "Quitar perfiles repetidos" });
    fireEvent.click(button);
    const plan = screen.getByRole("group", { name: "Confirmar quitar perfiles repetidos" });
    expect(within(plan).getByText(/se borrarán estos 2 perfiles repetidos/i)).toBeTruthy();
    // Se conserva el último usado; se listan los que se borran.
    const item = within(plan).getByRole("listitem");
    expect(item.textContent).toMatch(/se conserva inkling-b; se borran inkling-a, inkling-c\./);
    expect(calls("strata_profiles_delete")).toHaveLength(0);

    fireEvent.click(within(plan).getByRole("button", { name: "Sí, quitar 2" }));
    await waitFor(() =>
      expect(calls("strata_profiles_delete")).toEqual([{ id: "inkling-a" }, { id: "inkling-c" }]),
    );
    await waitFor(() => expect(screen.getByText("Se quitaron 2 perfiles repetidos.")).toBeTruthy());
    // Sin repetidos ya no se ofrece.
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Quitar perfiles repetidos" })).toBeNull(),
    );
    expect((strataProfiles as (typeof STRATA_PROFILE)[]).map((envelope) => envelope.profile.id)).toEqual([
      "inkling-b",
      "perfil-strata",
    ]);
  });
});

/* ─────────────────────────── En marcha ─────────────────────────── */

describe("lo que está en marcha", () => {
  it("con Basalt listo muestra Basalt, su modelo y «Listo», y nada de Strata", async () => {
    basaltProfiles = [BASALT_PROFILE];
    strataProfiles = [STRATA_PROFILE];
    currentStatus = supervisorStatus({
      state: "ready",
      active: true,
      generation: 3,
      profileId: "perfil-basalt",
      pid: 700,
    });
    managedStatus = {
      ...managedServiceStatus(),
      engine: "basalt",
      identity: "verified",
      serviceVerified: true,
      httpStatus: 200,
      port: 8080,
      url: "http://127.0.0.1:8080",
      models: [
        {
          id: "qwen",
          created: 1795899167,
          ownedBy: "basalt",
          status: "loaded",
          asleep: false,
          contextTokens: 32768,
          inputModalities: ["text"],
          outputModalities: ["text"],
        },
      ],
    };
    const navigate = mountStudio("simple");
    await waitFor(() => expect(within(runningCard()).getByText("Basalt")).toBeTruthy());
    const card = runningCard();
    expect(within(card).getByText("qwen")).toBeTruthy();
    await waitFor(() => expect(within(card).getByText("Listo")).toBeTruthy());
    expect(within(card).queryByText(/Strata|SQ-10/)).toBeNull();
    // El asistente cede con un motor en marcha.
    expect(screen.queryByText("Configurar y arrancar")).toBeNull();
    fireEvent.click(within(card).getByRole("button", { name: /Abrir chat/ }));
    expect(navigate).toHaveBeenCalledWith("playground");
    // El último perfil queda recordado con su motor.
    await waitFor(() =>
      expect(JSON.parse(localStorage.getItem(LAST_LAUNCH_STORAGE_KEY) ?? "null")).toEqual({
        engine: "basalt",
        profileId: "perfil-basalt",
      }),
    );
  });

  it("con Basalt cargando el modelo (lo declara su API) muestra «Cargando el modelo…»", async () => {
    basaltProfiles = [BASALT_PROFILE];
    currentStatus = supervisorStatus({
      state: "ready",
      active: true,
      generation: 3,
      profileId: "perfil-basalt",
      pid: 700,
    });
    managedStatus = {
      ...managedServiceStatus(),
      engine: "basalt",
      identity: "verified",
      serviceVerified: true,
      httpStatus: 200,
      port: 8080,
      url: "http://127.0.0.1:8080",
      models: [
        {
          id: "qwen",
          created: 1795899167,
          ownedBy: "basalt",
          status: "loading",
          asleep: false,
          contextTokens: 32768,
          inputModalities: ["text"],
          outputModalities: ["text"],
        },
      ],
    };
    mountStudio("simple");
    await waitFor(() =>
      expect(within(runningCard()).getByText("Cargando el modelo…")).toBeTruthy(),
    );
  });

  it("con Strata arrancando y cargando el modelo muestra Strata y «Cargando el modelo…», y nada de Basalt", async () => {
    basaltProfiles = [BASALT_PROFILE];
    strataProfiles = [STRATA_PROFILE];
    currentStatus = supervisorStatus({
      state: "starting",
      active: true,
      generation: 4,
      profileId: "perfil-strata",
      pid: 800,
    });
    strataStatus = {
      state: "starting",
      generation: 4,
      engine: "strata",
      profileId: "perfil-strata",
      pid: 800,
      exitCode: null,
      uptimeMs: null,
      lastError: null,
      lifecycle: {
        events: [{ event: "starting", profile: "hy4-flash", modelId: "hy4-flash-sq10", pid: 800 }],
        garbageLines: 0,
        truncatedLines: 0,
      },
      failure: null,
      startingDetail: "loadingModel",
    };
    mountStudio("simple");
    await waitFor(() => expect(within(runningCard()).getByText("Strata")).toBeTruthy());
    const card = runningCard();
    await waitFor(() => expect(within(card).getByText("Cargando el modelo…")).toBeTruthy());
    expect(within(card).getByText("hy4-flash-sq10")).toBeTruthy();
    expect(within(card).queryByText(/Basalt|qwen/)).toBeNull();
  });

  it("con Strata en marcha el modelo sale con su etiqueta del catálogo, no con el identificador", async () => {
    strataProfiles = [INKLING_PROFILE];
    strataCatalog = strataCatalogGolden;
    installations = [STRATA_INSTALLATION];
    currentStatus = supervisorStatus({
      state: "ready",
      active: true,
      generation: 6,
      profileId: "perfil-inkling",
      pid: 900,
    });
    strataStatus = {
      ...strataServiceStatus(),
      engine: "strata",
      lifecycle: {
        events: [
          {
            event: "starting",
            profile: "inkling-2-mini",
            modelId: "inkling-2-mini-gsq-rco-iq3_s",
            pid: 900,
          },
        ],
        garbageLines: 0,
        truncatedLines: 0,
      },
    };
    mountStudio("simple");
    await waitFor(() =>
      expect(within(runningCard()).getByText("Inkling-2-Mini GSQ-RCO-IQ3_S")).toBeTruthy(),
    );
    expect(within(runningCard()).getByText("Strata 0.2.29")).toBeTruthy();
    expect(within(runningCard()).queryByText(/inkling-2-mini-gsq-rco-iq3_s/)).toBeNull();
    // La ejecución observada queda anotada como «última vez usado».
    const usage = JSON.parse(localStorage.getItem(PROFILE_USAGE_STORAGE_KEY) ?? "{}");
    expect(typeof usage["strata:perfil-inkling"]).toBe("number");
  });

  it("sin catálogo ni perfil conocido se muestra el identificador que declara Strata, sin inventar", async () => {
    strataProfiles = [];
    currentStatus = supervisorStatus({
      state: "ready",
      active: true,
      generation: 6,
      profileId: "perfil-desconocido",
      pid: 900,
    });
    strataStatus = {
      ...strataServiceStatus(),
      engine: "strata",
      lifecycle: {
        events: [
          { event: "starting", profile: null, modelId: "inkling-2-mini-gsq-rco-iq3_s", pid: 900 },
        ],
        garbageLines: 0,
        truncatedLines: 0,
      },
    };
    mountStudio("simple");
    await waitFor(() =>
      expect(within(runningCard()).getByText("inkling-2-mini-gsq-rco-iq3_s")).toBeTruthy(),
    );
    // Sin instalación del perfil: el motor sin versión.
    expect(within(runningCard()).getByText("Strata")).toBeTruthy();
  });

  it("con Strata arrancando sin subestado muestra «Arrancando…»", async () => {
    strataProfiles = [STRATA_PROFILE];
    currentStatus = supervisorStatus({
      state: "starting",
      active: true,
      generation: 4,
      profileId: "perfil-strata",
      pid: 800,
    });
    strataStatus = {
      ...strataServiceStatus(),
      engine: "strata",
      startingDetail: null,
    };
    mountStudio("simple");
    await waitFor(() => expect(within(runningCard()).getByText("Strata")).toBeTruthy());
    expect(within(runningCard()).getByText("Arrancando…")).toBeTruthy();
    // El modelo sale del perfil cuando el ciclo de vida aún no lo dijo.
    expect(within(runningCard()).getByText("SQ-10")).toBeTruthy();
  });

  it("parado con un último perfil que existe no sale nada, y el asistente se abre y se cierra", async () => {
    strataProfiles = [INKLING_PROFILE];
    strataCatalog = strataCatalogGolden;
    installations = [STRATA_INSTALLATION];
    localStorage.setItem(
      LAST_LAUNCH_STORAGE_KEY,
      JSON.stringify({ engine: "strata", profileId: "perfil-inkling" }),
    );
    mountStudio("simple");
    const configure = await screen.findByRole("button", { name: "Configurar un modelo con Strata" });
    expect(screen.queryByText("Configurar y arrancar")).toBeNull();
    expect(screen.queryByRole("region", { name: "En marcha" })).toBeNull();
    fireEvent.click(configure);
    await waitFor(() => expect(screen.getByText("Configurar y arrancar")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Configurar un modelo con Strata" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Cerrar el asistente" }));
    await waitFor(() => expect(screen.queryByText("Configurar y arrancar")).toBeNull());
    expect(screen.getByRole("button", { name: "Configurar un modelo con Strata" })).toBeTruthy();
    // El que ofrece el Chat sigue siendo ese.
    expect(JSON.parse(localStorage.getItem(LAST_LAUNCH_STORAGE_KEY) ?? "null")).toEqual({
      engine: "strata",
      profileId: "perfil-inkling",
    });
  });

  it("durante una ejecución NO olvida el perfil en marcha aunque las listas aún no lo tengan", async () => {
    // El asistente de Strata crea el perfil sin avisar: mientras corre, la
    // lista leída puede no contenerlo todavía. El recuerdo debe sobrevivir
    // (si no, tras «Detener» el Chat no sabría cuál ofrecer).
    strataProfiles = [];
    currentStatus = supervisorStatus({
      state: "ready",
      active: true,
      generation: 4,
      profileId: "perfil-strata",
      pid: 800,
    });
    strataStatus = { ...strataServiceStatus(), engine: "strata" };
    mountStudio("simple");
    await waitFor(() => expect(within(runningCard()).getByText("Strata")).toBeTruthy());
    await waitFor(() =>
      expect(JSON.parse(localStorage.getItem(LAST_LAUNCH_STORAGE_KEY) ?? "null")).toEqual({
        engine: "strata",
        profileId: "perfil-strata",
      }),
    );
    // Las relecturas terminan (la de la ejecución incluida) y sigue ahí.
    await waitFor(() => expect(calls("strata_profiles_list").length).toBeGreaterThanOrEqual(2));
    expect(JSON.parse(localStorage.getItem(LAST_LAUNCH_STORAGE_KEY) ?? "null")).toEqual({
      engine: "strata",
      profileId: "perfil-strata",
    });
  });

  it("un último perfil que ya no existe se olvida, y sale el asistente", async () => {
    localStorage.setItem(
      LAST_LAUNCH_STORAGE_KEY,
      JSON.stringify({ engine: "basalt", profileId: "perfil-borrado" }),
    );
    mountStudio("simple");
    await waitFor(() => expect(screen.getByText("Configurar y arrancar")).toBeTruthy());
    // Es la única salida: no se puede cerrar.
    expect(screen.queryByRole("button", { name: "Cerrar el asistente" })).toBeNull();
    await waitFor(() => expect(localStorage.getItem(LAST_LAUNCH_STORAGE_KEY)).toBeNull());
  });
});

/* ────────────── El motor elegido ────────────── */

describe("elegir motor", () => {
  const picker = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Motor" });

  it("un desplegable con el estado de los demás; debajo, solo lo del elegido", async () => {
    installations = [installation("basalt", "0.7.1")];
    mountCards();
    await panelReady();
    expect([...picker().options].map((option) => option.text)).toEqual([
      "Basalt",
      "Strata · No instalado",
      "llama.cpp · No instalado",
    ]);
    expect(actions("Basalt")).toEqual([]);
    expect(screen.queryByRole("button", { name: "Instalar Strata 0.7.1" })).toBeNull();
    fireEvent.change(picker(), { target: { value: "strata" } });
    expect([...picker().options].map((option) => option.text)).toEqual([
      "Basalt · Listo",
      "Strata",
      "llama.cpp · No instalado",
    ]);
    expect(actions("Strata")).toEqual(["Instalar Strata 0.7.1"]);
  });

  it("de partida: el último que se arrancó, el instalado o el que este equipo admite", async () => {
    // Nada instalado y Basalt no compatible: Strata.
    compatibility.basalt = hardwareRejected("basalt", true);
    mountCards();
    await panelReady();
    expect(picker().value).toBe("strata");
    cleanup();
    // Basalt instalado (aunque no sea compatible) gana.
    installations = [installation("basalt", "0.7.1")];
    mountCards();
    await panelReady();
    expect(picker().value).toBe("basalt");
    cleanup();
    localStorage.setItem(LAST_LAUNCH_STORAGE_KEY, JSON.stringify({ engine: "strata", profileId: "x" }));
    mountCards();
    await panelReady();
    expect(picker().value).toBe("strata");
  });

  it("recuerda el elegido; si ya no existe, vuelve al de partida", async () => {
    installations = [installation("basalt", "0.7.1")];
    mountCards();
    await panelReady();
    expect(picker().value).toBe("basalt");
    fireEvent.change(picker(), { target: { value: "strata" } });
    cleanup();
    mountCards();
    await panelReady();
    expect(picker().value).toBe("strata");
    cleanup();
    localStorage.setItem("law.engineStudio.engine.v1", "retirado");
    mountCards();
    await panelReady();
    expect(picker().value).toBe("basalt");
  });

  it("lo pendiente de otro motor se avisa y lleva a su «Resumen»", async () => {
    installations = [installation("basalt", "0.7.1"), installation("strata", "0.6.2")];
    mountCards();
    const panel = await panelReady();
    expect(picker().value).toBe("basalt");
    openTab(panel, "Versiones");
    const others = screen.getByRole("list", { name: "Pendiente en otros motores" });
    expect(others.textContent).toContain("Strata: Hay una versión nueva");
    fireEvent.click(within(others).getByRole("button", { name: "Ver Strata" }));
    expect(picker().value).toBe("strata");
    expect(actions("Strata")).toEqual(["Actualizar a 0.7.1"]);
    // Basalt está listo: nada que avisar.
    expect(screen.queryByRole("list", { name: "Pendiente en otros motores" })).toBeNull();
  });

  it("al día solo lo dice si se pudo consultar", async () => {
    installations = [installation("basalt", "0.7.1")];
    mountCards();
    await panelReady();
    expect(within(engineRow("Basalt")).getByText("No hay una versión más nueva para tu equipo.")).toBeTruthy();
    cleanup();
    catalogFetched = false;
    mountCards();
    await panelReady();
    expect(screen.queryByText("No hay una versión más nueva para tu equipo.")).toBeNull();
    expect(screen.getByText("No se pudo consultar si hay una versión más nueva.")).toBeTruthy();
  });
});

describe("sin esperar a Internet", () => {
  const picker = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Motor" });
  const UPDATE = "Buscando si hay una versión más nueva…";
  const OFFER = "Buscando qué versión ofrecerte…";

  it("lo instalado sale enseguida, se pregunta por los tres a la vez y cada uno se completa al llegar", async () => {
    answers = new Map();
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    const panel = await panelReady();
    expect(within(panel).getByText("Listo")).toBeTruthy();
    expect(within(panel).getByText("versión 0.6.2")).toBeTruthy();
    expect(within(panel).getByText(UPDATE)).toBeTruthy();
    expect([...picker().options].map((option) => option.text)).toEqual([
      "Basalt",
      "Strata · No instalado",
      "llama.cpp · No instalado",
    ]);
    await waitFor(() => expect([...answers!.keys()].sort()).toEqual(["basalt", "llama-cpp", "strata"]));
    // La de Basalt, sin que hayan contestado las otras dos.
    answers.get("basalt")!(true);
    await waitFor(() => expect(actions("Basalt")).toEqual(["Actualizar a 0.7.1"]));
    expect(screen.queryByText(UPDATE)).toBeNull();
    engineRow("Strata");
    expect(screen.getByText(OFFER)).toBeTruthy();
  });

  it("de uno sin instalar no se dice que no haya versión hasta saberlo", async () => {
    answers = new Map();
    installations = [installation("basalt", "0.7.1")];
    mountCards();
    await panelReady();
    const strata = within(engineRow("Strata"));
    expect(strata.getByText(OFFER)).toBeTruthy();
    expect(strata.queryByText(/No se pudo consultar|Todavía no hay una versión/)).toBeNull();
    await waitFor(() => expect(answers!.size).toBe(3));
    answers.get("strata")!(false);
    await waitFor(() =>
      expect(strata.getByText("No se pudo consultar qué versión ofrecer ahora mismo.")).toBeTruthy(),
    );
    expect(strata.queryByText(OFFER)).toBeNull();
  });

  it("sin ninguno instalado espera a saber cuál admite este equipo, y no cambia de motor a medias", async () => {
    answers = new Map();
    compatibility.basalt = hardwareRejected("basalt", true);
    mountCards();
    await waitFor(() => expect(answers!.size).toBe(3));
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(screen.getByText(/Comprobando/)).toBeTruthy();
    answers.get("llama-cpp")!(true);
    answers.get("strata")!(true);
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(screen.queryByRole("combobox")).toBeNull();
    answers.get("basalt")!(true);
    await panelReady();
    expect(picker().value).toBe("strata");
  });

  it("sin ninguno instalado, sale en cuanto se sabe que el primero vale", async () => {
    answers = new Map();
    mountCards();
    await waitFor(() => expect(answers!.size).toBe(3));
    expect(screen.queryByRole("combobox")).toBeNull();
    answers.get("basalt")!(true);
    await panelReady();
    expect(picker().value).toBe("basalt");
    expect(actions("Basalt")).toEqual(["Instalar Basalt 0.7.1"]);
  });

  it("quien se va y vuelve antes de que contesten espera a la misma pregunta", async () => {
    answers = new Map();
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    await panelReady();
    await waitFor(() => expect(answers!.size).toBe(3));
    cleanup();
    mountCards();
    const panel = await panelReady();
    expect(within(panel).getByText(UPDATE)).toBeTruthy();
    answers.get("basalt")!(true);
    await waitFor(() => expect(actions("Basalt")).toEqual(["Actualizar a 0.7.1"]));
    expect(calls("engine_catalog_refresh")).toHaveLength(3);
  });

  it("si no contestaron, la visita siguiente vuelve a preguntar", async () => {
    answers = new Map();
    installations = [installation("basalt", "0.7.1")];
    mountCards();
    await panelReady();
    await waitFor(() => expect(answers!.size).toBe(3));
    for (const answer of answers.values()) answer(false);
    expect(await screen.findByText("No se pudo consultar si hay una versión más nueva.")).toBeTruthy();
    cleanup();
    mountCards();
    await panelReady();
    await waitFor(() => expect(calls("engine_catalog_refresh")).toHaveLength(6));
  });

  /** Lo guardado otro día (o hace un rato): `ofrece` hasta que conteste la fuente. */
  function keptFromBefore(outdated: boolean, refreshed: () => Promise<unknown>) {
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "engine_catalog_get") return { ...catalogReport(String(args?.engineId)), outdated };
      if (command === "engine_catalog_refresh") return refreshed();
      return answer(command, args);
    });
  }

  it("con lo guardado de hace un rato no se pregunta a nadie", async () => {
    keptFromBefore(false, () => Promise.reject(new Error("no hacía falta")));
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    await panelReady();
    expect(actions("Basalt")).toEqual(["Actualizar a 0.7.1"]);
    expect(calls("engine_catalog_refresh")).toHaveLength(0);
  });

  it("lo de otro día se enseña enseguida mientras se pregunta, y cambia al contestar", async () => {
    let answerNow = () => {};
    const waiting = new Promise<void>((resolve) => (answerNow = resolve));
    keptFromBefore(true, async () => {
      await waiting;
      // Ahora hay otra más nueva.
      compatibility.basalt = {
        ...compatibility.basalt!,
        releases: compatibility.basalt!.releases.map((release) => ({ ...release, version: "0.9.0" })),
      };
      return { ...catalogReport("basalt"), fetchedAtMs: 1_800_000_000_000 };
    });
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    const panel = await panelReady();
    expect(actions("Basalt")).toEqual(["Actualizar a 0.7.1"]);
    expect(within(panel).queryByText(UPDATE)).toBeNull();
    await waitFor(() => expect(calls("engine_catalog_refresh")).toHaveLength(3));
    answerNow();
    await waitFor(() => expect(actions("Basalt")).toEqual(["Actualizar a 0.9.0"]));
  });

  it("si la fuente no contesta, lo de otro día se sigue ofreciendo", async () => {
    keptFromBefore(true, async () => ({
      ...catalogReport("basalt"),
      stale: true,
      outdated: true,
      error: { code: "unreachable", message: ui("catalog.error.unreachable", {}) },
    }));
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    await panelReady();
    await waitFor(() => expect(calls("engine_catalog_refresh")).toHaveLength(3));
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(actions("Basalt")).toEqual(["Actualizar a 0.7.1"]);
    expect(screen.queryByText(/No se pudo consultar/)).toBeNull();
  });

  it("si nunca se supo nada, el Resumen dice por qué", async () => {
    const answer = invokeMock.getMockImplementation()!;
    const limited = {
      fetchedAtMs: null,
      outdated: true,
      error: {
        code: "rateLimited",
        message: ui("catalog.error.limitedUntil", { untilMs: new Date(2026, 11, 30, 18, 35).getTime() }),
      },
    };
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      const report = { ...catalogReport(String(args?.engineId)), ...limited };
      if (command === "engine_catalog_get") return { ...report, error: null };
      if (command === "engine_catalog_refresh") return report;
      return answer(command, args);
    });
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    const panel = await panelReady();
    const why = /GitHub limita las consultas por hora.*a partir de las 18:35\./;
    await within(panel).findByText(new RegExp(`^No se pudo consultar si hay una versión más nueva\\. ${why.source}`));
    // Y en uno sin instalar.
    expect(within(engineRow("Strata")).getByText(why).textContent).toMatch(/^No se pudo consultar qué versión ofrecer/);
  });

  it("lo que ya se consultó no se vuelve a buscar ni se ve buscar", async () => {
    // Como en el equipo: comprobar si es compatible tarda un poco.
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "engine_compatibility") await new Promise((resolve) => setTimeout(resolve, 15));
      return answer(command, args);
    });
    // Todo lo que se pinta, también lo que dura un instante.
    let painted = "";
    const watch = new MutationObserver(() => void (painted += document.body.textContent));
    watch.observe(document.body, { childList: true, subtree: true, characterData: true });
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    const panel = await panelReady();
    expect(within(panel).getByText("Hay una versión nueva")).toBeTruthy();
    watch.disconnect();
    expect(painted).toContain("Hay una versión nueva");
    expect(painted).not.toContain("Buscando");
    expect(calls("engine_catalog_refresh")).toHaveLength(0);
  });
});

describe("«Resumen» de cada motor", () => {
  it("mientras se leen los motores lo dice; un fallo de lectura se declara y no inventa motores", async () => {
    engines = () => new Promise(() => undefined);
    mountCards();
    expect(screen.getByText(/Comprobando/)).toBeTruthy();
    expect(calls("engine_catalog_get")).toHaveLength(0);
    cleanup();
    engines = () => {
      throw new Error("comando no registrado");
    };
    mountCards();
    expect((await screen.findByRole("alert")).textContent).toContain("comando no registrado");
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(calls("engine_catalog_get")).toHaveLength(0);
  });

  // T7 (fase 2b): se instala como los demás; su modelo se elige en Modelos.
  it("llama.cpp ofrece instalar la versión recomendada", async () => {
    mountCards();
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    fireEvent.change(screen.getByRole("combobox", { name: "Motor" }), { target: { value: "llama-cpp" } });
    const row = await screen.findByRole("group", { name: "llama.cpp" });
    expect(within(row).getByText("No instalado")).toBeTruthy();
    expect(within(row).getByRole("tab", { name: "Versiones" })).toBeTruthy();
    expect(actions("llama.cpp")).toEqual(["Instalar llama.cpp 1.2.0"]);
  });

  it("sin el runtime de Visual C++ no se dice que el equipo no sirva, sino qué instalar", async () => {
    // Otro paquete (el de tarjetas distintas) sí falla por la tarjeta.
    const overview = hardwareRejected("llama-cpp", true);
    const release = overview.releases[0]!;
    const asset = release.assets.find(({ hardware }) => hardware !== null)!;
    const verdict = (status: "compatible" | "incompatible") => ({
      status,
      detail: ui("common.data.literal", { text: "x" }),
    });
    release.assets.push({
      ...asset,
      assetName: "vulkan.zip",
      hardware: verdict("compatible"),
      dependencies: verdict("incompatible"),
    });
    overview.dependencies = [
      {
        ...overview.dependencies[0]!,
        status: "missing",
        guidance: ui("dependency.guidance.visualCpp"),
      },
    ];
    compatibility["llama-cpp"] = overview;
    mountCards();
    await waitFor(() => expect(engineRow("llama.cpp")).toBeTruthy());
    const row = engineRow("llama.cpp");
    expect(within(row).getByText(/Vuelve a instalar ForJalAI, que las trae, o instala «Microsoft Visual C\+\+ Redistributable»/)).toBeTruthy();
    expect(within(row).queryByText(/no es compatible/)).toBeNull();
    expect(actions("llama.cpp")).toEqual([]);
  });

  it("llama.cpp instalado no necesita «Preparar»", async () => {
    installations = [installation("llama-cpp", "1.2.0")];
    mountCards();
    await waitFor(() => expect(within(engineRow("llama.cpp")).getByText("Listo")).toBeTruthy());
    openTab(engineRow("llama.cpp"), "Versiones");
    expect(await screen.findByRole("button", { name: "Desinstalar" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Preparar" })).toBeNull();
  });

  // T16 — Los modelos de llama.cpp se pasan solos a la versión nueva al cargarlos.
  it("llama.cpp con una versión nueva dice que los modelos se pasarán solos", async () => {
    installations = [installation("llama-cpp", "1.1.0")];
    mountCards();
    await waitFor(() =>
      expect(within(engineRow("llama.cpp")).getByText("Hay una versión nueva")).toBeTruthy(),
    );
    expect(actions("llama.cpp")).toEqual(["Actualizar a 1.2.0"]);
    const row = within(engineRow("llama.cpp"));
    expect(row.getByText(/^Tus modelos se pasarán solos a la nueva al cargarlos\. .* seguirá con la 1\.1\.0\.$/)).toBeTruthy();
    expect(row.queryByText(/todavía no se pasan solos/)).toBeNull();
  });

  it("con dos versiones de llama.cpp, dice cuál usa cada modelo y lleva a quitar la que sobra", async () => {
    installations = [installation("llama-cpp", "1.2.0"), installation("llama-cpp", "1.1.0")];
    versions = {
      installed: [
        { installationId: "n", version: "1.2.0", bytes: 2_200_000_000 },
        { installationId: "v", version: "1.1.0", bytes: 2_100_000_000 },
      ],
      models: [],
    };
    mountCards();
    const unused = await screen.findByText("Ningún modelo usa ya la 1.1.0, y ocupa 2,1 GB. Puedes quitarla.");
    expect(engineRow("llama.cpp").contains(unused)).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Ir a «Versiones»" }));
    expect(await screen.findAllByRole("button", { name: "Desinstalar" })).toHaveLength(2);
  });

  it("un motor planificado no se puede elegir ni se consulta", async () => {
    engines = () =>
      structuredClone(enginesListGolden).map((engine) =>
        engine.id !== "basalt" ? { ...engine, catalogSource: null, integration: "planned" } : engine,
      );
    mountCards();
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    expect(screen.queryByRole("option", { name: /Strata|llama/ })).toBeNull();
    expect(calls("engine_catalog_get").every((args) => args?.engineId === "basalt")).toBe(true);
  });

  it("«No instalado» ofrece solo «Instalar» con la versión recomendada", async () => {
    mountCards();
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    const row = engineRow("Basalt");
    expect(within(row).getByText("No instalado")).toBeTruthy();
    expect(actions("Basalt")).toEqual(["Instalar Basalt 0.7.1"]);
  });

  it("«Falta preparar» ofrece solo «Preparar» en una instalación de la app", async () => {
    const basalt = installation("basalt", "0.7.1");
    installations = [basalt];
    dependencyState = { [basalt.exePath]: { ready: false, appManaged: true } };
    mountCards();
    await waitFor(() => expect(within(engineRow("Basalt")).getByText("Falta preparar")).toBeTruthy());
    expect(actions("Basalt")).toEqual(["Preparar"]);
    expect(within(engineRow("Basalt")).getByText("versión 0.7.1")).toBeTruthy();
  });

  // T6 (1b): antes contaba como instalada; ahora la app solo gestiona lo suyo.
  it("una instalación ajena no cuenta: el motor sigue «No instalado»", async () => {
    installations = [installation("basalt", "0.7.1", "systemPath")];
    mountCards();
    await waitFor(() => expect(within(engineRow("Basalt")).getByText("No instalado")).toBeTruthy());
    expect(actions("Basalt")).toEqual(["Instalar Basalt 0.7.1"]);
  });

  // T11: el disco viene de un equipo con otra tarjeta.
  it("a Strata le falta el motor de la tarjeta: lo dice, y un solo botón", async () => {
    const strata = installation("strata", "0.2.34");
    installations = [strata];
    dependencyState = { [strata.exePath]: { ready: false, appManaged: true } };
    cardFits = [
      {
        engineId: "strata",
        version: "0.2.34",
        installationId: strata.id,
        problem: "missing",
        card: "AMD Radeon RX 6650 XT",
        madeFor: "nvidia",
        downloadBytes: null,
      },
    ];
    mountStudio();
    await waitFor(() =>
      expect(within(engineRow("Strata")).getByText("Falta el de tu tarjeta")).toBeTruthy(),
    );
    expect(actions("Strata")).toEqual(["Descargar el de tu tarjeta"]);
    expect(engineRow("Strata").textContent).toContain("A Strata le falta el motor de tu tarjeta");
    // De Basalt no se dice nada.
    expect(engineRow("Basalt").textContent).not.toContain("tarjeta");
  });

  it("si lo que falta lo debe poner el usuario, dice qué", async () => {
    const basalt = installation("basalt", "0.7.1");
    installations = [basalt];
    dependencyState = { [basalt.exePath]: { ready: false, appManaged: true } };
    missingGuidanceText = "Instala las bibliotecas CUDA 13.";
    mountCards();
    await waitFor(() => expect(within(engineRow("Basalt")).getByText("Falta preparar")).toBeTruthy());
    expect(within(engineRow("Basalt")).getByText(/Instala las bibliotecas CUDA 13\./)).toBeTruthy();
  });

  it("«Hay una versión nueva» ofrece «Actualizar a X»", async () => {
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    await waitFor(() =>
      expect(within(engineRow("Basalt")).getByText("Hay una versión nueva")).toBeTruthy(),
    );
    expect(actions("Basalt")).toEqual(["Actualizar a 0.7.1"]);
    // Informativo, no de error (ajuste 3).
    const badge = within(engineRow("Basalt")).getByText("Hay una versión nueva");
    expect(badge.className).toContain("law-badge--info");
    expect(badge.className).not.toMatch(/law-badge--(accent|danger)/);
    // Los perfiles siguen en la versión instalada (ajuste 8).
    expect(
      within(engineRow("Basalt")).getByText(
        /tus perfiles seguirán usando Basalt 0\.6\.2: todavía no se pasan solos a la versión nueva/,
      ),
    ).toBeTruthy();
  });

  it("con la memoria vacía y la fuente lenta, la doble carga de StrictMode no deja a un motor sin versión que ofrecer (ajuste 10)", async () => {
    // Caso real: al abrir la app la memoria del catálogo está vacía; la
    // consulta a la fuente oficial tarda. Basalt 0.6.2 instalada, la
    // recomendada es más nueva: debe verse «Hay una versión nueva».
    slowCatalog = new Map();
    installations = [installation("basalt", "0.6.2")];
    mountCards();
    await waitFor(() =>
      expect(within(engineRow("Basalt")).getByText("Hay una versión nueva")).toBeTruthy(),
    );
    await waitFor(() => expect(engineRow("Strata")).toBeTruthy());
    // Y sigue así cuando terminan todas las cargas (ninguna carga vieja
    // pisa el resultado).
    await new Promise((resolve) => setTimeout(resolve, 200));
    expect(within(engineRow("Basalt")).getByText("Hay una versión nueva")).toBeTruthy();
    expect(screen.queryByText("No se pudo consultar qué versión ofrecer ahora mismo.")).toBeNull();
    // Una sola consulta a la fuente por motor.
    const refreshed = calls("engine_catalog_refresh").map((args) => args?.engineId);
    expect(refreshed.filter((id) => id === "basalt")).toHaveLength(1);
    expect(refreshed.filter((id) => id === "strata")).toHaveLength(1);
  });

  it("consultar el catálogo a mano en Avanzado actualiza la oferta (ajuste 10)", async () => {
    // La consulta automática no obtuvo respuesta: no se sabe que hay una
    // versión nueva y de la instalada no se avisa de nada.
    catalogFetched = false;
    installations = [installation("basalt", "0.6.2")];
    mountStudio("advanced");
    await waitFor(() => expect(engineRow("Strata")).toBeTruthy());
    expect(screen.queryByText("Hay una versión nueva")).toBeNull();
    // Ahora la fuente responde y se consulta desde «Versiones».
    catalogFetched = true;
    openTab(engineRow("Basalt"), "Versiones");
    fireEvent.click(await screen.findByRole("button", { name: /Consultar catálogo|^Actualizar$/ }));
    await waitFor(() =>
      expect(within(engineRow("Basalt")).getByText("Hay una versión nueva")).toBeTruthy(),
    );
  });

  // T6 (1b): el panel es el sitio del motor, también cuando está listo
  // (antes se callaba para no repetir «Instalaciones locales»).
  it("un motor listo dice su versión y «Listo», sin nada pendiente", async () => {
    installations = [installation("basalt", "0.7.1")];
    mountCards();
    await waitFor(() => expect(within(engineRow("Basalt")).getByText("Listo")).toBeTruthy());
    expect(within(engineRow("Basalt")).getByText("versión 0.7.1")).toBeTruthy();
    expect(actions("Basalt")).toEqual([]);
  });

  it("un motor incompatible lo dice con el motivo llano y no ofrece instalarlo", async () => {
    compatibility.strata = hardwareRejected("strata", true);
    mountCards();
    await waitFor(() => expect(engineRow("Strata")).toBeTruthy());
    const row = within(engineRow("Strata"));
    expect(
      row.getByText("Strata no es compatible con tu equipo (necesita una tarjeta gráfica NVIDIA)."),
    ).toBeTruthy();
    expect(row.getByText("No compatible")).toBeTruthy();
    expect(actions("Strata")).toEqual([]);
  });

  it("«Versiones» enseña las del motor elegido, y sin abrirla no se monta nada", async () => {
    mountCards();
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    expect(screen.queryByText(/^Versiones de/)).toBeNull();
    openTab(engineRow("Basalt"), "Versiones");
    expect(screen.getByText("Versiones de Basalt")).toBeTruthy();
    // Al cambiar de motor se sigue en la misma pestaña.
    engineRow("Strata");
    expect(screen.getByText("Versiones de Strata")).toBeTruthy();
    expect(screen.queryByText("Versiones de Basalt")).toBeNull();
    openTab(engineRow("Strata"), "Resumen");
    expect(screen.queryByText(/^Versiones de/)).toBeNull();
  });

  it("con compatibilidad desconocida no se afirma ninguna incompatibilidad", async () => {
    compatibility.strata = hardwareRejected("strata", false);
    mountCards();
    await waitFor(() => expect(engineRow("Strata")).toBeTruthy());
    expect(screen.queryByText(/no es compatible/)).toBeNull();
    expect(
      within(engineRow("Strata")).getByText(
        "Todavía no hay una versión que podamos ofrecer para este equipo.",
      ),
    ).toBeTruthy();
    expect(actions("Strata")).toEqual([]);
  });

  it("con la memoria del catálogo vacía consulta la fuente oficial una vez por motor", async () => {
    catalogFetched = false;
    mountCards();
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    const refreshed = calls("engine_catalog_refresh").map((args) => args?.engineId);
    expect(refreshed.filter((id) => id === "basalt")).toHaveLength(1);
    expect(refreshed.filter((id) => id === "strata")).toHaveLength(1);
    // Sin respuesta de la fuente no se ofrece nada ni se afirma nada.
    expect(
      within(engineRow("Basalt")).getByText("No se pudo consultar qué versión ofrecer ahora mismo."),
    ).toBeTruthy();
    expect(screen.queryByText(/no es compatible/)).toBeNull();
  });
});

/* ── T6 (1c): instalar un motor no compatible ── */

/** Salida real de Rust con una RTX 3060 (sin Blackwell): lo único que falla
 *  es la tarjeta. */
function withoutBlackwell(): void {
  compatibility.basalt = compat(2, "basalt");
  installations = [];
}

describe("«Instalar de todos modos…»", () => {
  it("pide confirmación, explica el riesgo, pone el foco en «Cancelar» y solo entonces instala", async () => {
    withoutBlackwell();
    installOutcome = () => {
      installations = [installation("basalt", "0.7.1")];
      return { ...installReportGolden, version: "0.7.1" };
    };
    mountCards();
    await waitFor(() => expect(actions("Basalt")).toEqual(["Instalar de todos modos…"]));
    const card = within(engineRow("Basalt"));
    expect(card.getByText(/^Basalt no es compatible con tu equipo \(/)).toBeTruthy();

    fireEvent.click(card.getByRole("button", { name: "Instalar de todos modos…" }));
    const group = card.getByRole("group", { name: "Confirmar la instalación de Basalt" });
    expect(group.textContent).toMatch(/aunque tu equipo no sea compatible/);
    expect(group.textContent).toMatch(/se instale, pero no arranque/);
    expect(group.textContent).toMatch(/seguirá sin recomendarlo/);
    expect(group.textContent).toMatch(/desinstalarlo cuando quieras/);
    // El catálogo de la prueba no trae el paquete: el tamaño no se inventa.
    expect(group.textContent).toMatch(/No sabemos cuánto ocupa/);
    expect(T2_SIMPLE_JARGON.exec(group.textContent ?? "")).toBeNull();
    expect(document.activeElement?.textContent).toBe("Cancelar");
    expect(calls("engine_install")).toHaveLength(0);

    fireEvent.click(within(group).getByRole("button", { name: "Cancelar" }));
    expect(card.queryByRole("group")).toBeNull();
    expect(calls("engine_install")).toHaveLength(0);

    fireEvent.click(card.getByRole("button", { name: "Instalar de todos modos…" }));
    fireEvent.click(card.getByRole("button", { name: "Instalar de todos modos" }));
    await waitFor(() =>
      expect(calls("engine_install")[0]).toMatchObject({
        engineId: "basalt",
        version: "0.7.1",
        acceptIncompatible: true,
      }),
    );
    // Instalado, y sigue diciendo que no es compatible.
    await waitFor(() => expect(within(engineRow("Basalt")).getByText("versión 0.7.1")).toBeTruthy());
    expect(within(engineRow("Basalt")).getByText("No compatible")).toBeTruthy();
    expect(actions("Basalt")).toEqual([]);
  });

  it("dice lo que ocupa la descarga cuando la fuente lo publica", async () => {
    withoutBlackwell();
    const release = compatibility.basalt!.releases[0]!;
    catalogReleases = catalogGolden[1]!.releases;
    expect(catalogGolden[1]!.releases.map((item) => item.id)).toContain(release.releaseId);
    mountCards();
    await waitFor(() => expect(actions("Basalt")).toEqual(["Instalar de todos modos…"]));
    fireEvent.click(screen.getByRole("button", { name: "Instalar de todos modos…" }));
    expect(
      screen.getByRole("group", { name: "Confirmar la instalación de Basalt" }).textContent,
    ).toMatch(/La descarga ocupa 108,7 MiB/);
  });

  it("una instalación normal nunca acepta la incompatibilidad", async () => {
    installOutcome = () => ({ ...installReportGolden, version: "0.7.1" });
    mountCards();
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Instalar Basalt 0.7.1" }));
    await waitFor(() => expect(calls("engine_install")).toHaveLength(1));
    expect(calls("engine_install")[0]).not.toHaveProperty("acceptIncompatible");
  });

  it("no se ofrece si falla algo más que la tarjeta (Rust no lo permite)", async () => {
    withoutBlackwell();
    for (const release of compatibility.basalt!.releases) release.installableAnyway = null;
    mountCards();
    await waitFor(() => expect(within(engineRow("Basalt")).getByText("No compatible")).toBeTruthy());
    expect(actions("Basalt")).toEqual([]);
  });
});

/* ── El motor elegido y el asistente ── */

/** Último perfil que ofrecer: el asistente queda cerrado. */
function rememberStrataProfile(): void {
  strataProfiles = [STRATA_PROFILE];
  localStorage.setItem(
    LAST_LAUNCH_STORAGE_KEY,
    JSON.stringify({ engine: "strata", profileId: "perfil-strata" }),
  );
}

describe("el motor elegido junto al asistente", () => {
  it("con el asistente abierto o cerrado, el panel está en el mismo sitio y una sola vez", async () => {
    rememberStrataProfile();
    installations = [installation("basalt", "0.6.2")];
    mountStudio("simple");
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    expect(screen.queryByText("Configurar y arrancar")).toBeNull();
    const region = screen.getByRole("region", { name: "Motor elegido" });
    expect(within(region).getByRole("button", { name: "Actualizar a 0.7.1" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Configurar un modelo con Basalt" }));
    await waitFor(() => expect(screen.getByText("Configurar y arrancar")).toBeTruthy());
    expect(screen.getAllByRole("button", { name: "Actualizar a 0.7.1" })).toHaveLength(1);
    expect(engineRow("Basalt").closest(".law-guided__step")).toBeNull();
  });

  it("«Configurar un modelo con…» abre el asistente con ese motor elegido, y su versión más nueva", async () => {
    rememberStrataProfile();
    installations = [
      installation("basalt", "0.6.2"),
      installation("basalt", "0.7.1"),
      installation("strata", "0.7.1"),
    ];
    mountStudio("simple");
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Configurar un modelo con Basalt" }));
    const option = (await screen.findByRole("radio", { name: "Basalt 0.7.1" })) as HTMLInputElement;
    await waitFor(() => expect(option.checked).toBe(true));
    // Con el asistente abierto no se repite el botón.
    expect(screen.queryByRole("button", { name: /^Configurar un modelo con/ })).toBeNull();
    // Lo que se elige a mano en la lista se respeta…
    fireEvent.click(screen.getByRole("radio", { name: "Basalt 0.6.2" }));
    expect((screen.getByRole("radio", { name: "Basalt 0.6.2" }) as HTMLInputElement).checked).toBe(true);
    // …hasta que se cambia de motor arriba.
    engineRow("Strata");
    await waitFor(() =>
      expect((screen.getByRole("radio", { name: "Strata 0.7.1" }) as HTMLInputElement).checked).toBe(true),
    );
  });

  it("el asistente solo ofrece el motor de arriba: no se puede configurar otro distinto", async () => {
    rememberStrataProfile();
    installations = [installation("basalt", "0.7.1"), installation("strata", "0.7.1")];
    mountStudio("simple");
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Configurar un modelo con Basalt" }));
    const radio = (name: string) => screen.getByRole("radio", { name }) as HTMLInputElement;
    await waitFor(() => expect(radio("Basalt 0.7.1").checked).toBe(true));

    expect(screen.queryByRole("radio", { name: "Strata 0.7.1" })).toBeNull();
    const searches = calls("engine_installations_scan").length;
    fireEvent.click(screen.getByRole("button", { name: "Buscar de nuevo" }));
    await waitFor(() =>
      expect(calls("engine_installations_scan").length).toBeGreaterThan(searches),
    );
    await waitFor(() => expect(radio("Basalt 0.7.1").checked).toBe(true));
    expect(screen.queryByRole("radio", { name: "Strata 0.7.1" })).toBeNull();
    // El único sitio donde se cambia de motor es el desplegable.
    engineRow("Strata");
    await waitFor(() => expect(radio("Strata 0.7.1").checked).toBe(true));
    expect(screen.queryByRole("radio", { name: "Basalt 0.7.1" })).toBeNull();
  });

  it("un motor sin instalar o sin preparar no ofrece configurar un modelo", async () => {
    rememberStrataProfile();
    const basalt = installation("basalt", "0.7.1");
    installations = [basalt];
    dependencyState = { [basalt.exePath]: { ready: false, appManaged: true } };
    mountStudio("simple");
    await waitFor(() => expect(actions("Basalt")).toEqual(["Preparar"]));
    expect(actions("Strata")).toEqual(["Instalar Strata 0.7.1"]);
  });

  it("si el motor de arriba no está instalado lo dice, aunque haya otros", async () => {
    installations = [installation("strata", "0.7.1")];
    mountStudio("simple");
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    await waitFor(() => expect(screen.getByText("Basalt todavía no está instalado")).toBeTruthy());
    expect(screen.queryByRole("radio", { name: "Strata 0.7.1" })).toBeNull();
    expect((screen.getByRole("button", { name: "Continuar" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("«Falta preparar» también se avisa con un motor en marcha", async () => {
    const basalt = installation("basalt", "0.7.1");
    installations = [basalt];
    dependencyState = { [basalt.exePath]: { ready: false, appManaged: true } };
    strataProfiles = [STRATA_PROFILE];
    currentStatus = supervisorStatus({
      state: "ready",
      active: true,
      generation: 4,
      profileId: "perfil-strata",
      pid: 800,
    });
    strataStatus = { ...strataServiceStatus(), engine: "strata" };
    mountStudio("simple");
    await waitFor(() => expect(within(engineRow("Basalt")).getByText("Falta preparar")).toBeTruthy());
    expect(within(engineRow("Basalt")).getByRole("button", { name: "Preparar" })).toBeTruthy();
  });

  it("al instalar desde el panel, el motor nuevo aparece elegido en la lista sin volver a buscar", async () => {
    installOutcome = () => {
      installations = [installation("basalt", "0.7.1")];
      return { ...installReportGolden, version: "0.7.1" };
    };
    mountStudio("simple");
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Instalar Basalt 0.7.1" }));
    const option = (await screen.findByRole("radio", { name: "Basalt 0.7.1" })) as HTMLInputElement;
    await waitFor(() => expect(option.checked).toBe(true));
    expect(calls("engine_install")[0]).toMatchObject({ engineId: "basalt", version: "0.7.1" });
    expect(screen.getByText("Basalt 0.7.1 está instalado.")).toBeTruthy();
    // Ya instalado y listo: deja de ofrecerse.
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Instalar Basalt 0.7.1" })).toBeNull(),
    );
  });

  it("el fallo de una instalación nombra el motor y no se pierde al cerrar el asistente", async () => {
    rememberStrataProfile();
    installations = [installation("basalt", "0.6.2")];
    installOutcome = () => {
      throw { code: "network", message: ui("install.error.notFound", { id: "x" }) };
    };
    mountStudio("simple");
    await panelReady();
    engineRow("Basalt");
    fireEvent.click(screen.getByRole("button", { name: "Configurar un modelo con Basalt" }));
    fireEvent.click(within(engineRow("Basalt")).getByRole("button", { name: "Actualizar a 0.7.1" }));
    await waitFor(() => expect(screen.getByText(/No se pudo instalar Basalt 0\.7\.1/)).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Cerrar el asistente" }));
    await waitFor(() => expect(screen.queryByText("Configurar y arrancar")).toBeNull());
    expect(screen.getByText(/No se pudo instalar Basalt 0\.7\.1/)).toBeTruthy();
  });
});

/* ── T3b (4a-2): Motores en inglés ── */

function mountStudioEn(userMode: "simple" | "advanced" = "simple") {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language: "en" }),
  );
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <ManagedEngineStatusProvider>
                <EngineStudio navigate={vi.fn()} />
              </ManagedEngineStatusProvider>
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}

/** Texto del front: sin los textos que compone Rust (quedan los de la 4b-3). */
function studioFrontText(): string {
  return frontText(
    enginesListGolden,
    compatibilityGolden,
    dependenciesGolden,
    strataCatalogGolden,
    compatibility,
    currentStatus,
  );
}

describe("Motores en inglés", () => {
  it("Sencillo: el asistente en inglés, sin español del front ni jerga", async () => {
    mountStudioEn("simple");
    await waitFor(() => expect(screen.getByText("Set up and start")).toBeTruthy());
    await waitFor(() => expect(engineRow("Basalt")).toBeTruthy());
    expect(screen.getByRole("region", { name: "Chosen engine" })).toBeTruthy();
    expect(screen.getByText(/Install it above and continue here/)).toBeTruthy();
    openTab(engineRow("Basalt"), "Versions");
    await waitFor(() => expect(screen.getByText("Compatibility with this computer")).toBeTruthy());
    expect(CHAT_JARGON_EN.exec(engineRow("Basalt").textContent ?? "")).toBeNull();
    const text = studioFrontText();
    expect(spanishBits(text)).toEqual([]);
    expect(text).not.toMatch(/\bKV\b|\bport\b|venv|\bserve\b|run config|jsonl|\bfeed\b|supervisor/i);
  });

  it("«Install anyway…» con su confirmación, en inglés y sin jerga", async () => {
    withoutBlackwell();
    mountStudioEn("simple");
    await panelReady();
    fireEvent.click(within(engineRow("Basalt")).getByRole("button", { name: "Install anyway…" }));
    const group = screen.getByRole("group", { name: "Confirm installing Basalt" });
    expect(group.textContent).toMatch(/Most likely it will install but not start/);
    expect(CHAT_JARGON_EN.exec(group.textContent ?? "")).toBeNull();
    expect(spanishBits(studioFrontText())).toEqual([]);
  });

  it("Avanzado: pestañas y tarjetas con su nombre inglés, sin español del front", async () => {
    mountStudioEn("advanced");
    // T6 (fase 3): «This computer» y «Supervisor and diagnosis» están en
    // System (en inglés, en `system/__tests__/systemPage.test.tsx`).
    await panelReady();
    openTab(engineRow("Basalt"), "Versions");
    await waitFor(() =>
      expect(screen.getByText("Basalt versions", { selector: ".law-card__title" })).toBeTruthy(),
    );
    expect(spanishBits(studioFrontText())).toEqual([]);
    openTab(engineRow("Basalt"), "Profiles");
    await waitFor(() =>
      expect(screen.getByText("Saved profiles", { selector: ".law-card__title" })).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole("button", { name: "New profile" }));
    await waitFor(() =>
      expect(screen.getByText("Create or edit a profile", { selector: ".law-card__title" })).toBeTruthy(),
    );
    expect(spanishBits(studioFrontText())).toEqual([]);
  });
});
