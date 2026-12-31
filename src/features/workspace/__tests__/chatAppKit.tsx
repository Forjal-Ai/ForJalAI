/**
 * La `App` real con dos modelos de llama.cpp y la base de conversaciones en
 * memoria (`FakeProtectedIpc`). Cada prueba pone su `vi.mock` de
 * `@tauri-apps/api/core` y pasa aquí los dobles.
 */
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, type Mock } from "vitest";
import App from "../../../App";
import { I18nProvider } from "../../../i18n/I18nProvider";
import { EngineStatusProvider } from "../../../lib/engineStatus";
import type { ThinkingDto } from "../../../lib/inference";
import { ManagedEngineStatusProvider } from "../../../lib/managedEngineStatus";
import { PreferencesProvider } from "../../../lib/preferences";
import {
  resetProtectedModeForTests,
  resetProtectedRuntimeForTests,
} from "../../../lib/protectedWorkspaceStore";
import { resetProjectStoreForTests } from "../../../lib/projectStore";
import { resetAppStoreForTests } from "../../../lib/appStore";
import type { SwitchDto } from "../../../lib/skills";
import { resetSkillStoreForTests } from "../../../lib/skillStore";
import type { MessageRecordDto } from "../../../lib/storage";
import type { SupervisorStatusDto } from "../../../lib/supervisor";
import { SupervisorStatusProvider } from "../../../lib/supervisorStatus";
import checkGolden from "../../../lib/__tests__/fixtures/llama_profile_check.golden.json";
import enginesListGolden from "../../../lib/__tests__/fixtures/engines_list.golden.json";
import performanceGolden from "../../../lib/__tests__/fixtures/performance_report.golden.json";
import systemFactsGolden from "../../../lib/__tests__/fixtures/system_facts_get.golden.json";
import { supervisorStatus } from "../../../lib/__tests__/inferenceTestKit";
import {
  FakeProtectedIpc,
  type FakeProtectedBackendOptions,
} from "../../../lib/__tests__/protectedWorkspaceTestKit";
import { FakeBackend, SLOW, setPreferences } from "../../downloads/__tests__/fakeBackend";
import { managedStatusFor, strataServiceFor } from "../../engine-studio/__tests__/engineHomeKit";
import { FakeApps } from "../../apps/__tests__/fakeApps";
import { FakeSkills } from "../../skills/__tests__/fakeSkills";
import { FakeFiles } from "./fakeFiles";
import { NO_DIAGNOSIS, NO_LOGS } from "../../system/__tests__/systemKit";

export { SLOW };
export const GPT = "llama_gpt";
export const QWEN = "llama_mio";
export const MODEL: Record<string, string> = {
  [GPT]: "gpt-oss-20b-MXFP4",
  [QWEN]: "Qwen3.8-27B-UD-Q4_K_M",
};

export interface ChatChannels {
  create: (onMessage: (message: unknown) => void) => { toJSON(): string };
}

export class ChatApp {
  ipc = new FakeProtectedIpc();
  backend = new FakeBackend();
  skills = new FakeSkills();
  apps = new FakeApps();
  files = new FakeFiles();
  status: SupervisorStatusDto = this.loaded(QWEN);
  /** Órdenes al motor, en orden. */
  orders: string[] = [];
  /** Qué se le puede pedir a cada modelo al pensar. */
  thinking: Record<string, ThinkingDto[]> = { [GPT]: ["deep"], [QWEN]: ["off"] };
  /** ¿Sabe usar herramientas cada modelo? `undefined` = el motor no lo dice. */
  tools: Record<string, boolean | undefined> = { [GPT]: true, [QWEN]: true };
  contextTokens = 8192;
  /** Los que se cargan viendo imágenes aunque no se pida (T13). */
  alwaysSee = new Set<string>();
  /** El que está cargado se arrancó para que viera. */
  private startedToSee = false;
  /** Lo que atiende la prueba antes que nadie; `undefined` = que siga. Para
   *  contestar `null`, o cualquier otro valor tal cual, `{ value }`. */
  intercept: (command: string, args: Record<string, unknown>) => unknown = () => undefined;

