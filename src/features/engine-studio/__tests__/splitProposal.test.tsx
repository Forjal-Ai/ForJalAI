/**
 * «Proponer reparto» en el editor de llama.cpp (T7, fase 3b): qué enseña, qué
 * dice que no sabe, y que nada se guarda ni arranca sin pulsarlo. Las cifras
 * son la salida REAL de Rust (golden de `split_proposal/tests.rs`).
 */
import { useState } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import golden from "../../../lib/__tests__/fixtures/split_proposal.golden.json";
import speedGolden from "../../../lib/__tests__/fixtures/speed_test.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { KeptStateProvider } from "../../../lib/keptState";
import { PreferencesProvider } from "../../../lib/preferences";
import { isSplitProposal, type SplitProposalDto } from "../../../lib/splitProposal";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import type { Tuning } from "../../../lib/tuning";
import { SpeedTestProvider } from "../../performance/SpeedTestProvider";
import { SplitProposal } from "../SplitProposal";

const STOPPED = supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null });
const openSpeedTests = vi.fn();
let answer: () => unknown;

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  answer = () => golden.better;
  openSpeedTests.mockReset();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string) => {
    switch (command) {
      case "llama_split_propose":
        return answer();
      case "supervisor_status":
        return STOPPED;
      case "speed_test_status":
        return { running: null, last: null };
      case "speed_test_start":
        return { running: speedGolden.status.running.running, last: null };
      default:
        throw new Error(`sin guion: ${command}`);
    }
  });
});
afterEach(cleanup);

/** El formulario: guarda los ajustes que se ven, como el editor. */
function Form({ initial, savedId }: { initial: Tuning; savedId: string | null }) {
  const [tuning, setTuning] = useState(initial);
  return (
    <>
      <SplitProposal
        exePath="C:\l\llama-server.exe"
        modelPath="D:\m\gpt.gguf"
        tuning={tuning}
        savedId={tuning === initial ? savedId : null}
        onAccept={setTuning}
        onOpenSpeedTests={openSpeedTests}
      />
      <output>{JSON.stringify(tuning)}</output>
      <button type="button" onClick={() => setTuning({ maxContext: 4096 })}>
        otro contexto
      </button>
    </>
  );
}
function mount(initial: Tuning = { maxContext: 32768 }, savedId: string | null = "llama_mio", language = "es") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language, userMode: "advanced" }));
  return render(
    <PreferencesProvider>
      <I18nProvider>
        <SupervisorStatusProvider>
          <SpeedTestProvider>
            <Form initial={initial} savedId={savedId} />
          </SpeedTestProvider>
        </SupervisorStatusProvider>
      </I18nProvider>
    </PreferencesProvider>,
  );
}
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
const propose = async () => {
  press("Proponer reparto");
  return screen.findByRole("table");
};
const side = (name: string) => screen.getByRole("group", { name });
const option = (name: string) => screen.getByRole<HTMLButtonElement>("button", { name });
const cells = (table: HTMLElement, row: string) =>
  within(table)
    .getAllByRole("row", { name: new RegExp(`^${row}`) })
    .map((found) => within(found).getAllByRole("cell").map((cell) => cell.textContent));

describe("contrato", () => {
  it("lo que serializa Rust lo cumple, y otra forma se rechaza", async () => {
    for (const sample of Object.values(golden)) expect(isSplitProposal(sample)).toBe(true);
    const bad = structuredClone(golden.better) as unknown as SplitProposalDto;
    (bad.now.card as { weightsBytes: unknown }).weightsBytes = null;
    expect(isSplitProposal(bad)).toBe(false);
    answer = () => bad;
    mount();
    press("Proponer reparto");
    expect((await screen.findByRole("alert")).textContent).toMatch(/forma inesperada/);
  });
});

