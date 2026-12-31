/**
 * Pruebas de «Empezar» (T2, fase 4). Ningún motor se instala, descarga ni
 * arranca de verdad: el puente IPC está guionizado y la recomendación es la
 * que serializa Rust (golden `model_recommend_report`).
 *
 * Se comprueba: las últimas respuestas vienen marcadas; Sencillo sin jerga; «Instalar y
 * empezar» recorre los pasos sin repetir lo hecho y termina en «Abrir
 * chat»; si la comprobación final dice que no cabe, se para y lo explica.
 *
 * T6 (fase 2): una tarjeta grande con cuatro cifras, las alternativas siempre
 * a la vista y «Ver todas las opciones». La lista completa con reglas, puestos
 * y modelos excluidos se comprueba donde está ahora: `catalog.test.tsx`.
 *
 * Validación de la fase 4: bienvenida separada del cuestionario y «Atrás»
 * en cada paso; velocidad medida en llano (Sencillo) y con cifra, número
 * de respuestas y fecha (Avanzado); dónde está un archivo ya descargado.
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));

import compatibilityGolden from "../../../lib/__tests__/fixtures/engine_compatibility.golden.json";
import engineCatalogGolden from "../../../lib/__tests__/fixtures/engine_catalog_get.golden.json";
import catalogGolden from "../../../lib/__tests__/fixtures/model_catalog.golden.json";
import reportGolden from "../../../lib/__tests__/fixtures/model_recommend_report.golden.json";
import reportVariedGolden from "../../../lib/__tests__/fixtures/model_recommend_report_varied.golden.json";
import roomGolden from "../../../lib/__tests__/fixtures/room.golden.json";
import strataCatalogGolden from "../../../lib/__tests__/fixtures/strata_model_catalog.golden.json";
import strataScanGolden from "../../../lib/__tests__/fixtures/strata_models_scan.golden.json";
import suggestGolden from "../../../lib/__tests__/fixtures/guided_setup_suggest.golden.json";
import dependenciesGolden from "../../../lib/__tests__/fixtures/engine_installation_dependencies.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { PreferencesProvider } from "../../../lib/preferences";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { DownloadsProvider, useDownloads } from "../../downloads/DownloadsProvider";
import type { SupervisorStatusDto } from "../../../lib/supervisor";
import type { RecommendationDto } from "../../../lib/recommender";
import type { ModelCatalogDto } from "../../../lib/modelInventory";
import { START_ANSWERS_STORAGE_KEY } from "../../../lib/recommender";
import { notesOf, topReasons } from "../figures";
import type { ProjectLinks } from "../../settings/projectLinks";
import { StartPage } from "../StartPage";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { CHAT_JARGON_EN } from "../../workspace/plainText";
import { citations, frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { EN, ES } from "../../../i18n";
import { uiText } from "../../../lib/uiText";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

const EXE = (suggestGolden as { installation: { exePath: string } }).installation.exePath;
const MODEL = "C:\\ficticio\\models\\basalt\\Qwen4-35B-A3B-NVFP4\\Qwen4-35B-A3B-NVFP4.basalt";

let currentStatus: SupervisorStatusDto;
let recommendation: RecommendationDto;
let suggestion: Record<string, unknown>;
let recommendArgs: unknown[];
let confirmed: unknown[];

function stopped(): SupervisorStatusDto {
  return supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });
}

/** La recomendación del golden con el modelo YA descargado y el motor ya
 *  instalado (sin descargas en la prueba). */
function presentRecommendation(): RecommendationDto {
  const base = structuredClone(reportGolden) as unknown as RecommendationDto;
  base.recommended = {
    ...base.recommended!,
    present: true,
    presentPath: MODEL,
    engineInstalled: true,
  };
  return base;
}

function script(): void {
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "supervisor_status":
        return currentStatus;
      case "system_facts_get":
        throw { code: "probeFailed", message: "sin sondeo en la prueba" };
      case "model_recommend":
        recommendArgs.push(args?.answers);
        return recommendation;
      case "engine_installations_scan":
        return {
          installations: [
            {
              id: "inst-app",
              engineId: "basalt",
              exePath: EXE,
              version: "0.7.2",
              versionBasis: "known",
              platform: "windows",
              verification: "exeExists",
              compatibility: "unknown",
              source: "appInstallation",
            },
          ],
          warnings: [],
          scannedAtMs: 1_700_000_000_000,
          truncated: false,
        };
      case "engine_installation_dependencies":
        return dependenciesGolden;
      case "guided_setup_suggest":
        return suggestion;
      case "profiles_list":
        return [];
      case "guided_setup_confirm":
        confirmed.push(args?.profile);
        return {
          schemaVersion: 1,
          createdAtMs: 1,
          updatedAtMs: 1,
          profile: { ...(args?.profile as object), id: "perfil-t2" },
        };
      case "supervisor_start":
        currentStatus = supervisorStatus({
          state: "ready",
          active: true,
          profileId: "perfil-t2",
          pid: 42,
        });
        return currentStatus;
      default:
        throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
  });
}

/** La pestaña de Modelos que se ha pedido (la lee Modelos al abrirse). */
function TabRequested() {
  return <output data-testid="tab-requested">{useDownloads().tabRequested}</output>;
}

/** Abre «Empezar» en la bienvenida. */
function renderStart(userMode: "simple" | "advanced" = "simple", links?: ProjectLinks) {
  if (userMode === "advanced") {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ theme: "dark", userMode: "advanced", sidebarCollapsed: false }),
    );
  }
  const navigate = vi.fn();
  render(
    <StrictMode>
      <PreferencesProvider>
        <SupervisorStatusProvider>
          <DownloadsProvider>
            <StartPage navigate={navigate} links={links} />
            <TabRequested />
          </DownloadsProvider>
        </SupervisorStatusProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  return navigate;
}

