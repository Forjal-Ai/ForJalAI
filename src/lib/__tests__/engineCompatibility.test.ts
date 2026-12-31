/**
 * Pruebas del cliente de compatibilidad con este equipo (T1.4A).
 *
 * Alcance: la guarda del contrato (ninguna forma inesperada se pinta), los
 * catálogos cerrados de códigos (SO, arquitectura, extensiones, estados) y
 * la propagación honesta de los rechazos del backend. El veredicto en sí lo
 * produce el backend Rust (`src-tauri/src/engines/requirements.rs`) y se
 * prueba allí; aquí el IPC de Tauri se sustituye por un doble: ninguna
 * prueba lanza la app ni consulta la red.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un doble controlado (patrón del
// proyecto: `vi.hoisted` para que el mock vea la variable al hoistarse).
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

// Golden files de los contratos IPC: JSON REALMENTE serializado por Rust
// (generados por las pruebas
// `engine_compatibility_deja_un_golden_para_el_contrato_ipc` de
// `src-tauri/src/engines/requirements.rs` y
// `engine_installation_dependencies_deja_un_golden_para_el_contrato_ipc` de
// `src-tauri/src/engines/dependencies.rs`).
import engineCompatibilityGolden from "./fixtures/engine_compatibility.golden.json";
import engineInstallationGolden from "./fixtures/engine_installation_dependencies.golden.json";

import {
  AXIS_STATUS_LABEL,
  DEPENDENCY_STATUS_LABEL,
  PACKAGE_STATUS_LABEL,
  REQUIREMENT_KIND_LABEL,
  REQUIREMENT_STATUS_LABEL,
  SYSTEM_OS_LABEL,
  compareReleaseVersions,
  cpuExtensionLabel,
  engineCompatibility,
  engineInstallationDependencies,
  isAxisVerdict,
  isCompatibilityOverview,
  isDependencyCheckResult,
  isInstallationDependenciesCheck,
  isInstallationDependencyReport,
  isPackageEvaluation,
  isPackageRecommendation,
  isRequirementEvaluation,
  isReleaseCompatibility,
  newestInstallableAnyway,
  newestRecommendedRelease,
  simpleRecommendationSentence,
  systemFactsLabel,
  type CompatibilityOverviewDto,
  type InstallationDependencyReportDto,
  type ReleaseCompatibilityDto,
} from "../engineCompatibility";
import { isSystemFacts, type SystemFactsDto } from "../systemFacts";
import { ui } from "../../i18n/__tests__/englishKit";
import { uiText } from "../uiText";
import { ES } from "../../i18n";

/* ─────────────────── Fixture fiel al contrato de Rust ─────────────────── */

/** Hechos de la máquina de referencia del proyecto sonreados (T1.4B):
 *  2× RTX 5060 Ti, cc 12.0, CUDA 13, Windows x64 + AVX2. */
const FACTS: SystemFactsDto = {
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
    {
      index: 1,
      vendor: "nvidia",
      name: "NVIDIA GeForce RTX 5060 Ti",
      memoryKind: "vram",
      memoryTotalBytes: 17_103_323_136,
      memoryFreeBytes: 950_829_056,
      computeCapability: "12.0",
      architecture: null,
      driverVersion: "621.47",
      cudaDriverApi: 13,
      pciBus: "00000000:03:00.0",
      unknownReason: null,
    },
  ],
  probeNotes: [
    ui("common.data.literal", { text: "detección de GPUs no NVIDIA en Windows pendiente (la enumeración DXGI no se implementa en esta fase)" }),
  ],
  nvidiaDetectionConclusive: true,
  // Candidatos de Python base (T1.4C): la máquina de referencia los tiene.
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
};

/** Hechos mínimos bien formados (todo lo sondeable desconocido declarado). */
const FACTS_MINIMAL: SystemFactsDto = {
  os: null,
  osVersion: null,
  arch: null,
  cpuExtensions: [],
  osName: null,
  cpuModel: null,
  physicalCores: null,
  logicalCores: null,
  ramTotalBytes: null,
  ramAvailableBytes: null,
  ramSlots: null,
  diskFreeBytes: null,
  gpus: [],
  probeNotes: [],
  nvidiaDetectionConclusive: false,
  pythonBase: [],
  pythonBaseExcluded: [],
  librarySearchDirectories: [],
};

/** Panorama guionizado fiel al contrato de Rust (T1.4B + T1.4C): espejo del
 *  veredicto que el backend produce para Basalt en la máquina de referencia
 *  (Windows x64 + AVX2, 2× RTX 5060 Ti, SO 10.0.26100): dependencias del
 *  equipo satisfechas y las de instalación provisionables. */