describe("la propuesta", () => {
  it("enseña los dos repartos, el disco, de dónde sale todo y lo que no se sabe", async () => {
    mount();
    const table = await propose();
    expect(calls("llama_split_propose")).toEqual([
      { exePath: "C:\\l\\llama-server.exe", modelPath: "D:\\m\\gpt.gguf", tuning: { maxContext: 32768 } },
    ]);
    // Tarjeta y RAM, con lo de ahora y lo propuesto.
    expect(cells(table, "Modelo")).toEqual([
      ["8,9 GiB", "9,3 GiB"],
      ["2,3 GiB", "2,0 GiB"],
    ]);
    expect(cells(table, "Queda libre")).toEqual([
      ["1,0 GiB", "0,6 GiB"],
      ["7,7 GiB", "8,1 GiB"],
    ]);
    expect(cells(table, "Contexto")).toEqual([["32.768 tokens", "32.768 tokens"]]);
    // La respuesta, en una línea.
    expect(screen.getByText("Caben 0,4 GiB más del modelo en la tarjeta")).toBeTruthy();
    // Lo de ahora y lo propuesto: cuánto va en la tarjeta y cómo quedan las dos memorias.
    const [now, proposed] = [side("Ahora"), side("Propuesta")];
    expect(now.textContent).toContain("79 % del modelo, en la tarjeta");
    expect(now.textContent).not.toContain("puntos");
    expect(proposed.textContent).toContain("83 % del modelo, en la tarjeta+4 puntos");
    expect(within(now).getAllByRole("img").map((bar) => bar.getAttribute("aria-label"))).toEqual([
      "Tarjeta gráfica: Modelo: 8,9 GiB, Conversación: 0,8 GiB, Trabajo del motor: 0,4 GiB, quedan 1,0 GiB libres",
      "Memoria (RAM): Modelo: 2,3 GiB, Trabajo del motor: 0,1 GiB, quedan 7,7 GiB libres",
    ]);
    // El dibujo ocupa lo que dicen las cifras, y con lo libre suma todo.
    const grows = [...within(now).getAllByRole("img")[0]!.children].map((part) =>
      Number((part as HTMLElement).style.flexGrow),
    );
    expect(Math.round(grows.reduce((all, one) => all + one, 0))).toBe(100);
    expect(Math.round(grows[0]!)).toBe(80);
    expect(screen.getByText(/se lee del disco el modelo entero \(11,3 GiB\)/)).toBeTruthy();
    expect(screen.queryByText(/no caben en la RAM libre/)).toBeNull();
    expect(screen.getByText(/11,1 GiB en la tarjeta y 10,2 GiB de RAM/)).toBeTruthy();
    expect(screen.getByText(/^Si irá más rápido, y cuánto: solo lo dice la comparación/)).toBeTruthy();
  });

  it("pedirla no guarda ni arranca nada; aceptarla solo rellena el formulario", async () => {
    mount();
    await propose();
    const use = option("Usar la propuesta sin medir");
    expect(document.getElementById(use.getAttribute("aria-describedby")!)!.textContent).toBe(
      "Reparte el motor, dejando 512 MiB libres en la tarjeta. Rellena los ajustes de abajo; después falta pulsar «Guardar».",
    );
    fireEvent.click(use);
    expect(screen.getByText(/No se guarda hasta que pulses/)).toBeTruthy();
    expect(document.querySelector("output")!.textContent).toBe('{"maxContext":32768,"vramReserveMib":512}');
    // Lo calculado era para los ajustes de antes.
    expect(screen.queryByRole("table")).toBeNull();
    const used = new Set(invokeMock.mock.calls.map(([command]) => command));
    expect([...used].sort()).toEqual(["llama_split_propose", "speed_test_status", "supervisor_status"]);
  });

  it("se compara con el perfil guardado, con la prueba de velocidad", async () => {
    mount();
    await propose();
    press("Comparar cuál va más rápido");
    await screen.findByText(/La comparación está en marcha/);
    press("Ver la comparación");
    expect(openSpeedTests).toHaveBeenCalledTimes(1);
    expect(calls("speed_test_start")).toEqual([
      {
        request: {
          profileId: "llama_mio",
          compareWith: { maxContext: 32768, vramReserveMib: 512 },
          reuse: false,
        },
      },
    ]);
  });

  it("con cambios sin guardar no se puede comparar, y dice por qué", async () => {
    mount({ maxContext: 32768 }, null);
    await propose();
    expect(option("Comparar cuál va más rápido").disabled).toBe(true);
    expect(screen.getByText(/guarda antes el perfil/)).toBeTruthy();
    // Usarla sí se puede.
    expect(option("Usar la propuesta sin medir").disabled).toBe(false);
  });

  it("si se cambia un ajuste, la propuesta deja de valer", async () => {
    mount();
    await propose();
    press("otro contexto");
    expect(screen.queryByRole("table")).toBeNull();
  });

  it("dice qué quita de lo puesto a mano", async () => {
    answer = () => golden.fromManual;
    mount({ gpuLayers: 12, maxContext: 32768 });
    await propose();
    expect(screen.getByText(/Quita lo que hay puesto a mano: «Capas del modelo en la tarjeta»/)).toBeTruthy();
  });
});

