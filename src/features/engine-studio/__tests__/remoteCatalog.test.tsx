/**
 * Pruebas de la tarjeta de catálogo remoto de motores (T1.3 + T1.5A).
 *
 * Alcance: la consulta y la actualización se lanzan contra el backend
 * guionizado, los releases distinguen canales y candidaturas de plataforma,
 * los fallos conservan los datos anteriores etiquetándolos como antiguos, las
 * posibles actualizaciones solo afirman lo comparable y el modo sencillo
 * aplaza (no oculta) los metadatos técnicos. Ninguna prueba depende de
 * GitHub: el IPC de Tauri se sustituye por un doble.
 *
 * T1.5A — la instalación del paquete recomendado: el botón «Instalar» solo
 * se ofrece con veredicto `compatible` completo (sin evidencia no se
 * instala: el botón se deshabilita con su motivo); la instalación lanzada
 * se guioniza (informe o rechazo con código) y el aviso al padre (re-escaneo
 * de instalaciones locales) se verifica. Nunca se ejecuta nada.
 */

import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

// Golden file del contrato IPC: JSON REALMENTE serializado por Rust
// (generado por la prueba de `src-tauri/src/engines/registry.rs`).
import enginesListGolden from "../../../lib/__tests__/fixtures/engines_list.golden.json";

// El puente IPC de Tauri se sustituye por un doble. T1.5A (corrección): el
// progreso de la instalación viaja por un `Channel` de Tauri — también
// doblado (el guion solo inspecciona `engineId`/`version` de la llamada).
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

import { PreferencesProvider } from "../../../lib/preferences";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { CHAT_JARGON_EN } from "../../workspace/plainText";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { isEngineDefinition } from "../../../lib/engineRegistry";
import { InstallOutcome } from "../InstallProgress";
import { RemoteCatalog } from "../RemoteCatalog";
import { useEngineOffers } from "../useEngineOffers";
import type { CatalogReportDto } from "../../../lib/engineCatalog";
import type { EngineDefinitionDto } from "../../../lib/engineRegistry";
import type { CompatibilityOverviewDto } from "../../../lib/engineCompatibility";
import type {
  InstallReportDto,
  InstallStatusDto,
  PreparationOutcomeDto,
} from "../../../lib/engineInstaller";
import { ui } from "../../../i18n/__tests__/englishKit";