function overview(): CompatibilityOverviewDto {
  return {
    engineId: "basalt",
    schemaVersion: 1,
    appliesToMin: "0.6.2",
    appliesToMax: null,
    facts: { ...FACTS },
    requirements: [
      {
        id: "windows-os-minimum",
        kind: "osVersion",
        status: "met",
        detail: ui("common.data.literal", { text: "La versión del SO de este equipo (10.0.26100) cumple el mínimo «10.0.18362»." }),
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
          ui("common.data.literal", { text: "Se encontró Python 3.12 o posterior en este equipo (con versión 3.12.10)." }),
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
          {
            assetName: "basalt-v0.7.1-linux-x64.tar.gz",
            packageIndex: 1,
            status: "otherPlatform",
            detail: ui("common.data.literal", { text: "El paquete es para Linux x64; este equipo es Windows x64." }),
            hardware: null,
            dependencies: null,
          },
        ],
      },
    ],
  };
}

/* ─────────────────── Guardas del contrato ─────────────────── */

describe("isCompatibilityOverview", () => {
  it("acepta panoramas fieles al contrato de Rust", () => {
    expect(isCompatibilityOverview(overview())).toBe(true);
  });

  it("rechaza formas inesperadas sin interpretarlas a medias", () => {
    expect(isCompatibilityOverview(null)).toBe(false);
    expect(isCompatibilityOverview("basalt")).toBe(false);
    expect(isCompatibilityOverview([])).toBe(false);
    // Campos obligatorios ausentes o de tipo incorrecto.
    expect(isCompatibilityOverview({ ...overview(), engineId: "" })).toBe(false);
    expect(isCompatibilityOverview({ ...overview(), schemaVersion: "1" })).toBe(false);
    expect(isCompatibilityOverview({ ...overview(), appliesToMin: 62 })).toBe(false);
    // La forma mínima sin claves obligatorias no es un panorama.
    expect(isCompatibilityOverview({ engineId: "basalt" })).toBe(false);
  });

  it("rechaza códigos fuera de los catálogos cerrados", () => {
    // Estado de requisito inventado.
    const badRequirement = overview();
    badRequirement.requirements[0] = {
      ...badRequirement.requirements[0],
      status: "maybe" as never,
    };
    expect(isCompatibilityOverview(badRequirement)).toBe(false);
    // Tipo de requisito inventado.
    const badKind = overview();
    badKind.requirements[0] = {
      ...badKind.requirements[0],
      kind: "gpuClock" as never,
    };
    expect(isCompatibilityOverview(badKind)).toBe(false);
    // Estado de paquete inventado.
    const badStatus = overview();
    badStatus.releases[0].assets[0] = {
      ...badStatus.releases[0].assets[0],
      status: "almost" as never,
    };
    expect(isCompatibilityOverview(badStatus)).toBe(false);
    // packageIndex negativo o fraccionario.
    const badIndex = overview();
    badIndex.releases[0].assets[0] = {
      ...badIndex.releases[0].assets[0],
      packageIndex: -1,
    };
    expect(isCompatibilityOverview(badIndex)).toBe(false);
    const fractionalIndex = overview();
    fractionalIndex.releases[0].recommended = {
      ...fractionalIndex.releases[0].recommended!,
      packageIndex: 1.5,
    };
    expect(isCompatibilityOverview(fractionalIndex)).toBe(false);
  });

  it("rechaza releases mal formadas (recomendado inválido, assets inválidos)", () => {
    const badRecommended = overview();
    badRecommended.releases[0].recommended = {
      assetName: "",
      packageIndex: 0,
      status: "unverified",
      detail: ui("common.data.literal", { text: "x" }),
    };
    expect(isReleaseCompatibility(badRecommended.releases[0])).toBe(false);
    expect(isCompatibilityOverview(badRecommended)).toBe(false);

    const badAssets = overview();
    (badAssets.releases[0].assets as unknown[]).push({ assetName: "x" });
    expect(isCompatibilityOverview(badAssets)).toBe(false);
  });
});

describe("isPackageRecommendation", () => {
  it("exige nombre, índice entero y código cerrado de estado", () => {
    const recommendation = overview().releases[0].recommended!;
    expect(isPackageRecommendation(recommendation)).toBe(true);
    expect(isPackageRecommendation({ ...recommendation, assetName: "" })).toBe(false);
    expect(isPackageRecommendation({ ...recommendation, packageIndex: -1 })).toBe(false);
    expect(isPackageRecommendation({ ...recommendation, status: "quizas" })).toBe(false);
    expect(isPackageRecommendation(null)).toBe(false);
  });
});

