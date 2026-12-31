/**
 * Textos llanos del modo Sencillo (T3, fase 5): todos sin jerga y la puerta
 * de la ruta protegida con las mismas condiciones que `applyProtectedRouteGate`.
 */

import { describe, expect, it } from "vitest";
import { EN, ES } from "../../../i18n";
import type { WorkspaceRouteStatus } from "../../../lib/workspaceIntegration";
import { ConversationControllerError, type AssistantMessageDto } from "../../../lib/inferenceController";
import chatErrorCodes from "../../../lib/__tests__/fixtures/chat_error_codes.golden.json";
import {
  applyProtectedRouteGate,
  deriveWorkspaceEngineView,
  type ComposerContextKind,
  type WorkspaceEngineStatus,
} from "../engine-state";
import { deriveEngineNotice } from "../composer";
import {
  CHAT_JARGON,
  CHAT_JARGON_EN,
  plainBlockReason,
  plainComposerLabel,
  plainErrorMessage,
  rejectionReason,
  technicalErrorMessage,
  plainPhaseLabel,
  plainRouteGate,
  turnBadgeLabel,
} from "../plainText";

const STATUSES: WorkspaceEngineStatus[] = [
  "unsupported",
  "unknown",
  "error",
  "noEngine",
  "externalOnly",
  "starting",
  "stopping",
  "verifying",
  "unreachable",
  "serviceReady",
  "modelChoice",
  "modelReady",
];
const KINDS: ComposerContextKind[] = [
  "initError",
  "storageUnavailable",
  "cancellationRequested",
  "generationActive",
  "conversationsRecovering",
  "engineStarting",
  "modelLoading",
  "engineStopped",
  "modelReady",
  "checking",
];
const PHASES: AssistantMessageDto["phase"][] = [
  "submitting",
  "streaming",
  "cancelling",
  "completed",
  "cancelled",
  "failed",
  "disconnected",
];

function route(overrides: Partial<WorkspaceRouteStatus> = {}): WorkspaceRouteStatus {
  return {
    document: "active",
    storageAvailable: true,
    storageSchemaVersion: 1,
    storageError: null,
    dbPath: "C:/x/conversations.sqlite3",
    storageMode: "production",
    startupRecovery: { state: "done", recovered: 0, error: null },
    ...overrides,
  } as WorkspaceRouteStatus;
}

const ROUTES: [string, WorkspaceRouteStatus | null, boolean][] = [
  ["error de lectura", null, true],
  ["sin lectura", null, false],
  ["pendiente", route({ document: "pending" }), false],
  ["inactiva", route({ document: "inactive" }), false],
  ["invalidada", route({ document: "invalidated" }), false],
  ["sin almacén", route({ storageAvailable: false }), false],
  ...["upgradeNoSpace", "upgradeFailed"].map((code): (typeof ROUTES)[number] => [
    code,
    route({ storageAvailable: false, storageError: { code, message: "jerga SQLite" } }),
    false,
  ]),
  ["activa", route(), false],
];

describe("detector de jerga", () => {
  it("reconoce la jerga técnica del chat", () => {
    for (const word of [
      "tokens",
      "Inferencia activa",
      "confirmación terminal",
      "petición req-1",
      "perfil",
      "Generación activa",
      "supervisor",
      "puerto 8080",
      "base de producción",
      "IPC",
      "fragmentos",
      "reconciliación",
      "streaming",
      "SQLite",
      "ruta protegida",
      "Autoridad",
    ]) {
      expect(CHAT_JARGON.test(word), word).toBe(true);
    }
  });

  it("no confunde palabras llanas", () => {
    for (const word of ["Generando…", "Terminó", "Respondiendo…", "Escribiendo…", "Detenida"]) {
      expect(CHAT_JARGON.test(word), word).toBe(false);
    }
  });
});

