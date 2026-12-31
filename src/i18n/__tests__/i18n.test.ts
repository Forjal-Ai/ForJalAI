/**
 * Idiomas (T3b, fase 4a): los dos diccionarios tienen la misma forma (además
 * de \`tsc\`, aquí en tiempo de ejecución), ningún texto está vacío ni es su
 * clave, el inglés no arrastra español, el idioma del sistema se detecta
 * bien y las cifras siguen el formato de cada idioma.
 */
import { describe, expect, it } from "vitest";
import codesGolden from "../../lib/__tests__/fixtures/ui_text_codes.golden.json";
import { en } from "../en";
import { es } from "../es";
import { detectLanguage, isLanguagePreference, localeOf } from "../language";
import { joinList } from "../format";
import { EN, ES } from "../index";
import { formatDuration, formatSpeed, formatTokenCount } from "../../features/workspace/details";
import { formatSize, rejectionMessage } from "../../features/workspace/attachments";
import { conversationMeta, groupConversations, whenLabel } from "../../features/workspace/layout";
import {
  CHAT_JARGON,
  CHAT_JARGON_EN,
  plainBlockReason,
  plainComposerLabel,
  plainErrorMessage,
  plainPhaseLabel,
  plainRouteGate,
  turnBadgeLabel,
} from "../../features/workspace/plainText";
import { deriveEngineNotice } from "../../features/workspace/composer";
import type { ComposerContextKind, WorkspaceEngineStatus } from "../../features/workspace/engine-state";
import type { AssistantMessageDto } from "../../lib/inferenceController";
import type { WorkspaceRouteStatus } from "../../lib/workspaceIntegration";

type Leaf = { path: string; kind: "string" | "function"; value: unknown };

/** Recorre un diccionario y devuelve sus hojas (textos y funciones). */
function leaves(node: unknown, path = ""): Leaf[] {
  if (typeof node === "string") return [{ path, kind: "string", value: node }];
  if (typeof node === "function") return [{ path, kind: "function", value: node }];
  if (Array.isArray(node)) return node.flatMap((item, index) => leaves(item, `${path}[${index}]`));
  if (node !== null && typeof node === "object") {
    return Object.entries(node).flatMap(([key, value]) => leaves(value, path === "" ? key : `${path}.${key}`));
  }
  throw new Error(`hoja inesperada en ${path}: ${String(node)}`);
}

/** Datos de prueba de la zona `backend` (T3b 4b-1): sus funciones reciben
 *  `(datos, formato)`; cualquier dato vale «X» y cualquier cifra, «7».
 *  4b-2: los datos que son listas llegan como listas; cuáles lo son lo dice
 *  el registro que publica Rust. */
const backendCodes = codesGolden as { code: string; params: Record<string, string> }[];
const backendArgs = (path: string): unknown[] => {
  const params = backendCodes.find(({ code }) => `backend.${code}` === path)?.params ?? {};
  return [
    new Proxy({}, { get: (_, name) => (params[String(name)] === "uiTextList" ? ["X"] : "X") }),
    new Proxy({}, { get: () => () => "7" }),
  ];
};

/** Llama a una función del diccionario con argumentos de prueba. */
function sample(fn: unknown, path = ""): string {
  const f = fn as (...args: unknown[]) => unknown;
  const args = path.startsWith("backend.")
    ? backendArgs(path).slice(0, f.length)
    : Array.from({ length: f.length }, (_, i) => (i === 0 ? "X" : "7"));
  const out = f(...args);
  expect(typeof out).toBe("string");
  return out as string;
}

describe("una lista dicha como se dice", () => {
  it("comas, y la «y» solo delante de la última", () => {
    const said = (...items: string[]) => joinList(items, " y ");
    expect(said()).toBe("");
    expect(said("modelos")).toBe("modelos");
    expect(said("motores", "modelos")).toBe("motores y modelos");
    expect(said("motores", "modelos", "conversaciones")).toBe("motores, modelos y conversaciones");
  });
});

