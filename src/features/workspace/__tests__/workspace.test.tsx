/**
 * Pruebas de integración del AI Workspace (Fase 2.1E.3B.5).
 *
 * Se ejercita la vista REAL con el stack completo de providers de `main.tsx`
 * más `ConversationProvider`/`SupervisorInferenceBridge` de `App.tsx`, bajo
 * StrictMode, con dos sustitutos controlados:
 * - el puente IPC de Tauri (`invoke`) guionizado en memoria: ningún motor se
 *   consulta, ningún proceso se lanza;
 * - el transporte de inferencia: `FakeTransport` del kit de la 3B.4 — aquí es
 *   DONDE se decide si hay o no inferencia. Ninguna prueba ejecuta inferencia
 *   real ni toca el puerto externo 8081.
 */

import { StrictMode } from "react";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un backend guionizado.
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import { PreferencesProvider } from "../../../lib/preferences";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import {
  MODEL_WATCH_DEADLINE_MS,
  MODEL_WATCH_INTERVAL_MS,
  ManagedEngineStatusProvider,
} from "../../../lib/managedEngineStatus";
import { ConversationController } from "../../../lib/inferenceController";
import type { EngineCheckResultDto } from "../../../lib/engine";
import type {
  ManagedEngineStatusDto,
  SupervisorStatusDto,
} from "../../../lib/supervisor";
import {
  cancelled,
  completed,
  delta,
  deltaReasoningOnly,
  deltaWithReasoning,
  disconnected,
  failed,
  FakeTransport,
  finish,
  metrics as metricsEvent,
  started,
  supervisorStatus,
} from "../../../lib/__tests__/inferenceTestKit";
import { ConversationProvider, SupervisorInferenceBridge } from "../../../lib/inferenceStore";
import { Workspace } from "../Workspace";
import { CHAT_JARGON, CHAT_JARGON_EN } from "../plainText";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { attachmentBudgetChars, formatSize } from "../attachments";
import { meta as metaEvent } from "../../../lib/__tests__/inferenceTestKit";
import { CHAT_SUGGESTIONS, PRIVACY_LINE, WELCOME_TITLE } from "../ChatWelcome";
import {
  ProtectedWorkspaceProvider,
  resetProtectedRuntimeForTests,
} from "../../../lib/protectedWorkspaceStore";
import { fakeProtectedStatus } from "../../../lib/__tests__/protectedWorkspaceTestKit";
import { ui } from "../../../i18n/__tests__/englishKit";
import { ContractShapeError } from "../../../lib/contractError";

