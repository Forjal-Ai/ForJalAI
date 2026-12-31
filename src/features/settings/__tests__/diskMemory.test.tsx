/** «Memoria en disco» en Ajustes (T12): encenderla, lo que ocupa, el tope y «Vaciar». */
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import golden from "../../../lib/__tests__/fixtures/disk_memory.golden.json";
import { I18nProvider } from "../../../i18n/I18nProvider";
import type { DiskMemoryDto } from "../../../lib/diskMemory";
import { PreferencesProvider } from "../../../lib/preferences";
import { DiskMemoryCard } from "../DiskMemoryCard";

const USED: DiskMemoryDto = { ...golden.used, enoughToday: false, diskIsFull: false, strataBytes: 0 };
let memory: DiskMemoryDto;
let fails: boolean;

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language: "es" }));
  memory = USED;
  fails = false;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: { maxGb: number }) => {
    if (fails) throw { code: "diskMemoryFailed", message: "x" };
    if (command === "disk_memory_clear")
      memory = { ...memory, bytes: 0, conversations: 0, strataBytes: 0 };
    if (command === "disk_memory_limit") {
      const maxGb = args!.maxGb;
      memory = { ...memory, maxGb, ...(maxGb === 0 ? { bytes: 0, conversations: 0 } : {}) };
    }
    return memory;
  });
});
afterEach(cleanup);

async function open(): Promise<void> {
  render(
    <PreferencesProvider>
      <I18nProvider>
        <DiskMemoryCard />
      </I18nProvider>
    </PreferencesProvider>,
  );
  await waitFor(() => expect(toggle()).toHaveProperty("disabled", false));
}
const toggle = () => screen.getByRole("switch", { name: "Recordar las conversaciones largas" });
const clear = () => screen.queryByRole("button", { name: "Vaciar" });
const limit = () => screen.queryByRole<HTMLSelectElement>("combobox", { name: "Como mucho" });
const orders = () =>
  invokeMock.mock.calls.filter(([command]) => command !== "disk_memory_status");

describe("Memoria en disco", () => {
  it("dice lo que ocupa y hasta cuánto puede", async () => {
    await open();
    expect(toggle().getAttribute("aria-checked")).toBe("true");
    screen.getByText("Ocupa 3,2 GB de 10 GB · 9 conversaciones");
    const meter = screen.getByRole("meter", { name: "Memoria en disco" });
    expect(meter.firstElementChild?.getAttribute("style")).toBe("width: 32%;");
    expect(Array.from(limit()!.options, ({ text }) => text)).toEqual(["5 GB", "10 GB", "20 GB", "50 GB"]);
    screen.getByText(/Vaciar no borra tus conversaciones/);
    expect(screen.queryAllByRole("note")).toEqual([]);
  });

  it("con una sola, en singular; sin ninguna, no hay nada que vaciar", async () => {
    memory = { ...USED, conversations: 1 };
    await open();
    screen.getByText("Ocupa 3,2 GB de 10 GB · 1 conversación");
    cleanup();
    memory = { ...USED, bytes: 0, conversations: 0 };
    await open();
    screen.getByText("Todavía no hay nada guardado.");
    expect(clear()).toHaveProperty("disabled", true);
    expect(screen.queryByText(/Vaciar no borra/)).toBeNull();
  });

  it("vaciar, cambiar el tope, y apagarla y encenderla como estaba", async () => {
    await open();
    fireEvent.change(limit()!, { target: { value: "20" } });
    await screen.findByText("Ocupa 3,2 GB de 20 GB · 9 conversaciones");
    fireEvent.click(clear()!);
    await screen.findByText("Todavía no hay nada guardado.");
    fireEvent.click(toggle());
    await waitFor(() => expect(toggle().getAttribute("aria-checked")).toBe("false"));
    expect([limit(), clear(), screen.queryByRole("meter")]).toEqual([null, null, null]);
    await waitFor(() => expect(toggle()).toHaveProperty("disabled", false));
    fireEvent.click(toggle());
    await waitFor(() => expect(limit()?.value).toBe("20"));
    expect(orders()).toEqual([
      ["disk_memory_limit", { maxGb: 20 }],
      ["disk_memory_clear", undefined],
      ["disk_memory_limit", { maxGb: 0 }],
      ["disk_memory_limit", { maxGb: 20 }],
    ]);
  });

  it("dice por qué no guarda", async () => {
    const notes = () => screen.queryAllByRole("note").map(({ textContent }) => textContent);
    const cases: [Partial<DiskMemoryDto>, RegExp[]][] = [
      [{ enoughToday: true }, [/no guarda más hasta mañana/]],
      [{ diskIsFull: true, enoughToday: true }, [/más de 20 GB libres/]],
      [{ otherEngine: true }, [/va con otro motor/]],
      // Strata sí guarda las de Inkling, por su cuenta.
      [{ otherEngine: true, strataBytes: 1.2e9 }, [/Strata guarda aparte las suyas: 1,2 GB/]],
      [{ maxGb: 0, otherEngine: true, diskIsFull: true, enoughToday: true }, []],
    ];
    for (const [change, expected] of cases) {
      memory = { ...USED, ...change };
      await open();
      const said = notes();
      expect(said).toHaveLength(expected.length);
      expected.forEach((text, index) => expect(said[index]).toMatch(text));
      cleanup();
    }
  });

  it("apagada, también se puede vaciar lo de Strata", async () => {
    memory = { ...USED, maxGb: 0, bytes: 0, conversations: 0, strataBytes: 1.2e9 };
    await open();
    expect(limit()).toBeNull();
    fireEvent.click(clear()!);
    await waitFor(() => expect(clear()).toBeNull());
  });

  it("si no se puede, lo dice y sigue como estaba", async () => {
    await open();
    fails = true;
    fireEvent.click(clear()!);
    expect((await screen.findByRole("alert")).textContent).toContain("No se ha podido cambiar");
    screen.getByText("Ocupa 3,2 GB de 10 GB · 9 conversaciones");
    cleanup();
    render(<DiskMemoryCard />);
    expect((await screen.findByRole("alert")).textContent).toContain("No se ha podido ver");
    expect(toggle()).toHaveProperty("disabled", true);
  });
});
