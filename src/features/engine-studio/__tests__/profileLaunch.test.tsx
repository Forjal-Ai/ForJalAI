/**
 * «Iniciar…» de cada perfil en Motores › Perfiles (T6, fase 3). Sustituye a
 * `supervisorPanel.test.tsx`: el selector «Perfil a lanzar» del panel del
 * supervisor desaparece y cada perfil se arranca desde su propia línea. Lo
 * que comprobaban aquellas pruebas sigue comprobándose aquí o en
 * `system/__tests__/systemPage.test.tsx`:
 *
 * - Reflejo de perfiles sin reiniciar (T0.I6-A): un perfil creado o borrado
 *   en otra vista y notificado aparece o desaparece de la lista, y
 *   «Actualizar» vuelve a leerla. Antes se miraba el selector; ahora, la lista.
 * - Los dos motores (T1.8): cada perfil se ofrece con su nombre llano, sin
 *   repetir el motor; Strata se arranca con su comando y sin la comprobación
 *   previa de Basalt.
 * - Con un motor en marcha no se ofrece arrancar otro (antes: el selector
 *   desaparecía). «Detener» y «Reiniciar», y el bloque del servicio de
 *   Strata, están ahora en Sistema › Diagnóstico.
 *
 * Ningún motor real se consulta ni se lanza: el puente IPC está guionizado.
 */
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import profilesValidateGolden from "../../../lib/__tests__/fixtures/profiles_validate.golden.json";
import checkGolden from "../../../lib/__tests__/fixtures/strata_profile_check.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { notifyProfilesChanged } from "../../../lib/profiles";
import { uiText, type UiTextDto } from "../../../lib/uiText";
import {
  basaltProfile,
  callsOf,
  installBackend,
  mountWithApp,
  newScript,
  strataProfile,
  strataServiceRunning,
  type Script,
} from "../../system/__tests__/systemKit";
import type { LastLaunchEngine } from "../../../lib/lastLaunch";
import { ProfilesOverview } from "../ProfilesOverview";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let script: Script;

beforeEach(() => {
  localStorage.clear();
  script = newScript();
  script.basalt = [basaltProfile("perfil-1", "Perfil Uno")];
  invokeMock.mockReset();
  installBackend(invokeMock, script);
});

afterEach(() => cleanup());

/** La lista de un motor (T6: cada uno tiene la suya). */
function mount(engine: LastLaunchEngine = "basalt"): void {
  mountWithApp(<ProfilesOverview engine={engine} onEdit={() => undefined} />, "advanced");
}

/** Las líneas de la lista, por el nombre llano de su modelo. */
function rows(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>(".law-profiles-overview__row")];
}

function rowOf(model: RegExp, index = 0): HTMLElement {
  return rows().filter((row) => model.test(row.textContent ?? ""))[index]!;
}

/** Despliega una línea y devuelve su detalle. */
async function open(model: RegExp, index = 0): Promise<HTMLElement> {
  await waitFor(() => expect(rowOf(model, index)).toBeTruthy());
  const row = rowOf(model, index);
  fireEvent.click(within(row).getAllByRole("button")[0]!);
  return row;
}

describe("Perfiles: reflejo sin reiniciar la aplicación (T0.I6-A)", () => {
  it("un perfil nuevo notificado aparece en la lista sin remontaje", async () => {
    mount();
    await waitFor(() => expect(rows()).toHaveLength(1));
    const reads = callsOf(invokeMock, "profiles_list").length;
    script.basalt = [basaltProfile("perfil-1", "Perfil Uno"), basaltProfile("perfil-2", "Perfil Dos")];
    act(() => notifyProfilesChanged());
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(callsOf(invokeMock, "profiles_list").length).toBeGreaterThan(reads);
  });

  it("un perfil borrado notificado desaparece de la lista", async () => {
    script.basalt = [basaltProfile("perfil-1", "Perfil Uno"), basaltProfile("perfil-2", "Perfil Dos")];
    mount();
    await waitFor(() => expect(rows()).toHaveLength(2));
    script.basalt = [basaltProfile("perfil-2", "Perfil Dos")];
    act(() => notifyProfilesChanged());
    await waitFor(() => expect(rows()).toHaveLength(1));
    fireEvent.click(within(rows()[0]!).getAllByRole("button")[0]!);
    expect(rows()[0]!.textContent).toContain("perfil-2");
  });

  it("«Actualizar» vuelve a leer la lista", async () => {
    mount();
    await waitFor(() => expect(rows()).toHaveLength(1));
    const reads = callsOf(invokeMock, "profiles_list").length;
    script.basalt = [basaltProfile("perfil-1", "Perfil Uno"), basaltProfile("perfil-3", "Perfil Tres")];
    fireEvent.click(screen.getByRole("button", { name: /Actualizar/ }));
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(callsOf(invokeMock, "profiles_list").length).toBeGreaterThan(reads);
  });
});