beforeAll(() => {
  // Detección de runtime de escritorio (isTauriRuntime): sin esto, todos los
  // providers se comportan como "navegador" y la derivación da `unsupported`.
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

/* ─────────────────── Backend IPC falso guionizado ─────────────────── */

type Script = {
  supervisor?: SupervisorStatusDto[];
  managed?: ManagedEngineStatusDto[];
  external?: EngineCheckResultDto[];
};

const engineCheckPorts: (number | undefined)[] = [];

function installScript(script: Script): void {
  const queues = new Map<string, unknown[]>();
  queues.set("supervisor_status", [...(script.supervisor ?? [])]);
  queues.set("managed_service_status", [...(script.managed ?? [])]);
  queues.set("engine_check", [...(script.external ?? [])]);
  const sticky = new Map<string, unknown>();

  invokeMock.mockImplementation(async (command: string, payload?: unknown) => {
    if (!queues.has(command)) {
      throw new Error(`comando IPC no guionizado en la prueba: ${command}`);
    }
    if (command === "engine_check") {
      engineCheckPorts.push((payload as { port?: number } | undefined)?.port);
    }
    // Pequeña asíncrona: el IPC real nunca resuelve de forma sincrónica.
    await new Promise((resolve) => setTimeout(resolve, 10));
    const queue = queues.get(command) as unknown[];
    if (queue.length > 0) {
      sticky.set(command, queue.shift());
    }
    return sticky.get(command);
  });
}

/* ─────────────────────── Fábricas de estado ─────────────────────── */

/** Id real que Basalt 0.5.7 reporta en `/v1/models` (evidencia 2.1E.3B.5.1). */
const REAL_MODEL_ID = "Qwen3.8-Flash-Next UD-IQ2_XS";
/** Cada mensaje viaja con el identificador que tiene en la interfaz (T8, fase 1a). */
const ID = expect.any(String);

function managedVerified(
  overrides: Partial<ManagedEngineStatusDto> = {},
): ManagedEngineStatusDto {
  return {
    present: true,
    state: "ready",
    generation: 1,
    profileId: "profile-a",
    // Escenario de Basalt (la identidad verificada es la de Basalt): el
    // motor viaja en el DTO desde T1.7B (la interfaz etiqueta por motor).
    engine: "basalt",
    port: 8080,
    url: "http://127.0.0.1:8080",
    checkedAtMs: Date.now(),
    httpStatus: 200,
    identity: "verified",
    serviceVerified: true,
    models: [
      {
        id: REAL_MODEL_ID,
        created: null,
        ownedBy: null,
        status: "loaded",
        asleep: false,
        contextTokens: 4096,
        inputModalities: ["text"],
        outputModalities: ["text"],
      },
    ],
    errorCode: null,
    error: null,
    ...overrides,
  };
}

function managedUnverified(): ManagedEngineStatusDto {
  return managedVerified({
    serviceVerified: false,
    httpStatus: null,
    identity: "notChecked",
    models: [],
  });
}

function externalCheck(ok: boolean): EngineCheckResultDto {
  return {
    engine: "basalt",
    url: "http://127.0.0.1:8081",
    reachable: ok,
    httpStatus: ok ? 200 : null,
    identity: ok ? "verified" : "notChecked",
    models: [],
    checkedAtMs: Date.now(),
    errorCode: ok ? null : "unreachable",
    error: ok ? null : ui("common.data.literal", { text: "conexión rechazada" }),
  };
}

function readyScript(): Script {
  return { supervisor: [supervisorStatus()], managed: [managedVerified()] };
}

/* ─────────────────────────── Arnés ─────────────────────────── */

const navigateMock = vi.fn();

function mountWorkspace(controller: ConversationController) {
  return render(
    <StrictMode>
      <PreferencesProvider>
        <EngineStatusProvider>
          <SupervisorStatusProvider>
            <ManagedEngineStatusProvider>
              <ConversationProvider controller={controller}>
                <SupervisorInferenceBridge />
                <Workspace navigate={navigateMock} />
              </ConversationProvider>
            </ManagedEngineStatusProvider>
          </SupervisorStatusProvider>
        </EngineStatusProvider>
      </PreferencesProvider>
    </StrictMode>,
  );
}

/* ─────────────────────────── Helpers ─────────────────────────── */

function conversationAside(): HTMLElement {
  return screen.getByRole("complementary", { name: "Conversaciones" });
}

function messagesRegion(): HTMLElement {
  return screen.getByRole("region", { name: "Mensajes" });
}

/** T3b: el bloque de rendimiento del panel «Detalles» se llama «Última
 *  respuesta» (era «Rendimiento»); mismo contenido: cifras del motor. */
function perfRegion(): HTMLElement {
  return screen.getByRole("region", { name: "Última respuesta" });
}

/** Una cifra de «Última respuesta», por su nombre. */
function figure(label: string): string | null | undefined {
  const term = within(perfRegion()).getByText(label, { selector: "dt" });
  return term.parentElement?.querySelector("dd")?.textContent;
}

/** Un dato de «Técnico», por su grupo y su nombre. */
function techFact(group: string, label: string): string | null | undefined {
  const facts = within(within(detailsRegion()).getByRole("region", { name: group }));
  return facts.getByText(label, { selector: "dt" }).parentElement?.querySelector("dd")?.textContent;
}

/** T3b: panel «Detalles» completo (la línea técnica pasó a «Técnico»). */
function detailsRegion(): HTMLElement {
  return screen.getByRole("region", { name: "Detalles técnicos" });
}

function messageBox(): HTMLTextAreaElement {
  return screen.getByRole("textbox", { name: "Mensaje" });
}

function clickNewConversation(): void {
  // Cadena exacta (sin regex): el botón de la lista usa el mismo título por
  // defecto («Nueva conversación 0») y no debe confundirse con el de crear.
  fireEvent.click(
    within(conversationAside()).getByRole("button", { name: "Nueva conversación" }),
  );
}

function typeMessage(text: string): void {
  fireEvent.change(messageBox(), { target: { value: text } });
}

function sendButton(): HTMLButtonElement {
  return screen.getByRole("button", { name: /Enviar/ }) as HTMLButtonElement;
}

function clickSend(): void {
  fireEvent.click(sendButton());
}

function clickStop(): void {
  fireEvent.click(screen.getByRole("button", { name: /Detener/ }));
}

/** T3 · fase 4: «Actualizar» pasó de la cabecera al menú del chip
 *  («Motor y modelo»); se abre el menú y se pulsa, igual que haría el usuario. */
function clickRefresh(): void {
  openChipMenu();
  fireEvent.click(screen.getByRole("button", { name: /Actualizar/ }));
}

function openChipMenu(): void {
  const toggle = screen.getByRole("button", { name: "Motor y modelo" });
  if (toggle.getAttribute("aria-expanded") !== "true") fireEvent.click(toggle);
}

/** Botones de conversación en el orden de la barra: desde T3 (fase 2), de la
 *  más reciente a la más antigua (`groupConversations`). */
function conversationButtons(): HTMLElement[] {
  return Array.from(
    conversationAside().querySelectorAll<HTMLButtonElement>(".law-workspace__convo"),
  );
}

/** T3: lo técnico vive en «Detalles», que solo existe en Avanzado. */
function useAdvancedMode(): void {
  localStorage.setItem("law.preferences.v1", JSON.stringify({ userMode: "advanced" }));
}

/** T3b: «Eliminar» vive en el menú «⋯» de cada fila: se abren los menús y
 *  se devuelven sus botones, igual que haría el usuario. */
function deleteButtons(): HTMLElement[] {
  for (const toggle of within(conversationAside()).queryAllByRole("button", {
    name: /^Más acciones para /,
  })) {
    if (toggle.getAttribute("aria-expanded") !== "true") fireEvent.click(toggle);
  }
  return within(conversationAside()).getAllByRole("button", { name: /^Eliminar/ });
}

function assistantBodies(): string[] {
  return Array.from(messagesRegion().querySelectorAll(".law-workspace__message--assistant"))
    .map((node) => {
      const body = node.querySelector(".law-workspace__message-body");
      return body === null ? "" : (body.textContent ?? "");
    });
}

/** Indicador de turno en curso en la cabecera en Sencillo (T3, fase 5); en
 *  Avanzado y en la ventana experimental sigue siendo «Inferencia activa». */
const TURN_BADGE_SIMPLE = "Respondiendo…";

async function waitForBadge(text: string): Promise<void> {
  await waitFor(() => expect(screen.getByText(text)).toBeTruthy());
}

async function waitForNoBadge(text: string): Promise<void> {
  await waitFor(() => expect(screen.queryByText(text)).toBeNull());
}

/** T6 · fase 5: conversaciones que ya existían (el botón «Nueva conversación»
 *  ya no las crea: nacen al enviar). La última queda activa y arriba. */
function withConversations(controller: ConversationController, ...titles: string[]): void {
  act(() => {
    for (const title of titles) controller.createConversation({ title });
  });
}

/** T6 · fase 5: con el motor sin preparar ya se puede escribir; lo que espera
 *  es el envío. Antes se comprobaba el cuadro desactivado; ahora, con texto
 *  puesto, que ni el botón ni Intro envían nada y que el texto sigue ahí. */
function expectOnlySendBlocked(transport: FakeTransport): void {
  expect(messageBox().disabled).toBe(false);
  typeMessage("¿Me oyes?");
  expect(sendButton().disabled).toBe(true);
  clickSend();
  fireEvent.keyDown(messageBox(), { key: "Enter" });
  expect(messageBox().value).toBe("¿Me oyes?");
  expect(transport.sendInputs.length).toBe(0);
  typeMessage("");
}

/** T6 · fase 5d: con el modelo en camino, lo que se envía no llega al motor:
 *  queda esperando (antes el botón estaba bloqueado) y se puede retirar. */
function expectSendWaits(transport: FakeTransport): void {
  expect(messageBox().disabled).toBe(false);
  typeMessage("¿Me oyes?");
  clickSend();
  fireEvent.keyDown(messageBox(), { key: "Enter" });
  expect(messageBox().value).toBe("¿Me oyes?");
  expect(screen.getByText("El mensaje saldrá en cuanto el modelo esté listo.")).toBeTruthy();
  expect(transport.sendInputs.length).toBe(0);
  fireEvent.click(screen.getByRole("button", { name: "No enviarlo todavía" }));
  expect(messageBox().value).toBe("¿Me oyes?");
  typeMessage("");
}

/** Monta el escenario «listo para chatear» y crea una conversación con texto. */
async function sendFromReady(
  transport: FakeTransport,
  text = "Hola motor",
): Promise<void> {
  await waitForBadge("Modelo cargado");
  clickNewConversation();
  typeMessage(text);
  clickSend();
  await waitFor(() => expect(transport.sendInputs.length).toBeGreaterThan(0));
}

/* ─────────────────── Ciclo de vida del arnés ─────────────────── */

beforeEach(() => {
  localStorage.clear();
  engineCheckPorts.length = 0;
  invokeMock.mockReset();
  navigateMock.mockReset();
});

afterEach(() => {
  cleanup();
});

/* ════════════════════ Estado del motor en la cabecera ════════════════════ */

describe("estado real del motor", () => {
  it("sin motor gestionado ni externo: «Sin motor» y envío bloqueado", async () => {
    installScript({
      supervisor: [
        supervisorStatus({
          state: "stopped",
          active: false,
          profileId: null,
          pid: null,
        }),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Sin motor");
    expect(sendButton().disabled).toBe(true);
    expectOnlySendBlocked(transport);
    // T3 · fase 5: en Sencillo el motivo técnico («No hay motor gestionado en
    // ejecución…») se sustituye por el aviso llano con accesos.
    expect(screen.getByRole("note").textContent).toContain(
      "No hay ningún motor en marcha",
    );
    expect(document.body.textContent).not.toMatch(/motor gestionado/);
    expect(transport.sendInputs.length).toBe(0);
  });

  it("motor arrancando: bloqueado hasta que el backend verifique", async () => {
    installScript({
      supervisor: [supervisorStatus({ state: "starting" })],
      managed: [managedUnverified()],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Arrancando…");
    expectSendWaits(transport);
    expect(transport.sendInputs.length).toBe(0);
  });

  it("nunca confunde «servicio verificado» con «listo»: sin modelo no hay chat", async () => {
    installScript({
      supervisor: [supervisorStatus()],
      managed: [managedVerified({ serviceVerified: false })],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    // Primera lectura: vivo pero sin verificar.
    await waitForBadge("Verificando el servicio…");
    expectSendWaits(transport);

    // Verificado pero sin ningún modelo listo: «servicio disponible», sigue sin chat.
    invokeMock.mockImplementation(async (command: string) => {
      await new Promise((resolve) => setTimeout(resolve, 10));
      if (command === "supervisor_status") return supervisorStatus();
      if (command === "managed_service_status")
        return managedVerified({ models: [] });
      throw new Error(`comando IPC no guionizado: ${command}`);
    });
    clickRefresh();
    await waitForBadge("Servicio disponible · sin modelo de chat");
    expectOnlySendBlocked(transport);
    expect(transport.sendInputs.length).toBe(0);
  });

  it("servicio verificado con modelo real y perfil vivo: chat habilitado con datos reales", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Modelo cargado");
    // T6 · fase 5: sin conversación activa ya se escribe y se puede enviar
    // (antes el cuadro esperaba a que se creara una).
    expect(conversationButtons()).toHaveLength(0);
    expect(messageBox().disabled).toBe(false);
    typeMessage("hola");
    expect(sendButton().disabled).toBe(false);
    clickNewConversation();
    expect(messageBox().disabled).toBe(false);
    // Sencillo: el modelo real se ve; perfil y contexto (técnicos) no.
    // T3b: el modelo aparece también en la bienvenida («Responde …»); se
    // comprueba en el chip del cuadro de escritura, como antes de T3b.
    expect(
      within(screen.getByRole("status", { name: "Estado del chat" })).getByText(REAL_MODEL_ID),
    ).toBeTruthy();
    expect(screen.queryByText("profile-a")).toBeNull();
    expect(screen.queryByText(/4[\s.,\u00A0]*096 tokens/)).toBeNull();

    // T3: perfil y contexto se movieron a «Detalles» (Avanzado): mismos datos
    // reales, mismo montaje.
    cleanup();
    useAdvancedMode();
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    const details = screen.getByRole("region", { name: "Detalles técnicos" });
    expect(within(details).getByText("profile-a")).toBeTruthy();
    // Agrupación de miles según locale del entorno (4.096 / 4096 / 4 096).
    expect(within(details).getByText(/4[\s.,\u00A0]*096 tokens/)).toBeTruthy();
    // T6 · fase 5: también está en la bienvenida; aquí importa el del chip.
    expect(
      within(screen.getByRole("status", { name: "Estado del chat" })).getByText(REAL_MODEL_ID),
    ).toBeTruthy();
  });

  it("varios modelos listos: aparece el selector, bloquea hasta elegir", async () => {
    const segundo = {
      id: "Modelo-B-Q4_K_M",
      created: null,
      ownedBy: null,
      status: "loaded" as const,
      asleep: false,
      contextTokens: 8192,
      inputModalities: ["text"],
      outputModalities: ["text"],
    };
    installScript({
      supervisor: [supervisorStatus()],
      managed: [
        managedVerified({ models: [managedVerified().models[0], segundo] }),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Servicio disponible · elige el modelo");
    clickNewConversation();
    // Con varios elegibles el frontend no elige por su cuenta: no se puede
    // enviar hasta elegir.
    expectOnlySendBlocked(transport);
    expect(transport.sendInputs.length).toBe(0);

    const select = screen.getByRole("combobox", {
      name: "Modelo",
    }) as HTMLSelectElement;
    expect(within(select).getAllByRole("option")).toHaveLength(3); // placeholder + 2
    fireEvent.change(select, { target: { value: segundo.id } });

    await waitForBadge("Modelo cargado");
    expect(messageBox().disabled).toBe(false);
    typeMessage("elegido");
    expect(sendButton().disabled).toBe(false);
    clickSend();
    await waitFor(() => expect(transport.sendInputs.length).toBe(1));
    // La elección viaja como id exacto al controlador/backend.
    expect(transport.sendInputs[0].model).toBe(segundo.id);
  });

  it("solo motor externo accesible: se declara solo lectura y jamás se envía nada", async () => {
    localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ enginePort: 8081 }),
    );
    installScript({
      supervisor: [
        supervisorStatus({
          state: "stopped",
          active: false,
          profileId: null,
          pid: null,
        }),
      ],
      external: [externalCheck(true)],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Solo motor externo (accesible)");
    expect(engineCheckPorts).toContain(8081);
    expectOnlySendBlocked(transport);
    // T3 · fase 5: en Sencillo la declaración técnica («El motor externo es
    // solo lectura…») se sustituye por el aviso llano: el chat necesita un
    // motor de la app.
    expect(screen.getByRole("note").textContent).toContain(
      "No hay ningún motor en marcha",
    );
    expect(transport.sendInputs.length).toBe(0);
  });

  it("externo inalcanzable declarado por engine_check sigue siendo «Sin motor»", async () => {
    localStorage.setItem("law.preferences.v1", JSON.stringify({ enginePort: 8081 }));
    installScript({
      supervisor: [
        supervisorStatus({
          state: "stopped",
          active: false,
          profileId: null,
          pid: null,
        }),
      ],
      external: [externalCheck(false)],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Sin motor");
    expect(screen.queryByText(/Solo motor externo/)).toBeNull();
  });

  it("sin primera lectura terminada no se afirma nada", async () => {
    // `invoke` nunca resuelve: la primera lectura sigue sin terminar.
    invokeMock.mockImplementation(() => new Promise(() => undefined));
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    expect(screen.getByText("Consultando el estado del motor…")).toBeTruthy();
    expect(sendButton().disabled).toBe(true);
    expect(transport.sendInputs.length).toBe(0);
  });

  it("montar el workspace no lanza ninguna inferencia ni consulta extra", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Modelo cargado");
    // El transporte de inferencia es la única vía de envío: sigue vacío.
    expect(transport.sendInputs.length).toBe(0);
    expect(transport.pendingSends).toBe(0);
    const commands = invokeMock.mock.calls.map(([command]) => String(command));
    expect(commands).not.toContain("basalt_chat_send");
    // Sin puerto externo configurado, el Workspace no consulta ningún motor externo.
    expect(commands).not.toContain("engine_check");
  });

  it("enlace a Motores navega sin tocar nada", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Modelo cargado");
    // T3 · fase 4: el enlace pasó de la cabecera al menú del chip.
    openChipMenu();
    fireEvent.click(screen.getByRole("button", { name: "Motores" }));
    expect(navigateMock).toHaveBeenCalledWith("engine-studio");
    expect(transport.sendInputs.length).toBe(0);
  });
});

/* ════════ T3 · fase 4: menos ruido (estado una sola vez, en el chip) ════════ */

describe("estado del motor solo en el chip (T3, fase 4)", () => {
  it("la cabecera ya no repite estado, «Actualizar» ni «Motores»", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    clickNewConversation();

    const header = document.querySelector(".law-chat__header") as HTMLElement;
    expect(header.textContent).not.toContain("Modelo cargado");
    expect(within(header).queryByRole("button", { name: /Actualizar/ })).toBeNull();
    expect(within(header).queryByRole("button", { name: "Motores" })).toBeNull();
    // Cerrado, el menú no se ve: el único estado visible es el del chip.
    expect(screen.queryByRole("button", { name: /Actualizar/ })).toBeNull();
    expect(screen.queryByRole("group", { name: "Motor y modelo" })).toBeNull();
    expect(screen.getByRole("status", { name: "Estado del chat" }).textContent).toContain(
      REAL_MODEL_ID,
    );
  });

  it("el menú del chip muestra el estado del motor y sus accesos; Escape lo cierra", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");

    const toggle = screen.getByRole("button", { name: "Motor y modelo" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    const menu = screen.getByRole("group", { name: "Motor y modelo" });
    expect(within(menu).getByText("Modelo cargado")).toBeTruthy();
    expect(within(menu).getByRole("button", { name: /Actualizar/ })).toBeTruthy();
    expect(within(menu).getByRole("button", { name: "Motores" })).toBeTruthy();

    fireEvent.keyDown(document, { key: "Escape" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByRole("group", { name: "Motor y modelo" })).toBeNull();
  });

  it("«Actualizar» del menú vuelve a consultar el estado real y cierra el menú", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    const before = invokeMock.mock.calls.filter(([cmd]) => cmd === "supervisor_status").length;

    clickRefresh();
    await waitFor(() =>
      expect(
        invokeMock.mock.calls.filter(([cmd]) => cmd === "supervisor_status").length,
      ).toBeGreaterThan(before),
    );
    expect(screen.queryByRole("group", { name: "Motor y modelo" })).toBeNull();
  });
});

/* ════════════ Carga del modelo dentro de la misma generación ════════════ */

describe("carga del modelo sin intervención (2.1E.3B.6.5)", () => {
  it("servicio `ready` con modelo `loading`: chat bloqueado y se desbloquea solo, sin «Actualizar»", async () => {
    // REGRESIÓN: el motor termina de cargar el modelo dentro de la MISMA
    // generación. Antes, la tarjeta y el Workspace no volvían a consultar
    // nunca el servicio: el modelo cargado aparecía solo pulsando «Actualizar».
    const loadedModel = managedVerified().models[0];
    installScript({
      supervisor: [supervisorStatus()],
      managed: [
        // Primera lectura: servicio verificado, modelo aún declarado `loading`.
        managedVerified({
          models: [{ ...loadedModel, status: "loading", asleep: null }],
        }),
        // El motor termina de cargar: misma generación, ahora `loaded`.
        managedVerified(),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    // Mientras carga: estado honesto y chat bloqueado (no se inventa
    // disponibilidad; el bloqueo es el contrato de `deriveWorkspaceEngineView`).
    await waitForBadge("Servicio disponible · sin modelo de chat");
    clickNewConversation();
    expectSendWaits(transport);
    expect(sendButton().disabled).toBe(true);
    expect(transport.sendInputs.length).toBe(0);

    // La vigilancia del contexto re-consulta `managed_service_status` con
    // cadencia moderada (2,5 s) y pinta el resultado real sin interacción.
    await waitFor(() => expect(screen.getByText("Modelo cargado")).toBeTruthy(), {
      timeout: 4_500,
    });
    expect(messageBox().disabled).toBe(false);
    // El envío se habilita solo al escribir (contrato de `canSend`), sin tocar
    // «Actualizar»: la transición la produjo la vigilancia del contexto.
    typeMessage("hola");
    expect(sendButton().disabled).toBe(false);
    expect(transport.sendInputs.length).toBe(0);
  });

  it("mientras el modelo carga, la cabecera dice que se comprobará sola y el chat sigue bloqueado", async () => {
    const loadedModel = managedVerified().models[0];
    installScript({
      supervisor: [supervisorStatus()],
      managed: [
        managedVerified({ models: [{ ...loadedModel, status: "loading", asleep: null }] }),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    // DEFECTO B (2.1E.3B.6.5.1): el contexto ya exponía `modelWatching`, pero
    // ninguna pantalla lo mostraba: el usuario veía un chat bloqueado sin saber
    // que la app estaba volviendo a comprobar. Debe ser visible.
    await waitForBadge("Servicio disponible · sin modelo de chat");
    const watching = await screen.findByText(/Cargando modelo/);
    expect(watching.getAttribute("role")).toBe("status");
    expect(watching.textContent).toMatch(/comprobará automáticamente/);

    // Visible pero SIN inventar disponibilidad: el bloqueo es el contrato de
    // `deriveWorkspaceEngineView` y el aviso no lo relaja.
    clickNewConversation();
    expectSendWaits(transport);
    expect(sendButton().disabled).toBe(true);
    expect(transport.sendInputs.length).toBe(0);
    // El aviso es observación, no avería.
    expect(watching.textContent).not.toMatch(/error|fallo|ca[íi]do|no responde/i);
  });

  it("el aviso de carga desaparece cuando el modelo queda cargado", async () => {
    const loadedModel = managedVerified().models[0];
    installScript({
      supervisor: [supervisorStatus()],
      managed: [
        managedVerified({ models: [{ ...loadedModel, status: "loading", asleep: null }] }),
        managedVerified(),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitFor(() => expect(screen.queryByText(/Cargando modelo/)).toBeTruthy(), {
      timeout: 2_500,
    });
    await waitFor(() => expect(screen.getByText("Modelo cargado")).toBeTruthy(), {
      timeout: 4_500,
    });
    // Sin carga que vigilar, el aviso se retira: nada que parezca permanente.
    expect(screen.queryByText(/Cargando modelo/)).toBeNull();
  });
});

/* ════════ Indicación contextual del composer (T0.I6-A, Objetivo 3) ════════ */

describe("indicación contextual junto al campo de escritura (T0.I6-A)", () => {
  function composerRegion(): HTMLElement {
    return screen.getByRole("region", { name: "Composer" });
  }

  function composerStatus(): HTMLElement {
    // La indicación contextual es un `role=status` con aria-label propio.
    return screen.getByRole("status", { name: "Estado del chat" });
  }

  it("motor detenido: la indicación lo distingue junto al campo", async () => {
    installScript({
      supervisor: [
        supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null }),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Sin motor");
    // La explicación completa sigue en su sitio (cabecera/composer) y la
    // indicación contextual distingue la situación junto al campo.
    const status = composerStatus();
    expect(composerRegion().contains(status)).toBe(true);
    expect(status.textContent).toContain("Motor detenido");
    // El bloqueo es del motor (no la ausencia de conversación): se escribe,
    // pero no se envía.
    clickNewConversation();
    expectOnlySendBlocked(transport);
  });

  it("modelo cargándose: lo declara junto al campo y pasa a disponible solo", async () => {
    const loadedModel = managedVerified().models[0];
    installScript({
      supervisor: [supervisorStatus()],
      managed: [
        managedVerified({ models: [{ ...loadedModel, status: "loading", asleep: null }] }),
        managedVerified(),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    // Mientras el motor declara carga: la indicación lo dice junto al campo
    // (la cabecera ya lo decía; ahora el composer también), sin porcentajes.
    await waitFor(() =>
      expect(composerStatus().textContent).toContain("Modelo cargándose…"),
    );
    expect(composerStatus().textContent).not.toMatch(/\d+\s*%/);
    // El bloqueo es la carga del modelo (no la ausencia de conversación).
    clickNewConversation();
    expectSendWaits(transport);

    // La vigilancia del contexto re-consulta sola: al cargar el modelo, la
    // indicación pasa a «disponible» sin intervención del usuario.
    await waitFor(
      () => expect(composerStatus().textContent).toContain("Modelo disponible"),
      { timeout: 4_500 },
    );
    expect(messageBox().disabled).toBe(false);
  });

  it("generación activa y cancelación solicitada: la indicación sigue al turno", async () => {
    // T3 · fase 5: comprueba textos técnicos (códigos, «(local)», fases
    // técnicas), que desde la fase 5 son de Avanzado; aserciones intactas.
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Largo");
    // Turno en vuelo: generación activa junto al campo.
    await waitFor(() =>
      expect(composerStatus().textContent).toContain("Generación activa…"),
    );
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, "Escribiendo"));
    });

    // Cancelación SOLICITADA (la parada es local: el motor no la confirma).
    clickStop();
    await waitFor(() =>
      expect(composerStatus().textContent).toContain("Cancelación solicitada"),
    );
    expect(composerStatus().textContent).toContain("local");

    // Terminal recibido: el turno cierra y la indicación vuelve al estado
    // real del motor (modelo disponible).
    act(() => {
      transport.resolveCancel("req-1", "cancelled");
      transport.emit(cancelled("req-1"));
    });
    await waitFor(() =>
      expect(composerStatus().textContent).toContain("Modelo disponible"),
    );
  });
});

/* ════════ Agotamiento del plazo automático (defecto B, reloj falso) ════════ */

/**
 * El plazo de vigilancia son 300 s reales, así que estas pruebas necesitan
 * reloj falso para recorrerlo: se avanza el reloj y se comprueba qué pinta la
 * interfaz en el límite. Las promesas del IPC guionizado (10 ms) se drenan con
 * el mismo avance, y las aserciones son directas (sin `waitFor`), porque con
 * relojes falsos el sondeo de `waitFor` no avanzaría.
 */
describe("aviso de plazo agotado (2.1E.3B.6.5.1)", () => {
  const loadingManaged = (): ManagedEngineStatusDto => {
    const loadedModel = managedVerified().models[0];
    return managedVerified({
      models: [{ ...loadedModel, status: "loading", asleep: null }],
    });
  };

  async function advance(ms: number): Promise<void> {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(ms);
    });
  }

  function managedQueries(): number {
    return invokeMock.mock.calls.filter(([command]) => command === "managed_service_status")
      .length;
  }

  it("agotado el plazo, la cabecera lo declara, el chat sigue bloqueado y no se pinta un fallo", async () => {
    vi.useFakeTimers();
    try {
      installScript({ supervisor: [supervisorStatus()], managed: [loadingManaged()] });
      const transport = new FakeTransport();
      await act(async () => {
        mountWorkspace(new ConversationController({ transport }));
      });
      await advance(50);

      // Primero, el aviso de observación mientras la vigilancia está viva.
      expect(screen.getByText(/Cargando modelo/).getAttribute("role")).toBe("status");

      // Toda la ventana de observación: el motor nunca afirma el modelo.
      await advance(MODEL_WATCH_DEADLINE_MS - 5_000);
      expect(screen.getByText(/Cargando modelo/)).toBeTruthy();
      expect(screen.queryByText(/agotado el tiempo de comprobación/)).toBeNull();
      const beforeEnd = managedQueries();
      expect(beforeEnd, "la vigilancia sondeó durante todo el plazo").toBeGreaterThan(100);

      // El límite: se DECLARA el agotamiento, con las dos cosas que el usuario
      // necesita: que puede seguir cargando y que «Actualizar» vuelve a mirar.
      await advance(10_000);
      const exhausted = screen.getByText(/agotado el tiempo de comprobación/);
      expect(exhausted.getAttribute("role")).toBe("status");
      expect(exhausted.textContent).toMatch(/puede seguir cargándose/);
      expect(exhausted.textContent).toMatch(/Actualizar/);
      // El aviso de observación se retira: ya no hay comprobación automática.
      expect(screen.queryByText(/Cargando modelo/)).toBeNull();

      // Y no es un fallo: el estado real del motor se conserva tal cual lo
      // afirmó el backend (listo, sin modelo de chat), sin «error» inventado.
      expect(screen.getByText("Servicio disponible · sin modelo de chat")).toBeTruthy();
      expect(exhausted.textContent).not.toMatch(/error|fallo|ca[íi]do|no responde/i);
      expect(document.body.textContent).not.toMatch(/fallo del motor/i);

      // El chat sigue bloqueado: agotado el plazo no se concede disponibilidad.
      clickNewConversation();
      expectOnlySendBlocked(transport);
      expect(sendButton().disabled).toBe(true);
      typeMessage("hola");
      expect(sendButton().disabled).toBe(true);
      expect(transport.sendInputs.length).toBe(0);

      // Reposo real: ningún sondeo tras la declaración del agotamiento.
      const atEnd = managedQueries();
      await advance(60_000);
      expect(managedQueries(), "plazo agotado: sin temporizadores sondeando").toBe(atEnd);
    } finally {
      vi.useRealTimers();
    }
  });

  it("«Actualizar» tras el agotamiento reabre la observación (el aviso de carga vuelve)", async () => {
    vi.useFakeTimers();
    try {
      installScript({ supervisor: [supervisorStatus()], managed: [loadingManaged()] });
      const transport = new FakeTransport();
      await act(async () => {
        mountWorkspace(new ConversationController({ transport }));
      });
      // Primera lectura publicada: el plazo empieza a contar al observar la
      // carga, así que se deja resolver el IPC antes de recorrerlo.
      await advance(50);
      expect(screen.getByText(/Cargando modelo/)).toBeTruthy();

      await advance(MODEL_WATCH_DEADLINE_MS + 10_000);
      expect(screen.getByText(/agotado el tiempo de comprobación/)).toBeTruthy();

      clickRefresh();
      await advance(50);
      expect(screen.queryByText(/agotado el tiempo de comprobación/)).toBeNull();
      expect(screen.getByText(/Cargando modelo/)).toBeTruthy();

      // Y la vigilancia nueva vuelve a sondear de verdad.
      const live = managedQueries();
      await advance(MODEL_WATCH_INTERVAL_MS * 2);
      expect(managedQueries()).toBeGreaterThan(live);

      // Sigue sin haber modelo elegible: nada llega al motor.
      expectSendWaits(transport);
      expect(transport.sendInputs.length).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
});

/* ═══════════════════ Conversaciones y composer ═══════════════════ */

describe("conversaciones y composer", () => {
  it("una conversación nace al enviar, seleccionada; con dos, la selección cambia al pulsar", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    // T6 · fase 5: ni entrar ni «Nueva conversación» crean nada (antes el
    // botón dejaba una vacía en la lista); la conversación nace al enviar.
    await waitForBadge("Modelo cargado");
    expect(conversationButtons().length).toBe(0);
    clickNewConversation();
    clickNewConversation();
    expect(conversationButtons().length).toBe(0);

    typeMessage("la primera");
    clickSend();
    await waitFor(() => expect(conversationButtons().length).toBe(1));
    let buttons = conversationButtons();
    expect(buttons[0].getAttribute("aria-pressed")).toBe("true");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);

    // En la pantalla de la nueva, ninguna de la lista está seleccionada.
    clickNewConversation();
    expect(conversationButtons()[0].getAttribute("aria-pressed")).toBe("false");

    // La segunda queda activa y ARRIBA (T3: la barra va de la más reciente a
    // la más antigua).
    typeMessage("la segunda");
    clickSend();
    await waitFor(() => expect(conversationButtons().length).toBe(2));
    buttons = conversationButtons();
    expect(buttons[0].textContent).toContain("la segunda");
    expect(buttons[0].getAttribute("aria-pressed")).toBe("true");
    expect(buttons[1].getAttribute("aria-pressed")).toBe("false");

    fireEvent.click(buttons[1]);
    buttons = conversationButtons();
    expect(buttons[0].getAttribute("aria-pressed")).toBe("false");
    expect(buttons[1].getAttribute("aria-pressed")).toBe("true");
  });

  it("envío por botón: mensaje visible y contrato messages hacia el backend", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    const controller = new ConversationController({ transport });
    mountWorkspace(controller);

    await sendFromReady(transport, "Hola motor");
    expect(assistantBodies().length).toBe(1);
    // El texto aparece en el mensaje y como título de la conversación.
    expect(within(messagesRegion()).getByText("Hola motor")).toBeTruthy();
    expect(within(conversationAside()).getByText("Hola motor")).toBeTruthy();

    const input = transport.sendInputs[0];
    expect(input.profileId).toBe("profile-a");
    expect(input.stream).toBe(true);
    expect(input.messages).toEqual([{ id: ID, role: "user", content: "Hola motor" }]);
  });

  it("Enter envía; Shift+Enter y composición IME no", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Modelo cargado");
    clickNewConversation();
    typeMessage("Por teclado");

    fireEvent.keyDown(messageBox(), {
      key: "Enter",
      shiftKey: true,
    });
    expect(transport.sendInputs.length).toBe(0);

    // IME: Enter confirma el candidato en composición, no envía.
    fireEvent.keyDown(messageBox(), { key: "Enter", isComposing: true });
    expect(transport.sendInputs.length).toBe(0);

    fireEvent.keyDown(messageBox(), { key: "Enter" });
    await waitFor(() => expect(transport.sendInputs.length).toBe(1));
  });

  it("mensaje vacío: botón deshabilitado y Enter no envía", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await waitForBadge("Modelo cargado");
    clickNewConversation();
    expect(sendButton().disabled).toBe(true);
    fireEvent.keyDown(messageBox(), { key: "Enter" });
    typeMessage("   ");
    expect(sendButton().disabled).toBe(true);
    fireEvent.keyDown(messageBox(), { key: "Enter" });
    expect(transport.sendInputs.length).toBe(0);
  });

  it("el borrador se conserva por conversación al cambiar de selección", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    const controller = new ConversationController({ transport });
    withConversations(controller, "Primera", "Segunda");
    mountWorkspace(controller);

    await waitForBadge("Modelo cargado");
    // T3: la última queda arriba; la primera es la segunda de la lista.
    fireEvent.click(conversationButtons()[1]);
    typeMessage("Borrador de la primera");

    // T6 · fase 5: la conversación nueva tiene su propio borrador.
    clickNewConversation();
    expect(messageBox().value).toBe("");
    typeMessage("Borrador de la nueva");

    fireEvent.click(conversationButtons()[0]);
    expect(messageBox().value).toBe("");
    fireEvent.click(conversationButtons()[1]);
    expect(messageBox().value).toBe("Borrador de la primera");
    clickNewConversation();
    expect(messageBox().value).toBe("Borrador de la nueva");
    expect(transport.sendInputs.length).toBe(0);
  });

  it("no se puede borrar una conversación con inferencia en curso: se declara", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "No me borres");
    await waitForBadge(TURN_BADGE_SIMPLE);

    fireEvent.click(deleteButtons()[0]);
    await waitFor(() =>
      expect(
        screen.getByText(/No se pudo eliminar «No me borres»/),
      ).toBeTruthy(),
    );
    expect(conversationButtons().length).toBe(1);
    expect(transport.cancelCalls.length).toBe(0);
  });
});

/* ═════════════════ Turns de inferencia (streaming real) ═════════════════ */

describe("turnos de inferencia", () => {
  /** Arranca un turno y lo deja en streaming con el primer fragmento. */
  async function streamFirstDelta(transport: FakeTransport, text = "Respuesta"): Promise<void> {
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, text));
    });
    await waitFor(() => expect(assistantBodies()).toContain(text));
  }

  it("streaming: texto parcial visible y badge «Generando…»", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Cuéntame");
    expect(screen.getByText(TURN_BADGE_SIMPLE)).toBeTruthy();
    await streamFirstDelta(transport, "Hola,");
    expect(within(messagesRegion()).getByText("Generando…")).toBeTruthy();
  });

  it("razonamiento del motor: <details> cerrado por defecto y jamás mezclado", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Razona");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(deltaWithReasoning("req-1", 1, "Cuatro.", "Pienso, luego respondo"));
    });
    await waitFor(() => expect(assistantBodies()).toContain("Cuatro."));

    const details = messagesRegion().querySelector("details.law-workspace__reasoning");
    expect(details).not.toBeNull();
    expect(details!.hasAttribute("open")).toBe(false);
    // T3 · fase 4: con respuesta ya llegando, el resumen es «Ver razonamiento»
    // (antes se comprobaba que contuviera «Razonamiento»; ahora, el texto exacto).
    expect(details!.querySelector("summary")?.textContent).toBe("Ver razonamiento");
    expect(details!.querySelector(".law-workspace__reasoning-body")?.textContent).toBe(
      "Pienso, luego respondo",
    );
    // El razonamiento no se mezcló con el contenido.
    expect(assistantBodies()[0]).toBe("Cuatro.");
  });

  it("turno completado: métricas reales del motor en «Detalles»", async () => {
    // T3: «Rendimiento» vive en «Detalles» (Avanzado).
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Mediste");
    await streamFirstDelta(transport, "Listo.");
    act(() => {
      transport.emit(
        metricsEvent("req-1", 2, {
          usage: { promptTokens: 10, completionTokens: 42, totalTokens: 52 },
          timings: {
            promptMs: null,
            promptPerSecond: null,
            promptPerTokenMs: null,
            predictedMs: 800,
            predictedPerSecond: 52.5,
            predictedPerTokenMs: null,
          },
        }),
      );
      transport.emit(finish("req-1", 2, "stop"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge("Generando…");
    await waitForNoBadge("Inferencia activa");

    // T6 · fase 5: bajo la respuesta ya no hay cifras; están en «Detalles».
    expect(messagesRegion().querySelector(".law-workspace__message-footer")).toBeNull();
    // Sin la hora: a las 17:42 fallaba.
    const shown = messagesRegion().textContent?.replace(/\d{1,2}:\d{2}/g, "");
    expect(shown).not.toMatch(/42|tok\/s/);
    const perf = perfRegion().textContent ?? "";
    expect(perf).toContain("42 tokens");
    // T3b: formato «tok/s» (antes «token/s»).
    // T3b · fase 4a: en español la velocidad usa coma decimal, como el resto de cifras.
    expect(perf).toContain("52,5 tok/s");
    // T3b: el tiempo de escritura pasó de «Última respuesta» (que muestra la
    // duración, aquí sin dato porque falta la lectura) a «Técnico».
    expect(techFact("La última respuesta", "Escribiendo")).toBe("800 ms");
  });

  it("métricas ausentes: «no disponible», nunca estimadas", async () => {
    // T3: «Rendimiento» vive en «Detalles» (Avanzado).
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Sin métricas");
    await streamFirstDelta(transport, "Vale.");
    act(() => {
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge("Inferencia activa");

    // T6 · fase 5: la explicación pasó con las cifras a «Última respuesta».
    expect(perfRegion().textContent).toContain(
      "El motor no envió métricas para este turno.",
    );
    expect(perfRegion().textContent).toContain("no disponible");
    expect(perfRegion().textContent).not.toContain("tok/s");
  });

  it("cancelación local: Detener invía el cancel y el terminal cierra el turno", async () => {
    // T3 · fase 5: comprueba textos técnicos (códigos, «(local)», fases
    // técnicas), que desde la fase 5 son de Avanzado; aserciones intactas.
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Demasiado largo");
    await streamFirstDelta(transport, "Todavía escribiendo");

    clickStop();
    expect(transport.cancelCalls).toEqual(["req-1"]);
    expect(within(messagesRegion()).getByText("Cancelando (local)…")).toBeTruthy();

    act(() => {
      transport.resolveCancel("req-1", "cancelled");
      transport.emit(cancelled("req-1"));
    });
    await waitForNoBadge("Inferencia activa");
    expect(within(messagesRegion()).getByText("Cancelada (cierre local)")).toBeTruthy();
    // El parcial se conserva: el cancel no tira lo ya recibido.
    expect(assistantBodies()).toContain("Todavía escribiendo");
  });

  it("cancelación incierta: respuesta ajena se declara, no se inventa el cierre", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Cancela esto");
    await streamFirstDelta(transport, "Parcial");

    clickStop();
    // El backend responde con un requestId que no es el de la petición.
    act(() => {
      transport.resolveCancel("req-de-otro", "cancelled");
    });
    await waitFor(() =>
      expect(screen.getAllByText("Cancelación incierta").length).toBeGreaterThan(0),
    );
    expect(screen.getByText(TURN_BADGE_SIMPLE)).toBeTruthy();
  });

  it("parcial conservado tras un fallo del flujo, con el error declarado", async () => {
    // T3 · fase 5: comprueba textos técnicos (códigos, «(local)», fases
    // técnicas), que desde la fase 5 son de Avanzado; aserciones intactas.
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Falla a mitad");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, "Parte útil"));
      transport.emit(failed("req-1", "streamAborted", "el flujo se abortó"));
    });
    await waitFor(() => expect(assistantBodies()).toContain("Parte útil"));
    expect(within(messagesRegion()).getByText("Fallida")).toBeTruthy();
    expect(messagesRegion().textContent).toContain("streamAborted");
    expect(messagesRegion().textContent).toContain("el flujo se abortó");
    await waitForNoBadge("Inferencia activa");
  });

  // Desde T10 (fase 2), al repetirla se resume lo anterior: ya tiene sentido.
  it("conversación llena: lo explica, ofrece otra y deja reintentar", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Una más");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(failed("req-1", "contextFull", "8760 / 8192 tokens"));
    });
    expect(await screen.findByText(/Esta conversación está llena/)).toBeTruthy();
    expect(messagesRegion().textContent).toContain("ya no cabe en lo que este modelo puede recordar");
    expect(screen.getByRole("button", { name: "Reintentar" })).toBeTruthy();
  });

  it("rechazo IPC en el envío se declara en el mensaje y desbloquea el composer", async () => {
    // T3 · fase 5: comprueba textos técnicos (códigos, «(local)», fases
    // técnicas), que desde la fase 5 son de Avanzado; aserciones intactas.
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "Sin servicio");
    act(() => {
      transport.rejectSend({
        code: "noManagedService",
        message: "No hay servicio gestionado en ejecución.",
      });
    });
    await waitFor(() =>
      expect(messagesRegion().textContent).toContain("noManagedService"),
    );
    // La frase es la de la interfaz, en su idioma, no la de Rust.
    expect(messagesRegion().textContent).toContain(
      "El motor se había parado y el mensaje no le ha llegado.",
    );
    // El composer vuelve a estar operativo: entrada hábil, turno cerrado
    // (no hay «Detener»; «Enviar» reaparece y se habilitará al escribir).
    await waitFor(() => expect(messageBox().disabled).toBe(false));
    expect(screen.getByRole("button", { name: /Enviar/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Detener/ })).toBeNull();
  });

  it("el historial enviado es cronológico y solo incluye turnos completados", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));

    await sendFromReady(transport, "primera");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, "respuesta del motor"));
      transport.emit(finish("req-1", 1, "stop"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);

    // Segundo turno en la MISMA conversación: el historial es por conversación.
    typeMessage("segunda");
    clickSend();
    await waitFor(() => expect(transport.sendInputs.length).toBe(2));
    expect(transport.sendInputs[1].messages).toEqual([
      { id: ID, role: "user", content: "primera" },
      { id: ID, role: "assistant", content: "respuesta del motor" },
      { id: ID, role: "user", content: "segunda" },
    ]);
  });
});

