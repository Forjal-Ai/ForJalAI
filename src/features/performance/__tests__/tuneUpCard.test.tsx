/**
 * «Afinar para este equipo» (T12): solo empieza si se pide, se sigue y se cancela, cuenta lo que ha
 * salido y no guarda nada sin que se pulse.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import golden from "../../../lib/__tests__/fixtures/tune_up.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import type { LlamaProfileDto } from "../../../lib/llamaService";
import { PreferencesProvider } from "../../../lib/preferences";
import type { RunningTestDto, SpeedTestStatusDto } from "../../../lib/speedTest";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import type { TuneUpDto } from "../../../lib/tuneUp";
import { CHAT_JARGON, CHAT_JARGON_EN } from "../../workspace/plainText";
import { SpeedTestProvider } from "../SpeedTestProvider";
import { TuneUpCard } from "../TuneUpCard";

const [PROPOSED, , NOTHING] = golden.list as unknown as [TuneUpDto, TuneUpDto, TuneUpDto];
const TRYING = golden.status.trying.running as unknown as RunningTestDto;
const STARTING = golden.status.starting as unknown as SpeedTestStatusDto;
const SLOW = { timeout: 4_000 };
const STOPPED = supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });

const MINE: LlamaProfileDto = {
  id: PROPOSED.profile.id,
  name: PROPOSED.profile.name,
  exePath: "C:\\l\\llama-server.exe",
  modelPath: `D:\\m\\${PROPOSED.model.file}`,
  port: 8080,
  tuning: PROPOSED.before,
};
const OTHER: LlamaProfileDto = { ...MINE, id: "llama_otro", name: "Otra", modelPath: "D:\\m\\otro.gguf", tuning: undefined };

let profiles: LlamaProfileDto[];
let list: TuneUpDto[];
let status: SpeedTestStatusDto;
let supervisor: typeof STOPPED;
let rejection: unknown;

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  profiles = [MINE, OTHER];
  list = [];
  status = { running: null, last: null };
  supervisor = STOPPED;
  rejection = null;
  const decide = (id: string, decision: TuneUpDto["decision"]) => {
    if (rejection !== null) throw rejection;
    const done = list.find((it) => it.id === id)!;
    const tuning = decision === "kept" ? done.after! : done.before;
    profiles = profiles.map((it) => (it.id === done.profile.id ? { ...it, tuning } : it));
    list = list.map((it) => (it.id === id ? { ...it, decision } : it));
    return null;
  };
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: { id?: string; profileId?: string }) => {
    switch (command) {
      case "llama_profiles_list":
        return profiles.map((profile) => ({ schemaVersion: 1, createdAtMs: 1, updatedAtMs: 1, profile }));
      case "supervisor_status":
        return supervisor;
      case "supervisor_stop":
        return (supervisor = STOPPED);
      case "speed_test_status":
        return structuredClone(status);
      case "speed_test_cancel":
        status = { ...status, running: { ...status.running!, cancelling: true } };
        return structuredClone(status);
      case "tune_up_start":
        if (rejection !== null) throw rejection;
        return structuredClone((status = STARTING));
      case "tune_ups":
        return structuredClone(list);
      case "tune_up_keep":
        return decide(args!.id!, "kept");
      case "tune_up_undo":
        return decide(args!.id!, "undone");
      default:
        throw new Error(`comando inesperado: ${command}`);
    }
  });
});
afterEach(cleanup);

function mount(userMode: "simple" | "advanced", language: "es" | "en" = "es") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode, language }));
  return render(
    <PreferencesProvider>
      <I18nProvider>
        <SupervisorStatusProvider>
          <SpeedTestProvider>
            <TuneUpCard />
          </SpeedTestProvider>
        </SupervisorStatusProvider>
      </I18nProvider>
    </PreferencesProvider>,
  );
}
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const press = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));
const KEEP = `Guardarlo en «${MINE.name}»`;

describe("empezar", () => {
  it("no empieza solo: dice lo que tarda y espera", async () => {
    mount("simple");
    await screen.findByRole("button", { name: "Afinar" });
    expect(document.body.textContent).toContain("Tarda unos 5 minutos");
    expect(document.body.textContent).toContain("No cambia nada hasta que tú lo guardes");
    expect(calls("tune_up_start")).toHaveLength(0);
    fireEvent.change(screen.getByRole("combobox"), { target: { value: OTHER.id } });
    await press("Afinar");
    await waitFor(() => expect(calls("tune_up_start")).toEqual([{ profileId: OTHER.id }]));
    expect(await screen.findByText(/Midiendo cómo va ahora/)).toBeTruthy();
  });

  it("con un motor en marcha, el botón dice que lo va a parar", async () => {
    supervisor = supervisorStatus({ state: "ready", active: true, profileId: MINE.id });
    mount("simple");
    await press("Detener el motor y afinar");
    await waitFor(() => expect(calls("tune_up_start")).toHaveLength(1));
    expect(calls("supervisor_stop")).toHaveLength(1);
  });

  it("si Rust lo rechaza, dice por qué y se puede volver a intentar", async () => {
    rejection = { code: "alreadyRunning", message: { code: "speedTest.error.alreadyRunning", params: {} } };
    mount("simple");
    await press("Afinar");
    expect((await screen.findByRole("alert")).textContent).toBe("Ya hay una prueba de velocidad en marcha.");
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Afinar" }).disabled).toBe(false);
  });

  it("mientras hay una prueba de velocidad, espera", async () => {
    status = { running: { ...TRYING, tune: null }, last: null };
    mount("simple");
    expect(await screen.findByText(/Hay una prueba de velocidad en marcha/)).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
  });
});

describe("en marcha", () => {
  it("dice por dónde va; en Avanzado, qué ajuste prueba", async () => {
    status = { running: { ...TRYING, startedAtMs: Date.now() - 65_000 }, last: null };
    mount("simple");
    const line = (await screen.findByRole("status")).textContent;
    expect(line).toBe("Afinando «Mi modelo». Probando un ajuste… Intento 1 de 3 como mucho.");
    const progress = screen.getByRole<HTMLProgressElement>("progressbar");
    expect(progress.max).toBe(300_000);
    expect(progress.value).toBeGreaterThanOrEqual(65_000);
    cleanup();
    mount("advanced");
    expect((await screen.findByRole("status")).textContent).toContain("Probando texto que lee de una vez: 2048…");
  });

  it("cancelar lo pide una vez y dice que no ha cambiado nada", async () => {
    status = { running: TRYING, last: null };
    mount("simple");
    await press("Cancelar");
    expect(await screen.findByText(/Cancelando y parando el motor/)).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Cancelar" }).disabled).toBe(true);
    status = golden.status.cancelled as unknown as SpeedTestStatusDto;
    expect(await screen.findByText(/El motor está parado y no ha cambiado nada/, undefined, SLOW)).toBeTruthy();
    expect(calls("speed_test_cancel")).toHaveLength(1);
  });

  it("si falla, dice el motivo", async () => {
    status = golden.status.failed as unknown as SpeedTestStatusDto;
    mount("simple");
    expect((await screen.findByRole("alert")).textContent).toBe(
      "No se ha podido afinar «Mi modelo». Ha fallado algo dentro de ForJalAI. Vuelve a intentarlo.",
    );
  });
});

describe("lo que sale", () => {
  it("en Sencillo, una frase y un botón", async () => {
    list = [{ ...PROPOSED, gains: [...PROPOSED.gains, { measure: "rewrite", gainPercent: 210 }] }];
    mount("simple");
    expect(
      await screen.findByText(
        "Antes leía a 604 y escribía a 27. Ahora, a 702 y 27. Al reescribir un archivo, 3,1 veces más rápido.",
      ),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: KEEP })).toBeTruthy();
    expect(screen.queryByRole("table")).toBeNull();
    // Lo que no dio tiempo a probar, sin nombrarlo; y si se probó todo, nada.
    const left = /No ha dado tiempo a probarlo todo\. Si lo guardas y afinas otra vez/;
    expect(screen.getByText(left)).toBeTruthy();
    cleanup();
    list = [{ ...PROPOSED, skipped: [] }];
    mount("simple");
    await screen.findByRole("button", { name: KEEP });
    expect(screen.queryByText(left)).toBeNull();
  });

  it("si solo mejora al reescribir, no repite las mismas cifras", async () => {
    const same = { ...PROPOSED.figuresBefore, rewrite: PROPOSED.figuresAfter!.rewrite };
    list = [{ ...PROPOSED, figuresAfter: same, gains: [{ measure: "rewrite", gainPercent: 110 }] }];
    mount("simple");
    const sentence = "Lee a 604 y escribe a 27, como antes. Al reescribir un archivo, 2,1 veces más rápido.";
    expect(await screen.findByText(sentence)).toBeTruthy();
    cleanup();
    // Sin lo que lee (el motor ya lo tenía leído), lo mismo.
    const noRead = { ...PROPOSED.figuresBefore, read: null };
    list = [{ ...list[0]!, figuresBefore: noRead, figuresAfter: noRead }];
    mount("simple");
    expect(await screen.findByText(/^Escribe a 27, como antes\. Al reescribir/)).toBeTruthy();
  });

  it("en Avanzado, qué cambia, lo que no dio tiempo y todos los intentos", async () => {
    list = [PROPOSED];
    mount("advanced");
    const table = await screen.findByRole("table", { hidden: true });
    const rows = within(table).getAllByRole("row", { hidden: true }).map((row) => row.textContent);
    expect(rows).toHaveLength(5);
    expect(rows[1]).toMatch(/^Como estaba604/);
    expect(rows[2]).toContain("mejor: se queda");
    // Un intento dice lo que cambia, y no una cifra que no se puede poner al lado de las otras.
    expect(rows[2]).toContain("+16 %0 %0 %");
    expect(rows[3]).toMatch(/–––no arranca así$/);
    expect(rows[4]).toMatch(/^Lo elegido, medido entero702/);
    expect(document.body.textContent).toMatch(/No ha dado tiempo a probar: hilos[^.]*\. Si lo guardas y afinas otra vez/);
    expect(document.body.textContent).toContain("Cambia: texto que lee de una vez: 2048.");
  });

  it("no guarda nada hasta que se pulsa, y se puede deshacer", async () => {
    list = [PROPOSED];
    mount("simple");
    await screen.findByRole("button", { name: KEEP });
    expect(calls("tune_up_keep")).toHaveLength(0);
    await press(KEEP);
    expect(await screen.findByText(`Guardado en «${MINE.name}».`)).toBeTruthy();
    expect(screen.getByText(/No ha dado tiempo a probarlo todo\. Afina otra vez y seguirá/)).toBeTruthy();
    expect(calls("tune_up_keep")).toEqual([{ id: PROPOSED.id }]);
    expect(screen.queryByRole("button", { name: KEEP })).toBeNull();
    await press("Deshacer");
    expect(await screen.findByText(/Deshecho/)).toBeTruthy();
    expect(calls("tune_up_undo")).toEqual([{ id: PROPOSED.id }]);
    expect(screen.getByRole("button", { name: KEEP })).toBeTruthy();
  });

  it("si la configuración se ha editado, ni guarda ni deshace", async () => {
    const edited = { ...MINE, tuning: { maxContext: 4_096 } };
    for (const decision of ["pending", "kept"] as const) {
      profiles = [edited];
      list = [{ ...PROPOSED, decision }];
      mount("simple");
      await screen.findByText(/Antes leía/);
      expect(screen.queryByRole("button", { name: /Guardarlo|Deshacer/ })).toBeNull();
      cleanup();
    }
  });

  it("si no se puede guardar, lo dice y no lo da por hecho", async () => {
    list = [PROPOSED];
    rejection = { code: "profileChanged", message: { code: "tuneUp.error.profileChanged", params: { profile: "Mi modelo" } } };
    mount("simple");
    await press(KEEP);
    expect((await screen.findByRole("alert")).textContent).toContain("ha cambiado desde entonces");
    expect(screen.queryByText(/^Guardado/)).toBeNull();
  });

  it("sin nada que guardar, no promete seguir por donde iba", async () => {
    list = [{ ...NOTHING, skipped: ["cpuThreads"] }];
    mount("advanced");
    expect(await screen.findByText(/No ha dado tiempo a probar/)).toBeTruthy();
    expect(document.body.textContent).not.toContain("seguirá por ahí");
  });

  it("si no hay nada mejor, lo dice; y lo guardado antes sigue a la vista para deshacerlo", async () => {
    list = [NOTHING];
    mount("simple");
    expect(await screen.findByText(/ya va bien aquí: lee a 604 y escribe a 27, y ninguno/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Guardarlo|Deshacer/ })).toBeNull();
    cleanup();
    profiles = [{ ...MINE, tuning: PROPOSED.after! }];
    list = [NOTHING, { ...PROPOSED, decision: "kept" }];
    mount("simple");
    expect(await screen.findByRole("button", { name: "Deshacer" })).toBeTruthy();
  });

  it("lo que se midió con otro modelo no se enseña", async () => {
    profiles = [{ ...MINE, modelPath: "D:\\m\\otro.gguf" }];
    list = [PROPOSED];
    mount("simple");
    await screen.findByRole("button", { name: "Afinar" });
    expect(screen.queryByText(/Antes leía/)).toBeNull();
  });

  it("si se afinó en otro equipo, lo dice; si no se sabe, no", async () => {
    profiles = [{ ...MINE, tuning: PROPOSED.after! }];
    list = [{ ...PROPOSED, decision: "kept", here: false }];
    mount("simple");
    expect(await screen.findByText(/se afinó en otro equipo \(Procesador de prueba, Tarjeta de prueba 8 GB\)/)).toBeTruthy();
    cleanup();
    list = [{ ...PROPOSED, decision: "kept", here: null }];
    mount("simple");
    await screen.findByRole("button", { name: "Deshacer" });
    expect(screen.queryByText(/otro equipo/)).toBeNull();
  });

  it("si no se pudo guardar el resultado, se enseña igual y se dice", async () => {
    const last = { ...golden.status.completed.last, saved: false, message: { code: "speedTest.error.storeUnavailable", params: {} } };
    status = { running: null, last } as unknown as SpeedTestStatusDto;
    mount("simple");
    expect((await screen.findByRole("alert")).textContent).toContain("no se ha podido guardar el resultado");
    expect(await screen.findByText(/Antes leía a 604/)).toBeTruthy();
  });

  it("si la conversación se guarda con menos precisión, avisa antes de guardarlo", async () => {
    list = [{ ...PROPOSED, after: { ...PROPOSED.before, kv: "q8_0" } }];
    mount("simple");
    expect(await screen.findByText(/las respuestas pueden cambiar un poco/)).toBeTruthy();
  });
});

describe("textos", () => {
  const everything = async (userMode: "simple" | "advanced", language: "es" | "en") => {
    const seen: string[] = [];
    const see = async (ready: () => Promise<unknown>) => {
      mount(userMode, language);
      await ready();
      seen.push(document.body.textContent ?? "", frontText({ profiles, list, status }));
      cleanup();
    };
    list = [PROPOSED];
    await see(() => screen.findByRole("button", { name: /Mi modelo/ }));
    profiles = [{ ...MINE, tuning: PROPOSED.after! }];
    list = [NOTHING, { ...PROPOSED, decision: "kept", here: false }];
    await see(() => screen.findByRole("button", { name: /Deshacer|Undo/ }));
    status = { running: TRYING, last: null };
    await see(() => screen.findByRole("progressbar"));
    return seen;
  };

  it.each(["es", "en"] as const)("Sencillo sin jerga (%s)", async (language) => {
    for (const text of await everything("simple", language)) {
      for (const jargon of language === "es" ? [T2_SIMPLE_JARGON, CHAT_JARGON] : [CHAT_JARGON_EN]) {
        expect(jargon.exec(text.replace(/tokens?/gi, ""))).toBeNull();
      }
    }
  });

  it("en inglés no queda español, tampoco en Avanzado", async () => {
    for (const text of await everything("advanced", "en")) expect(spanishBits(text)).toEqual([]);
  });
});
