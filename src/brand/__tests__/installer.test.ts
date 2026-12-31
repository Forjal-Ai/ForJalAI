/** Lo del instalador y de la primera vez que se abre que nadie echaría en falta hasta publicarlo (T16). */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const read = (relative: string) => readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");
const HOOKS = "../../../src-tauri/installer/hooks.nsh";
const conf = JSON.parse(read("../../../src-tauri/tauri.conf.json")) as {
  version: string;
  app: { windows: Record<string, unknown>[] };
  bundle: { windows: Record<string, unknown> };
};

describe("la ventana y el instalador (T16)", () => {
  it("la versión es la misma en los tres sitios: olvidar uno haría ofrecer sin fin la que ya está puesta", () => {
    const { version } = JSON.parse(read("../../../package.json")) as { version: string };
    expect(conf.version).toBe(version);
    expect(/^version = "([^"]+)"/m.exec(read("../../../src-tauri/Cargo.toml"))![1]).toBe(version);
  });

  it("en una pantalla pequeña la ventana cabe entera, por encima de la barra de tareas", () => {
    expect(conf.app.windows[0]).toMatchObject({ preventOverflow: true, center: true });
  });

  it("WebView2 la pone el guion de ForJalAI, no el de Tauri, y antes de copiar nada", () => {
    expect(conf.bundle.windows.webviewInstallMode).toEqual({ type: "skip" });
    expect(read(HOOKS)).toMatch(/!macro NSIS_HOOK_PREINSTALL[\s\S]*Call ForjalFindWebview[\s\S]*!macroend/);
  });

  it("una WebView2 desinstalada, que deja apuntado «0.0.0.0», cuenta como que falta", () => {
    const find = /Function ForjalFindWebview([\s\S]*?)FunctionEnd/.exec(read(HOOKS))![1];
    expect(find.match(/\$\{If\} \$0 == ""\s+\$\{OrIf\} \$0 == "0\.0\.0\.0"/g)).toHaveLength(2);
  });

  it("todos los textos propios están en los dos idiomas", () => {
    const hooks = read(HOOKS);
    const used = new Set([...hooks.matchAll(/\$\((forjal\w+)\)/g)].map((found) => found[1]));
    expect(used.size).toBeGreaterThan(10);
    for (const language of ["Spanish", "English"]) {
      const texts = read(HOOKS.replace("hooks", language));
      const missing = [...used].filter((name) => !texts.includes(`LangString ${name} `));
      expect(missing, language).toEqual([]);
    }
  });
});
