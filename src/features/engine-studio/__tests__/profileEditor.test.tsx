/**
 * Pestaña «Perfiles» (T6): la lista y, solo al crear o editar uno, su editor;
 * y el formulario de Strata. El motor se elige arriba, en el panel. El de Basalt tiene sus pruebas en
 * `engineStudio.test.tsx` y `engineContractsEn.test.tsx`.
 */
import { StrictMode } from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, openMock } = vi.hoisted(() => ({ invokeMock: vi.fn(), openMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: openMock }));

import { I18nProvider } from "../../../i18n/I18nProvider";
import { frontText, spanishBits } from "../../../i18n/__tests__/englishKit";
import checkGolden from "../../../lib/__tests__/fixtures/strata_profile_check.golden.json";
import factsGolden from "../../../lib/__tests__/fixtures/system_facts_get.golden.json";
import tuningGolden from "../../../lib/__tests__/fixtures/tuning_options.golden.json";
import profilesGolden from "../../../lib/__tests__/fixtures/profiles_list.golden.json";
import scanGolden from "../../../lib/__tests__/fixtures/strata_models_scan.golden.json";
import { PreferencesProvider } from "../../../lib/preferences";
import type { StrataProfileDto } from "../../../lib/strataService";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import type { LastLaunchEngine } from "../../../lib/lastLaunch";
import { EngineProfiles } from "../EngineProfiles";

const [GOOD, NO_CONTEXT, UNREADABLE, READS_DISK] = checkGolden;
const MODEL = scanGolden.runConfigs[0]!;
const STORED = profilesGolden.strata[0]!;

const install = (version: string, source = "appInstallation") => ({
  id: `strata-${version}`,
  engineId: "strata",
  exePath: `C:\\app\\engines\\strata\\${version}\\bin\\strata.cmd`,
  version,
  versionBasis: "known",
  platform: "windows",
  verification: "exeExists",
  compatibility: "unknown",
  source,
});

let profiles: (typeof STORED)[];
let basalt: typeof profilesGolden.basalt;
let check: (installRoot: string, runConfig: string, tuning: Record<string, unknown>) => unknown;
let basaltOptions: (modelPath: string) => unknown;

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});
beforeEach(() => {
  localStorage.clear();
  profiles = [];
  basalt = profilesGolden.basalt;
  check = (_, runConfig) => (runConfig === "" ? { config: null, tuning: [], issues: [] } : GOOD);
  basaltOptions = () => tuningGolden.basalt.unknown;
  openMock.mockReset();
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    const store = (profile: StrataProfileDto) => {
      const saved = { ...STORED, profile: { ...profile, id: profile.id || "nuevo" } };
      profiles = [...profiles.filter((item) => item.profile.id !== saved.profile.id), saved];
      return saved;
    };
    switch (command) {
      case "profiles_list":
        return basalt;
      case "profiles_delete":
        basalt = basalt.filter((item) => item.profile.id !== args?.id);
        return null;
      case "profiles_validate":
        return { ok: true, issues: [] };
      case "profiles_update":
        return { ...basalt[0], profile: args?.profile };
      case "paths_check":
        return [];
      case "strata_profiles_list":
        return profiles;
      case "strata_profiles_create":
      case "strata_profiles_update":
        return store(args?.profile as StrataProfileDto);
      case "strata_profiles_delete":
        profiles = profiles.filter((item) => item.profile.id !== args?.id);
        return null;
      case "strata_profile_check":
        return check(
          String(args?.installRoot),
          String(args?.runConfig),
          args?.tuning as Record<string, unknown>,
        );
      case "basalt_tuning_options":
        return basaltOptions(String(args?.modelPath));
      case "system_facts_get":
        return factsGolden[0];
      case "strata_models_scan":
        return scanGolden;
      case "engine_installations_scan":
        return {
          installations: [install("0.2.9"), install("0.2.34"), install("9.9.9", "userDirectory")],
          warnings: [],
          scannedAtMs: 1,
          truncated: false,
        };
      default:
        throw new Error(`sin guion: ${command}`);
    }
  });
});
afterEach(cleanup);

const calls = (command: string) =>
  invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const combo = (name: string) => screen.findByRole("combobox", { name }) as Promise<HTMLSelectElement>;
const choose = async (name: string, value: string) =>
  fireEvent.change(await combo(name), { target: { value } });
const type = (name: string | RegExp, value: string) =>
  fireEvent.change(screen.getByRole("textbox", { name }), { target: { value } });