/** Abre «Empezar» y pasa de la bienvenida al cuestionario. */
function mount(userMode: "simple" | "advanced" = "simple") {
  const navigate = renderStart(userMode);
  fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
  return navigate;
}

/** La recomendación del golden con velocidad medida y archivo fuera de la
 *  carpeta de la app (forma que serializa Rust). */
function measuredRecommendation(): RecommendationDto {
  const base = presentRecommendation();
  base.recommended = {
    ...base.recommended!,
    presentPath: "D:\\mis-modelos\\Qwen4-35B-A3B-NVFP4.basalt",
    // T3b 4b-1: forma nueva del contrato (código + datos).
    presentNote: {
      code: "recommender.presentNote.pinned",
      params: { path: "D:\\mis-modelos\\Qwen4-35B-A3B-NVFP4.basalt", commit: "0000000" },
    },
    measured: {
      variantId: base.recommended!.variantId,
      tokensPerSecond: 147,
      answers: 5,
      minAnswers: 3,
      counts: true,
      firstAtMs: Date.UTC(2026, 11, 10, 12),
      lastAtMs: Date.UTC(2026, 11, 12, 12),
    },
    reasons: [
      { code: "recommender.speed.measured", params: { tokensPerSecond: 147, answers: 5 } },
      ...base.recommended!.reasons.slice(1),
    ],
  };
  // Rust serializa la misma variante en `recommended` y en `ranking`.
  base.ranking = base.ranking.map((candidate) =>
    candidate.variantId === base.recommended!.variantId ? base.recommended! : candidate,
  );
  return base;
}

beforeEach(() => {
  localStorage.clear();
  invokeMock.mockReset();
  currentStatus = stopped();
  recommendation = structuredClone(reportGolden) as unknown as RecommendationDto;
  suggestion = structuredClone(suggestGolden) as Record<string, unknown>;
  recommendArgs = [];
  confirmed = [];
  script();
});

afterEach(() => cleanup());

describe("donar, al pie de la bienvenida", () => {
  it("sin dirección no se ve nada; con ella, un botón que la abre en el navegador", async () => {
    renderStart("simple", { repository: null, donations: null });
    expect(screen.queryByRole("button", { name: "Donar" })).toBeNull();
    expect(screen.queryByText(/donación/)).toBeNull();
    cleanup();
    renderStart("simple", { repository: null, donations: "https://example.com/apoyo" });
    expect(screen.getByText("Si ForJalAI te resulta útil, puedes ayudar con una donación.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Donar" }));
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("project_page_open", { page: "donations" }),
    );
    // Al empezar ya no está: no se cruza en el camino.
    fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
    expect(screen.queryByRole("button", { name: "Donar" })).toBeNull();
  });
});

