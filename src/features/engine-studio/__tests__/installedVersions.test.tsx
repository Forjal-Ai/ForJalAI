/**
 * Versiones instaladas de un motor, en su pestaña «Versiones» (T6,
 * 1b). Hereda los casos de «Instalaciones locales» (T1.2–T1.5) que siguen
 * vigentes: desinstalar con dos pasos, preparar, recuperar una preparación en
 * curso y comprobar dependencias.
 *
 * Retirados con la sección, porque la función ya no existe (la app solo
 * gestiona lo que instaló ella): buscar instalaciones a mano, añadir y quitar
 * carpetas, la procedencia y el truncado de esa búsqueda, y la ausencia de
 * acciones en las instalaciones ajenas, que ahora ni se listan.
 *
 * Ningún motor real se ejecuta ni se lanza: el puente IPC está guionizado.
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

import compatibilityGolden from "../../../lib/__tests__/fixtures/engine_compatibility.golden.json";
import { EnginePanel } from "../EnginePanel";
import { useEngineChoice } from "../useEngineChoice";
import { useEngineOffers } from "../useEngineOffers";
import { PreferencesProvider } from "../../../lib/preferences";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { frontText, spanishBits, ui } from "../../../i18n/__tests__/englishKit";
import type { DiscoveryReportDto, EngineInstallationDto } from "../../../lib/engineInstallations";
import type {
  InstallationDependenciesCheckDto,
  InstallationDependencyReportDto,
} from "../../../lib/engineCompatibility";
import type { EngineDefinitionDto } from "../../../lib/engineRegistry";
import type { PrepareReportDto, PrepareStatusDto, UninstallReportDto } from "../../../lib/engineInstaller";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/* ─────────────────── Backend IPC falso guionizado ─────────────────── */

const BASALT: EngineDefinitionDto = {
  id: "basalt",
  displayName: "Basalt",
  integration: "functional",
  platforms: ["windows"],
  modelFormats: [{ kind: "basalt" }],
  capabilities: {
    modelListing: "supported",
    serviceIdentity: "supported",
    chatInference: "supported",
    streaming: "supported",
    remoteCancelConfirmation: "notSupported",
    runtimeModelLoading: "unknown",
  },
  verifiedVersions: [{ version: "0.5.7", whatWasVerified: ui("common.data.literal", { text: "Verificación T0" }) }],
  catalogSource: { kind: "githubReleases", owner: "jesdga95", repo: "basalt" },
};

const APP_ID = "app-basalt-0123456789abcdef";
const APP_DIR = "C:\\Users\\ficticio\\AppData\\Local\\forjalai\\engines\\basalt";

function appInstallation(version = "0.7.1", id = APP_ID): EngineInstallationDto {
  return {
    id,
    engineId: "basalt",
    exePath: `${APP_DIR}\\${version}\\bin\\basalt.exe`,
    version,
    versionBasis: "known",
    platform: "windows",
    verification: "exeExists",
    compatibility: "unknown",
    source: "appInstallation",
  };
}

function scan(
  installations: EngineInstallationDto[],
  warnings: DiscoveryReportDto["warnings"] = [],
): DiscoveryReportDto {
  return { installations, warnings, scannedAtMs: 1_700_000_000_000, truncated: false };
}

const IDLE_PREPARE: PrepareStatusDto = {
  inProgress: false,
  installationId: null,
  startedAtMs: null,
  progress: null,
};

let scriptedReport: DiscoveryReportDto;
let scriptedDependencyCheck: InstallationDependenciesCheckDto | Error;
let uninstallCalls: string[];
let uninstallResponse: UninstallReportDto | { code: string; message: string };
let prepareCalls: string[];
let prepareResponse: PrepareReportDto | { code: string; message: string };
let prepareStatusResponse: PrepareStatusDto;

function orReject<T>(response: T | { code: string; message: string }): T {
  if (typeof response === "object" && response !== null && "code" in response) throw response;
  return response as T;
}

