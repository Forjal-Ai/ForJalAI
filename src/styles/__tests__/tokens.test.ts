/**
 * T3b · fase 1 — sistema de color noche/día.
 *
 * Lee `tokens.css` REAL del disco (Vitest vacía los CSS importados) y comprueba:
 * - los valores de la maqueta aprobada, en los dos temas;
 * - contraste AA (WCAG 2.x): texto ≥ 4,5:1 sobre todos los fondos donde se usa
 *   (también los fondos suaves calculando su `color-mix`); indicadores que no
 *   son texto ≥ 3:1 (WCAG 1.4.11);
 * - que el rojo ya no es acento (no existe `--law-accent`) y que el ámbar (D8
 *   de T6) es solo de aviso: sus tres tokens y nada más;
 * - que NINGÚN archivo de `src/` (salvo `tokens.css` y la marca, `src/brand/`)
 *   tiene colores fijos, y que todo `var(--…)` usado existe.
 */
import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

// La ruta va en una variable: Vite reescribe `new URL("literal", import.meta.url)`.
const fromHere = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));
const SRC = fromHere("../../");
const TOKENS_CSS = readFileSync(join(SRC, "styles", "tokens.css"), "utf8");

type Theme = "dark" | "light";
type Vars = Record<string, string>;

function parseVars(block: string): Vars {
  const vars: Vars = {};
  for (const match of block.matchAll(/(--law-[a-z0-9-]+)\s*:\s*([^;]+);/g)) {
    vars[match[1]] = match[2].trim();
  }
  return vars;
}

function themeVars(css: string): Record<Theme, Vars> {
  // Bloques `:root { … }` (sin selector de tema) y el del tema claro.
  const rootBlocks = [...css.matchAll(/(^|\n):root\s*\{([\s\S]*?)\n\}/g)].map((m) => m[2]);
  const light = /:root\[data-law-theme="light"\]\s*\{([\s\S]*?)\n\}/.exec(css);
  if (rootBlocks.length === 0 || light === null) throw new Error("tokens.css sin bloques de tema");
  const dark = Object.assign({}, ...rootBlocks.map(parseVars)) as Vars;
  return { dark, light: { ...dark, ...parseVars(light[1]) } };
}

const THEMES = themeVars(TOKENS_CSS);

interface Rgba {
  r: number;
  g: number;
  b: number;
  a: number;
}

function hex(value: string): Rgba {
  const m = /^#([0-9a-f]{6})$/i.exec(value.trim());
  if (m === null) throw new Error(`color no admitido en la prueba: ${value}`);
  const n = parseInt(m[1], 16);
  return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255, a: 1 };
}

/** Resuelve un token a color: hex, `var(--x)` o `color-mix(in srgb, var(--x) N%, transparent)`. */
function color(vars: Vars, name: string): Rgba {
  const value = vars[name];
  if (value === undefined) throw new Error(`token inexistente: ${name}`);
  const ref = /^var\((--law-[a-z0-9-]+)\)$/.exec(value);
  if (ref !== null) return color(vars, ref[1]);
  const mix = /^color-mix\(in srgb, var\((--law-[a-z0-9-]+)\) (\d+(?:\.\d+)?)%, transparent\)$/.exec(value);
  if (mix !== null) {
    const base = color(vars, mix[1]);
    return { ...base, a: base.a * (Number(mix[2]) / 100) };
  }
  return hex(value);
}

/** Pinta `top` (con alfa) sobre `bottom` (opaco). */
function over(top: Rgba, bottom: Rgba): Rgba {
  const mixChannel = (t: number, b: number) => t * top.a + b * (1 - top.a);
  return { r: mixChannel(top.r, bottom.r), g: mixChannel(top.g, bottom.g), b: mixChannel(top.b, bottom.b), a: 1 };
}