beforeAll(() => {
  // Detección de runtime de escritorio: sin esto la tarjeta se comporta
  // como «navegador» (sin backend que consultar).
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
  verifiedVersions: [{ version: "0.7.0", whatWasVerified: ui("common.data.literal", { text: "Inferencia real verificada (T0)" }) }],
  catalogSource: { kind: "githubReleases", owner: "jesdga95", repo: "basalt" },
};

function emptyReport(): CatalogReportDto {
  return {
    engineId: "basalt",
    fetchedAtMs: null,
    lastAttemptMs: null,
    stale: false,
    outdated: true,
    truncated: false,
    skippedReleases: 0,
    skippedAssets: 0,
    error: null,
    releases: [],
    localScan: null,
    updates: [],
  };
}

function fetchedReport(): CatalogReportDto {
  return {
    ...emptyReport(),
    fetchedAtMs: 1_700_000_000_000,
    lastAttemptMs: 1_700_000_000_000,
    outdated: false,
    releases: [
      {
        id: 471_621_045,
        tag: "v0.7.1",
        name: "Basalt v0.7.1",
        version: "0.7.1",
        publishedAtMs: 1_700_000_000_000,
        channel: "stable",
        compatibility: "unknown",
        assets: [
          {
            assetId: 853_518_959,
            name: "basalt-v0.7.1-windows-x64.zip",
            sizeBytes: 113_947_537,
            downloadUrl:
              "https://github.com/jesdga95/basalt/releases/download/v0.7.1/basalt-v0.7.1-windows-x64.zip",
            digest: "sha256:bc39b60e",
            platform: { os: "windows", arch: "x64" },
          },
        ],
      },
      {
        id: 471_621_046,
        tag: "v0.8.0-rc1",
        name: null,
        version: "0.8.0-rc1",
        publishedAtMs: null,
        channel: "prerelease",
        compatibility: "unknown",
        assets: [],
      },
    ],
    localScan: {
      scannedAtMs: 1_700_000_000_000,
      installationCount: 1,
      warnings: [],
    },
    updates: [
      {
        installationId: "det-basalt-abc",
        engineId: "basalt",
        exePath: "C:\\IA-Local\\Engines\\Basalt\\bin\\basalt.exe",
        installedVersion: "0.6.2",
        installedVersionBasis: "inferred",
        installedVersionRecognized: true,
        latestStableVersion: "0.7.1",
        newerStableAvailable: true,
        latestCompatibility: "unknown",
        windowsX64PackageAvailable: true,
      },
    ],
  };
}

/** Panorama de compatibilidad guionizado (T1.4B + T1.4C): espejo del
 *  veredicto que el backend produce para Basalt en la máquina de referencia
 *  (Windows x64 + AVX2, 2× RTX 5060 Ti sonreadas, SO 10.0.26100) con el
 *  catálogo conservado de arriba (release 0.7.1 con su paquete Windows
 *  x64): eje hardware compatible, dependencias del equipo comprobadas
 *  (CUDA y Python base satisfechas; las de instalación, provisionables). */
function compatOverview(): CompatibilityOverviewDto {
  return {
    engineId: "basalt",
    schemaVersion: 1,
    appliesToMin: "0.6.2",
    appliesToMax: null,
    facts: {
      os: "windows",
      osVersion: "10.0.26100",
      arch: "x64",
      cpuExtensions: ["avx2"],
      osName: "Windows",
      cpuModel: "AMD Ryzen 9 7900X 12-Core Processor",
      physicalCores: 12,
      logicalCores: 24,
      ramTotalBytes: 67_811_897_344,
      ramAvailableBytes: 21_444_153_344,
      ramSlots: null,
      diskFreeBytes: 703_344_259_072,
      gpus: [
        {
          index: 0,
          vendor: "nvidia",
          name: "NVIDIA GeForce RTX 5060 Ti",
          memoryKind: "vram",
          memoryTotalBytes: 17_103_323_136,
          memoryFreeBytes: 869_167_104,
          computeCapability: "12.0",
          architecture: null,
          driverVersion: "621.47",
          cudaDriverApi: 13,
          pciBus: "00000000:01:00.0",
          unknownReason: null,
        },
      ],
      probeNotes: [],
      nvidiaDetectionConclusive: true,
      // Candidatos de Python base del equipo (T1.4C).
      pythonBase: [
        {
          exePath:
            "C:\\Users\\ficticio\\AppData\\Local\\Programs\\Python\\Python312\\python.exe",
          source: "knownDirectory",
          version: "3.12",
          versionEvidence: ui("common.data.literal", { text: "python312.dll junto al ejecutable" }),
        },
      ],
      pythonBaseExcluded: [],
      librarySearchDirectories: [
        "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v13.5\\bin",
      ],
    },
    requirements: [
      {
        id: "windows-os-minimum",
        kind: "osVersion",
        status: "met",
        detail:
          ui("common.data.literal", { text: "La versión del SO de este equipo (10.0.26100) cumple el mínimo «10.0.18362»." }),
        evidenceSource: ui("common.data.literal", { text: "README.md del paquete oficial basalt-v0.7.0-windows-x64" }),
        assumed: false,
        note: null,
      },
      {
        id: "linux-x64-avx2",
        kind: "cpuExtension",
        status: "notApplicable",
        detail: ui("common.data.literal", { text: "El requisito apunta a Linux x64 y este equipo es Windows x64." }),
        evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
        assumed: false,
        note: null,
      },
      {
        id: "cuda-13-runtime-libraries-windows",
        kind: "runtimeDependency",
        status: "met",
        detail:
          ui("common.data.literal", { text: "CUDA del equipo: satisfecho (cudart64_13.dll, cublas64_13.dll en las rutas de búsqueda del equipo)." }),
        evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
        assumed: false,
        note: null,
      },
      {
        id: "cuda-13-runtime-libraries-linux",
        kind: "runtimeDependency",
        status: "notApplicable",
        detail: ui("common.data.literal", { text: "El requisito apunta a Linux y este equipo es Windows x64." }),
        evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
        assumed: false,
        note: null,
      },
      {
        id: "python-base",
        kind: "runtimeDependency",
        status: "met",
        detail:
          ui("common.data.literal", { text: "Se encontró Python 3.12 o posterior en este equipo (con versión 3.12.10) en: C:\\Users\\ficticio\\AppData\\Local\\Programs\\Python\\Python312\\python.exe." }),
        evidenceSource: ui("common.data.literal", { text: "README.md del paquete oficial" }),
        assumed: false,
        note: null,
      },
      {
        id: "python-venv",
        kind: "runtimeDependency",
        // T1.5A (corrección): la dependencia que respalda el requisito la
        // prepara la app al instalar: el requisito NO es «cumplido» — se
        // prepara al instalar—.
        status: "preparable",
        detail: ui("common.data.literal", { text: "La app preparará la .venv de la instalación al instalar." }),
        evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
        assumed: false,
        note: null,
      },
      {
        id: "python-requirements",
        kind: "runtimeDependency",
        status: "preparable",
        detail:
          ui("common.data.literal", { text: "La app instalará los requisitos fijados de la instalación al instalar." }),
        evidenceSource: ui("common.data.literal", { text: "requirements.txt del paquete oficial" }),
        assumed: false,
        note: null,
      },
      {
        id: "linux-glibc-libstdcxx",
        kind: "runtimeDependency",
        status: "notApplicable",
        detail: ui("common.data.literal", { text: "El requisito apunta a Linux y este equipo es Windows x64." }),
        evidenceSource: ui("common.data.literal", { text: "README.md del paquete oficial" }),
        assumed: false,
        note: null,
      },
    ],
    dependencies: [
      {
        requirementId: "cuda-13-runtime-libraries-windows",
        name: ui("common.data.literal", { text: "CUDA 13: bibliotecas de runtime" }),
        checkType: "sharedLibrary",
        minVersion: null,
        status: "satisfied",
        provision: "userAction",
        detail: ui("common.data.literal", { text: "CUDA del equipo: satisfecho." }),
        foundPaths: [
          "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v13.5\\bin",
        ],
        evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
        guidance: null,
        simpleLabel: ui("common.data.literal", { text: "las bibliotecas CUDA 13" }),
      },
      {
        requirementId: "python-base",
        name: ui("common.data.literal", { text: "Python 3.12+" }),
        checkType: "pythonBase",
        minVersion: "3.12",
        status: "satisfied",
        provision: "userAction",
        detail: ui("common.data.literal", { text: "Se encontró Python 3.12 o posterior en este equipo." }),
        foundPaths: [
          "C:\\Users\\ficticio\\AppData\\Local\\Programs\\Python\\Python312\\python.exe",
        ],
        evidenceSource: ui("common.data.literal", { text: "README.md del paquete oficial" }),
        guidance: null,
        simpleLabel: ui("common.data.literal", { text: "Python 3.12 o posterior" }),
      },
      {
        requirementId: "python-venv",
        name: ui("common.data.literal", { text: "Python 3.12+ en la .venv" }),
        checkType: "pythonVenv",
        minVersion: "3.12",
        status: "provisionable",
        provision: "appManaged",
        detail: ui("common.data.literal", { text: "La app preparará el entorno Python del motor al instalarlo." }),
        foundPaths: [],
        evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
        guidance: null,
        simpleLabel: ui("common.data.literal", { text: "el entorno Python del motor" }),
      },
      {
        requirementId: "python-requirements",
        name: ui("common.data.literal", { text: "Requisitos fijados" }),
        checkType: "pythonRequirements",
        minVersion: null,
        status: "provisionable",
        provision: "appManaged",
        detail: ui("common.data.literal", { text: "La app preparará las bibliotecas Python del motor al instalarlo." }),
        foundPaths: [],
        evidenceSource: ui("common.data.literal", { text: "requirements.txt del paquete oficial" }),
        guidance: null,
        simpleLabel: ui("common.data.literal", { text: "las bibliotecas Python del motor" }),
      },
    ],
    dependencyNotes: [],
    releases: [
      {
        releaseId: 471_621_045,
        tag: "v0.7.1",
        version: "0.7.1",
        versionRecognized: true,
        inRange: true,
        recommended: {
          assetName: "basalt-v0.7.1-windows-x64.zip",
          packageIndex: 0,
          status: "unverified",
          detail:
            ui("common.data.literal", { text: "Coincide con este equipo (Windows x64). Hardware: plataforma y requisitos de hardware de este equipo verificados y cumplidos. Dependencias: todos los componentes están satisfechos o la app los preparará al instalar." }),
        },
        installableAnyway: null,
        assets: [
          {
            assetName: "basalt-v0.7.1-windows-x64.zip",
            packageIndex: 0,
            status: "unverified",
            detail:
              ui("common.data.literal", { text: "Coincide con este equipo (Windows x64). Hardware: plataforma y requisitos de hardware de este equipo verificados y cumplidos. Dependencias: todos los componentes están satisfechos o la app los preparará al instalar." }),
            hardware: {
              status: "compatible",
              detail:
                ui("common.data.literal", { text: "Hardware: plataforma y requisitos de hardware de este equipo verificados y cumplidos." }),
            },
            dependencies: {
              status: "compatible",
              detail:
                ui("common.data.literal", { text: "Dependencias: todos los componentes están satisfechos o la app los preparará al instalar." }),
            },
          },
        ],
      },
      {
        releaseId: 471_621_046,
        tag: "v0.8.0-rc1",
        version: "0.8.0-rc1",
        versionRecognized: true,
        inRange: true,
        recommended: null,
        installableAnyway: null,
        assets: [],
      },
    ],
  };
}

/** Informes guionizados (las pruebas los mutan entre pasos). */
let cachedReport: CatalogReportDto = emptyReport();
let refreshedReport: CatalogReportDto = fetchedReport();
let compatReport: CompatibilityOverviewDto = compatOverview();

/** T1.5A — Guion de instalación: llamadas recibidas por `engine_install` y
 *  respuesta guionizada (informe, rechazo `{code, message}` o `null` = sin
 *  guion: el comando lanza). */
let installCalls: Array<{ engineId: string; version: string }> = [];
let installResponse: InstallReportDto | { code: string; message: string } | null = null;

/** T1.5A (corrección) — Guion del estado de instalación en curso (lo
 *  consulta el montaje para recuperarlo y el sondeo mientras hay trabajo):
 *  por defecto «nada en curso». */
let statusResponse: InstallStatusDto = {
  inProgress: false,
  engineId: null,
  version: null,
  startedAtMs: null,
  progress: null,
};

/** Versiones que la tarjeta del motor sabe instaladas por la app. */
let installedVersions: string[] = [];

const IDLE_PREPARE = { inProgress: false, installationId: null, startedAtMs: null, progress: null };

function installScript(): void {
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === "engine_catalog_get") return cachedReport;
    if (command === "engine_catalog_refresh") return refreshedReport;
    if (command === "engine_compatibility") return compatReport;
    if (command === "engine_install_status") return statusResponse;
    if (command === "engine_install_cancel") return true;
    if (command === "engine_prepare_status") return IDLE_PREPARE;
    // Sin motores: las filas de las tarjetas no se prueban aquí, y así la
    // única consulta a la fuente es la que pide cada prueba.
    if (command === "engines_list") return [];
    if (command === "engine_install") {
      installCalls.push({
        engineId: String(args?.engineId),
        version: String(args?.version),
      });
      if (installResponse !== null) {
        if ("code" in installResponse && "message" in installResponse) {
          throw installResponse;
        }
        return installResponse;
      }
      throw new Error("engine_install sin guion en la prueba");
    }
    throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
  });
}