/* ═════════════════ Resiliencia y modos ═════════════════ */

describe("resiliencia y modos", () => {
  /** Envía y deja el turno en streaming con un primer fragmento visible. */
  async function startStreamingTurn(
    transport: FakeTransport,
    text = "Parcial en vuelo",
  ): Promise<void> {
    await sendFromReady(transport);
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, text));
    });
    await waitFor(() => expect(assistantBodies()).toContain(text));
  }

  it("cambio de generación con el turno en vuelo: cierre Desconectada con generationChanged", async () => {
    // T3 · fase 5: comprueba textos técnicos (códigos, «(local)», fases
    // técnicas), que desde la fase 5 son de Avanzado; aserciones intactas.
    useAdvancedMode();
    // Primera lectura al abrir, segunda al enviar; la tercera (tras
    // «Actualizar») reporta otra generación.
    installScript({
      supervisor: [supervisorStatus(), supervisorStatus(), supervisorStatus({ generation: 2 })],
      managed: [managedVerified()],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await startStreamingTurn(transport);
    expect(screen.getByText("Inferencia activa")).toBeTruthy();

    clickRefresh();
    await waitForNoBadge("Inferencia activa");

    const message = messagesRegion().querySelector(
      ".law-workspace__message--assistant",
    );
    expect(message?.textContent).toContain("Desconectada");
    expect(message?.textContent).toContain("generationChanged");
    // El parcial recibido antes del corte se conserva.
    expect(assistantBodies()).toContain("Parcial en vuelo");
    // El turno murió: ya no hay Detener, vuelve el Enviar.
    expect(screen.queryByRole("button", { name: /Detener/ })).toBeNull();
    expect(screen.getByRole("button", { name: /Enviar/ })).toBeTruthy();
  });

  it("motor parado con el turno en vuelo: cierre Desconectada con engineStopped", async () => {
    // T3 · fase 5: comprueba textos técnicos (códigos, «(local)», fases
    // técnicas), que desde la fase 5 son de Avanzado; aserciones intactas.
    useAdvancedMode();
    installScript({
      supervisor: [
        supervisorStatus(),
        supervisorStatus(), // al enviar
        supervisorStatus({ state: "stopped", active: false, pid: null }),
      ],
      managed: [managedVerified()],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await startStreamingTurn(transport);

    clickRefresh();
    await waitForNoBadge("Inferencia activa");
    const message = messagesRegion().querySelector(
      ".law-workspace__message--assistant",
    );
    expect(message?.textContent).toContain("Desconectada");
    expect(message?.textContent).toContain("engineStopped");
    expect(assistantBodies()).toContain("Parcial en vuelo");
  });

  it("cambio de conversación con un turno vivo: el badge sigue y el parcial se conserva", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await startStreamingTurn(transport);

    clickNewConversation();
    // T3b: la conversación nueva muestra la bienvenida en lugar del aviso
    // «Conversación vacía».
    expect(messagesRegion().textContent).toContain("¿En qué te ayudo hoy?");
    // El turno sigue vivo en la otra conversación: badge y Detener persisten.
    expect(screen.getByText(TURN_BADGE_SIMPLE)).toBeTruthy();
    expect(screen.getByRole("button", { name: /Detener/ })).toBeTruthy();

    // T3: la nueva (vacía) queda arriba; se vuelve a la del turno por título.
    fireEvent.click(within(conversationAside()).getByRole("button", { name: "Abrir Hola motor" }));
    expect(assistantBodies()).toContain("Parcial en vuelo");
    expect(within(messagesRegion()).getByText("Generando…")).toBeTruthy();
  });

  it("navegar fuera y volver (desmontar/remontar) no pierde turnos ni estado", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    const controller = new ConversationController({ transport });

    const first = mountWorkspace(controller);
    await startStreamingTurn(transport, "Texto que sobrevive");
    first.unmount();

    // Volver a montar con el MISMO controlador (el proveedor vive en App.tsx).
    mountWorkspace(controller);
    await waitForBadge("Modelo cargado");
    expect(assistantBodies()).toContain("Texto que sobrevive");
    expect(screen.getByText(TURN_BADGE_SIMPLE)).toBeTruthy();
    // Ningún envío extra ni suscripción duplicada al remontar.
    expect(transport.sendInputs.length).toBe(1);
    expect(transport.subscribeCount).toBe(1);
  });

  it("StrictMode: una sola suscripción al canal y ningún envío automático", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await waitForBadge("Modelo cargado");
    clickRefresh();
    await waitForBadge("Modelo cargado");

    // StrictMode ejecuta los efectos dos veces: ni el controlador ni el puente
    // deben duplicar suscripciones ni consultar motores por su cuenta.
    expect(transport.subscribeCount).toBe(1);
    expect(transport.sendInputs.length).toBe(0);
  });

  it("HTML inyectado por el motor se muestra como texto, nunca se interpreta", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport);
    await waitFor(() => expect(transport.pendingSends).toBe(1));

    const evil = '<img src=x onerror="alert(1)"><script>alert(2)</scr' + "ipt>";
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, evil));
    });
    await waitFor(() => expect(assistantBodies()[0]).toContain("alert(2)"));

    // El texto aparece literalmente y no se creó ningún elemento real.
    expect(assistantBodies()[0]).toContain(evil);
    expect(messagesRegion().querySelector("img")).toBeNull();
    expect(messagesRegion().querySelector("script")).toBeNull();
  });

  it("modo simple oculta las métricas técnicas y avanzado las muestra", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Métricas técnicas");
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, "Doce."));
      transport.emit(
        metricsEvent("req-1", 2, {
          usage: { promptTokens: 8, completionTokens: 12, totalTokens: 20 },
          timings: {
            promptMs: null,
            promptPerSecond: null,
            promptPerTokenMs: null,
            predictedMs: 300,
            predictedPerSecond: 40,
            predictedPerTokenMs: null,
          },
        }),
      );
      transport.emit(finish("req-1", 3, "stop"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);

    // Modo simple: ni requestId ni conteos técnicos. Desde T3 la región
    // técnica ni siquiera existe en Sencillo (aserción más fuerte que antes).
    expect(screen.queryByRole("region", { name: "Rendimiento" })).toBeNull();
    expect(screen.queryByRole("region", { name: "Detalles técnicos" })).toBeNull();
    expect(document.body.textContent).not.toContain("req-1");
    expect(document.body.textContent).not.toContain("Avisos descartados");

    // Modo avanzado: misma sesión de controlador, preferencia avanzada.
    window.localStorage.setItem(
      "law.preferences.v1",
      JSON.stringify({ userMode: "advanced" }),
    );
    cleanup();
    installScript(readyScript());
    const advancedTransport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport: advancedTransport }));
    await sendFromReady(advancedTransport, "Métricas técnicas");
    act(() => {
      advancedTransport.resolveSend("req-1");
      advancedTransport.emit(started("req-1"));
      advancedTransport.emit(delta("req-1", 1, "Doce."));
      advancedTransport.emit(
        metricsEvent("req-1", 2, {
          usage: { promptTokens: 8, completionTokens: 12, totalTokens: 20 },
          timings: {
            promptMs: null,
            promptPerSecond: null,
            promptPerTokenMs: null,
            predictedMs: 300,
            predictedPerSecond: 40,
            predictedPerTokenMs: null,
          },
        }),
      );
      advancedTransport.emit(finish("req-1", 3, "stop"));
      advancedTransport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);

    // T10 · fase 2: cada dato de «Técnico» en su grupo y con su nombre.
    expect(techFact("La última respuesta", "Petición")).toBe("req-1");
    expect(techFact("La última respuesta", "Cómo acabó")).toBe("terminó stop");
    expect(techFact("La última respuesta", "Leyendo la pregunta")).toBe("no disponible");
    expect(techFact("La última respuesta", "Escribiendo")).toBe("300 ms");
    expect(techFact("La última respuesta", "Trozos recibidos")).toBe("1");
    expect(techFact("El motor", "Perfil")).toBe("profile-a");
    expect(techFact("El motor", "Arranques desde que abriste")).toMatch(/^\d+$/);
    expect(techFact("El motor", "Avisos descartados")).toBe("0");
    // Lo que se suele pegar en otro sitio, con su botón.
    for (const name of ["Copiar: petición", "Copiar: perfil"]) {
      expect(within(detailsRegion()).getByRole("button", { name })).toBeTruthy();
    }
  });
});

