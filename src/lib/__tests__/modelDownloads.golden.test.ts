/** Estado global de descargas (T5, fase 4): el JSON real de Rust. */
import { describe, expect, it } from "vitest";
import golden from "./fixtures/model_downloads.golden.json";
import pendingGolden from "./fixtures/model_downloads_pending.golden.json";
import catalog from "./fixtures/model_catalog.golden.json";
import { EN, ES } from "../../i18n";
import { basaltStage, stepTitle, strataProgressLine, strataStage } from "../installAndStart";
import { isCandidate, type CandidateDto } from "../recommender";
import type { StrataDownloadPhaseDto } from "../strataModels";
import { uiText } from "../uiText";
import {
  activeDownloadLine,
  activeDownloadPercent,
  activeDownloadStage,
  isModelDownloads,
  isPendingDownloads,
  type ModelDownloadsDto,
} from "../modelDownloads";

const samples = golden as unknown as ModelDownloadsDto[];

describe("model_downloads_pending (T6)", () => {
  it("acepta cada muestra real y rechaza formas rotas", () => {
    const [full] = pendingGolden;
    for (const sample of pendingGolden) expect(isPendingDownloads(sample)).toBe(true);
    expect(full!.partials.length).toBeGreaterThan(0);
    for (const change of [
      { partials: [{ ...full!.partials[0]!, doneBytes: -1 }] },
      { partials: [{ ...full!.partials[0]!, resumable: "sí" }] },
      { partials: [{ ...full!.partials[0]!, target: null }] },
      { strataPartialBytes: undefined },
      { space: [{ ...full!.space[0]!, place: "otro" }] },
      { space: [{ ...full!.space[0]!, freeBytes: undefined }] },
    ]) {
      expect(isPendingDownloads({ ...full!, ...change }), JSON.stringify(change)).toBe(false);
    }
  });
});

describe("model_downloads_status", () => {
  it("acepta cada muestra real y rechaza formas rotas", () => {
    for (const sample of samples) expect(isModelDownloads(sample)).toBe(true);
    const broken = structuredClone(samples[2]!) as unknown as Record<string, any>;
    broken.active.target.variantId = 7;
    expect(isModelDownloads(broken)).toBe(false);
    const outcome = structuredClone(samples[3]!) as unknown as Record<string, any>;
    outcome.last.outcome = "otro";
    expect(isModelDownloads(outcome)).toBe(false);
    expect(isModelDownloads({ active: null, last: null })).toBe(false);
  });

  it("el porcentaje sale de los bytes del motor; sin cifras no se inventa", () => {
    const [, fresh, strata, , basalt] = samples;
    expect(activeDownloadPercent(fresh!.active!)).toBeNull();
    expect(activeDownloadPercent(strata!.active!)).toBe(16);
    expect(activeDownloadPercent(basalt!.active!)).toBe(25);
    const over = structuredClone(strata!.active!);
    over.strata!.doneBytes = over.strata!.totalBytes * 2;
    expect(activeDownloadPercent(over)).toBe(100);
    expect(activeDownloadLine(fresh!.active!, ES)).toBe("Empezando la descarga…");
    expect(activeDownloadLine(basalt!.active!, EN)).toMatch(/^Downloading/);
  });

  it("los pasos del instalador que no descargan se dicen como lo que son, sin cifras", () => {
    const installing = structuredClone(samples[7]!.active!);
    const configuring = structuredClone(samples[8]!.active!);
    expect(activeDownloadStage(samples[2]!.active!)).toBe("downloading");
    expect(activeDownloadStage(installing)).toBe("installing");
    expect(activeDownloadStage(configuring)).toBe("configuring");
    expect(activeDownloadPercent(configuring)).toBeNull();
    // Las muestras de Rust llevan 74 MB/s medidos: se dicen. Quieto, solo el paso.
    expect(activeDownloadLine(installing, ES)).toBe(
      "Instalando lo que el modelo necesita… · escribiendo en el disco a 74,0 MB/s",
    );
    for (const active of [installing, configuring]) active.strata!.writeSpeedBytesPerSec = 0;
    expect(activeDownloadLine(installing, ES)).toBe("Instalando lo que el modelo necesita…");
    expect(activeDownloadLine(configuring, ES)).toBe("Guardando la configuración…");
    expect(activeDownloadLine(configuring, EN)).toBe("Saving the configuration…");
  });

  it("sin cifras, la velocidad medida del disco dice que no se ha parado", () => {
    const of = (phase: StrataDownloadPhaseDto, writeSpeedBytesPerSec: number, totalBytes = 0) =>
      strataProgressLine(
        { ...samples[8]!.active!.strata!, phase, writeSpeedBytesPerSec, totalBytes },
        ES,
      );
    expect(of("preparing", 380_000_000)).toBe("Preparando… · escribiendo en el disco a 380 MB/s");
    expect(of("installing", 12_300_000)).toMatch(/… · escribiendo en el disco a 12,3 MB\/s$/);
    // Un registro pequeño no es actividad que contar.
    expect(of("preparing", 999_999)).toBe("Preparando…");
    // Con bytes propios, o bajando algo, no se mezcla otra cifra.
    expect(of("preparing", 380_000_000, 10)).not.toMatch(/disco/);
    expect(of("draft", 380_000_000)).toBe("Bajando el acelerador…");
  });

  it("cada fase de cada motor tiene su tramo", () => {
    const strata = samples[2]!.active!.strata!;
    const of = (phase: StrataDownloadPhaseDto) => strataStage({ ...strata, phase });
    expect([of("downloading"), of("draft"), strataStage(null)]).toEqual(Array(3).fill("downloading"));
    expect([of("installing"), of("verifying")]).toEqual(Array(2).fill("installing"));
    expect([of("preparing"), of("configuring")]).toEqual(Array(2).fill("configuring"));
    const basalt = samples[4]!.active!.basalt!;
    expect(basaltStage(null)).toBe("downloading");
    expect(basaltStage({ ...basalt, phase: "verifyingPartial" })).toBe("downloading");
    expect(basaltStage({ ...basalt, phase: "finalStretch" })).toBe("installing");
  });
});

