/**
 * Qué versión de llama.cpp usa cada modelo (T16): la lista de Motores y el aviso del chat.
 */
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { I18nProvider } from "../../../i18n/I18nProvider";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import type { LlamaVersionsDto } from "../../../lib/llamaVersions";
import { PreferencesProvider } from "../../../lib/preferences";
import { notifyProfilesChanged } from "../../../lib/profiles";
import { VersionNotice } from "../../workspace/VersionNotice";
import { ModelVersions } from "../ModelVersions";

const NEW = { installationId: "n", version: "1.3.0", bytes: 2_200_000_000 };
const OLD = { installationId: "v", version: "1.2.0", bytes: 2_100_000_000 };
const MODELS: Record<string, string> = { a: "Ornith", b: "Gemma", c: "Qwen", d: "gpt-oss" };

let told: LlamaVersionsDto;
let answer: (command: string, args?: Record<string, unknown>) => unknown;
const model = (
  id: string,
  version: string,
  newer: LlamaVersionsDto["models"][number]["newer"] = null,
  news = false,
) => ({ profileId: `llama_${id}`, version, newer, news });
const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  told = {
    installed: [NEW, OLD],
    models: [
      model("a", "1.3.0"),
      model("b", "1.2.0", "next"),
      model("c", "1.2.0", "failed", true),
      model("d", "1.2.0", "chosen"),
    ],
  };
  answer = () => told;
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "llama_versions":
      case "llama_version_choose":
        return answer(command, args);
      case "llama_version_seen":
        return null;
      case "llama_profiles_list":
        return Object.entries(MODELS).map(([id, name]) => ({
          schemaVersion: 1,
          createdAtMs: 1,
          updatedAtMs: 1,
          origin: "app",
          profile: {
            id: `llama_${id}`,
            name: `El mío ${id}`,
            exePath: "C:\\l\\llama-server.exe",
            modelPath: `D:\\m\\${name}.gguf`,
            port: 8080,
          },
        }));
      case "profiles_list":
      case "strata_profiles_list":
      case "profiles_unreadable":
        return [];
      case "engine_installations_scan":
        return { installations: [], warnings: [], scannedAtMs: 1, truncated: false };
      default:
        throw new Error(`comando no guionizado: ${command}`);
    }
  });
});
afterEach(cleanup);

const open = vi.fn();
const show = (what: "list" | "notice", language: "es" | "en" = "es") => {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language }));
  return render(
    <PreferencesProvider>
      <I18nProvider>
        {what === "list" ? (
          <ModelVersions installations={null} onOpenVersions={open} />
        ) : (
          <VersionNotice />
        )}
      </I18nProvider>
    </PreferencesProvider>,
  );
};
const all = async (): Promise<HTMLElement> => {
  const list = await screen.findByRole("group", { name: "Qué versión usa cada modelo" });
  await waitFor(() => expect(list.querySelectorAll("li").length).toBeGreaterThan(0));
  return list;
};
/** Cada situación, si está abierta, y sus modelos: nombre, versión y botón. */
const rows = async (): Promise<Record<string, string[]>> =>
  Object.fromEntries(
    [...(await all()).querySelectorAll("details")].map((group) => [
      `${group.open ? "▾" : "▸"} ${group.querySelector("summary")!.textContent}`,
      [...group.querySelectorAll("li")].map((row) =>
        [...row.children].map((part) => part.textContent).join(" | "),
      ),
    ]),
  );
/** También los de dentro de una situación plegada. */
const button = (name: string) => screen.getByRole("button", { name, hidden: true });

