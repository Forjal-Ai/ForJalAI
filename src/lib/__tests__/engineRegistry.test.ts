/**
 * Pruebas del cliente del registro de motores (T1.1).
 *
 * Alcance: la guarda del contrato (ninguna forma inesperada se pinta), el
 * descarte declarado de entradas inválidas y el filtro de motores anunciados
 * como disponibles (solo `functional`). El registro en sí vive en Rust
 * (`src-tauri/src/engines/registry.rs`) y se prueba allí; aquí el IPC de
 * Tauri se sustituye por un doble: ninguna prueba lanza la app.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

// Golden file del contrato IPC: JSON REALMENTE serializado por Rust
// (generado por la prueba `engines_list_publica_catalogsource_y_deja_un_golden_para_el_contrato_ipc`
// de `src-tauri/src/engines/registry.rs`). Se importa como módulo JSON
// (resolveJsonModule): no depende de sistema de archivos ni de cwd.
import enginesListGolden from "./fixtures/engines_list.golden.json";

// El puente IPC de Tauri se sustituye por un doble controlado (patrón del
// proyecto: `vi.hoisted` para que el mock vea la variable al hoistarse).
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import {
  QUERIED_ENGINE_ID,
  catalogEngines,
  enginesList,
  findQueriedEngine,
  functionalEngines,
  isEngineCapabilities,
  isEngineDefinition,
  type EngineDefinitionDto,
} from "../engineRegistry";
import { ui } from "../../i18n/__tests__/englishKit";

/** Fuente oficial real de Basalt (la fija el golden file de Rust). */
const BASALT_SOURCE = { kind: "githubReleases", owner: "jesdga95", repo: "basalt" } as const;

/** Definición fiel a la serialización de Rust (la fija una prueba Rust). */
const BASALT: EngineDefinitionDto = {
  id: "basalt",
  displayName: "Basalt",
  integration: "functional",
  platforms: ["windows"],
  modelFormats: [{ kind: "basalt" }],
  capabilities: {
    modelListing: "supported",
    serviceIdentity: "supported",
    chatInference: "supported",
    streaming: "supported",
    remoteCancelConfirmation: "notSupported",
    runtimeModelLoading: "unknown",
  },
  verifiedVersions: [
    { version: "0.6.2", whatWasVerified: ui("common.data.literal", { text: "Inferencia real verificada (T0)" }) },
  ],
  catalogSource: BASALT_SOURCE,
};

const STRATA: EngineDefinitionDto = {
  id: "strata",
  displayName: "Strata",
  integration: "planned",
  platforms: null,
  modelFormats: [],
  capabilities: {
    modelListing: "unknown",
    serviceIdentity: "unknown",
    chatInference: "unknown",
    streaming: "unknown",
    remoteCancelConfirmation: "unknown",
    runtimeModelLoading: "unknown",
  },
  verifiedVersions: [],
  catalogSource: null,
};

describe("isEngineDefinition", () => {
  it("acepta definiciones fieles al contrato de Rust", () => {
    expect(isEngineDefinition(BASALT)).toBe(true);
    expect(isEngineDefinition(STRATA)).toBe(true);
  });

  it("rechaza formas inesperadas sin interpretarlas a medias", () => {
    expect(isEngineDefinition(null)).toBe(false);
    expect(isEngineDefinition("basalt")).toBe(false);
    // Campos obligatorios ausentes o vacíos.
    expect(isEngineDefinition({ ...BASALT, id: "" })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, displayName: undefined })).toBe(false);
    const withoutCapabilities: Record<string, unknown> = { ...BASALT };
    delete withoutCapabilities.capabilities;
    expect(isEngineDefinition(withoutCapabilities)).toBe(false);
    // Códigos cerrados: cualquier otro valor se rechaza.
    expect(isEngineDefinition({ ...BASALT, integration: "available" })).toBe(false);
    expect(
      isEngineDefinition({
        ...BASALT,
        capabilities: { ...BASALT.capabilities, chatInference: "maybe" },
      }),
    ).toBe(false);
    // Plataformas: solo `null` o matriz de cadenas.
    expect(isEngineDefinition({ ...BASALT, platforms: "windows" })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, platforms: [1] })).toBe(false);
    // Formatos: etiqueta completa o rechazada.
    expect(isEngineDefinition({ ...BASALT, modelFormats: [{ kind: "otro" }] })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, modelFormats: ["basalt"] })).toBe(false);
    // Evidencia por versión mal formada.
    expect(isEngineDefinition({ ...BASALT, verifiedVersions: [{ version: "0.6.2" }] })).toBe(
      false,
    );
  });
});

