/**
 * «Motores» (T1.8): estado llano de cada motor y motivo de incompatibilidad
 * derivados SOLO de la evaluación existente. Las variantes parten del JSON
 * REAL que serializa Rust (golden de `engine_compatibility`).
 */
import { describe, expect, it } from "vitest";
import engineCompatibilityGolden from "./fixtures/engine_compatibility.golden.json";
import {
  isCompatibilityOverview,
  type CompatibilityOverviewDto,
  type InstallationDependencyReportDto,
} from "../engineCompatibility";
import type { EngineInstallationDto } from "../engineInstallations";
import {
  engineIncompatibilityReason,
  engineRowState,
  primaryInstallation,
} from "../engineOverview";
import { ui } from "../../i18n/__tests__/englishKit";

function golden(index: number): CompatibilityOverviewDto {
  const value: unknown = structuredClone((engineCompatibilityGolden as unknown[])[index]);
  if (!isCompatibilityOverview(value)) throw new Error("golden con forma inesperada");
  return value;
}

/** Variante sin paquete recomendado y con el eje de hardware rechazado
 *  (lo que el backend produce cuando la tarjeta no cumple). */
function hardwareRejected(): CompatibilityOverviewDto {
  const overview = golden(0);
  for (const release of overview.releases) {
    release.recommended = null;
    for (const asset of release.assets) {
      if (asset.hardware !== null) {
        asset.status = "incompatible";
        asset.hardware = {
          status: "incompatible",
          detail: ui("common.data.literal", { text: "Hardware: este equipo no cumple: acelerador: …." }),
        };
      }
    }
  }
  return overview;
}

function nvidiaGpu(name: string | null) {
  return {
    index: 0,
    vendor: "nvidia" as const,
    name,
    memoryKind: "vram" as const,
    memoryTotalBytes: 25_769_803_776,
    memoryFreeBytes: null,
    computeCapability: "8.6",
    architecture: null,
    driverVersion: null,
    cudaDriverApi: null,
    pciBus: null,
    unknownReason: null,
  };
}

describe("engineIncompatibilityReason", () => {
  it("con versión recomendada para este equipo no afirma incompatibilidad", () => {
    expect(engineIncompatibilityReason(golden(0))).toBeNull();
  });

  it("un rechazo por componentes que faltan (hardware sin verificar) NO es incompatibilidad del motor", () => {
    // Golden real: paquete `incompatible` por dependencias, eje de hardware
    // `unverified`: no se afirma nada.
    expect(engineIncompatibilityReason(golden(1))).toBeNull();
  });

  it("con el hardware rechazado y una tarjeta NVIDIA detectada, nombra la tarjeta", () => {
    const overview = hardwareRejected();
    overview.facts.gpus = [nvidiaGpu("NVIDIA GeForce RTX 3090")];
    overview.facts.nvidiaDetectionConclusive = true;
    expect(engineIncompatibilityReason(overview)).toBe(
      "tu tarjeta gráfica (NVIDIA GeForce RTX 3090) no es de las que admite",
    );
  });

  it("sin tarjetas NVIDIA solo lo afirma si la detección concluyó", () => {
    const overview = hardwareRejected();
    overview.facts.gpus = [];
    overview.facts.nvidiaDetectionConclusive = true;
    expect(engineIncompatibilityReason(overview)).toBe("necesita una tarjeta gráfica NVIDIA");
    overview.facts.nvidiaDetectionConclusive = false;
    expect(engineIncompatibilityReason(overview)).toBeNull();
  });

  it("un requisito del equipo no cumplido da su motivo llano", () => {
    const overview = hardwareRejected();
    const os = overview.requirements.find((requirement) => requirement.kind === "osVersion");
    expect(os).toBeDefined();
    os!.status = "notMet";
    expect(engineIncompatibilityReason(overview)).toBe(
      "necesita una versión más reciente del sistema operativo",
    );
  });
});

function installation(overrides: Partial<EngineInstallationDto>): EngineInstallationDto {
  return {
    id: "inst",
    engineId: "basalt",
    exePath: "C:\\ficticio\\basalt.exe",
    version: "0.7.1",
    versionBasis: "known",
    platform: "windows",
    verification: "exeExists",
    compatibility: "unknown",
    source: "appInstallation",
    ...overrides,
  };
}

function dependencies(ready: boolean): InstallationDependencyReportDto {
  return {
    exePath: "C:\\ficticio\\basalt.exe",
    engineId: "basalt",
    version: "0.7.1",
    appManaged: true,
    ready,
    pendingCount: ready ? 0 : 2,
    checks: [],
    notes: [],
  };
}

describe("engineRowState", () => {
  it("cubre los cuatro estados sin afirmar lo que no se sabe", () => {
    expect(
      engineRowState({
        installation: null,
        dependencies: null,
        recommendedVersion: "0.7.1",
        appInstalledVersions: [],
      }),
    ).toBe("notInstalled");
    expect(
      engineRowState({
        installation: installation({}),
        dependencies: dependencies(false),
        recommendedVersion: "0.7.1",
        appInstalledVersions: ["0.7.1"],
      }),
    ).toBe("needsPrepare");
    expect(
      engineRowState({
        installation: installation({ version: "0.6.2" }),
        dependencies: dependencies(true),
        recommendedVersion: "0.7.1",
        appInstalledVersions: ["0.6.2"],
      }),
    ).toBe("updateAvailable");
    expect(
      engineRowState({
        installation: installation({}),
        dependencies: dependencies(true),
        recommendedVersion: "0.7.1",
        appInstalledVersions: ["0.7.1"],
      }),
    ).toBe("ready");
    // Sin comprobación de dependencias no se declara «Falta preparar».
    expect(
      engineRowState({
        installation: installation({}),
        dependencies: null,
        recommendedVersion: null,
        appInstalledVersions: [],
      }),
    ).toBe("ready");
  });

  it("no ofrece «versión nueva» si la recomendada ya la instaló la app", () => {
    expect(
      engineRowState({
        installation: installation({ version: "0.6.2", source: "systemPath" }),
        dependencies: dependencies(true),
        recommendedVersion: "0.7.1",
        appInstalledVersions: ["0.7.1"],
      }),
    ).toBe("ready");
  });
});

describe("primaryInstallation", () => {
  it("prefiere la instalación de la app con la versión más alta", () => {
    const chosen = primaryInstallation([
      installation({ id: "detectada", version: "0.9.0", source: "systemPath" }),
      installation({ id: "app-vieja", version: "0.6.2" }),
      installation({ id: "app-nueva", version: "0.7.1" }),
    ]);
    expect(chosen?.id).toBe("app-nueva");
    expect(primaryInstallation([])).toBeNull();
  });
});
