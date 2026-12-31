/**
 * Fallo de pantalla visto en la app (T3b, 2026-12-17): en el paso 2 de
 * Strata, el catálogo documentado (31 filas, ~2 600 px) heredaba de las
 * listas de opciones un tope de 260 px con desplazamiento propio: se veía una
 * tarjeta y el pie de otra (solo «Download…»), que parecía una tarjeta vacía.
 * No era un filtro: todas las filas están en la página.
 *
 * jsdom no calcula diseño, así que se comprueba la regla: el catálogo no
 * tiene tope de altura ni desplazamiento propio, y las listas de opciones
 * (cortas) lo conservan.
 */
import { beforeAll, describe, expect, it } from "vitest";

// Vitest vacía las importaciones de CSS (también con `?raw`): la hoja se lee
// del disco. El módulo se nombra en una variable para no exigir los tipos de
// Node en el proyecto; su forma se fija aquí.
interface FsLike {
  readFileSync(path: string, encoding: "utf8"): string;
}
let css = "";
beforeAll(async () => {
  const name = "node:fs";
  const fs = (await import(/* @vite-ignore */ name)) as FsLike;
  // Ruta desde la raíz del proyecto (la carpeta de trabajo de vitest).
  css = fs.readFileSync("src/features/engine-studio/engine-studio.css", "utf8");
  expect(css.length).toBeGreaterThan(1000);
});

/** Declaraciones de las reglas con ese selector exacto al principio de una
 *  línea (la última gana). */
function declarations(selector: string): Record<string, string> {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const found: Record<string, string> = {};
  for (const match of css.matchAll(new RegExp(`(?:^|\\n)${escaped}\\s*\\{([^}]*)\\}`, "g"))) {
    const body = match[1]!.replace(/\/\*[\s\S]*?\*\//g, "");
    for (const line of body.split(";")) {
      const [name, value] = line.split(":").map((part) => part?.trim());
      if (name && value) found[name] = value;
    }
  }
  return found;
}

describe("catálogo documentado de Strata: sin ventanita propia", () => {
  it("el catálogo crece con la página", () => {
    const catalog = declarations(".law-guided__catalog");
    expect(catalog["max-height"]).toBe("none");
    expect(catalog.overflow).toBe("visible");
  });

  it("las listas de opciones cortas conservan su tope", () => {
    const list = declarations(".law-guided__list");
    expect(list["max-height"]).toBe("260px");
    expect(list["overflow-y"]).toBe("auto");
  });

  it("la regla del catálogo va después de la de las listas (si no, el tope ganaría)", () => {
    expect(css.indexOf(".law-guided__catalog {")).toBeGreaterThan(css.indexOf(".law-guided__list {"));
  });
});