describe("«Empezar» en Sencillo", () => {
  it("«Entender imágenes» se marca como las demás y se pide a Rust (T16)", async () => {
    mount();
    fireEvent.click(screen.getByLabelText("Entender imágenes"));
    fireEvent.click(screen.getByLabelText("Programar"));
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await waitFor(() => expect(recommendArgs).toHaveLength(1));
    expect(recommendArgs[0]).toEqual({ uses: ["coding", "images"], preference: "balanced" });
  });

  it("las últimas respuestas vienen marcadas y se envían tal cual", async () => {
    localStorage.setItem(
      START_ANSWERS_STORAGE_KEY,
      JSON.stringify({ uses: ["documents", "coding"], preference: "fast" }),
    );
    mount();
    expect((screen.getByLabelText("Programar") as HTMLInputElement).checked).toBe(true);
    expect((screen.getByLabelText("Leer documentos largos") as HTMLInputElement).checked).toBe(
      true,
    );
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await waitFor(() => expect(recommendArgs).toHaveLength(1));
    expect(recommendArgs[0]).toEqual({ uses: ["coding", "documents"], preference: "fast" });
  });

  it("«No sé» pide una recomendación para todo y la recuerda", async () => {
    mount();
    fireEvent.click(screen.getByLabelText("Programar"));
    fireEvent.click(screen.getByText("No sé, recomiéndame uno para todo"));
    await waitFor(() => expect(recommendArgs).toHaveLength(1));
    expect(recommendArgs[0]).toEqual({ uses: [], preference: "balanced" });
    expect(JSON.parse(localStorage.getItem(START_ANSWERS_STORAGE_KEY)!)).toEqual({
      uses: [],
      preference: "balanced",
    });
  });

  it("nunca más de tres porqués, en el orden del recomendador, y la nota del disco aparte", () => {
    const reason = (code: string) => ({ code, params: {} });
    const recommended = (reportGolden as unknown as RecommendationDto).recommended!;
    const candidate = {
      ...recommended,
      reasons: ["a", "recommender.reason.tableFromDisk", "b", "c", "d"].map(reason),
      cautions: [reason("aviso")],
    };
    expect(topReasons(candidate).map((r) => r.code)).toEqual(["a", "b", "c"]);
    expect(notesOf(candidate).map((r) => r.code)).toEqual([
      "recommender.reason.tableFromDisk",
      "aviso",
    ]);
  });

  it("muestra UNA recomendación con tres porqués y cuatro cifras, sin jerga, y las alternativas debajo", async () => {
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    // El caso del golden pasó de Gemma 4 12B a Qwen4 con la mejora para
    // usuarios nuevos (velocidad publicada por el autor); se comprueba lo
    // mismo que antes con los nombres nuevos y, además, la frase llana de la
    // velocidad publicada sin cifra.
    expect(await screen.findByRole("heading", { name: "Qwen4 35B A3B con Basalt" })).toBeTruthy();
    expect(screen.getByText("Lo mejor para ti")).toBeTruthy();
    // T6: tres porqués como mucho, los primeros del recomendador, y ninguno
    // repite una de las cuatro cifras (rapidez, descarga, texto).
    const main = within(document.querySelector(".law-start__card--main") as HTMLElement);
    expect(main.getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Según su autor, es de los más rápidos en tarjetas como la tuya.",
      "Su autor indica que sirve para programar.",
      "Basalt está hecho solo para el tipo de tarjeta gráfica que tienes.",
    ]);
    // Cómo usa el disco no es un porqué: se avisa aparte, sin perderlo.
    expect(main.getByText(/^Una parte del archivo \(una tabla de consulta\) se lee del disco/)).toBeTruthy();
    const figures = Array.from(document.querySelectorAll(".law-start__figure")).map((f) => [
      f.querySelector("dt")?.textContent,
      f.querySelector("dd")?.textContent,
    ]);
    expect(figures).toEqual([
      ["Rapidez", "la más altacabe entero en tus tarjetas gráficas; sin medir todavía"],
      ["Descarga", "34,4 GB"],
      ["Memoria que usará", "unos 27,5 GB de tus tarjetas gráficas (estimación)"],
      ["Cuánto texto recuerda", "unas 819 páginas"],
    ]);
    expect(screen.queryByText(/445/)).toBeNull();
    expect(document.querySelector("table")).toBeNull();
    // Las alternativas, sin pedirlas.
    expect(screen.getByRole("heading", { name: "Inkling 2 Mini con Basalt" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Qwen3.8 27B con Basalt" })).toBeTruthy();
    // Cada alternativa dice en qué se diferencia (frase del recomendador).
    expect(screen.getAllByText(/^Según su autor, más lento en tarjetas como la tuya\. Descarga más pequeña \(/)).toHaveLength(2);
    expect(document.body.textContent ?? "").not.toMatch(T2_SIMPLE_JARGON);
  });

  it("arriba, lo elegido y el equipo; «Cambiar» vuelve al cuestionario con lo marcado", async () => {
    localStorage.setItem(
      START_ANSWERS_STORAGE_KEY,
      JSON.stringify({ uses: ["coding", "documents"], preference: "balanced" }),
    );
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("Lo mejor para ti");
    expect(document.querySelector(".law-answers")?.textContent).toBe(
      "Programar, Leer documentos largos·Equilibrado·Cambiar",
    );
    fireEvent.click(screen.getByRole("button", { name: "Cambiar" }));
    expect((screen.getByLabelText("Programar") as HTMLInputElement).checked).toBe(true);
  });

  it("«Ver todas las opciones» abre Modelos por el Catálogo", async () => {
    const navigate = mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByRole("button", { name: "Ver todas las opciones" }));
    expect(navigate).toHaveBeenCalledWith("model-studio");
    expect(screen.getByTestId("tab-requested").textContent).toBe("catalog");
  });

  it("lo que no se sabe se dice: sin banda, sin tamaño, sin memoria y sin contexto", async () => {
    recommendation.recommended = {
      ...recommendation.recommended!,
      speedTier: null,
      downloadBytes: null,
      memoryPlain: null,
      contextTokens: null,
      contextPages: null,
    };
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("Lo mejor para ti");
    const values = Array.from(document.querySelectorAll(".law-start__figure dd")).map(
      (f) => f.textContent,
    );
    expect(values).toEqual(["sin medir todavía", "no disponible", "no disponible", "no disponible"]);
    // Sin la cifra de texto, el porqué de los documentos largos vuelve a contar.
    expect(screen.getByText(/Puede leer documentos largos/)).toBeTruthy();
  });

  it("«Empezar a conversar» no repite lo hecho y termina en «Abrir chat»", async () => {
    recommendation = presentRecommendation();
    const navigate = mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    await screen.findByText("Abrir chat");
    expect(screen.getByText("Basalt ya está instalado y listo.")).toBeTruthy();
    expect(screen.getByText("Ya estaba descargado: no se descarga otra vez.")).toBeTruthy();
    expect(screen.getByText("En marcha.")).toBeTruthy();
    // Nada se descargó ni se instaló: solo se creó la configuración.
    const commands = invokeMock.mock.calls.map((call) => call[0] as string);
    expect(commands).not.toContain("engine_install");
    expect(commands).not.toContain("basalt_model_download");
    expect(confirmed).toHaveLength(1);
    expect(document.body.textContent ?? "").not.toMatch(T2_SIMPLE_JARGON);
    fireEvent.click(screen.getByText("Abrir chat"));
    expect(navigate).toHaveBeenCalledWith("playground");
  });

  /** Sin el motor instalado: lo que se guardó de sus versiones y lo que contesta la fuente. */
  function withoutEngine(kept: object, asked: object) {
    const installed: unknown[] = [];
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      switch (command) {
        case "engine_installations_scan":
          return { installations: [], warnings: [], scannedAtMs: 1_700_000_000_000, truncated: false };
        case "engine_catalog_get":
          return { ...engineCatalogGolden[0], ...kept };
        case "engine_catalog_refresh":
          return { ...engineCatalogGolden[0], ...asked };
        case "engine_compatibility":
          return compatibilityGolden[0];
        case "engine_install":
          installed.push(args?.version);
          throw { code: "cancelled", message: { code: "common.data.literal", params: { text: "hasta aquí" } } };
        case "engine_install_status":
          return { inProgress: false, engineId: null, version: null, startedAtMs: null, progress: null };
        default:
          return answer(command, args);
      }
    });
    return installed;
  }
  const LIMITED = {
    error: {
      code: "rateLimited",
      message: { code: "catalog.error.limitedUntil", params: { untilMs: new Date(2026, 11, 30, 18, 35).getTime() } },
    },
  };

  it("sin saber qué versiones hay del motor, dice por qué y hasta cuándo", async () => {
    recommendation = presentRecommendation();
    const installed = withoutEngine({}, LIMITED);
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    expect(
      await screen.findByText(/^No se ha podido saber qué versión de Basalt instalar\. GitHub limita .*a partir de las 18:35\.$/),
    ).toBeTruthy();
    expect(installed).toEqual([]);
  });

  it("si la fuente no contesta pero se guardó lo de otro día, instala con eso", async () => {
    recommendation = presentRecommendation();
    const kept = { fetchedAtMs: 1_700_000_000_000, lastAttemptMs: 1_700_000_000_000, outdated: true };
    const installed = withoutEngine(kept, { ...kept, stale: true, ...LIMITED });
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    await waitFor(() => expect(installed).toEqual(["0.7.1"]));
    expect(invokeMock.mock.calls.filter(([command]) => command === "engine_catalog_refresh")).toHaveLength(1);
  });

  it("si la comprobación final dice que no cabe, se para, lo explica y no arranca", async () => {
    recommendation = presentRecommendation();
    suggestion = { ...suggestion, fit: { ...(suggestion.fit as object), fits: false } };
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    await screen.findByText(/no cabe en su memoria: no se pone en marcha/);
    expect(screen.getByText("Reintentar")).toBeTruthy();
    const commands = invokeMock.mock.calls.map((call) => call[0] as string);
    expect(commands).not.toContain("supervisor_start");
    expect(commands).not.toContain("guided_setup_confirm");
  });

  it("con otro motor en marcha no deja empezar y dice por qué", async () => {
    currentStatus = supervisorStatus({ state: "ready", active: true, profileId: "otro" });
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    const button = (await screen.findByText("Empezar a conversar")).closest("button")!;
    await waitFor(() => expect(button.disabled).toBe(true));
    for (const other of screen.getAllByRole("button", { name: "Empezar con esta" })) {
      expect((other as HTMLButtonElement).disabled).toBe(true);
    }
    expect(screen.getByText(/Ya hay un motor en marcha/)).toBeTruthy();
  });
});