describe("diccionarios", () => {
  const esLeaves = leaves(es);
  const enLeaves = leaves(en);

  it("misma forma: mismas claves, mismo tipo y funciones con los mismos parámetros", () => {
    expect(enLeaves.map((leaf) => leaf.path)).toEqual(esLeaves.map((leaf) => leaf.path));
    for (const [i, leaf] of esLeaves.entries()) {
      const other = enLeaves[i];
      expect(other.kind, leaf.path).toBe(leaf.kind);
      if (leaf.kind === "function") {
        expect((other.value as () => unknown).length, leaf.path).toBe(
          (leaf.value as () => unknown).length,
        );
      }
    }
  });

  it("ningún texto vacío ni igual a su clave", () => {
    // Excepción declarada (4a-2): etiquetas de registros indexados por el
    // código del backend, cuyo texto es la misma palabra que el código
    // («compatible», «stable», «met»…). Lista cerrada: cualquier otra clave
    // igual a su texto sigue fallando (texto de relleno sin escribir).
    const codeLabels = new Set([
      // 4b-3: nombre de la operación de control del supervisor («start»).
      "en backend.supervisor.work.start",
      "en backend.supervisor.work.stop",
      "en backend.supervisor.work.restart",
      "es catalog.packageStatus.compatible",
      "es catalog.packageStatus.incompatible",
      "es catalog.axisStatus.compatible",
      "es catalog.axisStatus.incompatible",
      "en installations.dependencyStatus.missing",
      "en catalog.channel.stable",
      "en catalog.requirementStatus.met",
      "en catalog.requirementStatus.unknown",
      "en catalog.packageStatus.compatible",
      "en catalog.packageStatus.incompatible",
      "en catalog.axisStatus.compatible",
      "en catalog.axisStatus.incompatible",
      // T6 (fase 3): para qué usa ForJalAI cada disco, indexado por el uso
      // que manda Rust («engines», «models», «conversations»).
      "en system.diskUse.engines",
      "en system.diskUse.models",
      "en system.diskUse.conversations",
      // 4b-1: valores de los criterios del recomendador («no» / «yes»).
      "es backend.recommender.value.no",
      "en backend.recommender.value.no",
      "en backend.recommender.value.yes",
    ]);
    const tagged = [
      ...esLeaves.map((leaf) => ["es", leaf] as const),
      ...enLeaves.map((leaf) => ["en", leaf] as const),
    ];
    for (const [language, leaf] of tagged) {
      const text = leaf.kind === "string" ? (leaf.value as string) : sample(leaf.value, leaf.path);
      const key = leaf.path.split(".").pop() ?? "";
      expect(text.trim(), leaf.path).not.toBe("");
      if (codeLabels.has(`${language} ${leaf.path}`)) expect(text, leaf.path).toBe(key);
      else expect(text, leaf.path).not.toBe(key);
    }
  });

  it("ningún texto promete lo que todavía no está", () => {
    for (const leaf of [...esLeaves, ...enLeaves]) {
      const text = leaf.kind === "string" ? (leaf.value as string) : sample(leaf.value, leaf.path);
      expect(text, leaf.path).not.toMatch(/próximamente|en construcción|coming soon|under construction/i);
    }
  });

  it("el inglés no arrastra textos en español", () => {
    // Excepción declarada: el nombre del idioma español se escribe en español.
    const allowed = new Set(["settings.languageEs"]);
    for (const leaf of enLeaves) {
      if (allowed.has(leaf.path)) continue;
      const text = leaf.kind === "string" ? (leaf.value as string) : sample(leaf.value, leaf.path);
      expect(text, leaf.path).not.toMatch(/[áéíóúñ¿¡«»]/i);
    }
  });

  it("cada texto inglés es distinto del español, salvo los que coinciden a propósito", () => {
    // Nombres propios y palabras iguales en los dos idiomas (lista cerrada:
    // un texto copiado sin traducir, aunque no lleve tildes, falla aquí).
    const same = new Set([
      // 4b-3/4b-4: textos que solo componen datos o unidades (sin palabras
      // que traducir): listas, «GiB (bytes)», «id: detalle»…
      "backend.dependency.item.literal",
      "backend.dependency.item.all",
      "backend.common.bytes.gib",
      "backend.common.bytes.mib",
      "backend.common.data.literal",
      "backend.install.blocker.list",
      "backend.install.error.extractDiagnosed",
      "backend.prepare.error.strataUpdate",
      "backend.task.output.detail",
      // Nombres propios de los aceleradores.
      "tuning.knobs.drafter.options.dflash2",
      "tuning.knobs.drafter.options.mtp",
      "backend.task.output.stream",
      "backend.recommender.source.requirement",
      "backend.recommender.source.requirements",
      "backend.compat.scope.platform",
      "backend.compat.machine.known",
      // Aplicaciones (T9, fase 2): nombres propios, «No», «Internet» y textos que solo
      // juntan datos.
      "apps.ready.internet.name",
      "apps.ready.context7.name",
      "apps.internet",
      "apps.tokens",
      "apps.seesOne",
      "apps.permission.no",
      "apps.steps.used",
      "backend.compat.gpu.named",
      "backend.compat.gpu.unnamed",
      "backend.compat.axis.requirement",
      "backend.strataServe.failure.finding",
      "backend.probe.gpu.reasons",
      "chat.effort.levels.normal.name",
      "nav.playground",
      // T6 (fase 3): «Error» se escribe igual, y líneas del informe que solo
      // juntan datos (tamaño, «ForJalAI 0.6.0», motor y versión, línea del
      // registro con su secuencia).
      "system.tone.error",
      // «RAM: 2,0 GiB» y «350 MB/s»: siglas, cifra y unidad.
      "profiles.split.onRam",
      "system.perSecond",
      "backend.report.data.size",
      "backend.report.app.version",
      "backend.report.engine.installed",
      "backend.report.logs.line",
      // T16: cuándo, la versión y lo que dijo el fallo.
      "backend.closing.detail.own",
      "backend.report.closing.plain",
      "backend.report.closing.detailed",
      // T5: nombres de los motores (nombres propios).
      "models.engine.basalt",
      "models.engine.strata",
      "models.engine.llama-cpp",
      "common.no",
      "engineView.error",
      "chat.untitled",
      "chat.tokensLabel",
      "chat.composerLabel",
      "settings.languageEs",
      "settings.languageEn",
      // 4a-2: palabras iguales en los dos idiomas, unidades y nombres técnicos.
      "start.engineStatus.compatible",
      "engines.ramTotal",
      "engines.vram",
      "engines.computeCapability",
      "engines.driver",
      "profiles.runConfig",
      "profiles.tokens",
      "catalog.digest",
      "catalog.colTag",
      "catalog.packageStatus.compatible",
      "catalog.packageStatus.incompatible",
      "catalog.axisStatus.compatible",
      "catalog.axisStatus.incompatible",
      // Con los datos de muestra coincide; sin máximo difiere («sin límite» /
      // «no limit», comprobado abajo).
      "catalog.range",
      // 4b-1: palabras iguales y textos que solo juntan datos (veredicto,
      // estimación, nombre de la licencia, escala documentada…).
      "backend.recommender.value.compatible",
      "backend.recommender.value.incompatible",
      "backend.recommender.value.no",
      "backend.recommender.value.tokens",
      "backend.recommender.value.basaltFit",
      "backend.recommender.value.strataFit",
      "backend.recommender.value.text",
      "backend.recommender.value.documentedOrder",
      // 4b-2: valores que solo juntan el dato y su unidad.
      "backend.guided.value.text",
      "backend.guided.value.tokens",
      "backend.guided.value.count",
      "backend.guided.value.mib",
      // T8 (fase 3): «No» es «No».
      "coding.changes.reject",
      "coding.powers.languages.python",
    ]);
    const differing: string[] = [];
    for (const [i, leaf] of esLeaves.entries()) {
      const mine = leaf.kind === "string" ? (leaf.value as string) : sample(leaf.value, leaf.path);
      const other = enLeaves[i];
      const theirs = other.kind === "string" ? (other.value as string) : sample(other.value, other.path);
      if (same.has(leaf.path)) expect(theirs, leaf.path).toBe(mine);
      else if (theirs === mine) differing.push(leaf.path);
    }
    expect(differing).toEqual([]);
  });

  it("los textos con datos los incluyen en los dos idiomas", () => {
    expect(es.chat.deleteFailed("Mi chat", "sin red")).toBe("No se pudo eliminar «Mi chat»: sin red");
    expect(en.chat.deleteFailed("My chat", "offline")).toBe("Could not delete “My chat”: offline");
    expect(en.engineView.modelChoiceBlock(3)).toContain("3 models");
    expect(es.catalog.range("0.5.0", null)).toBe("[0.5.0 — sin límite]");
    expect(en.catalog.range("0.5.0", null)).toBe("[0.5.0 — no limit]");
  });
});