/** El catálogo como lo monta la tarjeta del motor: la instalación y su
 *  resultado son los comunes (`useEngineOffers`). */
function Catalog({ engine = BASALT }: { engine?: EngineDefinitionDto }) {
  const offers = { ...useEngineOffers(), displayName: () => engine.displayName };
  return (
    <>
      <RemoteCatalog engine={engine} appInstalledVersions={installedVersions} offers={offers} />
      <InstallOutcome offers={offers} />
    </>
  );
}

function mountCard(engine: EngineDefinitionDto = BASALT) {
  return render(
    <StrictMode>
      <PreferencesProvider>
        <Catalog engine={engine} />
      </PreferencesProvider>
    </StrictMode>,
  );
}

function setAdvanced(): void {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode: "advanced" }));
}

/** Lecturas de los motores (la tarjeta relee al terminar una operación). */
function rowReads(): number {
  return invokeMock.mock.calls.filter(([command]) => command === "engines_list").length;
}

function clickConsultar(): void {
  fireEvent.click(screen.getByRole("button", { name: /Consultar catálogo|Actualizar/ }));
}

beforeEach(() => {
  invokeMock.mockReset();
  cachedReport = emptyReport();
  refreshedReport = fetchedReport();
  compatReport = compatOverview();
  installCalls = [];
  installResponse = null;
  statusResponse = {
    inProgress: false,
    engineId: null,
    version: null,
    startedAtMs: null,
    progress: null,
  };
  installedVersions = [];
  installScript();
  localStorage.clear();
});

afterEach(() => {
  cleanup();
});

