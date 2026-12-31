/** Seguir el final de la conversación cuando cambia el sitio que hay para verla. */
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useFollowBottom } from "../useFollowBottom";

let resize: () => void = () => {};
let watched = 0;
beforeEach(() => {
  watched = 0;
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        resize = callback;
      }
      observe() {
        watched += 1;
      }
      disconnect() {
        watched -= 1;
      }
    },
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function Chat() {
  const { ref, onScroll } = useFollowBottom("a", "c");
  return <div data-testid="chat" ref={ref} onScroll={onScroll} />;
}

/** Una conversación de 1.000 de alto en una ventana de 300. */
function open() {
  const view = render(<Chat />);
  const chat = view.getByTestId("chat");
  Object.defineProperties(chat, {
    scrollHeight: { value: 1_000, configurable: true },
    clientHeight: { value: 300, configurable: true },
  });
  return { ...view, chat };
}

it("quien está abajo sigue abajo al cambiar el tamaño de la ventana", () => {
  const { chat, unmount } = open();
  chat.scrollTop = 200;
  act(() => resize());
  expect(chat.scrollTop).toBe(1_000);
  unmount();
  expect(watched).toBe(0);
});

it("a quien ha subido a leer no se le mueve", () => {
  const { chat } = open();
  chat.scrollTop = 200;
  fireEvent.scroll(chat);
  act(() => resize());
  expect(chat.scrollTop).toBe(200);
});
