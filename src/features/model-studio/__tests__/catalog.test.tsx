/**
 * T5 (fase 3) — Catálogo de Model Studio de extremo a extremo con el
 * transporte guionizado y el catálogo REAL que serializa Rust
 * (`model_catalog.golden.json`: dos RTX 5060 Ti y Gemma 4 12B ya
 * descargado), en español y en inglés; más la regla de diseño (la lista
 * crece con la página).
 *
 * T6 (fase 2): el orden es el del recomendador para las mismas respuestas que
 * «Empezar» (que son el mismo cálculo se prueba en Rust,
 * `el_primero_del_catalogo_es_la_recomendacion_de_empezar`), y aquí viven la
 * lista completa, las reglas y los criterios que antes enseñaba «Empezar».
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, within, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));

import catalogGolden from "../../../lib/__tests__/fixtures/model_catalog.golden.json";
import roomGolden from "../../../lib/__tests__/fixtures/room.golden.json";
import inventoryGolden from "../../../lib/__tests__/fixtures/model_inventory.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { DownloadsProvider } from "../../downloads/DownloadsProvider";
import type { ModelCatalogDto } from "../../../lib/modelInventory";
import { START_ANSWERS_STORAGE_KEY } from "../../../lib/recommender";
import { filterCatalog } from "../Catalog";
import { ModelStudio } from "../ModelStudio";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let catalog: ModelCatalogDto;
let calls: string[];
let catalogAnswers: unknown[];

beforeEach(() => {
  localStorage.clear();
  invokeMock.mockReset();
  catalog = structuredClone(catalogGolden) as unknown as ModelCatalogDto;
  calls = [];
  catalogAnswers = [];
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    calls.push(command);
    switch (command) {
      case "model_inventory":
        return inventoryGolden;
      case "model_catalog":
        catalogAnswers.push(args?.answers);
        return { ...catalog, answers: args?.answers };
      case "supervisor_status":
        return supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });
      default:
        // El recorrido de «Instalar y empezar» ya tiene sus propias pruebas
        // (Empezar); aquí basta con comprobar que arranca con la variante.
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
});

afterEach(() => cleanup());

function openCatalog(language: "es" | "en" = "es", userMode: "simple" | "advanced" = "simple") {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language }),
  );
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <SupervisorStatusProvider>
            <DownloadsProvider>
              <ModelStudio navigate={vi.fn()} />
            </DownloadsProvider>
          </SupervisorStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  fireEvent.click(screen.getByRole("tab", { name: language === "es" ? "Catálogo" : "Catalog" }));
}

function titles(): string[] {
  return screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent ?? "");
}

function card(title: string): HTMLElement {
  return screen.getAllByRole("heading", { name: title })[0]!.closest(".law-model") as HTMLElement;
}

describe("Catálogo (español, Sencillo)", () => {
  it("enseña lo que cabe y pliega lo que no, con su número", async () => {
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    expect(titles()).toHaveLength(36);
    const gemma = within(card("Gemma 4 12B"));
    expect(gemma.getByText("Ya lo tienes")).toBeTruthy();
    expect(gemma.getByRole("button", { name: "Empezar con este" })).toBeTruthy();
    expect(within(card("Swift 1.5")).getByRole("button", { name: "Instalar y empezar" })).toBeTruthy();
    // Lo que no cabe, plegado: ni su título ni su botón a la vista.
    expect(screen.queryByText("No cabe en este equipo")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "15 no caben en este equipo" }));
    expect(titles()).toHaveLength(51);
    const notFitting = screen.getAllByText("No cabe en este equipo");
    expect(notFitting).toHaveLength(15);
    // Ninguna fila que no cabe ofrece instalar.
    for (const badge of notFitting) {
      const row = badge.closest(".law-model") as HTMLElement;
      expect(within(row).queryByRole("button")).toBeNull();
    }
    const text = document.body.textContent ?? "";
    expect(text).not.toMatch(T2_SIMPLE_JARGON);
    expect(text).not.toMatch(/recommender\.|modelStudio\./);
    expect(screen.queryByText("Criterios, medidas y fuentes")).toBeNull();
    expect(screen.queryByText("Reglas del recomendador")).toBeNull();
    expect(screen.queryByText("Modelos que la app no ofrece")).toBeNull();
  });

  it("los filtros de uso, motor y «solo los que caben» se combinan", async () => {
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    const uses = within(screen.getByRole("group", { name: "Para qué" }));
    fireEvent.click(uses.getByRole("button", { name: "Programar" }));
    expect(uses.getByRole("button", { name: "Programar" }).getAttribute("aria-pressed")).toBe("true");
    // Qwen3.8 Flash-Next no documenta programar; su versión Coder, sí.
    expect(titles()).not.toContain("Qwen3.8 Flash-Next");
    expect(titles()).toContain("Qwen3.8 Flash-Next Coder");
    fireEvent.click(
      within(screen.getByRole("group", { name: "Motor" })).getByRole("button", { name: "Basalt" }),
    );
    expect(screen.getByText("8 de 51 modelos")).toBeTruthy();
    for (const title of titles()) {
      expect(within(card(title)).getByText("Basalt")).toBeTruthy();
    }
    fireEvent.click(screen.getByLabelText("Solo los que caben en este equipo"));
    expect(screen.queryByRole("button", { name: /no caben en este equipo/ })).toBeNull();
    fireEvent.click(
      within(screen.getByRole("group", { name: "Motor" })).getByRole("button", { name: "Todos" }),
    );
    fireEvent.click(uses.getByRole("button", { name: "Todos" }));
    expect(screen.getByText("36 de 51 modelos")).toBeTruthy();
  });

  it("lo que no se puede comprobar se ve, con su motivo y sin botón", async () => {
    const index = catalog.rows.findIndex((r) => r.candidate.modelName === "Swift 1.5");
    const row = catalog.rows.splice(index, 1)[0]!;
    const reason = { code: "recommender.exclusion.cannotEstimate", params: {} };
    // Como lo serializa Rust: una variante excluida no tiene puesto.
    row.candidate = { ...row.candidate, eligible: false, exclusion: reason, rank: null };
    row.fit = { verdict: "unverified", reason };
    row.start = null;
    // …y va detrás de las elegibles: el orden lo da Rust, no la interfaz (T6).
    catalog.rows.push(row);
    openCatalog();
    // Sigue contando entre lo que se ve.
    await screen.findByText("36 de 51 modelos");
    // Sigue a la vista (no se pliega con lo que no cabe), detrás de lo que cabe.
    const shown = titles();
    expect(shown[shown.length - 1]).toBe("Swift 1.5");
    const swift = within(card("Swift 1.5"));
    expect(swift.getByText("Sin comprobar en este equipo")).toBeTruthy();
    expect(swift.queryByRole("button")).toBeNull();
  });

  it("«Instalar y empezar» y «Empezar con este» abren el recorrido de «Empezar» con esa variante", async () => {
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    fireEvent.click(within(card("Swift 1.5")).getByRole("button", { name: "Instalar y empezar" }));
    expect(await screen.findByText("Instalar y empezar: Swift 1.5 con Strata")).toBeTruthy();
    cleanup();
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    fireEvent.click(within(card("Gemma 4 12B")).getByRole("button", { name: "Empezar con este" }));
    expect(await screen.findByText("Instalar y empezar: Gemma 4 12B con Basalt")).toBeTruthy();
  });

  it("un fallo se explica y se puede reintentar", async () => {
    let failing = true;
    const scripted = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "model_catalog" && failing) {
        throw { code: "internal", message: { code: "modelStudio.error.taskFailed", params: { error: "x" } } };
      }
      return scripted(command, args);
    });
    openCatalog();
    expect(await screen.findByText("No se pudo preparar el catálogo.")).toBeTruthy();
    failing = false;
    fireEvent.click(screen.getByRole("button", { name: "Volver a buscar" }));
    await screen.findByText("36 de 51 modelos");
  });
});

describe("variantes con el mismo nombre", () => {
  /** Las tarjetas de un modelo con un motor, tal como se ven. */
  function cards(title: string, engine: string): HTMLElement[] {
    return screen
      .getAllByRole("heading", { level: 3 })
      .filter((h) => h.textContent === title)
      .map((h) => h.closest(".law-model") as HTMLElement)
      .filter((c) => within(c).queryByText(engine) !== null);
  }

  it("Sencillo distingue cada «Inkling 2 Mini» con su diferencia documentada", async () => {
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    const notes = cards("Inkling 2 Mini", "Strata").map(
      (c) => c.querySelector(".law-catalog__variant")?.textContent,
    );
    expect(notes).toEqual([
      // T6: las mismas cinco notas, en el orden del recomendador.
      "La de más calidad: no pierde nada respecto al original.",
      "Versión compacta y rápida: la más ligera.",
      "Comprimida con poca pérdida: conserva el 99,2 % de los resultados del original, según su autor.",
      "Calidad alta: la versión principal de Strata.",
      "Buena calidad, pero Strata solo le da un soporte básico.",
    ]);
    // La única de su modelo no lleva nota.
    expect(card("Swift 1.5").querySelector(".law-catalog__variant")).toBeNull();
  });

  it("ninguna pareja con el mismo nombre y motor se ve igual, ni en español ni en inglés", async () => {
    for (const language of ["es", "en"] as const) {
      openCatalog(language);
      await screen.findByText(language === "es" ? "36 de 51 modelos" : "36 of 51 models");
      fireEvent.click(
        screen.getByRole("button", { name: /^15 (no caben en|do not fit) / }),
      );
      const seen = new Set<string>();
      for (const heading of screen.getAllByRole("heading", { level: 3 })) {
        const c = heading.closest(".law-model") as HTMLElement;
        const engine = ["Basalt", "Strata", "llama.cpp"].find(
          (name) => within(c).queryByText(name) !== null,
        );
        const key = `${heading.textContent}|${engine}|${c.querySelector(".law-catalog__variant")?.textContent ?? ""}`;
        expect(seen.has(key), key).toBe(false);
        seen.add(key);
      }
      expect(seen.size).toBe(51);
      cleanup();
    }
  });

  it("si la fuente no documenta la diferencia, se dice", async () => {
    const row = catalog.rows.find((r) => r.candidate.variantId === "strata:inkling-2-mini/SQ-10")!;
    row.variantNote = { text: { code: "modelStudio.variant.undocumented", params: {} }, source: null };
    openCatalog();
    expect(
      await screen.findByText(
        "Su autor no explica en qué se diferencia de las otras versiones de este modelo.",
      ),
    ).toBeTruthy();
  });

  it("Avanzado enseña el nombre exacto de la variante y la fuente de la diferencia", async () => {
    openCatalog("es", "advanced");
    await screen.findByText("36 de 51 modelos");
    // La segunda está también con llama.cpp (T11), que solo tiene esa: allí no hay diferencia que dar.
    fireEvent.click(
      within(screen.getByRole("group", { name: "Motor" })).getByRole("button", { name: "Strata" }),
    );
    for (const label of ["Inkling 2 Mini SQ-10", "Inkling 2 Mini GSQ-RCO-IQ3_S"]) {
      const c = within(card(label));
      const term = c.getByText("Diferencia con las otras versiones");
      expect(term.nextElementSibling?.textContent).toContain("BUILD_ABOUT");
    }
  });
});

