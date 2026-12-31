/**
 * Pruebas del contrato de hechos del sistema (T1.4B).
 *
 * Alcance: la guarda del contrato (ninguna forma inesperada se pinta), los
 * catálogos cerrados del sondeo (vendor de GPU, tipo de memoria) y la
 * propagación honesta de los rechazos del backend. Los hechos reales los
 * produce el backend Rust (`src-tauri/src/system/`) y se prueba allí (la
 * conversión NVML es una función pura probada con valores ficticios); aquí
 * el IPC de Tauri se sustituye por un doble: ninguna prueba sondea hardware
 * ni consulta la red.
 */

import { beforeEach, describe, expect, it, vi } from "vitest";

// El puente IPC de Tauri se sustituye por un doble controlado (patrón del
// proyecto: `vi.hoisted` para que el mock vea la variable al hoistarse).
const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import {
  SYSTEM_OS_LABEL,
  cpuExtensionLabel,
  formatCores,
  formatGiB,
  formatSimpleDiskGB,
  formatSimpleMemoryGiB,
  gpuDisplayName,
  isCachedSystemFacts,
  isGpuFacts,
  isSystemFacts,
  simpleMachineFacts,
  simpleMachineSentence,
  simpleOsLabel,
  systemFactsGet,
  systemFactsLabel,
  type CachedSystemFactsDto,
  type SystemFactsDto,
} from "../systemFacts";
import { ui } from "../../i18n/__tests__/englishKit";

/* ─────────────────── Fixtures fieles al contrato de Rust ─────────────────── */

/** Hechos de la máquina de referencia del proyecto sonreados (T1.4B). */
const FACTS: SystemFactsDto = {
  os: "windows",
  osVersion: "10.0.26100",
  arch: "x64",
  cpuExtensions: ["avx2", "avx512f"],
  osName: "Windows",
  cpuModel: "AMD Ryzen 9 7900X 12-Core Processor",
  physicalCores: 12,
  logicalCores: 24,
  ramTotalBytes: 67_811_897_344,
  ramAvailableBytes: 21_444_153_344,
  ramSlots: null,
  diskFreeBytes: 703_344_259_072,
  gpus: [
    {
      index: 0,
      vendor: "nvidia",
      name: "NVIDIA GeForce RTX 5060 Ti",
      memoryKind: "vram",
      memoryTotalBytes: 17_103_323_136,
      memoryFreeBytes: 869_167_104,
      computeCapability: "12.0",
      architecture: null,
      driverVersion: "621.47",
      cudaDriverApi: 13,
      pciBus: "00000000:01:00.0",
      unknownReason: null,
    },
  ],
  probeNotes: [],
  nvidiaDetectionConclusive: true,
  // Candidatos de Python base del equipo (T1.4C): hallados con evidencia de
  // archivo; uno excluido (alias WindowsApps) declarado.
  pythonBase: [
    {
      exePath: "C:\\Users\\ficticio\\AppData\\Local\\Programs\\Python\\Python312\\python.exe",
      source: "knownDirectory",
      version: "3.12",
      versionEvidence: ui("common.data.literal", { text: "python312.dll junto al ejecutable" }),
    },
  ],
  pythonBaseExcluded: [
    {
      exePath: "C:\\Users\\ficticio\\AppData\\Local\\Microsoft\\WindowsApps\\python.exe",
      reason: ui("common.data.literal", { text: "es un alias de la Microsoft Store: no es un intérprete real" }),
    },
  ],
  librarySearchDirectories: [
    "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v13.5\\bin",
  ],
};

/** Hechos con fallo parcial declarado (sin NVML): GPU desconocida con
 *  motivo. */
const FACTS_SIN_NVML: SystemFactsDto = {
  ...FACTS,
  gpus: [],
  probeNotes: [ui("common.data.literal", { text: "NVML no disponible (¿driver de NVIDIA ausente o sin instalar?)" })],
  nvidiaDetectionConclusive: false,
};

/** Hechos mínimos: todo lo sondeable desconocido declarado. */
const FACTS_MINIMAL: SystemFactsDto = {
  os: null,
  osVersion: null,
  arch: null,
  cpuExtensions: [],
  osName: null,
  cpuModel: null,
  physicalCores: null,
  logicalCores: null,
  ramTotalBytes: null,
  ramAvailableBytes: null,
  ramSlots: null,
  diskFreeBytes: null,
  gpus: [],
  probeNotes: [],
  nvidiaDetectionConclusive: false,
  pythonBase: [],
  pythonBaseExcluded: [],
  librarySearchDirectories: [],
};

