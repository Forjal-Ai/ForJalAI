/**
 * T5 (fase 4, adelanto) — Las descargas y «Instalar y empezar» no se pierden
 * al cambiar de página ni al recargar la interfaz. Se monta la `App` REAL con
 * un backend guionizado que conserva su estado entre montajes, como Rust.
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class { constructor(readonly onmessage?: (message: unknown) => void) {} },
}));
vi.mock("../../../lib/protectedWorkspaceStore", async (original) => ({
  ...(await original<object>()),
  useProtectedWorkspaceMode: () => ({ mode: "legacy", error: null }),
}));

import App from "../../../App";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { FakeBackend, SLOW, SQ10, candidateOf, setPreferences } from "./fakeBackend";

let backend: FakeBackend;

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  backend = new FakeBackend();
  invokeMock.mockReset();
  invokeMock.mockImplementation(backend.handle);
  setPreferences("es");
});
afterEach(() => {
  cleanup();
  backend.dropReplies();
});

async function mountApp(): Promise<void> {
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <ManagedEngineStatusProvider>
                <App />
              </ManagedEngineStatusProvider>
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  await screen.findByRole("navigation");
}

/** Recarga de la ventana: la interfaz nace de cero; el backend, no. */
async function reload(): Promise<void> {
  cleanup();
  backend.dropReplies();
  await mountApp();
}

const menu = () => within(screen.getByRole("navigation"));
const go = (name: string) => fireEvent.click(menu().getByRole("button", { name }));
const indicator = (name: RegExp) => menu().queryByRole("button", { name });

/** Empieza SQ-10 desde Modelos → Catálogo, como en el fallo. */
async function startFromCatalog(): Promise<void> {
  go("Modelos");
  fireEvent.click(screen.getByRole("tab", { name: "Catálogo" }));
  const headings = await screen.findAllByRole("heading", { name: "Inkling 2 Mini" });
  const card = headings
    .map((h) => h.closest(".law-model") as HTMLElement)
    .find((c) => /la más ligera/.test(c.textContent ?? ""))!;
  fireEvent.click(within(card).getByRole("button", { name: "Instalar y empezar" }));
  await waitFor(() => expect(backend.callsOf("strata_model_download")).toHaveLength(1));
}