describe("RemoteCatalog", () => {
  it("declara que aún no se ha consultado y lee el estado conservado al montar", async () => {
    mountCard();
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("engine_catalog_get", { engineId: "basalt", compare: true }),
    );
    expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy();
    // La fuente oficial la declara el registro, no la interfaz.
    expect(screen.getByText(/GitHub · jesdga95\/basalt/)).toBeTruthy();
  });

  it("con el JSON real de Rust, Basalt aparece y la consulta se habilita", async () => {
    // Regresión de la discrepancia del contrato IPC: el registro REAL que
    // serializa Rust (golden file generado por su propia prueba) debe
    // alimentar la tarjeta: Basalt aparece con su fuente y el botón de
    // consulta habilita `engine_catalog_refresh`.
    const golden = enginesListGolden as unknown;
    const engines = (golden as unknown[]).filter(isEngineDefinition);
    expect(engines.length).toBeGreaterThanOrEqual(1);

    const basalt = engines.find((engine) => engine.id === "basalt");
    expect(basalt).toBeDefined();
    mountCard(basalt);
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("engine_catalog_get", { engineId: "basalt", compare: true }),
    );
    // Basalt aparece en la tarjeta con su fuente oficial real.
    expect(screen.getByText(/GitHub · jesdga95\/basalt/)).toBeTruthy();
    // La consulta real se habilita: el botón lanza el refresco del catálogo.
    clickConsultar();
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("engine_catalog_refresh", { engineId: "basalt" }),
    );
  });

  it("consulta el catálogo y muestra releases con canal, plataforma y compatibilidad honesta", async () => {
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    expect(invokeMock).toHaveBeenCalledWith("engine_catalog_refresh", { engineId: "basalt" });
    // Versiones publicadas tal cual las declara la fuente.
    expect(screen.getByText("0.7.1")).toBeTruthy();
    expect(screen.getByText("0.8.0-rc1")).toBeTruthy();
    // Canales distinguishbles: estable y preliminar.
    expect(screen.getAllByText("estable")).toHaveLength(1);
    expect(screen.getAllByText("preliminar")).toHaveLength(1);
    // Paquete Windows x64 con su tamaño publicado; la preliminar sin paquete.
    // 113 947 537 bytes ≈ 108,7 MiB (formato es-ES).
    expect(screen.getByText(/108,7 MiB/)).toBeTruthy();
    expect(screen.getAllByText("no publicado")).toHaveLength(1);
    // Versión publicada ≠ versión probada con esta app (concepto T1.3):
    // ninguna de las dos versiones está verificada por ejecución real.
    expect(screen.getAllByText("no probada con esta app")).toHaveLength(2);
    expect(screen.queryByText("probada con esta app")).toBeNull();
    // Fecha de última consulta visible.
    expect(screen.getByText(/Última consulta/)).toBeTruthy();
  });

  it("una actualización fallida conserva los datos anteriores etiquetándolos como antiguos", async () => {
    // Estado previo exitoso conservado en caché.
    cachedReport = fetchedReport();
    mountCard();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    // La actualización siguiente falla: el backend conserva y etiqueta.
    refreshedReport = {
      ...fetchedReport(),
      stale: true,
      error: {
        code: "unreachable",
        message: ui("common.data.literal", { text: "No se ha podido contactar con la fuente oficial del catálogo." }),
      },
    };
    clickConsultar();
    await waitFor(() => expect(screen.getByText(/2 versiones \(antiguas\)/)).toBeTruthy());
    // Los datos anteriores se conservan Y se identifican como antiguos.
    expect(screen.getByText("0.7.1")).toBeTruthy();
    expect(screen.getByText(/Los datos mostrados son antiguos/)).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain(
      "No se ha podido contactar con la fuente oficial del catálogo.",
    );
  });

  it("si la primera consulta falla, dice por qué y no que «aún no se ha consultado»", async () => {
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    refreshedReport = {
      ...emptyReport(),
      lastAttemptMs: fetchedReport().fetchedAtMs,
      error: { code: "tooLarge", message: ui("catalog.error.tooLarge", {}) },
    };
    clickConsultar();
    await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch(/demasiado grande/));
    expect(screen.queryByText(/aún no se ha consultado/i)).toBeNull();
    // Se puede volver a intentar.
    expect(screen.getByRole("button", { name: "Consultar catálogo" })).toBeTruthy();
  });

  it("con las consultas de GitHub gastadas dice hasta cuándo, y sigue enseñando lo guardado", async () => {
    cachedReport = {
      ...fetchedReport(),
      stale: true,
      outdated: true,
      error: {
        code: "rateLimited",
        message: ui("catalog.error.limitedUntil", { untilMs: new Date(2026, 11, 30, 18, 35).getTime() }),
      },
    };
    mountCard();
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toMatch(/GitHub limita las consultas por hora.*a partir de las 18:35\./);
    expect(screen.getByText("0.7.1")).toBeTruthy();
    expect(screen.getByText("2 versiones (antiguas)")).toBeTruthy();
  });

  it("repetir lo recién consultado no se presenta como un fallo", async () => {
    cachedReport = fetchedReport();
    refreshedReport = {
      ...fetchedReport(),
      error: { code: "cooldown", message: ui("catalog.error.cooldown", { interval: 60, remaining: 51 }) },
    };
    mountCard();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    clickConsultar();
    const note = await screen.findByText(/lo que ves está al día\. Podrás repetirlo dentro de 51 segundos/);
    expect(note.getAttribute("role")).toBe("status");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText("2 versiones")).toBeTruthy();
  });

  it("muestra el rechazo real del backend sin inventar catálogo", async () => {
    invokeMock.mockRejectedValue(new Error("comando no registrado"));
    mountCard();
    clickConsultar();
    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toContain("comando no registrado"),
    );
  });

  it("las posibles actualizaciones solo afirman lo comparable", async () => {
    refreshedReport = {
      ...fetchedReport(),
      updates: [
        {
          installationId: "det-antigua",
          engineId: "basalt",
          exePath: "C:\\IA-Local\\Engines\\antigua\\bin\\basalt.exe",
          installedVersion: "0.6.2",
          installedVersionBasis: "inferred",
          installedVersionRecognized: true,
          latestStableVersion: "0.7.1",
          newerStableAvailable: true,
          latestCompatibility: "unknown",
          windowsX64PackageAvailable: true,
        },
        {
          installationId: "det-sin-version",
          engineId: "basalt",
          exePath: "C:\\IA-Local\\Engines\\sin-version\\bin\\basalt.exe",
          installedVersion: null,
          installedVersionBasis: "unknown",
          installedVersionRecognized: false,
          latestStableVersion: "0.7.1",
          newerStableAvailable: false,
          latestCompatibility: "unknown",
          windowsX64PackageAvailable: true,
        },
      ],
    };
    // T6 (1b): en Sencillo lo dice la tarjeta («Actualizar a X»).
    setAdvanced();
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText(/Posibles actualizaciones/)).toBeTruthy());
    // Posible actualización: afirma lo publicado, no promete compatibilidad.
    expect(
      screen.getByText(/candidata 0\.6\.2 → posible actualización a 0\.7\.1/),
    ).toBeTruthy();
    expect(screen.getByText(/paquete Windows x64: publicado/)).toBeTruthy();
    // La versión publicada se declara «no probada con esta app» (sin
    // evidencia de ejecución real); también aparece en la tabla de releases.
    expect(screen.getAllByText(/no probada con esta app/).length).toBeGreaterThan(0);
    // Sin versión candidata: no se afirma actualización ninguna.
    expect(screen.getByText(/versión instalada no conocida: no se puede comparar/)).toBeTruthy();
  });

  it("el modo sencillo aplaza los metadatos técnicos y el avanzado los muestra", async () => {
    // Modo sencillo (predeterminado): sin columnas técnicas.
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    expect(screen.queryByText("Tag")).toBeNull();
    expect(screen.queryByText("Paquetes publicados")).toBeNull();
    cleanup();

    // Modo avanzado: metadatos técnicos adicionales.
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    expect(screen.getByText("Tag")).toBeTruthy();
    expect(screen.getByText("Paquetes publicados")).toBeTruthy();
    // El nombre del paquete aparece en DOS lugares legítimos: la lista de
    // paquetes publicados (metadatos del catálogo) y la sección de
    // compatibilidad (paquete recomendado). Se afirma su presencia en la
    // lista, que es lo que esta prueba verifica.
    expect(
      screen.getAllByText(/basalt-v0\.7\.1-windows-x64\.zip/).length,
    ).toBeGreaterThanOrEqual(1);
  });

  it("avanzado: por versión solo el paquete recomendado; el resto, plegado en «Ver todos los archivos (N)»", async () => {
    localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode: "advanced" }));
    const release = refreshedReport.releases[0]!;
    release.assets.push(
      {
        assetId: 853_518_960,
        name: "basalt-v0.7.1-linux-x64.tar.gz",
        sizeBytes: 98_000_000,
        downloadUrl:
          "https://github.com/jesdga95/basalt/releases/download/v0.7.1/basalt-v0.7.1-linux-x64.tar.gz",
        digest: "sha256:aa11bb22cc33dd44ee55",
        platform: { os: "linux", arch: "x64" },
      },
      {
        assetId: 853_518_961,
        name: "SHA256SUMS.txt",
        sizeBytes: 512,
        downloadUrl:
          "https://github.com/jesdga95/basalt/releases/download/v0.7.1/SHA256SUMS.txt",
        digest: null,
        platform: null,
      },
    );
    compatReport.releases[0]!.assets.push({
      assetName: "basalt-v0.7.1-linux-x64.tar.gz",
      packageIndex: 1,
      status: "otherPlatform",
      detail: ui("compat.asset.otherPlatform", { os: "linux", arch: "x64", machine: "windows x64" }),
      hardware: null,
      dependencies: null,
    } as unknown as (typeof compatReport.releases)[number]["assets"][number]);
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());

    // Recomendado visible (nombre + compatibilidad); la lista completa,
    // cerrada por defecto: ni el resto de archivos ni sus digest.
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Ver todos los archivos (3)" })).toBeTruthy(),
    );
    const toggle = screen.getByRole("button", { name: "Ver todos los archivos (3)" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.getAllByText(/basalt-v0\.7\.1-windows-x64\.zip/).length).toBeGreaterThanOrEqual(1);
    expect(screen.queryByText(/basalt-v0\.7\.1-linux-x64/)).toBeNull();
    expect(screen.queryByText(/SHA256SUMS/)).toBeNull();
    expect(screen.queryByText(/digest sha256/)).toBeNull();
    expect(screen.queryByText(/otra plataforma/)).toBeNull();
    // La versión sin archivos lo dice, sin botón de desplegar.
    expect(screen.getByText("sin paquetes publicados")).toBeTruthy();
    expect(screen.getAllByRole("button", { name: /Ver todos los archivos/ })).toHaveLength(1);

    // Al desplegar: todos los archivos, con digest y veredicto de cada uno.
    fireEvent.click(toggle);
    expect(
      screen.getByRole("button", { name: "Ocultar los archivos" }).getAttribute("aria-expanded"),
    ).toBe("true");
    expect(screen.getByText(/basalt-v0\.7\.1-linux-x64\.tar\.gz/)).toBeTruthy();
    expect(screen.getByText(/SHA256SUMS\.txt/)).toBeTruthy();
    expect(screen.getByText(/digest sha256:aa11bb22cc33…/)).toBeTruthy();
    expect(screen.getByText(/otra plataforma/)).toBeTruthy();
    expect(screen.getByText(/sin digest/)).toBeTruthy();
  });

  it("solo ofrece instalar con evidencia completa: sin veredicto compatible el botón se deshabilita", async () => {
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    // T1.5A — El botón de instalación existe (ya no es «solo lectura»), pero
    // en este escenario NINGUNA release es instalable: la 0.7.1 tiene
    // veredicto `unverified` (sin evidencia completa) y la 0.8.0-rc1 no
    // tiene paquete recomendado. Sin evidencia no se instala: los dos
    // botones están deshabilitados.
    const installButtons = screen.getAllByRole("button", { name: /^Instalar$/ });
    expect(installButtons.length).toBe(2);
    for (const button of installButtons) {
      expect((button as HTMLButtonElement).disabled).toBe(true);
    }
    // Lo que no cambia: el catálogo no ofrece «descargar» a ciegas ni
    // enlaces de descarga en la interfaz.
    expect(screen.queryByRole("button", { name: /Descargar/ })).toBeNull();
    expect(screen.queryByRole("link")).toBeNull();
  });

  /* ─────────── T1.5A — Instalación del paquete recomendado ─────────── */

  /** Informe de preparación «lista para usarse» compacto (fixture sintético:
   *  el flujo de instalación es lo que ejercita esta prueba; los detalles de
   *  la preparación los cubren las pruebas golden y las de preparación). */
  function prepareReady(): PreparationOutcomeDto {
    return {
      status: "ready",
      report: {
        installationId: "app-basalt-0123456789abcdef",
        engineId: "basalt",
        version: "0.7.1",
        installDir:
          "C:\\Users\\ficticio\\AppData\\Local\\forjalai\\engines\\basalt\\0.7.1",
        phasesCompleted: ["creatingEnvironment", "installingPackages", "verifyingEnvironment"],
        packagesCollected: 9,
        packagesTotal: 9,
        spaceCheck: null,
        ready: true,
        dependencies: {
          exePath:
            "C:\\Users\\ficticio\\AppData\\Local\\forjalai\\engines\\basalt\\0.7.1\\bin\\basalt.exe",
          engineId: "basalt",
          version: "0.7.1",
          appManaged: true,
          ready: true,
          pendingCount: 0,
          checks: [],
          notes: [],
        },
        finishedAtMs: 1_700_000_000_000,
      },
    };
  }

  /** Informe de instalación guionizado (hechos reales serializados por Rust).
   *  T1.5B: el flujo continuo de preparación deja la instalación «lista para
   *  usarse» (el fixture tiene CUDA y Python base satisfechos; la preparación
   *  crea el entorno y las bibliotecas). */
  function installOk(): InstallReportDto {
    return {
      engineId: "basalt",
      version: "0.7.1",
      installationId: "app-basalt-0123456789abcdef",
      installDir:
        "C:\\Users\\ficticio\\AppData\\Local\\forjalai\\engines\\basalt\\0.7.1",
      exePath:
        "C:\\Users\\ficticio\\AppData\\Local\\forjalai\\engines\\basalt\\0.7.1\\bin\\basalt.exe",
      assetId: 853_518_959,
      assetName: "basalt-v0.7.1-windows-x64.zip",
      releaseTag: "v0.7.1",
      digest: "sha256:bc39b60e2929ca274f693b7c7a76e988698a052a37c36f90765d9bac1aebe65c",
      sizeBytes: 113_947_537,
      installedAtMs: 1_700_000_000_000,
      preparation: prepareReady(),
    };
  }

  it("con veredicto compatible instala la versión pedida y la tarjeta se relee", async () => {
    // Veredicto global `compatible` (evidencia completa): la instalación
    // procede para la release 0.7.1 (la rc1 sigue sin recomendado).
    compatReport.releases[0].recommended = {
      assetName: "basalt-v0.7.1-windows-x64.zip",
      packageIndex: 0,
      status: "compatible",
      detail: ui("common.data.literal", { text: "Coincide con este equipo y todos los requisitos están cumplidos." }),
    };
    installResponse = installOk();
    mountCard();
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());

    // Solo la release 0.7.1 es instalable: su botón se habilita cuando la
    // evaluación de compatibilidad se refleja (la rc1 sigue deshabilitada:
    // sin paquete recomendado).
    const installButtons = screen.getAllByRole("button", { name: /^Instalar$/ });
    await waitFor(() =>
      expect((installButtons[0] as HTMLButtonElement).disabled).toBe(false),
    );
    expect((installButtons[1] as HTMLButtonElement).disabled).toBe(true);

    const readsBefore = rowReads();
    fireEvent.click(installButtons[0]);
    // La interfaz solo envía `engineId` + `version` (nunca URLs ni rutas).
    await waitFor(() =>
      expect(installCalls).toEqual([{ engineId: "basalt", version: "0.7.1" }]),
    );
    // T1.5B (flujo continuo): la preparación es fase más de la MISMA
    // operación; al terminar, el texto sencillo afirma lo instalado y su
    // estado (el fixture queda «listo para usarse»: la preparación creó el
    // entorno y las bibliotecas, y CUDA + Python base ya estaban satisfechos).
    await waitFor(() =>
      expect(
        screen.getByText(/Basalt 0\.7\.1 está instalado\. Está listo para usarse\./),
      ).toBeTruthy(),
    );
    // La tarjeta del motor se relee (una vez).
    await waitFor(() => expect(rowReads()).toBe(readsBefore + 1));
  });

  /* ─────────── T1.5B — Corrección de validación manual (fix 1) ─────────── */

  it("marca como instalada (deshabilitada) una versión ya instalada por la app (fix 1)", async () => {
    // La app ya instaló la 0.7.1:
    // esa versión NO ofrece «Instalar» (el backend la rechazaría con
    // `alreadyInstalled`: el directorio de instalación existe): muestra el
    // estado deshabilitado de modo sencillo.
    installedVersions = ["0.7.1"];
    compatReport.releases[0].recommended = {
      assetName: "basalt-v0.7.1-windows-x64.zip",
      packageIndex: 0,
      status: "compatible",
      detail: ui("common.data.literal", { text: "Coincide con este equipo y todos los requisitos están cumplidos." }),
    };
    mountCard();
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    await waitFor(() =>
      expect(screen.getByText("Ya está instalada")).toBeTruthy(),
    );
    expect(
      (screen.getByText("Ya está instalada") as HTMLButtonElement).disabled,
    ).toBe(true);
    // La otra release (rc1, sin paquete recomendado) conserva su botón
    // «Instalar» deshabilitado (sin recomendado: no se instala a ciegas).
    const installButtons = screen.queryAllByRole("button", { name: /^Instalar$/ });
    expect(installButtons).toHaveLength(1);
    expect((installButtons[0] as HTMLButtonElement).disabled).toBe(true);
  });

  it("en avanzado la versión instalada por la app muestra «Instalada ✓»", async () => {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    installedVersions = ["0.7.1"];
    compatReport.releases[0].recommended = {
      assetName: "basalt-v0.7.1-windows-x64.zip",
      packageIndex: 0,
      status: "compatible",
      detail: ui("common.data.literal", { text: "Coincide con este equipo y todos los requisitos están cumplidos." }),
    };
    mountCard();
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    await waitFor(() => expect(screen.getByText("Instalada ✓")).toBeTruthy());
    expect(
      (screen.getByText("Instalada ✓") as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it("un rechazo de instalación muestra una frase llana en Sencillo y el mensaje técnico en Avanzado", async () => {
    compatReport.releases[0].recommended = {
      assetName: "basalt-v0.7.1-windows-x64.zip",
      packageIndex: 0,
      status: "compatible",
      detail: ui("common.data.literal", { text: "Coincide con este equipo y todos los requisitos están cumplidos." }),
    };
    installResponse = {
      code: "digestMismatch",
      message:
        "El paquete descargado NO coincide con el digest SHA-256 publicado por la fuente oficial. Se ha descartado por completo: no se ha instalado nada.",
    };
    // Modo sencillo (predeterminado): T1.5A (corrección del fallo real de
    // validación manual) — cuando la instalación falla, Sencillo muestra una
    // FRASE LLANA por código de error (nombra motor y versión); el mensaje
    // técnico crudo y el código se aplazan (viven en el modo avanzado).
    mountCard();
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());

    const installButtons = screen.getAllByRole("button", { name: /^Instalar$/ });
    await waitFor(() =>
      expect((installButtons[0] as HTMLButtonElement).disabled).toBe(false),
    );
    fireEvent.click(installButtons[0]);
    await waitFor(() =>
      expect(
        screen.getByText(
          /No se pudo instalar Basalt 0\.7\.1: el paquete descargado no coincide con el código de verificación \(SHA-256\) publicado\. No se ha cambiado nada en tu equipo\./,
        ),
      ).toBeTruthy(),
    );
    // El mensaje técnico crudo y el código NO se muestran en Sencillo.
    expect(
      screen.queryByText(/NO coincide con el digest SHA-256 publicado/),
    ).toBeNull();
    expect(screen.queryByText(/digestMismatch/)).toBeNull();
    cleanup();

    // Modo avanzado: el mensaje técnico REAL (jamás un éxito inventado) +
    // el código estable como detalle.
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    const advancedButtons = screen.getAllByRole("button", { name: /^Instalar$/ });
    await waitFor(() =>
      expect((advancedButtons[0] as HTMLButtonElement).disabled).toBe(false),
    );
    fireEvent.click(advancedButtons[0]);
    await waitFor(() =>
      expect(
        screen.getByText(/NO coincide con el digest SHA-256 publicado/),
      ).toBeTruthy(),
    );
    expect(screen.getByText(/ · digestMismatch$/)).toBeTruthy();
  });

  /* ─────────── T1.5A (corrección) — progreso, cancelación y estado ─────────── */

  it("recupera al montar una instalación en curso con su progreso real", async () => {
    // El canal de la invocación anterior ya no tiene oyente (remontaje),
    // pero el backend conserva el estado: al montar se consulta y la
    // interfaz refleja la instalación en curso: bytes REALES de la
    // descarga + «Cancelar». Con una instalación en curso no se lanza
    // ninguna otra (el resto de botones queda deshabilitado).
    statusResponse = {
      inProgress: true,
      engineId: "basalt",
      version: "0.7.1",
      startedAtMs: 1_700_000_000_000,
      progress: {
        phase: "downloading",
        receivedBytes: 45 * 1024 * 1024,
        totalBytes: 76 * 1024 * 1024,
        packagesCollected: null,
        packagesTotal: null,
      },
    };
    compatReport.releases[0].recommended = {
      assetName: "basalt-v0.7.1-windows-x64.zip",
      packageIndex: 0,
      status: "compatible",
      detail: ui("common.data.literal", { text: "Coincide con este equipo y todos los requisitos están cumplidos." }),
    };
    mountCard();
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());

    // La versión en curso muestra su progreso real (datos del backend,
    // nunca porcentajes inventados) y el botón de cancelación.
    await waitFor(() =>
      expect(screen.getByText(/Descargando… 45 de 76 MB/)).toBeTruthy(),
    );
    expect(screen.getByRole("button", { name: "Cancelar" })).toBeTruthy();
    // La otra release (rc1, sin paquete recomendado) conserva su botón
    // «Instalar» DESHABILITADO: una sola instalación a la vez.
    const otherInstallButtons = screen.queryAllByRole("button", { name: /^Instalar$/ });
    expect(otherInstallButtons).toHaveLength(1);
    expect((otherInstallButtons[0] as HTMLButtonElement).disabled).toBe(true);
  });

  it("«Cancelar» pide la cancelación colaborativa al backend", async () => {
    // La cancelación la ejecuta el backend (la recoge entre chunks y
    // entradas); la interfaz solo la pide. Las fases sin bytes se muestran
    // como texto (jamás se inventan cifras).
    statusResponse = {
      inProgress: true,
      engineId: "basalt",
      version: "0.7.1",
      startedAtMs: 1_700_000_000_000,
      progress: {
        phase: "extracting",
        receivedBytes: null,
        totalBytes: null,
        packagesCollected: null,
        packagesTotal: null,
      },
    };
    compatReport.releases[0].recommended = {
      assetName: "basalt-v0.7.1-windows-x64.zip",
      packageIndex: 0,
      status: "compatible",
      detail: ui("common.data.literal", { text: "Coincide con este equipo y todos los requisitos están cumplidos." }),
    };
    mountCard();
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Cancelar" })).toBeTruthy(),
    );
    // La fase se muestra tal cual (extracción: solo texto, sin medidor).
    expect(screen.getByText("Extrayendo…")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("engine_install_cancel"),
    );
  });

  it("declara el truncado y los descartes cuando el backend los marca", async () => {
    refreshedReport = {
      ...fetchedReport(),
      truncated: true,
      skippedReleases: 2,
      skippedAssets: 1,
    };
    setAdvanced();
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() =>
      expect(screen.getByText(/el listado de versiones puede estar incompleto/)).toBeTruthy(),
    );
    expect(
      screen.getByText(/2 versiones descartadas por forma inválida o incompleta/),
    ).toBeTruthy();
    // Plural correcto: 1 paquete (singular).
    expect(screen.getByText(/1 paquete descartado/)).toBeTruthy();
  });

  it("en el navegador (sin runtime de Tauri) declara que no hay backend", () => {
    const internals = (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    try {
      mountCard();
      expect(
        screen.getByText(/solo está disponible dentro de la aplicación de escritorio/),
      ).toBeTruthy();
      expect(screen.queryByRole("button", { name: /Consultar catálogo/ })).toBeNull();
    } finally {
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = internals;
    }
  });

  /* ─────────── T1.4A — Compatibilidad del catálogo con este equipo ─────────── */

  it("en modo sencillo muestra UNA frase sin jerga para la versión recomendada", async () => {
    mountCard();
    // La evaluación se lanza contra el backend guionizado (sin red propia:
    // evalúa el catálogo conservado).
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("engine_compatibility", {
        engineId: "basalt",
      }),
    );
    // Una sola frase: la versión más reciente en rango con paquete para esta
    // plataforma, con sus DOS ejes del veredicto (T1.4B + T1.4C) en lenguaje
    // llano: hardware verificado y componentes que la app preparará al
    // instalar.
    expect(
      screen.getByText(
        /Tu equipo es compatible con Basalt\. Al instalarlo, la app preparará 2 componentes\./,
      ),
    ).toBeTruthy();
    // Sin jerga: ninguno de estos términos aparece en modo sencillo.
    for (const forbidden of [
      "manifiesto",
      "acelerador",
      "compute capability",
      "runtime",
      "avx512f",
      "windows-os-minimum",
      "linux-x64-avx2",
      "Requisitos del manifiesto",
      "Hechos de este equipo",
    ]) {
      expect(screen.queryByText(new RegExp(forbidden, "i"))).toBeNull();
    }
    // Sin lista de versiones ni de paquetes: los tags y los activos solo se
    // muestran en modo avanzado.
    expect(screen.queryByText("v0.8.0-rc1")).toBeNull();
    expect(screen.queryByText(/sin paquete recomendado/)).toBeNull();
    // Tras consultar el catálogo (tabla visible), el modo sencillo sigue sin
    // jerga en NINGUNA parte de la tarjeta.
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    for (const forbidden of [
      "manifiesto",
      "acelerador",
      "compute capability",
      "runtime",
      "avx512f",
    ]) {
      expect(screen.queryByText(new RegExp(forbidden, "i"))).toBeNull();
    }
    // La frase recomendada se conserva tras la actualización.
    expect(
      screen.getByText(/Tu equipo es compatible con Basalt/),
    ).toBeTruthy();
  });

  it("en modo avanzado muestra el detalle completo de la evaluación", async () => {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("engine_compatibility", {
        engineId: "basalt",
      }),
    );
    // Hechos reales del equipo (los produce el backend, sin dependencias).
    expect(screen.getByText(/Hechos de este equipo: Windows x64/)).toBeTruthy();
    // Lista de versiones en rango con su paquete recomendado y sus DOS
    // ejes del veredicto (T1.4B): se informa, no se promete.
    expect(screen.getByText("v0.7.1")).toBeTruthy();
    expect(screen.getByText("basalt-v0.7.1-windows-x64.zip")).toBeTruthy();
    // Los ejes se muestran SEPARADOS: hardware verificado y dependencias
    // comprobadas (T1.4C): satisfied/provisionable no bloquean.
    expect(
      screen.getByText(
        /Hardware: plataforma y requisitos de hardware de este equipo verificados y cumplidos\./,
      ),
    ).toBeTruthy();
    expect(
      screen.getByText(
        /Dependencias: todos los componentes están satisfechos o la app los preparará al instalar\./,
      ),
    ).toBeTruthy();
    // La release sin paquete recomendado lo declara.
    expect(screen.getByText(/sin paquete recomendado para este equipo/)).toBeTruthy();
    // El estado de cada requisito del manifiesto, con identificadores y
    // evidencia (solo en avanzado).
    expect(screen.getByText("Requisitos del manifiesto")).toBeTruthy();
    expect(screen.getAllByText("cumplido").length).toBeGreaterThan(0);
    expect(screen.getAllByText("no aplicable").length).toBeGreaterThan(0);
    // T1.5A (corrección): las dependencias que la app prepara al instalar
    // (python-venv, python-requirements) NO se muestran como «cumplido»:
    // su estado es «se preparará al instalar» (nunca «cumplido»).
    expect(screen.getAllByText("se preparará al instalar").length).toBe(2);
    expect(screen.getByText("windows-os-minimum")).toBeTruthy();
    expect(
      screen.getAllByText(/Evidencia: README\.md del paquete oficial/).length,
    ).toBeGreaterThan(0);
  });

  it("los avisos de la búsqueda de componentes se agrupan UNA sola vez (avanzado)", async () => {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    compatReport = {
      ...compatOverview(),
      dependencyNotes: [
        ui("common.data.literal", { text: "El directorio de búsqueda «C:\\IA-Local\\Projects\\node_modules\\.bin» no existe (habitual en el PATH): informativo, no es un fallo." }),
        ui("common.data.literal", { text: "El directorio de búsqueda «C:\\WINDOWS\\system32» superó las 1024 entradas: solo se revisaron las primeras (orden alfabético)." }),
      ],
    };
    mountCard();
    // La evaluación de compatibilidad es asíncrona y se re-lanza cuando la
    // lectura del catálogo conservado cambia `report` (el efecto re-evalúa
    // contra el estado vigente). Se espera al render FINAL del resumen de
    // avisos —estado estable— antes de interactuar: esperar sólo a que el
    // comando SEA INVOCADO sincroniza con un render intermedio que la
    // re-evaluación posterior desmonta (el clic caería en «Evaluando…» y la
    // prueba fallaría por una carrera, no por el comportamiento evaluado).
    await waitFor(() =>
      expect(
        screen.getByText(/2 avisos de la búsqueda de componentes/),
      ).toBeTruthy(),
    );
    // El resumen cuenta los avisos del equipo (no de cada paquete).
    expect(
      screen.getByText(/2 avisos de la búsqueda de componentes/),
    ).toBeTruthy();
    // Plegados por defecto: sus textos NO se pintan.
    expect(screen.queryByText(/node_modules/)).toBeNull();
    // Se consultan con el botón y aparecen una sola vez.
    fireEvent.click(screen.getByText("Ver detalles"));
    expect(screen.getAllByText(/node_modules/)).toHaveLength(1);
    expect(
      screen.getByText(/informativo, no es un fallo/),
    ).toBeTruthy();
  });

  it("agrupa en UNA línea plegable las versiones fuera del rango (singular)", async () => {
    compatReport = {
      ...compatOverview(),
      releases: [
        ...compatOverview().releases,
        {
          releaseId: 470_727_187,
          tag: "v0.5.7",
          version: "0.5.7",
          versionRecognized: true,
          inRange: false,
          recommended: null,
          installableAnyway: null,
          assets: [],
        },
      ],
    };
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    // Una sola línea de resumen, con el mínimo del manifiesto.
    await waitFor(() =>
      expect(
        screen.getByText(
          "1 versión anterior a 0.6.2 no se evalúa: el manifiesto no la cubre.",
        ),
      ).toBeTruthy(),
    );
    // La lista queda plegada: el detalle no se muestra hasta pedirse.
    expect(screen.queryByText("v0.5.7")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Ver detalles" }));
    expect(screen.getByText(/v0\.5\.7.*fuera del rango del manifiesto/s)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Ocultar detalles" }));
    expect(screen.queryByText(/v0\.5\.7.*fuera del rango del manifiesto/s)).toBeNull();
  });

  it("agrupa en UNA línea plegable las versiones fuera del rango (plural)", async () => {
    compatReport = {
      ...compatOverview(),
      releases: [
        ...compatOverview().releases,
        {
          releaseId: 470_727_187,
          tag: "v0.5.7",
          version: "0.5.7",
          versionRecognized: true,
          inRange: false,
          recommended: null,
          installableAnyway: null,
          assets: [],
        },
        {
          releaseId: 470_727_100,
          tag: "v0.4.0",
          version: "0.4.0",
          versionRecognized: true,
          inRange: false,
          recommended: null,
          installableAnyway: null,
          assets: [],
        },
      ],
    };
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(
          "2 versiones anteriores a 0.6.2 no se evalúan: el manifiesto no las cubre.",
        ),
      ).toBeTruthy(),
    );
    expect(screen.queryByText("v0.5.7")).toBeNull();
    expect(screen.queryByText("v0.4.0")).toBeNull();
  });

  it("declara las versiones fuera de rango sin atribuir causa no demostrada", async () => {
    // Versión no analizable: fuera de rango, pero no puede decirse «anterior
    // a 0.6.2»: se declara «fuera del rango» sin inventar la causa.
    compatReport = {
      ...compatOverview(),
      releases: [
        ...compatOverview().releases,
        {
          releaseId: 470_727_001,
          tag: "no-es-version",
          version: null,
          versionRecognized: false,
          inRange: false,
          recommended: null,
          installableAnyway: null,
          assets: [],
        },
      ],
    };
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(
          "1 versión fuera del rango del manifiesto no se evalúa: el manifiesto no la cubre.",
        ),
      ).toBeTruthy(),
    );
  });

  it("declara el fallo de evaluación sin inventar veredicto", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "engine_catalog_get") return cachedReport;
      if (command === "engine_catalog_refresh") return refreshedReport;
      if (command === "engine_compatibility") throw new Error("manifiesto inválido");
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    });
    mountCard();
    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toContain(
        "No se pudo evaluar la compatibilidad con este equipo: manifiesto inválido",
      ),
    );
    // Jamás se muestra un veredicto de compatibilidad inventado.
    expect(screen.queryByText(/Tu equipo es compatible/)).toBeNull();
  });

  it("en modo avanzado muestra el estado de cada paquete publicado y la evidencia", async () => {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    // Estado de compatibilidad junto al paquete recomendado (insignia) y,
    // al desplegar la lista completa (T1.8: plegada por defecto), junto a
    // cada paquete publicado.
    expect(screen.getAllByText("sin verificar").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "Ver todos los archivos (1)" }));
    expect(screen.getByText(/· sin verificar/)).toBeTruthy();
    // Los DOS ejes del veredicto del recomendado (T1.4B) con su motivo.
    expect(
      screen.getByText(
        /Dependencias: todos los componentes están satisfechos o la app los preparará al instalar/,
      ),
    ).toBeTruthy();
    expect(
      screen.getAllByText(/Evidencia: README\.md del paquete oficial/).length,
    ).toBeGreaterThan(0);
  });

  it("sin versiones conservadas en el catálogo no hay paquetes que evaluar", async () => {
    // Catálogo nunca consultado: el panorama llega sin releases.
    compatReport = {
      ...compatOverview(),
      releases: [],
    };
    // Modo sencillo: frase declarativa sin jerga.
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(
          /aún no tiene versiones conservadas: consulta el catálogo para ver si hay alguna con paquete para tu equipo/,
        ),
      ).toBeTruthy(),
    );
    cleanup();
    // Modo avanzado: el detalle conserva su texto técnico.
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    mountCard();
    await waitFor(() =>
      expect(
        screen.getByText(/aún no tiene releases conservadas: no hay paquetes que evaluar/),
      ).toBeTruthy(),
    );
  });

  /* ─────────── CORRECCIÓN T1.4A — concepto T1.3 renombrado ─────────── */

  it("renombra el concepto de T1.3 como «probada con esta app» sin mezclarlo con la compatibilidad del equipo", async () => {
    mountCard();
    await waitFor(() => expect(screen.getByText(/aún no se ha consultado/i)).toBeTruthy());
    clickConsultar();
    await waitFor(() => expect(screen.getByText("2 versiones")).toBeTruthy());
    // La columna de T1.3 lleva el nombre nuevo y sus insignias también.
    expect(screen.getByText("Probada con esta app")).toBeTruthy();
    expect(screen.getAllByText("no probada con esta app").length).toBeGreaterThanOrEqual(2);
    // Los nombres viejos no existen en ninguna parte de la tarjeta.
    expect(screen.queryByText(/compatibilidad verificada/i)).toBeNull();
    expect(screen.queryByText(/compatibilidad desconocida/i)).toBeNull();
    expect(screen.queryByText(/compatibilidad rechazada/i)).toBeNull();
    // «Compatibilidad con este equipo» queda reservado al evaluador T1.4A.
    expect(screen.getByText("Compatibilidad con este equipo")).toBeTruthy();
  });

});