/* ═════════════════ T3 — diseño del chat (fases 1 y 2) ═════════════════ */

describe("diseño del chat (T3)", () => {
  async function streamText(transport: FakeTransport, text: string): Promise<void> {
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, text));
    });
    await waitFor(() => expect(assistantBodies()[0]).toBeTruthy());
  }

  it("la respuesta del asistente se pinta con formato; el mensaje del usuario, en texto plano", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "**sin formato**");
    await streamText(transport, "Esto va en **negrita** y `código`.\n\n- uno\n- dos");

    const assistant = messagesRegion().querySelector(".law-workspace__message--assistant")!;
    await waitFor(() => expect(assistant.querySelector("strong")?.textContent).toBe("negrita"));
    expect(assistant.querySelector("p > code")?.textContent).toBe("código");
    expect(assistant.querySelectorAll("li")).toHaveLength(2);

    const user = messagesRegion().querySelector(".law-workspace__message--user")!;
    expect(user.querySelector("strong")).toBeNull();
    expect(user.querySelector(".law-workspace__message-body")?.textContent).toBe("**sin formato**");
  });

  it("enlaces del modelo en la vista real: ninguno navegable", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Enlaces");
    await streamText(
      transport,
      "[bueno](https://example.com) [malo](javascript:alert(1)) <a href=\"https://example.com\">html</a>",
    );
    await waitFor(() => expect(messagesRegion().querySelector(".law-md__link")).not.toBeNull());
    expect(messagesRegion().querySelector("a")).toBeNull();
    expect(messagesRegion().querySelector("[href]")).toBeNull();
  });

  it("sigue el texto solo si el usuario está abajo; si sube, «Ir al final» lo devuelve", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Largo");

    const scroller = document.querySelector(".law-chat__scroll") as HTMLElement;
    let height = 1000;
    let top = 0;
    Object.defineProperty(scroller, "scrollHeight", { configurable: true, get: () => height });
    Object.defineProperty(scroller, "clientHeight", { configurable: true, get: () => 400 });
    Object.defineProperty(scroller, "scrollTop", {
      configurable: true,
      get: () => top,
      set: (value: number) => {
        top = value;
      },
    });

    await streamText(transport, "Uno");
    // Abajo: sigue el texto nuevo.
    await waitFor(() => expect(top).toBe(1000));
    expect(screen.queryByRole("button", { name: "Ir al final" })).toBeNull();

    // El usuario sube a leer: no se le mueve y aparece «Ir al final».
    act(() => {
      top = 100;
      fireEvent.scroll(scroller);
    });
    expect(screen.getByRole("button", { name: "Ir al final" })).toBeTruthy();
    height = 1600;
    act(() => transport.emit(delta("req-1", 2, " dos")));
    await waitFor(() => expect(assistantBodies()[0]).toContain("dos"));
    expect(top).toBe(100);

    // «Ir al final» lo lleva abajo y vuelve a seguir el texto.
    fireEvent.click(screen.getByRole("button", { name: "Ir al final" }));
    expect(top).toBe(1600);
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: "Ir al final" })).toBeNull(),
    );
    height = 2000;
    act(() => transport.emit(delta("req-1", 3, " tres")));
    await waitFor(() => expect(top).toBe(2000));
  });

  it("Sencillo: sin «Detalles»; Avanzado: «Detalles» se abre y se cierra", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    expect(screen.queryByRole("button", { name: /Detalles/ })).toBeNull();
    expect(screen.queryByRole("region", { name: "Detalles técnicos" })).toBeNull();

    cleanup();
    useAdvancedMode();
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    const toggle = screen.getByRole("button", { name: /Detalles/ });
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("region", { name: "Detalles técnicos" })).toBeTruthy();
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByRole("region", { name: "Detalles técnicos" })).toBeNull();
    fireEvent.click(toggle);
    // T3b: «Rendimiento» se llama ahora «Última respuesta».
    expect(screen.getByRole("region", { name: "Última respuesta" })).toBeTruthy();
  });

  it("la barra de conversaciones se oculta y vuelve sin perder nada", async () => {
    installScript(readyScript());
    const controller = new ConversationController({ transport: new FakeTransport() });
    withConversations(controller, "Una");
    mountWorkspace(controller);
    await waitForBadge("Modelo cargado");
    typeMessage("Se conserva");

    fireEvent.click(screen.getByRole("button", { name: "Ocultar conversaciones" }));
    expect(screen.queryByRole("complementary", { name: "Conversaciones" })).toBeNull();
    expect(messageBox().value).toBe("Se conserva");

    fireEvent.click(screen.getByRole("button", { name: "Mostrar conversaciones" }));
    expect(conversationButtons()).toHaveLength(1);
    expect(messageBox().value).toBe("Se conserva");
  });

  it("T3 · fase 4: la elección de ocultar la lista se recuerda al volver", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    fireEvent.click(screen.getByRole("button", { name: "Ocultar conversaciones" }));
    expect(JSON.parse(localStorage.getItem("law.preferences.v1") ?? "{}").chatListHidden).toBe(
      true,
    );

    // Salir y volver a entrar (nuevo montaje con las mismas preferencias).
    cleanup();
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    expect(screen.queryByRole("complementary", { name: "Conversaciones" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Mostrar conversaciones" }));
    expect(screen.getByRole("complementary", { name: "Conversaciones" })).toBeTruthy();
    expect(JSON.parse(localStorage.getItem("law.preferences.v1") ?? "{}").chatListHidden).toBe(
      false,
    );
  });

  it("la barra agrupa por fecha de actividad", async () => {
    installScript(readyScript());
    const threeDaysAgo = Date.now() - 3 * 86_400_000;
    const controller = new ConversationController({
      transport: new FakeTransport(),
      now: () => threeDaysAgo,
    });
    withConversations(controller, "De hace tres días");
    mountWorkspace(controller);
    await waitForBadge("Modelo cargado");
    const aside = conversationAside();
    expect(within(aside).getByRole("heading", { name: "Últimos 7 días" })).toBeTruthy();
    expect(within(aside).queryByRole("heading", { name: "Hoy" })).toBeNull();
  });

  it("Sencillo: la barra no muestra el número de mensajes ni la nota técnica", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Contar");
    expect(conversationAside().querySelector(".law-workspace__convo-count")).toBeNull();
    expect(conversationAside().textContent).not.toMatch(/sesión|base de/);
  });
});

