/**
 * Licencia de ForJalAI: `LICENSE`, `package.json` (la que enseña «Acerca de»,
 * vía `__APP_LICENSE__`) y `src-tauri/Cargo.toml` dicen lo mismo.
 */
import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const read = (relative: string): string =>
  // Sin \r: con core.autocrlf la copia de trabajo puede tener CRLF.
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), "utf8").replace(/\r\n/g, "\n");

describe("licencia de ForJalAI", () => {
  it("LICENSE es el texto MIT con el titular del proyecto", () => {
    const text = read("../../../../LICENSE");
    expect(text.startsWith("MIT License\n\nCopyright (c) 2026 WasFi99\n")).toBe(true);
    expect(text).toContain("Permission is hereby granted, free of charge, to any person obtaining a copy");
    expect(text).toContain('THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND');
  });

  it("package.json, Cargo.toml y «Acerca de» dicen MIT; el autor es el de LICENSE", () => {
    const pkg = JSON.parse(read("../../../../package.json")) as { license?: string };
    const cargo = read("../../../../src-tauri/Cargo.toml");
    const section = cargo.slice(0, cargo.indexOf("\n[", 1));
    expect(pkg.license).toBe("MIT");
    expect(section).toMatch(/^license = "MIT"$/m);
    expect(section).toMatch(/^authors = \["WasFi99"\]$/m);
    expect(__APP_LICENSE__).toBe(pkg.license);
  });
});
