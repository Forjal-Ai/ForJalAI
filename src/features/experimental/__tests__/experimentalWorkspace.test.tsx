/**
 * Pruebas de comportamiento del AI Workspace experimental (T0.I4).
 *
 * Se ejercita el ÁRBOL REAL de la ventana experimental (`ExperimentalApp`:
 * navegación reducida + `Workspace` en modo experimental + panel de
 * diagnóstico) con React real bajo **StrictMode**, jsdom y dos sustitutos
 * controlados:
 *
 * - el IPC de Tauri (`invoke` + `Channel`) se enruta al doble del backend
 *   experimental del kit compartido (`experimentalWorkspaceTestKit`):
 *   ninguna base real, ningún motor real, ningún comando de producción;
 * - el worker del turno corre en modo MANUAL (`manualWorker`): la prueba
 *   emite los eventos a su ritmo (envuelta en `act`) y cierra el turno con
 *   `emitTerminalForActiveTurn()`, de modo que cada actualización de estado
 *   es determinista y observable.
 *
 * Alcance (lo que estas pruebas fijan):
 *  1. StrictMode: la ruta se lee UNA sola vez y NINGÚN comando de producción
 *     se consulta (en esta compilación ni siquiera están registrados).
 *  2. Un único controlador activo (singleton de módulo): sobrevive al
 *     desmontaje sin duplicar la lectura de estado; ni las inferencias ni
 *     las confirmaciones terminales se duplican (envío único, terminal
 *     duplicado en el canal ⇒ una sola confirmación).
 *  3. Coordinación de escrituras por la UI: confirmación fallida →
 *     recuperación explícita (abandono honesto + reconciliación preservante)
 *     → turno posterior admisible; cancelación → terminal `cancelled` →
 *     confirmación automática.
 *  4. La navegación (Workspace ↔ panel) no pierde el runtime ni las
 *     conversaciones.
 *
 * Las GARANTÍAS de dominio (autoridad, admisión, terminal, persistencia
 * incremental real, reconciliación, linearización de lecturas obsoletas)
 * viven en Rust y en las pruebas del runtime
 * (`src/lib/__tests__/experimentalWorkspace.test.ts`). Aquí se fija el
 * COMPORTAMIENTO DE LA INTERFAZ con el stack real de providers.
 */

import { StrictMode } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

// El IPC de Tauri se sustituye por el doble del backend experimental (kit
// compartido). El holder enlaza el `Channel` mockeado con la instancia
// vigente del doble (se crea una por prueba).
const { invokeMock, backendHolder } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  backendHolder: { current: null as FakeIpcLike | null },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class FakeChannel {
    private readonly inner: { toJSON(): string };
    constructor(onMessage: (message: unknown) => void) {
      const holder = backendHolder.current;
      if (holder === null) {
        throw new Error(
          "el doble IPC experimental debe existir antes de crear un Channel",
        );
      }
      this.inner = holder.createChannel(onMessage);
    }
    toJSON(): string {
      return this.inner.toJSON();
    }
  },
}));

import { ExperimentalApp } from "../ExperimentalApp";
import {
  getExperimentalRuntime,
  resetExperimentalRuntimeForTests,
} from "../../../lib/experimentalWorkspaceStore";
import { EXPERIMENTAL_RECOVERY_ERROR_CODE } from "../../../lib/experimentalWorkspace";
import {
  completed as completedEvent,
  delta,
  finish,
  metrics as metricsEvent,
} from "../../../lib/__tests__/inferenceTestKit";
import {
  isTerminalStoredStatus,
  type MessageRecordDto,
} from "../../../lib/storage";
import {
  FAKE_PROFILE_ID,
  FakeExperimentalIpc,
} from "../../../lib/__tests__/experimentalWorkspaceTestKit";

/** Forma mínima del doble que necesita el mock de `Channel` (tipo: se
 *  anota aquí para no depender del orden de imports en el bloque hoisted). */
type FakeIpcLike = {
  createChannel(onMessage: (message: unknown) => void): { toJSON(): string };
  invoke(command: string, args: Record<string, unknown>): Promise<unknown>;
};

/* ─────────────────── Arnés de la ventana experimental ─────────────────── */

let backend: FakeExperimentalIpc;

const sleep = (ms: number): Promise<void> =>
  new Promise((resolve) => setTimeout(resolve, ms));

/** Drena los temporizadores pendientes DENTRO de `act`: el IPC falso
 *  resuelve por `setTimeout`, así que todas las actualizaciones resultantes
 *  (estado de ruta, confirmaciones, verificaciones) quedan cubiertas. */
async function drain(ms = 30): Promise<void> {
  await act(async () => {
    await sleep(ms);
  });
}

async function mountApp(): Promise<void> {
  await act(async () => {
    render(
      <StrictMode>
        <ExperimentalApp />
      </StrictMode>,
    );
    await sleep(30);
  });
}

/** Espera la lectura de estado declarado (badge «Ruta experimental lista»). */
async function waitForRouteReady(): Promise<void> {
  await drain();
  expect(screen.getByText("Ruta experimental lista")).toBeTruthy();
}

function conversationAside(): HTMLElement {
  return screen.getByRole("complementary", { name: "Conversaciones" });
}

/** T3b: renombrar y eliminar viven en el menú «⋯» de cada fila; se abre
 *  antes de pulsarlos, igual que haría el usuario. */
function openRowMenu(title: string): void {
  const toggle = within(conversationAside()).getByRole("button", {
    name: `Más acciones para ${title}`,
  });
  if (toggle.getAttribute("aria-expanded") !== "true") fireEvent.click(toggle);
}