/* ─────────── T1.8: listado de versiones paginado (10 por página) ─────────── */

describe("RemoteCatalog — paginación del listado de versiones (T1.8)", () => {
  function manyReleases(count: number): CatalogReportDto {
    const base = fetchedReport();
    const template = base.releases[0]!;
    return {
      ...base,
      releases: Array.from({ length: count }, (_, index) => ({
        ...template,
        id: 900_000 + index,
        tag: `p-${index + 1}`,
        name: null,
        version: `1.0.${index + 1}`,
        assets: [],
      })),
    };
  }

  function tableRows(): number {
    return document.querySelectorAll("table tbody tr").length;
  }

  it("enseña 10 versiones por página y deja recorrer las demás", async () => {
    cachedReport = manyReleases(23);
    mountCard();
    await waitFor(() => expect(screen.getByText(/1–10 de 23 versiones · página 1 de 3/)).toBeTruthy());
    expect(tableRows()).toBe(10);
    expect(screen.getByText("1.0.1")).toBeTruthy();
    expect(screen.queryByText("1.0.11")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Siguiente" }));
    expect(screen.getByText(/11–20 de 23 versiones · página 2 de 3/)).toBeTruthy();
    expect(screen.getByText("1.0.11")).toBeTruthy();
    expect(screen.queryByText("1.0.1")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Siguiente" }));
    expect(screen.getByText(/21–23 de 23 versiones · página 3 de 3/)).toBeTruthy();
    expect(tableRows()).toBe(3);
    expect((screen.getByRole("button", { name: "Siguiente" }) as HTMLButtonElement).disabled).toBe(true);

    fireEvent.click(screen.getByRole("button", { name: "Anterior" }));
    expect(screen.getByText(/11–20 de 23 versiones/)).toBeTruthy();
  });

  it("con 10 versiones o menos no hay controles de página", async () => {
    cachedReport = manyReleases(10);
    mountCard();
    await waitFor(() => expect(screen.getByText("1.0.10")).toBeTruthy());
    expect(tableRows()).toBe(10);
    expect(screen.queryByRole("navigation", { name: /Páginas de versiones/ })).toBeNull();
  });
});

/* ── T3b (4a-2): el catálogo en inglés ── */

function mountCardEn(userMode: "simple" | "advanced" = "simple") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode, language: "en" }));
  return render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <Catalog />
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}