describe("isRequirementEvaluation / isPackageEvaluation", () => {
  it("exigen los campos del contrato con tipos correctos", () => {
    const requirement = overview().requirements[0];
    expect(isRequirementEvaluation(requirement)).toBe(true);
    expect(isRequirementEvaluation({ ...requirement, id: "" })).toBe(false);
    expect(isRequirementEvaluation({ ...requirement, detail: 42 })).toBe(false);
    expect(isRequirementEvaluation({ ...requirement, assumed: "false" })).toBe(false);
    expect(
      isRequirementEvaluation({ ...requirement, evidenceSource: 7 }),
    ).toBe(false);

    const asset = overview().releases[0].assets[0];
    expect(isPackageEvaluation(asset)).toBe(true);
    expect(isPackageEvaluation({ ...asset, assetName: "" })).toBe(false);
    expect(isPackageEvaluation({ ...asset, packageIndex: null })).toBe(true);
    expect(isPackageEvaluation({ ...asset, packageIndex: "0" })).toBe(false);
  });
});

describe("isSystemFacts (catálogos cerrados del backend)", () => {
  it("acepta hechos fieles, incluidos los desconocidos declarados", () => {
    expect(isSystemFacts(FACTS)).toBe(true);
    expect(isSystemFacts(FACTS_MINIMAL)).toBe(true);
    expect(
      isSystemFacts({
        ...FACTS_MINIMAL,
        os: "linux",
        osVersion: "6.8",
        arch: "arm64",
      }),
    ).toBe(true);
  });

  it("rechaza SO, arquitectura o extensiones fuera del catálogo", () => {
    expect(isSystemFacts({ ...FACTS, os: "freebsd" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, os: "Windows" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, arch: "riscv64" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, arch: "x86" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, cpuExtensions: ["sse4"] })).toBe(false);
    expect(isSystemFacts({ ...FACTS, cpuExtensions: "avx2" })).toBe(false);
    expect(isSystemFacts({ os: "windows" })).toBe(false);
    expect(isSystemFacts(null)).toBe(false);
  });

  it("rechaza campos del sondeo mal formados (T1.4B)", () => {
    expect(isSystemFacts({ ...FACTS, ramTotalBytes: -1 })).toBe(false);
    expect(isSystemFacts({ ...FACTS, physicalCores: 12.5 })).toBe(false);
    expect(isSystemFacts({ ...FACTS, nvidiaDetectionConclusive: "sí" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, probeNotes: [42] })).toBe(false);
    expect(isSystemFacts({ ...FACTS, gpus: {} })).toBe(false);
  });

  it("rechaza GPUs con vendor o tipo de memoria fuera del catálogo", () => {
    const gpu = FACTS.gpus[0];
    expect(
      isSystemFacts({ ...FACTS, gpus: [{ ...gpu, vendor: "matrox" }] }),
    ).toBe(false);
    expect(
      isSystemFacts({ ...FACTS, gpus: [{ ...gpu, memoryKind: "optane" }] }),
    ).toBe(false);
    expect(
      isSystemFacts({ ...FACTS, gpus: [{ ...gpu, cudaDriverApi: -3 }] }),
    ).toBe(false);
    expect(isSystemFacts({ ...FACTS, gpus: [{ index: 0 }] })).toBe(false);
  });
});

describe("isAxisVerdict (ejes del veredicto, T1.4B)", () => {
  const evaluation = overview().releases[0].assets[0];

  it("acepta veredictos fieles", () => {
    expect(isAxisVerdict(evaluation.hardware)).toBe(true);
    expect(isAxisVerdict(evaluation.dependencies)).toBe(true);
    // T3b 4b-3 (D6 A): el detalle es un texto con código; una frase suelta, no.
    expect(isAxisVerdict({ status: "incompatible", detail: ui("compat.hardware.compatible") })).toBe(true);
    expect(isAxisVerdict({ status: "incompatible", detail: "x" })).toBe(false);
  });

  it("rechaza estados inventados y formas incompletas", () => {
    expect(isAxisVerdict({ status: "maybe", detail: "x" })).toBe(false);
    expect(isAxisVerdict({ status: "compatible" })).toBe(false);
    expect(isAxisVerdict({ detail: "x" })).toBe(false);
    expect(isAxisVerdict(null)).toBe(false);
    // Un paquete de otra plataforma lleva ejes `null`: no son veredictos.
    expect(overview().releases[0].assets[1].hardware).toBeNull();
  });
});

