/** T10 · fase 1 — Los permisos de un proyecto que serializa Rust pasan las comprobaciones de la
 *  interfaz, y lo que no tiene esa forma, no. */
import { describe, expect, it } from "vitest";
import { isAbilities, isPackages } from "../projects";
import golden from "./fixtures/project_abilities.golden.json";
import packages from "./fixtures/project_packages.golden.json";

describe("los permisos de un proyecto", () => {
  it("lo que serializa Rust se entiende entero", () => {
    expect(golden).toHaveLength(2);
    expect(golden.every(isAbilities)).toBe(true);
  });

  it("lo que no tiene esa forma no se usa", () => {
    const [good] = golden;
    const language = good!.languages[0]!;
    for (const change of [
      { write: 1 },
      { canWrite: undefined },
      { languages: [{ ...language, id: "ruby" }] },
      { languages: [{ ...language, downloadBytes: 0.5 }] },
      { adding: { id: "python", received: "23", total: 46 } },
      { problem: "no hay sitio" },
    ]) {
      expect(isAbilities({ ...good, ...change })).toBe(false);
    }
  });
});

describe("los paquetes de un proyecto (T10, fase 2)", () => {
  it("lo que serializa Rust se entiende entero", () => {
    expect(packages).toHaveLength(3);
    expect(packages.every(isPackages)).toBe(true);
  });

  it("lo que no tiene esa forma no se usa", () => {
    for (const change of [
      { asked: "2" },
      { names: [1] },
      { manager: undefined },
      { canInstall: null },
      { working: { stage: "otra", done: 1, total: 1 } },
      { problem: "no hay sitio" },
    ]) {
      expect(isPackages({ ...packages[0], ...change })).toBe(false);
    }
  });
});