describe("RemoteCatalog en inglés", () => {
  it("Sencillo: tabla, cifras, fechas y frase recomendada en inglés, sin español del front ni jerga", async () => {
    mountCardEn();
    await waitFor(() => expect(screen.getByText(/has not been queried yet/)).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Query catalog" }));
    await waitFor(() => expect(screen.getByText("2 versions")).toBeTruthy());
    expect(screen.getAllByText("stable")).toHaveLength(1);
    expect(screen.getAllByText("pre-release")).toHaveLength(1);
    // 113 947 537 bytes ≈ 108.7 MiB (punto decimal inglés).
    expect(screen.getByText(/108\.7 MiB/)).toBeTruthy();
    expect(screen.getAllByText("not published")).toHaveLength(1);
    expect(screen.getAllByText("not tested with this app")).toHaveLength(2);
    expect(screen.getByText("Last query")).toBeTruthy();
    expect(
      screen.getByText(
        "Your computer is compatible with Basalt. When installing it, the app will prepare 2 components.",
      ),
    ).toBeTruthy();
    const text = frontText(cachedReport, refreshedReport, compatReport);
    expect(spanishBits(text)).toEqual([]);
    // El nombre «Strata/Basalt» y las cifras no son jerga; «runtime» o
    // «backend» sí lo serían en Sencillo.
    expect(CHAT_JARGON_EN.exec(text)).toBeNull();
  });

  it("Avanzado: detalle de compatibilidad con etiquetas inglesas", async () => {
    mountCardEn("advanced");
    await waitFor(() => expect(screen.getByText(/^Facts about this computer: Windows x64/)).toBeTruthy());
    expect(screen.getByText("Manifest requirements")).toBeTruthy();
    expect(screen.getAllByText("met").length).toBeGreaterThan(0);
    expect(screen.getAllByText("not applicable").length).toBeGreaterThan(0);
    expect(screen.getAllByText("will be prepared at install")).toHaveLength(2);
    expect(screen.getAllByText(/^Evidence: /).length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "Query catalog" }));
    await waitFor(() => expect(screen.getByText("2 versions")).toBeTruthy());
    expect(screen.getByText("Tag")).toBeTruthy();
    expect(spanishBits(frontText(cachedReport, refreshedReport, compatReport))).toEqual([]);
  });

  it("la instalación en curso muestra su progreso en inglés", async () => {
    statusResponse = {
      inProgress: true,
      engineId: "basalt",
      version: "0.7.1",
      startedAtMs: 1_700_000_000_000,
      progress: {
        phase: "downloading",
        receivedBytes: 45 * 1024 * 1024,
        totalBytes: 76 * 1024 * 1024,
        packagesCollected: null,
        packagesTotal: null,
      },
    };
    compatReport.releases[0].recommended = {
      assetName: "basalt-v0.7.1-windows-x64.zip",
      packageIndex: 0,
      status: "compatible",
      detail: ui("common.data.literal", { text: "Coincide con este equipo y todos los requisitos están cumplidos." }),
    };
    mountCardEn();
    fireEvent.click(await screen.findByRole("button", { name: "Query catalog" }));
    await waitFor(() => expect(screen.getByText("Downloading… 45 of 76 MB")).toBeTruthy());
    expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
    expect(screen.getByLabelText("Bytes downloaded")).toBeTruthy();
    const install = screen.getAllByRole("button", { name: "Install" });
    expect(install).toHaveLength(1);
    expect((install[0] as HTMLButtonElement).disabled).toBe(true);
  });
});