describe("isDependencyCheckResult / isInstallationDependencyReport (T1.4C)", () => {
  it("acepta comprobaciones fieles al contrato de Rust", () => {
    const dependency = overview().dependencies[0];
    expect(isDependencyCheckResult(dependency)).toBe(true);
  });

  it("rechaza códigos fuera de los catálogos cerrados y formas incompletas", () => {
    const dependency = overview().dependencies[0];
    expect(isDependencyCheckResult({ ...dependency, status: "quizas" })).toBe(false);
    expect(isDependencyCheckResult({ ...dependency, checkType: "cuda" })).toBe(false);
    expect(
      isDependencyCheckResult({ ...dependency, provision: "app" }),
    ).toBe(false);
    expect(isDependencyCheckResult({ ...dependency, foundPaths: [42] })).toBe(false);
    expect(isDependencyCheckResult({ ...dependency, requirementId: "" })).toBe(false);
    expect(isDependencyCheckResult(null)).toBe(false);
  });

  it("acepta informes de instalación fieles", () => {
    const report: InstallationDependencyReportDto = {
      exePath: "C:\\IA-Local\\Engines\\Basalt-0.7.0\\bin\\basalt.exe",
      engineId: "basalt",
      // T1.5B (fix 3): versión inferida del directorio + presencia del
      // recibo de la app.
      version: "0.7.0",
      appManaged: true,
      ready: false,
      pendingCount: 2,
      checks: overview().dependencies,
      notes: [ui("common.data.literal", { text: "Se omitió el directorio de búsqueda «X»: queda fuera del ámbito autorizado." })],
    };
    expect(isInstallationDependencyReport(report)).toBe(true);
    // La versión es candidata o `null` (nunca un número ni ausente).
    expect(isInstallationDependencyReport({ ...report, version: undefined })).toBe(false);
    expect(isInstallationDependencyReport({ ...report, version: null })).toBe(true);
    expect(isInstallationDependencyReport({ ...report, version: 7 })).toBe(false);
    // La procedencia es un booleano (la presencia del recibo).
    expect(isInstallationDependencyReport({ ...report, appManaged: false })).toBe(true);
    expect(isInstallationDependencyReport({ ...report, appManaged: "sí" })).toBe(false);
    expect(isInstallationDependencyReport({ ...report, exePath: "" })).toBe(false);
    expect(isInstallationDependencyReport({ ...report, ready: "no" })).toBe(false);
    expect(
      isInstallationDependencyReport({
        ...report,
        checks: [{ requirementId: "x" }],
      }),
    ).toBe(false);
    expect(isInstallationDependencyReport([])).toBe(false);
  });
});

/* ─────────── Regresión del contrato con el JSON real de Rust ─────────── */

describe("regresión del contrato IPC con el JSON real de Rust (golden file)", () => {
  // El golden es una MATRIZ de dos panoramas generados por la serialización
  // REAL de Rust (`engine_compatibility_deja_un_golden_para_el_contrato_ipc`):
  // en el contexto de catálogo las dependencias de instalación son siempre
  // `provisionable`, así que un solo panorama no cubre los CUATRO estados.
  // Panorama A aporta `satisfied`; panorama B aporta `unknown` y `missing`.
  // Si Rust cambia la serialización (nombre, camelCase, enum, null/ausente),
  // ESTA prueba rompe: es la guarda que la validación manual no detectó.
  const golden = engineCompatibilityGolden as unknown;

  it("es una matriz de panoramas fieles al contrato de Rust", () => {
    expect(Array.isArray(golden)).toBe(true);
    const overviews = golden as unknown[];
    expect(overviews.length).toBeGreaterThanOrEqual(2);
    for (const overview of overviews) {
      // La guarda COMPLETA del panorama (hechos + requisitos + dependencias +
      // releases): cualquier desajuste de forma lo rechaza aquí.
      expect(isCompatibilityOverview(overview)).toBe(true);
    }
  });

  it("cubre los CUATRO estados de dependencia en la unión de panoramas", () => {
    const overviews = golden as CompatibilityOverviewDto[];
    const estados = new Set<string>();
    for (const panorama of overviews) {
      for (const dependency of panorama.dependencies) {
        estados.add(dependency.status);
      }
    }
    for (const esperado of [
      "satisfied",
      "provisionable",
      "missing",
      "unknown",
    ]) {
      expect(estados.has(esperado)).toBe(true);
    }
  });

  it("la fuente del Python base viaja en camelCase (el desajuste real)", () => {
    const overviews = golden as CompatibilityOverviewDto[];
    const fuentes = overviews
      .flatMap((panorama) => panorama.facts.pythonBase)
      .map((candidate) => candidate.source);
    expect(fuentes.length).toBeGreaterThan(0);
    for (const fuente of fuentes) {
      // `knownDirectory` (camelCase), NUNCA `knowndirectory` (minúsculas):
      // el fallo de la validación manual de T1.4C.
      expect(["path", "knownDirectory"]).toContain(fuente);
    }
  });
});

