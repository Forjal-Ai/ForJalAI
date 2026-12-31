/**
 * Lo que se dice del motor y de la tarjeta, en frases, a partir de lecturas reales (T6). Lo
 * usan «Ahora» y «Diagnóstico».
 */
import type { I18n } from "../../i18n";
import { engineWithVersion } from "../../lib/engineDisplay";
import { guidedEngineLabel } from "../../lib/strataGuided";
import { formatUptime } from "../../lib/supervisor";
import type { SystemFactsDto } from "../../lib/systemFacts";
import type { RunningEngine } from "../engine-studio/useRunningEngine";

type Tone = "ok" | "info" | "warning" | "error";

export interface Finding {
  tone: Tone;
  text: string;
}

/** «Qwen (Basalt 0.7.2)», con lo que se sepa. */
function engineName(running: RunningEngine, i18n: I18n): string {
  const engine =
    running.engine === null
      ? null
      : engineWithVersion(guidedEngineLabel(running.engine), running.engineVersion);
  if (running.modelLabel === null) return engine ?? i18n.t.system.someEngine;
  return engine === null ? running.modelLabel : `${running.modelLabel} (${engine})`;
}

/** Estado del motor en una frase. `upMs`: tiempo en marcha en este momento;
 *  `lastError`: el último fallo que guarda el supervisor, ya redactado. */
export function engineFinding(
  running: RunningEngine,
  upMs: number | null,
  lastError: string | null,
  i18n: I18n,
): Finding {
  const t = i18n.t.system;
  if (running.testing) return { tone: "info", text: t.speedTesting };
  if (running.state === "error" || running.failure !== null) {
    const why = running.failure?.message ?? lastError;
    return { tone: "error", text: why === null ? t.engineFailed : t.engineFailedWith(why) };
  }
  if (!running.active) return { tone: "info", text: t.engineStopped };
  const name = engineName(running, i18n);
  if (running.plainState === "ready") {
    return { tone: "ok", text: upMs === null ? t.engineReady(name) : t.engineReadySince(name, formatUptime(upMs) ?? "") };
  }
  if (running.plainState === "stopping") return { tone: "info", text: t.engineStopping(name) };
  if (running.plainState === "checking" || running.plainState === null) {
    return { tone: "info", text: t.engineChecking(name) };
  }
  return { tone: "info", text: t.engineStarting(name) };
}

/** Si el controlador de la tarjeta responde. */
export function driverFinding(facts: SystemFactsDto, i18n: I18n): Finding {
  const t = i18n.t.system;
  // De las que no son NVIDIA, la memoria la dice su controlador.
  const answers = facts.gpus.some((gpu) =>
    gpu.vendor === "nvidia"
      ? gpu.driverVersion !== null
      : gpu.memoryKind === "vram" && gpu.memoryTotalBytes !== null,
  );
  if (answers) {
    return { tone: "ok", text: t.driverWorks };
  }
  return facts.nvidiaDetectionConclusive
    ? { tone: "info", text: t.noCard }
    : { tone: "warning", text: t.driverSilent };
}
