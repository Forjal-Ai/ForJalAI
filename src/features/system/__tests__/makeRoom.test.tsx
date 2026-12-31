/**
 * «Hacer sitio» (T12): qué ocupan los programas abiertos, y pedir a uno, y solo a uno, que se
 * cierre cuando se pulsa.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import { I18nProvider } from "../../../i18n/I18nProvider";
import golden from "../../../lib/__tests__/fixtures/room.golden.json";
import { T2_SIMPLE_JARGON } from "../../../lib/__tests__/t2Jargon";
import { PreferencesProvider } from "../../../lib/preferences";
import { isTight, type CloseOutcomeDto, type RoomDto } from "../../../lib/room";
import { MakeRoom, MakeRoomOffer } from "../MakeRoom";

let room: RoomDto;
let outcome: CloseOutcomeDto;
let rejection: unknown;
let answer: Promise<void>;

beforeEach(() => {
  localStorage.clear();
  room = structuredClone(golden.room);
  outcome = "closed";
  rejection = null;
  answer = Promise.resolve();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: { id: string }) => {
    if (command === "room_programs") return structuredClone(room);
    if (command !== "room_close") throw new Error(`comando inesperado: ${command}`);
    await answer;
    if (rejection !== null) throw rejection;
    if (outcome === "closed") {
      const gone = room.programs.find(({ id }) => id === args!.id)!;
      room.programs = room.programs.filter((one) => one !== gone);
      room.freeRamBytes! += gone.ramBytes;
    }
    return { outcome, freeRamBytes: 24_500_000_000 };
  });
});
afterEach(cleanup);

function mount(what: React.ReactElement, language: "es" | "en" = "es") {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode: "simple", language }));
  return render(
    <PreferencesProvider>
      <I18nProvider>{what}</I18nProvider>
    </PreferencesProvider>,
  );
}
const closed = () => invokeMock.mock.calls.filter(([command]) => command === "room_close").map(([, args]) => args);
const rows = async () => within(await screen.findByRole("list")).getAllByRole("listitem");

describe("la lista", () => {
  it("dice lo que dejaría libre cada uno, sin cerrar nada", async () => {
    mount(<MakeRoom shortage={null} />);
    const text = (await rows()).map((row) => row.textContent);
    expect(text).toEqual([
      "Estudio2,5 GBy 0,3 GB de la tarjetaCerrar",
      "navegador2,0 GBCerrar sus 2 ventanas",
      "Razer Synapse1,7 GBCiérralo desde su icono, junto al reloj",
    ]);
    expect(document.body.textContent).toContain("Lo que dejen libre lo puede usar un modelo");
    expect(document.body.textContent).toContain("Windows y lo que necesita5,0 GBNo se puede quitar");
    // Las barras se pueden comparar: la más larga es la de quien más ocupa, Windows incluido.
    const bars = [...document.querySelectorAll<HTMLElement>(".law-programs__bar > span")];
    expect(bars.map((bar) => Math.round(parseFloat(bar.style.width)))).toEqual([51, 40, 34, 100]);
    expect(closed()).toEqual([]);
  });

  it("si falta memoria, dice cuánta y con cuál basta", async () => {
    mount(<MakeRoom shortage={2.6e9} />);
    const [studio, browser, razer] = await rows();
    expect(document.body.textContent).toContain("Faltan 2,6 GB de memoria libre");
    // Cuenta también lo de la tarjeta; y el que no se puede cerrar desde aquí no promete nada.
    expect(studio!.textContent).toContain("Con este basta.");
    expect(browser!.textContent).not.toContain("basta");
    cleanup();
    mount(<MakeRoom shortage={1e9} />);
    expect((await rows())[2]!.textContent).not.toContain("basta");
    expect(razer).toBeTruthy();
  });

  it("sin nada que pese, lo dice; y si no se puede mirar, también", async () => {
    room.programs = [];
    mount(<MakeRoom shortage={null} />);
    expect(await screen.findByText("No hay ningún programa abierto que ocupe mucho.")).toBeTruthy();
    cleanup();
    invokeMock.mockRejectedValueOnce({ code: "room.error.unavailable", params: {} });
    mount(<MakeRoom shortage={null} />);
    expect((await screen.findByRole("alert")).textContent).toBe("No se ha podido mirar qué programas hay abiertos.");
    // Se puede volver a intentar.
    fireEvent.click(screen.getByRole("button", { name: "Volver a mirar" }));
    expect(await screen.findByText("No hay ningún programa abierto que ocupe mucho.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("cerrar", () => {
  it("se lo pide a uno, y mientras contesta no se puede pedir a otro", async () => {
    let respond = () => {};
    answer = new Promise((resolve) => (respond = resolve));
    mount(<MakeRoom shortage={null} />);
    fireEvent.click(await screen.findByRole("button", { name: "Cerrar Estudio" }));
    expect(await screen.findByText("Cerrando…")).toBeTruthy();
    const other = screen.getByRole<HTMLButtonElement>("button", { name: "Cerrar navegador" });
    expect(other.disabled).toBe(true);
    fireEvent.click(other);
    respond();
    expect(await screen.findByText("«Estudio» se ha cerrado. Ahora quedan 24,5 GB de memoria libres.")).toBeTruthy();
    expect(closed()).toEqual([{ id: golden.room.programs[0]!.id }]);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Cerrar Estudio" })).toBeNull());
  });

  it.each<[CloseOutcomeDto, RegExp]>([
    ["asking", /«Estudio» sigue abierto\. Puede que te esté preguntando algo/],
    ["background", /ha cerrado su ventana, pero sigue en marcha/],
    ["refused", /se abrió como administrador\. Ciérralo tú/],
  ])("si no se cierra (%s), lo cuenta y no insiste", async (result, expected) => {
    outcome = result;
    mount(<MakeRoom shortage={null} />);
    fireEvent.click(await screen.findByRole("button", { name: "Cerrar Estudio" }));
    expect(await screen.findByText(expected)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Cerrar Estudio" })).toBeTruthy();
    expect(closed()).toHaveLength(1);
  });

  it("lo que se cierra se descuenta de lo que falta, y al caber lo dice una vez", async () => {
    const onRoom = vi.fn();
    mount(<MakeRoom shortage={4.6e9} onRoom={onRoom} />);
    await rows();
    expect(document.body.textContent).toContain("Faltan 4,6 GB");
    expect(document.body.textContent).not.toContain("basta");
    // Deja 2,5 GB de RAM y 0,3 de la tarjeta.
    fireEvent.click(screen.getByRole("button", { name: "Cerrar Estudio" }));
    expect(await screen.findByText(/Faltan 1,8 GB de memoria libre/)).toBeTruthy();
    expect((await rows())[0]!.textContent).toContain("Con este basta.");
    expect(onRoom).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Cerrar navegador" }));
    expect(await screen.findByText("Ya hay sitio: vuelve a intentarlo.")).toBeTruthy();
    expect(document.body.textContent).not.toMatch(/Faltan|basta/);
    expect(onRoom).toHaveBeenCalledTimes(1);
  });

  it("cuenta también lo que se cierra por fuera; si no se sabe cuánta hay libre, no promete nada", async () => {
    mount(<MakeRoom shortage={1e9} />);
    await rows();
    room.freeRamBytes! += 1.5e9;
    fireEvent.click(screen.getByRole("button", { name: "Volver a mirar" }));
    expect(await screen.findByText("Ya hay sitio: vuelve a intentarlo.")).toBeTruthy();
    cleanup();
    room.freeRamBytes = null;
    mount(<MakeRoom shortage={1e9} />);
    await rows();
    fireEvent.click(screen.getByRole("button", { name: "Volver a mirar" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Volver a mirar" })).toBeTruthy());
    expect(document.body.textContent).toContain("Faltan 1,0 GB");
  });

  it("si ya no está, lo dice y vuelve a mirar", async () => {
    rejection = { code: "room.error.gone", params: {} };
    mount(<MakeRoom shortage={null} />);
    fireEvent.click(await screen.findByRole("button", { name: "Cerrar Estudio" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Ese programa ya no está abierto");
    expect(invokeMock.mock.calls.filter(([command]) => command === "room_programs")).toHaveLength(2);
  });
});

describe("la oferta junto a un fallo", () => {
  it("solo sale si falta memoria, y no mira nada hasta que se pulsa", async () => {
    const { unmount } = mount(<MakeRoomOffer shortage={null} />);
    expect(screen.queryByRole("button")).toBeNull();
    unmount();
    mount(<MakeRoomOffer shortage={2e9} />);
    expect(invokeMock).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Hacer sitio" }));
    expect(await screen.findByText(/Faltan 2,0 GB de memoria libre/)).toBeTruthy();
  });

  it("también si va a ir justo, sin decir que falte nada", async () => {
    expect(isTight([{ code: "recommender.caution.tightRam", params: { leftGb: 2.1 } }])).toBe(true);
    expect(isTight([{ code: "recommender.caution.partlyInRam", params: {} }])).toBe(false);
    mount(<MakeRoomOffer shortage={null} tight />);
    fireEvent.click(screen.getByRole("button", { name: "Hacer sitio" }));
    await rows();
    expect(document.body.textContent).toContain("Lo que dejen libre lo puede usar un modelo");
    expect(document.body.textContent).not.toMatch(/Faltan|basta/);
  });
});

describe("textos", () => {
  it("sin jerga, y en inglés sin español", async () => {
    mount(<MakeRoom shortage={1e9} />);
    await rows();
    expect(T2_SIMPLE_JARGON.exec(document.body.textContent ?? "")).toBeNull();
    cleanup();
    for (const result of ["closed", "asking", "background", "refused"] as const) {
      outcome = result;
      room = structuredClone(golden.room);
      mount(<MakeRoom shortage={1e9} />, "en");
      fireEvent.click(await screen.findByRole("button", { name: "Close Estudio" }));
      await screen.findByRole("status");
      expect(spanishBits(frontText({ room }))).toEqual([]);
      cleanup();
    }
  });
});