describe("idioma del sistema", () => {
  it("cualquier variante del español da español; lo demás, inglés", () => {
    for (const tag of ["es", "es-ES", "es-419", "ES-mx", "es_AR"]) {
      expect(detectLanguage([tag]), tag).toBe("es");
    }
    for (const tag of ["en-US", "en", "fr-FR", "pt-BR", "eu", "esperanto"]) {
      expect(detectLanguage([tag]), tag).toBe("en");
    }
  });

  it("manda el primero de la lista; lista vacía, inglés", () => {
    expect(detectLanguage(["en-GB", "es-ES"])).toBe("en");
    expect(detectLanguage(["es-ES", "en-GB"])).toBe("es");
    expect(detectLanguage([])).toBe("en");
    expect(detectLanguage(["", "es"])).toBe("es");
  });

  it("preferencia válida y etiqueta de \`Intl\`", () => {
    expect(isLanguagePreference("system")).toBe(true);
    expect(isLanguagePreference("en")).toBe(true);
    expect(isLanguagePreference("fr")).toBe(false);
    expect(isLanguagePreference(undefined)).toBe(false);
    expect(localeOf("es")).toBe("es-ES");
    expect(localeOf("en")).toBe("en-US");
  });
});

describe("formatos por idioma", () => {
  it("velocidad, duración, tokens y tamaños", () => {
    expect(formatSpeed(52.5, "es")).toBe("52,5 tok/s");
    expect(formatSpeed(52.5, "en")).toBe("52.5 tok/s");
    expect(formatSpeed(40, "en")).toBe("40.0 tok/s");
    expect(formatDuration(1250, "es")).toBe("1,3 s");
    expect(formatDuration(1250, "en")).toBe("1.3 s");
    expect(formatDuration(800, "en")).toBe("800 ms");
    expect(formatTokenCount(12345, "es")).toBe("12.345 tokens");
    expect(formatTokenCount(12345, "en")).toBe("12,345 tokens");
    expect(formatSize(1536, "es")).toBe("1,5 KB");
    expect(formatSize(1536, "en")).toBe("1.5 KB");
    // Sin idioma, español (el de siempre).
    expect(formatSpeed(52.5)).toBe("52,5 tok/s");
    expect(formatSize(1536)).toBe("1,5 KB");
  });

  it("barra de conversaciones: grupos, «cuándo» y línea de la fila en inglés", () => {
    const now = new Date(2026, 11, 14, 15, 30).getTime();
    const yesterday = new Date(2026, 11, 13, 9, 0).getTime();
    const older = new Date(2026, 10, 2, 9, 0).getTime();
    expect(groupConversations([{ updatedAtMs: yesterday }], now, EN)[0].label).toBe("Yesterday");
    expect(groupConversations([{ updatedAtMs: older }], now, EN)[0].label).toBe("Older");
    expect(groupConversations([{ updatedAtMs: older }], now, ES)[0].label).toBe("Anteriores");
    expect(whenLabel(yesterday, now, EN)).toBe("yesterday");
    expect(whenLabel(older, now, EN)).toBe("Nov 2");
    expect(whenLabel(older, now, ES)).toBe("2 nov");
    expect(whenLabel(new Date(2026, 11, 14, 14, 5).getTime(), now, EN)).toBe("02:05 PM");
    expect(conversationMeta({ messages: [], updatedAtMs: yesterday }, now, EN)).toBe("yesterday");
  });
});