describe("ordenado para lo que has elegido (T6)", () => {
  it("pide el catálogo con las respuestas de «Empezar» y dice para qué está ordenado", async () => {
    const stored = { uses: ["coding"], preference: "fast" };
    localStorage.setItem(START_ANSWERS_STORAGE_KEY, JSON.stringify(stored));
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    for (const sent of catalogAnswers) expect(sent).toEqual(stored);
    expect(document.querySelector(".law-answers")?.textContent).toBe(
      "Ordenado para:Programar·Respuestas rápidas·Cambiar",
    );
  });

  it("«Cambiar» abre el mismo cuestionario, reordena y lo recuerda para «Empezar»", async () => {
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    expect(document.querySelector(".law-answers")?.textContent).toBe(
      "Ordenado para:Todo·Equilibrado·Cambiar",
    );
    const before = catalogAnswers.length;
    // Cerrar sin enviar no cambia nada.
    fireEvent.click(screen.getByRole("button", { name: "Cambiar" }));
    fireEvent.click(screen.getByLabelText("Programar"));
    fireEvent.click(screen.getByRole("button", { name: "Atrás" }));
    expect(catalogAnswers).toHaveLength(before);
    expect(localStorage.getItem(START_ANSWERS_STORAGE_KEY)).toBeNull();
    // Enviarlo, sí.
    fireEvent.click(screen.getByRole("button", { name: "Cambiar" }));
    expect((screen.getByLabelText("Programar") as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByLabelText("Programar"));
    fireEvent.click(screen.getByLabelText(/Que responda rápido/));
    fireEvent.click(screen.getByRole("button", { name: "Ordenar el catálogo" }));
    await screen.findByText("36 de 51 modelos");
    const wanted = { uses: ["coding"], preference: "fast" };
    expect(catalogAnswers.slice(before)).toEqual([wanted]);
    expect(JSON.parse(localStorage.getItem(START_ANSWERS_STORAGE_KEY)!)).toEqual(wanted);
    expect(document.querySelector(".law-answers")?.textContent).toContain("Programar·Respuestas rápidas");
  });

  it("el orden es el que da Rust y solo la primera lleva «Mejor para ti»", async () => {
    openCatalog("es", "advanced");
    await screen.findByText("36 de 51 modelos");
    const names = Array.from(document.querySelectorAll(".law-model__title"));
    expect(names.map((name) => name.textContent)).toEqual(
      catalog.rows.filter((r) => r.fit.verdict !== "doesNotFit").map((r) => r.candidate.label),
    );
    const badges = screen.getAllByText("Mejor para ti");
    expect(badges).toHaveLength(1);
    expect(badges[0]!.closest(".law-model")).toBe(document.querySelector(".law-model"));
  });

  it("si un filtro esconde la mejor, ninguna otra hereda el distintivo", async () => {
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    expect(catalog.rows[0]!.candidate.engineId).toBe("basalt");
    const engines = within(screen.getByRole("group", { name: "Motor" }));
    fireEvent.click(engines.getByRole("button", { name: "Strata" }));
    expect(titles().length).toBeGreaterThan(0);
    expect(screen.queryByText("Mejor para ti")).toBeNull();
    fireEvent.click(engines.getByRole("button", { name: "Todos" }));
    expect(screen.getAllByText("Mejor para ti")).toHaveLength(1);
  });

  it("cada fila dice encaje, rapidez aquí, usos y descarga; medida solo si cuenta", async () => {
    const measured = {
      variantId: catalog.rows[0]!.candidate.variantId,
      tokensPerSecond: 82.8,
      answers: 1,
      minAnswers: 3,
      counts: false,
      firstAtMs: Date.UTC(2026, 11, 12, 12),
      lastAtMs: Date.UTC(2026, 11, 12, 12),
    };
    catalog.rows[0]!.candidate.measured = measured;
    const second = catalog.rows[1]!.candidate;
    second.measured = { ...measured, variantId: second.variantId, answers: 5, counts: true };
    openCatalog();
    await screen.findByText("36 de 51 modelos");
    const cells = (index: number) =>
      Array.from(document.querySelectorAll(".law-model")[index]!.querySelectorAll("dl > div")).map(
        (cell) => [cell.querySelector("dt")?.textContent, cell.querySelector("dd")?.textContent],
      );
    const [fit, speed, uses, download] = cells(0);
    expect(fit).toEqual(["Encaje", "Cabe en este equipo"]);
    expect(speed).toEqual([
      "Rapidez aquí",
      "la más altacabe entero en tus tarjetas gráficas; sin medir todavía",
    ]);
    expect(uses![0]).toBe("Usos");
    expect(uses![1]).toContain("Programar");
    expect(download).toEqual(["Descarga", "34,4 GB"]);
    expect(cells(1)[1]).toEqual([
      "Rapidez aquí",
      "unos 83 tokens por segundomedido en tu equipo, en 5 respuestas",
    ]);
    expect(screen.queryByText(/no cuenta/)).toBeNull();
  });

  it("si cabría cerrando programas, lo dice y ofrece hacer sitio (T12)", async () => {
    const tight = catalog.rows.find((r) => r.fit.verdict === "doesNotFit")!;
    tight.fit.reason = { code: "recommender.exclusion.needsRoom", params: { missingGb: 2.3 } };
    openCatalog();
    fireEvent.click(await screen.findByRole("button", { name: /no caben/ }));
    expect(await screen.findByText(/faltan 2,3 GB de memoria libre\. Cerrando programas/)).toBeTruthy();
    // Solo en esa fila: en las demás no hay nada que hacer.
    const offer = screen.getAllByRole("button", { name: "Hacer sitio" });
    expect(offer).toHaveLength(1);
    // En cuanto hay sitio se vuelve a medir la memoria y a ordenar la lista: ya no es la misma.
    const usual = invokeMock.getMockImplementation()!;
    const room = structuredClone(roomGolden.room);
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command !== "room_programs") return usual(command, args);
      const now = structuredClone(room);
      room.freeRamBytes += 3e9;
      return now;
    });
    const calls = (command: string) => invokeMock.mock.calls.filter(([it]) => it === command);
    const before = calls("model_catalog").length;
    fireEvent.click(offer[0]!);
    fireEvent.click(await screen.findByRole("button", { name: "Volver a mirar" }));
    await waitFor(() => expect(calls("model_catalog")).toHaveLength(before + 1));
    expect(calls("system_facts_get").pop()).toEqual(["system_facts_get", { refresh: true }]);
  });

  it("si no cabe ninguno, lo dice y remite a los motivos", async () => {
    catalog.rows = catalog.rows.filter((r) => r.fit.verdict === "doesNotFit");
    openCatalog();
    expect(await screen.findByText(/^Ninguno de estos modelos cabe en este equipo/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "15 no caben en este equipo" })).toBeTruthy();
    expect(screen.queryByText("Mejor para ti")).toBeNull();
  });
});

