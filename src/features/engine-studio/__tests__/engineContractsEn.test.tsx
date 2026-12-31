/**
 * T3b 4b-3 y 4b-4: de Rust a la pantalla, en inglés.
 *
 * Las tarjetas de Engine Studio reciben la salida REAL de Rust (los golden
 * que escriben sus pruebas) y se comprueba lo que ve el usuario en inglés:
 * el texto de cada código, sin alertas de «forma inesperada», sin códigos a
 * la vista y sin más español que las citas y los datos literales.
 */
import { StrictMode, type ReactNode } from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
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
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import compatibilityGolden from "../../../lib/__tests__/fixtures/engine_compatibility.golden.json";
import catalogErrorsGolden from "../../../lib/__tests__/fixtures/engine_catalog_errors.golden.json";
import catalogGolden from "../../../lib/__tests__/fixtures/engine_catalog_get.golden.json";
import dependenciesGolden from "../../../lib/__tests__/fixtures/engine_installation_dependencies.golden.json";
import scanGolden from "../../../lib/__tests__/fixtures/engine_installations_scan.golden.json";
import installErrorGolden from "../../../lib/__tests__/fixtures/engine_install_error.golden.json";
import prepareErrorGolden from "../../../lib/__tests__/fixtures/engine_prepare_error.golden.json";
import enginesListGolden from "../../../lib/__tests__/fixtures/engines_list.golden.json";
import diagnosticsGolden from "../../../lib/__tests__/fixtures/managed_run_diagnostics.golden.json";
import managedServiceGolden from "../../../lib/__tests__/fixtures/managed_service_status.golden.json";
import pathsGolden from "../../../lib/__tests__/fixtures/paths_check.golden.json";
import profilesErrorGolden from "../../../lib/__tests__/fixtures/profiles_error.golden.json";
import profilesValidateGolden from "../../../lib/__tests__/fixtures/profiles_validate.golden.json";
import supervisorErrorGolden from "../../../lib/__tests__/fixtures/supervisor_error.golden.json";
import supervisorStatusGolden from "../../../lib/__tests__/fixtures/supervisor_status.golden.json";
import systemFactsGolden from "../../../lib/__tests__/fixtures/system_facts_get.golden.json";
import { EN } from "../../../i18n";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { citations, frontText, spanishBits, ui } from "../../../i18n/__tests__/englishKit";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import type { EngineDefinitionDto } from "../../../lib/engineRegistry";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../../lib/preferences";
import type { EngineProfileDto, StoredProfileDto } from "../../../lib/profiles";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { uiText, type UiTextDto } from "../../../lib/uiText";
import { EnginePanel } from "../EnginePanel";
import { useEngineChoice } from "../useEngineChoice";
import { useEngineOffers } from "../useEngineOffers";
import { ProfileStudio } from "../ProfileStudio";
import { ProfilesOverview } from "../ProfilesOverview";
import { DiagnosisTab } from "../../system/DiagnosisTab";
import { ManagedServiceCard } from "../../system/ManagedServiceCard";
import { RunLogsCard } from "../../system/RunLogsCard";
import { ThisMachineCard } from "../../system/ThisMachineCard";
import { managedStatusFor } from "./engineHomeKit";
import type { SupervisorStatusDto } from "../../../lib/supervisor";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const ENGINES = enginesListGolden as unknown as EngineDefinitionDto[];
const en = (text: unknown): string => uiText(text as UiTextDto, EN);

/* ─────────────── Puente IPC guionizado por comando ─────────────── */

let answers: Record<string, () => unknown>;

/** Rechazo tal cual llega de Tauri: el objeto serializado, no un `Error`. */
function rejects(payload: unknown): () => never {
  return () => {
    throw payload;
  };
}

beforeEach(() => {
  localStorage.clear();
  answers = {
    engine_install_status: () => ({
      inProgress: false,
      engineId: null,
      version: null,
      startedAtMs: null,
      progress: null,
    }),
    engine_prepare_status: () => ({
      inProgress: false,
      installationId: null,
      startedAtMs: null,
      progress: null,
    }),
  };
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string) => {
    const answer = answers[command];
    if (answer === undefined) throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    return answer();
  });
});

afterEach(() => cleanup());

function mountEn(card: ReactNode, userMode: "simple" | "advanced" = "advanced"): void {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode, language: "en" }));
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>{card}</I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}