describe("Perfiles: lo que se ve sin arrancar (decisión 199)", () => {
  it("que se vaya a leer del disco se dice con sus ajustes, y no como un fallo", async () => {
    const saved = strataProfile("perfil-strata-1", "Strata Hy4");
    script.strata = [{ ...saved, profile: { ...saved.profile, tuning: { expertVramGb: 4 } } }];
    script.answers.strata_profile_check = () => checkGolden[3];
    mount("strata");
    const row = await open(/SQ-10/);
    expect(await within(row).findByText(/casi todo se leerá del disco mientras escribe/)).toBeTruthy();
    expect(within(row).queryByRole("alert")).toBeNull();
    expect((within(row).getByRole("button", { name: "Iniciar…" }) as HTMLButtonElement).disabled).toBe(false);
    for (const [, args] of callsOf(invokeMock, "strata_profile_check")) {
      expect(args).toMatchObject({ tuning: { expertVramGb: 4 } });
    }
  });

  it("un archivo que falta sigue siendo un fallo", async () => {
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    script.answers.strata_profile_check = () => checkGolden[1];
    mount("strata");
    const row = await open(/SQ-10/);
    expect((await within(row).findAllByRole("alert")).length).toBeGreaterThan(0);
  });
});

describe("Perfiles: «Iniciar…» de cada perfil (T6)", () => {
  // T6 (selector de motor): antes salían los dos motores en una lista.
  it("cada motor lista solo los suyos, en llano y sin repetir el motor", async () => {
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    for (const [engine, own, other] of [
      ["basalt", "Basalt 0.7.2", "Strata"],
      ["strata", "Strata 0.2.29", "Basalt"],
    ] as const) {
      mount(engine);
      await waitFor(() => expect(rows().map((row) => row.textContent).join(" ")).toContain(own));
      expect(rows()).toHaveLength(1);
      expect(rows()[0]!.textContent).not.toContain(other);
      expect(rows()[0]!.textContent).not.toMatch(/Basalt · Basalt|Strata · Strata/);
      cleanup();
    }
  });

  it("un perfil de Basalt se comprueba, se confirma y se arranca con el comando del supervisor", async () => {
    mount();
    const row = await open(/qwen/);
    // Al desplegar (dos veces bajo StrictMode, que repite los efectos), y
    // siempre con el perfil guardado tal cual.
    await waitFor(() => expect(callsOf(invokeMock, "profiles_validate").length).toBeGreaterThan(0));
    for (const [, args] of callsOf(invokeMock, "profiles_validate")) {
      expect(args).toEqual({ profile: script.basalt[0]!.profile });
    }
    await waitFor(() =>
      expect(within(row).getByText("Perfil comprobado: rutas, Python, puerto y argumentos válidos.")).toBeTruthy(),
    );
    // Nada se arranca sin confirmar.
    fireEvent.click(within(row).getByRole("button", { name: "Iniciar…" }));
    expect(callsOf(invokeMock, "supervisor_start")).toHaveLength(0);
    expect(within(row).getByText(/¿Iniciar «qwen \(Basalt 0\.7\.2\)» ahora\?/)).toBeTruthy();
    script.answers.supervisor_start = () =>
      supervisorStatus({ state: "starting", active: true, generation: 2, profileId: "perfil-1", pid: 7 });
    fireEvent.click(within(row).getByRole("button", { name: "Sí, iniciar" }));
    await waitFor(() => expect(callsOf(invokeMock, "supervisor_start")).toHaveLength(1));
    expect(callsOf(invokeMock, "supervisor_start")[0]![1]).toEqual({ profileId: "perfil-1" });
    expect(callsOf(invokeMock, "strata_service_start")).toHaveLength(0);
  });

  it("un perfil de Basalt que el backend rechaza no se puede iniciar y dice por qué", async () => {
    const report = profilesValidateGolden[2]!;
    script.answers.profiles_validate = () => report;
    mount();
    const row = await open(/qwen/);
    const errors = report.issues.filter((issue) => issue.severity === "error");
    await waitFor(() => {
      for (const issue of errors) {
        expect(row.textContent).toContain(`[${issue.code}] ${uiText(issue.message as UiTextDto)}`);
      }
    });
    expect((within(row).getByRole("button", { name: "Iniciar…" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("un perfil de Strata se arranca con el comando de Strata y sin la comprobación de Basalt", async () => {
    script.basalt = [];
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    script.answers.strata_service_start = () =>
      supervisorStatus({ state: "starting", active: true, generation: 5, profileId: "perfil-strata-1", pid: 4242 });
    mount("strata");
    const row = await open(/SQ-10/);
    expect(within(row).getByText("Los perfiles de Strata se comprueban al arrancar.")).toBeTruthy();
    fireEvent.click(within(row).getByRole("button", { name: "Iniciar…" }));
    fireEvent.click(within(row).getByRole("button", { name: "Sí, iniciar" }));
    await waitFor(() => expect(callsOf(invokeMock, "strata_service_start")).toHaveLength(1));
    expect(callsOf(invokeMock, "strata_service_start")[0]![1]).toEqual({ profileId: "perfil-strata-1" });
    expect(callsOf(invokeMock, "supervisor_start")).toHaveLength(0);
    expect(callsOf(invokeMock, "profiles_validate")).toHaveLength(0);
  });

  it("si va a ir muy despacio, lo pregunta; «Arrancarlo igual» lo arranca (decisión 199)", async () => {
    script.basalt = [];
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    script.answers.strata_service_start = (args) => {
      if (args?.accepted !== undefined) {
        return supervisorStatus({ state: "starting", active: true, generation: 5, profileId: "perfil-strata-1", pid: 4242 });
      }
      throw {
        code: "slowStart",
        message: { code: "strataServe.slow.tightRam", params: { neededGb: 10.5, freeGb: 7.6 } },
        issues: [],
      };
    };
    mount("strata");
    const row = await open(/SQ-10/);
    fireEvent.click(within(row).getByRole("button", { name: "Iniciar…" }));
    fireEvent.click(within(row).getByRole("button", { name: "Sí, iniciar" }));
    const asks = await within(row).findByRole("alert");
    expect(asks.textContent).toContain("todo el equipo puede ir a tirones");
    // En Avanzado, un rechazo sale con su código delante: esto no lo es.
    expect(row.textContent).not.toContain("slowStart");
    expect(within(asks).getByRole("button", { name: "Hacer sitio" })).toBeTruthy();
    fireEvent.click(within(asks).getByRole("button", { name: "Arrancarlo igual" }));
    await waitFor(() => expect(callsOf(invokeMock, "strata_service_start")).toHaveLength(2));
    expect(callsOf(invokeMock, "strata_service_start")[1]![1]).toEqual({
      profileId: "perfil-strata-1",
      accepted: "strataServe.slow.tightRam",
    });
    await waitFor(() => expect(within(row).queryByRole("alert")).toBeNull());
  });

  it("con un motor en marcha, el suyo no ofrece «Iniciar…» y los demás piden detenerlo antes", async () => {
    script.strata = [strataProfile("perfil-strata-1", "Strata Hy4")];
    script.engine = "strata";
    script.status = supervisorStatus({
      state: "ready",
      active: true,
      generation: 2,
      profileId: "perfil-strata-1",
      pid: 4242,
    });
    script.answers.strata_service_status = () => strataServiceRunning();
    mount("strata");
    const running = await open(/SQ-10/);
    await waitFor(() => expect(within(running).getByText("En marcha")).toBeTruthy());
    expect(within(running).queryByRole("button", { name: "Iniciar…" })).toBeNull();
    cleanup();
    mount("basalt");
    const other = await open(/qwen/);
    await waitFor(() =>
      expect((within(other).getByRole("button", { name: "Iniciar…" }) as HTMLButtonElement).disabled).toBe(true),
    );
    expect(within(other).getByText("Detén el motor en marcha para iniciar otro.")).toBeTruthy();
  });
});
