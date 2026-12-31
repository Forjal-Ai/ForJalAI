/**
 * Perfiles guardados que no se pueden leer: Motores dice cuáles son y los
 * demás siguen (decisión 141). El puente IPC está guionizado.
 */
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import { readLastLaunch, writeLastLaunch } from "../../../lib/lastLaunch";
import type { UnreadableProfileDto } from "../../../lib/profiles";
import {
  basaltProfile,
  callsOf,
  installBackend,
  mountWithApp,
  newScript,
  type Script,
} from "../../system/__tests__/systemKit";
import { EngineHome } from "../EngineHome";
import type { EngineOffersState } from "../useEngineOffers";

const DAMAGED: UnreadableProfileDto = {
  engine: "strata",
  id: "qwen-roto",
  code: "corrupted",
  message: { code: "strataProfile.error.corrupted", params: { id: "qwen-roto" } },
};
const BUSY: UnreadableProfileDto = {
  engine: "basalt",
  id: "perfil-1",
  code: "storageUnavailable",
  message: { code: "profile.error.storageUnavailable", params: {} },
};

let script: Script;
let unreadable: UnreadableProfileDto[];

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

beforeEach(() => {
  localStorage.clear();
  unreadable = [];
  script = newScript();
  script.basalt = [basaltProfile("perfil-1", "Perfil Uno")];
  script.answers.profiles_unreadable = () => unreadable;
  invokeMock.mockReset();
  installBackend(invokeMock, script);
  writeLastLaunch({ engine: "basalt", profileId: "perfil-1" });
});

afterEach(() => cleanup());

function mount(language: "es" | "en" = "es"): void {
  mountWithApp(
    <EngineHome navigate={() => undefined} offers={{ supported: false } as EngineOffersState} />,
    "simple",
    language,
  );
}

describe("perfiles que no se pueden leer", () => {
  it("sin ninguno no se dice nada", async () => {
    mount();
    await waitFor(() => expect(callsOf(invokeMock, "profiles_unreadable").length).toBeGreaterThan(0));
    await act(async () => undefined);
    expect(document.querySelector(".law-unreadable")).toBeNull();
  });

  it("dice cuál está dañado, y no se olvida el que se usaba", async () => {
    unreadable = [DAMAGED];
    mount();
    const notice = await screen.findByRole("region", {
      name: "Hay una configuración guardada que no se puede leer",
    });
    expect(notice.textContent).toContain("Las demás siguen funcionando igual.");
    expect(notice.textContent).toContain("qwen-roto (Strata) — El archivo del perfil «qwen-roto» está dañado");
    expect(readLastLaunch()).toEqual({ engine: "basalt", profileId: "perfil-1" });
  });

  it("se elimina tras confirmarlo, con el comando de su motor", async () => {
    unreadable = [DAMAGED];
    script.answers.strata_profiles_delete = () => {
      unreadable = [];
      return null;
    };
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Eliminar…" }));
    expect(callsOf(invokeMock, "strata_profiles_delete")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Sí, eliminar" }));
    await waitFor(() => expect(document.querySelector(".law-unreadable")).toBeNull());
    expect(callsOf(invokeMock, "strata_profiles_delete")).toEqual([
      ["strata_profiles_delete", { id: "qwen-roto" }],
    ]);
  });

  it("si no se puede eliminar, lo dice y sigue a la vista", async () => {
    unreadable = [DAMAGED];
    script.answers.strata_profiles_delete = () => {
      throw { code: "storageUnavailable", message: { code: "strataProfile.error.storage", params: {} }, issues: [] };
    };
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Eliminar…" }));
    fireEvent.click(screen.getByRole("button", { name: "Sí, eliminar" }));
    expect((await screen.findByRole("alert")).textContent).toContain("No se pudo eliminar: El almacenamiento de perfiles");
    expect(document.querySelector(".law-unreadable")?.textContent).toContain("qwen-roto");
  });

  it("el último usado, si solo está ocupado, no se olvida ni se ofrece borrarlo", async () => {
    unreadable = [BUSY];
    script.basalt = [];
    mount();
    const again = await screen.findByRole("button", { name: "Volver a leerla" });
    expect(within(again.closest<HTMLElement>(".law-unreadable")!).queryByRole("button", { name: "Eliminar…" })).toBeNull();
    expect(readLastLaunch()).toEqual({ engine: "basalt", profileId: "perfil-1" });

    unreadable = [];
    script.basalt = [basaltProfile("perfil-1", "Perfil Uno")];
    fireEvent.click(again);
    await waitFor(() => expect(document.querySelector(".law-unreadable")).toBeNull());
    expect(readLastLaunch()).toEqual({ engine: "basalt", profileId: "perfil-1" });
  });

  it("no se borra el del motor en marcha", async () => {
    unreadable = [{ ...DAMAGED, engine: "basalt", id: "perfil-1" }];
    script.basalt = [];
    script.status = supervisorStatus({ state: "ready", active: true, generation: 2, profileId: "perfil-1", pid: 9 });
    mount();
    expect(((await screen.findByRole("button", { name: "Eliminar…" })) as HTMLButtonElement).disabled).toBe(true);
  });

  it("en inglés y con varios", async () => {
    unreadable = [DAMAGED, BUSY];
    mount("en");
    const notice = await screen.findByRole("region", { name: "2 saved setups can’t be read" });
    expect(notice.textContent).toContain("The others keep working as before.");
    expect(within(notice).getByRole<HTMLButtonElement>("button", { name: "Read it again" }).disabled).toBe(false);
    expect(within(notice).getByRole<HTMLButtonElement>("button", { name: "Delete…" }).disabled).toBe(false);
  });
});