describe("qué versión usa cada modelo", () => {
  it("una línea por situación, y solo se abre sola la de los que no arrancan", async () => {
    show("list");
    const seen = await rows();
    expect(Object.entries(seen)).toEqual([
      [
        "▾ 1 modelo no arranca con la 1.3.0, así que sigue con la suya",
        ["Qwen | 1.2.0 | Probar otra vez la 1.3.0"],
      ],
      ["▸ 1 modelo probará la 1.3.0 cuando lo cargues", ["Gemma | 1.2.0 | Dejar la 1.2.0"]],
      [
        "▸ 1 modelo no pasa a la 1.3.0 porque lo has decidido tú",
        ["gpt-oss | 1.2.0 | Probar la 1.3.0"],
      ],
      ["▸ 1 modelo usa ya la 1.3.0", ["Ornith | 1.3.0 | Volver a la 1.2.0"]],
    ]);
    // Las dos se usan: no sobra ninguna.
    expect(screen.queryByText(/^Ningún modelo usa ya/)).toBeNull();
  });

  it("en plural, y dos del mismo modelo se distinguen por su nombre", async () => {
    MODELS.b = "Qwen";
    try {
      told = { ...told, models: [model("b", "1.2.0", "next"), model("c", "1.2.0", "next")] };
      show("list");
      expect(await rows()).toEqual({
        "▸ 2 modelos probarán la 1.3.0 cuando los cargues": [
          "Qwen · El mío b | 1.2.0 | Dejar la 1.2.0",
          "Qwen · El mío c | 1.2.0 | Dejar la 1.2.0",
        ],
      });
      // La nueva no sobra: es la que van a probar.
      expect(screen.queryByText(/^Ningún modelo usa ya/)).toBeNull();
    } finally {
      MODELS.b = "Gemma";
    }
  });

  it.each([
    ["Probar otra vez la 1.3.0: Qwen", "llama_c", "1.3.0"],
    ["Dejar la 1.2.0: Gemma", "llama_b", "1.2.0"],
    ["Probar la 1.3.0: gpt-oss", "llama_d", "1.3.0"],
    ["Volver a la 1.2.0: Ornith", "llama_a", "1.2.0"],
  ])("«%s» pide esa versión, y la lista cambia", async (name, profileId, version) => {
    answer = (command) => {
      if (command !== "llama_version_choose") return told;
      // Cambia con esta respuesta, sin esperar a leerla otra vez.
      answer = () => new Promise(() => undefined);
      return { ...told, models: told.models.map((one) => ({ ...one, newer: null })) };
    };
    show("list");
    await rows();
    const read = calls("llama_profiles_list").length;
    fireEvent.click(button(name));
    await waitFor(() => expect(calls("llama_version_choose")).toEqual([{ profileId, version }]));
    await waitFor(() => expect(screen.queryByText(/no arranca con la/)).toBeNull());
    // Y las demás listas de perfiles se enteran.
    await waitFor(() => expect(calls("llama_profiles_list").length).toBeGreaterThan(read));
  });

  it("con una sola versión, o sin poder leerlas, no hay nada que contar", async () => {
    told = { installed: [NEW], models: [model("a", "1.3.0")] };
    show("list");
    await waitFor(() => expect(calls("llama_versions")).toHaveLength(1));
    expect(screen.queryByRole("group")).toBeNull();
    // Ni se leen los perfiles.
    expect(calls("llama_profiles_list")).toHaveLength(0);
    cleanup();
    answer = () => ({ installed: "?" });
    show("list");
    await waitFor(() => expect(calls("llama_versions")).toHaveLength(2));
    expect(screen.queryByRole("group")).toBeNull();
  });

  it("cuando ningún modelo usa ya una versión, dice lo que ocupa y dónde quitarla", async () => {
    told = { installed: [NEW, OLD], models: [model("a", "1.3.0")] };
    show("list");
    expect(Object.values(await rows())).toEqual([["Ornith | 1.3.0 | Volver a la 1.2.0"]]);
    expect(screen.getByText(/^Ningún modelo usa ya la 1\.2\.0, y ocupa 2,1 GB/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Ir a «Versiones»" }));
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("si no se puede cambiar, dice por qué y no cambia nada", async () => {
    answer = (command) => {
      if (command === "llama_versions") return told;
      throw {
        code: "versionGone",
        message: { code: "llamaVersions.error.versionGone", params: { version: "1.2.0" } },
        issues: [],
      };
    };
    show("list");
    const before = await rows();
    fireEvent.click(button("Volver a la 1.2.0: Ornith"));
    expect((await screen.findByRole("alert")).textContent).toBe(
      "No se pudo cambiar: La versión 1.2.0 de llama.cpp ya no está instalada.",
    );
    expect(await rows()).toEqual(before);
  });

  it("se vuelve a leer cuando un modelo acaba de arrancar", async () => {
    show("list");
    await rows();
    told = { ...told, models: [model("b", "1.3.0")] };
    notifyProfilesChanged();
    await waitFor(async () =>
      expect(Object.values(await rows())).toEqual([["Gemma | 1.3.0 | Volver a la 1.2.0"]]),
    );
  });

  it("en inglés, nada en español", async () => {
    show("list", "en");
    const list = await screen.findByRole("group", { name: "Which version each model uses" });
    await within(list).findByRole("button", { name: "Try 1.3.0 again: Qwen" });
    expect(spanishBits(frontText())).toEqual([]);
  });
});

describe("el aviso del chat", () => {
  it("dice qué modelo no ha pasado, una vez", async () => {
    show("notice");
    const notice = await screen.findByRole("status");
    expect(notice.textContent).toBe(
      "Qwen no arranca con llama.cpp 1.3.0, así que sigue con la 1.2.0. No tienes que hacer nada.Entendido",
    );
    fireEvent.click(within(notice).getByRole("button", { name: "Entendido" }));
    await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
    expect(calls("llama_version_seen")).toEqual([{ profileId: "llama_c" }]);
  });

  it("sin nada nuevo que contar, no sale", async () => {
    told = { ...told, models: told.models.map((one) => ({ ...one, news: false })) };
    show("notice");
    await waitFor(() => expect(calls("llama_versions")).toHaveLength(1));
    expect(screen.queryByRole("status")).toBeNull();
    expect(calls("llama_profiles_list")).toHaveLength(0);
  });

  it("en inglés, nada en español", async () => {
    show("notice", "en");
    expect((await screen.findByRole("status")).textContent).toMatch(/^Qwen does not start with/);
    expect(spanishBits(frontText())).toEqual([]);
  });
});