function cached(facts: SystemFactsDto = FACTS): CachedSystemFactsDto {
  return { facts, probedAtMs: 1_700_000_000_000 };
}

/* ─────────────────── Guardas del contrato ─────────────────── */

describe("isSystemFacts", () => {
  it("acepta hechos fieles, incluidos los parciales y los desconocidos", () => {
    expect(isSystemFacts(FACTS)).toBe(true);
    expect(isSystemFacts(FACTS_SIN_NVML)).toBe(true);
    expect(isSystemFacts(FACTS_MINIMAL)).toBe(true);
  });

  it("rechaza catálogos cerrados violados", () => {
    expect(isSystemFacts({ ...FACTS, os: "freebsd" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, arch: "x86" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, cpuExtensions: ["sse4"] })).toBe(false);
    expect(isSystemFacts(null)).toBe(false);
    expect(isSystemFacts("windows")).toBe(false);
  });

  it("rechaza campos del sondeo mal formados", () => {
    expect(isSystemFacts({ ...FACTS, ramTotalBytes: -1 })).toBe(false);
    expect(isSystemFacts({ ...FACTS, diskFreeBytes: 1.5 })).toBe(false);
    expect(isSystemFacts({ ...FACTS, osName: 42 })).toBe(false);
    expect(isSystemFacts({ ...FACTS, nvidiaDetectionConclusive: "no" })).toBe(false);
    expect(isSystemFacts({ ...FACTS, probeNotes: ["x", 7] })).toBe(false);
  });

  it("rechaza campos de dependencias mal formados (T1.4C)", () => {
    expect(isSystemFacts({ ...FACTS, pythonBase: "no" })).toBe(false);
    expect(
      isSystemFacts({
        ...FACTS,
        pythonBase: [{ exePath: "C:\\python.exe", source: "magic" }],
      }),
    ).toBe(false);
    expect(
      isSystemFacts({ ...FACTS, pythonBase: [{ exePath: "", source: "path" }] }),
    ).toBe(false);
    expect(isSystemFacts({ ...FACTS, pythonBaseExcluded: [{}] })).toBe(false);
    expect(isSystemFacts({ ...FACTS, librarySearchDirectories: [42] })).toBe(false);
    // Versiones sin evidencia son válidas (null = no se afirma).
    expect(
      isSystemFacts({
        ...FACTS,
        pythonBase: [
          {
            exePath: "C:\\raro\\python.exe",
            source: "path",
            version: null,
            versionEvidence: null,
          },
        ],
      }),
    ).toBe(true);
  });
});

describe("isGpuFacts", () => {
  it("acepta GPUs fieles, incluida una con detalles desconocidos", () => {
    expect(isGpuFacts(FACTS.gpus[0])).toBe(true);
    expect(
      isGpuFacts({
        index: 3,
        vendor: "amd",
        name: null,
        memoryKind: "vram",
        memoryTotalBytes: null,
        memoryFreeBytes: null,
        computeCapability: null,
        architecture: null,
        driverVersion: null,
        cudaDriverApi: null,
        pciBus: null,
        // T3b 4b-3 (D6 A): el motivo es un texto con código.
        unknownReason: ui("probe.gpu.sysfs"),
      }),
    ).toBe(true);
    // Memoria unificada (Apple Silicon): tipo de memoria del catálogo.
    expect(
      isGpuFacts({ ...FACTS.gpus[0], vendor: "apple", memoryKind: "unified" }),
    ).toBe(true);
  });

  it("rechaza vendors, tipos de memoria y cifras fuera del contrato", () => {
    const gpu = FACTS.gpus[0];
    expect(isGpuFacts({ ...gpu, vendor: "matrox" })).toBe(false);
    expect(isGpuFacts({ ...gpu, memoryKind: "optane" })).toBe(false);
    expect(isGpuFacts({ ...gpu, index: -1 })).toBe(false);
    expect(isGpuFacts({ ...gpu, cudaDriverApi: 1.5 })).toBe(false);
    expect(isGpuFacts({ index: 0 })).toBe(false);
    expect(isGpuFacts(null)).toBe(false);
  });
});

