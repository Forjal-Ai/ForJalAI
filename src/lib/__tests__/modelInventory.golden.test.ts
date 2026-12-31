/**
 * Contrato de Model Studio (T5) contra la serialización REAL de Rust:
 * `model_inventory.golden.json` y `model_studio_actions.golden.json` los
 * escribe `src-tauri/src/engines/model_inventory/tests.rs`.
 */
import { describe, expect, it } from "vitest";
import inventoryGolden from "./fixtures/model_inventory.golden.json";
import actionsGolden from "./fixtures/model_studio_actions.golden.json";
import catalogGolden from "./fixtures/model_catalog.golden.json";
import { EN, ES } from "../../i18n";
import { STRATA_DEFAULT_CONTEXT_TOKENS } from "../strataGuided";
import { uiText } from "../uiText";
import {
  isCatalogRow,
  isInventoryModel,
  isModelCatalog,
  isModelDeleteReport,
  isModelFolders,
  isModelInventory,
  isModelInventoryError,
  type InventoryModelDto,
  type ModelCatalogDto,
  type ModelInventoryDto,
} from "../modelInventory";

const inventory = inventoryGolden as unknown as ModelInventoryDto;
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

describe("contrato del inventario (golden de Rust)", () => {
  it("la guarda acepta el inventario realmente serializado", () => {
    expect(isModelInventory(inventoryGolden)).toBe(true);
    expect(inventory.models.length).toBeGreaterThan(0);
  });

  it("cada fila trae su identificación, su versión y sus acciones coherentes", () => {
    const byName = (name: string) => inventory.models.find((m) => m.name === name) as InventoryModelDto;
    const app = byName("Gemma-4-12B-it-F8.basalt");
    expect(app.origins).toEqual(["appDownload", "profile"]);
    expect(app.actions).toMatchObject({ start: "flow", delete: true, hide: false });
    expect(app.candidate?.presentPath).toBe(app.path);
    const mine = byName("mi-modelo.basalt");
    expect(mine.identification.status).toBe("unidentified");
    expect(mine.actions).toMatchObject({ start: "assistant", delete: false, hide: true });
    const earlier = byName("Qwen4-35B-A3B-NVFP4.basalt");
    expect(earlier.version.status).toBe("earlier");
    expect(earlier.actions.update).toBe("downloadPublished");
  });

  it("rechaza las formas incoherentes", () => {
    const row = clone(inventory.models[0]!);
    expect(isInventoryModel(row)).toBe(true);
    expect(isInventoryModel({ ...row, origins: [] })).toBe(false);
    expect(isInventoryModel({ ...row, candidate: null })).toBe(false);
    expect(isInventoryModel({ ...row, actions: { ...row.actions, packId: null } })).toBe(false);
    expect(
      isInventoryModel({
        ...row,
        identification: { ...row.identification, status: "unidentified" },
      }),
    ).toBe(false);
    expect(isModelInventory({ ...clone(inventory), schemaVersion: 2 })).toBe(false);
    const { limits: _limits, ...withoutLimits } = clone(inventory);
    expect(isModelInventory(withoutLimits)).toBe(false);
  });

  it("todos los textos se redactan en los dos idiomas", () => {
    for (const i18n of [ES, EN]) {
      const texts = [
        ...inventory.warnings,
        ...inventory.models.flatMap((m) => [
          m.version.detail,
          ...(m.identification.reason ? [m.identification.reason] : []),
          ...(m.fit ? [m.fit.reason] : []),
        ]),
      ].map((text) => uiText(text, i18n));
      for (const text of texts) {
        expect(text).not.toMatch(/^(modelStudio|guided|recommender)\./);
        expect(text.length).toBeGreaterThan(0);
      }
    }
  });
});

