/** T3b · fase 3 — cifras del chat: solo lo que informa el motor. */
import { describe, expect, it } from "vitest";
import type { AssistantMessageDto, ChatMessageDto } from "../../../lib/inferenceController";
import {
  canRestartFromChat,
  canCompact,
  contextCut,
  contextIsFull,
  contextUsage,
  conversationIsFull,
  pastResponses,
  responseDurationMs,
  responseFigures,
  type RestartInput,
} from "../details";

function assistant(overrides: Partial<AssistantMessageDto> = {}): AssistantMessageDto {
  return {
    id: "a",
    role: "assistant",
    content: "x",
    reasoningContent: null,
    createdAtMs: 0,
    requestId: null,
    profileId: null,
    phase: "completed",
    meta: null,
    finishReason: null,
    usage: null,
    timings: null,
    error: null,
    clientStartedAtMs: null,
    clientEndedAtMs: null,
    cancelUncertain: null,
    eventsDropped: null,
    deltaCount: null,
    ...overrides,
  };
}

const TIMINGS = {
  promptMs: 450,
  promptPerSecond: null,
  promptPerTokenMs: null,
  predictedMs: 800,
  predictedPerSecond: 52.5,
  predictedPerTokenMs: null,
};

describe("responseFigures", () => {
  it("tres cifras escritas a partir del motor", () => {
    expect(
      responseFigures(
        assistant({
          usage: { promptTokens: 10, completionTokens: 12345, totalTokens: 12355 },
          timings: TIMINGS,
        }),
      ),
    ).toEqual({ speed: "52,5 tok/s", tokens: "12.345 tokens", duration: "1,3 s" }); // T3b · fase 4a: en español la velocidad usa coma decimal, como el resto de cifras.
  });

  it("sin cifras, `null`; sin la parte de lectura, la duración no se suma a medias", () => {
    expect(responseFigures(assistant())).toEqual({ speed: null, tokens: null, duration: null });
    expect(responseDurationMs({ ...TIMINGS, promptMs: null })).toBeNull();
    expect(responseFigures(assistant({ timings: { ...TIMINGS, promptMs: 100, predictedMs: 300 } })).duration).toBe(
      "400 ms",
    );
  });
});

describe("pastResponses (T6, fase 5)", () => {
  const user = (content: string): ChatMessageDto => ({
    id: content,
    role: "user",
    content,
    createdAtMs: 0,
  });

  it("todas menos la última, de la más reciente a la más antigua, con su pregunta", () => {
    const messages: ChatMessageDto[] = [
      user("la primera"),
      assistant({ id: "a1" }),
      // Solo un archivo: se reconoce por su nombre, no por lo que lleva dentro.
      user("Archivo adjunto: notas.txt\n```text\nhola\n```"),
      assistant({ id: "a2", phase: "cancelled" }),
      user("la tercera"),
      assistant({ id: "a3" }),
    ];
    const past = pastResponses(messages);
    expect(past.map((item) => [item.response.id, item.question])).toEqual([
      ["a2", "notas.txt"],
      ["a1", "la primera"],
    ]);
  });

  it("con una respuesta o ninguna no hay anteriores", () => {
    expect(pastResponses([])).toEqual([]);
    expect(pastResponses([user("hola"), assistant()])).toEqual([]);
  });
});

describe("contextUsage", () => {
  const user: ChatMessageDto = { id: "u", role: "user", content: "hola", createdAtMs: 0 };

  it("tokens de la última respuesta con cifras sobre el contexto máximo", () => {
    const messages: ChatMessageDto[] = [
      user,
      assistant({ usage: { promptTokens: 100, completionTokens: 20, totalTokens: 120 } }),
      user,
      assistant({ usage: { promptTokens: 1000, completionTokens: 24, totalTokens: 1024 } }),
      // La última no trajo cifras: cuenta la anterior que sí.
      assistant({ usage: null }),
    ];
    expect(contextUsage(messages, 4096)).toEqual({ used: 1024, max: 4096, fraction: 0.25 });
  });

  it("sin cifras o sin máximo, `null`; por encima del máximo, la barra se queda llena", () => {
    expect(contextUsage([user, assistant()], 4096)).toBeNull();
    const full = [assistant({ usage: { promptTokens: 5000, completionTokens: 0, totalTokens: 5000 } })];
    expect(contextUsage(full, null)).toBeNull();
    expect(contextUsage(full, 0)).toBeNull();
    expect(contextUsage(full, 4096)?.fraction).toBe(1);
  });
});

describe("contextIsFull", () => {
  it("solo si el motor rechazó la última pregunta por eso", () => {
    const rejected = assistant({ error: { code: "contextFull", message: "9000 / 8192 tokens" } });
    expect(contextIsFull([rejected])).toBe(true);
    expect(contextIsFull([rejected, assistant()])).toBe(false);
    expect(contextIsFull([])).toBe(false);
  });
});