describe("regresión del contrato de dependencias de instalaciones (golden file)", () => {
  // Golden generado por la serialización REAL de Rust del comando
  // `engine_installation_dependencies` (`InstallationDependenciesCheck`):
  // cuatro informes que cubren los CUATRO estados de dependencia Y el
  // contraste de la preparación de la app (recibo + marcador de la venv).
  // Si Rust cambia la serialización, ESTA prueba rompe.
  const golden = engineInstallationGolden as unknown;

  it("acepta el resultado REAL de Rust (guarda completa del lote)", () => {
    expect(isInstallationDependenciesCheck(golden)).toBe(true);
  });

  it("cubre los CUATRO estados de dependencia en la unión de informes", () => {
    const check = golden as import("../engineCompatibility").InstallationDependenciesCheckDto;
    const estados = new Set<string>();
    for (const report of check.reports) {
      for (const dependency of report.checks) {
        estados.add(dependency.status);
      }
    }
    for (const esperado of [
      "satisfied",
      "provisionable",
      "missing",
      "unknown",
    ]) {
      expect(estados.has(esperado)).toBe(true);
    }
  });

  it("los avisos de búsqueda viajan a nivel de lote (no por instalación)", () => {
    const check = golden as import("../engineCompatibility").InstallationDependenciesCheckDto;
    // Los avisos de búsqueda son del EQUIPO: viven en `searchNotes` (una vez),
    // no repetidos en cada informe. Un directorio del PATH que no existe se
    // declara informativo (no fallo).
    expect(check.searchNotes.length).toBeGreaterThan(0);
    expect(
      check.searchNotes.some((note) => uiText(note, ES).includes("informativo, no es un fallo")),
    ).toBe(true);
    for (const report of check.reports) {
      // Ningún informe lleva avisos de búsqueda del equipo.
      for (const note of report.notes) {
        expect(note).not.toContain("directorio de búsqueda");
      }
    }
  });
});

describe("engineInstallationDependencies (wrapper del comando IPC)", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("invoca el comando con las rutas y acepta el resultado REAL de Rust", async () => {
    const goldenCheck = engineInstallationGolden as unknown as import("../engineCompatibility").InstallationDependenciesCheckDto;
    invokeMock.mockResolvedValue(goldenCheck);
    const result = await engineInstallationDependencies([
      "C:\\ficticio\\instalacion\\bin\\basalt.exe",
    ]);
    expect(invokeMock).toHaveBeenCalledWith("engine_installation_dependencies", {
      exePaths: ["C:\\ficticio\\instalacion\\bin\\basalt.exe"],
    });
    expect(result).toEqual(goldenCheck);
  });

  it("rechaza una forma inesperada: nunca se pinta a medias", async () => {
    // Un array de informes (la forma VIEJA, antes del wrapper de T1.4C) ya no
    // es válida: el contrato es el objeto { reports, searchNotes }.
    invokeMock.mockResolvedValue([
      { exePath: "x", engineId: null, ready: false, pendingCount: 0, checks: [], notes: [] },
    ]);
    await expect(
      engineInstallationDependencies(["C:\\x\\basalt.exe"]),
    ).rejects.toThrow("forma inesperada");
  });

  it("propaga el rechazo real del backend: jamás un informe inventado", async () => {
    invokeMock.mockRejectedValue(new Error("comando no registrado"));
    await expect(
      engineInstallationDependencies(["C:\\x\\basalt.exe"]),
    ).rejects.toThrow("comando no registrado");
  });
});

/* ─────────────────── Wrapper del comando IPC ─────────────────── */

describe("engineCompatibility", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("invoca el comando con el identificador del motor y valida la respuesta", async () => {
    const data = overview();
    invokeMock.mockResolvedValue(data);
    const result = await engineCompatibility("basalt");
    expect(invokeMock).toHaveBeenCalledWith("engine_compatibility", {
      engineId: "basalt",
    });
    expect(result).toEqual(data);
  });

  it("acepta el panorama REAL de Rust (golden) a través del wrapper", async () => {
    // El JSON realmente serializado por Rust pasa el wrapper completo: la
    // interfaz no rechaza lo que el backend produce de verdad.
    const goldenPanorama = (engineCompatibilityGolden as unknown as CompatibilityOverviewDto[])[0];
    invokeMock.mockResolvedValue(goldenPanorama);
    const result = await engineCompatibility("basalt");
    expect(result).toEqual(goldenPanorama);
  });

  it("rechaza una respuesta con forma inesperada: nunca se pinta a medias", async () => {
    invokeMock.mockResolvedValue({ engineId: "basalt" });
    await expect(engineCompatibility("basalt")).rejects.toThrow("forma inesperada");
  });

  it("propaga el rechazo real del backend: jamás un veredicto inventado", async () => {
    invokeMock.mockRejectedValue(new Error("comando no registrado"));
    await expect(engineCompatibility("basalt")).rejects.toThrow("comando no registrado");
  });
});