function messageBox(): HTMLTextAreaElement {
  return screen.getByRole("textbox", { name: "Mensaje" });
}

function clickButton(name: string | RegExp): void {
  fireEvent.click(screen.getByRole("button", { name }));
}

function clickNewConversation(): void {
  // Cadena exacta (sin regex): el botón de la lista usa el mismo título por
  // defecto («Nueva conversación 0») y no debe confundirse con el de crear.
  fireEvent.click(
    within(conversationAside()).getByRole("button", { name: "Nueva conversación" }),
  );
}

function activeConversationId(): string | null {
  return getExperimentalRuntime().controller.getSnapshot().activeConversationId;
}

function assistantMessageId(): string | null {
  const conversationId = activeConversationId();
  if (conversationId === null) return null;
  const conversation = getExperimentalRuntime()
    .controller.getSnapshot()
    .conversations.find((c) => c.id === conversationId);
  if (conversation === undefined) return null;
  for (let i = conversation.messages.length - 1; i >= 0; i -= 1) {
    const message = conversation.messages[i];
    if (message.role === "assistant") return message.id;
  }
  return null;
}

/** Crea una conversación por la UI y espera su admisión. */
async function createConversationViaUi(): Promise<string> {
  clickNewConversation();
  await drain();
  const conversationId = activeConversationId();
  expect(conversationId).not.toBeNull();
  return conversationId!;
}

/** Escribe y envía por la UI: drena la admisión DENTRO de `act` (el doble
 *  emite `started` al despachar `turn.begin`). */
async function sendViaUi(text: string): Promise<string> {
  fireEvent.change(messageBox(), { target: { value: text } });
  const requestIdBefore = backend.activeTurnRequestId;
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: /Enviar/ }));
    await sleep(30);
  });
  expect(backend.callCount("experimental_turn_begin")).toBe(1);
  const requestId = backend.activeTurnRequestId;
  expect(requestId).not.toBeNull();
  expect(requestId).not.toBe(requestIdBefore);
  return requestId!;
}

/** Emite eventos por el canal del turno en curso (dentro de `act`). */
function emitToActiveTurn(message: unknown): void {
  act(() => {
    backend.emit(backend.lastChannelIndex, message);
  });
}

/** Cierra el turno en curso con un desenlace REAL (lo que haría el worker
 *  al desmontarse) y drena la cadena confirmación + verificación. */
async function closeActiveTurn(
  outcome: "completed" | "cancelled" | "failed",
): Promise<void> {
  act(() => {
    backend.emitTerminalForActiveTurn(outcome);
  });
  await drain(60);
}

/* ─────────── Edición REAL de teclado (T0.I5-B) ───────────
 * El defecto del campo de renombrado se reprodujo en el WebView real con
 * edición de teclado; la asignación programática (`fireEvent.change`) no la
 * ejercita (salta keydown y la mutación de value+selección que hace el
 * navegador). Estas ayudantes simulan el ciclo REAL de una tecla: keydown →
 * mutación de `value` y de la selección según el cursor → evento `input`.
 * Sin `@testing-library/user-event` (no es dependencia del proyecto): el
 * kit es mínimo y explícito.
 *
 * La mutación de `value` usa el setter NATIVO del prototipo (no el asignar
 * `input.value = X`): el navegador real cambia el valor subyacente SIN pasar
 * por el setter JS, de modo que el rastreador de React detecta el cambio en
 * el evento `input`. Asignar por la propiedad sincronizaría el rastreador y
 * React ignoraría la tecla (mismo mecanismo que `setNativeValue` de
 * `@testing-library/dom`, referencia facebook/react#10135). */

/** Setter nativo de `value` (prototipo): evita el rastreador de React. */
const nativeValueSetter = Object.getOwnPropertyDescriptor(
  HTMLInputElement.prototype,
  "value",
)!.set!;

function setFieldValue(input: HTMLInputElement, value: string): void {
  nativeValueSetter.call(input, value);
}

/** Abre la edición de título de una fila (lápiz) y devuelve el campo. */
async function openRenameEditor(title: string): Promise<HTMLInputElement> {
  openRowMenu(title);
  fireEvent.click(
    within(conversationAside()).getByRole("button", {
      name: `Renombrar ${title}`,
    }),
  );
  await drain();
  return within(conversationAside()).getByRole("textbox", {
    name: `Nuevo título de ${title}`,
  }) as HTMLInputElement;
}

/** Coloca el cursor al final del campo (equivalente a un clic real al final). */
function caretToEnd(input: HTMLInputElement): void {
  input.focus();
  const end = input.value.length;
  input.setSelectionRange(end, end);
}

/** Teclea texto carácter a carácter como un teclado real: cada carácter
 *  se inserta en la selección actual (cursor colapsado o rango), mueve el
 *  cursor y emite `input` — nunca se asigna el valor de golpe. */
function typeKeys(input: HTMLInputElement, text: string): void {
  for (const ch of text) {
    const start = input.selectionStart ?? input.value.length;
    const stop = input.selectionEnd ?? input.value.length;
    fireEvent.keyDown(input, { key: ch });
    setFieldValue(input, input.value.slice(0, start) + ch + input.value.slice(stop));
    input.setSelectionRange(start + ch.length, start + ch.length);
    fireEvent.input(input);
  }
}

