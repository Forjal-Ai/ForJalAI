/**
 * T16 — Un modelo que no arranca con la versión nueva de llama.cpp sigue con la suya, sin que haya
 * que hacer nada, y el chat lo dice una vez.
 */
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock, channels } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  channels: {
    create: (_: (message: unknown) => void): { toJSON(): string } => ({ toJSON: () => "" }),
  },
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
  Channel: class {
    private readonly inner: { toJSON(): string };
    constructor(onmessage: (message: unknown) => void) {
      this.inner = channels.create(onmessage);
    }
    toJSON(): string {
      return this.inner.toJSON();
    }
  },
}));

import type { LlamaVersionsDto } from "../../../lib/llamaVersions";
import { LAST_LAUNCH_STORAGE_KEY } from "../../../lib/lastLaunch";
import { ChatApp, GPT, MODEL, SLOW, wait } from "./chatAppKit";

beforeAll(() => {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
});

let app: ChatApp;
let told: LlamaVersionsDto;
/** Lo que se ha preguntado y dicho de las versiones, en orden. */
let asked: string[];

beforeEach(() => {
  app = new ChatApp(invokeMock, channels);
  app.status = { ...app.status, state: "stopped", active: false, generation: 0, profileId: null };
  localStorage.setItem(
    LAST_LAUNCH_STORAGE_KEY,
    JSON.stringify({ engine: "llama-cpp", profileId: GPT }),
  );
  asked = [];
  told = {
    installed: [
      { installationId: "n", version: "1.3.0", bytes: 1 },
      { installationId: "v", version: "1.2.0", bytes: 1 },
    ],
    models: [{ profileId: GPT, version: "1.2.0", newer: "failed", news: true }],
  };
  app.intercept = (command, args) => {
    if (command === "llama_versions") {
      asked.push("versiones");
      return told;
    }
    if (command === "llama_version_seen") {
      asked.push(`visto ${args.profileId}`);
      return { value: null };
    }
    return undefined;
  };
});
afterEach(() => app.close());

const notice = () => screen.queryByText(/no arranca con llama\.cpp 1\.3\.0/);

describe("un modelo que no pasa a la versión nueva", () => {
  it("se dice con el modelo ya cargado, y al darse por enterado se va", async () => {
    await app.open();
    await waitFor(() => expect(notice()).not.toBeNull(), SLOW);
    expect(app.orders).toEqual([`start ${GPT}`]);
    const box = notice()!.closest<HTMLElement>(".law-chat__notice")!;
    expect(box.textContent).toContain(`${MODEL[GPT]} no arranca con llama.cpp 1.3.0, así que sigue con la 1.2.0.`);
    // No es un fallo: no hay nada que arreglar.
    expect(box.getAttribute("role")).toBe("status");
    fireEvent.click(within(box).getByRole("button", { name: "Entendido" }));
    await waitFor(() => expect(notice()).toBeNull());
    expect(asked).toContain(`visto ${GPT}`);
  });

  it("si ha pasado, no se dice nada", async () => {
    told = { ...told, models: [{ profileId: GPT, version: "1.3.0", newer: null, news: false }] };
    await app.open();
    await waitFor(() => expect(asked).toContain("versiones"), SLOW);
    await wait(80);
    expect(notice()).toBeNull();
  });

  it("sin ningún modelo cargado, ni se pregunta", async () => {
    localStorage.removeItem(LAST_LAUNCH_STORAGE_KEY);
    await app.open();
    await wait(120);
    expect(asked).toEqual([]);
  });
});