/* ─────────────────── Etiquetas (exhaustividad de los códigos) ─────────────────── */

describe("etiquetas de la interfaz", () => {
  it("cubren todos los códigos cerrados del contrato", () => {
    for (const status of [
      "met",
      "notMet",
      "unknown",
      "notApplicable",
      "preparable",
    ] as const) {
      expect(REQUIREMENT_STATUS_LABEL[status]).toBeTruthy();
    }
    // T1.5A (corrección): «preparable» (la dependencia la prepara la app al
    // instalar) tiene su propia etiqueta LLANA: nunca se muestra como
    // «cumplido» — todavía no hay nada que verificar en el equipo—.
    expect(REQUIREMENT_STATUS_LABEL.preparable).toBe("se preparará al instalar");
    expect(REQUIREMENT_STATUS_LABEL.preparable).not.toBe(
      REQUIREMENT_STATUS_LABEL.met,
    );
    for (const status of [
      "compatible",
      "incompatible",
      "unverified",
      "otherPlatform",
      "noPackage",
      "machineUnknown",
      "outOfManifestRange",
    ] as const) {
      expect(PACKAGE_STATUS_LABEL[status]).toBeTruthy();
    }
    for (const kind of [
      "osVersion",
      "cpuExtension",
      "runtimeDependency",
      "memoryMinimum",
      "diskMinimum",
    ] as const) {
      expect(REQUIREMENT_KIND_LABEL[kind]).toBeTruthy();
    }
    for (const os of ["windows", "linux", "macos"] as const) {
      expect(SYSTEM_OS_LABEL[os]).toBeTruthy();
    }
    expect(cpuExtensionLabel("avx2")).toBe("AVX2");
    expect(cpuExtensionLabel("avx512f")).toBe("AVX-512 (avx512f)");
  });

  it("describen los hechos del sistema declarando lo desconocido", () => {
    expect(systemFactsLabel(FACTS)).toBe("Windows x64 · CPU: AVX2");
    expect(systemFactsLabel(FACTS_MINIMAL)).toBe("SO desconocido arquitectura desconocida");
    expect(
      systemFactsLabel({
        ...FACTS_MINIMAL,
        os: "linux",
        arch: "x64",
        cpuExtensions: ["avx2"],
      }),
    ).toBe("Linux x64 · CPU: AVX2");
  });

  it("cubren también los estados de los ejes del veredicto (T1.4B) y de las dependencias (T1.4C)", () => {
    for (const status of ["compatible", "incompatible", "unverified"] as const) {
      expect(AXIS_STATUS_LABEL[status]).toBeTruthy();
    }
    for (const status of [
      "satisfied",
      "provisionable",
      "missing",
      "unknown",
    ] as const) {
      expect(DEPENDENCY_STATUS_LABEL[status]).toBeTruthy();
    }
  });
});

/* ─────────── Selección de la versión recomendada ─────────── */

describe("compareReleaseVersions (comparación numérica, espejo del backend)", () => {
  it("compara núcleos numéricamente, nunca lexicográficamente", () => {
    expect(compareReleaseVersions("0.10.0", "0.9.0")).toBeGreaterThan(0);
    expect(compareReleaseVersions("0.9.0", "0.10.0")).toBeLessThan(0);
    expect(compareReleaseVersions("0.7.1", "0.7.1")).toBe(0);
    // Relleno con ceros: `0.7` = `0.7.0`.
    expect(compareReleaseVersions("0.7", "0.7.0")).toBe(0);
    expect(compareReleaseVersions("1.0", "0.99.99")).toBeGreaterThan(0);
  });

  it("con núcleos iguales, la estable precede a la de prerelease", () => {
    expect(compareReleaseVersions("0.8.0", "0.8.0-rc1")).toBeGreaterThan(0);
    expect(compareReleaseVersions("0.8.0-rc1", "0.8.0")).toBeLessThan(0);
    expect(compareReleaseVersions("0.8.0-rc1", "0.8.0-rc1")).toBe(0);
  });

  it("versiones no analizables se tratan como iguales (no se afirma superioridad)", () => {
    expect(compareReleaseVersions("abc", "0.7.1")).toBe(0);
    expect(compareReleaseVersions("", "0.7.1")).toBe(0);
  });
});

