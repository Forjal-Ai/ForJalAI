/**
 * Markdown del asistente (T3, fase 1): formato, código y SEGURIDAD.
 *
 * La batería maliciosa comprueba el DOM resultante, no el texto: ningún
 * elemento activo (`a`, `img`, `script`, `iframe`, `svg`, `object`, `embed`,
 * `form`, `style`, `link`, `meta`), ningún atributo `on*`, `href`, `src` ni
 * `style`, y ningún valor con `javascript:`/`data:`/`vbscript:`.
 */

import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { MarkdownView } from "../markdown/MarkdownView";
import { safeHttpUrl } from "../markdown/safeUrl";
import { isHighlightable } from "../markdown/highlight";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

// CSS real (texto): el global que quita las viñetas a todo `ul` y el del
// Markdown que las devuelve dentro de las respuestas (T3 · fase 4). Se lee
// del disco porque Vitest no procesa CSS (un `?raw` llega vacío).
const readCss = (relative: string) =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
const globalCss = readCss("../../../styles/global.css");
const markdownCss = readCss("../markdown/markdown.css");

const writeText = vi.fn<(text: string) => Promise<void>>();

beforeEach(() => {
  writeText.mockReset();
  writeText.mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText },
    configurable: true,
  });
});

afterEach(() => {
  cleanup();
});

function view(text: string): HTMLElement {
  const { container } = render(<MarkdownView text={text} />);
  return container.querySelector(".law-md") as HTMLElement;
}

const ACTIVE_TAGS = [
  "a",
  "img",
  "script",
  "iframe",
  "svg",
  "object",
  "embed",
  "form",
  "style",
  "link",
  "meta",
  "video",
  "audio",
  "base",
];

/** Iconos PROPIOS de la app (lucide dentro de los botones «Copiar»): no
 *  vienen del modelo y son los únicos `svg` admitidos. */
function isAppIcon(element: Element): boolean {
  const icon = element.closest("svg");
  return (
    icon !== null &&
    icon.classList.contains("lucide") &&
    icon.parentElement?.closest("button.law-copy") !== null
  );
}

/** Afirma que el árbol no contiene nada interpretable ni navegable. */
function expectInert(root: HTMLElement): void {
  for (const tag of ACTIVE_TAGS) {
    const found = Array.from(root.querySelectorAll(tag)).filter((el) => !isAppIcon(el));
    expect(found, `elemento <${tag}>`).toHaveLength(0);
  }
  for (const element of Array.from(root.querySelectorAll("*"))) {
    if (isAppIcon(element)) continue;
    for (const attribute of Array.from(element.attributes)) {
      const name = attribute.name.toLowerCase();
      expect(name.startsWith("on"), `atributo ${name}`).toBe(false);
      expect(["href", "src", "srcset", "style", "action", "formaction"]).not.toContain(name);
      expect(attribute.value).not.toMatch(/javascript:|vbscript:|data:/i);
    }
  }
}

/* ─────────────────────────── Formato ─────────────────────────── */

describe("formato", () => {
  it("títulos, listas, negrita, cursiva, tachado, citas y separadores", () => {
    const root = view(
      [
        "# Título",
        "## Subtítulo",
        "",
        "Texto con **negrita**, *cursiva* y ~~tachado~~.",
        "",
        "- uno",
        "- dos",
        "",
        "1. primero",
        "2. segundo",
        "",
        "> una cita",
        "",
        "---",
      ].join("\n"),
    );
    expect(root.querySelector("h1")?.textContent).toBe("Título");
    expect(root.querySelector("h2")?.textContent).toBe("Subtítulo");
    expect(root.querySelector("strong")?.textContent).toBe("negrita");
    expect(root.querySelector("em")?.textContent).toBe("cursiva");
    expect(root.querySelector("del")?.textContent).toBe("tachado");
    expect(root.querySelectorAll("ul > li")).toHaveLength(2);
    expect(root.querySelectorAll("ol > li")).toHaveLength(2);
    expect(root.querySelector("blockquote")?.textContent).toContain("una cita");
    expect(root.querySelector("hr")).not.toBeNull();
  });

  it("tablas GFM dentro de un contenedor con desplazamiento propio", () => {
    const root = view("| Modelo | Tamaño |\n|---|---:|\n| Qwen | 34,4 GB |\n| Inkling | 19,6 GB |");
    const wrap = root.querySelector(".law-md__table-wrap");
    expect(wrap).not.toBeNull();
    const table = wrap!.querySelector("table")!;
    expect(Array.from(table.querySelectorAll("th")).map((th) => th.textContent)).toEqual([
      "Modelo",
      "Tamaño",
    ]);
    expect(table.querySelectorAll("tbody tr")).toHaveLength(2);
  });

  it("listas de tareas: casillas deshabilitadas, nunca editables", () => {
    const root = view("- [x] hecho\n- [ ] pendiente");
    const boxes = Array.from(root.querySelectorAll("input"));
    expect(boxes).toHaveLength(2);
    expect(boxes.every((box) => box.type === "checkbox" && box.disabled)).toBe(true);
    expect(boxes.map((box) => box.checked)).toEqual([true, false]);
  });

  it("código en línea", () => {
    const root = view("Usa `npm run build` para compilar.");
    const code = root.querySelector("p > code");
    expect(code?.textContent).toBe("npm run build");
    expect(root.querySelector(".law-md__code")).toBeNull();
  });
});