describe("tamaño de la descarga", () => {
  const all = catalog.rows.map((row) => row.candidate as unknown as CandidateDto);
  const of = (id: string) => all.find((c) => c.variantId === id)!;

  it("se desglosa: la cifra del modelo es la de su progreso", () => {
    const gsq = { ...of("strata:inkling-2-mini/GSQ-RCO-IQ3_S"), present: false };
    expect(stepTitle("model", gsq, ES)).toBe(
      "Descargar Inkling 2 Mini (modelo 11,4 GB + archivos adicionales 1,2 GB)",
    );
    expect(stepTitle("model", gsq, EN)).toBe(
      "Download Inkling 2 Mini (model 11.4 GB + additional files 1.2 GB)",
    );
    // Bytes reales de ese archivo (instalación del 2026-12-18).
    const progress = {
      ...samples[2]!.active!.strata!,
      label: "Inkling-2-Mini-GSQ-RCO-IQ3_S.gguf",
      doneBytes: 11_200_000_000,
      totalBytes: 11_425_259_648,
    };
    expect(strataProgressLine(progress, ES)).toBe("Descargando el modelo: 11,2 de 11,4 GB");
  });

  it("el acelerador de Gyro cuenta, y se avisa de la copia en equipos con poca memoria", () => {
    const gyro = { ...of("strata:gyro/Gyro-S"), present: false };
    expect(stepTitle("model", gyro, ES)).toMatch(/modelo 58,5 GB \+ archivos adicionales 1,2 GB/);
    const caution = { code: "recommender.caution.lowRamCopy", params: { gb: 25.8 } };
    expect(uiText(caution, ES)).toMatch(/copia de 25,8 GB en el disco/);
    expect(uiText(caution, EN)).toMatch(/25\.8 GB copy to the disk/);
  });

  it("sin archivos adicionales, una sola cifra", () => {
    const plain = all.filter((c) => c.extraDownloadBytes === null);
    expect(plain.length).toBeGreaterThan(0);
    for (const c of plain) {
      expect(stepTitle("model", { ...c, present: false }, ES)).toMatch(/ \([\d,]+ GB\)$/);
    }
    expect(isCandidate({ ...of("strata:inkling-2-mini/SQ-10"), extraDownloadBytes: "1" })).toBe(false);
  });

  it("un modelo en varios archivos dice qué parte mide el progreso", () => {
    const base = { ...samples[2]!.active!.strata!, doneBytes: 2e9, totalBytes: 28e9 };
    const shard = { ...base, label: "Qwen3.8-Flash-Next-Q2_0-00002-of-00003.gguf" };
    expect(strataProgressLine(shard, ES)).toBe("Descargando el modelo (parte 2 de 3): 2,0 de 28,0 GB");
    expect(strataProgressLine({ ...base, label: "modelo.gguf (part 1 of 4)" }, EN)).toBe(
      "Downloading the model (part 1 of 4): 2.0 of 28.0 GB",
    );
  });
});