describe("newestInstallableAnyway (T6)", () => {
  it("con la salida real de Rust: solo la ofrece si lo único que falla es la tarjeta", () => {
    const offers = (engineCompatibilityGolden as unknown as CompatibilityOverviewDto[]).map(
      (overview) => newestInstallableAnyway(overview.releases)?.version ?? null,
    );
    expect(offers).toEqual([null, null, "0.7.1"]);
  });

  it("de varias, la más nueva", () => {
    const [release] = (engineCompatibilityGolden[2] as unknown as CompatibilityOverviewDto).releases;
    const older = { ...release!, version: "0.6.9" };
    const newer = { ...release!, version: "0.7.10" };
    expect(newestInstallableAnyway([older, newer, release!])?.version).toBe("0.7.10");
  });
});

describe("newestRecommendedRelease", () => {
  function rel(
    version: string | null,
    inRange: boolean,
    recommended: boolean,
  ): ReleaseCompatibilityDto {
    return {
      releaseId: 1,
      tag: `v${version ?? "?"}`,
      version,
      versionRecognized: version !== null,
      inRange,
      recommended: recommended
        ? {
            assetName: "paquete.zip",
            packageIndex: 0,
            status: "unverified",
            detail: ui("common.data.literal", { text: "x" }),
          }
        : null,
      installableAnyway: null,
      assets: [],
    };
  }

  it("elige la MÁS RECIENTE en rango con paquete, no la primera del catálogo", () => {
    // Orden de catálogo (GitHub devuelve lo más reciente primero) pero la
    // selección es por versión: la más vieja aparece primero a propósito.
    const newest = newestRecommendedRelease([
      rel("0.7.1", true, true),
      rel("0.10.0", true, true),
      rel("0.9.0", true, true),
    ]);
    expect(newest?.version).toBe("0.10.0");
  });

  it("descarta las fuera de rango y las sin paquete recomendado", () => {
    const newest = newestRecommendedRelease([
      rel("0.5.7", false, false),
      rel("0.8.0-rc1", true, false),
      rel("0.7.1", true, true),
      rel("0.6.2", false, true),
    ]);
    expect(newest?.version).toBe("0.7.1");
  });

  it("devuelve null si no hay ninguna candidata (no se recomienda a ciegas)", () => {
    expect(newestRecommendedRelease([])).toBeNull();
    expect(newestRecommendedRelease([rel("0.5.7", false, true)])).toBeNull();
    expect(newestRecommendedRelease([rel("0.8.0-rc1", true, false)])).toBeNull();
  });
});