beforeEach(() => {
  localStorage.clear();
  scriptedReport = scan([appInstallation()]);
  scriptedDependencyCheck = { reports: [], searchNotes: [] };
  uninstallCalls = [];
  uninstallResponse = uninstalled();
  prepareCalls = [];
  prepareResponse = prepareReportFixture();
  prepareStatusResponse = IDLE_PREPARE;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "engines_list":
        return [BASALT];
      case "engine_installations_scan":
        return scriptedReport;
      case "engine_installation_dependencies":
        if (scriptedDependencyCheck instanceof Error) throw scriptedDependencyCheck;
        return scriptedDependencyCheck;
      case "engine_catalog_get":
        return {
          engineId: "basalt",
          fetchedAtMs: 1_700_000_000_000,
          lastAttemptMs: 1_700_000_000_000,
          stale: false,
          outdated: false,
          truncated: false,
          skippedReleases: 0,
          skippedAssets: 0,
          error: null,
          releases: [],
          localScan: null,
          updates: [],
        };
      case "engine_compatibility":
        return compatibilityGolden[0];
      case "engine_install_status":
        return { inProgress: false, engineId: null, version: null, startedAtMs: null, progress: null };
      case "engine_uninstall":
        uninstallCalls.push(String(args?.installationId));
        return orReject(uninstallResponse);
      case "engine_prepare":
        prepareCalls.push(String(args?.installationId));
        return orReject(prepareResponse);
      case "engine_prepare_status":
        return prepareStatusResponse;
      case "engine_prepare_cancel":
        return true;
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
});

afterEach(() => cleanup());

function uninstalled(): UninstallReportDto {
  return {
    installationId: APP_ID,
    engineId: "basalt",
    version: "0.7.1",
    installDir: `${APP_DIR}\\0.7.1`,
    removedAtMs: 1_700_000_000_000,
  };
}

/** Informe de una instalación: venv lista y las bibliotecas CUDA que pone el
 *  usuario (faltan, salvo que `ready`). */
function dependencyReport(ready: boolean, pendingCount: number): InstallationDependencyReportDto {
  return {
    exePath: "C:\\IA-Local\\Engines\\inst-uno\\bin\\basalt.exe",
    engineId: "basalt",
    version: "0.5.7",
    appManaged: false,
    ready,
    pendingCount,
    checks: [
      {
        requirementId: "python-venv",
        name: ui("common.data.literal", { text: "Python 3.12+ en la .venv" }),
        checkType: "pythonVenv",
        minVersion: "3.12",
        status: "satisfied",
        provision: "appManaged",
        detail: ui("common.data.literal", { text: "La venv de la instalación usa Python 3.12.10." }),
        foundPaths: [
          "C:\\IA-Local\\Engines\\inst-uno\\.venv\\Scripts\\python.exe",
        ],
        evidenceSource: ui("common.data.literal", { text: "pyvenv.cfg de la instalación" }),
        guidance: null,
        simpleLabel: ui("common.data.literal", { text: "el entorno Python del motor" }),
      },
      {
        requirementId: "cuda-13-runtime-libraries-windows",
        name: ui("common.data.literal", { text: "CUDA 13: bibliotecas de runtime" }),
        checkType: "sharedLibrary",
        minVersion: null,
        status: "missing",
        provision: "userAction",
        detail:
          ui("common.data.literal", { text: "No se encontraron las bibliotecas en las rutas de búsqueda del equipo ni en la instalación (se buscaron en 3 directorios)." }),
        foundPaths: [],
        evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
        guidance:
          ui("common.data.literal", { text: "Deja disponibles en tu sistema las bibliotecas CUDA 13 del motor (el instalador oficial de CUDA las incluye)." }),
        simpleLabel: ui("common.data.literal", { text: "las bibliotecas CUDA 13" }),
      },
    ],
    notes: [],
  };
}

/** Informe de preparación (fixture sintético válido para la guarda). */
function prepareReportFixture(
  overrides: Partial<PrepareReportDto> = {},
): PrepareReportDto {
  return {
    installationId: "app-basalt-0123456789abcdef",
    engineId: "basalt",
    version: "0.5.7",
    installDir:
      "C:\\Users\\ficticio\\AppData\\Local\\forjalai\\engines\\basalt\\0.5.7",
    phasesCompleted: ["creatingEnvironment", "installingPackages", "verifyingEnvironment"],
    packagesCollected: 9,
    packagesTotal: 9,
    spaceCheck: null,
    ready: true,
    dependencies: {
      exePath:
        "C:\\Users\\ficticio\\AppData\\Local\\forjalai\\engines\\basalt\\0.5.7\\bin\\basalt.exe",
      engineId: "basalt",
      version: "0.5.7",
      appManaged: true,
      ready: true,
      pendingCount: 0,
      checks: [],
      notes: [],
    },
    finishedAtMs: 1_700_000_000_000,
    ...overrides,
  };
}