describe("isEngineCapabilities", () => {
  it("exige los seis campos con códigos cerrados", () => {
    expect(isEngineCapabilities(BASALT.capabilities)).toBe(true);
    expect(isEngineCapabilities({ ...BASALT.capabilities, streaming: "supported" })).toBe(true);
    expect(isEngineCapabilities({ modelListing: "unknown" })).toBe(false);
    expect(isEngineCapabilities(null)).toBe(false);
  });
});

describe("guarda de plataformas (contrato cerrado)", () => {
  it("acepta solo las plataformas del catálogo implementado", () => {
    // `null` = ninguna plataforma verificada; matriz vacía = lista
    // verificada vacía; `windows` es el único código del catálogo actual.
    expect(isEngineDefinition({ ...BASALT, platforms: null })).toBe(true);
    expect(isEngineDefinition({ ...BASALT, platforms: [] })).toBe(true);
    expect(isEngineDefinition({ ...BASALT, platforms: ["windows"] })).toBe(true);
  });

  it("rechaza cualquier plataforma fuera del catálogo actual", () => {
    // Una plataforma desconocida NO es una plataforma válida: se rechaza en
    // vez de aceptarse como cadena suelta (el catálogo es el enum de Rust).
    expect(isEngineDefinition({ ...BASALT, platforms: ["linux"] })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, platforms: ["macos"] })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, platforms: ["windows", "linux"] })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, platforms: ["Windows"] })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, platforms: [1] })).toBe(false);
    expect(isEngineDefinition({ ...BASALT, platforms: "windows" })).toBe(false);
  });
});

describe("findQueriedEngine (motor que consulta engine_check)", () => {
  it("selecciona por identificador, nunca por posición en la lista", () => {
    // Regresión de la selección posicional: con otro motor funcional
    // PRIMERO en la lista, la selección arbitraria mostraría ese otro
    // motor; la correcta es la definición del motor que `engine_check`
    // consulta realmente (identificador estable).
    const otroFuncional: EngineDefinitionDto = {
      ...BASALT,
      id: "otro-motor",
      displayName: "Otro motor",
    };
    const list = [otroFuncional, BASALT];
    expect(findQueriedEngine(list)?.id).toBe(QUERIED_ENGINE_ID);
    // Y al revés: basalt primero también se selecciona por identidad.
    expect(findQueriedEngine([BASALT, otroFuncional])?.id).toBe(QUERIED_ENGINE_ID);
  });

  it("devuelve null si el registro no contiene el motor consultado", () => {
    // Nada se inventa: si la definición del motor consultado no está, no
    // hay motor que anunciar (aunque existan otros en la lista).
    const onlyPlanned = [STRATA];
    expect(findQueriedEngine(onlyPlanned)).toBeNull();
    expect(findQueriedEngine([])).toBeNull();
  });

  it("la lista devuelta por enginesList conserva la definición consultable", async () => {
    invokeMock.mockResolvedValue([BASALT, STRATA]);
    const list = await enginesList();
    expect(findQueriedEngine(list)?.displayName).toBe("Basalt");
  });
});

describe("enginesList", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("descarta las entradas que no cuadran con el contrato (declarado)", async () => {
    invokeMock.mockResolvedValue([BASALT, { id: "roto" }, null, STRATA]);
    const list = await enginesList();
    expect(invokeMock).toHaveBeenCalledWith("engines_list");
    expect(list).toEqual([BASALT, STRATA]);
  });

  it("propaga el rechazo real del backend: nunca inventa un registro", async () => {
    invokeMock.mockRejectedValue(new Error("command not found"));
    await expect(enginesList()).rejects.toThrow("command not found");
  });

  it("una respuesta que no es matriz se declara vacía", async () => {
    invokeMock.mockResolvedValue({ unexpected: true });
    expect(await enginesList()).toEqual([]);
  });
});

describe("functionalEngines", () => {
  it("solo anuncia como disponibles los motores funcionales", () => {
    const available = functionalEngines([BASALT, STRATA]);
    expect(available.map((engine) => engine.id)).toEqual(["basalt"]);
    // Una integración planificada jamás aparece como opción de ejecución.
    expect(functionalEngines([STRATA])).toEqual([]);
  });
});