/** Backspace real: borra el carácter anterior al cursor (o la selección). */
function pressBackspace(input: HTMLInputElement): void {
  fireEvent.keyDown(input, { key: "Backspace" });
  const start = input.selectionStart ?? input.value.length;
  const stop = input.selectionEnd ?? input.value.length;
  if (start === stop) {
    if (start > 0) {
      setFieldValue(
        input,
        input.value.slice(0, start - 1) + input.value.slice(start),
      );
      input.setSelectionRange(start - 1, start - 1);
    }
  } else {
    setFieldValue(input, input.value.slice(0, start) + input.value.slice(stop));
    input.setSelectionRange(start, start);
  }
  fireEvent.input(input);
}

/** Delete real: borra el carácter en la posición del cursor (o la selección). */
function pressDelete(input: HTMLInputElement): void {
  fireEvent.keyDown(input, { key: "Delete" });
  const start = input.selectionStart ?? input.value.length;
  const stop = input.selectionEnd ?? input.value.length;
  if (start === stop) {
    if (start < input.value.length) {
      setFieldValue(
        input,
        input.value.slice(0, start) + input.value.slice(start + 1),
      );
      input.setSelectionRange(start, start);
    }
  } else {
    setFieldValue(input, input.value.slice(0, start) + input.value.slice(stop));
    input.setSelectionRange(start, start);
  }
  fireEvent.input(input);
}

/** Ctrl+A real: selecciona todo el texto del campo. */
function pressSelectAll(input: HTMLInputElement): void {
  fireEvent.keyDown(input, { key: "a", ctrlKey: true });
  input.setSelectionRange(0, input.value.length);
}

/* ─────────────────── Ciclo de vida del arnés ─────────────────── */