describe("isCachedSystemFacts", () => {
  it("exige hechos válidos y marca de tiempo no negativa", () => {
    expect(isCachedSystemFacts(cached())).toBe(true);
    expect(isCachedSystemFacts({ ...cached(), probedAtMs: -1 })).toBe(false);
    expect(isCachedSystemFacts({ ...cached(), probedAtMs: "hoy" })).toBe(false);
    expect(isCachedSystemFacts({ facts: {}, probedAtMs: 0 })).toBe(false);
    expect(isCachedSystemFacts({ probedAtMs: 0 })).toBe(false);
    expect(isCachedSystemFacts(null)).toBe(false);
  });
});

/* ─────────────────── Wrapper del comando IPC ─────────────────── */

describe("systemFactsGet", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("invoca el comando SOLO con el booleano `refresh` y valida la respuesta", async () => {
    const data = cached();
    invokeMock.mockResolvedValue(data);
    const result = await systemFactsGet(true);
    // El frontend nunca aporta rutas ni identificadores: solo el booleano.
    expect(invokeMock).toHaveBeenCalledWith("system_facts_get", { refresh: true });
    expect(result).toEqual(data);
    await systemFactsGet(false);
    expect(invokeMock).toHaveBeenLastCalledWith("system_facts_get", {
      refresh: false,
    });
  });

  it("rechaza una respuesta con forma inesperada: nunca se pinta a medias", async () => {
    invokeMock.mockResolvedValue({ facts: { os: "windows" } });
    await expect(systemFactsGet(false)).rejects.toThrow("forma inesperada");
  });

  it("propaga el rechazo real del backend: jamás unos hechos inventados", async () => {
    invokeMock.mockRejectedValue(new Error("comando no registrado"));
    await expect(systemFactsGet(false)).rejects.toThrow("comando no registrado");
  });
});

/* ─────────────────── Etiquetas y formato ─────────────────── */

describe("etiquetas y formato de la tarjeta «Este equipo»", () => {
  it("cubren los catálogos cerrados", () => {
    for (const os of ["windows", "linux", "macos"] as const) {
      expect(SYSTEM_OS_LABEL[os]).toBeTruthy();
    }
    expect(cpuExtensionLabel("avx2")).toBe("AVX2");
    expect(cpuExtensionLabel("avx512f")).toBe("AVX-512 (avx512f)");
  });

  it("formatean bytes como GiB legibles y declaran lo no disponible", () => {
    // Formato es-ES (T1.8): coma decimal.
    expect(formatGiB(17_103_323_136)).toBe("15,9 GiB");
    expect(formatGiB(703_344_259_072)).toBe("655 GiB");
    expect(formatGiB(null)).toBe("no disponible");
    // 0 es un valor posible (no «no disponible»).
    expect(formatGiB(0)).toBe("0,0 GiB");
  });

  it("formatean núcleos declarando lo no legible", () => {
    expect(formatCores(FACTS)).toBe("12 físicos · 24 lógicos");
    expect(formatCores(FACTS_MINIMAL)).toBe("no disponible · no disponible");
  });

  it("nombran las GPUs sin inventar modelos", () => {
    expect(gpuDisplayName(FACTS.gpus[0])).toBe("NVIDIA GeForce RTX 5060 Ti");
    expect(
      gpuDisplayName({
        index: 0,
        vendor: "nvidia",
        name: null,
        memoryKind: "vram",
        memoryTotalBytes: null,
        memoryFreeBytes: null,
        computeCapability: null,
        architecture: null,
        driverVersion: null,
        cudaDriverApi: null,
        pciBus: null,
        unknownReason: ui("common.data.literal", { text: "sin lectura NVML" }),
      }),
    ).toBe("GPU NVIDIA (nombre no disponible)");
  });

  it("describen la plataforma declarando lo desconocido", () => {
    expect(systemFactsLabel(FACTS)).toBe("Windows x64 · CPU: AVX2, AVX-512 (avx512f)");
    expect(systemFactsLabel(FACTS_MINIMAL)).toBe(
      "SO desconocido arquitectura desconocida",
    );
  });
});

/* ─────────── Modo sencillo: UNA frase sin jerga ─────────── */