/* ═════════════════ T3 — cuadro de escritura (fase 3) ═════════════════ */

describe("cuadro de escritura (T3)", () => {
  function chip(): HTMLElement {
    return screen.getByRole("status", { name: "Estado del chat" });
  }

  it("el chip nombra el motor y el modelo activos, dentro del composer", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    const composer = screen.getByRole("region", { name: "Composer" });
    expect(composer.contains(chip())).toBe(true);
    expect(chip().textContent).toContain("Basalt");
    expect(chip().textContent).toContain(REAL_MODEL_ID);
  });

  it("sin motor: aviso llano con «Empezar» y «Motores» que llevan a su página", async () => {
    installScript({
      supervisor: [
        supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null }),
      ],
    });
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Sin motor");
    const notice = within(screen.getByRole("region", { name: "Composer" })).getByRole("note");
    expect(notice.textContent).toContain("No hay ningún motor en marcha");
    expect(chip().textContent).not.toContain("Basalt");
    fireEvent.click(within(notice).getByRole("button", { name: "Empezar" }));
    expect(navigateMock).toHaveBeenCalledWith("start");
    fireEvent.click(within(notice).getByRole("button", { name: "Motores" }));
    expect(navigateMock).toHaveBeenLastCalledWith("engine-studio");
  });

  it("con el motor listo no hay aviso", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    expect(screen.queryByRole("note")).toBeNull();
  });

  it("el campo crece con el texto y, pasado el máximo, desplaza", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    clickNewConversation();
    const box = messageBox();
    // jsdom no maqueta: el alto del contenido se simula por líneas y, como
    // en un navegador, `scrollHeight` nunca baja del alto fijado en el
    // elemento (por eso hay que soltarlo antes de medir para que encoja).
    Object.defineProperty(box, "scrollHeight", {
      configurable: true,
      get: () => {
        const content = 24 * Math.max(1, box.value.split("\n").length);
        const fixed = Number.parseFloat(box.style.height);
        return Number.isNaN(fixed) ? content : Math.max(content, fixed);
      },
    });
    const max = Math.floor(window.innerHeight * 0.4);

    typeMessage("una");
    expect(box.style.height).toBe("56px");
    expect(box.style.overflowY).toBe("hidden");
    typeMessage("1\n2\n3\n4\n5");
    expect(box.style.height).toBe("120px");
    typeMessage(Array.from({ length: 60 }, (_, i) => String(i)).join("\n"));
    expect(box.style.height).toBe(`${max}px`);
    expect(box.style.overflowY).toBe("auto");
    // Al enviar o vaciar, vuelve al mínimo.
    typeMessage("");
    expect(box.style.height).toBe("56px");
  });

  it("Sencillo: «Detener» y ayuda sin detalle técnico; Avanzado: «Detener (local)»", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Hola");
    expect(screen.getByRole("button", { name: "Detener" })).toBeTruthy();
    expect(document.body.textContent).toContain("Enter envía · Shift+Enter salto de línea");
    expect(document.body.textContent).not.toMatch(/parada es local/);

    cleanup();
    useAdvancedMode();
    installScript(readyScript());
    const transport2 = new FakeTransport();
    mountWorkspace(new ConversationController({ transport: transport2 }));
    await sendFromReady(transport2, "Hola");
    expect(screen.getByRole("button", { name: "Detener (local)" })).toBeTruthy();
    expect(document.body.textContent).toMatch(/parada es local/);
  });

  it("«Ir al final» queda dentro del bloque del composer (sigue su alto)", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Largo");
    const scroller = document.querySelector(".law-chat__scroll") as HTMLElement;
    Object.defineProperty(scroller, "scrollHeight", { configurable: true, get: () => 2000 });
    Object.defineProperty(scroller, "clientHeight", { configurable: true, get: () => 400 });
    Object.defineProperty(scroller, "scrollTop", { configurable: true, get: () => 0, set: () => {} });
    act(() => {
      fireEvent.scroll(scroller);
    });
    const button = screen.getByRole("button", { name: "Ir al final" });
    expect(button.closest(".law-chat__composer-wrap")).not.toBeNull();
  });
});

/* ═════════════ T3 — acciones, métricas y razonamiento (fase 4) ═════════════ */