function Cards({ onChanged }: { onChanged?: () => void }) {
  const offers = useEngineOffers({ onChanged });
  return <EnginePanel offers={offers} choice={useEngineChoice(offers.rows)} />;
}

/** Basalt con su pestaña «Versiones» abierta; devuelve las instaladas. */
async function openVersions({
  userMode = "simple",
  language = "es",
  onChanged,
}: {
  userMode?: "simple" | "advanced";
  language?: "es" | "en";
  onChanged?: () => void;
} = {}): Promise<HTMLElement> {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode, language }));
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <Cards onChanged={onChanged} />
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  const toggle = await screen.findByRole("tab", {
    name: language === "es" ? "Versiones" : "Versions",
  });
  fireEvent.click(toggle);
  const title = screen.getByText(language === "es" ? "Instaladas" : "Installed");
  return title.closest(".law-engine__installed") as HTMLElement;
}

function scans(): number {
  return invokeMock.mock.calls.filter(([command]) => command === "engine_installations_scan").length;
}

describe("versiones instaladas", () => {
  it("lista solo las hechas por la app, la más nueva primero; las ajenas no salen", async () => {
    scriptedReport = scan([
      appInstallation("0.6.2", "app-vieja"),
      { ...appInstallation("0.5.7", "ajena"), source: "knownDirectory" },
      appInstallation("0.7.1"),
    ]);
    const list = await openVersions();
    expect(within(list).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "0.7.1PrepararDesinstalar",
      "0.6.2PrepararDesinstalar",
    ]);
  });

  it("una instalación que perdió su programa lo dice y se puede desinstalar", async () => {
    scriptedReport = scan([{ ...appInstallation(), verification: "exeMissing" }]);
    const list = await openVersions();
    expect(within(list).getByText(/Le falta el programa/)).toBeTruthy();
    expect(within(list).getByRole("button", { name: "Desinstalar" })).toBeTruthy();
    // La tarjeta no la da por instalada.
    expect(screen.getByText("No instalado")).toBeTruthy();
  });

  it("sin ninguna lo dice", async () => {
    scriptedReport = scan([]);
    const list = await openVersions();
    expect(within(list).getByText("Ninguna versión de Basalt instalada por la app.")).toBeTruthy();
  });

  it("la ruta y los avisos de la búsqueda, solo en Avanzado", async () => {
    scriptedReport = scan(
      [appInstallation()],
      [
        {
          source: "appInstallation",
          path: "C:\\ilegible",
          code: "directoryUnreadable",
          message: ui("common.data.literal", { text: "No se pudo leer «C:\\ilegible»." }),
        },
        {
          source: "systemPath",
          path: null,
          code: "outsideScope",
          message: ui("common.data.literal", { text: "Aviso de algo ajeno." }),
        },
      ],
    );
    const simple = await openVersions();
    expect(simple.textContent).not.toMatch(/C:\\|aviso/);
    cleanup();
    const advanced = await openVersions({ userMode: "advanced" });
    expect(within(advanced).getByText(`${APP_DIR}\\0.7.1\\bin\\basalt.exe`)).toBeTruthy();
    expect(within(advanced).getByText(/^1 aviso al leer/)).toBeTruthy();
    fireEvent.click(within(advanced).getByRole("button", { name: "Ver detalles" }));
    expect(within(advanced).getByText("directoryUnreadable · C:\\ilegible")).toBeTruthy();
    expect(within(advanced).queryByText(/algo ajeno/)).toBeNull();
  });
});