function luminance({ r, g, b }: Rgba): number {
  const lin = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

function contrast(a: Rgba, b: Rgba): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

const OPAQUE_BACKGROUNDS = ["--law-bg", "--law-surface", "--law-surface-raised", "--law-surface-hover"];

/** Fondos opacos + cada fondo suave pintado sobre fondo y superficie. */
function backgrounds(vars: Vars, soft?: string): { label: string; color: Rgba }[] {
  const list = OPAQUE_BACKGROUNDS.map((name) => ({ label: name, color: color(vars, name) }));
  if (soft === undefined) return list;
  const softColor = color(vars, soft);
  return [
    ...list,
    ...["--law-bg", "--law-surface", "--law-surface-raised"].map((name) => ({
      label: `${soft} sobre ${name}`,
      color: over(softColor, color(vars, name)),
    })),
  ];
}

/** Fallos de contraste (vacío = todo cumple). */
function failures(theme: Theme, fg: string, bgs: { label: string; color: Rgba }[], min: number): string[] {
  const vars = THEMES[theme];
  return bgs
    .map(({ label, color: bg }) => ({ label, ratio: contrast(color(vars, fg), bg) }))
    .filter(({ ratio }) => ratio < min)
    .map(({ label, ratio }) => `${theme}: ${fg} sobre ${label} = ${ratio.toFixed(2)} (< ${min})`);
}

describe("tokens noche/día: valores de la maqueta (T3b)", () => {
  const EXPECTED: Record<Theme, Record<string, string>> = {
    dark: {
      "--law-bg": "#0b0b0c",
      "--law-surface": "#151517",
      "--law-border": "#2a2a2e",
      "--law-text": "#f2f2f3",
      "--law-text-muted": "#9b9ba3",
      "--law-primary": "#2563eb",
      "--law-primary-text": "#60a5fa",
      "--law-on-primary": "#ffffff",
      "--law-success": "#22c55e",
      "--law-success-text": "#4ade80",
      "--law-danger": "#ef4444",
      "--law-danger-text": "#f87171",
    },
    light: {
      "--law-bg": "#ffffff",
      "--law-surface": "#f6f6f7",
      "--law-border": "#e2e2e5",
      "--law-text": "#0b0b0c",
      "--law-text-muted": "#5f5f68",
      "--law-primary": "#2563eb",
      "--law-primary-text": "#1d4ed8",
      "--law-on-primary": "#ffffff",
      // Desviación declarada (maqueta: #16a34a / #15803d): ver tokens.css.
      "--law-success": "#15803d",
      "--law-success-text": "#166534",
      "--law-danger": "#dc2626",
      "--law-danger-text": "#b91c1c",
    },
  };

  for (const theme of ["dark", "light"] as const) {
    it(`${theme}: los valores aprobados están tal cual`, () => {
      for (const [name, value] of Object.entries(EXPECTED[theme])) {
        expect(THEMES[theme][name]?.toLowerCase(), name).toBe(value);
      }
    });
  }

  it("el tema claro redefine TODOS los colores (ninguno se hereda del oscuro por descuido)", () => {
    const light = /:root\[data-law-theme="light"\]\s*\{([\s\S]*?)\n\}/.exec(TOKENS_CSS);
    const overridden = new Set(Object.keys(parseVars(light?.[1] ?? "")));
    const colorTokens = Object.entries(THEMES.dark)
      .filter(([, value]) => /^#|^color-mix|^rgba?\(/.test(value))
      .map(([name]) => name);
    expect(colorTokens.length).toBeGreaterThan(20);
    expect(colorTokens.filter((name) => !overridden.has(name))).toEqual([]);
  });

  it("el rojo ya no es acento, no hay «info» y el ámbar son solo sus tres tokens de aviso", () => {
    for (const theme of ["dark", "light"] as const) {
      // Solo colores (el icono de aviso, `--law-icon-warning`, es una forma).
      const names = Object.keys(THEMES[theme]).filter((n) => n !== "--law-icon-warning");
      expect(names.filter((n) => /accent|warning|info|text-faint/.test(n))).toEqual([
        "--law-warning",
        "--law-warning-text",
        "--law-warning-soft",
      ]);
    }
  });

  it("el ámbar es ámbar (no el rojo del error) en los dos temas", () => {
    for (const theme of ["dark", "light"] as const) {
      for (const name of ["--law-warning", "--law-warning-text"]) {
        const { r, g, b } = color(THEMES[theme], name);
        expect(r, `${theme} ${name}`).toBeGreaterThan(g);
        expect(g, `${theme} ${name}`).toBeGreaterThan(b);
        // El verde pesa: en un rojo se queda por debajo de un tercio del rojo.
        expect(g / r, `${theme} ${name}`).toBeGreaterThan(0.42);
      }
    }
  });
});

describe("contraste AA en los dos temas (T3b)", () => {
  for (const theme of ["dark", "light"] as const) {
    it(`${theme}: texto y secundario ≥ 4,5:1 sobre todos los fondos`, () => {
      const vars = THEMES[theme];
      expect([
        ...failures(theme, "--law-text", backgrounds(vars, "--law-notice-soft"), 4.5),
        ...failures(theme, "--law-text-muted", backgrounds(vars, "--law-notice-soft"), 4.5),
        // Avisos secundarios del panel «Reparto entre la tarjeta y la RAM».
        ...failures(theme, "--law-text-muted", backgrounds(vars, "--law-primary-soft"), 4.5),
      ]).toEqual([]);
    });

    it(`${theme}: textos con significado ≥ 4,5:1, también sobre su fondo suave`, () => {
      const vars = THEMES[theme];
      expect([
        ...failures(theme, "--law-primary-text", backgrounds(vars, "--law-primary-soft"), 4.5),
        ...failures(theme, "--law-success-text", backgrounds(vars, "--law-success-soft"), 4.5),
        ...failures(theme, "--law-danger-text", backgrounds(vars, "--law-danger-soft"), 4.5),
        ...failures(theme, "--law-warning-text", backgrounds(vars, "--law-warning-soft"), 4.5),
        ...failures(theme, "--law-neon-text", backgrounds(vars, "--law-neon-soft"), 4.5),
        // El texto normal también va sobre los fondos suaves (insignias, avisos).
        ...failures(theme, "--law-text", backgrounds(vars, "--law-primary-soft"), 4.5),
        ...failures(theme, "--law-text", backgrounds(vars, "--law-danger-soft"), 4.5),
        ...failures(theme, "--law-text", backgrounds(vars, "--law-warning-soft"), 4.5),
        ...failures(theme, "--law-text", backgrounds(vars, "--law-neon-soft"), 4.5),
        ...failures(theme, "--law-text-muted", backgrounds(vars, "--law-neon-soft"), 4.5),
      ]).toEqual([]);
    });

    it(`${theme}: botones con texto blanco ≥ 4,5:1 (principal, su hover y peligro)`, () => {
      const vars = THEMES[theme];
      const onPrimary = color(vars, "--law-on-primary");
      const onDanger = color(vars, "--law-on-danger");
      expect(contrast(onPrimary, color(vars, "--law-primary"))).toBeGreaterThanOrEqual(4.5);
      expect(contrast(onPrimary, color(vars, "--law-primary-hover"))).toBeGreaterThanOrEqual(4.5);
      expect(contrast(onDanger, color(vars, "--law-danger-button"))).toBeGreaterThanOrEqual(4.5);
      // Segmentado pulsado: fondo = texto, letra = fondo.
      expect(contrast(color(vars, "--law-bg"), color(vars, "--law-text"))).toBeGreaterThanOrEqual(4.5);
    });

    it(`${theme}: resaltado de código ≥ 4,5:1 sobre el fondo del bloque`, () => {
      const vars = THEMES[theme];
      const codeTokens = Object.keys(vars).filter((n) => n.startsWith("--law-code-"));
      expect(codeTokens).toHaveLength(8);
      const block = [{ label: "--law-surface-raised", color: color(vars, "--law-surface-raised") }];
      expect(codeTokens.flatMap((name) => failures(theme, name, block, 4.5))).toEqual([]);
    });

    it(`${theme}: indicadores que no son texto ≥ 3:1 (foco, punto verde, rellenos azules, neón)`, () => {
      const vars = THEMES[theme];
      const opaque = backgrounds(vars);
      expect([
        ...failures(theme, "--law-focus", opaque, 3),
        ...failures(theme, "--law-control-border", opaque, 3),
        ...failures(theme, "--law-success", opaque, 3),
        ...failures(theme, "--law-primary", opaque.slice(0, 2), 3),
        ...failures(theme, "--law-danger", opaque.slice(0, 2), 3),
        ...failures(theme, "--law-warning", opaque.slice(0, 2), 3),
        ...failures(theme, "--law-neon", opaque.slice(0, 2), 3),
      ]).toEqual([]);
    });
  }

  it("la prueba distingue: el azul base como texto en Noche NO llega a AA (por eso existe --law-primary-text)", () => {
    const vars = THEMES.dark;
    expect(contrast(color(vars, "--law-primary"), color(vars, "--law-bg"))).toBeLessThan(4.5);
  });
});

/* ─────────────── Los controles se distinguen ─────────────── */

describe("lo que se pulsa o se rellena tiene un borde visible", () => {
  /** Reglas de un selector suelto (sin estado) en todos los CSS de la app. */
  const rules = () =>
    SOURCE_FILES.filter((path) => path.endsWith(".css")).flatMap((path) => {
      const css = readFileSync(path, "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
      return [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].flatMap((m) =>
        m[1].split(",").map((selector) => ({ selector: selector.trim(), body: m[2] })),
      );
    });
  const FAINT = /border(-color)?:[^;]*var\(--law-border(-strong)?\)/;

  it("botones, campos y selectores usan el borde de control", () => {
    for (const selector of [
      ".law-button--secondary",
      ".law-button--ghost:not(.law-button--icon-only)",
      ".law-select__control",
      ".law-toggle__switch",
      ".law-segmented",
      ".law-profiles__input",
      ".law-workspace__composer",
    ]) {
      const bodies = rules().filter((rule) => rule.selector === selector).map((rule) => rule.body);
      expect(bodies.some((body) => body.includes("var(--law-control-border)")), selector).toBe(true);
    }
  });

  it("nada que se pulse (cursor: pointer) lleva el borde tenue de las tarjetas", () => {
    const pressable = new Set(rules().filter((r) => /cursor:\s*pointer/.test(r.body)).map((r) => r.selector));
    expect(pressable.size).toBeGreaterThan(5);
    const faint = rules().filter((r) => pressable.has(r.selector.replace(/:hover$/, "")) && FAINT.test(r.body));
    expect(faint.map((r) => r.selector)).toEqual([]);
  });
});

/* ─────────────── Sin colores fijos fuera de los tokens ─────────────── */

function walk(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "__tests__" || entry.name === "testing" ? [] : walk(path);
    return /\.(css|tsx?)$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : [];
  });
}

const rel = (path: string) => path.slice(SRC.length).replace(/\\/g, "/");
const SOURCE_FILES = walk(SRC).filter((path) => {
  const r = rel(path);
  return r !== "styles/tokens.css" && !r.startsWith("brand/");
});

const NAMED_COLOR =
  /:\s*[^;{}]*\b(white|black|red|green|blue|yellow|orange|purple|pink|gray|grey|silver|maroon|navy|teal|olive|lime|aqua|fuchsia|gold|crimson)\b/i;

describe("sin colores fijos sueltos (T3b)", () => {
  it("recorre de verdad el código (también CSS y TSX)", () => {
    expect(SOURCE_FILES.length).toBeGreaterThan(100);
    expect(SOURCE_FILES.some((p) => rel(p) === "features/workspace/workspace.css")).toBe(true);
    expect(SOURCE_FILES.some((p) => rel(p) === "layout/AppShell.tsx")).toBe(true);
  });

  it("ningún hex, rgb()/hsl() ni color con nombre fuera de tokens.css y de la marca", () => {
    const found: string[] = [];
    for (const path of SOURCE_FILES) {
      const text = readFileSync(path, "utf8");
      text.split(/\r?\n/).forEach((line, index) => {
        const code = line.replace(/\/\/.*$/, "").replace(/\/\*.*?\*\//g, "");
        const where = `${rel(path)}:${index + 1}`;
        if (/(^|[^&\w])#[0-9a-fA-F]{3,8}\b(?![-\w])/.test(code) && !/url\(#/.test(code)) found.push(`${where} hex`);
        if (/\b(rgba?|hsla?)\(/.test(code)) found.push(`${where} rgb/hsl`);
        if (path.endsWith(".css") && NAMED_COLOR.test(code) && !/font|content|grid-area|animation/.test(code)) {
          found.push(`${where} color con nombre`);
        }
      });
    }
    expect(found).toEqual([]);
  });

  it("todo var(--…) usado existe (nada de tokens inventados como --color-danger)", () => {
    const defined = new Set<string>();
    const all = [join(SRC, "styles", "tokens.css"), ...SOURCE_FILES, ...walk(join(SRC, "brand"))];
    for (const path of all) {
      for (const m of readFileSync(path, "utf8").matchAll(/(--[a-z0-9-]+)\s*:/gi)) defined.add(m[1]);
      // Propiedades personalizadas fijadas desde TSX (`style={{ "--law-x": … }}`).
      for (const m of readFileSync(path, "utf8").matchAll(/["'](--[a-z0-9-]+)["']\s*:/gi)) defined.add(m[1]);
    }
    const missing: string[] = [];
    for (const path of SOURCE_FILES) {
      for (const m of readFileSync(path, "utf8").matchAll(/var\((--[a-z0-9-]+)/gi)) {
        if (!defined.has(m[1])) missing.push(`${rel(path)}: ${m[1]}`);
      }
    }
    expect(missing).toEqual([]);
  });
});