describe("respuesta: acciones, métricas y razonamiento (T3)", () => {
  async function startTurn(transport: FakeTransport, requestId = "req-1"): Promise<void> {
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend(requestId);
      transport.emit(started(requestId));
    });
  }

  function assistantArticles(): HTMLElement[] {
    return Array.from(
      messagesRegion().querySelectorAll<HTMLElement>(".law-workspace__message--assistant"),
    );
  }

  function retryButtons(): HTMLButtonElement[] {
    return screen.queryAllByRole("button", { name: "Reintentar" }) as HTMLButtonElement[];
  }

  it("razonamiento: «Pensando…» plegado mientras solo llega razonamiento; «Ver razonamiento» después, sin cerrarse si se abrió", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Piensa");
    await startTurn(transport);
    // Sin nada del motor todavía, se dice que se espera.
    expect(assistantBodies()[0]).toBe("El motor aún no ha enviado texto…");
    act(() => transport.emit(deltaReasoningOnly("req-1", 1, "Primero esto")));

    const details = await waitFor(() => {
      const found = messagesRegion().querySelector<HTMLDetailsElement>(
        "details.law-workspace__reasoning",
      );
      expect(found).not.toBeNull();
      return found!;
    });
    expect(details.querySelector("summary")?.textContent).toBe("Pensando…");
    expect(details.open).toBe(false);
    // Pensar ya es dar señales: no se dice además que no ha enviado nada.
    expect(assistantBodies()[0]).toBe("");
    // El usuario lo abre mientras piensa.
    details.open = true;

    act(() => transport.emit(delta("req-1", 2, "Respuesta")));
    await waitFor(() => expect(assistantBodies()[0]).toBe("Respuesta"));
    const same = messagesRegion().querySelector<HTMLDetailsElement>(
      "details.law-workspace__reasoning",
    )!;
    expect(same).toBe(details);
    expect(same.querySelector("summary")?.textContent).toBe("Ver razonamiento");
    expect(same.open).toBe(true);
    expect(assistantBodies()[0]).not.toContain("Primero esto");
  });

  it("razonamiento sin respuesta y turno terminado: «Ver razonamiento», nunca «Pensando…»", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Solo piensa");
    await startTurn(transport);
    act(() => {
      transport.emit(deltaReasoningOnly("req-1", 1, "Nada que decir"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(
      messagesRegion().querySelector("details.law-workspace__reasoning summary")?.textContent,
    ).toBe("Ver razonamiento");
  });

  it("sin razonamiento del motor no se muestra nada", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Directo");
    await startTurn(transport);
    act(() => {
      transport.emit(delta("req-1", 1, "Hola"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(messagesRegion().querySelector("details")).toBeNull();
    expect(messagesRegion().textContent).not.toMatch(/Pensando|razonamiento/);
  });

  async function completedWithMetrics(
    transport: FakeTransport,
    timings: { promptMs: number | null; predictedMs: number | null },
  ): Promise<void> {
    await startTurn(transport);
    act(() => {
      transport.emit(delta("req-1", 1, "Listo."));
      transport.emit(
        metricsEvent("req-1", 2, {
          usage: { promptTokens: 10, completionTokens: 42, totalTokens: 52 },
          timings: {
            promptMs: timings.promptMs,
            promptPerSecond: null,
            promptPerTokenMs: null,
            predictedMs: timings.predictedMs,
            predictedPerSecond: 52.5,
            predictedPerTokenMs: null,
          },
        }),
      );
      transport.emit(finish("req-1", 3, "stop"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
  }

  it("Sencillo: bajo la respuesta solo «Copiar»; ni velocidad, ni tokens, ni duración", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Mide");
    await completedWithMetrics(transport, { promptMs: 200, predictedMs: 800 });
    const article = assistantArticles()[0];
    expect(within(article).getByRole("button", { name: "Copiar mensaje" })).toBeTruthy();
    expect(article.querySelector(".law-workspace__message-footer")).toBeNull();
    expect(article.textContent).not.toMatch(/token|Velocidad|Duración|52[.,]5/);
    expect(article.textContent).not.toContain(REAL_MODEL_ID);
  });

  it("Avanzado: velocidad, tokens de salida y duración (lectura + escritura) del motor", async () => {
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Mide");
    await completedWithMetrics(transport, { promptMs: 450, predictedMs: 800 });
    // T6 · fase 5: las mismas cifras, en «Detalles»; la respuesta queda como
    // en Sencillo.
    const article = assistantArticles()[0];
    expect(article.querySelector(".law-workspace__message-footer")).toBeNull();
    expect(article.textContent).not.toMatch(/tok\/s|Velocidad|Duración/);
    // T3b: formato «tok/s» (antes «token/s»).
    // T3b · fase 4a: en español la velocidad usa coma decimal, como el resto de cifras.
    expect(figure("Velocidad")).toBe("52,5 tok/s");
    expect(figure("Tokens")).toBe("42 tokens");
    expect(figure("Duración")).toBe("1,3 s");
    expect(techFact("La última respuesta", "Escribiendo")).toBe("800 ms");
  });

  it("Avanzado: sin la parte de lectura, la duración es «no disponible» (no se suma a medias)", async () => {
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Mide");
    await completedWithMetrics(transport, { promptMs: null, predictedMs: 800 });
    expect(figure("Duración")).toBe("no disponible");
    expect(techFact("La última respuesta", "Escribiendo")).toBe("800 ms");
  });

  it("respuesta completa: sin «Reintentar»", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Bien");
    await completedWithMetrics(transport, { promptMs: 1, predictedMs: 1 });
    expect(retryButtons()).toHaveLength(0);
  });

  it("respuesta cortada por longitud: sin «Reintentar» (completa: sí viaja al modelo)", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Larga");
    await startTurn(transport);
    act(() => {
      transport.emit(delta("req-1", 1, "Cortada a mit"));
      transport.emit(finish("req-1", 2, "length"));
      transport.emit(completed("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(retryButtons()).toHaveLength(0);
  });

  it("respuesta fallida: «Reintentar» reenvía exactamente la misma pregunta y no toca el borrador", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "  Pregunta exacta  ");
    await startTurn(transport);
    act(() => {
      transport.emit(delta("req-1", 1, "Parcial que no viaja"));
      transport.emit(failed("req-1", "streamAborted", "el flujo se abortó"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    typeMessage("borrador aparte");

    expect(retryButtons()).toHaveLength(1);
    fireEvent.click(retryButtons()[0]);
    await waitFor(() => expect(transport.sendInputs).toHaveLength(2));
    const sent = transport.sendInputs[1]?.messages ?? [];
    expect(sent[sent.length - 1]).toEqual({ id: ID, role: "user", content: "Pregunta exacta" });
    expect(sent.some((m) => m.content === "Parcial que no viaja")).toBe(false);
    // El borrador se comprueba con el envío ya aceptado (el composer vacía
    // el suyo justo entonces).
    await startTurn(transport, "req-2");
    await waitFor(() => expect(screen.getByText(TURN_BADGE_SIMPLE)).toBeTruthy());
    expect(messageBox().value).toBe("borrador aparte");
    // La respuesta fallida sigue visible y ya no es la última: sin «Reintentar».
    await waitFor(() => expect(assistantArticles()).toHaveLength(2));
    expect(assistantArticles()[0].textContent).toContain("Parcial que no viaja");
    expect(retryButtons()).toHaveLength(0);
  });

  it("respuesta cancelada o desconectada: «Reintentar» disponible", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Para");
    await startTurn(transport);
    act(() => transport.emit(delta("req-1", 1, "algo")));
    clickStop();
    act(() => {
      transport.resolveCancel("req-1", "cancelled");
      transport.emit(cancelled("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(retryButtons()).toHaveLength(1);

    fireEvent.click(retryButtons()[0]);
    await startTurn(transport, "req-2");
    act(() => transport.emit(disconnected("req-2")));
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(retryButtons()).toHaveLength(1);
    expect(assistantArticles()).toHaveLength(2);
  });

  it("con un turno vivo en otra conversación, «Reintentar» se ve pero está deshabilitado", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Falla aquí");
    await startTurn(transport);
    act(() => transport.emit(failed("req-1", "streamAborted", "abortado")));
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(retryButtons()[0].disabled).toBe(false);

    clickNewConversation();
    typeMessage("Otra");
    clickSend();
    await startTurn(transport, "req-2");
    fireEvent.click(screen.getByRole("button", { name: "Abrir Falla aquí" }));
    expect(retryButtons()).toHaveLength(1);
    expect(retryButtons()[0].disabled).toBe(true);
  });
});

/* ═════════════════ T3 — Sencillo sin jerga (fase 5) ═════════════════ */

describe("Sencillo sin jerga en el chat (T3)", () => {
  /** Texto visible + textos de ayuda (placeholder, title, aria-label) de la página. */
  function visibleText(): string {
    const extras = Array.from(document.querySelectorAll<HTMLElement>("[placeholder],[title],[aria-label]"))
      .map((element) =>
        [
          element.getAttribute("placeholder"),
          element.getAttribute("title"),
          element.getAttribute("aria-label"),
        ]
          .filter((value): value is string => value !== null)
          .join(" "),
      )
      .join(" ");
    return `${document.body.textContent ?? ""} ${extras}`;
  }

  function expectNoJargon(where: string): void {
    const text = visibleText();
    const found = CHAT_JARGON.exec(text);
    expect(found === null ? null : `${where}: «${found[0]}» en …${text.slice(Math.max(0, found.index - 60), found.index + 40)}…`).toBeNull();
  }

  it("estados del motor sin jerga: sin motor, externo, arrancando, verificando, sin modelo, varios modelos, listo", async () => {
    const scripts: [string, Parameters<typeof installScript>[0], string][] = [
      [
        "sin motor",
        { supervisor: [supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null })] },
        "Sin motor",
      ],
      [
        "arrancando",
        { supervisor: [supervisorStatus({ state: "starting" })], managed: [managedUnverified()] },
        "Arrancando…",
      ],
      [
        "verificando",
        { supervisor: [supervisorStatus()], managed: [managedVerified({ serviceVerified: false })] },
        "Verificando el servicio…",
      ],
      [
        "sin modelo",
        { supervisor: [supervisorStatus()], managed: [managedVerified({ models: [] })] },
        "Servicio disponible · sin modelo de chat",
      ],
      [
        "varios modelos",
        {
          supervisor: [supervisorStatus()],
          managed: [
            managedVerified({
              models: [
                managedVerified().models[0]!,
                { ...managedVerified().models[0]!, id: "Modelo-B-Q4_K_M" },
              ],
            }),
          ],
        },
        "Servicio disponible · elige el modelo",
      ],
      ["listo", readyScript(), "Modelo cargado"],
    ];
    for (const [where, script, badge] of scripts) {
      installScript(script);
      mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
      await waitForBadge(badge);
      clickNewConversation();
      expectNoJargon(where);
      cleanup();
    }
  });

  it("turno en curso, detenido, fallido y cortado: textos llanos y sin jerga", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Uno");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(deltaWithReasoning("req-1", 1, "Parcial", "Pienso"));
    });
    await waitForBadge(TURN_BADGE_SIMPLE);
    expect(composerStatusText()).toContain("Escribiendo…");
    expectNoJargon("en curso");

    clickStop();
    await waitFor(() => expect(within(messagesRegion()).getByText("Deteniendo…")).toBeTruthy());
    expectNoJargon("deteniendo");
    act(() => {
      transport.resolveCancel("req-1", "cancelled");
      transport.emit(cancelled("req-1"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(within(messagesRegion()).getByText("Detenida")).toBeTruthy();
    expectNoJargon("detenida");

    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-2");
      transport.emit(started("req-2"));
      transport.emit(delta("req-2", 1, "Otra parte"));
      transport.emit(failed("req-2", "streamAborted", "el flujo se abortó"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(within(messagesRegion()).getByText("No se completó")).toBeTruthy();
    // Se dice qué ha pasado; el código y las palabras del motor, solo en Avanzado.
    expect(messagesRegion().textContent).toContain("El motor tuvo un problema mientras respondía.");
    expect(messagesRegion().textContent).not.toContain("el flujo se abortó");
    expect(messagesRegion().textContent).not.toContain("streamAborted");
    expectNoJargon("fallida");

    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-3");
      transport.emit(started("req-3"));
      transport.emit(disconnected("req-3"));
    });
    await waitForNoBadge(TURN_BADGE_SIMPLE);
    expect(within(messagesRegion()).getByText("Se cortó")).toBeTruthy();
    expectNoJargon("cortada");
  });

  it("Avanzado conserva los textos técnicos de esos mismos estados", async () => {
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Uno");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, "Parcial"));
    });
    await waitForBadge("Inferencia activa");
    expect(screen.queryByText(TURN_BADGE_SIMPLE)).toBeNull();
    expect(composerStatusText()).toContain("Generación activa…");
    act(() => transport.emit(failed("req-1", "streamAborted", "el flujo se abortó")));
    await waitForNoBadge("Inferencia activa");
    expect(within(messagesRegion()).getByText("Fallida")).toBeTruthy();
    expect(messagesRegion().textContent).toContain("streamAborted");
    expect(messagesRegion().textContent).toContain("(el flujo se abortó)");
  });

  function composerStatusText(): string {
    return screen.getByRole("status", { name: "Estado del chat" }).textContent ?? "";
  }
});

/* ═════════ T3 — ruta protegida (producción) en Sencillo (fase 5) ═════════ */

describe("ruta protegida en Sencillo (T3)", () => {
  afterEach(() => {
    cleanup();
    resetProtectedRuntimeForTests();
  });

  function mountProtected(status: ReturnType<typeof fakeProtectedStatus>): void {
    installScript(readyScript());
    const engineScript = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, payload?: unknown) => {
      if (command === "protected_status") return status;
      if (command === "protected_conversations_list") return [];
      return engineScript(command, payload);
    });
    resetProtectedRuntimeForTests();
    render(
      <StrictMode>
        <PreferencesProvider>
          <EngineStatusProvider>
            <SupervisorStatusProvider>
              <ManagedEngineStatusProvider>
                <ProtectedWorkspaceProvider>
                  <SupervisorInferenceBridge />
                  <Workspace navigate={navigateMock} />
                </ProtectedWorkspaceProvider>
              </ManagedEngineStatusProvider>
            </SupervisorStatusProvider>
          </EngineStatusProvider>
        </PreferencesProvider>
      </StrictMode>,
    );
  }

  it("almacén no disponible con el motor listo: lo dice en llano y no culpa al motor", async () => {
    mountProtected(
      fakeProtectedStatus({
        storageAvailable: false,
        storageError: { code: "storageOpenFailed", message: "no se pudo abrir" },
      } as Partial<ReturnType<typeof fakeProtectedStatus>>),
    );
    await waitForBadge("Conversaciones no disponibles");
    expect(screen.getByRole("status", { name: "Estado del chat" }).textContent).toContain(
      "No se pueden guardar las conversaciones",
    );
    expect(screen.queryByRole("note")).toBeNull();
    expect(document.body.textContent).toContain("el chat queda en pausa para no perder nada");
    expect(document.body.textContent).not.toMatch(/SQLite|base de producción|storageOpenFailed/);
  });

  it("autoridad invalidada: pide reiniciar, sin jerga", async () => {
    mountProtected(fakeProtectedStatus({ document: "invalidated" }));
    await waitForBadge("Hay que reiniciar");
    expect(screen.queryByRole("note")).toBeNull();
    expect(document.body.textContent).not.toMatch(CHAT_JARGON);
  });

  it("ruta activa y motor listo: el chat funciona como siempre", async () => {
    mountProtected(fakeProtectedStatus());
    await waitForBadge("Modelo cargado");
    expect(document.body.textContent).not.toMatch(CHAT_JARGON);
  });
});

/* ════════ T3 · fase 4: adjuntar archivos de texto y código ════════ */

describe("adjuntos de texto y código (T3, fase 4)", () => {
  function fileInput(): HTMLInputElement {
    return document.querySelector('input[type="file"]') as HTMLInputElement;
  }

  function pickFiles(files: File[]): void {
    fireEvent.change(fileInput(), { target: { files } });
  }

  function attachList(): HTMLElement {
    return screen.getByRole("list", { name: "Adjuntos" });
  }

  async function readyWithConversation(transport = new FakeTransport()): Promise<FakeTransport> {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport }));
    await waitForBadge("Modelo cargado");
    clickNewConversation();
    return transport;
  }

  it("«+» abre el selector de archivos del sistema, también sin conversación", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    const add = screen.getByRole("button", { name: "Adjuntar archivos de texto o código" });
    // T6 · fase 5: ya no espera a que haya conversación (antes, desactivado).
    expect(conversationButtons()).toHaveLength(0);
    expect((add as HTMLButtonElement).disabled).toBe(false);
    const clicked = vi.spyOn(fileInput(), "click");
    fireEvent.click(add);
    expect(clicked).toHaveBeenCalledTimes(1);
    // El límite y lo que aún no se admite, a la vista en su descripción.
    // Esta es la ventana que no guarda conversaciones: aquí, solo textos.
    expect(add.getAttribute("title")).toMatch(/^Adjuntar textos y código \(hasta .* con este modelo\)$/);
    expect(add.getAttribute("title")).toContain(formatSize(attachmentBudgetChars(4096)));
  });

  it("fichas con nombre y tamaño; se quitan antes de enviar; el texto viaja dentro del mensaje", async () => {
    const transport = await readyWithConversation();
    pickFiles([
      new File(["fn main() {}\n"], "main.rs", { type: "" }),
      new File(["a,b\n1,2\n"], "datos.csv", { type: "text/csv" }),
    ]);
    await waitFor(() => expect(within(attachList()).getAllByRole("listitem")).toHaveLength(2));
    expect(within(attachList()).getByText("main.rs")).toBeTruthy();
    expect(within(attachList()).getByText("13 B")).toBeTruthy();
    // T3b: en Sencillo ya no se muestra «Adjuntos: N de N KB» (petición
    // expresa); la cuenta sigue en Avanzado (prueba propia de T3b).
    expect(screen.queryByText(/Adjuntos: .* de 6 KB/)).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Quitar datos.csv" }));
    expect(within(attachList()).getAllByRole("listitem")).toHaveLength(1);

    typeMessage("  Revisa esto  ");
    clickSend();
    await waitFor(() => expect(transport.sendInputs.length).toBe(1));
    const sent = transport.sendInputs[0]!.messages!;
    expect(sent[sent.length - 1]).toEqual({
      id: ID,
      role: "user",
      content: "Revisa esto\n\nArchivo adjunto: main.rs\n```rust\nfn main() {}\n```",
    });

    // La burbuja muestra lo escrito y una ficha, no el código en bruto.
    const bubble = document.querySelector(".law-workspace__message--user") as HTMLElement;
    expect(within(bubble).getByText("Revisa esto")).toBeTruthy();
    const sentList = within(bubble).getByRole("list", { name: "Archivos adjuntos" });
    expect(within(sentList).getByText("main.rs")).toBeTruthy();

    // Enviado: el borrador y los adjuntos se vacían.
    act(() => transport.resolveSend("req-1"));
    await waitFor(() => expect(screen.queryByRole("list", { name: "Adjuntos" })).toBeNull());
    expect(messageBox().value).toBe("");
  });

  it("solo con adjuntos (sin texto) también se puede enviar", async () => {
    const transport = await readyWithConversation();
    expect(sendButton().disabled).toBe(true);
    pickFiles([new File(["hola"], "nota.txt")]);
    await waitFor(() => expect(sendButton().disabled).toBe(false));
    clickSend();
    await waitFor(() => expect(transport.sendInputs.length).toBe(1));
    const sent = transport.sendInputs[0]!.messages!;
    expect(sent[sent.length - 1]!.content).toBe("Archivo adjunto: nota.txt\n```text\nhola\n```");
  });

  it("binarios, imágenes y lo que no cabe: rechazados con frase llana, sin ficha", async () => {
    await readyWithConversation();
    pickFiles([
      new File([new Uint8Array([0, 1, 2, 3])], "programa.exe"),
      new File([new Uint8Array([137, 80, 78, 71])], "foto.png", { type: "image/png" }),
      new File(["x".repeat(7000)], "grande.txt"),
    ]);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain(
      "«programa.exe» no es un archivo de texto: solo se pueden adjuntar textos y código.",
    );
    expect(alert.textContent).toContain("«foto.png» no se puede adjuntar aquí: solo textos y código.");
    expect(alert.textContent).toContain("«grande.txt» no cabe");
    expect(alert.textContent).not.toMatch(CHAT_JARGON);
    expect(screen.queryByRole("list", { name: "Adjuntos" })).toBeNull();
  });

  it("arrastrar y soltar archivos sobre la conversación los adjunta", async () => {
    await readyWithConversation();
    const main = document.querySelector(".law-chat__main") as HTMLElement;
    const file = new File(["# Título\n"], "notas.md");
    fireEvent.dragOver(main, { dataTransfer: { types: ["Files"], files: [file], dropEffect: "none" } });
    expect(screen.getByText("Suelta aquí para adjuntar textos y código")).toBeTruthy();
    fireEvent.drop(main, { dataTransfer: { types: ["Files"], files: [file] } });
    expect(screen.queryByText("Suelta aquí para adjuntar textos y código")).toBeNull();
    await waitFor(() => expect(within(attachList()).getByText("notas.md")).toBeTruthy());
  });

  it("arrastrar texto (no archivos) no activa la zona de soltar", async () => {
    await readyWithConversation();
    const main = document.querySelector(".law-chat__main") as HTMLElement;
    fireEvent.dragOver(main, { dataTransfer: { types: ["text/plain"], files: [] } });
    expect(screen.queryByText("Suelta aquí para adjuntar textos y código")).toBeNull();
  });

  it("un mensaje más largo que el máximo del backend no se ofrece para enviar", async () => {
    const transport = await readyWithConversation();
    typeMessage("x".repeat(32_001));
    expect(sendButton().disabled).toBe(true);
    expect(screen.getByRole("alert").textContent).toContain("demasiado largo");
    fireEvent.keyDown(messageBox(), { key: "Enter" });
    expect(transport.sendInputs.length).toBe(0);
    typeMessage("x".repeat(32_000));
    expect(sendButton().disabled).toBe(false);
  });
});

/* ═════════════════ T3b — rediseño del chat (fase 3) ═════════════════ */

describe("rediseño del chat (T3b, fase 3)", () => {
  /** Respuesta completa con modelo declarado y cifras reales del motor. */
  async function replyWithMetrics(transport: FakeTransport, text = "Hola motor"): Promise<void> {
    await sendFromReady(transport, text);
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(metaEvent("req-1", 1, { model: REAL_MODEL_ID }));
      transport.emit(delta("req-1", 2, "Listo."));
      transport.emit(
        metricsEvent("req-1", 3, {
          usage: { promptTokens: 1000, completionTokens: 24, totalTokens: 1024 },
          timings: {
            promptMs: 450,
            promptPerSecond: null,
            promptPerTokenMs: null,
            predictedMs: 800,
            predictedPerSecond: 52.5,
            predictedPerTokenMs: null,
          },
        }),
      );
      transport.emit(finish("req-1", 4, "stop"));
      transport.emit(completed("req-1"));
    });
    await waitFor(() => expect(screen.queryByRole("button", { name: /Detener/ })).toBeNull());
  }

  /** Añade respuestas guionizadas a las del arnés (las demás, igual). */
  function alsoAnswer(extra: Record<string, (payload: unknown) => unknown>): void {
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, payload?: unknown) => {
      const answer = extra[command];
      if (answer !== undefined) {
        await new Promise((resolve) => setTimeout(resolve, 10));
        return answer(payload);
      }
      return base(command, payload);
    });
  }

  function detailsRegion(): HTMLElement {
    return screen.getByRole("region", { name: "Detalles técnicos" });
  }

  it("Ctrl+N abre una conversación nueva sin crearla, evita el atajo del WebView y conserva lo escrito", async () => {
    installScript(readyScript());
    const controller = new ConversationController({ transport: new FakeTransport() });
    withConversations(controller, "Una");
    mountWorkspace(controller);
    await waitForBadge("Modelo cargado");
    typeMessage("a medias en la que ya existe");

    // T6 · fase 5: enseña la pantalla en blanco (antes creaba una vacía).
    // `fireEvent` devuelve `false` si la página anuló la acción por defecto.
    expect(fireEvent.keyDown(window, { key: "n", ctrlKey: true })).toBe(false);
    expect(conversationButtons()).toHaveLength(1);
    expect(conversationButtons()[0]!.getAttribute("aria-pressed")).toBe("false");
    expect(messageBox().value).toBe("");
    expect(document.activeElement).toBe(messageBox());
    // Repetirlo ni crea otra ni borra lo escrito.
    typeMessage("borrador");
    fireEvent.keyDown(window, { key: "N", ctrlKey: true });
    expect(messageBox().value).toBe("borrador");
    expect(conversationButtons()).toHaveLength(1);

    // Otras combinaciones no se tocan.
    fireEvent.click(conversationButtons()[0]!);
    expect(messageBox().value).toBe("a medias en la que ya existe");
    expect(fireEvent.keyDown(window, { key: "n", ctrlKey: true, shiftKey: true })).toBe(true);
    expect(fireEvent.keyDown(window, { key: "n" })).toBe(true);
    expect(conversationButtons()[0]!.getAttribute("aria-pressed")).toBe("true");
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(messageBox().value).toBe("borrador");
  });

  it("conversación nueva: logo, pregunta, quién responde y 4 sugerencias que rellenan sin enviar", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await waitForBadge("Modelo cargado");
    clickNewConversation();

    const welcome = messagesRegion().querySelector(".law-welcome") as HTMLElement;
    expect(welcome.querySelector("svg")).not.toBeNull();
    expect(within(welcome).getByRole("heading", { name: WELCOME_TITLE })).toBeTruthy();
    expect(welcome.textContent).toContain(`Responde ${REAL_MODEL_ID}`);
    expect(welcome.textContent).toContain(PRIVACY_LINE);
    expect(welcome.textContent).not.toContain("Todo se queda");

    const suggestions = within(screen.getByRole("list", { name: "Sugerencias" })).getAllByRole(
      "button",
    );
    expect(suggestions).toHaveLength(4);
    fireEvent.click(suggestions[1]!);
    expect(messageBox().value).toBe(CHAT_SUGGESTIONS[1]!.text);
    expect(transport.sendInputs).toHaveLength(0);

    // Con mensajes, la bienvenida y las sugerencias desaparecen.
    clickSend();
    await waitFor(() => expect(transport.sendInputs.length).toBe(1));
    expect(messagesRegion().querySelector(".law-welcome")).toBeNull();
    expect(screen.queryByRole("list", { name: "Sugerencias" })).toBeNull();
  });

  it("conversación nueva sin motor: no se nombra un modelo; las sugerencias rellenan, pero no se envía", async () => {
    installScript({
      supervisor: [
        supervisorStatus({ state: "stopped", active: false, profileId: null, pid: null }),
      ],
    });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await waitForBadge("Sin motor");
    clickNewConversation();
    const welcome = messagesRegion().querySelector(".law-welcome") as HTMLElement;
    expect(welcome.textContent).not.toContain("Responde");
    expect(welcome.textContent).toContain(PRIVACY_LINE);
    // T6 · fase 5: con el motor parado también se usan (antes, desactivadas).
    const suggestions = within(screen.getByRole("list", { name: "Sugerencias" })).getAllByRole(
      "button",
    );
    expect(suggestions).toHaveLength(CHAT_SUGGESTIONS.length);
    suggestions.forEach((button, index) => {
      fireEvent.click(button);
      expect(messageBox().value).toBe(CHAT_SUGGESTIONS[index]!.text);
      expect(sendButton().disabled).toBe(true);
    });
    expect(transport.sendInputs).toHaveLength(0);
  });

  it("cabecera única: título, Sencillo/Avanzado, tema y, en Avanzado, «Detalles»", async () => {
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    const header = screen.getByRole("banner", { name: "Estado del motor" });
    expect(within(header).getByRole("group", { name: "Modo de usuario" })).toBeTruthy();
    expect(within(header).getByRole("group", { name: "Tema" })).toBeTruthy();
    expect(within(header).queryByRole("button", { name: /Detalles/ })).toBeNull();
    fireEvent.click(within(header).getByRole("button", { name: "Avanzado" }));
    expect(within(header).getByRole("button", { name: /Detalles/ })).toBeTruthy();
    expect(detailsRegion()).toBeTruthy();
  });

  it("«Detalles» se recuerda cerrado entre sesiones", async () => {
    useAdvancedMode();
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    fireEvent.click(screen.getByRole("button", { name: /Detalles/ }));
    expect(JSON.parse(localStorage.getItem("law.preferences.v1") ?? "{}").chatDetailsHidden).toBe(
      true,
    );
    cleanup();
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    expect(screen.getByRole("button", { name: /Detalles/ }).getAttribute("aria-expanded")).toBe(
      "false",
    );
    expect(screen.queryByRole("region", { name: "Detalles técnicos" })).toBeNull();
  });

  it("el estado del motor se ve una sola vez: en «Detalles» si está abierto, si no en el chip", async () => {
    useAdvancedMode();
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    expect(screen.getAllByText("Modelo cargado")).toHaveLength(1);
    expect(within(detailsRegion()).getByText("Modelo cargado")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /Detalles/ }));
    openChipMenu();
    const chipPanel = screen.getByRole("group", { name: "Motor y modelo" });
    expect(within(chipPanel).getByText("Modelo cargado")).toBeTruthy();
    expect(screen.getAllByText("Modelo cargado")).toHaveLength(1);
  });

  it("Avanzado: cifras en «Última respuesta», no bajo ella, y contexto usado con barra", async () => {
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await replyWithMetrics(transport);

    // T6 · fase 5: bajo la respuesta, lo mismo que en Sencillo.
    const article = messagesRegion().querySelector(".law-workspace__message--assistant")!;
    expect(article.querySelector(".law-msg-metrics__line")).toBeNull();
    expect(article.textContent).not.toMatch(/tok\/s|tokens|1,3 s/);
    expect(within(article as HTMLElement).getByRole("button", { name: "Copiar mensaje" })).toBeTruthy();
    // El detalle de antes («Más») sigue en «Técnico».
    expect(techFact("La última respuesta", "Escribiendo")).toBe("800 ms");

    const last = within(detailsRegion()).getByRole("region", { name: "Última respuesta" });
    // T3b · fase 4a: en español la velocidad usa coma decimal, como el resto de cifras.
    expect(last.textContent).toContain("52,5 tok/s");
    expect(last.textContent).toContain("24 tokens");
    expect(last.textContent).toContain("1,3 s");

    const meter = within(detailsRegion()).getByRole("meter", { name: "Contexto usado" });
    expect(meter.getAttribute("aria-valuenow")).toBe("1024");
    expect(meter.getAttribute("aria-valuemax")).toBe("4096");
    expect(meter.getAttribute("aria-valuetext")).toMatch(/^25\s?%/);
    // La fila de la barra muestra «modelo · hora».
    expect(conversationAside().querySelector(".law-workspace__convo-meta")?.textContent).toMatch(
      new RegExp(`^${REAL_MODEL_ID} · \\d{2}:\\d{2}$`),
    );
  });

  it("Avanzado sin cifras del motor: contexto «no disponible» (nada se estima)", async () => {
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Sin cifras");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(delta("req-1", 1, "Vale."));
      transport.emit(completed("req-1"));
    });
    await waitFor(() => expect(screen.queryByRole("button", { name: /Detener/ })).toBeNull());
    expect(within(detailsRegion()).queryByRole("meter")).toBeNull();
    expect(messagesRegion().querySelector(".law-msg-metrics__line")).toBeNull();
    expect(perfRegion().textContent).toContain("El motor no envió métricas para este turno.");
    expect(figure("Velocidad")).toBe("no disponible");
  });

  it("«Reiniciar» pide confirmación, reinicia por el supervisor y no se ofrece con una respuesta en curso", async () => {
    useAdvancedMode();
    installScript(readyScript());
    alsoAnswer({ supervisor_restart: () => supervisorStatus({ state: "starting" }) });
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await waitForBadge("Modelo cargado");
    const restartCalls = () =>
      invokeMock.mock.calls.filter(([command]) => command === "supervisor_restart");

    const restart = within(detailsRegion()).getByRole("button", { name: "Reiniciar" });
    expect((restart as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(restart);
    expect(within(detailsRegion()).getByRole("alert").textContent).toContain(
      "¿Reiniciar el motor?",
    );
    fireEvent.click(within(detailsRegion()).getByRole("button", { name: "No" }));
    expect(restartCalls()).toHaveLength(0);

    fireEvent.click(within(detailsRegion()).getByRole("button", { name: "Reiniciar" }));
    fireEvent.click(within(detailsRegion()).getByRole("button", { name: "Sí, reiniciar" }));
    await waitFor(() => expect(restartCalls()).toHaveLength(1));
    expect(restartCalls()[0]![1]).toEqual({ profileId: "profile-a" });
  });

  it("«Reiniciar» deshabilitado mientras hay una respuesta en curso", async () => {
    useAdvancedMode();
    installScript(readyScript());
    const transport = new FakeTransport();
    mountWorkspace(new ConversationController({ transport }));
    await sendFromReady(transport, "Larga");
    const restart = within(detailsRegion()).getByRole("button", { name: "Reiniciar" });
    expect((restart as HTMLButtonElement).disabled).toBe(true);
    expect(restart.getAttribute("title")).toBe("Espera a que termine la respuesta.");
  });

  it("Avanzado: versión del motor en el chip y en «Detalles»; Sencillo no la consulta", async () => {
    const answers = {
      profiles_list: () => [
        {
          schemaVersion: 1,
          createdAtMs: 1,
          updatedAtMs: 1,
          profile: {
            id: "profile-a",
            name: "Perfil A",
            exePath: "C:/motores/basalt/basalt.exe",
            modelPath: "C:/modelos/modelo.gguf",
            maxContext: 4096,
          },
        },
      ],
      strata_profiles_list: () => [],
      engine_installations_scan: () => ({
        installations: [
          {
            id: "i1",
            engineId: "basalt",
            exePath: "C:\\motores\\basalt\\basalt.exe",
            version: "0.5.7",
            versionBasis: "known",
            platform: "windows",
            verification: "exeExists",
            compatibility: "unknown",
            source: "appInstallation",
          },
        ],
        warnings: [],
        scannedAtMs: 1,
        truncated: false,
      }),
    };
    installScript(readyScript());
    alsoAnswer(answers);
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    const commands = () => invokeMock.mock.calls.map(([command]) => String(command));
    expect(commands()).not.toContain("profiles_list");
    expect(commands()).not.toContain("engine_installations_scan");
    expect(screen.getByRole("status", { name: "Estado del chat" }).textContent).not.toContain(
      "0.5.7",
    );

    cleanup();
    useAdvancedMode();
    installScript(readyScript());
    alsoAnswer(answers);
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    await waitFor(() =>
      expect(screen.getByRole("status", { name: "Estado del chat" }).textContent).toContain(
        "Basalt 0.5.7",
      ),
    );
    expect(screen.getByRole("status", { name: "Estado del chat" }).textContent).toContain(
      REAL_MODEL_ID,
    );
    expect(within(detailsRegion()).getByText("Basalt 0.5.7")).toBeTruthy();
    // Lectura al montar, sin sondeo: con el tiempo la cuenta no crece
    // (StrictMode monta dos veces en desarrollo; por eso no se fija en 1).
    const scans = () =>
      commands().filter((command) => command === "engine_installations_scan").length;
    const afterMount = scans();
    expect(afterMount).toBeGreaterThan(0);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 200));
    });
    expect(scans()).toBe(afterMount);
  });

  it("Avanzado: la cuenta de adjuntos sigue a la vista (en Sencillo ya no)", async () => {
    useAdvancedMode();
    installScript(readyScript());
    mountWorkspace(new ConversationController({ transport: new FakeTransport() }));
    await waitForBadge("Modelo cargado");
    clickNewConversation();
    fireEvent.change(document.querySelector('input[type="file"]') as HTMLInputElement, {
      target: { files: [new File(["fn main() {}\n"], "main.rs", { type: "" })] },
    });
    await waitFor(() => expect(screen.getByText(/Adjuntos: .* de 6 KB/)).toBeTruthy());
  });
});

