/** T6 · fase 5 — título de una conversación a partir de su primera pregunta. */
import { describe, expect, it } from "vitest";
import {
  TITLE_MAX_CHARS,
  isUntitled,
  titleFromQuestion,
  titleFromText,
} from "../conversationTitle";

describe("título de una conversación", () => {
  it("una sola línea, sin espacios de más y cortada a lo que cabe", () => {
    expect(titleFromText("  ¿Cómo   se hace\n\tel pan?  ")).toBe("¿Cómo se hace el pan?");
    expect(titleFromText("a".repeat(TITLE_MAX_CHARS))).toBe("a".repeat(TITLE_MAX_CHARS));
    expect(titleFromText("a".repeat(TITLE_MAX_CHARS + 1))).toBe(`${"a".repeat(TITLE_MAX_CHARS)}…`);
  });

  it("sin texto, el nombre del primer archivo; nunca lo que lleva dentro", () => {
    const files = [{ name: "main.rs", content: "fn main() {}" }, { name: "datos.csv" }];
    expect(titleFromQuestion("Revisa esto", files)).toBe("Revisa esto");
    expect(titleFromQuestion(" \n ", files)).toBe("main.rs");
  });

  it("sin título es el nombre que pone la app, en cualquiera de los idiomas", () => {
    expect(isUntitled("Nueva conversación")).toBe(true);
    expect(isUntitled("New conversation")).toBe(true);
    expect(isUntitled("Nueva conversación con Ana")).toBe(false);
    expect(isUntitled("")).toBe(false);
  });
});