describe("desinstalar", () => {
  it("pide confirmación en dos pasos, relee el disco y avisa", async () => {
    const onChanged = vi.fn();
    const list = await openVersions({ onChanged });
    fireEvent.click(within(list).getByRole("button", { name: "Desinstalar" }));
    expect(uninstallCalls).toEqual([]);
    fireEvent.click(within(list).getByRole("button", { name: "Cancelar" }));
    expect(uninstallCalls).toEqual([]);

    fireEvent.click(within(list).getByRole("button", { name: "Desinstalar" }));
    scriptedReport = scan([]);
    const before = scans();
    fireEvent.click(within(list).getByRole("button", { name: "Confirmar desinstalación" }));
    await waitFor(() => expect(uninstallCalls).toEqual([APP_ID]));
    await waitFor(() => expect(screen.getByText("Se desinstaló Basalt 0.7.1.")).toBeTruthy());
    await waitFor(() => expect(screen.getByText("No instalado")).toBeTruthy());
    expect(scans()).toBe(before + 1);
    expect(onChanged).toHaveBeenCalledTimes(1);
  });

  it("un rechazo se declara (con su código en Avanzado) y la versión sigue en la lista", async () => {
    uninstallResponse = { code: "inUse", message: "La usa un perfil." };
    const list = await openVersions({ userMode: "advanced" });
    fireEvent.click(within(list).getByRole("button", { name: "Desinstalar" }));
    fireEvent.click(within(list).getByRole("button", { name: "Confirmar desinstalación" }));
    await waitFor(() => expect(within(list).getByText(/No se pudo desinstalar/)).toBeTruthy());
    expect(within(list).getByText("inUse")).toBeTruthy();
    expect(within(list).getByText("0.7.1")).toBeTruthy();
  });
});