describe("cambiar de página", () => {
  it("salir y volver mantiene el progreso, y salir no cancela", async () => {
    await mountApp();
    await startFromCatalog();
    backend.progress(37);
    expect(await screen.findByRole("button", { name: /Descargando: 37 %/ }, SLOW)).toBeTruthy();

    go("Ajustes");
    expect(screen.queryByRole("tab", { name: "Descargas" })).toBeNull();
    backend.progress(52);
    const seen = await screen.findByRole("button", { name: /Descargando: 52 %/ }, SLOW);

    // El indicador lleva a la pestaña Descargas con el recorrido abierto.
    fireEvent.click(seen);
    expect(screen.getByRole("tab", { name: "Descargas" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByText("Instalar y empezar: Inkling 2 Mini con Strata")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Detener" })).toBeTruthy();
    expect(backend.callsOf("strata_model_download_cancel")).toEqual([]);
    expect(backend.callsOf("strata_model_download")).toHaveLength(1);
  });

  it("el recorrido sigue en otra página hasta dejar el modelo listo, y lo avisa", async () => {
    await mountApp();
    await startFromCatalog();
    go("Ajustes");
    backend.finishDownload();
    const ready = await screen.findByRole("button", { name: /Modelo listo/ }, SLOW);
    expect(backend.callsOf("strata_service_start")).toHaveLength(1);
    // Lo guardado se borra justo después de pintar el aviso.
    await waitFor(() => expect(backend.downloads.flow).toBeNull(), SLOW);
    await waitFor(() => expect(backend.downloads.last).toBeNull(), SLOW);
    fireEvent.click(ready);
    fireEvent.click(screen.getByRole("button", { name: "Abrir chat" }));
    await waitFor(() => expect(indicator(/Modelo listo/)).toBeNull());
    expect(menu().getByRole("button", { name: "Chat" }).getAttribute("aria-current")).toBe("page");
  });

  it("«Empezar» enseña el recorrido abierto en otra página", async () => {
    await mountApp();
    await startFromCatalog();
    go("Empezar");
    expect(screen.getByText("Instalar y empezar: Inkling 2 Mini con Strata")).toBeTruthy();
    expect(screen.queryByText("Tu equipo")).toBeNull();
  });

  it("Motores enseña la descarga sin elegir motor y «Cancelar» la detiene", async () => {
    backend.beginDownload(12);
    await mountApp();
    go("Motores");
    const title = await screen.findByText("Descargando Inkling 2 Mini", undefined, SLOW);
    const card = within(title.closest(".law-download") as HTMLElement);
    expect((card.getByRole("progressbar") as HTMLProgressElement).value).toBe(12);
    fireEvent.click(card.getByRole("button", { name: "Cancelar la descarga" }));
    await waitFor(() => expect(backend.callsOf("strata_model_download_cancel")).toHaveLength(1));
    expect(
      await screen.findByText("Descarga de Inkling 2 Mini detenida", undefined, SLOW),
    ).toBeTruthy();
    // Detenida por el usuario: el menú no insiste.
    expect(indicator(/Inkling/)).toBeNull();
  });

  it("con un recorrido en marcha no se empieza otro: se dice cuál", async () => {
    await mountApp();
    await startFromCatalog();
    fireEvent.click(screen.getByRole("tab", { name: "Catálogo" }));
    const buttons = await screen.findAllByRole("button", { name: "Instalar y empezar" });
    fireEvent.click(buttons[0]!);
    expect(screen.getByText(/Ya se está instalando Inkling 2 Mini con Strata/)).toBeTruthy();
    expect(backend.callsOf("strata_model_download")).toHaveLength(1);
  });

  it("el indicador abre «Descargas» también si ya se está en otra pestaña de Modelos", async () => {
    await mountApp();
    await startFromCatalog();
    fireEvent.click(screen.getByRole("tab", { name: "Mis modelos" }));
    fireEvent.click(await menu().findByRole("button", { name: /^Descargando/ }, SLOW));
    expect(screen.getByRole("tab", { name: "Descargas" }).getAttribute("aria-selected")).toBe("true");
  });
});

describe("recargar la interfaz", () => {
  it("se reengancha a la descarga sin empezar otra y termina la configuración", async () => {
    await mountApp();
    await startFromCatalog();
    expect(backend.downloads.flow?.paused).toBe(false);
    await reload();
    backend.progress(64);
    expect(await screen.findByRole("button", { name: /Descargando: 64 %/ }, SLOW)).toBeTruthy();
    go("Empezar");
    expect(screen.getByRole("button", { name: "Detener" })).toBeTruthy();
    backend.finishDownload();
    expect(await screen.findByRole("button", { name: "Abrir chat" }, SLOW)).toBeTruthy();
    expect(backend.callsOf("strata_model_download")).toHaveLength(1);
    expect(backend.callsOf("strata_profiles_create")).toHaveLength(1);
    expect(backend.callsOf("strata_service_start")).toHaveLength(1);
  });

  it("si la descarga acabó con fallo durante la recarga, lo dice y no la repite sola", async () => {
    await mountApp();
    await startFromCatalog();
    cleanup();
    backend.dropReplies();
    backend.finishDownload("failed");
    await mountApp();
    go("Empezar");
    expect(await screen.findByRole("button", { name: "Reintentar" }, SLOW)).toBeTruthy();
    expect(backend.callsOf("strata_model_download")).toHaveLength(1);
    // Se apunta después de enseñarlo.
    await waitFor(() => expect(backend.downloads.flow?.paused).toBe(true));
    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(backend.callsOf("strata_model_download")).toHaveLength(2));
  });

  it("un recorrido detenido espera a «Continuar con la configuración»", async () => {
    backend.modelPresent = true;
    backend.downloads.flow = {
      target: { variantId: SQ10, engineId: "strata", modelName: "Inkling 2 Mini", label: "Inkling 2 Mini SQ-10" },
      candidate: candidateOf(SQ10),
      paused: true,
    };
    await mountApp();
    const notice = await screen.findByRole("button", {
      name: "Continuar con la configuración · Inkling 2 Mini. Ver descargas",
    });
    expect(backend.callsOf("engine_installations_scan")).toEqual([]);
    fireEvent.click(notice);
    fireEvent.click(
      within(screen.getByRole("main")).getByRole("button", { name: "Continuar con la configuración" }),
    );
    expect(await screen.findByRole("button", { name: "Abrir chat" }, SLOW)).toBeTruthy();
    expect(backend.callsOf("strata_model_download")).toEqual([]);
  });

  it("recargar mientras arranca no arranca el motor dos veces", async () => {
    backend.modelPresent = true;
    backend.startState = "starting";
    await mountApp();
    go("Modelos");
    fireEvent.click(screen.getByRole("tab", { name: "Catálogo" }));
    const headings = await screen.findAllByRole("heading", { name: "Inkling 2 Mini" });
    const card = headings
      .map((h) => h.closest(".law-model") as HTMLElement)
      .find((c) => /la más ligera/.test(c.textContent ?? ""))!;
    fireEvent.click(within(card).getByRole("button", { name: "Instalar y empezar" }));
    await waitFor(() => expect(backend.callsOf("strata_service_start")).toHaveLength(1));
    await reload();
    backend.supervisor = { ...backend.supervisor, state: "ready" };
    expect(await screen.findByRole("button", { name: /Modelo listo/ }, SLOW)).toBeTruthy();
    expect(backend.callsOf("strata_service_start")).toHaveLength(1);
  });

  it("recargar mientras se instala el motor sigue esa instalación; si no acabó, lo dice", async () => {
    backend.strataInstalled = false;
    backend.installing = true;
    backend.downloads.flow = {
      target: { variantId: SQ10, engineId: "strata", modelName: "Inkling 2 Mini", label: "Inkling 2 Mini SQ-10" },
      candidate: candidateOf(SQ10),
      paused: false,
    };
    await mountApp();
    go("Empezar");
    expect(await screen.findByRole("button", { name: "Detener" }, SLOW)).toBeTruthy();
    backend.installing = false;
    expect(await screen.findByText(/no llegó a terminar/, undefined, SLOW)).toBeTruthy();
    expect(backend.callsOf("engine_install")).toEqual([]);
  });
});

describe("descargas sin recorrido", () => {
  it("al terminar ofrece «Continuar con la configuración» en el menú y en Descargas", async () => {
    backend.beginDownload(80);
    await mountApp();
    await screen.findByRole("button", { name: /Descargando: 80 %/ }, SLOW);
    backend.finishDownload();
    const notice = await menu().findByRole("button", { name: /Continuar con la configuración/ }, SLOW);
    fireEvent.click(notice);
    expect(screen.getByRole("tab", { name: "Descargas" })).toBeTruthy();
    expect(screen.getByText("Inkling 2 Mini ya está descargado")).toBeTruthy();
    fireEvent.click(
      within(screen.getByRole("main")).getByRole("button", { name: "Continuar con la configuración" }),
    );
    expect(await screen.findByRole("button", { name: "Abrir chat" }, SLOW)).toBeTruthy();
    expect(backend.callsOf("strata_model_download")).toEqual([]);
  });

  it("en reposo no hay indicador ni sondeo, y Descargas está vacía", async () => {
    await mountApp();
    go("Modelos");
    fireEvent.click(screen.getByRole("tab", { name: "Descargas" }));
    expect(screen.getByText("No hay descargas en curso")).toBeTruthy();
    expect(menu().getAllByRole("button").map((b) => b.textContent)).toEqual([
      "Empezar",
      "Chat",
      "Programar",
      "Habilidades",
      "Modelos",
      "Motores",
      "Sistema",
      "Rendimiento",
      "Pruebas de velocidad",
      "Ajustes",
    ]);
    const before = backend.callsOf("model_downloads_status").length;
    await new Promise((resolve) => setTimeout(resolve, 1_300));
    expect(backend.callsOf("model_downloads_status")).toHaveLength(before);
  });

  it("detener el motor antes de estar listo no deja el recorrido «en marcha» para siempre", async () => {
    backend.modelPresent = true;
    backend.startState = "starting";
    backend.downloads.flow = {
      target: { variantId: SQ10, engineId: "strata", modelName: "Inkling 2 Mini", label: "Inkling 2 Mini SQ-10" },
      candidate: candidateOf(SQ10),
      paused: false,
    };
    await mountApp();
    await waitFor(() => expect(backend.callsOf("strata_service_start")).toHaveLength(1));
    backend.supervisor = { ...backend.supervisor, state: "stopped", active: false };
    go("Empezar");
    expect(await screen.findByText(/Se detuvo antes de estar listo/, undefined, SLOW)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Continuar" })).toBeTruthy();
  });
});

describe("fases", () => {
  const WORDS = {
    es: { list: /^Pasos de/, installing: /^Instalando… ·/, downloading: /^Descargando: 40 % ·/, configuring: /^Configurando… ·/, starting: /^Arrancando… ·/, ready: /^Modelo listo ·/ },
    en: { list: /steps$/, installing: /^Installing… ·/, downloading: /^Downloading: 40% ·/, configuring: /^Setting up… ·/, starting: /^Starting… ·/, ready: /^Model ready ·/ },
  };
  /** Estado de cada paso: motor, modelo, configuración y arranque. */
  const states = (list: RegExp) =>
    within(screen.getByRole("list", { name: list }))
      .getAllByRole("listitem")
      .map((li) => /is-(\w+)/.exec(li.className)![1]);

  it.each(["es", "en"] as const)("cada paso y el menú siguen lo que hace el backend (%s)", async (language) => {
    setPreferences(language);
    const w = WORDS[language];
    backend.startState = "starting";
    await mountApp();
    go(language === "es" ? "Modelos" : "Models");
    fireEvent.click(screen.getByRole("tab", { name: language === "es" ? "Catálogo" : "Catalog" }));
    const headings = await screen.findAllByRole("heading", { name: "Inkling 2 Mini" });
    const card = headings
      .map((h) => h.closest(".law-model") as HTMLElement)
      .find((c) => /la más ligera|the lightest/.test(c.textContent ?? ""))!;
    fireEvent.click(
      within(card).getByRole("button", { name: language === "es" ? "Instalar y empezar" : "Install and start" }),
    );
    await waitFor(() => expect(backend.callsOf("strata_model_download")).toHaveLength(1));

    const see = async (name: RegExp, steps: string[]) => {
      await menu().findByRole("button", { name }, SLOW);
      await waitFor(() => expect(states(w.list)).toEqual(steps), SLOW);
      const text = frontText(backend.downloads);
      expect(text).not.toMatch(T2_SIMPLE_JARGON);
      if (language === "en") expect(spanishBits(text)).toEqual([]);
    };
    backend.installer("installing");
    await see(w.installing, ["skipped", "running", "pending", "pending"]);
    backend.installer("downloading", 40);
    await see(w.downloading, ["skipped", "running", "pending", "pending"]);
    backend.installer("verifying", 10);
    await see(w.installing, ["skipped", "running", "pending", "pending"]);
    backend.installer("preparing");
    await see(w.configuring, ["skipped", "done", "running", "pending"]);
    backend.installer("configuring");
    await see(w.configuring, ["skipped", "done", "running", "pending"]);
    backend.finishDownload();
    await see(w.starting, ["skipped", "done", "done", "running"]);
    backend.supervisor = { ...backend.supervisor, state: "ready" };
    await see(w.ready, ["skipped", "done", "done", "done"]);
  }, 20_000);

  it.each(["es", "en"] as const)(
    "preparar el modelo enseña que trabaja, y el acelerador que baja es una descarga (%s)",
    async (language) => {
      setPreferences(language);
      const w = WORDS[language];
      backend.installer("preparing", null, 380_000_000);
      await mountApp();
      go(language === "es" ? "Motores" : "Engines");
      await screen.findByText(
        language === "es"
          ? "Preparando… · escribiendo en el disco a 380 MB/s"
          : "Preparing… · writing to the disk at 380 MB/s",
        undefined,
        SLOW,
      );
      expect(indicator(w.configuring)).toBeTruthy();
      backend.installer("draft", 40);
      await menu().findByRole("button", { name: w.downloading }, SLOW);
    },
  );

  it.each(["es", "en"] as const)(
    "si el modelo no cabe en la memoria libre, no se arranca y se explica (%s)",
    async (language) => {
      setPreferences(language);
      backend.startError = {
        code: "insufficientMemory",
        message: {
          code: "strataServe.error.insufficientMemory",
          params: { neededGb: 27.6, freeGb: 23.1 },
        },
        issues: [],
      };
      backend.downloads.flow = {
        target: { variantId: SQ10, engineId: "strata", modelName: "Inkling 2 Mini", label: "Inkling 2 Mini SQ-10" },
        candidate: candidateOf(SQ10),
        paused: false,
      };
      backend.modelPresent = true;
      await mountApp();
      go(language === "es" ? "Empezar" : "Get started");
      const message = await screen.findByText(
        language === "es" ? /necesita 27,6 GB.*ahora hay 23,1 GB/ : /needs 27\.6 GB.*there are 23\.1 GB now/,
        undefined,
        SLOW,
      );
      const text = message.textContent ?? "";
      expect(text).not.toMatch(T2_SIMPLE_JARGON);
      expect(text).toMatch(language === "es" ? /modelo más pequeño/ : /smaller model/);
      if (language === "en") expect(spanishBits(text)).toEqual([]);
      expect(states(WORDS[language].list)).toEqual(["skipped", "skipped", "done", "failed"]);
      expect(backend.supervisor.active).toBe(false);
      expect(screen.queryByRole("button", { name: /Abrir chat|Open chat/ })).toBeNull();
    },
  );

  it("tras recargar, el paso en curso es el del backend y acaba como hecho", async () => {
    await mountApp();
    await startFromCatalog();
    backend.installer("configuring");
    await reload();
    expect(await menu().findByRole("button", { name: /^Configurando…/ }, SLOW)).toBeTruthy();
    go("Empezar");
    await waitFor(() => expect(states(/^Pasos de/)).toEqual(["skipped", "done", "running", "pending"]), SLOW);
    backend.finishDownload();
    await screen.findByRole("button", { name: "Abrir chat" }, SLOW);
    expect(states(/^Pasos de/)).toEqual(["skipped", "done", "done", "done"]);
    expect(screen.queryByText(/no se descarga otra vez/)).toBeNull();
  });

  it("si falla al configurar, lo dice en ese paso, y «Reintentar» vuelve a pasar por el modelo", async () => {
    await mountApp();
    await startFromCatalog();
    backend.installer("configuring");
    backend.finishDownload("failed");
    const retry = await screen.findByRole("button", { name: "Reintentar" }, SLOW);
    expect(states(/^Pasos de/)).toEqual(["skipped", "done", "failed", "pending"]);
    fireEvent.click(retry);
    await waitFor(() => expect(backend.callsOf("strata_model_download")).toHaveLength(2));
    expect(states(/^Pasos de/)).toEqual(["skipped", "running", "pending", "pending"]);
    backend.finishDownload();
    expect(await screen.findByRole("button", { name: "Abrir chat" }, SLOW)).toBeTruthy();
  });

  it("una lectura atrasada de la descarga no tapa que ya se está arrancando", async () => {
    backend.startState = "starting";
    await mountApp();
    await startFromCatalog();
    backend.installer("downloading", 100);
    await menu().findByRole("button", { name: /^Descargando: 100 %/ }, SLOW);
    backend.staleStatus = true;
    backend.finishDownload();
    expect(await menu().findByRole("button", { name: /^Arrancando…/ }, SLOW)).toBeTruthy();
    await new Promise((resolve) => setTimeout(resolve, 1_300));
    expect(indicator(/^Arrancando…/)).toBeTruthy();
    expect(indicator(/^Descargando/)).toBeNull();
  });

  it("un segundo recorrido no hereda nada del anterior: no está «listo» antes de tiempo", async () => {
    await mountApp();
    await startFromCatalog();
    backend.finishDownload();
    await screen.findByRole("button", { name: "Abrir chat" }, SLOW);
    // El motor del primero sigue en marcha y el modelo ya no está.
    backend.modelPresent = false;
    fireEvent.click(screen.getByRole("tab", { name: "Catálogo" }));
    const headings = await screen.findAllByRole("heading", { name: "Inkling 2 Mini" });
    const card = headings
      .map((h) => h.closest(".law-model") as HTMLElement)
      .find((c) => /la más ligera/.test(c.textContent ?? ""))!;
    fireEvent.click(within(card).getByRole("button", { name: "Instalar y empezar" }));
    await waitFor(() => expect(backend.callsOf("strata_model_download")).toHaveLength(2));
    backend.installer("downloading", 20);
    await menu().findByRole("button", { name: /^Descargando: 20 %/ }, SLOW);
    expect(states(/^Pasos de/)).toEqual(["skipped", "running", "pending", "pending"]);
    expect(screen.queryByRole("button", { name: "Abrir chat" })).toBeNull();
  });

  it("mientras se instala el motor, el menú dice «Instalando»", async () => {
    backend.strataInstalled = false;
    backend.installing = true;
    backend.downloads.flow = {
      target: { variantId: SQ10, engineId: "strata", modelName: "Inkling 2 Mini", label: "Inkling 2 Mini SQ-10" },
      candidate: candidateOf(SQ10),
      paused: false,
    };
    await mountApp();
    expect(await menu().findByRole("button", { name: /^Instalando…/ }, SLOW)).toBeTruthy();
    go("Empezar");
    await waitFor(() => expect(states(/^Pasos de/)).toEqual(["running", "pending", "pending", "pending"]), SLOW);
  });

  it("sin recorrido, el aviso y el menú también cambian de fase", async () => {
    backend.installer("downloading", 30);
    await mountApp();
    go("Motores");
    await screen.findByText("Descargando Inkling 2 Mini", undefined, SLOW);
    backend.installer("verifying", 5);
    await screen.findByText("Instalando Inkling 2 Mini", undefined, SLOW);
    backend.installer("configuring");
    await screen.findByText("Configurando Inkling 2 Mini", undefined, SLOW);
    expect(screen.getByText("Guardando la configuración…")).toBeTruthy();
    expect(indicator(/^Configurando…/)).toBeTruthy();
  });

  it("el paso de descarga desglosa el tamaño y coincide con su progreso", async () => {
    await mountApp();
    await startFromCatalog();
    expect(
      screen.getByText(/Descargar Inkling 2 Mini \(modelo 10,5 GB \+ archivos adicionales 1,2 GB\)/),
    ).toBeTruthy();
  });
});

describe("idioma y jerga", () => {
  it.each(["es", "en"] as const)("Sencillo sin jerga y sin mezcla de idiomas (%s)", async (language) => {
    setPreferences(language);
    backend.beginDownload(25);
    await mountApp();
    const notice = await screen.findByRole("button", { name: /25 ?%/ }, SLOW);
    fireEvent.click(notice);
    const name = language === "es" ? "Cancelar la descarga" : "Cancel the download";
    expect(screen.getByRole("button", { name })).toBeTruthy();
    const labels = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? "").join(" ");
    const text = `${frontText(backend.downloads)} ${labels}`;
    expect(text).not.toMatch(T2_SIMPLE_JARGON);
    if (language === "en") expect(spanishBits(text)).toEqual([]);
    backend.finishDownload("failed");
    const failed = language === "es" ? /no terminó$/ : /did not finish$/;
    expect(await screen.findByText(failed, { selector: "h3, h2" }, SLOW)).toBeTruthy();
    if (language === "en") expect(spanishBits(frontText(backend.downloads))).toEqual([]);
  });
});
