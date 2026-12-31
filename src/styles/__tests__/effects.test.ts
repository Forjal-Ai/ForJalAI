/**
 * T6 · fase 5d — presupuesto de los efectos (decisión 118).
 *
 * La memoria y el procesador son para los modelos. Lee los CSS REALES y
 * comprueba que ningún efecto puede ponerse a gastar por su cuenta:
 * - los fotogramas solo cambian `transform` y `opacity`;
 * - lo que no para (`infinite`) va a pasos y solo existe mientras algo trabaja
 *   (la lista de abajo): en reposo no se mueve nada;
 * - sin desenfoques ni capas reservadas (`will-change`);
 * - «Animaciones: reducidas» y la preferencia del sistema las quitan todas,
 *   también las que esperan su turno.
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

const CSS = cssFiles(SRC).map((path) => ({
  file: path.slice(SRC.length).replace(/\\/g, "/"),
  text: readFileSync(path, "utf8").replace(/\/\*[\s\S]*?\*\//g, ""),
}));
const KEYFRAMES = /@keyframes\s+([\w-]+)\s*\{((?:[^{}]*\{[^{}]*\})*)\s*\}/g;

interface Rule {
  file: string;
  selector: string;
  body: string;
}

/** Reglas sueltas (también las de dentro de `@media`), sin los fotogramas. */
const RULES: Rule[] = CSS.flatMap(({ file, text }) =>
  [...text.replace(KEYFRAMES, "").matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
    file,
    selector: m[1].replace(/\s+/g, " ").trim(),
    body: m[2],
  })),
);

/** Valores de una propiedad en una regla, con sus líneas unidas. */
function values(rule: Rule, property: string): string[] {
  return [...rule.body.matchAll(new RegExp(String.raw`(?:^|;)\s*${property}\s*:\s*([^;]+)`, "g"))].map((m) =>
    m[1].replace(/\s+/g, " ").trim(),
  );
}

/** Lo que se mueve sin parar, y qué está trabajando mientras tanto. */
const WHILE_WORKING: Record<string, string> = {
  ".law-chat__live > span, .law-chat__loading--open > span": "contesta o se carga un modelo",
  ".law-workspace__reasoning--thinking > summary, .law-workspace__pending": "piensa o aún no ha escrito",
  ".law-workspace__message--live .law-md > :is(p, h1, h2, h3, h4, h5, h6):last-child::after, .law-workspace__message--live .law-md > :is(ul, ol):last-child > li:last-child::after, .law-workspace__message--live .law-md > :last-child pre > code::after":
    "escribe la respuesta",
  ".law-chat__round-ring": "contesta (el aro solo existe mientras se puede detener)",
  ".law-start__spin": "instala o descarga",
  ".law-split__spin": "calcula el reparto",
  ".law-steps__spin": "mira un proyecto, lo abre o calcula cuánto le cabe",
};

describe("presupuesto de los efectos (T6, fase 5d)", () => {
  it("recorre de verdad los estilos", () => {
    expect(CSS.length).toBeGreaterThan(10);
    expect(RULES.length).toBeGreaterThan(500);
  });

  it("los fotogramas solo cambian lo que no obliga a volver a pintar", () => {
    const frames = CSS.flatMap(({ file, text }) =>
      [...text.matchAll(KEYFRAMES)].map((m) => ({ where: `${file}: ${m[1]}`, body: m[2] })),
    );
    expect(frames.length).toBeGreaterThan(8);
    const costly = frames.flatMap(({ where, body }) =>
      [...body.matchAll(/([\w-]+)\s*:/g)]
        .map((m) => m[1])
        .filter((property) => !["opacity", "transform", "animation-timing-function"].includes(property))
        .map((property) => `${where}: ${property}`),
    );
    expect(costly).toEqual([]);
  });

  it("lo que no para va a pasos y solo mientras algo trabaja", () => {
    const endless = RULES.filter((rule) => /\binfinite\b/.test(rule.body));
    expect(endless.map((rule) => rule.selector).sort()).toEqual(Object.keys(WHILE_WORKING).sort());
    for (const rule of endless) {
      for (const value of values(rule, "animation")) expect(value, rule.selector).toMatch(/\bsteps\(\d+\)/);
    }
  });

  it("sin desenfoques ni capas reservadas en la tarjeta gráfica", () => {
    const heavy = RULES.filter((rule) => /backdrop-filter|filter:\s*[^;]*blur\(|will-change/.test(rule.body));
    expect(heavy.map((rule) => `${rule.file}: ${rule.selector}`)).toEqual([]);
  });

  it("las transiciones nombran lo que cambia, y es barato", () => {
    const CHEAP = new Set(["background-color", "border-color", "color", "opacity", "transform", "box-shadow"]);
    const other = RULES.flatMap((rule) =>
      values(rule, "transition")
        // `cubic-bezier(…)` lleva comas propias.
        .flatMap((value) => value.replace(/\([^)]*\)/g, "").split(","))
        .map((part) => part.trim().split(" ")[0])
        .filter((property) => property !== "none" && !CHEAP.has(property))
        .map((property) => `${rule.selector}: ${property}`),
    );
    // Plegar el menú, a mano del usuario, recoloca la página.
    expect(other).toEqual([".law-shell: grid-template-columns"]);
  });

  it("todo movimiento usado existe y todo el que existe se usa", () => {
    const defined = CSS.flatMap(({ text }) => [...text.matchAll(KEYFRAMES)].map((m) => m[1]));
    expect(new Set(defined).size).toBe(defined.length);
    const used = new Set(
      RULES.flatMap((rule) => values(rule, "animation")).flatMap((value) => value.match(/\blaw-[\w-]+/g) ?? []),
    );
    expect([...used].filter((name) => !defined.includes(name) && !name.startsWith("law-duration") && !name.startsWith("law-ease"))).toEqual([]);
    expect(defined.filter((name) => !used.has(name))).toEqual([]);
  });

  it("reducidas (en Ajustes o por el sistema): ni duración, ni espera, ni bucle", () => {
    const targets = (root: string) => [root, `${root} *`, `${root} *::before`, `${root} *::after`].join(", ");
    const tokens = CSS.find(({ file }) => file === "styles/tokens.css")?.text ?? "";
    const media = /@media \(prefers-reduced-motion: reduce\) \{([\s\S]*?)\n\}/.exec(tokens)?.[1] ?? "";
    const chosen = RULES.filter((rule) => rule.selector === targets(':root[data-law-motion="reduced"]'));
    expect(chosen).toHaveLength(1);
    const bySystem = /([^{}]+)\{([^{}]*)\}/.exec(media);
    expect(bySystem?.[1].replace(/\s+/g, " ").trim()).toBe(targets(':root:not([data-law-motion="full"])'));
    for (const body of [chosen[0].body, bySystem?.[2] ?? ""]) {
      expect(body.replace(/\s+/g, " ").trim()).toBe(
        "transition-duration: 0.01ms !important; transition-delay: 0s !important; " +
          "animation-duration: 0.01ms !important; animation-delay: 0s !important; " +
          "animation-iteration-count: 1 !important;",
      );
    }
    // Nadie más decide por su cuenta con la preferencia del sistema.
    expect(CSS.filter(({ text }) => /prefers-reduced-motion/.test(text)).map(({ file }) => file)).toEqual([
      "styles/tokens.css",
    ]);
  });
});