describe("textos llanos sin jerga", () => {
  it("cabecera, bloqueo, composer, fases y errores", () => {
    const texts: string[] = [turnBadgeLabel(false)];
    for (const status of STATUSES) {
      texts.push(plainBlockReason(status, false) ?? "");
      texts.push(deriveEngineNotice(status, false)?.text ?? "");
    }
    for (const kind of KINDS) texts.push(plainComposerLabel(kind));
    for (const phase of PHASES) texts.push(plainPhaseLabel(phase));
    for (const code of [
      "engineStopped",
      "generationChanged",
      "engineDisconnected",
      "ipcRejected",
      "conversationNotFound",
      "contextFull",
      "questionTooLong",
      "engineRejected",
      "httpStatus",
      "noManagedService",
      "protectedTurnRecoveredRestart",
    ]) {
      texts.push(plainErrorMessage(code, "jerga: supervisor IPC"));
    }
    for (const [, value, errored] of ROUTES) {
      const gate = plainRouteGate(value, errored);
      if (gate !== null) texts.push(gate.label, gate.text);
    }
    for (const text of texts) expect(CHAT_JARGON.exec(text), text).toBeNull();
  });

  it("los textos de la fase 1 de T8, en los dos idiomas", () => {
    const words = (value: unknown): string[] =>
      typeof value === "string"
        ? [value]
        : typeof value === "function"
          ? [String((value as (...args: string[]) => string)("5", "9"))]
          : Object.values(value as object).flatMap(words);
    for (const [i18n, jargon] of [
      [ES, CHAT_JARGON],
      [EN, CHAT_JARGON_EN],
    ] as const) {
      const t = i18n.t.chat;
      for (const text of words([
        t.effort,
        t.instructions,
        t.versions,
        t.file,
        t.contextCut,
        t.conversationFull,
        t.cutShort,
        t.savedAs,
        t.saveConversation,
      ])) {
        expect(jargon.exec(text), text).toBeNull();
      }
    }
  });

  it("si la base no se ha podido actualizar, dice por qué y qué hacer", () => {
    const text = (code: string) =>
      plainRouteGate(
        route({ storageAvailable: false, storageError: { code, message: "x" } }),
        false,
      )?.text;
    expect(text("upgradeNoSpace")).toMatch(/no queda sitio en el disco.*libera espacio/);
    expect(text("upgradeFailed")).toMatch(/siguen como estaban/);
    expect(text("corrupted")).toBe(ES.t.plain.gateStorageText);
  });

  it("modo técnico: el indicador de turno conserva su nombre", () => {
    expect(turnBadgeLabel(true)).toBe("Inferencia activa");
  });

  it("con un código de error desconocido se muestra el mensaje del backend", () => {
    expect(plainErrorMessage("nuevoFallo", "No existe.")).toBe("No existe.");
    expect(plainErrorMessage("toString", "mensaje real")).toBe("mensaje real");
  });

  // El mensaje del backend está en español: en inglés no se enseña nunca.
  it("cada fallo que puede dar el motor tiene su frase, llana y en los dos idiomas", () => {
    expect(chatErrorCodes.length).toBeGreaterThan(20);
    for (const code of chatErrorCodes) {
      for (const [i18n, jargon] of [
        [ES, CHAT_JARGON],
        [EN, CHAT_JARGON_EN],
      ] as const) {
        const text = plainErrorMessage(code, "frase de Rust", i18n);
        expect(text, code).not.toMatch(/frase de Rust|\(/);
        expect(jargon.exec(text), text).toBeNull();
        expect(technicalErrorMessage(code, "frase de Rust", EN), code).toMatch(/^[^(]*( \(frase de Rust\))?$/);
      }
    }
    expect(plainErrorMessage("nuevoFallo", "frase de Rust", EN)).toBe("Something went wrong (nuevoFallo).");
    expect(technicalErrorMessage("nuevoFallo", "frase de Rust", EN)).toBe("Something went wrong (nuevoFallo).");
  });

  it("en Avanzado y en español se conserva lo que explica Rust", () => {
    expect(technicalErrorMessage("invalidRequest", "la petición supera el máximo")).toBe(
      "la petición supera el máximo",
    );
    expect(technicalErrorMessage("invalidRequest", "la petición supera el máximo", EN)).toBe(
      "ForJalAI could not prepare the message for the engine.",
    );
  });

  it("un rechazo cualquiera se explica en el idioma de la interfaz", () => {
    const rejection = { code: "inferenceActive", message: "Ya hay una inferencia en curso" };
    expect(rejectionReason(rejection, EN)).toBe("The engine is still answering. Wait until it finishes.");
    expect(rejectionReason(new ConversationControllerError("inferenceActive", "x"), EN)).toBe(
      rejectionReason(rejection, EN),
    );
    // Sin código, lo de siempre: un texto de Rust con el suyo, o el del sistema.
    expect(rejectionReason(new Error("no space left"), EN)).toBe("no space left");
    expect(rejectionReason(undefined, EN)).toBe(EN.t.contract.noResponse);
  });

  it("Avanzado añade los datos del rechazo a la frase, sin mezclar idiomas", () => {
    expect(technicalErrorMessage("contextFull", "8760 / 8192 tokens", EN)).toMatch(
      /no longer fits.*\(8760 \/ 8192 tokens\)$/,
    );
    expect(technicalErrorMessage("engineRejected", "HTTP 400: bad role")).toBe(
      "El motor ha rechazado el mensaje. (HTTP 400: bad role)",
    );
    for (const code of ["httpStatus", "noManagedService", "protectedTurnRecoveredRestart"]) {
      expect(technicalErrorMessage(code, "frase en español", EN)).not.toContain("español");
    }
    expect(technicalErrorMessage("streamAborted", "out of memory", EN)).toBe(
      "The engine had a problem while answering. (out of memory)",
    );
  });

  it("se puede chatear: sin motivo de bloqueo", () => {
    for (const status of STATUSES) expect(plainBlockReason(status, true)).toBeNull();
  });

  it("los estados que ya explica el aviso no repiten el bloqueo", () => {
    for (const status of STATUSES) {
      const notice = deriveEngineNotice(status, false);
      if (notice !== null) expect(plainBlockReason(status, false), status).toBeNull();
    }
  });
});

describe("puerta llana = puerta técnica", () => {
  it("bloquea exactamente cuando bloquea `applyProtectedRouteGate`", () => {
    const ready = deriveWorkspaceEngineView({
      supervisorUnsupported: false,
      supervisorError: null,
      supervisorStatus: null,
      managed: null,
      managedError: null,
      enginePort: null,
      externalResult: null,
    });
    const open = { ...ready, canChat: true, blockReason: null };
    for (const [name, value, errored] of ROUTES) {
      const technical = applyProtectedRouteGate(
        open,
        value,
        errored ? { code: "x", message: "y" } : null,
      );
      const plain = plainRouteGate(value, errored);
      expect(plain !== null, name).toBe(!technical.canChat);
    }
  });
});