describe("simpleRecommendationSentence (frase de modo sencillo)", () => {
  const ASSET = "basalt-v0.7.2-windows-x64.zip";

  /** Release recomendada con los DOS ejes del veredicto guionizados. */
  function releaseWithAxes(
    hardware: "compatible" | "incompatible" | "unverified",
    dependencies: "compatible" | "incompatible" | "unverified",
  ): ReleaseCompatibilityDto {
    return {
      releaseId: 1,
      tag: "v0.7.2",
      version: "0.7.2",
      versionRecognized: true,
      inRange: true,
      recommended: { assetName: ASSET, packageIndex: 0, status: "unverified", detail: ui("common.data.literal", { text: "x" }) },
      installableAnyway: null,
      assets: [
        {
          assetName: ASSET,
          packageIndex: 0,
          status: "unverified",
          detail: ui("common.data.literal", { text: "x" }),
          hardware: { status: hardware, detail: ui("common.data.literal", { text: "x" }) },
          dependencies: { status: dependencies, detail: ui("common.data.literal", { text: "x" }) },
        },
      ],
    };
  }

  function overviewWith(release: ReleaseCompatibilityDto): CompatibilityOverviewDto {
    return { ...overview(), releases: [release] };
  }

  it("hardware verificado y dependencias que la app preparará: frase de la máquina de referencia", () => {
    // 2× RTX 5060 Ti (hardware compatible) + 2 dependencias que la app
    // prepara al instalar: la frase lo dice, sin afirmar lo no verificado.
    const sentence = simpleRecommendationSentence(
      overviewWith(releaseWithAxes("compatible", "unverified")),
      "Basalt",
    );
    expect(sentence).toBe(
      "Tu equipo es compatible con Basalt. Al instalarlo, la app preparará 2 componentes.",
    );
  });

  it("hardware sin verificar declara la duda de la GPU", () => {
    const sentence = simpleRecommendationSentence(
      overviewWith(releaseWithAxes("unverified", "unverified")),
      "Basalt",
    );
    expect(sentence).toBe(
      "Aún no podemos comprobar tu tarjeta gráfica, así que no sabemos si funcionará.",
    );
  });

  it("hardware compatible con componentes que faltan: detalla lo que falta", () => {
    const conFaltantes: CompatibilityOverviewDto = {
      ...overview(),
      dependencies: [
        {
          requirementId: "cuda-13-runtime-libraries-windows",
          name: ui("common.data.literal", { text: "CUDA 13: bibliotecas de runtime" }),
          checkType: "sharedLibrary",
          minVersion: null,
          status: "missing",
          provision: "userAction",
          detail: ui("common.data.literal", { text: "x" }),
          foundPaths: [],
          evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
          guidance: null,
          simpleLabel: ui("common.data.literal", { text: "las bibliotecas CUDA 13" }),
        },
        {
          requirementId: "python-venv",
          name: ui("common.data.literal", { text: "Python 3.12+ en la .venv" }),
          checkType: "pythonVenv",
          minVersion: "3.12",
          status: "missing",
          provision: "userAction",
          detail: ui("common.data.literal", { text: "x" }),
          foundPaths: [],
          evidenceSource: ui("common.data.literal", { text: "docs/platforms.md del paquete oficial" }),
          guidance: null,
          simpleLabel: ui("common.data.literal", { text: "el entorno Python del motor" }),
        },
      ],
      releases: [releaseWithAxes("compatible", "unverified")],
    };
    const sentence = simpleRecommendationSentence(conFaltantes, "Basalt");
    expect(sentence).toBe(
      "Tu equipo es compatible con Basalt. Para usarlo faltan las bibliotecas CUDA 13, el entorno Python del motor.",
    );
  });

  it("un componente que falta se dice en singular", () => {
    const uno: CompatibilityOverviewDto = {
      ...overview(),
      dependencies: [
        {
          requirementId: "python-venv",
          name: ui("common.data.literal", { text: "Python 3.12+ en la .venv" }),
          checkType: "pythonVenv",
          minVersion: "3.12",
          status: "missing",
          provision: "userAction",
          detail: ui("common.data.literal", { text: "x" }),
          foundPaths: [],
          evidenceSource: ui("common.data.literal", { text: "README.md" }),
          guidance: null,
          simpleLabel: ui("common.data.literal", { text: "el entorno Python del motor" }),
        },
      ],
      releases: [releaseWithAxes("compatible", "unverified")],
    };
    expect(simpleRecommendationSentence(uno, "Basalt")).toBe(
      "Tu equipo es compatible con Basalt. Para usarlo falta el entorno Python del motor.",
    );
  });

  it("declara el cumplimiento cuando todo lo comprobable está cumplido", () => {
    const compatible = releaseWithAxes("compatible", "compatible");
    compatible.recommended = {
      ...compatible.recommended!,
      status: "compatible",
    };
    const sentence = simpleRecommendationSentence(overviewWith(compatible), "Basalt");
    expect(sentence).toBe(
      "Basalt funcionará en tu equipo. Al instalarlo, la app preparará 2 componentes.",
    );
  });

  it("declara el cumplimiento con la frase llana cuando no hay nada pendiente", () => {
    const sinNada: CompatibilityOverviewDto = {
      ...overview(),
      dependencies: [],
    };
    const compatible = releaseWithAxes("compatible", "compatible");
    compatible.recommended = {
      ...compatible.recommended!,
      status: "compatible",
    };
    const sentence = simpleRecommendationSentence(
      { ...sinNada, releases: [compatible] },
      "Basalt",
    );
    expect(sentence).toBe("Basalt funcionará en tu equipo.");
  });

  it("NO contiene términos prohibidos en modo sencillo", () => {
    for (const release of [
      releaseWithAxes("compatible", "unverified"),
      releaseWithAxes("unverified", "unverified"),
    ]) {
      const sentence = simpleRecommendationSentence(overviewWith(release), "Basalt");
      for (const forbidden of [
        "manifiesto",
        "acelerador",
        "compute capability",
        "runtime",
        "avx512f",
        "cuda-13-runtime-libraries",
        "requisito",
        "t1.4c",
      ]) {
        expect(sentence.toLowerCase()).not.toContain(forbidden);
      }
    }
  });

  it("sin candidata declara que no hay versión con paquete, sin jerga", () => {
    const sentence = simpleRecommendationSentence(
      { ...overview(), releases: [] },
      "Basalt",
    );
    expect(sentence).toBe(
      "Todavía no hay ninguna versión publicada con paquete para este equipo.",
    );
  });

  it("sin nombre de motor usa la versión como sujeto (no inventa nombres)", () => {
    const sentence = simpleRecommendationSentence(
      overviewWith(releaseWithAxes("compatible", "compatible")),
      "",
    );
    // Estado declarado `unverified` sin nombre de motor: la versión identifica.
    expect(sentence).toContain("la versión 0.7.2");
  });
});
