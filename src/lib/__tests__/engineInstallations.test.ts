/**
 * Pruebas del cliente del descubrimiento de instalaciones (T1.2).
 *
 * Alcance: la guarda del contrato (ninguna forma inesperada se pinta), el
 * descarte declarado de entradas inválidas y el paso de las carpetas del
 * usuario al comando. El descubrimiento en sí vive en Rust
 * (`src-tauri/src/engines/discovery.rs`) y se prueba allí; aquí el IPC de
 * Tauri se sustituye por un doble: ninguna prueba lanza la app.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un doble controlado (patrón del
// proyecto: `vi.hoisted` para que el mock vea la variable al hoistarse).
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import {
  engineInstallationsScan,
  isDiscoveryWarning,
  isEngineInstallation,
  type EngineInstallationDto,
} from "../engineInstallations";
import { ui } from "../../i18n/__tests__/englishKit";

/** Instalación fiel a la serialización de Rust (la fija una prueba Rust). */
const INSTALLATION: EngineInstallationDto = {
  id: "det-basalt-0123456789abcdef",
  engineId: "basalt",
  exePath: "C:\\IA-Local\\Engines\\basalt-v0.5.7-windows-x64\\bin\\basalt.exe",
  version: "0.5.7",
  versionBasis: "inferred",
  platform: "windows",
  verification: "exeExists",
  compatibility: "unknown",
  source: "knownDirectory",
};

function reportFixture() {
  return {
    installations: [INSTALLATION],
    warnings: [],
    scannedAtMs: 1_700_000_000_000,
    truncated: false,
  };
}

beforeEach(() => {
  invokeMock.mockReset();
});

describe("isEngineInstallation", () => {
  it("acepta instalaciones fieles al contrato de Rust", () => {
    expect(isEngineInstallation(INSTALLATION)).toBe(true);
  });

  it("rechaza formas inesperadas sin interpretarlas a medias", () => {
    expect(isEngineInstallation(null)).toBe(false);
    expect(isEngineInstallation("basalt")).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, id: "" })).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, engineId: "" })).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, exePath: "" })).toBe(false);
    // La versión es `null` (sin candidato) o cadena; otros valores, fuera.
    expect(isEngineInstallation({ ...INSTALLATION, version: 5 })).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, version: null })).toBe(true);
    // Códigos cerrados: cualquier otro valor se rechaza.
    expect(isEngineInstallation({ ...INSTALLATION, versionBasis: "casi" })).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, verification: "existe" })).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, compatibility: "si" })).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, source: "magia" })).toBe(false);
    // Plataforma: catálogo cerrado (`windows` o `null`).
    expect(isEngineInstallation({ ...INSTALLATION, platform: "linux" })).toBe(false);
    expect(isEngineInstallation({ ...INSTALLATION, platform: null })).toBe(true);
  });
});

describe("isDiscoveryWarning", () => {
  it("acepta avisos fieles al contrato y rechaza formas ajenas", () => {
    const warning = {
      source: "systemPath",
      path: "C:\\dir",
      code: "directoryUnreadable",
      // T3b 4b-3 (D6 A): el mensaje es un texto con código.
      message: ui("discovery.warning.directoryUnreadable", { path: "C:\\dir", error: "x" }),
    };
    expect(isDiscoveryWarning(warning)).toBe(true);
    expect(isDiscoveryWarning({ ...warning, message: "No se pudo leer." })).toBe(false);
    expect(isDiscoveryWarning({ ...warning, path: null })).toBe(true);
    expect(isDiscoveryWarning({ ...warning, source: "otro" })).toBe(false);
    expect(isDiscoveryWarning({ ...warning, code: "" })).toBe(false);
    expect(isDiscoveryWarning({ ...warning, message: 3 })).toBe(false);
  });
});

describe("engineInstallationsScan", () => {
  it("lanza el comando sin carpetas personalizadas cuando no las hay", async () => {
    invokeMock.mockResolvedValue(reportFixture());
    const report = await engineInstallationsScan();
    expect(invokeMock).toHaveBeenCalledWith("engine_installations_scan", {
      userDirectories: null,
    });
    expect(report.installations).toHaveLength(1);
    expect(report.truncated).toBe(false);
  });

  it("pasa las carpetas elegidas por el usuario al backend", async () => {
    invokeMock.mockResolvedValue(reportFixture());
    await engineInstallationsScan(["C:\\IA-Local\\Engines"]);
    expect(invokeMock).toHaveBeenCalledWith("engine_installations_scan", {
      userDirectories: ["C:\\IA-Local\\Engines"],
    });
  });

  it("descarta entradas que no cuadran con el contrato (declarado por ausencia)", async () => {
    invokeMock.mockResolvedValue({
      ...reportFixture(),
      installations: [INSTALLATION, { id: "x" }, null],
      warnings: [{ source: "profile" }, { code: "sin-mensaje" }],
    });
    const report = await engineInstallationsScan([]);
    expect(report.installations).toHaveLength(1);
    expect(report.warnings).toHaveLength(0);
  });

  it("propaga el rechazo real: jamás un informe inventado", async () => {
    invokeMock.mockRejectedValue(new Error("comando no registrado"));
    await expect(engineInstallationsScan()).rejects.toThrow("comando no registrado");
  });

  it("rechaza un informe con forma global inesperada", async () => {
    invokeMock.mockResolvedValue({ installations: "no" });
    await expect(engineInstallationsScan()).rejects.toThrow(/forma inesperada/);
    invokeMock.mockResolvedValue(null);
    await expect(engineInstallationsScan()).rejects.toThrow(/forma inesperada/);
  });
});
