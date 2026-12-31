/** Recargar la ventana deja el chat inservible: ni sus teclas ni el menú que lo ofrece (T16). */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { installReloadGuard } from "../reloadGuard";

let remove: () => void;
beforeEach(() => {
  document.body.innerHTML = `<main><p>Hola, mundo</p><textarea></textarea><input><img alt=""></main>`;
  remove = installReloadGuard(window);
});
afterEach(() => {
  remove();
  window.getSelection()?.removeAllRanges();
  document.body.innerHTML = "";
});

/** `true` = llega al navegador. */
const press = (key: string, options: KeyboardEventInit = {}) =>
  document.body.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options }));
const rightClick = (selector: string) =>
  document.querySelector(selector)!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));

describe("recargar la ventana", () => {
  it("F5 y Ctrl+R no llegan al navegador, tampoco con mayúsculas o con Ctrl", () => {
    expect(press("F5")).toBe(false);
    expect(press("F5", { ctrlKey: true })).toBe(false);
    expect(press("r", { ctrlKey: true })).toBe(false);
    expect(press("R", { ctrlKey: true, shiftKey: true })).toBe(false);
  });

  it("aunque una pantalla se quede las teclas", () => {
    const keep = (event: Event) => event.stopPropagation();
    document.body.addEventListener("keydown", keep);
    expect(press("F5")).toBe(false);
    document.body.removeEventListener("keydown", keep);
  });

  it("las demás teclas, sí: escribir una erre, copiar, buscar", () => {
    expect(press("r")).toBe(true);
    expect(press("c", { ctrlKey: true })).toBe(true);
    expect(press("f", { ctrlKey: true })).toBe(true);
    expect(press("F6")).toBe(true);
  });

  it("el menú del botón derecho sale donde sirve: al escribir, sobre lo seleccionado o en una imagen", () => {
    expect(rightClick("main")).toBe(false);
    expect(rightClick("p")).toBe(false);
    for (const place of ["textarea", "input", "img"]) expect(rightClick(place), place).toBe(true);
    window.getSelection()!.selectAllChildren(document.querySelector("p")!);
    expect(rightClick("p")).toBe(true);
  });

  it("está puesto en la aplicación", () => {
    const relative = "../../main.tsx";
    const main = readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
    expect(main).toContain("installReloadGuard(window);");
  });
});