describe("preparar", () => {
  it("prepara la versión elegida, declara «listo» y relee", async () => {
    const onChanged = vi.fn();
    const list = await openVersions({ onChanged });
    fireEvent.click(within(list).getByRole("button", { name: "Preparar" }));
    await waitFor(() => expect(prepareCalls).toEqual([APP_ID]));
    await waitFor(() =>
      expect(screen.getByText(/Basalt 0\.5\.7 está listo para usarse\./)).toBeTruthy(),
    );
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
  });

  it("no afirma «listo» si faltan componentes que debe poner el usuario", async () => {
    const report = prepareReportFixture({ ready: false });
    prepareResponse = {
      ...report,
      dependencies: { ...report.dependencies, ready: false, pendingCount: 1 },
    };
    const list = await openVersions();
    fireEvent.click(within(list).getByRole("button", { name: "Preparar" }));
    await waitFor(() =>
      expect(
        screen.getByText(
          /El entorno Python de Basalt 0\.5\.7 está listo; falta 1 componente que tu equipo debe tener\./,
        ),
      ).toBeTruthy(),
    );
  });

  it("un fallo se dice en llano; en Avanzado, además, el mensaje y el código", async () => {
    prepareResponse = { code: "venvCreationFailed", message: "Detalle técnico del fallo." };
    const simple = await openVersions();
    fireEvent.click(within(simple).getByRole("button", { name: "Preparar" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toMatch(/^No se pudo preparar: /);
    expect(alert.textContent).not.toMatch(/Detalle técnico|venvCreationFailed/);
    cleanup();
    const advanced = await openVersions({ userMode: "advanced" });
    fireEvent.click(within(advanced).getByRole("button", { name: "Preparar" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Detalle técnico del fallo. · venvCreationFailed",
    );
  });

  it("cancelar no es un fallo y se puede volver a intentar", async () => {
    prepareResponse = { code: "cancelled", message: "Cancelada." };
    const list = await openVersions();
    fireEvent.click(within(list).getByRole("button", { name: "Preparar" }));
    await waitFor(() =>
      expect(
        screen.getByText(/La preparación se canceló; la instalación sigue existiendo/),
      ).toBeTruthy(),
    );
    expect(screen.queryByRole("alert")).toBeNull();
    expect(within(list).getByRole("button", { name: "Preparar" })).toBeTruthy();
  });

  it("si vuelve a fallar, dice que es un intento nuevo", async () => {
    prepareResponse = { code: "spawnFailed", message: "No arrancó." };
    const list = await openVersions();
    fireEvent.click(within(list).getByRole("button", { name: "Preparar" }));
    expect((await screen.findByRole("alert")).textContent).not.toContain("Nuevo intento");
    await waitFor(() =>
      expect(
        (within(list).getByRole("button", { name: "Preparar" }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
    fireEvent.click(within(list).getByRole("button", { name: "Preparar" }));
    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toContain("Nuevo intento"),
    );
  });

  it("recupera una preparación en curso con su conteo real, bloquea desinstalar y, al acabar, relee", async () => {
    prepareStatusResponse = {
      inProgress: true,
      installationId: APP_ID,
      startedAtMs: 1_699_999_000_000,
      progress: { phase: "installingPackages", packagesCollected: 3, packagesTotal: 9 },
    };
    const onChanged = vi.fn();
    const list = await openVersions({ onChanged });
    await waitFor(() =>
      expect(
        screen.getByText("Instalando las bibliotecas Python del motor… 3 de 9"),
      ).toBeTruthy(),
    );
    expect(screen.getAllByRole("button", { name: "Cancelar" })).toHaveLength(1);
    expect(
      (within(list).getByRole("button", { name: "Desinstalar" }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(onChanged).not.toHaveBeenCalled();
    // La lanzó una visita anterior: nadie más avisará de que terminó.
    prepareStatusResponse = IDLE_PREPARE;
    await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1), { timeout: 3000 });
    expect(screen.queryByText(/Instalando las bibliotecas/)).toBeNull();
  });
});

describe("comprobar dependencias (Avanzado)", () => {
  it("en Sencillo no se ofrece: «Resumen» dice qué hacer", async () => {
    scriptedDependencyCheck = {
      reports: [{ ...dependencyReport(false, 1), exePath: appInstallation().exePath, appManaged: true }],
      searchNotes: [ui("common.data.literal", { text: "acceso denegado (os error 5)" })],
    };
    await openVersions();
    expect(screen.queryByRole("button", { name: "Comprobar dependencias" })).toBeNull();
    expect(screen.getByText("Falta preparar")).toBeTruthy();
    expect(document.body.textContent).not.toMatch(/os error|pyvenv|Dónde:|Evidencia:|C:\\/);
    fireEvent.click(screen.getByRole("tab", { name: "Resumen" }));
    expect(
      screen.getByText(/Deja disponibles en tu sistema las bibliotecas CUDA 13/),
    ).toBeTruthy();
    expect(document.body.textContent).not.toMatch(/os error|pyvenv|Dónde:|Evidencia:|C:\\/);
  });

  it("detalla cada componente con su evidencia y orientación, sin ejecutar nada", async () => {
    scriptedDependencyCheck = { reports: [dependencyReport(false, 1)], searchNotes: [] };
    const list = await openVersions({ userMode: "advanced" });
    fireEvent.click(within(list).getByRole("button", { name: "Comprobar dependencias" }));
    await waitFor(() => expect(within(list).getByText("Le falta 1 componente")).toBeTruthy());
    expect(invokeMock).toHaveBeenCalledWith("engine_installation_dependencies", {
      exePaths: [`${APP_DIR}\\0.7.1\\bin\\basalt.exe`],
    });
    expect(within(list).getByText("Basalt 0.5.7")).toBeTruthy();
    expect(within(list).getByText(/no se ejecuta ningún programa/)).toBeTruthy();
    expect(within(list).getByText(/el entorno Python del motor/)).toBeTruthy();
    expect(within(list).getByText(/La venv de la instalación usa Python 3.12.10/)).toBeTruthy();
    expect(within(list).getByText(/Dónde: C:\\IA-Local\\Engines\\inst-uno/)).toBeTruthy();
    expect(within(list).getByText(/Evidencia: pyvenv.cfg de la instalación/)).toBeTruthy();
    expect(
      within(list).getByText(/Deja disponibles en tu sistema las bibliotecas CUDA 13/),
    ).toBeTruthy();
    expect(within(list).queryByText(/http/)).toBeNull();
  });

  it("con todo satisfecho dice «Lista para usarse»; releer las instalaciones caduca el informe", async () => {
    scriptedDependencyCheck = { reports: [dependencyReport(true, 0)], searchNotes: [] };
    const list = await openVersions({ userMode: "advanced" });
    fireEvent.click(within(list).getByRole("button", { name: "Comprobar dependencias" }));
    await waitFor(() => expect(within(list).getByText("Lista para usarse")).toBeTruthy());
    fireEvent.click(within(list).getByRole("button", { name: "Preparar" }));
    await waitFor(() => expect(within(list).queryByText("Lista para usarse")).toBeNull());
  });

  it("lo que prepara la app va en neutro; el rojo, para lo que pone el usuario", async () => {
    scriptedDependencyCheck = {
      reports: [
        {
          exePath: appInstallation().exePath,
          engineId: "basalt",
          version: "0.7.1",
          appManaged: true,
          ready: false,
          pendingCount: 1,
          checks: [
            {
              requirementId: "python-venv",
              name: ui("common.data.literal", { text: "Python 3.12+ en la .venv de la instalación" }),
              checkType: "pythonVenv",
              minVersion: "3.12",
              status: "provisionable",
              provision: "appManaged",
              detail:
                ui("common.data.literal", { text: "La instalación no tiene .venv (se esperaba en la raíz de la instalación): la app la preparará al instalar." }),
              foundPaths: [],
              evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
              guidance: null,
              simpleLabel: ui("common.data.literal", { text: "el entorno Python del motor" }),
            },
            {
              requirementId: "python-requirements",
              name: ui("common.data.literal", { text: "Dependencias fijadas de requirements.txt instaladas en la .venv" }),
              checkType: "pythonRequirements",
              minVersion: null,
              status: "provisionable",
              provision: "appManaged",
              detail:
                ui("common.data.literal", { text: "Los requisitos fijados de la instalación todavía no se han preparado: la app los instalará al preparar la instalación." }),
              foundPaths: [],
              evidenceSource: ui("common.data.literal", { text: "requirements.txt del paquete oficial" }),
              guidance: null,
              simpleLabel: ui("common.data.literal", { text: "las bibliotecas Python del motor" }),
            },
            {
              requirementId: "cuda-13-runtime-libraries-windows",
              name: ui("common.data.literal", { text: "CUDA 13: bibliotecas de runtime" }),
              checkType: "sharedLibrary",
              minVersion: null,
              status: "missing",
              provision: "userAction",
              detail: ui("common.data.literal", { text: "No se encontraron las bibliotecas en las rutas del equipo." }),
              foundPaths: [],
              evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
              guidance:
                ui("common.data.literal", { text: "Deja disponibles en tu sistema las bibliotecas CUDA 13 del motor." }),
              simpleLabel: ui("common.data.literal", { text: "las bibliotecas CUDA 13" }),
            },
          ],
          notes: [],
        },
      ],
      searchNotes: [],
    };
    const list = await openVersions({ userMode: "advanced" });
    fireEvent.click(within(list).getByRole("button", { name: "Comprobar dependencias" }));
    const neutral = await within(list).findByText("Falta preparar 2 componentes");
    expect(neutral.className).toContain("law-badge--neutral");
    expect(within(list).getByText("Le falta 1 componente").className).toContain("law-badge--danger");
  });

  it("los avisos del equipo se agrupan una sola vez, plegados", async () => {
    scriptedDependencyCheck = {
      reports: [dependencyReport(false, 1)],
      searchNotes: [
        ui("dependency.note.directoryNotRead", {
          path: "C:\\WINDOWS\\system32",
          error: "acceso denegado (os error 5)",
        }),
        ui("dependency.note.directoryMissing", { path: "C:\\IA-Local\\Projects\\node_modules\\.bin" }),
        ui("dependency.note.directoryCapped", { path: "C:\\WINDOWS", limit: 1024 }),
      ],
    };
    const list = await openVersions({ userMode: "advanced" });
    fireEvent.click(within(list).getByRole("button", { name: "Comprobar dependencias" }));
    await waitFor(() =>
      expect(within(list).getByText(/3 avisos de la búsqueda de componentes/)).toBeTruthy(),
    );
    expect(within(list).queryByText(/acceso denegado/)).toBeNull();
    fireEvent.click(within(list).getByRole("button", { name: "Ver detalles" }));
    expect(within(list).getAllByText(/acceso denegado/)).toHaveLength(1);
    expect(
      within(list).getByText(/no existe \(habitual en el PATH\): informativo, no es un fallo/),
    ).toBeTruthy();
  });

  it("un fallo de la comprobación se declara", async () => {
    const list = await openVersions({ userMode: "advanced" });
    scriptedDependencyCheck = new Error("comando no registrado");
    fireEvent.click(within(list).getByRole("button", { name: "Comprobar dependencias" }));
    await waitFor(() =>
      expect(within(list).getByRole("alert").textContent).toContain(
        "No se pudieron comprobar las dependencias",
      ),
    );
  });

  it("en inglés, sin español del front", async () => {
    scriptedDependencyCheck = { reports: [dependencyReport(false, 1)], searchNotes: [] };
    const list = await openVersions({ userMode: "advanced", language: "en" });
    fireEvent.click(within(list).getByRole("button", { name: "Check dependencies" }));
    await waitFor(() => expect(within(list).getByText("1 component is missing")).toBeTruthy());
    expect(within(list).getByText("Installation dependencies")).toBeTruthy();
    expect(
      spanishBits(frontText(scriptedReport, scriptedDependencyCheck, compatibilityGolden, [BASALT])),
    ).toEqual([]);
  });
});
