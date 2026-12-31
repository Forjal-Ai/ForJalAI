/**
 * T9 · fase 2b — La pestaña «Aplicaciones»: añadir una preparada, pegarla o escribirla,
 * qué puede tocar, qué puede pedirle el modelo, y quitarla. Con la `App` real y Rust
 * imitado.
 */
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, channels } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  channels: {
    create: (_: (message: unknown) => void): { toJSON(): string } => ({ toJSON: () => "" }),
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class {
    private readonly inner: { toJSON(): string };
    constructor(onmessage: (message: unknown) => void) {
      this.inner = channels.create(onmessage);
    }
    toJSON(): string {
      return this.inner.toJSON();
    }
  },
}));

import { setPreferences } from "../../downloads/__tests__/fakeBackend";
import { ChatApp, GPT, SLOW, go } from "../../workspace/__tests__/chatAppKit";
import { CHAT_JARGON, CHAT_JARGON_EN } from "../../workspace/plainText";
import { app as appOf, foundApp, tool, type FakeApps } from "./fakeApps";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
let rust: FakeApps;
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.status = app.loaded(GPT);
  app.contextTokens = 32_768;
  rust = app.apps;
});
afterEach(() => app.close());

const button = (name: string | RegExp) =>
  screen.findByRole<HTMLButtonElement>("button", { name }, SLOW);
const press = async (name: string | RegExp) => fireEvent.click(await button(name));
const enter = async (language: "es" | "en" = "es") => {
  await app.open(language);
  await go(language === "es" ? "Habilidades" : "Skills");
  fireEvent.click(
    await screen.findByRole("tab", { name: language === "es" ? "Aplicaciones" : "Apps" }, SLOW),
  );
};
const row = async (name: string) => {
  const list = await screen.findByRole("list", { name: "Aplicaciones" }, SLOW);
  return within(list)
    .getAllByRole("listitem")
    .find((item) => within(item).queryByText(name) !== null)!;
};
const said = (text: string) => screen.findByText(text, { selector: '[role="status"]' }, SLOW);
const alert = async () => (await screen.findByRole("alert", undefined, SLOW)).textContent;
const box = (name: string) => screen.findByRole<HTMLInputElement>("checkbox", { name }, SLOW);
const field = (name: string | RegExp) =>
  screen.findByRole<HTMLInputElement>("textbox", { name }, SLOW);
const write = async (name: string | RegExp, value: string) =>
  fireEvent.change(await field(name), { target: { value } });