  constructor(
    invokeMock: Mock,
    private readonly channels: ChatChannels,
    options: FakeProtectedBackendOptions = {},
  ) {
    localStorage.clear();
    setPreferences("es", "simple");
    resetProtectedModeForTests();
    resetProtectedRuntimeForTests();
    resetProjectStoreForTests();
    resetSkillStoreForTests();
    resetAppStoreForTests();
    this.useBase(options);
    this.backend.llamaProfiles = [GPT, QWEN].map((id) => ({
      schemaVersion: 1,
      createdAtMs: 1,
      updatedAtMs: 1,
      origin: "app",
      profile: {
        id,
        name: MODEL[id]!,
        exePath: "C:\\l\\llama-server.exe",
        modelPath: `D:\\m\\${MODEL[id]}.gguf`,
        port: 8080,
        tuning: {},
      },
    }));
    invokeMock.mockReset();
    invokeMock.mockImplementation(
      (command: string, args?: Record<string, unknown>, options?: object) =>
        this.answer(command, args ?? {}, options),
    );
  }

  useBase(options: FakeProtectedBackendOptions): void {
    this.ipc = new FakeProtectedIpc(options);
    this.ipc.attachmentOf = (id) => this.files.ready(id);
    this.channels.create = (onMessage) => this.ipc.createChannel(onMessage);
  }

  loaded(profileId: string): SupervisorStatusDto {
    return supervisorStatus({ state: "ready", active: true, generation: 3, profileId });
  }

  /** Alguien lo reinicia desde otra sección, sin pedirle que vea. */
  restartElsewhere(): void {
    this.startedToSee = false;
    this.status = { ...this.status, generation: this.status.generation + 2 };
  }

  private async answer(
    command: string,
    args: Record<string, unknown>,
    options?: object,
  ): Promise<unknown> {
    const own = await this.intercept(command, args);
    if (own !== undefined) {
      return typeof own === "object" && own !== null && "value" in own ? own.value : own;
    }
    const aboutFiles = this.files.answer(command, args, options);
    if (aboutFiles !== undefined) return aboutFiles;
    const aboutSkills = this.skills.answer(command, args);
    if (aboutSkills !== undefined) return aboutSkills;
    const aboutApps = this.apps.answer(command, args);
    if (aboutApps !== undefined) return aboutApps;
    if (command === "protected_turn_begin") {
      const input = args.input as {
        conversationId: string;
        skills?: { switchOn: SwitchDto[] };
        apps?: { switchOn: string[]; call: string | null };
      };
      this.skills.begin(input.conversationId, input.skills?.switchOn ?? []);
      if (input.apps !== undefined) this.apps.begin(input.conversationId, input.apps);
    }
    if (command.startsWith("protected_")) return this.ipc.invoke(command, args);
    switch (command) {
      case "engines_list":
        return enginesListGolden;
      case "system_facts_get":
        return systemFactsGolden[0];
      case "performance_report":
        return performanceGolden[0];
      case "managed_run_logs":
        return NO_LOGS;
      case "managed_run_diagnostics":
        return NO_DIAGNOSIS;
      case "strata_service_status":
        return strataServiceFor(this.status, "strata");
      case "llama_profile_check":
        return { ...checkGolden.ok, issues: [] };
      case "supervisor_stop":
        this.orders.push("stop");
        this.status = {
          ...this.status,
          state: "stopped",
          active: false,
          pid: null,
          uptimeMs: null,
          generation: this.status.generation + 1,
        };
        return this.status;
      case "llama_service_start": {
        const profileId = String(args.profileId);
        this.startedToSee = args.images === true;
        this.orders.push(`start ${profileId}${this.startedToSee ? " para ver" : ""}`);
        this.status = { ...this.loaded(profileId), state: "starting", generation: this.status.generation + 1 };
        return this.status;
      }
      case "supervisor_status":
        if (this.status.state === "starting") this.status = { ...this.status, state: "ready" };
        return this.status;
      case "managed_service_status":
        return this.service();
      default:
        return this.backend.handle(command, args);
    }
  }

  private service(): unknown {
    const { status } = this;
    const managed = {
      ...managedStatusFor(status, "strata"),
      engine: status.active ? "llama-cpp" : null,
    };
    if (status.state !== "ready") return managed;
    const offered = this.thinking[status.profileId ?? ""] ?? [];
    const profile = status.profileId ?? "";
    const sees =
      this.alwaysSee.has(profile) ||
      (this.startedToSee && this.files.visions.some((one) => one.profileId === profile && one.ready));
    return {
      ...managed,
      port: 8080,
      url: "http://127.0.0.1:8080",
      httpStatus: 200,
      identity: "verified",
      serviceVerified: true,
      models: [
        {
          id: MODEL[status.profileId ?? ""],
          created: null,
          ownedBy: null,
          status: "loaded",
          asleep: false,
          contextTokens: this.contextTokens,
          inputModalities: sees ? ["text", "image"] : ["text"],
          outputModalities: ["text"],
          // Rust no lo manda si no hay nada que ofrecer.
          ...(offered.length > 0 ? { thinking: offered } : {}),
          ...(this.tools[status.profileId ?? ""] === undefined
            ? {}
            : { tools: this.tools[status.profileId ?? ""] }),
        },
      ],
    };
  }