describe("Recorrido con Strata, si va a ir muy despacio (decisión 199)", () => {
  const STRATA_EXE = "C:\\app\\engines\\strata\\0.2.47\\bin\\strata.cmd";
  const RUN_CONFIG = "C:\\app\\strata-gsq.json";
  let starts: unknown[];

  beforeEach(() => {
    starts = [];
    const row = (catalogGolden as unknown as ModelCatalogDto).rows.find(
      ({ candidate }) => candidate.variantId === "strata:inkling-2-mini/GSQ-RCO-IQ3_S",
    )!;
    recommendation.recommended = { ...row.candidate, engineInstalled: true };
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      switch (command) {
        case "engine_installations_scan": {
          const scan = (await base(command, args)) as { installations: object[] };
          return {
            ...scan,
            installations: [
              { ...scan.installations[0], id: "inst-strata", engineId: "strata", exePath: STRATA_EXE, version: "0.2.47" },
            ],
          };
        }
        case "engine_installation_dependencies":
          return {
            ...dependenciesGolden,
            reports: [{ ...dependenciesGolden.reports[0], exePath: STRATA_EXE, engineId: "strata", ready: true }],
          };
        case "strata_model_catalog":
          return strataCatalogGolden;
        case "strata_models_scan":
          return {
            ...strataScanGolden,
            runConfigs: [
              {
                ...strataScanGolden.runConfigs[0]!,
                tag: "inkling-2-mini-gsq-rco-iq3-s",
                modelName: "Inkling-2-Mini-GSQ-RCO-IQ3_S",
                path: RUN_CONFIG,
                // La tarjeta del plan: no hay que reescribirla.
                gpu: [1],
              },
            ],
          };
        case "strata_profiles_list":
          return [];
        case "strata_profiles_create":
          return {
            schemaVersion: 1,
            createdAtMs: 1,
            updatedAtMs: 1,
            profile: { ...(args?.profile as object), id: "strata_nuevo" },
          };
        case "strata_service_start":
          starts.push(args);
          if (args?.accepted === undefined) {
            throw { code: "slowStart", message: { code: "strataServe.slow.allOnDisk", params: {} }, issues: [] };
          }
          currentStatus = supervisorStatus({ state: "ready", active: true, profileId: "strata_nuevo", pid: 44 });
          return currentStatus;
        default:
          return base(command, args);
      }
    });
  });

  it("lo pregunta en su paso, sin darlo por fallado, y al aceptarlo sigue por ahí", async () => {
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    expect(await screen.findByText(/casi todo se leerá del disco mientras escribe/)).toBeTruthy();
    const steps = [...document.querySelectorAll(".law-start__step")].map((step) => step.className);
    expect(steps[steps.length - 1]).toContain("is-pending");
    expect(steps.join()).not.toContain("is-failed");
    expect(screen.queryByRole("button", { name: "Reintentar" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Arrancarlo igual" }));
    expect(await screen.findByText("Abrir chat")).toBeTruthy();
    expect(starts).toEqual([
      { profileId: "strata_nuevo" },
      { profileId: "strata_nuevo", accepted: "strataServe.slow.allOnDisk" },
    ]);
    const commands = invokeMock.mock.calls.map((call) => call[0] as string);
    expect(commands.filter((command) => command === "strata_profiles_create")).toHaveLength(1);
  });
});

describe("Recorrido con llama.cpp (T7)", () => {
  const LLAMA_EXE = "C:\\app\\engines\\llama-cpp\\1.2.0\\bin\\llama-server.exe";
  const GGUF = "C:\\app\\models\\gguf\\MiniCPM5-2B-Q4_K_M\\MiniCPM5-2B-Q4_K_M.gguf";
  let stored: Array<{ profile: Record<string, unknown> }>;
  let created: Array<Record<string, unknown>>;

  beforeEach(() => {
    stored = [];
    created = [];
    // La fila que serializa Rust para este GGUF, como recomendación.
    const row = (catalogGolden as unknown as ModelCatalogDto).rows.find(
      ({ candidate }) => candidate.variantId === "llama-cpp:MiniCPM5-2B-Q4_K_M",
    )!;
    recommendation.recommended = {
      ...row.candidate,
      present: true,
      presentPath: GGUF,
      engineInstalled: true,
    };
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      switch (command) {
        case "engine_installations_scan": {
          const scan = (await base(command, args)) as { installations: object[] };
          return {
            ...scan,
            installations: [
              { ...scan.installations[0], id: "inst-llama", engineId: "llama-cpp", exePath: LLAMA_EXE, version: "1.2.0" },
            ],
          };
        }
        case "engine_installation_dependencies":
          return {
            ...dependenciesGolden,
            reports: [
              { ...dependenciesGolden.reports[0], exePath: LLAMA_EXE, engineId: "llama-cpp", ready: true },
            ],
          };
        case "llama_profiles_list":
          return stored;
        case "llama_profiles_create": {
          const profile = args?.profile as Record<string, unknown>;
          created.push(profile);
          return { schemaVersion: 1, createdAtMs: 1, updatedAtMs: 1, profile: { ...profile, id: "llama_nuevo" } };
        }
        case "llama_service_start":
          currentStatus = supervisorStatus({
            state: "ready",
            active: true,
            profileId: String(args?.profileId ?? args?.id),
            pid: 43,
          });
          return currentStatus;
        default:
          return base(command, args);
      }
    });
  });

  const run = async () => {
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    await screen.findByText("Abrir chat");
  };
  const commands = () => invokeMock.mock.calls.map((call) => call[0] as string);

  it("guarda el contexto con el que se calculó que cabe y arranca con su comando", async () => {
    await run();
    expect(created).toEqual([
      {
        id: "",
        name: "llama.cpp 1.2.0 · MiniCPM5 2B Q4_K_M",
        exePath: LLAMA_EXE,
        modelPath: GGUF,
        port: 8080,
        tuning: { maxContext: recommendation.recommended!.contextTokens },
      },
    ]);
    expect(recommendation.recommended!.contextTokens).toBeGreaterThanOrEqual(8192);
    expect(commands()).toContain("llama_service_start");
    expect(commands()).not.toContain("supervisor_start");
    expect(commands()).not.toContain("guided_setup_suggest");
  });

  describe("si se le van a enseñar imágenes (T16)", () => {
    const EYES = "MiniCPM5-2B-Q4_K_M+vision";
    let asked: string[];
    let outcome: string;

    beforeEach(() => {
      asked = [];
      outcome = "downloaded";
      const base = invokeMock.getMockImplementation()!;
      invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
        if (command !== "basalt_model_download") return base(command, args);
        const packId = String(args?.packId);
        asked.push(packId);
        return {
          packId,
          file: `${packId}.gguf`,
          path: packId === EYES ? "C:\\app\\ojos.gguf" : GGUF,
          sizeBytes: 1,
          sha256: "",
          outcome,
          resumedFromBytes: 0,
          restartedFromZero: false,
          downloadedBytes: 1,
          networkMs: 1,
          averageBytesPerSec: 1,
          headerCheck: { kind: "verified" },
        };
      });
    });
    const needs = (visionPackId: string | null, present: boolean) => {
      const recommended = recommendation.recommended!;
      if (recommended.action.kind !== "ggufModel") throw new Error("no es de llama.cpp");
      recommendation.recommended = {
        ...recommended,
        present,
        presentPath: present ? GGUF : null,
        extraDownloadBytes: visionPackId === null ? null : 900_000_000,
        action: { ...recommended.action, visionPackId },
      };
    };

    it("baja el modelo y, después, lo que le hace ver; y arranca el modelo", async () => {
      needs(EYES, false);
      await run();
      expect(asked).toEqual(["MiniCPM5-2B-Q4_K_M", EYES]);
      expect(created[0]!.modelPath).toBe(GGUF);
      expect(screen.getByText("Descargado y comprobado.")).toBeTruthy();
    });

    it("con el modelo ya bajado, solo lo que le falta, y lo dice", async () => {
      needs(EYES, true);
      await run();
      expect(asked).toEqual([EYES]);
      expect(created[0]!.modelPath).toBe(GGUF);
      expect(screen.getByText("Descargar MiniCPM5 2B (para ver imágenes) (0,9 GB)")).toBeTruthy();
      expect(screen.getByText("Descargado y comprobado.")).toBeTruthy();
    });

    it("sin nada que bajar, ni lo pide ni dice que lo ha hecho", async () => {
      needs(null, true);
      await run();
      expect(asked).toEqual([]);
      expect(screen.getByText("Usar MiniCPM5 2B (ya está descargado)")).toBeTruthy();
    });

    it("si ya estaban las dos cosas, lo dice", async () => {
      needs(EYES, true);
      outcome = "alreadyPresent";
      await run();
      expect(screen.getByText("Ya estaba descargado: no se descarga otra vez.")).toBeTruthy();
    });
  });

  it("al acabar ofrece afinarlo, sin empezar nada; y lleva a Pruebas de velocidad (T12)", async () => {
    const navigate = mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    await screen.findByText("Abrir chat");
    expect(document.body.textContent).toContain(ES.t.start.tuneOffer);
    expect(commands()).not.toContain("tune_up_start");
    fireEvent.click(screen.getByRole("button", { name: ES.t.start.tuneOfferButton }));
    expect(navigate).toHaveBeenCalledWith("benchmark");
    expect(commands()).not.toContain("tune_up_start");
  });

  it("si no arranca por falta de memoria, ofrece hacer sitio (T12)", async () => {
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === "room_programs") return roomGolden.room;
      if (command !== "llama_service_start") return base(command, args);
      throw {
        code: "insufficientMemory",
        message: { code: "strataServe.error.insufficientMemory", params: { neededGb: 3, freeGb: 1.5 } },
        issues: [],
      };
    });
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    fireEvent.click(await screen.findByRole("button", { name: "Hacer sitio" }));
    expect(await screen.findByText(/Faltan 1,5 GB de memoria libre/)).toBeTruthy();
    expect(screen.queryByText(ES.t.start.tuneOffer)).toBeNull();
  });

  it("si falta el runtime de Visual C++, dice qué instalar y no intenta preparar", async () => {
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) =>
      command === "engine_installation_dependencies"
        ? {
            ...dependenciesGolden,
            reports: [
              {
                ...dependenciesGolden.reports[0],
                exePath: LLAMA_EXE,
                engineId: "llama-cpp",
                ready: false,
                pendingCount: 1,
                checks: [
                  {
                    ...dependenciesGolden.reports[0]!.checks[0],
                    status: "missing",
                    guidance: { code: "dependency.guidance.visualCpp", params: {} },
                  },
                ],
              },
            ],
          }
        : base(command, args),
    );
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    expect(await screen.findByText(/Vuelve a instalar ForJalAI, que las trae, o instala «Microsoft Visual C\+\+ Redistributable»/)).toBeTruthy();
    expect(commands()).not.toContain("engine_prepare");
    expect(commands()).not.toContain("llama_service_start");
  });

  it("con un perfil igual ya guardado, usa ese", async () => {
    stored = [
      {
        schemaVersion: 1,
        createdAtMs: 1,
        updatedAtMs: 1,
        profile: {
          id: "llama_mio",
          name: "El mío",
          exePath: LLAMA_EXE,
          modelPath: GGUF,
          port: 8080,
          tuning: { maxContext: recommendation.recommended!.contextTokens },
        },
      } as { profile: Record<string, unknown> },
    ];
    await run();
    expect(created).toEqual([]);
    expect(JSON.stringify(invokeMock.mock.calls.find(([name]) => name === "llama_service_start"))).toContain(
      "llama_mio",
    );
  });
});