const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

function Page({ engine }: { engine: LastLaunchEngine }) {
  return (
    <StrictMode>
      <PreferencesProvider>
        <I18nProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <EngineProfiles engine={engine} />
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </I18nProvider>
      </PreferencesProvider>
    </StrictMode>
  );
}

/** Monta la pestaña y devuelve cómo cambiar de motor desde arriba. */
function mountList(language = "es"): (engine: LastLaunchEngine) => void {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ language, userMode: "advanced" }));
  const { rerender } = render(<Page engine="strata" />);
  return (engine) => rerender(<Page engine={engine} />);
}

/** Con el editor abierto: el primer perfil guardado o, si no hay, uno nuevo. */
async function mount(): Promise<void> {
  mountList();
  if (profiles.length === 0) fireEvent.click(await screen.findByRole("button", { name: "Nuevo perfil" }));
  else await editFirst();
}

async function editFirst(): Promise<void> {
  fireEvent.click((await screen.findAllByRole("button", { name: /UD-Q4_K_XL/ }))[0]!);
  press("Editar…");
}

describe("la lista y el editor se turnan", () => {
  it("el editor solo aparece al pedirlo, en lugar de la lista, y se vuelve con un botón", async () => {
    profiles = [STORED];
    mountList();
    await screen.findByRole("button", { name: /UD-Q4_K_XL/ });
    expect(screen.queryByText("Crear o editar un perfil")).toBeNull();
    await editFirst();
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(STORED.profile.id));
    expect(screen.queryByRole("region", { name: "Creados por la app" })).toBeNull();
    // El foco pasa a lo que aparece, en los dos sentidos.
    expect(document.activeElement?.contains(screen.getByText("Crear o editar un perfil"))).toBe(true);
    press("Volver a los perfiles");
    expect(screen.getByRole("region", { name: "Creados por la app" })).toBeTruthy();
    expect(screen.queryByRole("combobox", { name: "Perfil" })).toBeNull();
    expect(document.activeElement?.contains(screen.getByText("Perfiles guardados"))).toBe(true);
  });

  it("«Editar…» abre el perfil de esa línea, no el primero", async () => {
    const second = { ...STORED, createdAtMs: STORED.createdAtMs + 1, profile: { ...STORED.profile, id: "dos", name: "Dos" } };
    profiles = [STORED, second];
    mountList();
    const lines = await screen.findAllByRole("button", { name: /UD-Q4_K_XL/ });
    fireEvent.click(lines[1]!);
    press("Editar…");
    await waitFor(async () => expect((await combo("Perfil")).value).toBe("dos"));
    // Y al volver y pedir el otro, cambia.
    press("Volver a los perfiles");
    fireEvent.click(screen.getAllByRole("button", { name: /UD-Q4_K_XL/ })[0]!);
    press("Editar…");
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(STORED.profile.id));
  });

  it("lo escrito a medias sigue ahí al volver a la lista o mirar otro motor, y la lista lo avisa", async () => {
    const look = mountList();
    fireEvent.click(await screen.findByRole("button", { name: "Nuevo perfil" }));
    await combo("Instalación de Strata");
    type(/^Nombre del perfil/, "A medias");
    look("basalt");
    // El otro motor enseña su lista, sin aviso ajeno.
    expect(await screen.findByText(/Configuraciones de arranque de Basalt/)).toBeTruthy();
    expect(screen.queryByText("Tienes cambios sin guardar en un perfil.")).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "Nuevo perfil" }));
    expect(await screen.findByRole("textbox", { name: "Ejecutable del motor (basalt.exe)" })).toBeTruthy();
    look("strata");
    expect(screen.queryByRole("textbox", { name: "Ejecutable del motor (basalt.exe)" })).toBeNull();
    press("Volver a los perfiles");
    expect(screen.getByText("Tienes cambios sin guardar en un perfil.")).toBeTruthy();
    press("Seguir editando");
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: /^Nombre del perfil/ }).value).toBe("A medias");
  });

  it("pedir otro perfil con cambios sin guardar pregunta antes", async () => {
    profiles = [STORED];
    await mount();
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(STORED.profile.id));
    type(/^Nombre del perfil/, "Cambiado");
    press("Volver a los perfiles");
    press("Añadir motor o modelo externo…");
    expect(await screen.findByText("Tienes cambios sin guardar en el perfil actual.")).toBeTruthy();
    expect((await combo("Perfil")).value).toBe(STORED.profile.id);
    press("Descartar cambios");
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(""));
  });

  it("«Añadir motor o modelo externo…» abre uno nuevo del motor elegido", async () => {
    profiles = [STORED];
    mountList();
    fireEvent.click(await screen.findByRole("button", { name: "Añadir motor o modelo externo…" }));
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(""));
    expect(await combo("Instalación de Strata")).toBeTruthy();
    expect(document.activeElement?.className).toBe("law-profiles__anchor");
  });

  it("un perfil de Basalt borrado en la lista no se queda en su editor", async () => {
    const look = mountList();
    look("basalt");
    const [stored] = basalt;
    fireEvent.click((await screen.findAllByRole("button", { name: /tokens · Basalt/ }))[0]!);
    press("Editar…");
    await waitFor(async () => expect((await combo("Perfil")).value).not.toBe(""));
    const opened = (await combo("Perfil")).value;
    expect(basalt.map((item) => item.profile.id)).toContain(opened);
    press("Volver a los perfiles");
    press("Eliminar…");
    press("Sí, eliminar");
    await waitFor(() => expect(calls("profiles_delete")).toEqual([{ id: opened }]));
    fireEvent.click(await screen.findByRole("button", { name: "Nuevo perfil" }));
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(""));
    expect([...(await combo("Perfil")).options].map((option) => option.value)).not.toContain(opened);
    expect(stored).toBeTruthy();
  });
});