beforeAll(() => {
  // Detección de runtime de escritorio (isTauriRuntime): sin esto, los
  // providers se comportan como "navegador". Con `autoQuery={false}` no
  // consultan nada de todos modos (eso es lo que verifican las pruebas).
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

beforeEach(() => {
  resetExperimentalRuntimeForTests();
  localStorage.clear();
  backend = new FakeExperimentalIpc({ manualWorker: true });
  backendHolder.current = backend;
  invokeMock.mockReset();
  invokeMock.mockImplementation(
    (command: string, args: Record<string, unknown>) =>
      backend.invoke(command, args ?? {}),
  );
});

afterEach(() => {
  cleanup();
  resetExperimentalRuntimeForTests();
  backendHolder.current = null;
});

/** Todos los comandos que llegaron al doble son del contrato experimental:
 *  en esta compilación los de producción ni existen. */
function expectOnlyExperimentalCommands(): void {
  const production = backend.calls.filter(
    (call) => !call.command.startsWith("experimental_"),
  );
  expect(production).toEqual([]);
}

/* ════════════ StrictMode: lectura única y cero consultas de producción ════════════ */

describe("StrictMode y aislamiento de la compilación experimental (T0.I4)", () => {
  it("lee la ruta UNA sola vez bajo StrictMode y no consulta ningún comando de producción", async () => {
    await mountApp();
    await waitForRouteReady();

    // StrictMode ejecuta los efectos dos veces: la lectura de estado es
    // idempotente (una sola llamada).
    expect(backend.callCount("experimental_status")).toBe(1);
    // Ningún comando de producción: en esta compilación ni siquiera están
    // registrados; los providers de producción se montan SIN consultas
    // automáticas (`autoQuery={false}`) y la vista deriva del estado
    // declarado de la ruta.
    expectOnlyExperimentalCommands();
    // La cabecera presenta lo que la ruta DECLARÓ (sin inventar modelos ni
    // contexto: la ruta no los reporta).
    expect(screen.getByText(FAKE_PROFILE_ID)).toBeTruthy();
    expect(screen.getByText(/escenario «stream»/)).toBeTruthy();
    // El detalle de la cabecera declara la base temporal real de la ruta
    // (dos puntos: la nota de conversaciones menciona «base temporal» sin
    // él, y no debe confundirse).
    expect(screen.getByText(/base temporal:/)).toBeTruthy();
  });

  it("sin lectura terminada no se afirma nada (el chat queda bloqueado)", async () => {
    // El estado declarado nunca resuelve: la vista permanece en consulta.
    backend = new FakeExperimentalIpc({ manualWorker: true });
    // Sustituye el despacho del estado por una promesa que jamás resuelve.
    const originalInvoke = backend.invoke.bind(backend);
    backend.invoke = (command: string, args: Record<string, unknown>) =>
      command === "experimental_status"
        ? new Promise(() => undefined)
        : originalInvoke(command, args);
    backendHolder.current = backend;
    invokeMock.mockImplementation((command: string, args: Record<string, unknown>) =>
      backend.invoke(command, args ?? {}),
    );

    await mountApp();
    await drain();
    expect(
      screen.getByText("Consultando el estado de la ruta experimental…"),
    ).toBeTruthy();
    expect(
      (screen.getByRole("textbox", { name: "Mensaje" }) as HTMLTextAreaElement)
        .disabled,
    ).toBe(true);
    expect(backend.callCount("experimental_turn_begin")).toBe(0);
  });

  it("la navegación lleva al panel experimental y la vuelta conserva runtime y conversaciones", async () => {
    await mountApp();
    await waitForRouteReady();
    const conversationId = await createConversationViaUi();

    // Al panel de diagnóstico (también lee el estado declarado: es un
    // comando experimental, no uno de producción).
    clickButton(/Panel experimental/);
    await drain();
    expect(screen.getByText("experimental-ipc")).toBeTruthy();
    expectOnlyExperimentalCommands();

    // La vuelta al AI Workspace conserva el runtime (singleton de módulo) y
    // la conversación creada: desmontar la vista NO la descarta.
    clickButton(/AI Workspace/);
    await drain();
    expect(activeConversationId()).toBe(conversationId);
    expect(backend.callCount("experimental_conversation_create")).toBe(1);
    expect(backend.callCount("experimental_turn_begin")).toBe(0);
  });
});

/* ════════════ Unicidad: controlador, inferencias y confirmaciones ════════════ */

describe("unicidad del controlador y de las operaciones (T0.I4)", () => {
  it("un único controlador activo: el singleton sobrevive al desmontaje sin duplicar la lectura de estado", async () => {
    await mountApp();
    await waitForRouteReady();
    const runtimeFirst = getExperimentalRuntime();
    const controllerFirst = runtimeFirst.controller;
    expect(backend.callCount("experimental_status")).toBe(1);

    // Desmontar y volver a montar: el runtime es un singleton de módulo
    // (su ciclo de vida es el de la ventana), así que el controlador es el
    // MISMO y `start()` sigue siendo idempotente.
    cleanup();
    await mountApp();
    await drain();
    expect(getExperimentalRuntime()).toBe(runtimeFirst);
    expect(getExperimentalRuntime().controller).toBe(controllerFirst);
    // Ni el doble montaje ni el remontaje duplican la lectura de estado.
    expect(backend.callCount("experimental_status")).toBe(1);
    expectOnlyExperimentalCommands();
  });

  it("envío único: una admisión, streaming visible y confirmación terminal única", async () => {
    await mountApp();
    await waitForRouteReady();
    await createConversationViaUi();
    const requestId = await sendViaUi("Hola motor");

    // El turno está en vuelo: badge y botón de parada.
    expect(screen.getByText("Inferencia activa")).toBeTruthy();
    expect(screen.getByRole("button", { name: /Detener/ })).toBeTruthy();

    // La prueba controla el streaming (worker manual): un fragmento.
    emitToActiveTurn(delta(requestId, 1, "Respuesta del motor"));
    await drain();
    expect(screen.getByText("Generando…")).toBeTruthy();

    // Cierre REAL del turno (lo que haría el worker al desmontarse).
    await closeActiveTurn("completed");

    // Confirmación terminal automática ÚNICA (el usuario no confirma nada):
    // una sola llamada y el estado «confirmado» visible.
    expect(backend.callCount("experimental_turn_confirm")).toBe(1);
    expect(
      screen.getByText("Guardado"),
    ).toBeTruthy();
    expect(getExperimentalRuntime().getSnapshot().turnConfirm?.phase).toBe(
      "confirmed",
    );
    // El parcial recibido se conserva en el mensaje.
    expect(document.body.textContent).toContain("Respuesta del motor");
  });

  it("terminal duplicado en el canal: la confirmación no se duplica ni el estado se altera", async () => {
    await mountApp();
    await waitForRouteReady();
    await createConversationViaUi();
    const requestId = await sendViaUi("Duplicado");
    await closeActiveTurn("completed");
    expect(backend.callCount("experimental_turn_confirm")).toBe(1);
    const confirmCountBefore = backend.callCount("experimental_turn_confirm");

    // Una re-emisión del terminal (y un delta tardío) del turno ya cerrado:
    // se descartan; no hay segunda confirmación ni estado nuevo.
    emitToActiveTurn(completedEvent(requestId));
    emitToActiveTurn(delta(requestId, 99, "tardío"));
    await drain();
    expect(backend.callCount("experimental_turn_confirm")).toBe(confirmCountBefore);
    expect(document.body.textContent).not.toContain("tardío");
    expect(
      screen.getByText("Guardado"),
    ).toBeTruthy();
  });

  it("T6 · fase 5: aquí sigue como estaba: se crea con el botón, luego se escribe, y las cifras van bajo la respuesta", async () => {
    await mountApp();
    await waitForRouteReady();
    // Sin conversación no se escribe ni se adjunta (en la app, sí).
    const attach = screen.getByRole<HTMLButtonElement>("button", { name: /^Adjuntar archivos/ });
    expect(screen.getByText("Sin conversación activa")).toBeTruthy();
    expect([messageBox().disabled, attach.disabled]).toEqual([true, true]);
    const files = [new File(["hola"], "notas.txt")];
    fireEvent.drop(document.querySelector(".law-chat__main")!, {
      dataTransfer: { types: ["Files"], files },
    });
    expect(screen.getByRole("alert").textContent).toBe("Crea o abre una conversación para adjuntar archivos.");

    const conversationId = await createConversationViaUi();
    expect([messageBox().disabled, attach.disabled]).toEqual([false, false]);
    expect(backend.conversations.get(conversationId)!.record.title).toBe("Nueva conversación");
    const requestId = await sendViaUi("la primera pregunta");
    emitToActiveTurn(delta(requestId, 1, "vale"));
    await closeActiveTurn("completed");
    expect(document.querySelector(".law-msg-metrics__line")?.textContent).toBe("Sin cifras del motor·Más");
    expect(screen.queryByText(/^Respuestas anteriores/)).toBeNull();
    // El título derivado de la pregunta sigue solo en pantalla.
    expect(backend.conversations.get(conversationId)!.record.title).toBe("Nueva conversación");
    expect(backend.callCount("experimental_conversation_rename")).toBe(0);
  });

  it("doble clic en «Nueva conversación»: la guarda de reentrancia crea una sola vez", async () => {
    await mountApp();
    await waitForRouteReady();
    // Dos clics síncronos: el primero deja la operación en vuelo (guarda
    // `busy`); el segundo se descarta sin llegar al IPC.
    clickNewConversation();
    clickNewConversation();
    await drain();
    expect(backend.callCount("experimental_conversation_create")).toBe(1);
    expect(getExperimentalRuntime().controller.getSnapshot().conversations).toHaveLength(1);
  });
});

/* ════════════ Coordinación de escrituras por la UI ════════════ */

describe("coordinación de confirmación, abandono y reconciliación (T0.I4)", () => {
  it("confirmación fallida → recuperación explícita → turno posterior admisible", async () => {
    // La primera confirmación FALLA (guion); la posterior tiene éxito.
    backend = new FakeExperimentalIpc({
      manualWorker: true,
      confirmScript: [
        { code: "storageBusy", message: "la base rechazó el cierre" },
        null,
      ],
    });
    backendHolder.current = backend;
    invokeMock.mockImplementation((command: string, args: Record<string, unknown>) =>
      backend.invoke(command, args ?? {}),
    );

    await mountApp();
    await waitForRouteReady();
    const conversationId = await createConversationViaUi();

    // Turno con fallo REAL del motor: el cierre automático se intenta y la
    // base lo RECHAZA. El parcial viaja al registro (efecto del persister
    // del backend: la prueba lo simula escribiendo en la fila).
    const requestId = await sendViaUi("Turno doomed");
    emitToActiveTurn(delta(requestId, 1, "Parcial persistido"));
    // El persister del backend escribe el progreso durante el streaming
    // (efecto observable de `TurnProgressPersister` en Rust).
    const assistantId = assistantMessageId();
    expect(assistantId).not.toBeNull();
    backend.row(conversationId, assistantId!).content = "Parcial persistido";
    await closeActiveTurn("failed");

    // El fallo se DECLARA (código + mensaje) y el candidato de recuperación
    // aparece con el parcial REALMENTE persistido.
    expect(
      screen.getByText(/La confirmación terminal falló \(storageBusy\)/),
    ).toBeTruthy();
    expect(
      screen.getByText(/Turnos interrumpidos detectados en la base temporal/),
    ).toBeTruthy();
    // El candidato muestra el parcial REALMENTE persistido (la zona de
    // recuperación lo exhibe; el mensaje vivo también lo contiene).
    const recoverySection = document.querySelector(".law-workspace__recovery");
    expect(recoverySection).not.toBeNull();
    expect(recoverySection!.textContent).toContain("Parcial persistido");

    // La puerta bloquea un turno nuevo mientras el candidato está pendiente.
    fireEvent.change(messageBox(), { target: { value: "otro" } });
    await expect(
      getExperimentalRuntime().controller.sendMessage({
        conversationId,
        text: "otro",
      }),
    ).rejects.toMatchObject({ code: "historyNeedsReconciliation" });

    // RECUPERACIÓN explícita: abandono honesto (la base sigue NO terminal)
    // + reconciliación con desenlace local declarado.
    clickButton(/Recuperar/);
    await drain(60);
    expect(backend.callCount("experimental_turn_abandon")).toBe(1);
    expect(backend.callCount("experimental_turn_reconcile")).toBe(1);

    // El desenlace quedó registrado PRESERVANDO los datos almacenados: el
    // cierre sólo aportó el desenlace.
    const recovered = backend.row(conversationId, assistantId!);
    expect(recovered.status).toBe("failed");
    expect(recovered.finishReason).toBe("interrupted");
    expect(recovered.error?.code).toBe(EXPERIMENTAL_RECOVERY_ERROR_CODE);
    expect(recovered.content).toBe("Parcial persistido");
    // La lista de recuperación se vació y el historial es legible.
    expect(screen.queryByText(/Turnos interrumpidos detectados/)).toBeNull();
    expect(getExperimentalRuntime().getSnapshot().recovery).toHaveLength(0);

    // Turno posterior: admisible y con confirmación EXITOSA (el segundo
    // guion del script confirma).
    fireEvent.change(messageBox(), { target: { value: "nuevo turno" } });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /Enviar/ }));
      await sleep(30);
    });
    expect(backend.callCount("experimental_turn_begin")).toBe(2);
    const secondRequestId = backend.activeTurnRequestId!;
    emitToActiveTurn(delta(secondRequestId, 1, "Otra respuesta"));
    await closeActiveTurn("completed");
    expect(backend.callCount("experimental_turn_confirm")).toBe(2);
    expect(
      screen.getByText("Guardado"),
    ).toBeTruthy();
  });

  it("cancelación por la UI: Detener → terminal `cancelled` → confirmación automática", async () => {
    await mountApp();
    await waitForRouteReady();
    await createConversationViaUi();
    const requestId = await sendViaUi("Demasiado largo");
    emitToActiveTurn(delta(requestId, 1, "Parcial antes de cancelar"));
    await drain();

    // Cancelación SOLICITADA: el controlador la marca y el mensaje pasa a
    // `cancelling` (la cancelación NO se confirma aquí).
    clickButton(/Detener/);
    await drain();
    expect(backend.callCount("experimental_turn_cancel")).toBe(1);
    expect(backend.lastCall("experimental_turn_cancel").args.requestId).toBe(
      requestId,
    );
    expect(screen.getByText("Cancelando (local)…")).toBeTruthy();

    // TERMINAL RECIBIDO: el worker lo emite al desmontarse (T0.I3.3-C).
    await closeActiveTurn("cancelled");
    expect(backend.callCount("experimental_turn_confirm")).toBe(1);
    expect(getExperimentalRuntime().getSnapshot().turnConfirm?.terminal).toBe(
      "cancelled",
    );
    // El parcial se conserva: el cancel no tira lo ya recibido.
    expect(document.body.textContent).toContain("Parcial antes de cancelar");
    const assistant = backend.row(
      activeConversationId()!,
      assistantMessageId()!,
    );
    expect(assistant.status).toBe("cancelled");
  });
});