describe("«Atrás» en cada paso", () => {
  it("la bienvenida muestra el equipo y «Empezar» lleva al cuestionario", () => {
    renderStart();
    expect(screen.getByText("Tu equipo")).toBeTruthy();
    expect(screen.queryByText("¿Para qué lo vas a usar?")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
    expect(screen.getByText("¿Para qué lo vas a usar?")).toBeTruthy();
    expect(screen.queryByText("Tu equipo")).toBeNull();
  });

  it("del cuestionario vuelve a la bienvenida sin perder lo marcado", () => {
    mount();
    fireEvent.click(screen.getByLabelText("Programar"));
    fireEvent.click(screen.getByRole("button", { name: "Atrás" }));
    expect(screen.getByText("Tu equipo")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
    expect((screen.getByLabelText("Programar") as HTMLInputElement).checked).toBe(true);
  });

  it("de la recomendación vuelve al cuestionario con «Cambiar»", async () => {
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("Lo mejor para ti");
    fireEvent.click(screen.getByRole("button", { name: "Cambiar" }));
    expect(screen.getByText("¿Para qué lo vas a usar?")).toBeTruthy();
    expect(screen.queryByText("Lo mejor para ti")).toBeNull();
  });

  it("sin recomendación posible también hay «Atrás»", async () => {
    recommendation = {
      ...recommendation,
      recommended: null,
      alternatives: [],
      // T3b 4b-1: forma nueva del contrato (código + datos).
      noneReason: { code: "recommender.none.nothingFits", params: {} },
    };
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("No hay una opción que podamos recomendarte");
    // T6: también desde aquí se llega al Catálogo, con el motivo de cada uno.
    expect(screen.getByRole("button", { name: "Ver todas las opciones" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Atrás" }));
    expect(screen.getByText("¿Para qué lo vas a usar?")).toBeTruthy();
  });

  it("de «Instalar y empezar» detenido o fallido vuelve a la recomendación", async () => {
    recommendation = presentRecommendation();
    suggestion = { ...suggestion, fit: { ...(suggestion.fit as object), fits: false } };
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    fireEvent.click(await screen.findByText("Empezar a conversar"));
    await screen.findByText(/no cabe en su memoria/);
    fireEvent.click(screen.getByRole("button", { name: "Atrás" }));
    expect(await screen.findByText("Lo mejor para ti")).toBeTruthy();
  });
});

describe("Velocidad medida y archivo ya descargado", () => {
  it("Sencillo: la velocidad medida en llano, sin cifras técnicas ni ruta", async () => {
    recommendation = measuredRecommendation();
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    // T6: es la cifra «Rapidez» (antes, el primer porqué).
    const speed = await screen.findByText("unos 147 tokens por segundo");
    expect(speed.textContent).toMatch(/medido en tu equipo, en 5 respuestas$/);
    expect(screen.queryByText(/En tu equipo ha respondido/)).toBeNull();
    expect(screen.queryByText(/tok\/s medidos/)).toBeNull();
    expect(screen.queryByText(/mis-modelos/)).toBeNull();
    expect(document.body.textContent ?? "").not.toMatch(T2_SIMPLE_JARGON);
  });

  it("Avanzado: cifra, número de respuestas, fechas y dónde está el archivo", async () => {
    recommendation = measuredRecommendation();
    mount("advanced");
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("Lo mejor para ti");
    // La tabla está en el Catálogo (T6): su mitad se comprueba allí.
    const line = screen.getByText(/147 tok\/s medidos \(mediana de 5 respuestas, del /);
    expect(line.textContent).toMatch(/2026/);
    expect(screen.getByText(/Archivo en D:\\mis-modelos/)).toBeTruthy();
  });
});

describe("Velocidad medida por debajo del mínimo", () => {
  /** Caso real de este equipo: 1 respuesta medida, no llega a 3. */
  function belowMinimum(): RecommendationDto {
    const base = structuredClone(reportGolden) as unknown as RecommendationDto;
    const first = base.ranking[0];
    const withMeasure = {
      ...first,
      measured: {
        variantId: first.variantId,
        tokensPerSecond: 82.8,
        answers: 1,
        minAnswers: 3,
        counts: false,
        firstAtMs: Date.UTC(2026, 11, 12, 12),
        lastAtMs: Date.UTC(2026, 11, 12, 12),
      },
    };
    base.ranking = [withMeasure, ...base.ranking.slice(1)];
    if (base.recommended?.variantId === first.variantId) base.recommended = withMeasure;
    return base;
  }

  // Sustituye a «… junto a la regla relativa»: con la prioridad nueva
  // (medido > publicado > regla relativa), la fila medida del golden (Qwen4)
  // se ordena por la cifra publicada, que es lo que ahora debe verse a su lado.
  it("Avanzado lo enseña con «no cuenta» junto a la cifra publicada que ordena", async () => {
    recommendation = belowMinimum();
    mount("advanced");
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("Lo mejor para ti");
    expect(
      screen.getByText(/82,8 tok\/s medidos \(1 respuesta, .*no cuenta: hacen falta 3\)/),
    ).toBeTruthy();
    expect(screen.getByText(/445 tok\/s publicados por su autor/)).toBeTruthy();
    // La cifra «Rapidez» no usa una medida que no cuenta.
    expect(document.querySelector(".law-start__figure dd")?.textContent).toMatch(/sin medir todavía/);
  });

  it("Sencillo no lo menciona", async () => {
    recommendation = belowMinimum();
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("Lo mejor para ti");
    expect(screen.queryByText(/no cuenta/)).toBeNull();
    expect(screen.queryByText(/tokens por segundo/)).toBeNull();
  });
});

describe("«Empezar» en Avanzado", () => {
  // La lista completa, las reglas, los puestos y los modelos excluidos se
  // comprueban en el Catálogo (`catalog.test.tsx`), adonde se han movido (T6).
  it("muestra la variante exacta, la cifra publicada con su fuente y el contexto, sin la tabla", async () => {
    mount("advanced");
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    // Mismo cambio de caso del golden (Gemma 4 12B → Qwen4).
    await screen.findByRole("heading", { name: "Qwen4 35B A3B NVFP4 con Basalt" });
    expect(screen.getByText(/445 tok\/s publicados por su autor/).textContent).toMatch(
      /qwen4-35b-a3b\.md §Speed/,
    );
    expect(screen.getByText("524.288 tokens de contexto")).toBeTruthy();
    expect(screen.getAllByText(/huggingface\.co/).length).toBeGreaterThan(0);
    expect(document.querySelector("table")).toBeNull();
    expect(screen.queryByText("Reglas del recomendador")).toBeNull();
  });
});

describe("Alternativa ya descargada", () => {
  it("Sencillo la muestra con su frase llana, sin jerga, y se puede elegir", async () => {
    const base = structuredClone(reportGolden) as unknown as RecommendationDto;
    // Forma que serializa Rust cuando la recomendada exige descargar y hay
    // otra versión ya descargada (caso 2×96 GB con Qwen4 NVFP4).
    base.alternatives = [
      base.alternatives[0]!,
      {
        ...base.alternatives[1]!,
        present: true,
        presentPath: MODEL,
        rank: null,
        // T3b 4b-1: partes con código; la frase unida la redacta el front.
        difference: [
          { code: "recommender.difference.alreadyDownloaded", params: {} },
          { code: "recommender.difference.lessQuality", params: {} },
        ],
      },
    ];
    recommendation = base;
    mount();
    fireEvent.click(screen.getByText("Ver mi recomendación"));
    await screen.findByText("Lo mejor para ti");
    expect(
      screen.getByText("Ya lo tienes descargado: puedes empezar ahora; algo menos de calidad según su documentación."),
    ).toBeTruthy();
    expect(screen.getAllByText("Empezar con esta")).toHaveLength(2);
    expect(document.body.textContent ?? "").not.toMatch(T2_SIMPLE_JARGON);
  });
});


/* ── T3b (4a-2): «Empezar» en inglés ── */

function renderStartEn(userMode: "simple" | "advanced" = "simple") {
  localStorage.setItem(
    "law.preferences.v1",
    JSON.stringify({ theme: "dark", userMode, sidebarCollapsed: false, language: "en" }),
  );
  const navigate = vi.fn();
  render(
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <SupervisorStatusProvider>
            <DownloadsProvider>
              <StartPage navigate={navigate} />
            </DownloadsProvider>
          </SupervisorStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
  return navigate;
}

describe("«Empezar» en inglés", () => {
  it("bienvenida, cuestionario y recomendación en inglés, sin español del front ni jerga", async () => {
    renderStartEn();
    expect(screen.getByText("Your computer")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    expect(screen.getByText("What will you use it for?")).toBeTruthy();
    expect(screen.getByLabelText("Write code")).toBeTruthy();
    fireEvent.click(screen.getByText("See my recommendation"));
    await screen.findByRole("heading", { name: "Qwen4 35B A3B with Basalt" });
    expect(screen.getByText("The best for you")).toBeTruthy();
    expect(screen.getByRole("button", { name: "See all the options" })).toBeTruthy();
    const text = frontText(recommendation);
    expect(spanishBits(text)).toEqual([]);
    expect(CHAT_JARGON_EN.exec(text)).toBeNull();
  });

  it("«Install and start» termina en «Open chat» con los pasos en inglés", async () => {
    recommendation = presentRecommendation();
    const navigate = renderStartEn();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByText("See my recommendation"));
    fireEvent.click(await screen.findByText("Start chatting"));
    await screen.findByText("Open chat");
    expect(screen.getByText("Basalt is already installed and ready.")).toBeTruthy();
    expect(screen.getByText("It was already downloaded: it is not downloaded again.")).toBeTruthy();
    expect(screen.getByText("Running.")).toBeTruthy();
    const text = frontText(recommendation, suggestion);
    expect(spanishBits(text)).toEqual([]);
    expect(CHAT_JARGON_EN.exec(text)).toBeNull();
    fireEvent.click(screen.getByText("Open chat"));
    expect(navigate).toHaveBeenCalledWith("playground");
  });

  it("Avanzado: cifras con el formato inglés y sin español del front", async () => {
    recommendation = measuredRecommendation();
    renderStartEn("advanced");
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByText("See my recommendation"));
    await screen.findByText("The best for you");
    // Cifras con punto decimal y miles ingleses (los formatea el front).
    expect(screen.getAllByText(/19\.6 GB/).length).toBeGreaterThan(0);
    expect(screen.queryByText(/19,6 GB/)).toBeNull();
    expect(screen.getByText("524,288 context tokens")).toBeTruthy();
    expect(spanishBits(frontText(recommendation))).toEqual([]);
  });

  it("4b-2: si el modelo no cabe, el detalle técnico también va en inglés", async () => {
    recommendation = presentRecommendation();
    suggestion = { ...suggestion, fit: { ...(suggestion.fit as object), fits: false } };
    renderStartEn("advanced");
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByText("See my recommendation"));
    fireEvent.click(await screen.findByText("Start chatting"));
    expect((await screen.findAllByText(/This is an estimate: the weights are taken as roughly/)).length).toBeGreaterThan(0);
    expect(document.body.textContent).not.toContain("Estimación declarada");
  });

  // Criterios, reglas y modelos no ofrecidos: en el Catálogo desde T6
  // (`catalog.test.tsx`, «en inglés: criterios, reglas…»).
  it("4b-1: los porqués, las diferencias y la cifra publicada, en inglés", async () => {
    renderStartEn("advanced");
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByText("See my recommendation"));
    await screen.findByText("The best for you");
    // Sencillo: porqués que antes redactaba Rust, con cifras en inglés.
    expect(screen.getByText("34.4 GB")).toBeTruthy();
    expect(screen.getByText("about 27.5 GB of your graphics cards (estimate)")).toBeTruthy();
    expect(
      screen.getByText("According to its author, it is among the fastest on cards like yours."),
    ).toBeTruthy();
    expect(
      screen.getAllByText(/^According to its author, slower on cards like yours\. Smaller download \(\d+\.\d GB against 34\.4 GB\)\.$/),
    ).toHaveLength(2);
    // Ningún código sin redactar y ninguna frase española del recomendador:
    // solo se descuentan los DATOS (nombres, rutas, fuentes, estimaciones),
    // no los textos con código.
    const body = document.body.textContent ?? "";
    expect(body).not.toMatch(/recommender\.[a-z]/);
    expect(body).not.toContain("Hay que descargar");
    expect(body).not.toContain("Según su autor");
    // 4b-1 (revisión): la prueba y el equipo de la cifra publicada también
    // se traducen; solo la fuente queda literal (es una cita).
    expect(body).toContain(
      "445 tok/s published by its author (conversation, DFlash 2 (the default on one card); an RTX 5090 at 400 W (Blackwell, compute capability 12.0), the whole model on the card)",
    );
    for (const spanish of [
      "todo el modelo en la tarjeta",
      "capacidad de cómputo 12.0)",
      "borrador MTP por defecto",
      "DFlash 2 (el valor por defecto",
      "borrador activo",
      "con borrador",
      "primera petición de chat",
    ]) {
      expect(body).not.toContain(spanish);
    }
    expect(spanishBits(frontText(recommendation))).toEqual([]);
  });
});


/* ════════ Regresión T3b (app real): de Rust a la pantalla, en inglés ════════ */

/**
 * La recomendación de «Empezar» con la salida REAL de Rust que trae todos
 * los campos opcionales (golden `model_recommend_report_varied`: archivo ya
 * descargado fuera de la app con su nota, velocidad medida, cifra publicada
 * que no aplica, exclusiones y el informe sin recomendación posible), en
 * inglés y en Avanzado; y la alerta de una respuesta con forma inesperada,
 * también en inglés.
 */
describe("«Empezar» de extremo a extremo con la salida real de Rust (regresión T3b)", () => {
  const [varied, none] = reportVariedGolden as unknown as [RecommendationDto, RecommendationDto];

  it("informe con todos los campos: Avanzado en inglés, sin alerta ni español del front", async () => {
    recommendation = structuredClone(varied);
    renderStartEn("advanced");
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByText("See my recommendation"));
    await screen.findByText("The best for you");
    const body = document.body.textContent ?? "";
    expect(body).not.toMatch(/unexpected shape|forma inesperada|could not be prepared/);
    expect(spanishBits(frontText(recommendation, citations(recommendation)))).toEqual([]);
  });

  it("informe sin recomendación posible: el motivo en inglés", async () => {
    recommendation = structuredClone(none);
    renderStartEn("advanced");
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByText("See my recommendation"));
    const reason = uiText(none.noneReason!, EN);
    await screen.findByText(reason, { exact: false });
    expect(document.body.textContent).not.toMatch(/unexpected shape|forma inesperada/);
    expect(spanishBits(frontText(recommendation, citations(recommendation)))).toEqual([]);
  });

  it("una recomendación con forma inesperada se declara en inglés (antes, en español)", async () => {
    recommendation = { ...structuredClone(varied), rules: "no es una lista" } as unknown as RecommendationDto;
    renderStartEn();
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    fireEvent.click(screen.getByText("See my recommendation"));
    await screen.findByText(
      /The backend returned a recommendation with an unexpected shape\./,
    );
    expect(document.body.textContent).not.toMatch(/forma inesperada/);
  });
});
