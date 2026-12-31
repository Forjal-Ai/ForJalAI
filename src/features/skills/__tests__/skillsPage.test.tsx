/**
 * T9 · fase 1a — La sección Habilidades: añadir viéndola antes, escribir una, los
 * cambios de la original y quitarla. Con la `App` real y Rust imitado.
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
import { found, skill, view, type FakeSkills } from "./fakeSkills";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
let rust: FakeSkills;
beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.status = app.loaded(GPT);
  app.contextTokens = 32_768;
  rust = app.skills;
});
afterEach(() => app.close());

const press = async (name: string | RegExp) =>
  fireEvent.click(await screen.findByRole("button", { name }, SLOW));
const enter = async () => {
  await app.open();
  await go("Habilidades");
};
const field = (name: string) => screen.getByRole<HTMLInputElement>("textbox", { name });
const write = (name: string, value: string) =>
  fireEvent.change(field(name), { target: { value } });
const row = async (name: string) => {
  const list = await screen.findByRole("list", { name: "Habilidades" }, SLOW);
  return within(list)
    .getAllByRole("listitem")
    .find((item) => within(item).queryByText(name) !== null)!;
};
const said = () => screen.findByRole("status");

describe("añadir", () => {
  it("de una carpeta: se ve entera antes, y se añade justo la que se ha visto", async () => {
    rust.found = [found("legibilidad")];
    rust.views.legibilidad = view("legibilidad", {
      from: "D:\\Skills\\legibilidad",
      warnings: ["leftOut", "runs", "asksTools"],
      leftOut: 2,
      files: [
        { path: "SKILL.md", bytes: 120, text: "Haz esto\u200B", cut: false },
        { path: "scripts/medir.py", bytes: 900, text: "print('hola')", cut: false },
        { path: "logo.png", bytes: 4_000, text: null, cut: false },
      ],
      text: "Haz esto\u200B y ya",
    });
    await enter();
    await press("Añadir");
    await press("Desde una carpeta…");
    expect(await screen.findByText("Añadir «legibilidad»", undefined, SLOW)).toBeTruthy();
    expect(screen.getByText("De D:\\Skills\\legibilidad")).toBeTruthy();
    // Los avisos, lo más importante primero.
    const warnings = document.querySelectorAll(".law-skill-warnings li");
    expect([...warnings].map((item) => item.textContent)).toEqual([
      expect.stringContaining("ForJalAI no los ejecuta"),
      expect.stringContaining("Aquí no le sirve de nada"),
      expect.stringContaining("Había 2 archivos ocultos"),
    ]);
    // Lo que no se ve, marcado.
    const text = screen.getByRole("group", { name: "Lo que leerá el modelo" });
    expect(text.textContent).toBe("Haz estoU+200B y ya");
    // Todos sus archivos se pueden leer.
    fireEvent.click(screen.getByRole("tab", { name: "Archivos (3)" }));
    expect(screen.getByText("print('hola')")).toBeTruthy();
    expect(screen.getByText("No es texto: aquí no se enseña.")).toBeTruthy();
    expect(rust.of("skill_add")).toEqual([]);

    await press("Añadir");
    expect((await said()).textContent).toContain("«legibilidad» añadida");
    expect(rust.of("skill_add")).toEqual([{ fingerprint: "huella-legibilidad" }]);
    expect(within(await row("legibilidad")).getByText("Trae programas: no se ejecutan")).toBeTruthy();
    // La ruta la pone Rust: la interfaz solo dice qué clase de sitio es.
    expect(rust.of("skills_look")).toEqual([
      { place: "folder", dialogTitle: "Elige la carpeta de la habilidad", fileType: "Archivo .zip" },
    ]);
  });

  it("con varias se elige, la que no vale dice por qué, y se sigue añadiendo", async () => {
    rust.found = [
      found("acta"),
      found("rota", { problem: { code: "skill.error.noDescription", params: {} } }),
      found("abono", { known: true }),
    ];
    rust.views.acta = view("acta");
    await enter();
    await press("Añadir");
    await press("Desde un .zip…");
    expect(await screen.findByText("Hay 3 habilidades", undefined, SLOW)).toBeTruthy();
    expect(screen.getByText(/No dice cuándo usarla/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Ver «rota»" })).toBeNull();
    expect(screen.getAllByText("Ya la tienes")).toHaveLength(1);
    await press("Ver «acta»");
    await screen.findByText("Añadir «acta»", undefined, SLOW);
    await press("Añadir");
    // Vuelve a la lista de las encontradas, con esa ya añadida.
    await waitFor(() => expect(screen.getAllByText("Ya la tienes")).toHaveLength(2), SLOW);
  });

  it("si ya hay una con ese nombre, dice que la sustituye", async () => {
    rust.list = [skill("acta")];
    rust.found = [found("acta")];
    rust.views.acta = view("acta", { replaces: true });
    await enter();
    await press("Añadir");
    await press("Desde una carpeta…");
    expect(await screen.findByText("Cambiar «acta» por esta", undefined, SLOW)).toBeTruthy();
    expect(screen.getByText(/Esta la sustituye/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Sustituir la mía" })).toBeTruthy();
    await press("Cancelar");
    expect(await row("acta")).toBeTruthy();
    expect(rust.of("skill_add")).toEqual([]);
  });

  it("cancelar no dice nada; no encontrar ninguna, sí; y un fallo, su motivo", async () => {
    rust.found = null;
    await enter();
    await press("Añadir");
    await press("Desde una carpeta…");
    await waitFor(() => expect(rust.of("skills_look")).toHaveLength(1));
    await waitFor(() =>
      expect(screen.getByRole<HTMLButtonElement>("button", { name: "Añadir" }).disabled).toBe(false),
    );
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    rust.found = [];
    await press("Añadir");
    await press("Desde una carpeta…");
    expect((await screen.findByText(/Tiene que haber un archivo que se llame SKILL.md/))).toBeTruthy();
    await press("Añadir");
    await press(/Las de otros programas/);
    expect(await screen.findByText(/carpetas donde las guardan otros programas \(/)).toBeTruthy();
    rust.fails.skills_look = { code: "project.zip.unsafePath", params: {} };
    await press("Añadir");
    await press("Desde un .zip…");
    expect((await screen.findByRole("alert")).textContent).toContain("Es lo que haría uno malicioso");
  });
});

describe("escribir una", () => {
  it("desde el ejemplo, y dice si le cabe al modelo cargado", async () => {
    await enter();
    // Sin ninguna, la propia pantalla propone empezar.
    await press("Empezar con un ejemplo");
    expect(field("Nombre").value).toBe("acta-reunion");
    expect(await screen.findByText(/^Cabe de sobra en gpt-oss/, undefined, SLOW)).toBeTruthy();
    // En Sencillo no se habla de tokens.
    expect(document.querySelector(".law-skill-form")!.textContent).not.toMatch(/token/i);
    write("Nombre", "Acta Rápida");
    expect(field("Nombre").value).toBe("acta-rapida");
    write("Instrucciones", "x".repeat(20_000));
    expect(screen.getByText(/^Ocupa el 20 % de lo que le cabe a/)).toBeTruthy();
    write("Instrucciones", "x".repeat(50_000));
    expect(screen.getByText(/^Es demasiado larga para gpt-oss/)).toBeTruthy();
    write("Instrucciones", "Empieza.");
    await press("Guardar");
    expect((await said()).textContent).toBe("«acta-rapida» guardada.");
    expect(rust.of("skill_write")).toEqual([
      {
        input: {
          name: "acta-rapida",
          description: expect.stringContaining("Úsala cuando pidan un acta"),
          body: "Empieza.",
          editing: false,
        },
      },
    ]);
    expect(within(await row("acta-rapida")).getByText("Escrita aquí")).toBeTruthy();
  });

  it("en Avanzado dice los tokens", async () => {
    setPreferences("es", "advanced");
    await enter();
    await press("Empezar con un ejemplo");
    expect(await screen.findByText(/^Unos \d+ tokens\. Cabe de sobra/, undefined, SLOW)).toBeTruthy();
  });

  it("dice qué falta, cuenta las letras y no guarda", async () => {
    rust.list = [skill("acta")];
    await enter();
    await press("Escribir una");
    write("Nombre", "abono");
    write("Cuándo usarla", "x".repeat(1_025));
    expect(screen.getByText(/1025 de 1024\.$|1\.025 de 1\.024\.$/)).toBeTruthy();
    write("Instrucciones", "Haz esto");
    await press("Guardar");
    expect((await screen.findByRole("alert")).textContent).toContain("Faltan el nombre");
    expect(rust.of("skill_write")).toEqual([]);
    write("Cuándo usarla", "Hace abonos");
    expect(screen.queryByRole("alert")).toBeNull();
    // Si Rust la rechaza, lo escrito sigue ahí con el motivo.
    rust.fails.skill_write = { code: "skill.error.taken", params: {} };
    await press("Guardar");
    expect((await screen.findByRole("alert")).textContent).toContain("Ya tienes una con ese nombre");
    expect(field("Instrucciones").value).toBe("Haz esto");
  });

  it("lo que se está escribiendo sigue ahí al volver, y antes de tirarlo se pregunta", async () => {
    rust.list = [skill("acta")];
    await enter();
    await press("Escribir una");
    write("Instrucciones", "A medias");
    await go("Modelos");
    await go("Habilidades");
    expect(field("Instrucciones").value).toBe("A medias");
    await press("Cancelar");
    expect(await screen.findByRole("alertdialog", { name: "¿Tirar lo que has escrito?" })).toBeTruthy();
    await press("Seguir escribiendo");
    expect(field("Instrucciones").value).toBe("A medias");
    await press("Cancelar");
    await press("Tirarlo");
    await row("acta");
    // Sin nada escrito, «Cancelar» cierra sin más.
    await press("Escribir una");
    expect(field("Instrucciones").value).toBe("");
    await press("Cancelar");
    await row("acta");
  });

  it("cambiar una: el nombre se queda y se manda como cambio", async () => {
    rust.list = [skill("acta")];
    await enter();
    await press("Más acciones para «acta»");
    await press("Cambiarla");
    expect(await screen.findByText("Cambiar «acta»", undefined, SLOW)).toBeTruthy();
    expect(field("Nombre").disabled).toBe(true);
    expect(field("Instrucciones").value).toBe("# acta\n\nPaso uno.");
    write("Instrucciones", "Otra cosa");
    await press("Guardar");
    await row("acta");
    expect(rust.of("skill_write")[0]).toMatchObject({
      input: { name: "acta", body: "Otra cosa", editing: true },
    });
  });
});

describe("la lista", () => {
  it("cada una dice de dónde sale, cómo está y dónde está encendida", async () => {
    rust.list = [
      skill("escrita", { conversations: 2, projects: 1 }),
      skill("cambiada", {
        origin: { kind: "folder", path: "D:\\a" },
        original: "changed",
        files: ["SKILL.md", "b.md"],
      }),
      skill("ida", { origin: { kind: "zip", path: "D:\\b.zip", inside: "ida" }, original: "gone" }),
      skill("tocada", { origin: { kind: "folder", path: "D:\\c" }, original: "changed", whole: false }),
    ];
    await app.open();
    // Desde el cuadro de escribir no se comparan con los originales.
    await waitFor(() => expect(rust.of("skills_list")).not.toEqual([]), SLOW);
    expect(rust.of("skills_list").some(({ compare }) => compare)).toBe(false);
    await go("Habilidades");
    expect((await row("escrita")).textContent).toContain(
      "1 archivo · encendida en 2 conversaciones y 1 proyecto",
    );
    await screen.findByText("El original ha cambiado", undefined, SLOW);
    const changed = within(await row("cambiada"));
    expect(changed.getByText("De D:\\a · 2 archivos")).toBeTruthy();
    expect(changed.getByRole("button", { name: "Ver qué cambia en «cambiada»" })).toBeTruthy();
    expect((await row("ida")).textContent).toContain("De D:\\b.zip › ida, que ya no está ahí");
    // Tocada por fuera: eso manda sobre lo demás.
    const touched = within(await row("tocada"));
    expect(touched.getByText("Apagada: la han cambiado desde fuera")).toBeTruthy();
    expect(touched.queryByText("El original ha cambiado")).toBeNull();
  });

  it("enseña qué líneas cambian en la original y decide el usuario", async () => {
    rust.list = [
      skill("jardin", { origin: { kind: "folder", path: "D:\\jardin" }, original: "changed" }),
    ];
    rust.changes = {
      name: "jardin",
      fingerprint: "huella-nueva",
      from: "D:\\jardin",
      files: [
        {
          path: "tarifas.md",
          change: "changed",
          hunks: [{ oldStart: 1, newStart: 1, lines: ["-Hora: 1,35", "+Hora: 1,60"] }],
        },
        { path: "foto.png", change: "changed", hunks: [] },
        { path: "nuevo.md", change: "added", hunks: [{ oldStart: 0, newStart: 1, lines: ["+x"] }] },
      ],
    };
    await enter();
    await press("Ver qué cambia en «jardin»");
    expect(await screen.findByText("«jardin» ha cambiado", undefined, SLOW)).toBeTruthy();
    const rates = await screen.findByRole("article", { name: "tarifas.md" }, SLOW);
    expect(rates.textContent).toContain("Hora: 1,35");
    expect(rates.textContent).toContain("Hora: 1,60");
    expect(screen.getByRole("article", { name: "foto.png" }).textContent).toContain("no es texto");
    expect(screen.getByRole("article", { name: "nuevo.md" }).textContent).toContain("archivo nuevo");
    await press("Actualizar");
    expect((await said()).textContent).toBe("«jardin» actualizada.");
    expect(rust.of("skill_settle")).toEqual([
      { name: "jardin", fingerprint: "huella-nueva", how: "update" },
    ]);
  });

  it("quedarse con la suya lo dice, y si falla, por qué", async () => {
    rust.list = [
      skill("jardin", { origin: { kind: "folder", path: "D:\\jardin" }, original: "changed" }),
    ];
    rust.changes = {
      name: "jardin",
      fingerprint: "h",
      from: "D:\\jardin",
      files: [{ path: "a.md", change: "removed", hunks: [] }],
    };
    rust.fails.skill_settle = { code: "skill.error.changed", params: {} };
    await enter();
    await press("Ver qué cambia en «jardin»");
    await press("Dejar la mía");
    expect((await screen.findByRole("alert")).textContent).toContain("Ha cambiado mientras la mirabas");
    delete rust.fails.skill_settle;
    await press("Dejar la mía");
    expect((await said()).textContent).toContain("Te quedas con tu «jardin»");
    expect(rust.of("skill_settle").map(({ how }) => how)).toEqual(["keep", "keep"]);
  });

  it("la que han tocado por fuera se mira y se da por buena", async () => {
    rust.list = [skill("acta", { whole: false })];
    rust.views.acta = view("acta", { fingerprint: "huella-de-ahora" });
    await enter();
    await press("Mirarla: «acta»");
    expect(await screen.findByText(/Alguien ha cambiado sus archivos/, undefined, SLOW)).toBeTruthy();
    // Mientras no se dé por buena, no se cambia: se perdería lo que hay.
    expect(screen.queryByRole("button", { name: "Cambiarla" })).toBeNull();
    await press("Darla por buena");
    await said();
    expect(rust.of("skill_settle")).toEqual([
      { name: "acta", fingerprint: "huella-de-ahora", how: "accept" },
    ]);
  });

  it("quitarla pregunta, y dice dónde está encendida y si queda otra copia", async () => {
    rust.list = [
      skill("acta", { conversations: 2 }),
      skill("jardin", { origin: { kind: "folder", path: "D:\\j" }, original: "same" }),
    ];
    await enter();
    await press("Más acciones para «acta»");
    await press("Quitar");
    const ask = await screen.findByRole("alertdialog", { name: "Quitar «acta»" });
    expect(ask.textContent).toContain("Está encendida en 2 conversaciones: ahí se apagará.");
    expect(ask.textContent).toContain("no queda otra copia");
    // Un Intro de más no la quita.
    const cancel = within(ask).getByRole("button", { name: "Cancelar" });
    expect(document.activeElement).toBe(cancel);
    fireEvent.click(cancel);
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(rust.of("skill_remove")).toEqual([]);

    await press("Más acciones para «jardin»");
    fireEvent.click(within(await row("jardin")).getByRole("button", { name: "Quitar" }));
    const other = await screen.findByRole("alertdialog", { name: "Quitar «jardin»" });
    expect(other.textContent).toContain("No está encendida en ningún sitio. La original no se toca.");
    fireEvent.click(within(other).getByRole("button", { name: "Quitar" }));
    expect((await said()).textContent).toBe("«jardin» quitada.");
    expect(rust.of("skill_remove")).toEqual([{ name: "jardin" }]);
  });

  it("si no se pueden leer, dice por qué y deja reintentar", async () => {
    rust.fails.skills_list = { code: "project.error.unavailable", params: { code: "x" } };
    await enter();
    expect(await screen.findByText("No se han podido leer tus habilidades", undefined, SLOW)).toBeTruthy();
    delete rust.fails.skills_list;
    rust.list = [skill("acta")];
    await press("Reintentar");
    expect(await row("acta")).toBeTruthy();
  });
});