/* ════════════ Métricas reales y estado declarado del turno ════════════ */

describe("datos reales en la UI experimental (T0.I4)", () => {
  it("las métricas del turno viajan a la confirmación y se exhiben (nunca estimadas)", async () => {
    await mountApp();
    await waitForRouteReady();
    await createConversationViaUi();
    const requestId = await sendViaUi("Medido");
    emitToActiveTurn(delta(requestId, 1, "Doce."));
    emitToActiveTurn(
      metricsEvent(requestId, 2, {
        usage: { promptTokens: 8, completionTokens: 12, totalTokens: 20 },
        timings: {
          promptMs: 5,
          promptPerSecond: 200,
          promptPerTokenMs: 0.005,
          predictedMs: 300,
          predictedPerSecond: 40,
          predictedPerTokenMs: 0.0012,
        },
      }),
    );
    emitToActiveTurn(finish(requestId, 3, "stop"));
    await closeActiveTurn("completed");

    // La confirmación llevó las métricas REALES del motor (no inventadas).
    const confirmCall = backend.lastCall("experimental_turn_confirm");
    const finishPayload = (
      confirmCall.args.input as { finish: Record<string, unknown> }
    ).finish;
    expect(finishPayload.status).toBe("completed");
    expect(finishPayload.usage).toEqual({
      promptTokens: 8,
      completionTokens: 12,
      totalTokens: 20,
    });
    expect(finishPayload.finishReason).toBe("stop");
    // El rendimiento de la cabecera exhibe lo informado.
    expect(document.body.textContent).toContain("12 tokens");
    // T3b: formato «tok/s» (antes «token/s»).
    // T3b · fase 4a: en español la velocidad usa coma decimal, como el resto de cifras.
    expect(document.body.textContent).toContain("40,0 tok/s");
    // El registro terminal quedó sellado con el estado coherente.
    const assistant = backend.row(activeConversationId()!, assistantMessageId()!);
    expect(assistant.status).toBe("completed");
    expect(
      assistant.status !== null && isTerminalStoredStatus(assistant.status),
    ).toBe(true);
  });
});