describe("perfil de Strata", () => {
  it("se crea con lo que hay en el equipo: la instalación más nueva y un modelo preparado", async () => {
    await mount();
    const engineFolder = await combo("Instalación de Strata");
    // Solo las de la app; las de fuera, con «Otra carpeta…».
    expect([...engineFolder.options].map((option) => option.text)).toEqual([
      "0.2.34, instalada por ForJalAI",
      "0.2.9, instalada por ForJalAI",
      "Otra carpeta…",
    ]);
    expect(engineFolder.value).toBe("C:\\app\\engines\\strata\\0.2.34");
    await choose("Modelo", MODEL.path);
    // Modelo y contexto salen del archivo, no se preguntan.
    expect(await screen.findByText(/Inkling-2-Mini SQ-10 · 32\.768 tokens de contexto/)).toBeTruthy();
    type(/^Puerto/, "8123");
    press("Crear");
    await waitFor(() => expect(calls("strata_profiles_create")).toHaveLength(1));
    expect(calls("strata_profiles_create")[0]).toEqual({
      profile: {
        id: "",
        // Sin nombre: el del modelo.
        name: "Inkling-2-Mini SQ-10",
        installRoot: "C:\\app\\engines\\strata\\0.2.34",
        runConfig: MODEL.path,
        family: "inkling-2-mini",
        model: "SQ-10",
        contextTokens: 32_768,
        port: 8123,
      },
    });
    // Queda abierto, guardado, y sale en la lista de perfiles.
    await waitFor(async () => expect((await combo("Perfil")).value).toBe("nuevo"));
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Guardar" }).disabled).toBe(true);
    press("Volver a los perfiles");
    const own = screen.getByRole("region", { name: "Creados por la app" });
    await waitFor(() => expect(within(own).getAllByRole("listitem")).toHaveLength(1));
  });

  it("motor y modelo de fuera: se buscan a mano y cada campo dice qué falla", async () => {
    check = (installRoot, runConfig) => (runConfig === "" && installRoot === "" ? { config: null, tuning: [], issues: [] } : NO_CONTEXT);
    await mount();
    await choose("Instalación de Strata", "other");
    await choose("Modelo", "other");
    openMock.mockResolvedValueOnce("D:\\mi strata").mockResolvedValueOnce("D:\\modelos\\x.json");
    const browse = screen.getAllByRole("button", { name: /Buscar/ });
    fireEvent.click(browse[0]!);
    await waitFor(() => expect(screen.getByDisplayValue("D:\\mi strata")).toBeTruthy());
    fireEvent.click(browse[1]!);
    await waitFor(() => expect(screen.getByDisplayValue("D:\\modelos\\x.json")).toBeTruthy());
    // Una carpeta y un archivo .json.
    expect(openMock.mock.calls[0]![0]).toMatchObject({ directory: true, filters: undefined });
    expect(openMock.mock.calls[1]![0]).toMatchObject({
      directory: false,
      filters: [{ extensions: ["json"] }, { extensions: ["*"] }],
    });
    expect(await screen.findByText(/no es una instalación completa de Strata/)).toBeTruthy();
    expect(await screen.findByText(/no dice con cuánto contexto/)).toBeTruthy();
    // Sin modelo legible no se guarda nada.
    press("Crear");
    expect(await screen.findByText("Elige un modelo para guardar el perfil.")).toBeTruthy();
    expect(calls("strata_profiles_create")).toHaveLength(0);
  });

  it("uno que se va a leer del disco se avisa en su campo, sin darlo por malo, y se guarda (decisión 199)", async () => {
    check = (installRoot, runConfig) =>
      runConfig === "" && installRoot === "" ? { config: null, tuning: [], issues: [] } : READS_DISK;
    await mount();
    await choose("Modelo", "other");
    openMock.mockResolvedValueOnce("D:\\modelos\\x.json");
    fireEvent.click(screen.getByRole("button", { name: /Buscar/ }));
    expect(await screen.findByText(/casi todo se leerá del disco mientras escribe/)).toBeTruthy();
    expect(screen.getByDisplayValue("D:\\modelos\\x.json").className).not.toContain("invalid");
    expect(screen.queryByRole("alert")).toBeNull();
    press("Crear");
    await waitFor(() => expect(calls("strata_profiles_create")).toHaveLength(1));
  });

  it("un modelo que no está en el catálogo se guarda, pero se avisa", async () => {
    check = (_, runConfig) =>
      runConfig === ""
        ? { config: null, tuning: [], issues: [] }
        : { config: { ...GOOD!.config, label: null, family: "raro", model: "mi-modelo" }, tuning: [], issues: [] };
    await mount();
    await choose("Modelo", MODEL.path);
    expect(await screen.findByText(/no puede decirte si cabe en tu equipo/)).toBeTruthy();
    press("Crear");
    await waitFor(() => expect(calls("strata_profiles_create")).toHaveLength(1));
    expect(calls("strata_profiles_create")[0]).toMatchObject({
      profile: { name: "mi-modelo", family: "raro", model: "mi-modelo" },
    });
  });

  it("se edita el guardado; si su archivo no se puede leer, conserva modelo y contexto", async () => {
    profiles = [STORED];
    check = () => UNREADABLE;
    await mount();
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(STORED.profile.id));
    type(/^Nombre del perfil/, "Otro nombre");
    press("Guardar");
    await waitFor(() => expect(calls("strata_profiles_update")).toHaveLength(1));
    expect(calls("strata_profiles_update")[0]).toEqual({ profile: { ...STORED.profile, name: "Otro nombre" } });
    expect(calls("strata_profiles_create")).toHaveLength(0);
  });

  // Con uno por debajo de 1024, ForJalAI no podría hablar con el motor.
  it.each(["70000", "80", "1023"])("un puerto imposible (%s) no llega a guardarse", async (port) => {
    await mount();
    await choose("Modelo", MODEL.path);
    type(/^Puerto/, port);
    press("Crear");
    expect(await screen.findByText(/Entre 1024 y 65535\./, { selector: "[role=alert]" })).toBeTruthy();
    expect(calls("strata_profiles_create")).toHaveLength(0);
  });

  it("con cambios sin guardar pregunta antes de cambiar, y guarda o descarta", async () => {
    profiles = [STORED, { ...STORED, profile: { ...STORED.profile, id: "dos", name: "Dos" } }];
    await mount();
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(STORED.profile.id));
    type(/^Nombre del perfil/, "Cambiado");
    await choose("Perfil", "dos");
    expect(screen.getByText("Tienes cambios sin guardar en el perfil actual.")).toBeTruthy();
    press("Guardar y cambiar");
    await waitFor(async () => expect((await combo("Perfil")).value).toBe("dos"));
    expect(calls("strata_profiles_update")).toEqual([{ profile: expect.objectContaining({ name: "Cambiado" }) }]);
    type(/^Nombre del perfil/, "Nada");
    await choose("Perfil", STORED.profile.id);
    press("Descartar cambios");
    await waitFor(() =>
      expect(screen.getByRole<HTMLInputElement>("textbox", { name: /^Nombre del perfil/ }).value).toBe("Cambiado"),
    );
    expect(calls("strata_profiles_update")).toHaveLength(1);
  });

  it("se elimina solo tras confirmar", async () => {
    profiles = [STORED];
    await mount();
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(STORED.profile.id));
    press("Eliminar");
    expect(calls("strata_profiles_delete")).toHaveLength(0);
    press("Sí, eliminar");
    await waitFor(() => expect(calls("strata_profiles_delete")).toEqual([{ id: STORED.profile.id }]));
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(""));
  });

  it("borrado desde la lista de perfiles, el editor no se queda con él", async () => {
    profiles = [STORED];
    await mount();
    await waitFor(async () => expect((await combo("Perfil")).value).toBe(STORED.profile.id));
    press("Volver a los perfiles");
    const own = screen.getByRole("region", { name: "Creados por la app" });
    fireEvent.click(within(own).getByRole("button", { name: "Eliminar…" }));
    fireEvent.click(within(own).getByRole("button", { name: "Sí, eliminar" }));
    await waitFor(() => expect(calls("strata_profiles_delete")).toHaveLength(1));
    press("Nuevo perfil");
    // Uno nuevo en blanco, no el borrado sin su opción en la lista.
    await waitFor(() => expect(screen.getByRole("button", { name: "Crear" })).toBeTruthy());
    expect(screen.queryByText(STORED.profile.id, { selector: "code" })).toBeNull();
  });

  it("la lista avisa de los archivos que faltan también en los de Strata", async () => {
    profiles = [{ ...STORED, origin: "external" }];
    check = () => UNREADABLE;
    mountList();
    const external = await screen.findByRole("region", { name: "Externos" });
    fireEvent.click(await within(external).findByRole("button", { name: /UD-Q4_K_XL/ }));
    expect((await within(external).findByRole("alert")).textContent).toContain("no se puede leer este archivo");
  });

  it("en inglés no queda español", async () => {
    profiles = [];
    check = () => NO_CONTEXT;
    mountList("en");
    fireEvent.click(await screen.findByRole("button", { name: "New profile" }));
    await choose("Strata installation", "other");
    await choose("Model", "other");
    await screen.findByText(/is not a complete Strata installation/);
    expect(spanishBits(frontText(NO_CONTEXT, scanGolden))).toEqual([]);
  });
});

