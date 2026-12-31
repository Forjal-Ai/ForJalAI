/**
 * Pruebas de la capa React del estado de inferencia (Fase 2.1E.3B.4).
 *
 * Se ejercitan `ConversationProvider` y los hooks de lectura con el
 * transporte falso del kit bajo React real (y StrictMode): ningún comando
 * IPC real se invoca. Lo que se prueba aquí es el ciclo de vida: suscripción
 * única al canal, supervivencia del estado a desmontajes (navegación) y
 * estabilidad de referencias para `useSyncExternalStore`.
 */

import { StrictMode, type ReactNode } from "react";
import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ConversationController } from "../inferenceController";
import {
  ConversationProvider,
  useConversationController,
  useConversationSnapshot,
} from "../inferenceStore";
import {
  FakeTransport,
  completed,
  delta,
  flush,
  lastAssistant,
} from "./inferenceTestKit";

function createController() {
  const transport = new FakeTransport();
  const controller = new ConversationController({
    transport,
    profileId: "profile-a",
  });
  return { controller, transport };
}

function wrapperFor(controller: ConversationController) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return <ConversationProvider controller={controller}>{children}</ConversationProvider>;
  };
}

function strictWrapperFor(controller: ConversationController) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <StrictMode>
        <ConversationProvider controller={controller}>{children}</ConversationProvider>
      </StrictMode>
    );
  };
}

afterEach(() => {
  cleanup();
});

describe("ConversationProvider", () => {
  it("expone el controlador y refleja los eventos en el snapshot", async () => {
    const { controller, transport } = createController();
    const { result } = renderHook(() => useConversationSnapshot(), {
      wrapper: wrapperFor(controller),
    });
    expect(result.current.conversations).toEqual([]);

    await act(async () => {
      controller.createConversation();
      controller.sendMessage({ text: "hola" }).catch(() => undefined);
      transport.resolveSend("req-1");
      await flush();
    });
    expect(result.current.conversations).toHaveLength(1);
    expect(result.current.activeRequestId).toBe("req-1");

    await act(async () => {
      transport.emit(delta("req-1", 2, "Hola desde el motor"));
      transport.emit(completed("req-1"));
    });
    const assistant = lastAssistant(result.current.conversations[0].messages);
    expect(assistant?.content).toBe("Hola desde el motor");
    expect(assistant?.phase).toBe("completed");
    expect(result.current.activeRequestId).toBeNull();
  });

  it("bajo StrictMode hay un único controlador y una sola suscripción al canal", () => {
    const { controller, transport } = createController();
    const { result } = renderHook(() => useConversationController(), {
      wrapper: strictWrapperFor(controller),
    });
    // StrictMode duplica montaje/desmontaje de efectos: el controlador es el
    // mismo objeto y la escucha del canal se abrió una vez (en su constructor).
    expect(result.current).toBe(controller);
    expect(transport.subscribeCount).toBe(1);
  });

  it("el estado sobrevive a desmontajes (navegación) sin re-suscribirse", async () => {
    const { controller, transport } = createController();
    const view = renderHook(() => useConversationSnapshot(), {
      wrapper: wrapperFor(controller),
    });
    await act(async () => {
      controller.createConversation();
      controller.sendMessage({ text: "antes de navegar" }).catch(() => undefined);
      transport.resolveSend("req-1");
      await flush();
      transport.emit(delta("req-1", 2, "Respuesta a medias"));
    });
    const conversationId = view.result.current.activeConversationId;
    expect(conversationId).not.toBeNull();

    // El usuario navega: se desmonta la vista entera (provider incluido).
    cleanup();
    // El provider no libera nunca el controlador: el turno y su parcial viven.
    expect(controller.disposed).toBe(false);
    expect(transport.subscribeCount).toBe(1);
    expect(transport.unsubscribeCount).toBe(0);

    // Vuelve a montar (otro lugar de la app): mismo estado, misma escucha.
    const again = renderHook(() => useConversationSnapshot(), {
      wrapper: wrapperFor(controller),
    });
    expect(again.result.current.activeConversationId).toBe(conversationId);
    expect(again.result.current.activeRequestId).toBe("req-1");
    const assistant = lastAssistant(again.result.current.conversations[0].messages);
    expect(assistant?.content).toBe("Respuesta a medias");
    expect(assistant?.phase).toBe("streaming");
    expect(transport.subscribeCount).toBe(1);
  });

  it("el turno en vuelo sobrevive a desmontajes bajo StrictMode", async () => {
    const { controller, transport } = createController();
    const view = renderHook(() => useConversationSnapshot(), {
      wrapper: strictWrapperFor(controller),
    });
    await act(async () => {
      controller.createConversation();
      controller.sendMessage({ text: "turno terco" }).catch(() => undefined);
      transport.resolveSend("req-1");
      await flush();
    });
    expect(view.result.current.activeRequestId).toBe("req-1");
    cleanup();
    expect(controller.getSnapshot().activeRequestId).toBe("req-1");
    expect(controller.disposed).toBe(false);
  });

  it("los hooks fallan claramente fuera del provider", () => {
    expect(() => renderHook(() => useConversationController())).toThrow(
      /ConversationProvider/,
    );
    expect(() => renderHook(() => useConversationSnapshot())).toThrow(
      /ConversationProvider/,
    );
  });

  it("el snapshot es una referencia estable entre cambios", () => {
    const { controller } = createController();
    const first = controller.getSnapshot();
    expect(controller.getSnapshot()).toBe(first);
    controller.createConversation();
    const second = controller.getSnapshot();
    expect(second).not.toBe(first);
    expect(controller.getSnapshot()).toBe(second);
  });
});
