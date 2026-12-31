/**
 * T6 · fase 5d — una respuesta suelta: quién la escribió y cómo se ve mientras
 * se escribe, en Sencillo y en Avanzado.
 */
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { I18nProvider } from "../../../i18n/I18nProvider";
import type { AssistantMessageDto } from "../../../lib/inferenceController";
import { PreferencesProvider } from "../../../lib/preferences";
import { MessageItem } from "../MessageItem";

const MODEL = "gpt-oss-20b-MXFP4";
const answer = (change: Partial<AssistantMessageDto> = {}): AssistantMessageDto => ({
  id: "m1",
  role: "assistant",
  content: "Una respuesta.",
  reasoningContent: null,
  createdAtMs: 0,
  requestId: "r1",
  profileId: "p1",
  phase: "completed",
  meta: { chatId: null, model: MODEL, created: null },
  finishReason: "stop",
  usage: null,
  timings: null,
  error: null,
  clientStartedAtMs: 0,
  clientEndedAtMs: 1,
  cancelUncertain: false,
  eventsDropped: false,
  deltaCount: 1,
  ...change,
});

function show(message: AssistantMessageDto, technical: boolean) {
  const { container } = render(
    <PreferencesProvider>
      <I18nProvider>
        <MessageItem message={message} technical={technical} figures={false} />
      </I18nProvider>
    </PreferencesProvider>,
  );
  const header = container.querySelector(".law-workspace__message-header");
  return {
    live: container.querySelector(".law-workspace__message--live") !== null,
    /** La cabecera se ve (si no, queda solo para lectores de pantalla). */
    header: header !== null && !header.classList.contains("law-sr-only"),
  };
}

beforeEach(() => localStorage.setItem("law.preferences.v1", JSON.stringify({ language: "es" })));
afterEach(() => {
  cleanup();
  localStorage.clear();
});

describe("quién ha contestado", () => {
  it("en Sencillo, bajo la respuesta; en Avanzado, solo en la cabecera", () => {
    show(answer(), false);
    expect(screen.getAllByText(MODEL)).toHaveLength(1);
    cleanup();
    show(answer(), true);
    expect(screen.queryByText(MODEL)).toBeNull();
    expect(screen.getByText(new RegExp(MODEL))).toBeTruthy();
  });

  it("si no se guardó, no se inventa", () => {
    show(answer({ meta: null }), false);
    expect(document.querySelector(".law-workspace__message-model")).toBeNull();
  });
});

describe("mientras escribe", () => {
  it("lleva el cursor; en Sencillo no repite el estado, en Avanzado sí", () => {
    expect(show(answer({ phase: "streaming" }), false)).toEqual({ live: true, header: false });
    expect(show(answer({ phase: "streaming" }), true)).toEqual({ live: true, header: true });
  });

  it("al acabar no queda nada encendido; si se para o falla, lo dice en los dos modos", () => {
    expect(show(answer(), false)).toEqual({ live: false, header: false });
    expect(show(answer({ phase: "cancelling" }), false)).toEqual({ live: true, header: true });
    expect(show(answer({ phase: "cancelled" }), false)).toEqual({ live: false, header: true });
    expect(show(answer({ phase: "failed" }), false)).toEqual({ live: false, header: true });
  });
});