describe("añadir", () => {
  it("una preparada: se dice qué es, qué puede tocar, se arranca y se elige", async () => {
    rust.offers.documentos = [
      tool("read", { suggested: true, saysReadOnly: true }),
      tool("search", { suggested: true }),
      tool("inspect"),
    ];
    await enter();
    await press("Añadir «Documentos»");
    // Antes de bajar nada.
    expect(
      await screen.findByText(
        "@sylphx/anymd 8.5.19 en npm · lo publica SylphxAI · licencia MIT · 30 MB en el disco",
      ),
    ).toBeTruthy();
    expect(rust.of("app_add")).toEqual([]);
    await press("Descargarla");
    expect(await screen.findByText("Paso 1 de 2: qué puede tocar")).toBeTruthy();
    // Sin carpeta no tiene nada que leer: ni se intenta arrancar.
    const open = await button("Arrancarla y ver qué sabe hacer…");
    expect(open.disabled).toBe(true);
    expect(screen.getByText(/Dale antes una carpeta/)).toBeTruthy();
    await press("Añadir carpeta…");
    expect(await screen.findByText("C:\\Trabajo\\Contratos")).toBeTruthy();
    // Solo leer, si no se dice otra cosa.
    expect(rust.of("app_folder_add")[0]).toMatchObject({ id: "documentos", access: "read" });

    await press("Arrancarla y ver qué sabe hacer…");
    expect(await screen.findByText("Paso 2 de 2: qué puede pedirle el modelo")).toBeTruthy();
    expect(rust.of("app_open")).toEqual([{ id: "documentos", language: "es" }]);
    // Vienen marcadas las recomendadas.
    expect((await box("read")).checked).toBe(true);
    expect((await box("search")).checked).toBe(true);
    expect((await box("inspect")).checked).toBe(false);
    fireEvent.click(await box("search"));
    await press("Añadir");
    expect(await said("«Documentos» lista. Enciéndela desde el cuadro de escribir.")).toBeTruthy();
    expect(rust.of("app_choose")).toEqual([
      { id: "documentos", tools: ["read"], seen: "huella-documentos" },
    ]);
    const added = await row("Documentos");
    expect(added.textContent).toContain("Contratos, solo leer");
    expect(added.textContent).toContain("Sin Internet");
    expect(added.textContent).toContain("1 de 3 herramientas");
    expect(added.textContent).toContain("en marcha · 10 MB");
  });

  it("se ve cómo va la descarga, y se puede detener y repetir", async () => {
    rust.slow = true;
    await enter();
    await press("Añadir «Internet»");
    expect(
      await screen.findByText(/Además se baja Python.*38 MB, de github\.com/),
    ).toBeTruthy();
    await press("Descargarla");
    expect(await screen.findByText("Bajándola: 1 MB de 4 MB")).toBeTruthy();
    // Mientras baja ya se puede elegir qué puede tocar; arrancarla, no.
    expect((await button("Arrancarla y ver qué sabe hacer…")).disabled).toBe(true);
    fireEvent.click(await screen.findByRole("switch", { name: "Internet" }));
    await waitFor(() => expect(rust.of("app_change")).toEqual([{ id: "internet", change: { internet: false } }]));
    await press("Detener la instalación de «Internet»");
    expect(await screen.findByText("Detenida: no se ha instalado nada.", undefined, SLOW)).toBeTruthy();
    await press("Volver a instalar «Internet»");
    await waitFor(async () =>
      expect((await button("Arrancarla y ver qué sabe hacer…")).disabled).toBe(false),
    );
  });

  it("si se dice que no en la ventana de Windows, no pasa nada más", async () => {
    rust.list = [appOf("notas", { state: "unconfirmed", tools: [] })];
    rust.accepts = false;
    await enter();
    expect((await row("notas")).textContent).toContain("Falta confirmarla");
    await press("Seguir con «notas»");
    await press("Arrancarla y ver qué sabe hacer…");
    expect(await said("No se ha arrancado: has dicho que no.")).toBeTruthy();
    expect(screen.getByText("Paso 1 de 2: qué puede tocar")).toBeTruthy();
    await press("Seguir luego");
    expect((await row("notas")).textContent).toContain("Falta confirmarla");
  });

  it("pegada: los huecos se rellenan, las claves no se ven y se avisa de que no se conoce", async () => {
    rust.found = [
      foundApp("notas", {
        args: [
          { text: "--dir", blank: false },
          { text: "<TU_CARPETA>", blank: true },
        ],
        variables: [
          { name: "API_KEY", filled: false },
          { name: "OTRA", filled: true },
        ],
      }),
    ];
    await enter();
    await press("Añadir");
    await press(/^Pegar la de otro programa…/);
    expect((await button("Leerlo")).disabled).toBe(true);
    await write("Su configuración", '{"mcpServers":{}}');
    await press("Leerlo");
    expect(rust.of("app_read")).toEqual([{ text: '{"mcpServers":{}}' }]);
    expect(
      await screen.findByText("@x/notas 1.2.3 en npm · lo publica x · licencia MIT"),
    ).toBeTruthy();
    expect(screen.getByText(/ForJalAI no la conoce/)).toBeTruthy();
    const add = await button("Descargarla");
    expect(add.disabled).toBe(true);
    await write("Dato por rellenar: <TU_CARPETA>", "C:\\Notas");
    const key = screen.getByLabelText<HTMLInputElement>("Valor de API_KEY");
    expect(key.type).toBe("password");
    fireEvent.change(key, { target: { value: "secreta" } });
    expect(add.disabled).toBe(false);
    fireEvent.click(add);
    expect(await screen.findByText("Paso 1 de 2: qué puede tocar", undefined, SLOW)).toBeTruthy();
    expect(rust.of("app_add")).toEqual([
      {
        input: {
          kind: "found",
          index: 0,
          name: "notas",
          args: ["--dir", "C:\\Notas"],
          values: { API_KEY: "secreta" },
        },
      },
    ]);
    expect(document.body.textContent).not.toContain("secreta");
  });

  it("de varias pegadas se añade la que se quiera, y se dice por qué una no vale", async () => {
    rust.found = [
      foundApp("notas"),
      foundApp("lejos", { index: null, problem: { code: "app.config.remote", params: {} } }),
    ];
    await enter();
    await press("Añadir");
    await press(/^Pegar la de otro programa…/);
    await write("Su configuración", "x");
    await press("Leerlo");
    expect(await screen.findByText("Hay 2 aplicaciones")).toBeTruthy();
    expect(screen.getByText(/Está en Internet, no en tu equipo/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Añadir «lejos»" })).toBeNull();
    await press("Añadir «notas»");
    expect(await button("Descargarla")).toBeTruthy();
    // Y lo pegado sigue ahí al volver.
    await press("Volver");
    await press("Volver");
    expect((await field("Su configuración")).value).toBe("x");
  });

  it("a mano: el programa y sus argumentos, cada uno en su línea", async () => {
    rust.found = [foundApp("blender", { kind: "program", what: "C:\\b\\b.exe" })];
    rust.about = { ...rust.about, version: null, publisher: null, licence: null, path: "C:\\b\\b.exe" };
    await enter();
    await press("Añadir");
    await press(/^Escribirla a mano…/);
    await press("Seguir");
    expect(await alert()).toBe("Faltan el nombre o el programa.");
    await write("Nombre", "blender");
    await write("Programa", "C:\\b\\b.exe");
    await write("Con qué datos arranca", "--uno\n\n--dos con espacios");
    await write("Claves y ajustes que necesita", "CLAVE");
    await press("Seguir");
    await waitFor(() =>
      expect(rust.of("app_write")).toEqual([
        {
          name: "blender",
          program: "C:\\b\\b.exe",
          args: ["--uno", "--dos con espacios"],
          variables: ["CLAVE"],
        },
      ]),
    );
    expect(await screen.findByText("C:\\b\\b.exe")).toBeTruthy();
    // Un programa de aquí no se descarga, y no es un paquete que se pueda imitar.
    expect(screen.queryByText(/hay imitaciones/)).toBeNull();
    fireEvent.click(screen.getAllByRole("button", { name: "Añadir" }).slice(-1)[0]!);
    expect(await screen.findByText("Paso 1 de 2: qué puede tocar", undefined, SLOW)).toBeTruthy();
  });

  it("lo que Rust rechaza se dice, y se sigue donde se estaba", async () => {
    rust.fails.app_read = { code: "app.config.badJson", params: {} };
    await enter();
    await press("Añadir");
    await press(/^Pegar la de otro programa…/);
    await write("Su configuración", "{");
    await press("Leerlo");
    expect(await alert()).toContain("No se entiende");
    expect((await field("Su configuración")).value).toBe("{");
  });
});

describe("la lista", () => {
  it("dice qué toca cada una, y las que van sin encerrar se ven a la primera", async () => {
    rust.list = [
      appOf("Internet", { ready: "internet", internet: true, tools: [tool("a"), tool("b", { chosen: false })] }),
      appOf("blender", { caged: false, conversations: 2 }),
      appOf("notas", {
        folders: [
          { path: "C:\\Notas", access: "change" },
          { path: "C:\\Otras", access: "read" },
        ],
      }),
    ];
    await enter();
    const net = (await row("Internet")).textContent!;
    expect(net).toContain("Encerrada");
    expect(net).toContain("No ve tus archivos");
    expect(net).toContain("Usa Internet");
    expect(net).toContain("1 de 2 herramientas");
    const loose = (await row("blender")).textContent!;
    expect(loose).toContain("Sin encerrar");
    expect(loose).toContain("Puede ver y cambiar todo lo tuyo");
    expect(loose).toContain("encendida en 2 conversaciones");
    expect((await row("notas")).textContent).toContain("2 carpetas");
  });

  it("el interruptor las apaga todas", async () => {
    rust.list = [appOf("notas", { ramBytes: 1_048_576 })];
    await enter();
    const all = await screen.findByRole("switch", { name: "Dejar usar aplicaciones" }, SLOW);
    expect(all.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(all);
    await waitFor(() => expect(rust.of("apps_switch_all")).toEqual([{ on: false }]));
    expect(await screen.findByText(/Están apagadas/)).toBeTruthy();
    expect((await row("notas")).textContent).not.toContain("en marcha");
  });

  it("quitarla se pregunta, dice dónde está encendida y qué se borra", async () => {
    rust.list = [appOf("notas", { conversations: 1, origin: { kind: "npm", package: "n", version: "1.0.0" } })];
    await enter();
    await press("Más acciones para «notas»");
    await press("Quitar");
    const ask = await screen.findByRole("alertdialog", { name: "Quitar «notas»" });
    expect(ask.textContent).toContain("Está encendida en 1 conversación: ahí se apagará.");
    expect(ask.textContent).toContain("Se borran sus archivos y sus claves.");
    // El foco está en lo que no pierde nada.
    expect(document.activeElement?.textContent).toBe("Cancelar");
    fireEvent.click(within(ask).getByRole("button", { name: "Quitar" }));
    expect(await said("«notas» quitada.")).toBeTruthy();
    expect(rust.of("app_remove")).toEqual([{ id: "notas" }]);
  });

  it("se ve lo que ha escrito en su registro", async () => {
    rust.list = [appOf("notas")];
    rust.log = ["Escuchando…", "[clave tapada]"];
    await enter();
    await press("Más acciones para «notas»");
    await press("Ver su registro");
    expect((await screen.findByText(/Escuchando…/)).textContent).toContain("[clave tapada]");
  });

  it("si no se puede leer, se dice y se puede reintentar", async () => {
    rust.fails.apps_list = { code: "app.error.notSaved", params: { error: "x" } };
    await enter();
    expect(await screen.findByText("No se han podido leer tus aplicaciones", undefined, SLOW)).toBeTruthy();
    rust.fails = {};
    await press("Reintentar");
    expect(await screen.findByText("Da a tus modelos con qué trabajar")).toBeTruthy();
  });
});

describe("ajustar", () => {
  it("cambiar qué puede tocar obliga a confirmarla otra vez, y se dice", async () => {
    rust.list = [appOf("notas", { folders: [{ path: "C:\\Notas", access: "read" }] })];
    await enter();
    await press("Ajustar «notas»");
    expect(await screen.findByRole("heading", { name: "Qué puede pedirle el modelo" })).toBeTruthy();
    fireEvent.change(await screen.findByRole("combobox", { name: "Qué puede hacer en C:\\Notas" }), {
      target: { value: "change" },
    });
    expect(await screen.findByText(/Ha cambiado cómo arranca/)).toBeTruthy();
    expect(rust.of("app_folder_set")).toEqual([
      { id: "notas", path: "C:\\Notas", access: "change" },
    ]);
    // Hasta que se confirme no se eligen herramientas.
    expect(screen.queryByRole("heading", { name: "Qué puede pedirle el modelo" })).toBeNull();
    fireEvent.click(await screen.findByRole("radio", { name: /^Sin encerrar/ }));
    await waitFor(() =>
      expect(rust.of("app_change")).toEqual([{ id: "notas", change: { caged: false } }]),
    );
    await press("Arrancarla y ver qué sabe hacer…");
    expect(await screen.findByRole("heading", { name: "Qué puede pedirle el modelo" })).toBeTruthy();
  });

  it("la que necesita una carpeta la puede recibir también sin encerrar", async () => {
    rust.list = [appOf("Documentos", { ready: "documents", needsFolder: true, caged: false })];
    await enter();
    await press("Ajustar «Documentos»");
    expect(await button("Añadir carpeta…")).toBeTruthy();
    // Internet y «solo leer» no dicen nada de una que puede con todo.
    expect(screen.queryByRole("switch", { name: "Internet" })).toBeNull();
    await press("Añadir carpeta…");
    expect(await screen.findByText("C:\\Trabajo\\Contratos")).toBeTruthy();
    expect(screen.queryByRole("combobox", { name: /^Qué puede hacer en/ })).toBeNull();
  });

  it("una clave se guarda y no se vuelve a ver; se puede cambiar o borrar", async () => {
    rust.list = [appOf("notas", { variables: [{ name: "API_KEY", filled: false }] })];
    await enter();
    await press("Ajustar «notas»");
    fireEvent.change(await screen.findByLabelText("Valor de API_KEY"), {
      target: { value: "secreta" },
    });
    fireEvent.click(screen.getAllByRole("button", { name: "Guardar" })[0]!);
    expect(await screen.findByText("Guardada, cifrada")).toBeTruthy();
    expect(rust.of("app_key")).toEqual([{ id: "notas", name: "API_KEY", value: "secreta" }]);
    expect(document.body.innerHTML).not.toContain("secreta");
    await press("Borrarla");
    await waitFor(() => expect(rust.of("app_key")[1]).toMatchObject({ value: null }));
  });

  it("una herramienta que ha cambiado se enseña con lo que cambia, y se acepta esa", async () => {
    rust.list = [
      appOf("notas", {
        state: "changed",
        tools: [
          tool("leer"),
          tool("escribir", {
            about: "Escribe y borra\u200B.",
            changed: {
              gone: false,
              hunks: [{ oldStart: 1, newStart: 1, lines: ["-Escribe.", "+Escribe y borra."] }],
            },
          }),
          tool("vieja", { changed: { gone: true, hunks: [] } }),
        ],
      }),
    ];
    await enter();
    expect((await row("notas")).textContent).toContain("Una herramienta ha cambiado: apagada");
    await press("Ver qué cambia en «notas»");
    const tools = await screen.findByRole("list", { name: "Qué puede pedirle el modelo" });
    const [first] = within(tools).getAllByRole("listitem");
    // La que ha cambiado, la primera, con lo que no se ve marcado.
    expect(first!.textContent).toContain("Ha cambiado: esto es lo que dice ahora");
    expect(within(first!).getByTitle("Carácter que no se ve: U+200B")).toBeTruthy();
    expect(within(first!).getByRole("group", { name: /escribir/ }).textContent).toContain(
      "Escribe y borra.",
    );
    expect(within(tools).getByText("Ya no la tiene.")).toBeTruthy();
    expect((await box("vieja")).disabled).toBe(true);
    await press("Dar por bueno el cambio");
    await waitFor(() =>
      expect(rust.of("app_choose")).toEqual([
        { id: "notas", tools: ["leer", "escribir"], seen: "huella-notas" },
      ]),
    );
  });

  it("avisa si entre todas ocupan más de la cuarta parte de lo que le cabe al modelo", async () => {
    rust.list = [
      appOf("notas", { tools: [tool("poca", { tokens: 100 }), tool("mucha", { tokens: 9_000 })] }),
    ];
    await enter();
    await press("Ajustar «notas»");
    expect(await screen.findByText(/Es mucho para gpt-oss-20b-MXFP4/)).toBeTruthy();
    fireEvent.click(await box("mucha"));
    await waitFor(() => expect(screen.queryByText(/Es mucho para/)).toBeNull());
    await press("Ninguna");
    expect(await screen.findByText(/Elige al menos una/)).toBeTruthy();
    expect(screen.getAllByRole<HTMLButtonElement>("button", { name: "Guardar" }).slice(-1)[0]!.disabled).toBe(true);
  });

  it("en Avanzado se ve lo que ocupa cada una, contado por el motor, y cómo arranca", async () => {
    rust.list = [appOf("notas", { args: ["--uno"], tools: [tool("a"), tool("b")] })];
    rust.sizes = { tokens: { a: 950, b: 400 }, shared: 50 };
    setPreferences("es", "advanced");
    await enter();
    await press("Ajustar «notas»");
    expect(await screen.findByText("950 tokens")).toBeTruthy();
    // Lo que cuesta que haya alguna solo se cuenta una vez.
    expect(
      screen.getByText(
        "Elegidas 2 de 2: ocupan 1300 de los 32.768 tokens que le caben a gpt-oss-20b-MXFP4.",
      ),
    ).toBeTruthy();
    fireEvent.click(screen.getByText("Cómo arranca"));
    await write("Con qué datos arranca", "--uno\n--dos");
    fireEvent.click(screen.getAllByRole("button", { name: "Guardar" })[0]!);
    await waitFor(() =>
      expect(rust.of("app_change")).toEqual([
        { id: "notas", change: { args: ["--uno", "--dos"], variables: [] } },
      ]),
    );
  });

  it("cambiar el nombre no apaga los demás botones: el clic en «Guardar» no se pierde", async () => {
    rust.list = [appOf("notas")];
    await enter();
    await press("Ajustar «notas»");
    await write("Nombre", "Mis notas");
    const save = screen.getAllByRole<HTMLButtonElement>("button", { name: "Guardar" }).slice(-1)[0]!;
    fireEvent.blur(await field("Nombre"));
    expect(save.disabled).toBe(false);
    fireEvent.click(save);
    await waitFor(() => expect(rust.of("app_choose")).toHaveLength(1));
    expect(rust.of("app_change")).toHaveLength(1);
  });

  it("los datos que pide una herramienta también se pueden leer: el modelo los lee", async () => {
    rust.list = [appOf("notas", { tools: [{ ...tool("a"), inputs: '{ "x": "pon aquí el contrato" }' }] })];
    await enter();
    await press("Ajustar «notas»");
    expect(screen.queryByText(/pon aquí el contrato/)).toBeNull();
    await press("Ver los datos que pide");
    expect(await screen.findByText(/pon aquí el contrato/)).toBeTruthy();
  });

  it("una preparada arranca como se probó: no se ofrece cambiarlo, ni en Avanzado", async () => {
    rust.list = [appOf("Documentos", { ready: "documents", args: ["mcp"] })];
    setPreferences("es", "advanced");
    await enter();
    await press("Ajustar «Documentos»");
    expect(await screen.findByText("Qué puede tocar")).toBeTruthy();
    expect(screen.queryByText("Cómo arranca")).toBeNull();
  });

  it("se le cambia el nombre sin tener que confirmarla", async () => {
    rust.list = [appOf("notas")];
    await enter();
    await press("Ajustar «notas»");
    await write("Nombre", "Mis notas");
    fireEvent.blur(await field("Nombre"));
    expect(await screen.findByRole("heading", { name: "Ajustar «Mis notas»" })).toBeTruthy();
    expect(screen.queryByText(/Ha cambiado cómo arranca/)).toBeNull();
  });
});

describe("palabras", () => {
  it("Sencillo no habla en jerga, ni en español ni en inglés", async () => {
    rust.list = [
      appOf("Documentos", { ready: "documents", folders: [{ path: "C:\\x", access: "read" }] }),
    ];
    await enter();
    await row("Documentos");
    expect(document.querySelector("main")!.textContent).not.toMatch(CHAT_JARGON);
    await press("Ajustar «Documentos»");
    await screen.findByRole("heading", { name: "Qué puede pedirle el modelo" });
    expect(document.querySelector("main")!.textContent).not.toMatch(CHAT_JARGON);
  });

  it("en inglés, la preparada se llama en inglés", async () => {
    rust.list = [appOf("Documentos", { ready: "documents" })];
    setPreferences("en", "simple");
    await enter("en");
    expect(await screen.findByText("Documents", undefined, SLOW)).toBeTruthy();
    expect(document.querySelector("main")!.textContent).not.toMatch(CHAT_JARGON_EN);
  });
});