describe("fuente oficial del catálogo remoto (T1.3)", () => {
  it("acepta la fuente real y `null`, y rechaza todo lo demás", () => {
    expect(isEngineDefinition(BASALT)).toBe(true);
    expect(isEngineDefinition({ ...BASALT, catalogSource: BASALT_SOURCE })).toBe(true);
    expect(isEngineDefinition({ ...STRATA, catalogSource: null })).toBe(true);
    // Catálogo cerrado de fuentes: cualquier otro tipo se rechaza.
    expect(isEngineDefinition({ ...BASALT, catalogSource: { kind: "gitlab" } })).toBe(false);
    expect(
      isEngineDefinition({
        ...BASALT,
        catalogSource: { kind: "githubReleases", owner: "", repo: "basalt" },
      }),
    ).toBe(false);
  });

  it("la AUSENCIA de `catalogSource` es forma inválida: no se interpreta como «sin fuente»", () => {
    // Regresión de la discrepancia real del contrato IPC: Rust publica
    // siempre la clave; si falta, la definición no cuadra con el contrato y
    // se rechaza (descarte declarado), en vez de anunciar un motor sin
    // fuente que en realidad sí la tiene.
    const withoutKey: Record<string, unknown> = { ...BASALT };
    delete withoutKey.catalogSource;
    expect(isEngineDefinition(withoutKey)).toBe(false);
    // Y lo que serializaba Rust antes del rename (`source`) tampoco es el
    // contrato público: una definición con `source` y sin `catalogSource`
    // debe rechazarse.
    const legacyShape: Record<string, unknown> = { ...BASALT, source: BASALT_SOURCE };
    delete legacyShape.catalogSource;
    expect(isEngineDefinition(legacyShape)).toBe(false);
  });

  it("catalogEngines solo anuncia motores con fuente oficial verificada", () => {
    expect(catalogEngines([BASALT, STRATA]).map((engine) => engine.id)).toEqual(["basalt"]);
    // Sin fuente verificada: no se consulta catálogo alguno.
    const sinFuente: EngineDefinitionDto = { ...BASALT, catalogSource: null };
    expect(catalogEngines([sinFuente])).toEqual([]);
    expect(catalogEngines([STRATA])).toEqual([]);
  });
});

describe("regresión del contrato IPC con el JSON real de Rust (golden file)", () => {
  // El fixture NO está escrito a mano: lo genera la prueba Rust
  // `engines_list_publica_catalogsource_y_deja_un_golden_para_el_contrato_ipc`
  // (`src-tauri/src/engines/registry.rs`) con la serialización REAL del
  // comando `engines_list`. Regenerarlo: ejecutar esa prueba.
  const golden = enginesListGolden as unknown;

  it("acepta en TypeScript el JSON realmente serializado por engines_list", () => {
    expect(Array.isArray(golden)).toBe(true);
    const definitions = golden as unknown[];
    expect(definitions.length).toBeGreaterThanOrEqual(1);
    // TODA definición del registro real pasa la guarda del contrato.
    for (const entry of definitions) {
      expect(isEngineDefinition(entry)).toBe(true);
    }
    // Basalt conserva su fuente oficial real con el discriminador correcto.
    const basalt = definitions.find(
      (entry) => (entry as { id?: string }).id === "basalt",
    ) as unknown as EngineDefinitionDto | undefined;
    expect(basalt).toBeDefined();
    expect(basalt?.catalogSource).toEqual(BASALT_SOURCE);
    // El campo público NO es `source` (la discrepancia que motivó la
    // corrección: Rust publicaba `source` y la interfaz esperaba
    // `catalogSource`).
    expect("source" in (basalt as object)).toBe(false);
    expect("catalogSource" in (basalt as object)).toBe(true);
  });

  // T7 (fase 2b): ForJalAI ya lo instala desde su repositorio oficial.
  it("llama.cpp llega funcional y con su fuente oficial: se anuncia para catálogo", () => {
    const llama = (golden as unknown[]).filter(
      (entry) => (entry as { id?: string }).id === "llama-cpp",
    ) as unknown as EngineDefinitionDto[];
    expect(llama).toHaveLength(1);
    expect(llama[0]!.integration).toBe("functional");
    expect("catalogSource" in llama[0]!).toBe(true);
    expect(llama[0]!.catalogSource).toEqual({
      kind: "githubReleases",
      owner: "ggml-org",
      repo: "llama.cpp",
    });
    expect(catalogEngines(llama).map((engine) => engine.id)).toEqual(["llama-cpp"]);
  });
});