/* ─────────────────────────── Código ─────────────────────────── */

describe("bloques de código", () => {
  it("lenguaje registrado: etiqueta, resaltado por árbol y «Copiar» con el texto exacto", async () => {
    const source = 'const saludo: string = "hola";\nconsole.log(saludo);';
    const root = view("```ts\n" + source + "\n```");
    const block = root.querySelector(".law-md__code")!;
    expect(block.querySelector(".law-md__code-lang")?.textContent).toBe("ts");
    // Resaltado real: hay spans de highlight.js y el texto queda intacto.
    expect(block.querySelector("code.hljs .hljs-keyword")?.textContent).toBe("const");
    expect(block.querySelector("pre")?.textContent).toBe(source);

    await act(async () => {
      fireEvent.click(within(block as HTMLElement).getByRole("button", { name: "Copiar código" }));
    });
    expect(writeText).toHaveBeenCalledWith(source);
    expect(within(block as HTMLElement).getByText("Copiado")).toBeTruthy();
  });

  it("sin lenguaje: etiqueta «texto» y sin resaltado", () => {
    const root = view("```\nlínea 1\nlínea 2\n```");
    const block = root.querySelector(".law-md__code")!;
    expect(block.querySelector(".law-md__code-lang")?.textContent).toBe("texto");
    expect(block.querySelector(".hljs")).toBeNull();
    expect(block.querySelector("pre")?.textContent).toBe("línea 1\nlínea 2");
  });

  it("lenguaje no registrado: se muestra el declarado, como texto y sin fallar", () => {
    const root = view("```cobol\nDISPLAY 'HOLA'.\n```");
    const block = root.querySelector(".law-md__code")!;
    expect(block.querySelector(".law-md__code-lang")?.textContent).toBe("cobol");
    expect(block.querySelector(".hljs")).toBeNull();
    expect(block.querySelector("pre")?.textContent).toBe("DISPLAY 'HOLA'.");
  });

  it("alias de lenguajes: sh, ps1, py, toml, html, js", () => {
    for (const alias of ["sh", "ps1", "py", "toml", "html", "js", "bash", "powershell"]) {
      expect(isHighlightable(alias), alias).toBe(true);
    }
    expect(isHighlightable("cobol")).toBe(false);
    expect(isHighlightable(null)).toBe(false);
  });

  it("si el portapapeles falla se declara «No se pudo copiar»", async () => {
    writeText.mockRejectedValueOnce(new Error("denegado"));
    const root = view("```\nx\n```");
    await act(async () => {
      fireEvent.click(within(root).getByRole("button", { name: "Copiar código" }));
    });
    expect(within(root).getByText("No se pudo copiar")).toBeTruthy();
  });

  it("streaming: una valla sin cerrar ya se pinta como bloque con lo recibido", () => {
    const root = view("Aquí va:\n\n```python\ndef f():\n    return 1");
    const block = root.querySelector(".law-md__code")!;
    expect(block.querySelector(".law-md__code-lang")?.textContent).toBe("python");
    expect(block.querySelector("pre")?.textContent).toBe("def f():\n    return 1");
  });

  it("el código con HTML dentro se muestra literal", () => {
    const root = view("```html\n<script>alert(1)</script>\n```");
    expect(root.querySelector("pre")?.textContent).toBe("<script>alert(1)</script>");
    expectInert(root);
  });
});