/* ════════════ T0.I5 — conversaciones persistentes en la UI ════════════ */

/** Fila de mensaje sembrada en la base (la hidratación la consume tal cual). */
function seededMessage(
  conversationId: string,
  id: string,
  role: "user" | "assistant",
  content: string,
  createdAtMs: number,
): MessageRecordDto {
  return {
    id,
    conversationId,
    seq: 0,
    role,
    content,
    reasoningContent: null,
    status: role === "assistant" ? "completed" : null,
    requestId: null,
    profileId: null,
    modelId: null,
    finishReason: null,
    error: null,
    usage: null,
    timings: null,
    createdAtMs,
  };
}

/** Siembra dos conversaciones persistidas en el doble del backend (lo que
 *  una ejecución anterior dejó en la base). */
function seedTwoConversations(): void {
  backend.seedConversation(
    {
      id: "conv-semilla-1",
      title: "Conversación sembrada una",
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 1000,
      updatedAtMs: 2000,
    },
    [
      seededMessage("conv-semilla-1", "conv-semilla-1-user", "user", "hola", 1000),
      seededMessage("conv-semilla-1", "conv-semilla-1-a", "assistant", "respuesta", 1001),
    ],
  );
  backend.seedConversation(
    {
      id: "conv-semilla-2",
      title: "Conversación sembrada dos",
      systemPrompt: null,
      profileId: null,
      modelId: null,
      createdAtMs: 2500,
      updatedAtMs: 3000,
    },
    [],
  );
}

