/** Habilidades (T9, fase 1): la lógica de la interfaz que no necesita pantalla. */
import { describe, expect, it } from "vitest";
import { slashMatches, slashQuery, withoutSlash } from "../../features/skills/slash";
import { loadedIn } from "../../features/skills/useSkillPicker";
import type { StepDto } from "../inference";
import type { AssistantMessageDto, ChatMessageDto } from "../inferenceController";
import { estimatedTokens, isSkillName, roomForSkills, showHidden, toSkillName } from "../skills";

describe("el nombre", () => {
  it("se arregla mientras se escribe", () => {
    for (const [typed, name] of [
      ["Acta Reunión", "acta-reunion"],
      ["Año_nuevo: ¡ya!", "ano-nuevo-ya-"],
      ["  x", "x"],
      ["acta-", "acta-"],
      ["日本", ""],
    ] as const) {
      expect(toSkillName(typed), typed).toBe(name);
    }
    expect(toSkillName("a".repeat(80))).toHaveLength(64);
  });

  it("vale el mismo que en Rust", () => {
    for (const good of ["a", "acta-reunion", "v2-1"]) expect(isSkillName(good), good).toBe(true);
    for (const bad of ["", "-a", "a-", "a--b", "Acta", "ñ", "a b", "a".repeat(65)]) {
      expect(isSkillName(bad), bad).toBe(false);
    }
  });
});

describe("lo que no se ve", () => {
  const shown = (text: string) =>
    showHidden(text)
      .map(({ text: part, hidden }) => (hidden ? `[${part}]` : part))
      .join("");

  it("se enseña con su código, y un emoji se queda como está", () => {
    expect(shown("a\u200Bb\u202Ec")).toBe("a[U+200B]b[U+202E]c");
    expect(shown("orden\u{E0041}")).toBe("orden[U+E0041]");
    expect(shown("a\u001Bb")).toBe("a[U+001B]b");
    const plain = "\uFEFF# Hola\r\n\t⚠️ 👩‍💻 1️⃣ ñ €";
    expect(showHidden(plain)).toEqual([{ text: plain, hidden: false }]);
    expect(showHidden("")).toEqual([]);
  });
});

describe("lo que ocupa", () => {
  it("la misma cuenta que Rust: en 8.192 caben 3.072, y en 32.768, 14.336", () => {
    expect(roomForSkills(8_192)).toBe(3_072);
    expect(roomForSkills(32_768)).toBe(14_336);
    expect(estimatedTokens("ñandú!")).toBe(2);
    expect(estimatedTokens("")).toBe(0);
  });
});

describe("llamar con /", () => {
  it("solo al principio, y una ruta no es una llamada", () => {
    expect(slashQuery("/", 1)).toBe("");
    expect(slashQuery("/Act", 4)).toBe("act");
    expect(slashQuery("/ac resume esto", 3)).toBe("ac");
    for (const [text, caret] of [
      ["", 0],
      ["hola /ac", 8],
      ["/home/yo", 8],
      ["/ac resume", 10],
      ["/acta", 2],
      ["1/2", 3],
    ] as const) {
      expect(slashQuery(text, caret), text).toBeNull();
    }
  });

  it("primero las que empiezan así, y el resto del mensaje se queda", () => {
    const items = ["contrato", "acta", "abono-contrato"].map((name) => ({ name }));
    expect(slashMatches(items, "con").map(({ name }) => name)).toEqual([
      "contrato",
      "abono-contrato",
    ]);
    expect(slashMatches(items, "x")).toEqual([]);
    expect(withoutSlash("/acta  resume esto", 5)).toBe("resume esto");
  });
});

describe("las cargadas", () => {
  const step = (more: Partial<StepDto>): StepDto => ({
    position: 1,
    source: "skill",
    tool: "activate_skill",
    target: "acta",
    query: null,
    status: "done",
    error: null,
    firstLine: null,
    lastLine: null,
    total: 60,
    cut: false,
    dropped: false,
    elapsedMs: 0,
    ...more,
  });
  const answer = (...steps: StepDto[]) =>
    ({ role: "assistant", steps }) as unknown as AssistantMessageDto;

  it("salen de los pasos, y se sabe cuáles llamó el usuario", () => {
    const messages: ChatMessageDto[] = [
      { id: "q", role: "user", content: "x", createdAtMs: 1 },
      answer(step({}), step({ tool: "read_skill_file", target: "a.md", query: "acta" })),
      answer(
        step({ tool: "use_skill", target: "abono" }),
        step({}),
        step({ target: "larga", status: "failed", error: "noRoom" }),
        step({ target: "ya-la-tenia", total: null }),
        step({ source: "project", tool: "read_lines", target: "src/a.ts" }),
      ),
    ];
    expect(loadedIn(messages)).toEqual(["acta", "abono"]);
    expect(loadedIn(messages, true)).toEqual(["abono"]);
  });
});