/* ─────────────────────────── Enlaces e imágenes ─────────────────────────── */

describe("enlaces e imágenes", () => {
  it("enlace https: aspecto de enlace NO navegable, host visible y «Copiar enlace»", async () => {
    const root = view("Mira [la guía](https://example.com/docs?x=1).");
    expect(root.querySelector("a")).toBeNull();
    const link = root.querySelector(".law-md__link") as HTMLElement;
    expect(link.getAttribute("title")).toBe("https://example.com/docs?x=1");
    expect(link.querySelector(".law-md__link-label")?.textContent).toBe("la guía");
    expect(link.querySelector(".law-md__link-host")?.textContent).toBe(" (example.com)");

    await act(async () => {
      fireEvent.click(
        within(link).getByRole("button", { name: "Copiar enlace https://example.com/docs?x=1" }),
      );
    });
    expect(writeText).toHaveBeenCalledWith("https://example.com/docs?x=1");
    expectInert(root);
  });

  it("autoenlace: la URL ya es el texto y no se repite el host", () => {
    const root = view("Visita https://example.org/ahora");
    const link = root.querySelector(".law-md__link") as HTMLElement;
    expect(link.querySelector(".law-md__link-label")?.textContent).toBe(
      "https://example.org/ahora",
    );
    expect(link.querySelector(".law-md__link-host")).toBeNull();
    expectInert(root);
  });

  it("imagen: nunca se carga; texto «[imagen: …]» y enlace copiable si es http(s)", () => {
    const root = view("![Diagrama](https://example.com/a.png)");
    expect(root.querySelector("img")).toBeNull();
    const image = root.querySelector(".law-md__image") as HTMLElement;
    expect(image.textContent).toContain("[imagen: Diagrama]");
    expect(
      within(image).getByRole("button", {
        name: "Copiar enlace de la imagen https://example.com/a.png",
      }),
    ).toBeTruthy();
    expectInert(root);
  });
});

/* ─────────────────────────── Contenido malicioso ─────────────────────────── */

describe("contenido malicioso", () => {
  const CASES: [string, string][] = [
    ["script en bloque", "<script>alert(1)</script>"],
    ["script en línea", "hola <script>alert(1)</script> adiós"],
    ["img onerror", '<img src=x onerror="alert(1)">'],
    ["iframe", '<iframe src="https://example.com"></iframe>'],
    ["svg onload", '<svg onload="alert(1)"><circle r="5"/></svg>'],
    ["estilo y enlace", '<style>body{display:none}</style><link rel="stylesheet" href="x.css">'],
    ["formulario", '<form action="https://example.com"><button>ok</button></form>'],
    ["a con href en HTML", '<a href="javascript:alert(1)">pulsa</a>'],
    ["enlace javascript:", "[pulsa](javascript:alert(1))"],
    ["enlace con mayúsculas", "[pulsa](JaVaScRiPt:alert(1))"],
    ["enlace entre <>", "[pulsa](<javascript:alert(1)>)"],
    ["entidad tabulador", "[pulsa](java&#x09;script:alert(1))"],
    ["entidad dos puntos", "[pulsa](javascript&#58;alert(1))"],
    ["data:text/html", "[pulsa](data:text/html,<script>alert(1)</script>)"],
    ["vbscript:", "[pulsa](vbscript:msgbox(1))"],
    ["file:", "[pulsa](file:///C:/Windows/win.ini)"],
    ["relativo", "[pulsa](/admin)"],
    ["referencia javascript:", "[pulsa][r]\n\n[r]: javascript:alert(1)"],
    ["autoenlace javascript:", "<javascript:alert(1)>"],
    ["imagen data:svg", "![x](data:image/svg+xml;base64,PHN2ZyBvbmxvYWQ9YWxlcnQoMSk+)"],
    ["imagen javascript:", "![x](javascript:alert(1))"],
    ["imagen remota", "![x](http://example.com/rastreo.gif)"],
  ];

  for (const [name, source] of CASES) {
    it(`${name}: nada se interpreta ni navega`, () => {
      const root = view(source);
      expectInert(root);
    });
  }

  it("el HTML del modelo aparece como texto literal (el usuario ve lo que llegó)", () => {
    const evil = '<img src=x onerror="alert(1)"><script>alert(2)</script>';
    const root = view(evil);
    expect(root.textContent).toContain(evil);
    expectInert(root);
  });

  it("enlaces con esquemas no permitidos: solo texto, sin «Copiar enlace» ni host", () => {
    for (const href of [
      "javascript:alert(1)",
      "JaVaScRiPt:alert(1)",
      "data:text/html,x",
      "vbscript:x",
      "file:///C:/x",
      "/relativo",
    ]) {
      cleanup();
      const root = view(`[pulsa](${href})`);
      expect(root.querySelector(".law-md__link"), href).toBeNull();
      expect(root.querySelector(".law-md__link-text")?.textContent, href).toBe("pulsa");
      expect(within(root).queryByRole("button"), href).toBeNull();
    }
  });
});