/** Nada de español salvo las citas y datos literales de `dtos`, ni un código
 *  o un objeto sin redactar, ni la alerta de forma inesperada. */
function expectEnglish(...dtos: unknown[]): void {
  const body = document.body.textContent ?? "";
  expect(body).not.toMatch(/unexpected shape|forma inesperada|\[object Object\]/);
  expect(body).not.toMatch(
    /\b(compat|dependency|install|prepare|download|probe|diagnosis|supervisor|process|cite|common|discovery|scope|catalog|profile|engine)\.\w+\.\w/,
  );
  expect(spanishBits(frontText(citations(dtos)))).toEqual([]);
}

/* ─────────────── Versiones instaladas ─────────────── */

function Cards() {
  const offers = useEngineOffers();
  return <EnginePanel offers={offers} choice={useEngineChoice(offers.rows)} />;
}

/** Basalt con su pestaña «Versiones» abierta. */
async function openVersions(): Promise<void> {
  answers.engines_list ??= () => ENGINES;
  answers.engine_catalog_get ??= () => catalogGolden[1];
  answers.engine_compatibility ??= () => compatibilityGolden[0];
  answers.engine_installation_dependencies ??= () => ({ reports: [], searchNotes: [] });
  mountEn(<Cards />);
  fireEvent.change(await screen.findByRole("combobox", { name: "Engine" }), { target: { value: "basalt" } });
  fireEvent.click(screen.getByRole("tab", { name: "Versions" }));
  await waitFor(() => expect(screen.getByText("Basalt versions")).toBeTruthy());
  await waitFor(() => expect(screen.getByText("Manifest requirements")).toBeTruthy());
}

/** Los avisos van plegados: se abren todos los detalles de la tarjeta. */
function showAllDetails(): void {
  for (const button of screen.getAllByRole("button", { name: "Show details" })) fireEvent.click(button);
}

