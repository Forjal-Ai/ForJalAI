/**
 * Textos del backend como códigos (T3b, fase 4b; D6 A): el registro que
 * publica Rust (golden `ui_text_codes`) y los diccionarios es/en van a la
 * par, cada texto usa todos sus datos y las cifras siguen el idioma.
 */
import { describe, expect, it } from "vitest";
import codesGolden from "./fixtures/ui_text_codes.golden.json";
import reportGolden from "./fixtures/model_recommend_report.golden.json";
import modelsScanGolden from "./fixtures/guided_models_scan.golden.json";
import suggestionGolden from "./fixtures/guided_setup_suggest.golden.json";
import suggestionUnrecognizedGolden from "./fixtures/guided_setup_suggest_unrecognized.golden.json";
import catalogGolden from "./fixtures/strata_model_catalog.golden.json";
// Regresión T3b (app real): salida real con tarjetas excluidas, escaneo de
// Strata con aviso y recomendaciones con todos los campos.
import suggestionExcludedGolden from "./fixtures/guided_setup_suggest_excluded_gpus.golden.json";
import strataScanRealGolden from "./fixtures/strata_models_scan_real.golden.json";
import reportVariedGolden from "./fixtures/model_recommend_report_varied.golden.json";
import manifestTexts from "./fixtures/manifest_texts.golden.json";
import { EN, ES, type I18n } from "../../i18n";
import type { BackendFormat } from "../../i18n/zones/backend.es";
import { isUiText, isUiTextArray, uiText, type UiTextDto } from "../uiText";
import { differenceText } from "../recommender";
import { citations } from "../../i18n/__tests__/englishKit";

// «uiText» (T3b 4b-1, revisión): el dato es otro texto con código; `uiText`
// lo redacta antes, así que la entrada del diccionario recibe una cadena.
// «uiTextList» (4b-2): una lista de ellos, que llega como `string[]`.
type Kind = "int" | "number" | "text" | "uiText" | "uiTextList";
const isNumeric = (kind: Kind) => kind === "int" || kind === "number";
const codes = codesGolden as { code: string; params: Record<string, Kind> }[];

type Entry = string | ((params: Record<string, unknown>, format: BackendFormat) => string);
const dictionaries: [string, Readonly<Record<string, Entry>>][] = [
  ["es", ES.t.backend as unknown as Readonly<Record<string, Entry>>],
  ["en", EN.t.backend as unknown as Readonly<Record<string, Entry>>],
];

/** Formato de prueba: marca cada cifra para encontrarla en el texto. */
const marking: BackendFormat = {
  int: (value) => `⟨${value}⟩`,
  dec1: (value) => `⟨${value}⟩`,
  num: (value) => `⟨${value}⟩`,
  count: (value) => `⟨${value}⟩`,
  raw: (value) => `⟨${value}⟩`,
  gib: (value) => `⟨${value}⟩`,
  gib1: (value) => `⟨${value}⟩`,
  bytes: (value) => `⟨${value}⟩`,
  gb: (value) => `⟨${value}⟩`,
  fixed1: (value) => `⟨${value}⟩`,
  fixed0: (value) => `⟨${value}⟩`,
  time: (value) => `⟨${value}⟩`,
  dateTime: (value) => `⟨${value}⟩`,
};

/** Recorre un JSON y devuelve los objetos con forma de texto del backend,
 *  también los que van como dato de otro texto. */
function textsIn(value: unknown): unknown[] {
  if (Array.isArray(value)) return value.flatMap(textsIn);
  if (value !== null && typeof value === "object") {
    const record = value as Record<string, unknown>;
    if (Object.keys(record).length === 2 && typeof record.code === "string" && "params" in record) {
      return [record, ...textsIn(record.params)];
    }
    return Object.values(record).flatMap(textsIn);
  }
  return [];
}