describe("contextCut", () => {
  const user = (id: string) => ({ id, role: "user" as const, content: "p", createdAtMs: 0 });
  const answer = (id: string, firstReadId: string | null | undefined, exact = true) =>
    assistant({
      id,
      context: firstReadId === undefined ? null : { firstReadId, exact },
    });

  it("dice lo que envió Rust en la última pregunta, no un cálculo propio", () => {
    const talk = [user("a"), answer("b", null), user("c"), answer("d", "c", false)];
    expect(contextCut(talk)).toEqual({ hidden: 2, exact: false, summary: null });
    // Después cupo entera: ya no hay corte.
    expect(contextCut([...talk, user("e"), answer("f", null)])).toBeNull();
  });

  it("una respuesta de la que no se sabe no borra lo último que se supo", () => {
    const talk = [user("a"), answer("b", null), user("c"), answer("d", "c")];
    expect(contextCut([...talk, user("e"), answer("f", undefined)])?.hidden).toBe(2);
  });

  it("si hay un resumen hasta ahí, es lo que se enseña; si no llega, manda el corte", () => {
    const talk = [user("a"), answer("b", null), user("c"), answer("d", "c")];
    const upTo = (messageId: string) => ({ messageId, content: "x", modelId: null, createdAtMs: 1 });
    expect(contextCut(talk, [upTo("b")])).toMatchObject({ hidden: 2, summary: { messageId: "b" } });
    // Pedido con el botón, después de la última pregunta: puede llegar al final.
    expect(contextCut(talk, [upTo("b"), upTo("d")])).toMatchObject({
      hidden: 4,
      summary: { messageId: "d" },
    });
    expect(contextCut(talk, [upTo("a")])).toEqual({ hidden: 2, exact: true, summary: null });
    // De otra versión de la conversación, que aquí no se ve.
    expect(contextCut(talk, [upTo("x")])).toEqual({ hidden: 2, exact: true, summary: null });
    expect(contextCut(talk.slice(0, 2), [])).toBeNull();
  });

  it("se puede compactar si queda algo por resumir", () => {
    const cut = (hidden: number, summary: boolean) => ({
      hidden,
      exact: true,
      summary: summary ? { messageId: "b", content: "x", modelId: null, createdAtMs: 1 } : null,
    });
    expect(canCompact(1, null)).toBe(false);
    expect(canCompact(2, null)).toBe(true);
    expect(canCompact(4, cut(4, true))).toBe(false);
    expect(canCompact(6, cut(4, true))).toBe(true);
    // Lo que se dejó de leer sin resumirlo también se resume.
    expect(canCompact(4, cut(4, false))).toBe(true);
  });

  it("sin nada encima, o si ese mensaje no está, no hay línea", () => {
    expect(contextCut([])).toBeNull();
    expect(contextCut([user("a"), answer("b", "a")])).toBeNull();
    expect(contextCut([user("a"), answer("b", "otro")])).toBeNull();
  });
});

describe("conversationIsFull", () => {
  it("cuando ya no caben una pregunta y su respuesta", () => {
    expect(conversationIsFull(998)).toBe(false);
    expect(conversationIsFull(999)).toBe(true);
    expect(conversationIsFull(1_000)).toBe(true);
  });
});

describe("canRestartFromChat (D3)", () => {
  const ready: RestartInput = {
    supervisorState: "ready",
    supervisorActive: true,
    engineKind: "basalt",
    profileId: "p",
    turnActive: false,
    experimental: false,
  };

  it("Basalt en marcha, con perfil y sin respuesta en curso", () => {
    expect(canRestartFromChat(ready)).toBe(true);
    expect(canRestartFromChat({ ...ready, supervisorState: "error" })).toBe(true);
  });

  it("nunca con respuesta en curso, en transición, sin perfil, con Strata o en la ventana experimental", () => {
    expect(canRestartFromChat({ ...ready, turnActive: true })).toBe(false);
    expect(canRestartFromChat({ ...ready, supervisorState: "starting" })).toBe(false);
    expect(canRestartFromChat({ ...ready, supervisorState: "stopping" })).toBe(false);
    expect(canRestartFromChat({ ...ready, supervisorActive: false })).toBe(false);
    expect(canRestartFromChat({ ...ready, profileId: null })).toBe(false);
    expect(canRestartFromChat({ ...ready, engineKind: "strata" })).toBe(false);
    expect(canRestartFromChat({ ...ready, engineKind: null })).toBe(false);
    expect(canRestartFromChat({ ...ready, experimental: true })).toBe(false);
  });
});