  /** Una conversación guardada con `turns` preguntas contestadas. */
  seed(id: string, title: string, turns: number, more: Partial<MessageRecordDto> = {}): void {
    const at = 1_700_000_000_000;
    const messages = Array.from({ length: turns * 2 }, (_, index): MessageRecordDto => {
      const assistant = index % 2 === 1;
      const number = Math.floor(index / 2) + 1;
      return {
        id: `${id}-m${index}`,
        conversationId: id,
        seq: index + 1,
        role: assistant ? "assistant" : "user",
        content: assistant ? `Respuesta ${number}` : `Pregunta ${number}`,
        reasoningContent: null,
        status: assistant ? "completed" : null,
        requestId: assistant ? `r${number}` : null,
        profileId: assistant ? QWEN : null,
        modelId: assistant ? MODEL[QWEN]! : null,
        finishReason: assistant ? "stop" : null,
        error: null,
        usage: null,
        timings: null,
        createdAtMs: at + index,
        ...(assistant ? more : {}),
      };
    });
    this.ipc.seedConversation(
      {
        id,
        title,
        systemPrompt: null,
        profileId: null,
        modelId: null,
        createdAtMs: at,
        updatedAtMs: at,
      },
      messages,
    );
  }

  /** Lo que se ha pedido a Rust en cada turno. */
  sent(): Record<string, unknown>[] {
    return this.ipc.calls
      .filter((call) => call.command === "protected_turn_begin")
      .map((call) => call.args.input as Record<string, unknown>);
  }

  async open(language: "es" | "en" = "es"): Promise<void> {
    render(
      <StrictMode>
        <PreferencesProvider>
          <I18nProvider>
            <EngineStatusProvider>
              <SupervisorStatusProvider>
                <ManagedEngineStatusProvider>
                  <App />
                </ManagedEngineStatusProvider>
              </SupervisorStatusProvider>
            </EngineStatusProvider>
          </I18nProvider>
        </PreferencesProvider>
      </StrictMode>,
    );
    await go("Chat");
    await screen.findByRole("textbox", { name: language === "es" ? "Mensaje" : "Message" }, SLOW);
  }

  /** Cerrar la app y volver a abrirla, sobre la misma base. */
  async restart(): Promise<void> {
    cleanup();
    resetProjectStoreForTests();
    resetSkillStoreForTests();
    resetAppStoreForTests();
    resetProtectedModeForTests();
    resetProtectedRuntimeForTests();
    await this.open();
  }

  close(): void {
    cleanup();
    this.backend.dropReplies();
    resetProtectedModeForTests();
    resetProtectedRuntimeForTests();
  }

  /** Escribe, envía y espera a que la respuesta quede guardada. */
  async ask(text: string): Promise<void> {
    const before = this.ipc.callCount("protected_turn_confirm");
    await send(text);
    await waitFor(
      () => expect(this.ipc.callCount("protected_turn_confirm")).toBe(before + 1),
      SLOW,
    );
    await screen.findByRole("button", { name: "Enviar" }, SLOW);
  }
}

/* ─────────────── Lo que hace quien usa la app ─────────────── */

export async function go(page: string): Promise<void> {
  const menu = (await screen.findAllByRole("navigation", undefined, SLOW))[0]!;
  fireEvent.click(within(menu).getByRole("button", { name: page }));
}
export const box = (): HTMLTextAreaElement =>
  screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Mensaje" });
export const type = (value: string): boolean => fireEvent.change(box(), { target: { value } });
export const sendButton = (): HTMLButtonElement =>
  screen.getByRole<HTMLButtonElement>("button", { name: "Enviar" });
export async function send(text: string): Promise<void> {
  type(text);
  await waitFor(() => expect(sendButton().disabled).toBe(false), SLOW);
  fireEvent.click(sendButton());
}
export async function openConversation(title: string): Promise<void> {
  fireEvent.click(await screen.findByRole("button", { name: `Abrir ${title}` }, SLOW));
}
export const wait = (ms: number): Promise<void> =>
  act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));
export const messages = (): HTMLElement => screen.getByRole("region", { name: "Mensajes" });