describe("ajustes finos", () => {
  /** Lo que se guardó en el último perfil de Strata. */
  const saved = async (command: string) => {
    await waitFor(() => expect(calls(command)).toHaveLength(1));
    return (calls(command)[0] as { profile: Record<string, unknown> }).profile;
  };

  it("Strata: contexto, expertos, precisión y tarjetas se eligen con clics y van en el perfil", async () => {
    profiles = [STORED];
    await mount();
    // Todo en automático, y dice lo que usa hoy.
    const store = await combo("Dónde viven los expertos");
    expect(store.value).toBe("");
    expect(screen.getByRole("textbox", { name: /^Expertos en la tarjeta/ }).getAttribute("placeholder")).toBe(
      "Automático · ahora 6,38",
    );
    fireEvent.click(screen.getByRole("button", { name: "64K" }));
    await choose("Precisión de la memoria del contexto", "fp8");
    await choose("Dónde viven los expertos", "ramSsd");
    expect(screen.getByText(/Permite modelos más grandes que tu memoria/)).toBeTruthy();
    type(/^Expertos en la memoria \(RAM\)/, "2,5");
    // Las tarjetas se marcan; la primera marcada es la principal.
    fireEvent.click(await screen.findByRole("checkbox", { name: /^Tarjeta 1/ }));
    fireEvent.click(screen.getByRole("checkbox", { name: /^Tarjeta 0/ }));
    expect(screen.getByRole("checkbox", { name: /^Tarjeta 1.*\(principal\)/ })).toBeTruthy();
    expect(screen.getByText("5 ajustes fijados")).toBeTruthy();
    press("Guardar");
    expect((await saved("strata_profiles_update")).tuning).toEqual({
      cards: [1, 0],
      expertRamGb: 2.5,
      expertStore: "ramSsd",
      kv: "fp8",
      maxContext: 65_536,
    });
    // Rust comprobó los ajustes con el archivo antes de guardar.
    await waitFor(() =>
      expect(calls("strata_profile_check").some((args) => (args as { tuning: object }).tuning !== undefined)).toBe(true),
    );
  });

  it("Strata: sin RAM para expertos desaparece su cifra, y «automático» lo deja como estaba", async () => {
    profiles = [{ ...STORED, profile: { ...STORED.profile, tuning: { expertRamGb: 6, kv: "fp8" } } as typeof STORED.profile }];
    await mount();
    expect(await screen.findByDisplayValue("6")).toBeTruthy();
    await choose("Dónde viven los expertos", "gpuSsd");
    expect(screen.queryByRole("textbox", { name: /^Expertos en la memoria/ })).toBeNull();
    press("Volver todo a automático");
    expect((await combo("Dónde viven los expertos")).value).toBe("");
    press("Guardar");
    expect("tuning" in (await saved("strata_profiles_update"))).toBe(false);
  });

  it("Strata: el error de Rust sale junto a su ajuste", async () => {
    profiles = [STORED];
    check = (_, __, tuning) => ({
      ...GOOD,
      issues:
        tuning.maxContext === 5
          ? [
              {
                field: "tuning.maxContext",
                code: "tuningInvalid",
                message: { code: "tuning.issue.outOfRange", params: { minimum: 8192, maximum: 524288 } },
                severity: "error",
              },
            ]
          : [],
    });
    await mount();
    await combo("Dónde viven los expertos");
    type(/^Contexto/, "5");
    expect(await screen.findByText(/Tiene que estar entre 8192 y 524\.288/)).toBeTruthy();
  });

  it("Strata: un modelo sin tabla lo dice en vez de ofrecer ajustes", async () => {
    profiles = [STORED];
    check = () => ({ ...GOOD, tuning: [] });
    await mount();
    expect(await screen.findByText(/todavía no conoce los ajustes de este modelo/)).toBeTruthy();
  });

  it("Strata: con otro modelo se quedan solo los ajustes que admite", async () => {
    profiles = [
      { ...STORED, profile: { ...STORED.profile, tuning: { expertVramGb: 4, kv: "fp8" } } as typeof STORED.profile },
    ];
    check = () => ({ ...GOOD, tuning: tuningGolden.strata.qwen35moe });
    await mount();
    expect(await screen.findByText("1 ajuste fijado")).toBeTruthy();
    press("Guardar");
    expect((await saved("strata_profiles_update")).tuning).toEqual({ kv: "fp8" });
  });

  /** Abre el primer perfil de Basalt con los avanzados a la vista. */
  const openBasalt = async (options: unknown, change: Record<string, unknown> = {}) => {
    basaltOptions = () => options;
    basalt = [{ ...basalt[0]!, profile: { ...basalt[0]!.profile, ...change } }] as typeof basalt;
    localStorage.setItem("law.preferences.v1", JSON.stringify({ language: "es", userMode: "advanced" }));
    render(<Page engine="basalt" />);
    fireEvent.click(await screen.findByRole("button", { name: /tokens · Basalt/ }));
    press("Editar…");
    fireEvent.click(await screen.findByRole("switch", { name: /Parámetros avanzados/ }));
    await screen.findByText("Ajustes del modelo");
  };

  it("Basalt: «Expertos residentes» pasa a ser una opción de dónde viven los expertos", async () => {
    await openBasalt(tuningGolden.basalt["qwen38-flash-next"], { residentExperts: true, kv: "fp8" });
    expect(screen.queryByRole("switch", { name: /Expertos residentes/ })).toBeNull();
    expect((await combo("Dónde viven los expertos")).value).toBe("resident");
    // Su formato de caché no es de los de este modelo: se avisa, sin cambiarlo.
    expect(screen.getByText(/no menciona este formato/)).toBeTruthy();
    await choose("Dónde viven los expertos", "mapped");
    fireEvent.click(screen.getByRole("switch", { name: /Recordar los expertos más usados/ }));
    press("Guardar");
    expect(await saved("profiles_update")).toMatchObject({
      residentExperts: false,
      kv: "fp8",
      tuning: { expertStore: "mapped", learnExperts: true },
    });
  });

  it("Basalt: sin reconocer el modelo solo salen los ajustes que admite cualquiera", async () => {
    await openBasalt(tuningGolden.basalt.unknown);
    expect(screen.getByRole("switch", { name: /Expertos residentes/ })).toBeTruthy();
    expect(screen.queryByRole("combobox", { name: "Dónde viven los expertos" })).toBeNull();
    expect(screen.getByRole("textbox", { name: /^Descansar si no se usa/ })).toBeTruthy();
  });

  it("Basalt: con otro modelo se quedan solo los ajustes que admite", async () => {
    await openBasalt(tuningGolden.basalt.unknown, { tuning: { expertStore: "mapped", spec: 4 } });
    expect(await screen.findByText("Sin guardar")).toBeTruthy();
    press("Guardar");
    expect((await saved("profiles_update")).tuning).toEqual({ spec: 4 });
  });
});
