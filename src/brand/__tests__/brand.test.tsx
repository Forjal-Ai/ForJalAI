/**
 * T3b · fase 2 — marca ForJalAI.
 *
 * - `<ForjalLogo>`: el SVG aprobado; versión pequeña (≤ 32 px) sin chispas ni
 *   borde; al aparecer, un martillazo y chispas, una sola vez.
 * - Nombre visible «ForJalAI» y, sobre todo, que los nombres INTERNOS no han
 *   cambiado (identificador de Tauri = carpetas de datos y `localStorage`).
 */
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { FORJAL_SMALL_MAX, ForjalLogo, ForjalWordmark } from "../ForjalLogo";
import { PreferencesProvider } from "../../lib/preferences";
import { SettingsPage } from "../../features/settings/SettingsPage";

// Ruta en variable: Vite reescribe `new URL("literal", import.meta.url)`.
const read = (relative: string) => readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");

afterEach(() => cleanup());

function svg(container: HTMLElement): SVGSVGElement {
  return container.querySelector("svg") as SVGSVGElement;
}

describe("<ForjalLogo> (T3b)", () => {
  it("tamaño grande: logo completo con borde, cuerpo y dos chispas rojas con brillo", () => {
    const { container } = render(<ForjalLogo size={64} />);
    const logo = svg(container);
    expect(logo.getAttribute("viewBox")).toBe("0 0 100 100");
    expect(logo.getAttribute("width")).toBe("64");
    expect(logo.dataset.variant).toBe("full");
    const rects = logo.querySelectorAll(":scope > rect");
    expect(rects).toHaveLength(2); // loseta + borde
    expect(rects[1].getAttribute("stroke-opacity")).toBe(".12");
    const sparks = logo.querySelectorAll("g.spark path");
    expect(sparks).toHaveLength(2);
    sparks.forEach((p) => expect(p.getAttribute("fill")).toBe("#ff3b3b"));
    // Brillo: copia desenfocada detrás, con un filtro propio referenciado.
    const glow = logo.querySelector("g.law-logo__glow") as SVGGElement;
    const filterRef = /^url\(#(.+)\)$/.exec(glow.getAttribute("filter") ?? "");
    expect(filterRef).not.toBeNull();
    expect(logo.querySelector(`filter[id="${filterRef?.[1]}"] feGaussianBlur`)).not.toBeNull();
  });

  it(`≤ ${FORJAL_SMALL_MAX} px: versión pequeña sin chispas ni borde`, () => {
    for (const size of [16, 24, FORJAL_SMALL_MAX]) {
      const { container, unmount } = render(<ForjalLogo size={size} />);
      const logo = svg(container);
      expect(logo.dataset.variant).toBe("small");
      expect(logo.querySelectorAll(":scope > rect")).toHaveLength(1);
      expect(logo.querySelector(".spark, .law-logo__glow, filter")).toBeNull();
      // El dibujo (yunque y martillo) sigue.
      expect(logo.querySelectorAll("path").length).toBeGreaterThanOrEqual(3);
      unmount();
    }
    const { container } = render(<ForjalLogo size={FORJAL_SMALL_MAX + 1} />);
    expect(svg(container).dataset.variant).toBe("full");
  });

  it("decorativo sin título; con título, imagen con nombre", () => {
    const { container } = render(<ForjalLogo />);
    expect(svg(container).getAttribute("aria-hidden")).toBe("true");
    cleanup();
    render(<ForjalLogo title="ForJalAI" size={48} />);
    expect(screen.getByRole("img", { name: "ForJalAI" })).toBeTruthy();
  });

  it("dos logos en la misma página no comparten el id del filtro", () => {
    const { container } = render(
      <>
        <ForjalLogo size={64} />
        <ForjalLogo size={64} />
      </>,
    );
    const ids = [...container.querySelectorAll("filter")].map((f) => f.id);
    expect(ids).toHaveLength(2);
    expect(new Set(ids).size).toBe(2);
  });

  // T6 (fase 5d): latía sin parar y gastaba un 10 % de un núcleo con la app
  // quieta. Ahora golpea una vez; que nada se mueva en reposo lo vigila
  // `styles/__tests__/effects.test.ts`.
  it("un martillazo al aparecer: martillo, chispas y brillo, una sola vez", () => {
    const css = read("../brand.css");
    for (const [part, frames] of [
      ["hammer", "strike"],
      ["spark", "sparks"],
      ["glow", "flash"],
    ]) {
      expect(css).toMatch(
        new RegExp(String.raw`\.law-logo__${part}\s*\{[^}]*animation: law-logo-${frames} 950ms 250ms backwards;`),
      );
    }
    expect(css.replace(/\/\*[\s\S]*?\*\//g, "")).not.toMatch(/infinite/);
    // Quieto, el brillo se queda encendido.
    expect(css).toMatch(/\.law-logo__glow\s*\{\s*opacity: 0\.45;/);
    const { container } = render(
      <>
        <ForjalLogo size={64} />
        <ForjalLogo size={24} />
      </>,
    );
    expect(container.querySelectorAll('[data-variant="full"] .law-logo__hammer')).toHaveLength(1);
    expect(container.querySelector('[data-variant="small"] .law-logo__hammer')).toBeNull();
  });

  it("el nombre, con sus mayúsculas, también en el CSS", () => {
    render(<ForjalWordmark />);
    expect(screen.getByText("ForJalAI")).toBeTruthy();
    expect(read("../brand.css")).not.toMatch(/text-transform/);
  });
});

describe("el nombre, por fuera y por dentro (T3b, decisión 198)", () => {
  const conf = JSON.parse(read("../../../src-tauri/tauri.conf.json")) as {
    productName: string;
    identifier: string;
    app: { windows: { title: string }[] };
  };

  it("producto, ventana, documento y ventana experimental se llaman ForJalAI", () => {
    expect(conf.productName).toBe("ForJalAI");
    expect(conf.app.windows[0].title).toBe("ForJalAI");
    expect(read("../../../index.html")).toMatch(/<title>ForJalAI<\/title>/);
    expect(read("../../../index.html")).toMatch(/href="\/forjal\.svg"/);
    expect(read("../../../src-tauri/src/experimental/mod.rs")).toMatch(/\.title\("ForJalAI \(experimental\)"\)/);
  });

  it("el identificador (carpetas de datos y localStorage) no vuelve a cambiar", () => {
    // Tauri 2.12.7: app_data_dir / app_local_data_dir = carpeta del sistema +
    // identificador, y el WebView2 guarda ahí su localStorage. Cambiarlo
    // perdería conversaciones, perfiles, motores, modelos y preferencias.
    expect(conf.identifier).toBe("io.github.forjal-ai.forjalai");
    expect(read("../../lib/preferences.tsx")).toMatch(/const STORAGE_KEY = "law\.preferences\.v1";/);
    expect(read("../../../src-tauri/src/engines/install.rs")).toMatch(
      /RECEIPT_FILE_NAME: &str = "\.forjalai-install\.json"/,
    );
  });
});

describe("Ajustes: Apariencia y Acerca de (T3b)", () => {
  it("muestra el selector de tema, el logo, el wordmark, el lema y la versión", () => {
    const { container } = render(
      <PreferencesProvider>
        <SettingsPage />
      </PreferencesProvider>,
    );
    expect(screen.getByRole("group", { name: "Tema" })).toBeTruthy();
    expect(screen.getByText("ForJalAI")).toBeTruthy();
    expect(screen.getByText("Forja tu IA en casa.")).toBeTruthy();
    expect(screen.getByText("Versión 0.0.0-test")).toBeTruthy();
    expect(container.querySelector('svg[data-variant="full"]')).not.toBeNull();
  });
});
