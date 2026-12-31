/**
 * T6 · fase 5d — el texto que llega se pinta a ritmo de lectura, y todo lo
 * demás al momento. Con el controlador real y un transporte de prueba.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ConversationController } from "../inferenceController";
import { PAINT_EVERY_MS, pacedSubscribe } from "../pacedSnapshot";
import {
  FakeTransport,
  completed,
  delta,
  deltaWithReasoning,
  finish,
  lastAssistant,
  meta,
  started,
} from "./inferenceTestKit";

const LONG = "x".repeat(200);

const REQUEST = "peticion-1";

/** Un turno recién empezado, con cada repintado apuntado: «fase:texto». */
async function writing() {
  const transport = new FakeTransport();
  const controller = new ConversationController({ transport, profileId: "perfil" });
  controller.createConversation({ title: "Prueba" });
  const seen: string[] = [];
  const answer = () => lastAssistant(controller.getSnapshot().conversations[0].messages);
  const paint = vi.fn(() => {
    const message = answer();
    seen.push(message === null ? "—" : `${message.phase}:${message.content}`);
  });
  const stop = pacedSubscribe(controller)(paint);
  const sent = controller.sendMessage({ text: "Hola" });
  transport.resolveSend(REQUEST);
  await sent;
  transport.emit(started(REQUEST));
  transport.emit(meta(REQUEST, 1));
  await vi.advanceTimersByTimeAsync(500);
  paint.mockClear();
  seen.length = 0;
  const latest = () => seen[seen.length - 1];
  return { transport, controller, paint, seen, latest, stop, answer };
}

describe("pintar mientras escribe", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("la primera palabra, al momento; las siguientes, juntas y sin perder ninguna", async () => {
    const { transport, paint, seen } = await writing();
    transport.emit(delta(REQUEST, 2, "Uno"));
    expect(seen).toEqual(["streaming:Uno"]);
    transport.emit(delta(REQUEST, 3, " dos"));
    transport.emit(delta(REQUEST, 4, " tres"));
    transport.emit(delta(REQUEST, 5, " cuatro"));
    expect(paint).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(PAINT_EVERY_MS + 5);
    expect(seen).toEqual(["streaming:Uno", "streaming:Uno dos tres cuatro"]);
    // Sin nada nuevo no se vuelve a pintar.
    await vi.advanceTimersByTimeAsync(2_000);
    expect(paint).toHaveBeenCalledTimes(2);
  });

  it("70 palabras por segundo se quedan en una docena de repintados", async () => {
    const { transport, paint, answer } = await writing();
    for (let index = 0; index < 70; index += 1) {
      transport.emit(delta(REQUEST, 2 + index, "ay "));
      await vi.advanceTimersByTimeAsync(14);
    }
    expect(paint.mock.calls.length).toBeGreaterThanOrEqual(8);
    expect(paint.mock.calls.length).toBeLessThanOrEqual(14);
    await vi.advanceTimersByTimeAsync(PAINT_EVERY_MS * 2);
    expect(answer()?.content).toBe("ay ".repeat(70));
  });

  it.each([
    ["10.000 letras", 50, 180],
    ["100.000 letras", 500, 1_080],
    ["lo más largo que se guarda, y más", 2_000, 3_000],
  ])("una respuesta larga se espacia según lo que cuesta: %s", async (_, times, every) => {
    const { transport, paint } = await writing();
    let index = 1;
    const more = (text: string) => transport.emit(delta(REQUEST, (index += 1), text));
    more(LONG.repeat(times));
    await vi.advanceTimersByTimeAsync(4_000);
    paint.mockClear();
    more("a");
    expect(paint).toHaveBeenCalledTimes(1);
    more("b");
    await vi.advanceTimersByTimeAsync(every - 5);
    expect(paint).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(10);
    expect(paint).toHaveBeenCalledTimes(2);
  });

  it("al acabar se pinta todo en el acto y no queda ningún repintado pendiente", async () => {
    const { transport, paint, latest } = await writing();
    transport.emit(delta(REQUEST, 2, "Uno"));
    transport.emit(delta(REQUEST, 3, " dos"));
    transport.emit(finish(REQUEST, 4, "stop"));
    expect(latest()).toBe("streaming:Uno dos");
    transport.emit(completed(REQUEST));
    expect(latest()).toBe("completed:Uno dos");
    const total = paint.mock.calls.length;
    await vi.advanceTimersByTimeAsync(2_000);
    expect(paint).toHaveBeenCalledTimes(total);
  });

  it("de pensar a contestar, y cualquier otro cambio, al momento", async () => {
    const { transport, controller, paint, latest } = await writing();
    transport.emit(deltaWithReasoning(REQUEST, 2, "", "Pienso"));
    expect(paint).toHaveBeenCalledTimes(1);
    transport.emit(deltaWithReasoning(REQUEST, 3, "", " más"));
    expect(paint).toHaveBeenCalledTimes(1);
    transport.emit(delta(REQUEST, 4, "Ya"));
    expect(latest()).toBe("streaming:Ya");
    transport.emit(delta(REQUEST, 5, " está"));
    const before = paint.mock.calls.length;
    controller.renameConversation(controller.getSnapshot().conversations[0].id, "Otro título");
    expect(paint).toHaveBeenCalledTimes(before + 1);
  });

  it("al desmontar no queda nada pendiente", async () => {
    const { transport, paint, stop } = await writing();
    transport.emit(delta(REQUEST, 2, "Uno"));
    transport.emit(delta(REQUEST, 3, " dos"));
    stop();
    await vi.advanceTimersByTimeAsync(2_000);
    expect(paint).toHaveBeenCalledTimes(1);
  });
});