describe("acciones de Model Studio (golden de Rust)", () => {
  const golden = actionsGolden as unknown as {
    delete: unknown;
    errors: unknown[];
    folders: unknown;
  };

  it("informe de borrado, errores y carpetas pasan sus guardas", () => {
    expect(isModelDeleteReport(golden.delete)).toBe(true);
    expect(golden.errors.every(isModelInventoryError)).toBe(true);
    expect(isModelFolders(golden.folders)).toBe(true);
    expect(isModelDeleteReport({ ...(golden.delete as object), freedBytes: -1 })).toBe(false);
  });

  it("el error de un perfil que no se pudo quitar se redacta con su motivo", () => {
    const report = golden.delete as { profileErrors: Parameters<typeof uiText>[0][] };
    expect(uiText(report.profileErrors[0]!, ES)).toContain("acceso denegado");
    expect(uiText(report.profileErrors[0]!, EN)).toContain("could not be removed");
  });
});

describe("contrato del catálogo (golden de Rust)", () => {
  const catalog = catalogGolden as unknown as ModelCatalogDto;

  it("la guarda acepta el catálogo realmente serializado: 51 filas", () => {
    expect(isModelCatalog(catalogGolden)).toBe(true);
    expect(catalog.rows).toHaveLength(51);
    expect(catalog.rows.every(isCatalogRow)).toBe(true);
  });

  it("rechaza las filas incoherentes", () => {
    const fits = clone(catalog.rows.find((r) => r.start === "installAndStart")!);
    const present = clone(catalog.rows.find((r) => r.start === "startWithThis")!);
    const notFitting = clone(catalog.rows.find((r) => r.fit.verdict === "doesNotFit")!);
    expect(isCatalogRow(fits)).toBe(true);
    // Se ofrece algo que no cabe.
    expect(isCatalogRow({ ...notFitting, start: "installAndStart" })).toBe(false);
    // No se ofrece algo que cabe.
    expect(isCatalogRow({ ...fits, start: null })).toBe(false);
    // «Empezar con este» sin tenerlo, o «Instalar» teniéndolo.
    expect(isCatalogRow({ ...fits, start: "startWithThis" })).toBe(false);
    expect(isCatalogRow({ ...present, start: "installAndStart" })).toBe(false);
    // Usos fuera del contrato. Ver imágenes lo es desde T16.
    expect(isCatalogRow({ ...fits, uses: ["chat", "video"] })).toBe(false);
    expect(isCatalogRow({ ...fits, uses: ["chat", "images"] })).toBe(true);
    // Diferencia entre variantes: `null` (única) o texto con su fuente.
    expect(isCatalogRow({ ...fits, variantNote: null })).toBe(true);
    expect(isCatalogRow({ ...fits, variantNote: undefined })).toBe(false);
    expect(isCatalogRow({ ...fits, variantNote: { text: "compacta", source: null } })).toBe(false);
    // T6: la versión del contrato pasó de 1 a 2 (respuestas, reglas y orden).
    expect(isModelCatalog({ ...clone(catalog), schemaVersion: 1 })).toBe(false);
    expect(isModelCatalog({ ...clone(catalog), schemaVersion: 3 })).toBe(false);
  });

  it("exige las respuestas, los usos y las reglas, y una sola «mejor», la primera (T6)", () => {
    expect(catalog.rows[0]!.candidate.rank).toBe(1);
    expect(catalog.rules.length).toBeGreaterThan(0);
    for (const key of ["answers", "effectiveUses", "rules"]) {
      const broken = clone(catalog) as unknown as Record<string, unknown>;
      delete broken[key];
      expect(isModelCatalog(broken), key).toBe(false);
    }
    const moved = clone(catalog);
    moved.rows.push(moved.rows.shift()!);
    expect(isModelCatalog(moved)).toBe(false);
    const twice = clone(catalog);
    twice.rows[1]!.candidate.rank = 1;
    expect(isModelCatalog(twice)).toBe(false);
  });

  it("el contexto de un Strata sin descargar es el que pone la interfaz al instalarlo", () => {
    const strata = catalog.rows.filter(
      (r) => r.candidate.engineId === "strata" && !r.candidate.present,
    );
    expect(strata.length).toBeGreaterThan(10);
    for (const { candidate } of strata) {
      expect(candidate.contextTokens, candidate.variantId).toBe(STRATA_DEFAULT_CONTEXT_TOKENS);
    }
  });
});