describe("AI Workspace experimental — conversaciones persistentes (T0.I5)", () => {
  it("al iniciar carga el listado almacenado y lo exhibe (StrictMode: lectura única)", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    // Ambas conversaciones almacenadas se exhiben en la barra lateral.
    const aside = conversationAside();
    expect(
      within(aside).getByText("Conversación sembrada una"),
    ).toBeTruthy();
    expect(
      within(aside).getByText("Conversación sembrada dos"),
    ).toBeTruthy();
    // El historial hidratado llega entero. T3b quitó el número de mensajes
    // de la fila (petición expresa): el mismo hecho se comprueba en el
    // estado del controlador que alimentaba ese número.
    expect(
      getExperimentalRuntime()
        .controller.getSnapshot()
        .conversations.find((c) => c.id === "conv-semilla-1")?.messages.length,
    ).toBe(2);
    // StrictMode: el listado se lee UNA sola vez (el arranque es idempotente).
    expect(backend.callCount("experimental_conversations_list")).toBe(1);
    // La conversación más reciente (orden del store) queda activa.
    expect(activeConversationId()).toBe("conv-semilla-2");
    expectOnlyExperimentalCommands();
  });

  it("renombrar desde la UI persiste el título en la base y en la memoria", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    // Entra en edición de título (botón de renombrar de la primera fila).
    openRowMenu("Conversación sembrada una");
    fireEvent.click(
      within(conversationAside()).getByRole("button", {
        name: "Renombrar Conversación sembrada una",
      }),
    );
    await drain();
    const input = within(conversationAside()).getByRole("textbox", {
      name: "Nuevo título de Conversación sembrada una",
    }) as HTMLInputElement;
    // T0.I5-B: edición REAL de teclado (la asignación programática no
    // ejercita el defecto del WebView): seleccionar todo y teclear el nuevo
    // título carácter a carácter.
    pressSelectAll(input);
    typeKeys(input, "Título renombrado");
    expect(input.value).toBe("Título renombrado");
    await act(async () => {
      fireEvent.click(
        within(conversationAside()).getByRole("button", { name: "Guardar" }),
      );
      await sleep(30);
    });

    // La base (fuente de verdad) lleva el nuevo título…
    expect(
      backend.conversations.get("conv-semilla-1")!.record.title,
    ).toBe("Título renombrado");
    // …y la memoria también (la fila se exhibe renombrada).
    expect(
      within(conversationAside()).getByText("Título renombrado"),
    ).toBeTruthy();
    expect(
      backend.lastCall("experimental_conversation_rename")?.args,
    ).toMatchObject({
      conversationId: "conv-semilla-1",
      newTitle: "Título renombrado",
    });
  });

  it("eliminar desde la UI exige confirmación y persiste el borrado", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    // Pulsar eliminar NO borra: pide confirmación.
    openRowMenu("Conversación sembrada una");
    fireEvent.click(
      within(conversationAside()).getByRole("button", {
        name: "Eliminar Conversación sembrada una",
      }),
    );
    await drain();
    expect(
      conversationAside().textContent,
    ).toContain("¿Eliminar «Conversación sembrada una» y sus mensajes de forma permanente?");
    // La base todavía la tiene (nada se borró sin confirmar).
    expect(backend.conversations.has("conv-semilla-1")).toBe(true);

    // «No» cancela: la conversación sigue.
    fireEvent.click(
      within(conversationAside()).getByRole("button", { name: "No" }),
    );
    await drain();
    expect(backend.conversations.has("conv-semilla-1")).toBe(true);
    expect(
      within(conversationAside()).getByText("Conversación sembrada una"),
    ).toBeTruthy();

    // «Sí, eliminar» borra en la base (fuente de verdad) y en la memoria.
    openRowMenu("Conversación sembrada una");
    fireEvent.click(
      within(conversationAside()).getByRole("button", {
        name: "Eliminar Conversación sembrada una",
      }),
    );
    await drain();
    await act(async () => {
      fireEvent.click(
        within(conversationAside()).getByRole("button", {
          name: "Sí, eliminar",
        }),
      );
      await sleep(30);
    });
    expect(backend.conversations.has("conv-semilla-1")).toBe(false);
    expect(
      within(conversationAside()).queryByText("Conversación sembrada una"),
    ).toBeNull();
    // La otra conversación sigue intacta.
    expect(backend.conversations.has("conv-semilla-2")).toBe(true);
    expect(
      within(conversationAside()).getByText("Conversación sembrada dos"),
    ).toBeTruthy();
  });

  it("las conversaciones sobreviven a un reinicio de la aplicación sobre la misma base", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();
    // Una conversación nueva creada por el usuario en esta ejecución.
    const createdId = await createConversationViaUi();

    // Reinicio: el árbol se desmonta y el runtime se recrea; el backend
    // (la fuente de verdad) SOBREVIVE intacto.
    const listsBeforeRestart =
      backend.callCount("experimental_conversations_list");
    cleanup();
    resetExperimentalRuntimeForTests();
    await mountApp();
    await waitForRouteReady();
    await drain();

    // Las dos sembradas se recuperan automáticamente…
    const aside = conversationAside();
    expect(
      within(aside).getByText("Conversación sembrada una"),
    ).toBeTruthy();
    expect(
      within(aside).getByText("Conversación sembrada dos"),
    ).toBeTruthy();
    // …y la creada en la ejecución anterior también (su fila persistió).
    expect(getExperimentalRuntime().controller.hasConversation(createdId)).toBe(
      true,
    );
    // La nueva ejecución leyó el listado UNA sola vez (StrictMode-safe).
    expect(
      backend.callCount("experimental_conversations_list") - listsBeforeRestart,
    ).toBe(1);
  });
});

/* ════════════ T0.I5-B: edición REAL del campo de renombrado ════════════
 * Garantías fijadas por estas pruebas (todas con edición de teclado real,
 * nunca asignación programática): texto+cursor visibles y campo usable
 * (T0.I5-B, fix de layout: el input ocupa su propia línea — jsdom no hace
 * layout, así que el ancho se verifica por cálculo, no por estas pruebas),
 * tecleo, Backspace/Delete, Ctrl+A y sustitución completa, Enter confirma,
 * Escape cancela, título vacío rechazado, título confirmado persistido y
 * SIN escrituras duplicadas. */

