/**
 * Pruebas del cliente del catálogo remoto de motores (T1.3).
 *
 * Alcance: las guardas del contrato (ninguna forma inesperada se pinta), el
 * descarte declarado de entradas inválidas, los wrappers IPC y las etiquetas
 * de formato. El catálogo en sí vive en Rust (`src-tauri/src/engines/catalog.rs`)
 * y se prueba allí con transportes de prueba aislados; aquí el IPC de Tauri
 * se sustituye por un doble: ninguna prueba depende de GitHub.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

// Golden file del contrato IPC del asset: JSON REALMENTE serializado por Rust
// (generado por la prueba `el_contrato_ipc_del_asset_incluye_assetid_y_deja_un_golden`
// de `src-tauri/src/engines/catalog.rs`).
import catalogAssetGolden from "./fixtures/engine_catalog_asset.golden.json";

// El puente IPC de Tauri se sustituye por un doble controlado (patrón del
// proyecto: `vi.hoisted` para que el mock vea la variable al hoistarse).
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import {
  CATALOG_TESTED_LABEL,
  RELEASE_CHANNEL_LABEL,
  catalogSourceLabel,
  engineCatalogGet,
  engineCatalogRefresh,
  formatCatalogSize,
  formatCatalogTime,
  isCatalogAsset,
  isCatalogRelease,
  isCatalogReport,
  isCatalogSource,
  isUpdateCandidate,
  type CatalogAssetDto,
  type CatalogReleaseDto,
  type CatalogReportDto,
} from "../engineCatalog";

/** Informe fiel a la serialización de Rust (la fija una prueba Rust). */
function reportFixture(overrides: Partial<CatalogReportDto> = {}): CatalogReportDto {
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
            downloadUrl: "https://github.com/jesdga95/basalt/releases/download/v0.7.1/basalt-v0.7.1-windows-x64.zip",
            digest: "sha256:bc39b60e2929ca274f693b7c7a76e988698a052a37c36f90765d9bac1aebe65c",
            platform: { os: "windows", arch: "x64" },
          },
        ],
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
    ...overrides,
  };
}

describe("isCatalogSource (catálogo cerrado de fuentes)", () => {
  it("acepta solo la fuente githubReleases bien formada", () => {
    expect(isCatalogSource({ kind: "githubReleases", owner: "jesdga95", repo: "basalt" })).toBe(true);
    expect(isCatalogSource({ kind: "githubReleases", owner: "", repo: "basalt" })).toBe(false);
    expect(isCatalogSource({ kind: "gitlab", owner: "x", repo: "y" })).toBe(false);
    expect(isCatalogSource(null)).toBe(false);
    expect(isCatalogSource("githubReleases")).toBe(false);
  });
});

describe("isCatalogRelease / isCatalogAsset", () => {
  it("acepta releases y assets fieles al contrato de Rust", () => {
    const report = reportFixture();
    expect(isCatalogRelease(report.releases[0])).toBe(true);
    expect(isCatalogAsset(report.releases[0].assets[0])).toBe(true);
  });

  it("rechaza formas inesperadas sin interpretarlas a medias", () => {
    const release = reportFixture().releases[0];
    expect(isCatalogRelease(null)).toBe(false);
    expect(isCatalogRelease({ ...release, id: undefined })).toBe(false);
    expect(isCatalogRelease({ ...release, tag: "" })).toBe(false);
    // Canal: código cerrado.
    expect(isCatalogRelease({ ...release, channel: "beta" })).toBe(false);
    // Compatibilidad: tri-estado con evidencia.
    expect(isCatalogRelease({ ...release, compatibility: "maybe" })).toBe(false);
    // Assets: matriz obligatoria de assets válidos.
    expect(isCatalogRelease({ ...release, assets: "ninguno" })).toBe(false);
    expect(isCatalogRelease({ ...release, assets: [{ name: "x.zip" }] })).toBe(false);
    // Fecha no disponible: `null` sí; cualquier otro tipo no.
    expect(isCatalogRelease({ ...release, publishedAtMs: "2026" })).toBe(false);
    // Plataforma: catálogo cerrado o `null`.
    const asset = release.assets[0];
    expect(isCatalogAsset({ ...asset, platform: { os: "macos", arch: "x64" } })).toBe(false);
    expect(isCatalogAsset({ ...asset, platform: null })).toBe(true);
    expect(isCatalogAsset({ ...asset, sizeBytes: undefined })).toBe(false);
    // Identidad del asset (T1.5A): clave OBLIGATORIA del contrato; ausente o
    // no numérica es forma inválida (no se interpreta a medias).
    expect(isCatalogAsset({ ...asset, assetId: undefined })).toBe(false);
    expect(isCatalogAsset({ ...asset, assetId: "853518959" })).toBe(false);
    expect(isCatalogAsset({ ...asset, assetId: -1 })).toBe(false);
  });
});