describe("Catálogo (Avanzado y en inglés)", () => {
  /** Valor de una línea del desplegable de una fila. */
  function detail(row: HTMLElement, label: string): string {
    const term = within(row).getAllByText(label).find((e) => e.closest(".law-catalog__evidence"))!;
    return term.parentElement!.textContent!.slice(label.length);
  }

  it("cada fila despliega puesto, resultado, motor y velocidades (la tabla que tenía «Empezar»)", async () => {
    const first = catalog.rows[0]!.candidate;
    first.measured = {
      variantId: first.variantId,
      tokensPerSecond: 82.8,
      answers: 1,
      minAnswers: 3,
      counts: false,
      firstAtMs: Date.UTC(2026, 11, 12, 12),
      lastAtMs: Date.UTC(2026, 11, 12, 12),
    };
    const gemma = catalog.rows.find((r) => r.candidate.present)!.candidate;
    gemma.presentPath = "D:\\mis-modelos\\gemma.basalt";
    gemma.presentNote = {
      code: "recommender.presentNote.pinned",
      params: { path: "D:\\mis-modelos\\gemma.basalt", commit: "0000000" },
    };
    openCatalog("es", "advanced");
    await screen.findByText("36 de 51 modelos");
    const rows = Array.from(document.querySelectorAll<HTMLElement>(".law-model"));
    // Puesto solo para la versión elegida de cada modelo y motor.
    const shown = catalog.rows.filter((r) => r.fit.verdict !== "doesNotFit");
    expect(rows.map((row) => detail(row, "Puesto"))).toEqual(
      shown.map((r) => (r.candidate.rank === null ? "—" : String(r.candidate.rank))),
    );
    const other = shown.findIndex((r) => r.candidate.eligible && r.candidate.rank === null);
    expect(other).toBeGreaterThan(0);
    expect(detail(rows[0]!, "Resultado")).toBe("Elegible");
    expect(detail(rows[other]!, "Resultado")).toMatch(
      /^Otra versión de .* no compite \(se elige una por modelo\)$/,
    );
    expect(detail(rows[0]!, "Motor")).toBe("Basalt (Compatible)");
    // La medida que no cuenta, junto a la publicada, que es la que ordena.
    expect(detail(rows[0]!, "Velocidad")).toMatch(
      /82,8 tok\/s medidos \(1 respuesta, .*no cuenta: hacen falta 3\).*445 tok\/s publicados por su autor.*qwen4-35b-a3b\.md §Speed/,
    );
    expect(detail(rows[0]!, "Puntos por usos")).toBe(String(first.usesScore));
    const present = card(gemma.label);
    expect(detail(present, "Archivo")).toMatch(
      /^Ya descargado \(D:\\mis-modelos\\gemma\.basalt\)Archivo en D:\\mis-modelos/,
    );
    // Sin medida ni cifra publicada que ordene, la regla relativa.
    const strata = shown.findIndex((r) => r.candidate.published === null);
    expect(detail(rows[strata]!, "Velocidad")).toMatch(/\(regla relativa\)$/);
    // Las que no caben, con su motivo como resultado.
    fireEvent.click(screen.getByRole("button", { name: "15 no caben en este equipo" }));
    const excluded = screen.getAllByText("No cabe en este equipo")[0]!.closest<HTMLElement>(".law-model")!;
    expect(detail(excluded, "Puesto")).toBe("—");
    expect(detail(excluded, "Resultado").length).toBeGreaterThan(10);
  });

  it("al pie, las reglas del recomendador y los usos que cuentan", async () => {
    openCatalog("es", "advanced");
    await screen.findByText("36 de 51 modelos");
    const rules = screen.getByText("Reglas del recomendador").closest<HTMLElement>(".law-card")!;
    expect(within(rules).getAllByRole("listitem")).toHaveLength(catalog.rules.length);
    expect(rules.textContent).toMatch(/Usos tenidos en cuenta: Conversar y escribir/);
  });

  it("en inglés: criterios, reglas y modelos no ofrecidos, sin español", async () => {
    openCatalog("en", "advanced");
    await screen.findByText("36 of 51 models");
    fireEvent.click(screen.getByRole("button", { name: "15 do not fit this computer" }));
    expect(screen.getAllByText("Memory fit").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Compatible engine").length).toBeGreaterThan(0);
    expect(
      screen.getByText(/^Order between models: fast = speed, then uses, with the ones that will be slower than reading speed last; balanced = the sum/),
    ).toBeTruthy();
    const body = document.body.textContent ?? "";
    expect(body).toContain(": No official download source:");
    expect(body).toMatch(
      /CardsRamDisk: This is an estimate: the weights are taken as roughly the size of the model file/,
    );
    expect(body).toMatch(/the drafter's KV documented by the guide/);
    expect(body).not.toMatch(/\b(guided|strata|scope|recommender|modelStudio)\.\w+\.\w/);
    for (const spanish of ["Estimación declarada", "Habitación de", "Requiere", "Descarga documentada", "borrador"]) {
      expect(body).not.toContain(spanish);
    }
    expect(spanishBits(frontText(catalog))).toEqual([]);
  });

  it("Avanzado enseña la etiqueta, la licencia y los modelos que la app no ofrece", async () => {
    openCatalog("es", "advanced");
    await screen.findByText("36 de 51 modelos");
    expect(titles()).toContain("Gemma 4 12B F8");
    expect(screen.getByText("Modelos que la app no ofrece")).toBeTruthy();
    expect(screen.getByText(catalog.excludedModels[0]!.what)).toBeTruthy();
    // T6: la licencia (con su enlace), en el desplegable de la fila.
    expect(detail(card("Gemma 4 12B F8"), "Licencia")).toMatch(/ · https:\/\//);
    // La fuente de cada dato, la que da Rust para esa variante.
    const gemma = within(card("Gemma 4 12B F8"));
    const facts = gemma
      .getByText("Criterios, medidas y fuentes")
      .closest("details")!
      .querySelector(".law-catalog__criteria")!;
    const evidence = catalog.rows.find((r) => r.candidate.label === "Gemma 4 12B F8")!.candidate.evidence;
    expect(facts.querySelectorAll("dt")).toHaveLength(evidence.length);
  });

  it("en inglés no queda español y Sencillo sigue sin jerga", async () => {
    openCatalog("en");
    await screen.findByText("36 of 51 models");
    fireEvent.click(screen.getByRole("button", { name: "15 do not fit this computer" }));
    expect(within(card("Gemma 4 12B")).getByText("You already have it")).toBeTruthy();
    const text = frontText(catalog);
    expect(spanishBits(text)).toEqual([]);
    expect(text).not.toMatch(T2_SIMPLE_JARGON);
  });
});

describe("filtro del catálogo (puro)", () => {
  it("separa lo que se ve de lo que no cabe y conserva el orden de la tabla", () => {
    const all = filterCatalog(catalog.rows, { use: null, engine: null, onlyFits: false });
    expect(all.shown.length + all.notFitting.length).toBe(51);
    const ids = catalog.rows.map((r) => r.candidate.variantId);
    const order = (list: typeof all.shown) => list.map((r) => ids.indexOf(r.candidate.variantId));
    expect(order(all.shown)).toEqual([...order(all.shown)].sort((a, b) => a - b));
    // Una fila sin comprobar: se ve con todos, pero no con «solo los que caben».
    const unverified = catalog.rows.find((r) => r.candidate.modelName === "Swift 1.5")!;
    unverified.fit = { ...unverified.fit, verdict: "unverified" };
    const withUnverified = filterCatalog(catalog.rows, { use: null, engine: null, onlyFits: false });
    expect(withUnverified.shown).toContain(unverified);
    const fits = filterCatalog(catalog.rows, { use: null, engine: null, onlyFits: true });
    expect(fits.notFitting).toEqual([]);
    expect(fits.shown).not.toContain(unverified);
    expect(fits.shown.every((r) => r.fit.verdict === "fits")).toBe(true);
  });
});

describe("diseño: la lista crece con la página", () => {
  interface FsLike {
    readFileSync(path: string, encoding: "utf8"): string;
  }

  it("ninguna lista de Model Studio tiene tope de altura ni desplazamiento propio", async () => {
    const name = "node:fs";
    const fs = (await import(/* @vite-ignore */ name)) as FsLike;
    const css = fs.readFileSync("src/features/model-studio/model-studio.css", "utf8");
    const list = css.match(/\n\.law-catalog__list\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(list).toMatch(/max-height:\s*none/);
    expect(list).toMatch(/overflow:\s*visible/);
    expect(css).not.toMatch(/overflow(-y)?:\s*(auto|scroll)/);
    expect(css.match(/max-height:\s*[^;]+/g) ?? []).toEqual(["max-height: none"]);
  });
});