describe("versiones instaladas con la salida real de Rust", () => {
  // T6 (1b): solo se enseñan los avisos sobre las instalaciones de la app; los
  // demás (carpetas y perfiles ajenos) ya no se buscan desde aquí, pero
  // siguen siendo del contrato: su texto también se comprueba.
  it("los avisos de las instalaciones de la app salen en inglés, con su código y su ruta", async () => {
    answers.engine_installations_scan = () => scanGolden;
    await openVersions();
    showAllDetails();
    const body = document.body.textContent ?? "";
    const own = scanGolden.warnings.filter((warning) => warning.source === "appInstallation");
    expect(own.length).toBeGreaterThan(0);
    for (const warning of own) {
      expect(body, warning.code).toContain(en(warning.message));
      expect(body).toContain(warning.path === null ? warning.code : `${warning.code} · ${warning.path}`);
    }
    for (const warning of scanGolden.warnings) {
      expect(en(warning.message), warning.code).not.toMatch(/^\w+\.\w+/);
      expect(spanishBits(en(warning.message).replace(/“[^”]*”/g, ""))).toEqual([]);
    }
    expectEnglish(scanGolden);
  });

  it("dependencias: detalle, orientación, fuente y avisos de la búsqueda en inglés", async () => {
    answers.engine_installations_scan = () => scanGolden;
    answers.engine_installation_dependencies = () => dependenciesGolden;
    await openVersions();
    fireEvent.click(screen.getByRole("button", { name: "Check dependencies" }));
    await waitFor(() => expect(screen.getByText("Installation dependencies")).toBeTruthy());
    showAllDetails();
    const body = document.body.textContent ?? "";
    for (const report of dependenciesGolden.reports) {
      for (const check of report.checks) {
        expect(body).toContain(en(check.detail));
        if (check.guidance !== null) expect(body).toContain(en(check.guidance));
      }
    }
    for (const note of dependenciesGolden.searchNotes) expect(body).toContain(en(note));
    expectEnglish(dependenciesGolden);
  });

  it.each(installErrorGolden.map((error) => [error.code, error] as const))(
    "el rechazo «%s» al desinstalar sale en inglés",
    async (code, error) => {
      answers.engine_installations_scan = () => scanGolden;
      answers.engine_uninstall = rejects(error);
      await openVersions();
      fireEvent.click(screen.getByRole("button", { name: "Uninstall" }));
      fireEvent.click(screen.getByRole("button", { name: "Confirm uninstall" }));
      const alert = await screen.findByRole("alert");
      expect(alert.textContent).toContain(`Could not uninstall: ${en(error.message)}`);
      expect(alert.textContent).toContain(code);
      expectEnglish(error);
    },
  );

  // «cancelled» no es un fallo: la tarjeta lo cuenta con su propia frase.
  it.each(
    prepareErrorGolden
      .filter((error) => error.code !== "cancelled")
      .map((error) => [error.code, error] as const),
  )("el rechazo «%s» al preparar sale en inglés", async (code, error) => {
    answers.engine_installations_scan = () => scanGolden;
    answers.engine_prepare = rejects(error);
    await openVersions();
    fireEvent.click(screen.getByRole("button", { name: "Prepare" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toMatch(/^Could not prepare: /);
    expect(alert.textContent).toContain(en(error.message));
    expect(alert.textContent).toContain(code);
    expectEnglish(error);
  });
});

/* ─────────────── Catálogo y compatibilidad ─────────────── */

const NO_INSTALLATIONS = { ...scanGolden, installations: [], warnings: [] };

async function openCatalog(report: unknown, overview: unknown): Promise<void> {
  answers.engine_compatibility = () => overview;
  answers.engine_catalog_get = () => report;
  answers.engine_installations_scan = () => NO_INSTALLATIONS;
  await openVersions();
}

describe("catálogo de versiones con la salida real de Rust", () => {
  it("consulta con éxito: posible actualización y aviso del escaneo local en inglés", async () => {
    await openCatalog(catalogGolden[1], compatibilityGolden[0]);
    showAllDetails();
    const body = document.body.textContent ?? "";
    const [warning] = catalogGolden[1]!.localScan!.warnings;
    expect(body).toContain(en(warning!.message));
    expect(body).toContain("v0.8.0-rc1");
    expectEnglish(catalogGolden[1], compatibilityGolden[0]);
  });

  it("repetir lo recién consultado sale en inglés, sin llamarlo fallo ni antiguo", async () => {
    const report = catalogGolden[3]!;
    expect(report.error!.code).toBe("cooldown");
    await openCatalog(report, compatibilityGolden[0]);
    expect(screen.getByText(en(report.error!.message)).getAttribute("role")).toBe("status");
    expect(screen.queryByText(EN.t.catalog.staleData)).toBeNull();
    expectEnglish(report, compatibilityGolden[0]);
  });

  const failures = catalogErrorsGolden.filter(({ code }) => code !== "cooldown");
  it.each(failures.map((error) => [error.code, error] as const))(
    "el fallo «%s» sale en inglés y etiqueta los datos como antiguos",
    async (code, error) => {
      // El informe conservado tras un fallo real, con cada error del contrato.
      await openCatalog({ ...catalogGolden[2], error }, compatibilityGolden[0]);
      const alert = screen.getAllByRole("alert").find((node) => node.textContent?.includes(en(error.message)));
      expect(alert?.textContent).toContain(EN.t.catalog.staleData);
      expect(alert?.textContent).toContain(code);
      expectEnglish(error, compatibilityGolden[0]);
    },
  );
});

describe("compatibilidad del catálogo con la salida real de Rust", () => {

  it.each([
    ["con las dependencias del equipo", 0],
    ["sin CUDA y sin poder comprobar Python", 1],
  ] as const)("%s: requisitos, dependencias y veredicto en inglés", async (_, index) => {
    const overview = compatibilityGolden[index]!;
    await openCatalog(catalogGolden[1], overview);
    // La compatibilidad llega después que las versiones.
    const [first] = overview.requirements;
    await waitFor(() => expect(document.body.textContent).toContain(en(first!.detail)));
    const body = document.body.textContent ?? "";
    for (const requirement of overview.requirements) {
      expect(body, requirement.id).toContain(en(requirement.detail));
    }
    // La orientación (`guidance`) no la pinta el catálogo, sino las versiones
    // instaladas (arriba).
    for (const dependency of overview.dependencies) {
      expect(body, dependency.requirementId).toContain(en(dependency.detail));
    }
    expectEnglish(overview);
  });
});

/* ─────────────── Motor en marcha y diagnóstico ─────────────── */

/** Un perfil de Basalt guardado (dato de entrada de la prueba, no un contrato
 *  de esta fase). `gpu: cards` para que el editor muestre todos sus campos. */
const PROFILE: EngineProfileDto = {
  id: "perfil-basalt",
  name: "Basalt test",
  exePath: "C:\\ficticio\\basalt.exe",
  pythonPath: "C:\\ficticio\\python.exe",
  modelPath: "C:\\ficticio\\modelo.basalt",
  port: 8123,
  maxContext: 32768,
  gpu: { kind: "cards", cards: [0] },
  gpuMode: null,
  gpuShare: [],
  peerReserveMib: 1024,
  kv: "fp16",
  kvResident: 0,
  expertCache: { mode: "auto" },
  vramReserveMib: 1024,
  ramReserveMib: 1024,
  residentExperts: false,
  parallel: 1,
  slotFullContext: false,
  pleIo: null,
};
const STORED: StoredProfileDto = {
  schemaVersion: 1,
  createdAtMs: 1_700_000_000_000,
  updatedAtMs: 1_700_000_000_000,
  profile: PROFILE,
};

/** T6 (fase 3): el último fallo se cuenta en Sistema › Diagnóstico y se
 *  arranca desde cada perfil (Motores › Perfiles); antes, los dos en el
 *  panel del supervisor. Lo que se comprueba no cambia. */
function mountDiagnosis(status: SupervisorStatusDto): void {
  answers.supervisor_status = () => status;
  answers.system_facts_get ??= () => systemFactsGolden[0];
  answers.managed_run_diagnostics ??= () => ({ ...diagnosticsGolden, findings: [] });
  answers.managed_run_logs ??= () => ({
    generation: status.generation,
    records: [],
    recordsInBuffer: 0,
    snapshotCapped: false,
    bufferDiscontinuity: false,
    droppedRecords: 0,
    clearedRecords: 0,
    truncatedRecords: 0,
  });
  answers.managed_service_status ??= () => managedStatusFor(status, "basalt");
  answers.strata_service_status ??= rejects({ code: "unexpected", message: "—" });
  mountEn(
    <EngineStatusProvider>
      <SupervisorStatusProvider>
        <ManagedEngineStatusProvider>
          <DiagnosisTab />
        </ManagedEngineStatusProvider>
      </SupervisorStatusProvider>
    </EngineStatusProvider>,
  );
}

function mountProfiles(engine: "basalt" | "strata"): void {
  answers.paths_check ??= () => [];
  answers.strata_profile_check ??= () => ({ config: null, tuning: [], issues: [] });
  mountEn(
    <EngineStatusProvider>
      <SupervisorStatusProvider>
        <ProfilesOverview engine={engine} onEdit={() => undefined} />
      </SupervisorStatusProvider>
    </EngineStatusProvider>,
  );
}

/** Despliega el primer perfil de la lista. */
async function openFirstProfile(): Promise<void> {
  await waitFor(() => expect(document.querySelector(".law-profiles-overview__row")).not.toBeNull());
  const row = document.querySelector<HTMLElement>(".law-profiles-overview__row")!;
  fireEvent.click(row.querySelector("button")!);
}

/** Arranca el perfil desplegado, con su confirmación. */
async function startFromProfile(): Promise<void> {
  const start = await screen.findByRole("button", { name: "Start…" });
  await waitFor(() => expect((start as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(start);
  fireEvent.click(screen.getByRole("button", { name: /^Yes, start/ }));
}

describe("motor en marcha y diagnóstico", () => {
  it("el diagnóstico real de Rust se lee en inglés en los registros", async () => {
    answers.managed_run_diagnostics = () => diagnosticsGolden;
    answers.managed_run_logs = () => ({
      generation: 4,
      records: [],
      recordsInBuffer: 0,
      snapshotCapped: false,
      bufferDiscontinuity: false,
      droppedRecords: 0,
      clearedRecords: 0,
      truncatedRecords: 0,
    });
    // T6 (fase 3): la pestaña Registros los lee al abrirse, sin botón.
    mountEn(<RunLogsCard />);
    await waitFor(() => expect(document.body.textContent).toContain("[PORT_IN_USE]"));
    const finding = diagnosticsGolden.findings[0]!;
    for (const text of [finding.title, finding.observation, finding.possibleCause, finding.recommendation]) {
      expect(document.body.textContent).toContain(en(text));
    }
    expectEnglish(diagnosticsGolden);
  });

  it.each(
    supervisorStatusGolden
      .filter((status) => status.lastError !== null)
      .map((status) => [status.lastError!.code, status] as const),
  )("supervisor: el último error «%s» sale en inglés", async (_, status) => {
    answers.profiles_list = () => [];
    answers.strata_profiles_list = () => [];
    answers.engine_installations_scan = () => NO_INSTALLATIONS;
    answers.strata_model_catalog = rejects({ code: "unexpected", message: "—" });
    mountDiagnosis(status as unknown as SupervisorStatusDto);
    await waitFor(() => expect(document.body.textContent).toContain(en(status.lastError)));
    expectEnglish(status);
  });

  it.each(supervisorErrorGolden.map((error, index) => [`${index}-${error.code}`, error] as const))(
    "supervisor: el rechazo «%s» al arrancar sale en inglés, con sus hallazgos",
    async (_, error) => {
      answers.profiles_list = () => [STORED];
      answers.profiles_validate = () => profilesValidateGolden[0];
      answers.strata_profiles_list = () => [];
      answers.engine_installations_scan = () => NO_INSTALLATIONS;
      answers.supervisor_status = () => supervisorStatusGolden[0];
      answers.supervisor_start = rejects(error);
      mountProfiles("basalt");
      await openFirstProfile();
      await startFromProfile();
      await waitFor(() =>
        expect(document.body.textContent).toContain(`[${error.code}]: ${en(error.message)}`),
      );
      for (const issue of error.issues ?? []) {
        expect(document.body.textContent).toContain(`[${issue.code}] ${en(issue.message)}`);
      }
      expectEnglish(error);
    },
  );

  it("supervisor: los errores del perfil elegido, en inglés", async () => {
    const report = profilesValidateGolden[2]!;
    answers.profiles_list = () => [STORED];
    answers.profiles_validate = () => report;
    answers.strata_profiles_list = () => [];
    answers.engine_installations_scan = () => NO_INSTALLATIONS;
    answers.supervisor_status = () => supervisorStatusGolden[0];
    mountProfiles("basalt");
    await openFirstProfile();
    const errors = report.issues.filter((issue) => issue.severity === "error");
    expect(errors.length).toBeGreaterThan(5);
    await waitFor(() => {
      for (const issue of errors) {
        expect(document.body.textContent).toContain(`[${issue.code}] ${en(issue.message)}`);
      }
    });
    expectEnglish(report);
  });

  it.each(
    managedServiceGolden
      .filter((status) => status.error !== null)
      .map((status) => [status.errorCode!, status] as const),
  )("servicio gestionado: el descarte «%s» se explica en inglés", async (code, status) => {
    answers.supervisor_status = () => supervisorStatus();
    answers.managed_service_status = () => status;
    mountEn(
      <SupervisorStatusProvider>
        <ManagedEngineStatusProvider>
          <ManagedServiceCard />
        </ManagedEngineStatusProvider>
      </SupervisorStatusProvider>,
    );
    // Con frase propia de la tarjeta o, si no la hay, con el texto de Rust.
    const own = (EN.t.engines.discard as Record<string, string | undefined>)[code];
    await waitFor(() => expect(document.body.textContent).toContain(own ?? en(status.error)));
    expectEnglish(status);
  });

  // T6 (fase 3): el último error que también miraba esta prueba se cuenta
  // ahora en Diagnóstico (lo prueba «el último error … sale en inglés»).
  it("el rechazo de Strata conserva su código, en inglés", async () => {
    const message = ui("supervisor.error.portInUse", { port: 8080 });
    answers.profiles_list = () => [];
    answers.strata_profiles_list = () => [
      {
        schemaVersion: 1,
        createdAtMs: 1,
        updatedAtMs: 1,
        profile: {
          id: "perfil-strata",
          name: "Strata Hy4",
          installRoot: "C:\\ficticio\\Strata",
          runConfig: "C:\\ficticio\\Strata\\hy4.json",
          family: "hy4-flash",
          model: "SQ-10",
          contextTokens: 32768,
          port: 8080,
        },
      },
    ];
    answers.engine_installations_scan = () => NO_INSTALLATIONS;
    answers.supervisor_status = () => ({ ...supervisorStatusGolden[4], profileId: null });
    answers.strata_service_start = rejects({ code: "portInUse", message });
    mountProfiles("strata");
    await openFirstProfile();
    await startFromProfile();
    // Con el código de Rust: la llamada de Strata lo envuelve en un error
    // propio y el panel llegó a mostrar «[unexpected]».
    await waitFor(() => expect(document.body.textContent).toContain(`[portInUse]: ${en(message)}`));
    expectEnglish();
  });
});

/* ─────────────── Editor de perfiles ─────────────── */

/** Campos en los que el editor escribe el hallazgo; en los demás (puerto,
 *  contexto, reservas y turnos) solo marca el campo en rojo. */
const FIELDS_WITH_MESSAGE = new Set([
  "name",
  "exePath",
  "modelPath",
  "pythonPath",
  "kv",
  "gpu",
  "gpuMode",
  "gpuShare",
  "kvResident",
  "slotFullContext",
  "residentExperts",
]);

async function openProfileEditor(report: unknown, paths: unknown): Promise<void> {
  answers.profiles_list = () => [STORED];
  answers.profiles_validate = () => report;
  answers.paths_check = () => paths;
  mountEn(<ProfileStudio />);
  await screen.findByRole("textbox", { name: /^Profile name/ });
  fireEvent.click(screen.getByRole("switch", { name: /Advanced parameters/ }));
}

/** Cada campo con hallazgos muestra el texto de alguno de los suyos (el
 *  editor enseña uno por campo, y un error gana a un aviso). */
async function expectFieldMessages(issues: { field: string; message: unknown }[]): Promise<void> {
  const fields = new Set(issues.map((issue) => issue.field).filter((field) => FIELDS_WITH_MESSAGE.has(field)));
  expect(fields.size).toBeGreaterThan(0);
  await waitFor(
    () => {
      const body = document.body.textContent ?? "";
      for (const field of fields) {
        const texts = issues.filter((issue) => issue.field === field).map((issue) => en(issue.message));
        expect(texts.some((text) => body.includes(text)), `${field}: ${texts.join(" | ")}`).toBe(true);
      }
    },
    { timeout: 3_000 },
  );
}

describe("editor de perfiles con la salida real de Rust", () => {
  it.each(profilesValidateGolden.slice(1).map((report, index) => [index + 1, report] as const))(
    "hallazgos del informe %i junto a su campo, en inglés",
    async (_, report) => {
      await openProfileEditor(report, []);
      await expectFieldMessages(report.issues);
      expectEnglish(report);
    },
  );

  it.each([
    ["extensiones", pathsGolden.slice(0, 3)],
    ["rutas que no existen", pathsGolden.slice(3, 6)],
    ["una carpeta en lugar de un archivo", pathsGolden.slice(6)],
  ] as const)("comprobación de rutas en inglés: %s", async (_, paths) => {
    await openProfileEditor(profilesValidateGolden[0], paths);
    await expectFieldMessages([...paths]);
    expectEnglish(paths);
  });

  it.each(profilesErrorGolden.map((error) => [error.code, error] as const))(
    "el rechazo «%s» al guardar sale en inglés",
    async (_, error) => {
      answers.profiles_update = rejects(error);
      await openProfileEditor(profilesValidateGolden[0], []);
      const name = screen.getByRole("textbox", { name: /^Profile name/ });
      fireEvent.change(name, { target: { value: "Renamed" } });
      fireEvent.click(screen.getByRole("button", { name: "Save" }));
      const alert = await screen.findByRole("alert");
      expect(alert.textContent).toBe(en(error.message));
      expectEnglish(error);
    },
  );
});

describe("hallazgos que trae el propio rechazo al guardar", () => {
  it("salen junto a su campo, en inglés", async () => {
    // Un `invalidProfile` real con los hallazgos, también reales, de otro
    // informe: el suyo es del puerto, campo en el que no se escribe texto.
    const { issues } = profilesValidateGolden[2]!;
    answers.profiles_update = rejects({ ...profilesErrorGolden[0], issues });
    await openProfileEditor(profilesValidateGolden[0], []);
    const name = screen.getByRole("textbox", { name: /^Profile name/ });
    fireEvent.change(name, { target: { value: "Renamed" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await expectFieldMessages(issues);
    expectEnglish(issues);
  });
});

/* ─────────────── Este equipo ─────────────── */

describe("este equipo", () => {
  it.each([
    ["con una tarjeta leída y otra a medias", 0],
    ["sin apenas datos", 1],
  ] as const)("%s: notas del sondeo y motivo de lo desconocido en inglés", async (_, index) => {
    const cached = systemFactsGolden[index]!;
    answers.system_facts_get = () => cached;
    mountEn(<ThisMachineCard />);
    const unknown = cached.facts.gpus.map((gpu) => gpu.unknownReason).filter((reason) => reason !== null);
    await waitFor(() => {
      for (const text of [...cached.facts.probeNotes, ...unknown]) {
        expect(document.body.textContent).toContain(en(text));
      }
    });
    expectEnglish(cached);
  });
});