const STATUSES: WorkspaceEngineStatus[] = [
  "unsupported", "unknown", "error", "noEngine", "externalOnly", "starting",
  "stopping", "verifying", "unreachable", "serviceReady", "modelChoice", "modelReady",
];
const KINDS: ComposerContextKind[] = [
  "initError", "storageUnavailable", "cancellationRequested", "generationActive",
  "conversationsRecovering", "engineStarting", "modelLoading", "engineStopped", "modelReady", "checking",
];
const PHASES: AssistantMessageDto["phase"][] = [
  "submitting", "streaming", "cancelling", "completed", "cancelled", "failed", "disconnected",
];

describe("Sencillo en inglés, sin jerga", () => {
  it("la lista de jerga en inglés reconoce la jerga y no las palabras llanas", () => {
    for (const word of ["tokens", "inference", "prompt", "endpoint", "backend", "runtime", "quantization", "profile", "generation", "port 8080", "IPC", "chunks", "streaming", "SQLite", "protected route", "authority", "worker"]) {
      expect(CHAT_JARGON_EN.test(word), word).toBe(true);
    }
    for (const word of ["Writing…", "Answering…", "Stopped", "Done", "Model available", "Your engine"]) {
      expect(CHAT_JARGON_EN.test(word), word).toBe(false);
    }
  });

  it("cabecera, bloqueo, composer, fases, errores, puerta y adjuntos", () => {
    const texts: string[] = [turnBadgeLabel(false, EN)];
    for (const status of STATUSES) {
      texts.push(plainBlockReason(status, false, EN) ?? "");
      texts.push(deriveEngineNotice(status, false, EN)?.text ?? "");
    }
    for (const kind of KINDS) texts.push(plainComposerLabel(kind, EN));
    for (const phase of PHASES) texts.push(plainPhaseLabel(phase, EN));
    for (const code of ["engineStopped", "generationChanged", "engineDisconnected", "ipcRejected", "conversationNotFound", "contextFull", "engineRejected", "httpStatus"]) {
      texts.push(plainErrorMessage(code, "jargon: supervisor IPC", EN));
    }
    const routes: [WorkspaceRouteStatus | null, boolean][] = [
      [null, true],
      [null, false],
      [{ document: "invalidated", storageAvailable: true } as unknown as WorkspaceRouteStatus, false],
      [{ document: "active", storageAvailable: false } as unknown as WorkspaceRouteStatus, false],
    ];
    for (const [route, errored] of routes) {
      const gate = plainRouteGate(route, errored, EN);
      if (gate !== null) texts.push(gate.label, gate.text);
    }
    for (const kind of ["unsupportedKind", "binary", "empty", "tooLargeFile", "overBudget", "unreadable"] as const) {
      texts.push(rejectionMessage({ kind, name: "x.txt" }, 6144, EN));
    }
    for (const text of texts) {
      expect(CHAT_JARGON_EN.exec(text), text).toBeNull();
      // Y en inglés de verdad: sin restos de español.
      expect(text, text).not.toMatch(/[áéíóúñ¿¡«»]/i);
    }
    // El español sigue sin jerga con las mismas funciones (regresión).
    expect(plainBlockReason("starting", false, ES)).not.toMatch(CHAT_JARGON);
  });
});