describe("isUpdateCandidate", () => {
  it("acepta candidatos fieles y rechaza formas inesperadas", () => {
    const candidate = reportFixture().updates[0];
    expect(isUpdateCandidate(candidate)).toBe(true);
    expect(isUpdateCandidate(null)).toBe(false);
    expect(isUpdateCandidate({ ...candidate, installationId: "" })).toBe(false);
    expect(isUpdateCandidate({ ...candidate, installedVersionBasis: "guessed" })).toBe(false);
    expect(isUpdateCandidate({ ...candidate, newerStableAvailable: "yes" })).toBe(false);
  });
});

describe("isCatalogReport", () => {
  it("acepta el informe fiel al contrato y valida sus partes", () => {
    expect(isCatalogReport(reportFixture())).toBe(true);
    // Una release inválida contamina el informe completo: se rechaza. La
    // forma corrompida se construye sin tipado contextual (es inválida a
    // propósito): la guarda debe detectarla, no el compilador.
    const base = reportFixture();
    const corruptedRelease = {
      ...base.releases[0],
      channel: "otro",
    } as unknown as CatalogReleaseDto;
    expect(isCatalogReport({ ...base, releases: [corruptedRelease] })).toBe(false);
    expect(isCatalogReport({ ...reportFixture(), stale: "yes" })).toBe(false);
    expect(isCatalogReport(null)).toBe(false);
    expect(isCatalogReport({ ...reportFixture(), updates: [{ id: 1 }] })).toBe(false);
  });
});

describe("wrappers IPC", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("engineCatalogGet invoca el comando con el identificador del motor", async () => {
    const report = reportFixture();
    invokeMock.mockResolvedValue(report);
    const result = await engineCatalogGet("basalt");
    expect(invokeMock).toHaveBeenCalledWith("engine_catalog_get", { engineId: "basalt" });
    expect(result).toEqual(report);
  });

  it("engineCatalogRefresh invoca el comando de actualización", async () => {
    const report = reportFixture({ stale: true });
    invokeMock.mockResolvedValue(report);
    const result = await engineCatalogRefresh("basalt");
    expect(invokeMock).toHaveBeenCalledWith("engine_catalog_refresh", { engineId: "basalt" });
    expect(result.stale).toBe(true);
  });

  it("propaga el rechazo real del backend: nunca inventa un catálogo", async () => {
    invokeMock.mockRejectedValue(new Error("command not found"));
    await expect(engineCatalogGet("basalt")).rejects.toThrow("command not found");
  });

  it("declara forma inesperada del backend", async () => {
    invokeMock.mockResolvedValue({ unexpected: true });
    await expect(engineCatalogGet("basalt")).rejects.toThrow(/forma inesperada/);
  });
});

describe("regresión del contrato IPC del asset con el JSON real de Rust (golden file)", () => {
  it("acepta el asset realmente serializado por Rust", () => {
    // El golden es el JSON REALMENTE serializado por Rust (la prueba del
    // catálogo lo refresca en cada ejecución): la guarda debe aceptarlo tal
    // cual, sin interpretaciones intermedias.
    expect(isCatalogAsset(catalogAssetGolden)).toBe(true);
    const asset = catalogAssetGolden as unknown as CatalogAssetDto;
    // Identidad del asset en la fuente (T1.5A): clave obligatoria del contrato.
    expect(typeof asset.assetId).toBe("number");
    expect(asset.assetId).toBeGreaterThanOrEqual(0);
    expect(asset.name).toBe("basalt-v0.7.1-windows-x64.zip");
  });
});

describe("etiquetas y formato", () => {
  it("etiqueta canales y el concepto «probada con esta app» en lenguaje del usuario", () => {
    expect(RELEASE_CHANNEL_LABEL.stable).toBe("estable");
    expect(RELEASE_CHANNEL_LABEL.prerelease).toBe("preliminar");
    // Concepto de T1.3: ejecución real verificada. NO es la compatibilidad
    // con este equipo (T1.4A): los nombres son distintos a propósito.
    expect(CATALOG_TESTED_LABEL.supported).toBe("probada con esta app");
    expect(CATALOG_TESTED_LABEL.unknown).toBe("no probada con esta app");
    expect(CATALOG_TESTED_LABEL.notSupported).toBe("rechazada por el motor");
  });

  it("describe la fuente oficial de forma legible", () => {
    expect(catalogSourceLabel({ kind: "githubReleases", owner: "jesdga95", repo: "basalt" })).toBe(
      "GitHub · jesdga95/basalt",
    );
  });

  it("formatea fechas y tamaños sin inventar datos ausentes", () => {
    expect(formatCatalogTime(null)).toBe("no disponible");
    // Una fecha real se formatea (no se comprueba el texto exacto del locale).
    expect(formatCatalogTime(1_700_000_000_000)).not.toBe("no disponible");
    expect(formatCatalogSize(null)).toBe("no publicado");
    expect(formatCatalogSize(512)).toBe("512 B");
    expect(formatCatalogSize(1024)).toBe("1 KiB");
    expect(formatCatalogSize(113_947_537)).toMatch(/MiB$/);
  });
});