describe("el cálculo es de la app, no de la página", () => {
  /** Una página que se cierra y se vuelve a abrir, como al cambiar de sección. */
  function Pages() {
    const [open, setOpen] = useState(true);
    return (
      <>
        <button type="button" onClick={() => setOpen(!open)}>
          cambiar de sección
        </button>
        {open && <Form initial={INITIAL} savedId="llama_mio" />}
      </>
    );
  }
  const INITIAL: Tuning = { maxContext: 32768 };
  const mountPages = () => {
    localStorage.setItem("law.preferences.v1", JSON.stringify({ language: "es", userMode: "advanced" }));
    return render(
      <PreferencesProvider>
        <I18nProvider>
          <SupervisorStatusProvider>
            <KeptStateProvider>
              <SpeedTestProvider>
                <Pages />
              </SpeedTestProvider>
            </KeptStateProvider>
          </SupervisorStatusProvider>
        </I18nProvider>
      </PreferencesProvider>,
    );
  };

  it("si se sale mientras calcula, al volver está el resultado, a la vista y sin repetirlo", async () => {
    let finish!: (value: unknown) => void;
    answer = () => new Promise((resolve) => (finish = resolve));
    mountPages();
    press("Proponer reparto");
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Calculando…" }).disabled).toBe(true);
    press("cambiar de sección");
    expect(screen.queryByRole("region")).toBeNull();
    // Al volver antes de que acabe, sigue calculando.
    press("cambiar de sección");
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Calculando…" }).disabled).toBe(true);
    press("cambiar de sección");
    await act(async () => finish(golden.better));
    press("cambiar de sección");
    await screen.findByRole("table");
    expect(screen.getByText(/^Cálculo terminado a las /)).toBeTruthy();
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Volver a calcular" }).disabled).toBe(false);
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("region")));
    expect(calls("llama_split_propose")).toHaveLength(1);
  });

  it("si falla mientras no se mira, al volver lo dice y se puede repetir", async () => {
    let fail!: (reason: unknown) => void;
    answer = () => new Promise((_, reject) => (fail = reject));
    mountPages();
    press("Proponer reparto");
    press("cambiar de sección");
    await act(async () =>
      fail({ code: "engineRunning", message: { code: "splitProposal.error.engineRunning", params: {} }, issues: [] }),
    );
    press("cambiar de sección");
    expect((await screen.findByRole("alert")).textContent).toContain("Hay un motor en marcha");
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Proponer reparto" }).disabled).toBe(false);
  });

  it("si se cambian los ajustes mientras calcula, dice que hay que repetirlo", async () => {
    let finish!: (value: unknown) => void;
    answer = () => new Promise((resolve) => (finish = resolve));
    mountPages();
    press("Proponer reparto");
    press("otro contexto");
    await act(async () => finish(golden.better));
    expect(screen.queryByRole("table")).toBeNull();
    expect(screen.getByText(/Has cambiado los ajustes desde el último cálculo/)).toBeTruthy();
  });
});

describe("cuando no hay nada que proponer", () => {
  it("lo dice, y no ofrece botones", async () => {
    answer = () => golden.best;
    mount({ vramReserveMib: 512 });
    const table = await propose();
    expect(screen.getByText("Ya está bien repartido")).toBeTruthy();
    expect(screen.getByText(/El motor ya llena la tarjeta/)).toBeTruthy();
    expect(within(table).queryByRole("columnheader", { name: "Propuesta" })).toBeNull();
    expect(screen.queryByRole("group", { name: "Propuesta" })).toBeNull();
    expect(screen.queryByText("¿Qué quieres hacer?")).toBeNull();
    expect(screen.queryByRole("button", { name: "Usar la propuesta sin medir" })).toBeNull();
  });

  it("avisa de lo que no cabe en la tarjeta ni en la RAM", async () => {
    const tight = structuredClone(golden.tooBig) as unknown as SplitProposalDto;
    tight.proposed = null;
    tight.now.ram.missingBytes = 3 * 1024 ** 3;
    answer = () => tight;
    mount({ gpuLayers: 99 });
    await propose();
    expect(screen.getByText("Ahora no cabe en la tarjeta: faltan 0,8 GiB")).toBeTruthy();
    // El dibujo también lo dice, y no solo con el color.
    expect(within(side("Ahora")).getAllByRole("img")[0]!.getAttribute("aria-label")).toMatch(/no cabe: faltan 0,8 GiB$/);
    expect(screen.getByText(/Con otro reparto tampoco cabe/)).toBeTruthy();
    expect(screen.getByText(/^Al menos 3,0 GiB no caben en la RAM libre/)).toBeTruthy();
  });

  it("si ahora no cabe y con la propuesta sí, lo dice", async () => {
    answer = () => golden.tooBig;
    mount({ gpuLayers: 99 });
    await propose();
    expect(screen.getByText(/^Ahora no cabe en la tarjeta: faltan/)).toBeTruthy();
    expect(screen.getByText(/Con la propuesta sí cabe/)).toBeTruthy();
    expect(option("Usar la propuesta sin medir").disabled).toBe(false);
  });

  it("si Rust lo rechaza, dice el motivo", async () => {
    answer = () => {
      throw { code: "engineRunning", message: { code: "splitProposal.error.engineRunning", params: {} }, issues: [] };
    };
    mount();
    press("Proponer reparto");
    expect((await screen.findByRole("alert")).textContent).toContain("Hay un motor en marcha. Detenlo antes");
  });
});

it("en inglés no queda español", async () => {
  mount({ maxContext: 32768 }, "llama_mio", "en");
  fireEvent.click(screen.getByRole("button", { name: "Suggest a split" }));
  await screen.findByRole("table");
  await waitFor(() => expect(spanishBits(frontText(document.body).replace("otro contexto", ""))).toEqual([]));
});
