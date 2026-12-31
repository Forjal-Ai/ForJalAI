/**
 * T3b · fase 5 — el archivo generado de licencias sigue al día con
 * `package-lock.json` y `Cargo.lock`. Si algo falla aquí tras cambiar una
 * dependencia: `npm run licenses`.
 */
import { describe, expect, it } from "vitest";
// @ts-expect-error sin el paquete @types/node (como en vite.config.ts)
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { loadThirdParty } from "../thirdParty";

const read = (relative: string) => readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");

interface LockEntry {
  version: string;
  license?: string;
  dev?: boolean;
  devOptional?: boolean;
}

const npmLock = Object.entries(
  (JSON.parse(read("../../../../package-lock.json")) as { packages: Record<string, LockEntry> }).packages,
)
  .filter(([path]) => path !== "")
  .map(([path, entry]) => ({ ...entry, id: `${path.split("node_modules/").pop()} ${entry.version}` }));

const cargoLock = read("../../../../src-tauri/Cargo.lock")
  .split("[[package]]")
  .slice(1)
  .map((block) => `${/name = "(.+?)"/.exec(block)?.[1]} ${/version = "(.+?)"/.exec(block)?.[1]}`)
  .filter((id) => !id.startsWith("forjalai "));

const fingerprint = (ids: string[]) =>
  createHash("sha256")
    .update([...new Set(ids)].sort().join("\n"))
    .digest("hex");

const data = await loadThirdParty();
const ids = (source: "npm" | "cargo") =>
  data.components.filter((item) => item.source === source).map((item) => `${item.name} ${item.version}`);

describe("licencias de terceros generadas desde los locks", () => {
  it("ningún lock ha cambiado desde que se generaron", () => {
    expect(data.locks).toEqual({ npm: fingerprint(npmLock.map((entry) => entry.id)), cargo: fingerprint(cargoLock) });
  });

  it("npm: exactamente los paquetes de producción, con la licencia del lock", () => {
    const production = npmLock.filter((entry) => entry.dev !== true && entry.devOptional !== true);
    expect(production.length).toBeGreaterThan(0);
    expect(ids("npm").sort()).toEqual([...new Set(production.map((entry) => entry.id))].sort());
    for (const item of data.components.filter((component) => component.source === "npm")) {
      const entry = production.find((candidate) => candidate.id === `${item.name} ${item.version}`);
      expect(item.license, item.name).toBe(entry?.license);
    }
  });

  it("Rust: cada crate está en Cargo.lock en esa versión, y están las dependencias directas", () => {
    const locked = new Set(cargoLock);
    const included = ids("cargo");
    expect(included.filter((id) => !locked.has(id))).toEqual([]);
    const names = new Set(included.map((id) => id.split(" ")[0]));
    const direct = [
      "tauri", "tauri-plugin-dialog", "serde", "serde_json", "reqwest", "windows-sys",
      "rusqlite", "nvml-wrapper", "sysinfo", "sha2", "zip", "flate2", "tar",
    ];
    expect(direct.filter((name) => !names.has(name))).toEqual([]);
    // Solo de compilación: no se distribuye.
    expect(names.has("tauri-build")).toBe(false);
  });

  it("las bibliotecas de Microsoft que lleva el instalador, con sus condiciones", () => {
    const terms = data.components
      .filter((item) => item.source === "microsoft")
      .flatMap((item) => item.texts.map((index) => data.texts[index]));
    expect(terms).toEqual([expect.stringContaining("Copyright (c) Microsoft Corporation")]);
    const included = read("../../../../scripts/installer.mjs").match(/[\w]+\.dll/g) ?? [];
    expect(included.length).toBe(3);
    expect(included.filter((name) => !terms[0]?.includes(name))).toEqual([]);
  });

  it("cada componente declara su licencia y trae su texto; los que no, son los conocidos", () => {
    const without: string[] = [];
    const used = new Set<number>();
    for (const item of data.components) {
      expect(item.license.trim(), item.name).not.toBe("");
      expect(item.repository, item.name).toMatch(/^https?:\/\//);
      if (item.texts.length === 0) without.push(item.name);
      for (const index of item.texts) {
        used.add(index);
        expect(data.texts[index], `${item.name} → ${index}`).toBeTruthy();
      }
    }
    expect(without.sort()).toEqual([
      // Dos versiones: la que usa Tauri y la que trae el lector de PDF (T13).
      "alloc-stdlib",
      "alloc-stdlib",
      "selectors",
      "webview2-com",
      "webview2-com-macros",
      "webview2-com-sys",
    ]);
    expect(used.size).toBe(data.texts.length);
    for (const text of data.texts) expect(text).not.toContain("�");
  });
});