describe("registro de códigos de Rust ↔ diccionarios", () => {
  it("el registro no está vacío y no repite códigos", () => {
    expect(codes.length).toBeGreaterThan(50);
    expect(new Set(codes.map((c) => c.code)).size).toBe(codes.length);
  });

  it("cada código tiene texto en los dos idiomas y el diccionario no tiene códigos de más", () => {
    const registered = codes.map((c) => c.code).sort();
    for (const [language, dictionary] of dictionaries) {
      expect(Object.keys(dictionary).sort(), language).toEqual(registered);
    }
  });

  it("sin datos es un texto; con datos, una función que usa cada dato", () => {
    for (const { code, params } of codes) {
      const names = Object.keys(params);
      for (const [language, dictionary] of dictionaries) {
        const entry = dictionary[code];
        const where = `${language} ${code}`;
        if (names.length === 0) {
          expect(typeof entry, where).toBe("string");
          continue;
        }
        expect(typeof entry, where).toBe("function");
        const sample: Record<string, unknown> = {};
        names.forEach((name, index) => {
          sample[name] = isNumeric(params[name]!)
            ? 7001 + index
            : params[name] === "uiTextList"
              ? [`⟦${name}⟧`, `⟦${name}·2⟧`]
              : `⟦${name}⟧`;
        });
        const text = (entry as Exclude<Entry, string>)(sample, marking);
        names.forEach((name, index) => {
          const mark = isNumeric(params[name]!) ? `⟨${7001 + index}⟩` : `⟦${name}⟧`;
          expect(text, `${where}: falta «${name}»`).toContain(mark);
          if (params[name] === "uiTextList") {
            expect(text, `${where}: falta el 2.º de «${name}»`).toContain(`⟦${name}·2⟧`);
          }
        });
        expect(text, where).not.toMatch(/undefined|NaN|\[object/);
      }
    }
  });

  it.each([
    ["model_recommend_report", reportGolden],
    ["guided_setup_suggest", suggestionGolden],
    ["guided_setup_suggest_unrecognized", suggestionUnrecognizedGolden],
    ["strata_model_catalog", catalogGolden],
    ["guided_setup_suggest_excluded_gpus", suggestionExcludedGolden],
    ["model_recommend_report_varied", reportVariedGolden],
    ["strata_models_scan_real", strataScanRealGolden],
  ])("todo texto de %s es válido y está registrado con sus datos", (name, golden) => {
    const texts = textsIn(golden);
    // El escaneo solo trae un aviso; los demás, decenas de textos.
    expect(texts.length).toBeGreaterThan(name === "strata_models_scan_real" ? 0 : 20);
    for (const text of texts) {
      expect(isUiText(text), JSON.stringify(text)).toBe(true);
      const { code, params } = text as UiTextDto;
      const registered = codes.find((c) => c.code === code);
      expect(registered, code).toBeDefined();
      expect(Object.keys(params).sort(), code).toEqual(Object.keys(registered!.params).sort());
      for (const [name, kind] of Object.entries(registered!.params)) {
        const param = params[name];
        if (kind === "uiText") expect(isUiText(param), `${code}.${name}`).toBe(true);
        else if (kind === "uiTextList") expect(isUiTextArray(param), `${code}.${name}`).toBe(true);
        else expect(typeof param, `${code}.${name}`).toBe(kind === "text" ? "string" : "number");
      }
    }
  });
});

describe("uiText", () => {
  const download: UiTextDto = { code: "recommender.reason.downloadSize", params: { gb: 34.4 } };

  it("redacta en el idioma dado con las cifras del idioma", () => {
    expect(uiText(download, ES)).toBe("Hay que descargar unos 34,4 GB.");
    expect(uiText(download, EN)).toBe("About 34.4 GB has to be downloaded.");
    // Un decimal fijo en gigabytes (como hacía Rust: «5,0»).
    expect(uiText({ ...download, params: { gb: 5 } }, ES)).toBe("Hay que descargar unos 5,0 GB.");
    expect(uiText(download)).toBe(uiText(download, ES));
  });

  it("plural y cifras de velocidad", () => {
    const one = { code: "recommender.value.usageHere", params: { answers: 1 } };
    expect(uiText(one, ES)).toBe("1 respuesta completa guardada");
    expect(uiText({ ...one, params: { answers: 4 } }, EN)).toBe("4 complete answers saved");
    const slow = {
      code: "recommender.value.measuredNotCounted",
      params: { tokensPerSecond: 82.8, answers: 1, minAnswers: 3 },
    };
    expect(uiText(slow, ES)).toBe("82,8 tok/s (1 respuesta; no cuenta: hacen falta 3)");
    expect(uiText(slow, EN)).toBe("82.8 tok/s (1 answer; does not count: 3 needed)");
  });

  it("un dato que es otro texto se redacta en el mismo idioma (prueba y equipo de la cifra publicada)", () => {
    const value: UiTextDto = {
      code: "recommender.value.publishedApplies",
      params: {
        tokensPerSecond: 445,
        test: { code: "recommender.publishedTest.conversationDflash2Default", params: {} },
        hardware: { code: "recommender.publishedHardware.rtx5090At400W", params: {} },
      },
    };
    expect(uiText(value, ES)).toBe(
      "445 tok/s (conversación, DFlash 2 (el valor por defecto en una tarjeta); una RTX 5090 a 400 W (Blackwell, capacidad de cómputo 12.0), todo el modelo en la tarjeta). No es una cifra para este equipo: solo ordena entre modelos.",
    );
    expect(uiText(value, EN)).toBe(
      "445 tok/s (conversation, DFlash 2 (the default on one card); an RTX 5090 at 400 W (Blackwell, compute capability 12.0), the whole model on the card). Not a figure for this computer: it only orders between models.",
    );
    expect(uiText(value, EN)).not.toMatch(/conversación|tarjeta|cómputo|\[object/);
  });

  // 4b-2: formatos de los asistentes (los que tenía Rust).
  const value = (code: string, params: UiTextDto["params"]) => ({ code, params });
  const both = (text: UiTextDto) => [uiText(text, ES), uiText(text, EN)];
  const GIB = 1024 ** 3;

  it("miles siempre en tokens y celdas; los MiB, tal cual", () => {
    expect(both(value("guided.value.tokens", { tokens: 8192 }))).toEqual(["8.192 tokens", "8,192 tokens"]);
    expect(both(value("guided.value.mib", { mib: 2048 }))).toEqual(["2048 MiB", "2048 MiB"]);
  });

  it("GiB: un decimal por debajo de 10 y ninguno desde ahí; los empates, a par como en Rust", () => {
    const tooBig = (gib: number) => both(value("guided.verdict.tooBig", { bytes: gib * GIB }));
    expect(tooBig(9.5)[0]).toContain("unos 9,5 GB");
    expect(tooBig(9.5)[1]).toContain("about 9.5 GB");
    expect(tooBig(1.25)[0]).toContain("unos 1,2 GB");
    expect(tooBig(10.5)[0]).toContain("unos 10 GB");
    expect(tooBig(1536)[0]).toContain("unos 1536 GB");
  });

  it("modelo de familia no reconocida: las cifras llevan «GB» en los dos idiomas", () => {
    const es = (code: string, params: UiTextDto["params"]) => uiText(value(code, params), ES);
    const bytes = 20 * GIB;
    expect(es("guided.fit.ram", { bytes })).toBe("El modelo ocupa unos 20 GB y cabe en la memoria del equipo.");
    expect(es("guided.fit.cards", { bytes })).toBe("El modelo ocupa unos 20 GB y cabe en tus tarjetas gráficas.");
    expect(es("guided.fit.cardsRam", { bytes })).toMatch(/^El modelo ocupa unos 20 GB y no cabe entero en las tarjetas/);
    expect(es("guided.fit.tooBig", { bytes, freeBytes: 8 * GIB })).toMatch(
      /^El modelo ocupa unos 20 GB y es más grande que la memoria libre del equipo \(unos 8,0 GB\)/,
    );
    expect(es("guided.estimate.byFile", { weightsBytes: bytes, vramReserveMib: 700, ramReserveMib: 2048 })).toContain(
      "del modelo (20 GB), y se comparan",
    );
  });

  it("toda cifra en GiB lleva su unidad, en los dos idiomas", () => {
    const format: BackendFormat = { ...marking, gib: () => "⟨GiB⟩", gib1: () => "⟨GiB⟩" };
    let figures = 0;
    for (const { code, params } of codes) {
      const sample = Object.fromEntries(
        Object.entries(params).map(([name, kind]) => [name, isNumeric(kind) ? 7 : kind === "uiTextList" ? ["x"] : "x"]),
      );
      for (const [language, dictionary] of dictionaries) {
        const entry = dictionary[code];
        if (typeof entry !== "function") continue;
        const text = entry(sample, format);
        figures += text.split("⟨GiB⟩").length - 1;
        expect(text, `${language} ${code}`).not.toMatch(/⟨GiB⟩(?! GB)/);
      }
    }
    expect(figures).toBeGreaterThan(50);
  });

  it("bytes por posición con dos decimales solo si hay fracción; GB de Strata con uno", () => {
    expect(both(value("guided.estimate.draft", { bytes: 2109.4375 }))).toEqual([
      "2.109,44 bytes del KV del borrador documentado por la guía",
      "2,109.44 bytes for the drafter's KV documented by the guide",
    ]);
    expect(uiText(value("guided.estimate.draft", { bytes: 1200 }), ES)).toMatch(/^1\.200 bytes/);
    const need = (gpuGb: number) => both(value("strata.requirement.gpu", { gpuGb }));
    expect(need(71.60000000000001)).toEqual(["71,6 GB de GPU", "71.6 GB of GPU"]);
    expect(need(34)).toEqual(["34 GB de GPU", "34 GB of GPU"]);
  });

  it("«Encaje en memoria» de un modelo de Strata: encaje y espacio, en los dos idiomas", () => {
    const fit = value("recommender.value.strataFit", {
      fit: value("strata.fit.ramLacks", { neededGb: 136, ramGb: 64.4 }),
      space: value("strata.space.fits", { totalGb: 188, freeGb: 500 }),
    });
    expect(both(fit)).toEqual([
      "Requiere 136 GB de RAM (cifra documentada); este equipo tiene 64,4 GB: no cabe en el encaje normal documentado. · Descarga documentada: ~188 GB; el destino tiene ~500 GB libres.",
      "Needs 136 GB of RAM (documented figure); this computer has 64.4 GB: it does not fit in the normal documented fit. · Documented download: ~188 GB; the destination has ~500 GB free.",
    ]);
  });

  it("una lista de textos se redacta en el mismo idioma y la une el diccionario", () => {
    const ram = value("guided.level.ram", {
      parts: [value("guided.level.ramExperts", {}), value("guided.level.ramCache", { bytes: 2 * GIB })],
      poolMib: 4096,
      ramReserveMib: 2048,
    });
    expect(uiText(ram, ES)).toBe(
      "Expertos que no caben en las tarjetas (esta familia los mantiene en RAM, documentado), la parte de la caché de conversación fijada en RAM (kv-resident: unos 2,0 GB), más 4096 MiB de checkpoint-pool y 2048 MiB de reserva para el resto del sistema. Nunca se propone usar más del disponible menos la reserva.",
    );
    expect(uiText(ram, EN)).toMatch(
      /^Experts that do not fit in the cards .*, the part of the conversation cache pinned in RAM \(kv-resident: about 2\.0 GB\), plus 4096 MiB/,
    );
  });

  it.each([
    ["guided_setup_suggest", suggestionGolden],
    ["guided_setup_suggest_unrecognized", suggestionUnrecognizedGolden],
    ["guided_models_scan", modelsScanGolden],
    ["strata_model_catalog", catalogGolden],
    ["model_recommend_report", reportGolden],
    ["guided_setup_suggest_excluded_gpus", suggestionExcludedGolden],
    ["model_recommend_report_varied", reportVariedGolden],
    ["strata_models_scan_real", strataScanRealGolden],
  ])("%s en inglés: ni español ni códigos sin redactar", (_, golden) => {
    const texts = (textsIn(golden) as UiTextDto[]).map((text) => uiText(text, EN));
    expect(texts.length).toBeGreaterThan(0);
    // Las citas de las fuentes siguen en español (decisión de la 4b-2).
    const cited = citations(golden).sort((a, b) => b.length - a.length);
    for (const text of texts) {
      // Las rutas y los nombres ficticios de las pruebas son datos.
      const own = cited
        .reduce((rest, cite) => rest.split(cite).join(" "), text)
        .replace(/«?[A-Z]:\\[^”)]*/g, "");
      expect(own).not.toMatch(/[áéíóúñ¿¡«»]|undefined|NaN|\[object|\b(guided|strata|scope|recommender)\.\w+\.\w/i);
    }
  });

  it("un código desconocido se muestra tal cual, nunca vacío ni roto", () => {
    expect(uiText({ code: "recommender.nuevo.codigo", params: {} }, EN)).toBe("recommender.nuevo.codigo");
    expect(uiText({ code: "constructor", params: {} }, ES)).toBe("constructor");
  });

  it("la guarda exige código y datos de tipo número o texto", () => {
    expect(isUiText(download)).toBe(true);
    expect(isUiText({ code: "a.b.c", params: {} })).toBe(true);
    expect(isUiText("Hay que descargar unos 34,4 GB.")).toBe(false);
    expect(isUiText({ code: "", params: {} })).toBe(false);
    expect(isUiText({ code: "a.b.c" })).toBe(false);
    expect(isUiText({ code: "a.b.c", params: { gb: null } })).toBe(false);
    expect(isUiText({ code: "a.b.c", params: { gb: Number.NaN } })).toBe(false);
    expect(isUiText({ code: "a.b.c", params: [] })).toBe(false);
    // Un dato puede ser otro texto con código válido; uno roto no pasa.
    expect(isUiText({ code: "a.b.c", params: { test: { code: "d.e.f", params: {} } } })).toBe(true);
    expect(isUiText({ code: "a.b.c", params: { test: { code: "", params: {} } } })).toBe(false);
    // 4b-2: o una lista de ellos (sin frases sueltas dentro).
    expect(isUiText({ code: "a.b.c", params: { parts: [] } })).toBe(true);
    expect(isUiText({ code: "a.b.c", params: { parts: [{ code: "d.e.f", params: {} }] } })).toBe(true);
    expect(isUiText({ code: "a.b.c", params: { parts: ["frase"] } })).toBe(false);
    expect(isUiText({ code: "a.b.c", params: { test: { code: "d.e.f" } } })).toBe(false);
    expect(isUiText({ code: "a.b.c", params: { test: { code: "d.e.f", params: { n: Number.NaN } } } })).toBe(false);
  });
});

/* ─────────────── T3b 4b-3/4b-4: todos los contratos ─────────────── */

/** TODOS los golden que escribe Rust, sin lista que mantener: un contrato
 *  nuevo entra aquí solo. Fuera, los dos que no son salida de un comando: el
 *  registro de códigos y la tabla de los manifiestos. */
const NOT_CONTRACTS = ["ui_text_codes", "manifest_texts"];
const CONTRACTS: [string, unknown][] = Object.entries(
  import.meta.glob("./fixtures/*.golden.json", { eager: true, import: "default" }),
)
  .map(([path, golden]): [string, unknown] => [path.replace(/^.*\/|\.golden\.json$/g, ""), golden])
  .filter(([name]) => !NOT_CONTRACTS.includes(name));

describe("todos los contratos: textos registrados y redactados en inglés (4b-3/4b-4)", () => {
  it("se leen todos los golden del disco", () => {
    expect(CONTRACTS.length).toBeGreaterThanOrEqual(33);
    expect(CONTRACTS.map(([name]) => name)).toContain("engine_compatibility");
  });

  it.each(CONTRACTS)("%s: cada texto está registrado con sus datos y sus clases", (_, golden) => {
    for (const text of textsIn(golden) as UiTextDto[]) {
      expect(isUiText(text), JSON.stringify(text)).toBe(true);
      const registered = codes.find((c) => c.code === text.code);
      expect(registered, text.code).toBeDefined();
      expect(Object.keys(text.params).sort(), text.code).toEqual(Object.keys(registered!.params).sort());
      for (const [name, kind] of Object.entries(registered!.params)) {
        const param = text.params[name];
        if (kind === "uiText") expect(isUiText(param), `${text.code}.${name}`).toBe(true);
        else if (kind === "uiTextList") expect(isUiTextArray(param), `${text.code}.${name}`).toBe(true);
        else expect(typeof param, `${text.code}.${name}`).toBe(kind === "text" ? "string" : "number");
      }
    }
  });

  it.each(CONTRACTS)("%s en inglés: ni español ni códigos sin redactar", (_, golden) => {
    const cited = citations(golden).sort((a, b) => b.length - a.length);
    for (const text of textsIn(golden) as UiTextDto[]) {
      const written = uiText(text, EN);
      expect(written.trim(), text.code).not.toBe("");
      const own = cited
        .reduce((rest, cite) => rest.split(cite).join(" "), written)
        .replace(/«?[A-Z]:\\[^”)]*/g, "");
      expect(own, text.code).not.toMatch(/[áéíóúñ¿¡«»]|undefined|NaN|\[object/i);
      expect(codes.filter(({ code }) => own.includes(code)).map(({ code }) => code), text.code).toEqual([]);
    }
  });
});

describe("textos de los manifiestos incorporados (4b-4)", () => {
  const manifest = Object.entries(manifestTexts as Record<string, string>);

  it("el español del diccionario es, palabra por palabra, el del JSON del manifiesto", () => {
    expect(manifest.length).toBe(codes.filter((c) => c.code.startsWith("manifest.")).length);
    for (const [code, text] of manifest) expect(uiText({ code, params: {} }, ES), code).toBe(text);
  });
});

describe("differenceText", () => {
  const part = (code: string, params: Record<string, string | number> = {}): UiTextDto => ({
    code: `recommender.difference.${code}`,
    params,
  });
  const check = (i18n: I18n, parts: UiTextDto[]) => differenceText(parts, i18n);

  it("frases una tras otra", () => {
    const parts = [part("otherEngine", { engine: "Strata" }), part("slower")];
    expect(check(ES, parts)).toBe("Usa el motor Strata. Más lento en este equipo.");
    expect(check(EN, parts)).toBe("Uses the Strata engine. Slower on this computer.");
  });

  it("«ya descargado» primero y el resto en una sola frase (la de Rust)", () => {
    const parts = [
      part("alreadyDownloaded"),
      part("otherEngine", { engine: "Strata" }),
      part("engineNotForCard"),
      part("slower"),
    ];
    expect(check(ES, parts)).toBe(
      "Ya lo tienes descargado: puedes empezar ahora; usa el motor Strata; su motor no está hecho específicamente para tu tarjeta; más lento en este equipo.",
    );
    expect(check(EN, parts)).toBe(
      "You already have it downloaded: you can start now; uses the Strata engine; its engine is not built specifically for your card; slower on this computer.",
    );
    expect(check(ES, [part("alreadyDownloaded")])).toBe("Ya lo tienes descargado: puedes empezar ahora.");
  });
});