describe("AI Workspace experimental — edición real del campo de renombrado (T0.I5-B)", () => {
  const TITLE = "Conversación sembrada una";

  it("teclear añade caracteres en el cursor y el campo los refleja", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    expect(input.value).toBe(TITLE);

    caretToEnd(input);
    typeKeys(input, "X");
    await drain();
    expect(input.value).toBe(`${TITLE}X`);
    // El cursor queda tras el carácter insertado (texto+cursor visibles).
    expect(input.selectionStart).toBe(input.value.length);
    expect(input.selectionEnd).toBe(input.value.length);

    typeKeys(input, " Y");
    await drain();
    expect(input.value).toBe(`${TITLE}X Y`);
    // Ninguna escritura al almacén: editar NO renombra (solo confirmar).
    expect(backend.callCount("experimental_conversation_rename")).toBe(0);
  });

  it("Backspace borra el carácter anterior al cursor", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    caretToEnd(input);
    pressBackspace(input);
    await drain();
    // Se borra el último carácter del título existente.
    expect(input.value).toBe(TITLE.slice(0, -1));

    // Teclear de nuevo lo restaura (el cursor sigue tras lo borrado).
    typeKeys(input, "a");
    await drain();
    expect(input.value).toBe(TITLE);
    expect(backend.callCount("experimental_conversation_rename")).toBe(0);
  });

  it("Delete borra el carácter en la posición del cursor", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    // Cursor al inicio: Delete borra el primer carácter (no es inerte).
    input.focus();
    input.setSelectionRange(0, 0);
    pressDelete(input);
    await drain();
    expect(input.value).toBe(TITLE.slice(1));

    // Con el cursor al final, Delete no tiene efecto (nada después).
    caretToEnd(input);
    pressDelete(input);
    await drain();
    expect(input.value).toBe(TITLE.slice(1));
  });

  it("Ctrl+A selecciona todo y teclear sustituye el título completo", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    pressSelectAll(input);
    expect(input.selectionStart).toBe(0);
    expect(input.selectionEnd).toBe(TITLE.length);

    typeKeys(input, "Nuevo título");
    await drain();
    // La selección se sustituye: el título viejo desaparece por completo.
    expect(input.value).toBe("Nuevo título");
    expect(backend.callCount("experimental_conversation_rename")).toBe(0);
  });

  it("Enter confirma el renombrado: persiste en la base y cierra la edición", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    pressSelectAll(input);
    typeKeys(input, "Título por Enter");
    await act(async () => {
      fireEvent.keyDown(input, { key: "Enter" });
      await sleep(30);
    });

    // La base (fuente de verdad) lleva el nuevo título…
    expect(
      backend.conversations.get("conv-semilla-1")!.record.title,
    ).toBe("Título por Enter");
    // …exactamente UNA escritura…
    expect(
      backend.lastCall("experimental_conversation_rename")?.args,
    ).toMatchObject({
      conversationId: "conv-semilla-1",
      newTitle: "Título por Enter",
    });
    expect(backend.callCount("experimental_conversation_rename")).toBe(1);
    // …la edición cierra y la fila se exhibe renombrada.
    expect(
      within(conversationAside()).queryByRole("textbox", {
        name: `Nuevo título de ${TITLE}`,
      }),
    ).toBeNull();
    expect(within(conversationAside()).getByText("Título por Enter")).toBeTruthy();
  });

  it("Escape cancela: la edición se cierra sin escribir en la base", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    pressSelectAll(input);
    typeKeys(input, "Texto que NO se guarda");
    await act(async () => {
      fireEvent.keyDown(input, { key: "Escape" });
      await sleep(10);
    });

    // La edición se cierra y el título original se conserva (base y memoria).
    expect(
      within(conversationAside()).queryByRole("textbox", {
        name: `Nuevo título de ${TITLE}`,
      }),
    ).toBeNull();
    expect(
      within(conversationAside()).getByText(TITLE),
    ).toBeTruthy();
    expect(backend.conversations.get("conv-semilla-1")!.record.title).toBe(TITLE);
    expect(backend.callCount("experimental_conversation_rename")).toBe(0);
  });

  it("un título vacío se rechaza y la edición permanece abierta", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    // Borrar TODO el título con edición real: selección + Backspace.
    pressSelectAll(input);
    pressBackspace(input);
    await drain();
    expect(input.value).toBe("");

    await act(async () => {
      fireEvent.keyDown(input, { key: "Enter" });
      await sleep(10);
    });
    // El rechazo se declara y la edición NO se cierra.
    expect(screen.getByText("El nuevo título no puede estar vacío.")).toBeTruthy();
    expect(
      within(conversationAside()).getByRole("textbox", {
        name: `Nuevo título de ${TITLE}`,
      }),
    ).toBeTruthy();
    // La base no se toca.
    expect(backend.conversations.get("conv-semilla-1")!.record.title).toBe(TITLE);
    expect(backend.callCount("experimental_conversation_rename")).toBe(0);

    // Escribir un título válido y confirmar: persiste (el rechazo no bloquea).
    typeKeys(input, "Título válido");
    await act(async () => {
      fireEvent.keyDown(input, { key: "Enter" });
      await sleep(30);
    });
    expect(
      backend.conversations.get("conv-semilla-1")!.record.title,
    ).toBe("Título válido");
    expect(backend.callCount("experimental_conversation_rename")).toBe(1);
  });

  it("«Guardar» confirma con UNA sola escritura (sin duplicados)", async () => {
    seedTwoConversations();
    await mountApp();
    await waitForRouteReady();
    await drain();

    const input = await openRenameEditor(TITLE);
    caretToEnd(input);
    typeKeys(input, "!");
    await act(async () => {
      fireEvent.click(
        within(conversationAside()).getByRole("button", { name: "Guardar" }),
      );
      await sleep(30);
    });

    expect(
      backend.conversations.get("conv-semilla-1")!.record.title,
    ).toBe(`${TITLE}!`);
    // Exactamente una escritura: ni el tecleo ni el clic duplican nada.
    expect(backend.callCount("experimental_conversation_rename")).toBe(1);
    expect(
      within(conversationAside()).getByText(`${TITLE}!`),
    ).toBeTruthy();
  });
});
