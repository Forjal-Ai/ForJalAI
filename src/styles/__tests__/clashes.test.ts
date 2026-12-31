/**
 * Dos piezas distintas con el mismo nombre de estilo se rompen la una a la otra, y ninguna prueba de
 * pantalla lo ve: aquí no hay maquetación. Pasó en Rendimiento (2026-12-30): el modelo de cada
 * conversación se llamó igual que la fila de velocidades, y la dejó en 220 píxeles.
 */
import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const fromHere = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));
const SRC = fromHere("../../");
function cssFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return cssFiles(path);
    return entry.name.endsWith(".css") ? [path] : [];
  });
}
/** Los estilos de verdad: archivo y contenido. */
const sheets = cssFiles(SRC).map((path) => ({
  file: path.slice(SRC.length).replace(/\\/g, "/"),
  css: readFileSync(path, "utf8"),
}));

interface Rule {
  selector: string;
  properties: string[];
}

/** Las reglas que valen siempre: fuera de `@media`, `@container` y parecidos. */
function alwaysOn(css: string): Rule[] {
  const rules: Rule[] = [];
  const open: string[] = [];
  let text = "";
  for (const char of css.replace(/\/\*[\s\S]*?\*\//g, "")) {
    if (char === "{") {
      open.push(text.trim());
      text = "";
    } else if (char === "}") {
      const head = open.pop() ?? "";
      if (open.length === 0 && !head.startsWith("@")) {
        const properties = text.split(";").map((line) => line.split(":")[0]!.trim());
        for (const selector of head.split(/,(?![^(]*\))/)) {
          rules.push({ selector: selector.trim().replace(/\s+/g, " "), properties });
        }
      }
      text = "";
    } else {
      text += char;
    }
  }
  return rules;
}

/** Clases a las que se les dice dos veces cómo colocarse. */
function clashes(css: string): string[] {
  const placed = alwaysOn(css)
    .filter(({ selector, properties }) => /^\.[\w-]+$/.test(selector) && properties.includes("display"))
    .map(({ selector }) => selector);
  return [...new Set(placed.filter((selector, index) => placed.indexOf(selector) !== index))];
}

describe("los nombres de estilo", () => {
  it("se reconoce el choque que hubo en Rendimiento, y no lo que se afina después", () => {
    const row = ".fila, .otra li { display: grid; grid-template-columns: 1fr 13rem; }";
    expect(clashes(`${row} .fila { display: block; max-width: 220px; }`)).toEqual([".fila"]);
    expect(clashes(`${row} .fila { color: red; } @media (max-width: 9px) { .fila { display: block; } }`)).toEqual([]);
  });

  it("ninguno sirve para dos cosas en el mismo archivo", () => {
    // Que se han leído: sin esto, no encontrar nada no diría nada.
    expect(sheets.map(({ css }) => alwaysOn(css).length).filter((rules) => rules > 20).length).toBeGreaterThan(8);
    const found = sheets.flatMap(({ file, css }) => clashes(css).map((name) => `${file} ${name}`));
    expect(found).toEqual([]);
  });

  it("ninguno está repartido entre dos archivos", () => {
    const owner = new Map<string, string>();
    const found: string[] = [];
    for (const { file, css } of sheets) {
      for (const { selector, properties } of alwaysOn(css)) {
        if (!/^\.law-[\w-]+$/.test(selector) || !properties.includes("display")) continue;
        const first = owner.get(selector);
        if (first !== undefined && first !== file) found.push(`${selector}: ${first} y ${file}`);
        owner.set(selector, file);
      }
    }
    expect(found).toEqual([]);
  });
});