describe("safeHttpUrl", () => {
  it("acepta http/https con host y normaliza", () => {
    expect(safeHttpUrl("https://example.com")).toBe("https://example.com/");
    expect(safeHttpUrl("  HTTP://Example.com/a  ")).toBe("http://example.com/a");
  });

  it("rechaza cualquier otro esquema, relativas y valores vacíos", () => {
    for (const raw of [
      "javascript:alert(1)",
      "java\tscript:alert(1)",
      "java\nscript:alert(1)",
      " JAVASCRIPT:alert(1)",
      "data:text/html,x",
      "vbscript:x",
      "file:///C:/x",
      "mailto:a@b.c",
      "ftp://example.com",
      "//example.com",
      "/admin",
      "example.com",
      "",
      "   ",
      null,
      undefined,
    ]) {
      expect(safeHttpUrl(raw), String(raw)).toBeNull();
    }
  });
});

describe("rendimiento", () => {
  it("un mensaje de ~50 000 caracteres se analiza en un tiempo acotado (medido)", () => {
    const section = [
      "## Sección",
      "",
      "Párrafo con **negrita**, `código` y un [enlace](https://example.com).",
      "",
      "- elemento uno",
      "- elemento dos",
      "",
      "```ts",
      "const valor: number = 42;",
      "```",
      "",
      "| a | b |",
      "|---|---|",
      "| 1 | 2 |",
      "",
    ].join("\n");
    let text = "";
    while (text.length < 50_000) text += section;
    const started = performance.now();
    const root = view(text);
    const elapsed = performance.now() - started;
    // Se informa la medida (no es una aserción de precisión): el umbral solo
    // atrapa regresiones graves (p. ej. recompilar gramáticas por bloque).
    console.info(`[T3] Markdown de ${text.length} caracteres: ${elapsed.toFixed(0)} ms`);
    expect(root.querySelectorAll(".law-md__code").length).toBeGreaterThan(100);
    expect(elapsed).toBeLessThan(5000);
    screen.getAllByRole("table");
  });
});

/* ════════ T3 · fase 4: viñetas y números dentro de las respuestas ════════ */

describe("listas con viñetas y números (T3, fase 4)", () => {
  let sheet: HTMLStyleElement;
  beforeEach(() => {
    sheet = document.createElement("style");
    sheet.textContent = `${globalCss}\n${markdownCss}`;
    document.head.appendChild(sheet);
  });
  afterEach(() => sheet.remove());

  const markerOf = (el: Element) => getComputedStyle(el).listStyleType;

  it("las respuestas muestran viñetas, números y viñetas anidadas", () => {
    const root = view("- uno\n- dos\n  - anidado\n\n1. primero\n2. segundo\n");
    const [outer, nested] = Array.from(root.querySelectorAll("ul"));
    expect(markerOf(outer!)).toBe("disc");
    expect(markerOf(nested!)).toBe("circle");
    expect(markerOf(root.querySelector("ol")!)).toBe("decimal");
  });

  it("las listas de tareas usan la casilla, sin viñeta", () => {
    const root = view("- [x] hecho\n- [ ] pendiente\n");
    const list = root.querySelector("ul")!;
    expect(list.querySelectorAll('input[type="checkbox"]')).toHaveLength(2);
    expect(markerOf(list)).toBe("none");
  });

  it("el estilo global no cambia: fuera de las respuestas, `ul` sigue sin viñetas", () => {
    view("- dentro\n");
    const outside = document.createElement("ul");
    outside.innerHTML = "<li>menú</li>";
    document.body.appendChild(outside);
    expect(markerOf(outside)).toBe("none");
    outside.remove();
  });
});