/* ════════ T3b · fase 4a: el chat en inglés ════════ */

describe("el chat en inglés (T3b, fase 4a)", () => {
  function mountEnglish(controller: ConversationController, extra: Record<string, unknown> = {}) {
    localStorage.setItem("law.preferences.v1", JSON.stringify({ language: "en", ...extra }));
    return render(
      <StrictMode>
        <PreferencesProvider>
          <I18nProvider>
            <EngineStatusProvider>
              <SupervisorStatusProvider>
                <ManagedEngineStatusProvider>
                  <ConversationProvider controller={controller}>
                    <SupervisorInferenceBridge />
                    <Workspace navigate={navigateMock} />
                  </ConversationProvider>
                </ManagedEngineStatusProvider>
              </SupervisorStatusProvider>
            </EngineStatusProvider>
          </I18nProvider>
        </PreferencesProvider>
      </StrictMode>,
    );
  }

  /** Texto visible + ayudas (placeholder, title, aria-label), sin los
   *  nombres que vienen de fuera (modelo informado por el motor). */
  function visibleText(): string {
    const extras = Array.from(document.querySelectorAll<HTMLElement>("[placeholder],[title],[aria-label]"))
      .flatMap((element) => [
        element.getAttribute("placeholder"),
        element.getAttribute("title"),
        element.getAttribute("aria-label"),
      ])
      .filter((value): value is string => value !== null)
      .join(" ");
    return `${document.body.textContent ?? ""} ${extras}`.split(REAL_MODEL_ID).join(" ");
  }

  async function newConversationAndSend(transport: FakeTransport, text: string): Promise<void> {
    await waitFor(() => expect(screen.getByText("Model loaded")).toBeTruthy());
    const aside = screen.getByRole("complementary", { name: "Conversations" });
    fireEvent.click(within(aside).getByRole("button", { name: "New conversation" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: text } });
    fireEvent.click(screen.getByRole("button", { name: /Send/ }));
    await waitFor(() => expect(transport.sendInputs.length).toBeGreaterThan(0));
  }

  it("4b-2: los adjuntos nuevos llevan la cabecera en inglés y la burbuja muestra la ficha", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountEnglish(new ConversationController({ transport }));
    await waitFor(() => expect(screen.getByText("Model loaded")).toBeTruthy());
    const aside = screen.getByRole("complementary", { name: "Conversations" });
    fireEvent.click(within(aside).getByRole("button", { name: "New conversation" }));
    fireEvent.change(document.querySelector('input[type="file"]') as HTMLInputElement, {
      target: { files: [new File(["fn main() {}\n"], "main.rs", { type: "" })] },
    });
    await waitFor(() => expect(screen.getByText("main.rs")).toBeTruthy());
    fireEvent.change(screen.getByRole("textbox", { name: "Message" }), { target: { value: "Review this" } });
    fireEvent.click(screen.getByRole("button", { name: /^Send/ }));
    await waitFor(() => expect(transport.sendInputs.length).toBe(1));
    const sent = transport.sendInputs[0]!.messages!;
    expect(sent[sent.length - 1]!.content).toBe(
      "Review this\n\nAttached file: main.rs\n```rust\nfn main() {}\n```",
    );
    const bubble = document.querySelector(".law-workspace__message--user") as HTMLElement;
    expect(within(bubble).getByText("main.rs")).toBeTruthy();
    expect(bubble.textContent).not.toContain("Attached file:");
  });

  it("Sencillo: bienvenida, barra y cuadro en inglés, sin jerga ni restos de español", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    const controller = new ConversationController({ transport });
    withConversations(controller, "Bread recipe");
    mountEnglish(controller);
    await waitFor(() => expect(screen.getByText("Model loaded")).toBeTruthy());
    const aside = screen.getByRole("complementary", { name: "Conversations" });
    fireEvent.click(within(aside).getByRole("button", { name: "New conversation" }));

    expect(screen.getByRole("heading", { name: "What can I help you with today?" })).toBeTruthy();
    expect(document.body.textContent).toContain("Answered by");
    expect(document.body.textContent).toContain("Your conversations stay on your computer");
    expect(within(aside).getByText("Today")).toBeTruthy();
    expect(within(aside).getByRole("button", { name: "Open Bread recipe" })).toBeTruthy();
    // El título de la conversación nueva también va en inglés.
    expect(screen.getByRole("heading", { level: 2, name: "New conversation" })).toBeTruthy();
    expect(screen.getByRole("textbox", { name: "Message" }).getAttribute("placeholder")).toBe(
      "Write a message…",
    );
    expect(screen.getByRole("status", { name: "Chat status" }).textContent).toContain(
      "Model available",
    );
    // Sugerencia: rellena el cuadro en inglés y no envía.
    fireEvent.click(screen.getByRole("button", { name: "Summarize a text" }));
    expect((screen.getByRole("textbox", { name: "Message" }) as HTMLTextAreaElement).value).toBe(
      "Summarize this text in five points:\n\n",
    );
    expect(transport.sendInputs).toHaveLength(0);

    const text = visibleText();
    const jargon = CHAT_JARGON_EN.exec(text);
    expect(jargon === null ? null : `«${jargon[0]}» en …${text.slice(Math.max(0, jargon.index - 60), jargon.index + 40)}…`).toBeNull();
    const spanish = /[áéíóúñ¿¡«»]/i.exec(text);
    expect(spanish === null ? null : `…${text.slice(Math.max(0, spanish.index - 60), spanish.index + 40)}…`).toBeNull();
  });

  it("Avanzado: cifras con formato inglés, «Details» y estado del motor en inglés", async () => {
    installScript(readyScript());
    const transport = new FakeTransport();
    mountEnglish(new ConversationController({ transport }), { userMode: "advanced" });
    await newConversationAndSend(transport, "Hello engine");
    await waitFor(() => expect(transport.pendingSends).toBe(1));
    act(() => {
      transport.resolveSend("req-1");
      transport.emit(started("req-1"));
      transport.emit(metaEvent("req-1", 1, { model: REAL_MODEL_ID }));
      transport.emit(delta("req-1", 2, "Ready."));
      transport.emit(
        metricsEvent("req-1", 3, {
          usage: { promptTokens: 1000, completionTokens: 24, totalTokens: 1024 },
          timings: {
            promptMs: 450,
            promptPerSecond: null,
            promptPerTokenMs: null,
            predictedMs: 800,
            predictedPerSecond: 52.5,
            predictedPerTokenMs: null,
          },
        }),
      );
      transport.emit(finish("req-1", 4, "stop"));
      transport.emit(completed("req-1"));
    });
    await waitFor(() => expect(screen.queryByRole("button", { name: /Stop/ })).toBeNull());

    const messages = screen.getByRole("region", { name: "Messages" });
    // T6 · fase 5: las cifras, solo en «Details» (se comprueban abajo).
    expect(messages.querySelector(".law-msg-metrics__line")).toBeNull();
    expect(within(messages).getByText(`Assistant · ${REAL_MODEL_ID}`)).toBeTruthy();

    const details = screen.getByRole("region", { name: "Technical details" });
    expect(within(details).getByText("Model loaded")).toBeTruthy();
    const last = within(details).getByRole("region", { name: "Last answer" });
    expect(last.textContent).toContain("52.5 tok/s");
    expect(last.textContent).toContain("24 tokens");
    expect(last.textContent).toContain("1.3 s");
    const meter = within(details).getByRole("meter", { name: "Context used" });
    expect(meter.getAttribute("aria-valuetext")).toBe("25% of the context");
    expect(details.textContent).toContain("1,024 of 4,096 tokens (25%)");
    expect(within(details).getByRole("button", { name: /Restart/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Details" }).getAttribute("aria-expanded")).toBe("true");
  });

  it("4b-4: si Rust rechaza «Restart», se lee su motivo en inglés (antes, «[object Object]»)", async () => {
    installScript(readyScript());
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation(async (command: string, payload?: unknown) => {
      // El rechazo llega de Tauri como objeto (`SupervisorCommandError`).
      if (command === "supervisor_restart") {
        throw { code: "portInUse", message: ui("supervisor.error.portTakenOnRestart", { port: 8080 }) };
      }
      return base(command, payload);
    });
    mountEnglish(new ConversationController({ transport: new FakeTransport() }), { userMode: "advanced" });
    await waitFor(() => expect(screen.getAllByText("Model loaded").length).toBeGreaterThan(0));
    const details = screen.getByRole("region", { name: "Technical details" });
    fireEvent.click(within(details).getByRole("button", { name: "Restart" }));
    fireEvent.click(within(details).getByRole("button", { name: "Yes, restart" }));
    const alert = await within(details).findByRole("alert");
    expect(alert.textContent).toMatch(/^Could not restart: .*8,?080/);
    expect(alert.textContent).not.toMatch(/\[object Object\]|[áéíóúñ¿¡«»]/i);
  });

  it("4b-4: las alertas de la app al crear una conversación salen en inglés", async () => {
    installScript(readyScript());
    const controller = new ConversationController({ transport: new FakeTransport() });
    mountEnglish(controller);
    await waitFor(() => expect(screen.getByText("Model loaded")).toBeTruthy());
    vi.spyOn(controller, "createConversation").mockImplementation(() => {
      throw new ContractShapeError("supervisorReply");
    });
    // T6 · fase 5: se crea al enviar, así que el aviso sale entonces (antes, al
    // pulsar «New conversation»), y lo escrito sigue en el cuadro.
    const box = screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Message" });
    fireEvent.change(box, { target: { value: "Hello engine" } });
    fireEvent.click(screen.getByRole("button", { name: /Send/ }));
    expect(
      await screen.findByText(
        /Could not create the conversation: The backend returned an unexpected supervisor response\./,
      ),
    ).toBeTruthy();
    expect(box.value).toBe("Hello engine");
  });
});

