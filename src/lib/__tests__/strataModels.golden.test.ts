/**
 * Regresión golden de los contratos de Strata (T1.7B-1).
 *
 * Los goldens son el JSON REALMENTE serializado por Rust (los generan las
 * pruebas `el_informe_de_escaneo_deja_un_golden` y
 * `el_catalogo_deja_un_golden` de `src-tauri/src/engines/strata_models.rs`,
 * y `el_contrato_de_descarga_deja_un_golden` de
 * `src-tauri/src/engines/strata_download.rs`): aquí se verifica que las
 * guardas TS los aceptan —no un fixture escrito a mano—. Si un contrato
 * cambia, la prueba Rust COMPARA y falla (modo comparación); la
 * regeneración es un acto deliberado (`LAWA_UPDATE_GOLDEN=1`).
 */
import { describe, expect, it } from "vitest";
import catalogGolden from "./fixtures/strata_model_catalog.golden.json";
import scanGolden from "./fixtures/strata_models_scan.golden.json";
import downloadErrorGolden from "./fixtures/strata_model_download_error.golden.json";
import downloadReportGolden from "./fixtures/strata_model_download_report.golden.json";
import {
  isStrataCatalogRow,
  isStrataCommandError,
  isStrataDownloadReport,
  isStrataModelCatalogReport,
  isStrataModelsScanReport,
  STRATA_ERROR_CODES,
} from "../strataModels";
import { uiText, type UiTextDto } from "../uiText";
import { ES } from "../../i18n";

describe("regresión de los contratos de Strata con el JSON real de Rust (golden files)", () => {
  it("isStrataModelsScanReport acepta el ESCANEO realmente serializado por Rust", () => {
    // El informe de descubrimiento de solo lectura: lugares con fuentes
    // estables, run configs con campos nullable y avisos declarados.
    expect(isStrataModelsScanReport(scanGolden)).toBe(true);
    const report = scanGolden as {
      schemaVersion: number;
      places: { source: string }[];
      mainInstall: { source: string };
      dataFolder: { source: string };
      scannedAtMs: number;
    };
    expect(report.schemaVersion).toBe(1);
    expect(report.places.length).toBeGreaterThanOrEqual(1);
    // El lugar principal es el primero CON run configs (fuente real, nunca
    // «default» con configs: el defecto solo lleva 0).
    expect(report.mainInstall.source).toBe("app");
    expect(report.dataFolder.source).toBe("default");
    expect(typeof report.scannedAtMs).toBe("number");
  });

  it("isStrataModelCatalogReport acepta el CATÁLOGO realmente serializado por Rust", () => {
    // El catálogo documentado: filas con fuente por fila, criterio de
    // encaje estable y veredictos del código cerrado («sin verificar»
    // incluido como veredicto de primera clase).
    expect(isStrataModelCatalogReport(catalogGolden)).toBe(true);
    const catalog = catalogGolden as unknown as {
      schemaVersion: number;
      rows: {
        family: string;
        model: string;
        memoryCriterion: string;
        source: string;
        fit: { fit: string; space: string; fitDetail: UiTextDto };
      }[];
      facts: { nvidiaGpus: boolean };
    };
    expect(catalog.schemaVersion).toBe(1);
    expect(catalog.rows.length).toBeGreaterThanOrEqual(31);
    for (const row of catalog.rows) {
      expect(isStrataCatalogRow(row)).toBe(true);
      expect(row.source, `fila ${row.family}/${row.model} con fuente`).not.toBe("");
      expect(["fits", "doesNotFit", "unverified"]).toContain(row.fit.fit);
      expect(["fits", "doesNotFit", "unverified"]).toContain(row.fit.space);
      // T3b 4b-2 (D6 A): código + datos en lugar de una frase.
      expect(row.fit.fitDetail.code).toMatch(/^strata\.fit\./);
    }
    // Los veredictos de la tabla de encaje de referencia (2×16 GB VRAM +
    // 64 GB RAM + 500 GB de disco): los tamaños pequeños de qwen ENCAJAN y
    // unsloth UD-IQ4_XS (72 GB de RAM) NO.
    const qwenQ2 = catalog.rows.find((r) => r.family === "qwen" && r.model === "Q2_0");
    const unsloth = catalog.rows.find(
      (r) => r.family === "unsloth" && r.model === "UD-IQ4_XS",
    );
    expect(qwenQ2?.fit.fit).toBe("fits");
    expect(unsloth?.fit.fit).toBe("doesNotFit");
    expect(catalog.facts.nvidiaGpus).toBe(true);
  });

  it("isStrataDownloadReport acepta el INFORME de descarga realmente serializado por Rust", () => {
    expect(isStrataDownloadReport(downloadReportGolden)).toBe(true);
    const report = downloadReportGolden as {
      installationId: string;
      family: string;
      model: string;
      contextTokens: number;
      runConfig: string | null;
    };
    expect(report.family).toBe("qwen");
    expect(report.contextTokens).toBe(32768);
    expect(typeof report.runConfig).toBe("string");
  });

  it("isStrataCommandError reconoce el ERROR realmente serializado por Rust", () => {
    // Los rechazos de la descarga viajan con la forma `{code, message}` del
    // resto de comandos de motor.
    expect(isStrataCommandError(downloadErrorGolden)).toBe(true);
    const error = downloadErrorGolden as { code: string; message: UiTextDto };
    expect(error.code).toBe("unknownModel");
    // T3b 4b-3 (D6 A): texto con código; en español, la frase de siempre.
    expect(uiText(error.message, ES)).toContain("catálogo");
    // El espacio de códigos estables del contrato es el declarado en Rust
    // (`STRATA_ERROR_CODES`): el golden no puede salirse de él.
    expect(STRATA_ERROR_CODES).toContain(error.code);
  });
});