describe("formato de unidades del modo sencillo", () => {
  it("RAM/VRAM: GiB redondeados al entero que anuncia el fabricante", () => {
    // 15,9 → 16 y 63,2 → 64 (los ejemplos de la revisión externa).
    expect(formatSimpleMemoryGiB(17_103_323_136)).toBe("16");
    expect(formatSimpleMemoryGiB(67_811_897_344)).toBe("64");
    expect(formatSimpleMemoryGiB(8_589_934_592)).toBe("8");
    expect(formatSimpleMemoryGiB(0)).toBe("0");
    expect(formatSimpleMemoryGiB(null)).toBeNull();
  });

  it("disco: GB decimales redondeados (como los anuncia el fabricante)", () => {
    expect(formatSimpleDiskGB(703_344_259_072)).toBe("703");
    expect(formatSimpleDiskGB(1_000_000_000)).toBe("1");
    expect(formatSimpleDiskGB(null)).toBeNull();
  });
});

describe("simpleOsLabel (Windows 10 vs 11 por build, dato público)", () => {
  it("deriva Windows 11 para builds ≥ 22000 y Windows 10 para los menores", () => {
    expect(simpleOsLabel({ ...FACTS, osVersion: "10.0.26100" })).toBe("Windows 11");
    expect(simpleOsLabel({ ...FACTS, osVersion: "10.0.22000" })).toBe("Windows 11");
    expect(simpleOsLabel({ ...FACTS, osVersion: "10.0.21999" })).toBe("Windows 10");
    expect(simpleOsLabel({ ...FACTS, osVersion: "10.0.19045" })).toBe("Windows 10");
    expect(simpleOsLabel({ ...FACTS, osVersion: "10.0.18362" })).toBe("Windows 10");
  });

  it("sin versión analizable usa el nombre reportado (nunca deriva un número)", () => {
    expect(simpleOsLabel({ ...FACTS, osVersion: null })).toBe("Windows");
    expect(simpleOsLabel({ ...FACTS, osVersion: "11 (26100)" })).toBe("Windows");
  });

  it("en otros SO usa el nombre que da el sistema", () => {
    expect(simpleOsLabel({ ...FACTS, os: "linux", osName: "Ubuntu" })).toBe("Ubuntu");
    expect(simpleOsLabel({ ...FACTS, os: "macos", osName: null })).toBe("macOS");
    expect(simpleOsLabel({ ...FACTS, os: null, osName: null })).toBe("SO desconocido");
  });
});

describe("simpleMachineSentence (la ÚNICA frase del modo sencillo)", () => {
  it("genera la frase de la máquina de referencia sin jerga", () => {
    expect(simpleMachineSentence(FACTS)).toBe(
      "Tu equipo: Windows 11 · AMD Ryzen 9 7900X 12-Core Processor · " +
        "64 GB de memoria · 1 tarjeta gráfica NVIDIA GeForce RTX 5060 Ti de 16 GB · " +
        "703 GB libres en disco.",
    );
    // Sin términos prohibidos.
    const sentence = simpleMachineSentence(FACTS);
    for (const forbidden of [
      "VRAM",
      "GiB",
      "NVML",
      "DXGI",
      "compute capability",
      "driver",
      "API CUDA",
      "bus PCI",
      "catálogo:",
      "T1.",
    ]) {
      expect(sentence).not.toContain(forbidden);
    }
  });

  it("por separado (las fichas de «Empezar») son los mismos datos y en el mismo orden", () => {
    const parts = simpleMachineFacts(FACTS);
    expect(parts.map((fact) => fact.kind)).toEqual(["os", "cpu", "memory", "gpu", "disk"]);
    expect(parts[0]!.text).toBe("Windows 11");
    expect(simpleMachineSentence(FACTS)).toBe(
      `Tu equipo: ${parts.map((fact) => fact.text).join(" · ")}.`,
    );
  });

  it("declara GPUs ausentes según concluya la detección", () => {
    const sinGpu = { ...FACTS, gpus: [] };
    expect(simpleMachineSentence({ ...sinGpu, nvidiaDetectionConclusive: true })).toContain(
      "no se ha encontrado tarjeta gráfica compatible",
    );
    expect(simpleMachineSentence({ ...sinGpu, nvidiaDetectionConclusive: false })).toContain(
      "no hemos podido comprobar tu tarjeta gráfica",
    );
  });

  it("declara lo no disponible en vez de inventarlo", () => {
    const sinDatos = {
      ...FACTS,
      cpuModel: null,
      ramTotalBytes: null,
      diskFreeBytes: null,
      gpus: [],
      nvidiaDetectionConclusive: true,
    };
    expect(simpleMachineSentence(sinDatos)).toBe(
      "Tu equipo: Windows 11 · modelo de CPU no disponible · memoria no disponible · " +
        "no se ha encontrado tarjeta gráfica compatible · espacio de disco no disponible.",
    );
  });
});