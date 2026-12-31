/**
 * Dónde donar: el botón de GitHub y los README llevan a la misma página que «Donar» en la app.
 */
import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { PROJECT_LINKS } from "../projectLinks";

const read = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8");

describe("la página de donar", () => {
  it("es la misma en el botón de GitHub", () => {
    const [, address] = /^custom: \["([^"]+)"\]\r?$/m.exec(read("../../../../.github/FUNDING.yml")) ?? [];
    expect(address).toBe(PROJECT_LINKS.donations);
  });

  it.each(["README.md", "README.es.md"])("es la misma en %s", (file) => {
    expect(read(`../../../../${file}`)).toContain(`](${PROJECT_LINKS.donations})`);
  });
});
