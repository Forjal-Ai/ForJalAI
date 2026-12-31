/**
 * Hechos del sistema de este equipo, sonreados bajo demanda (T1.4B).
 *
 * DTOs que viajan desde el backend Rust (`src-tauri/src/system/` +
 * `src-tauri/src/engines/system_facts.rs`) y wrapper del comando IPC
 * `system_facts_get` (solo lectura, SIN red: una lectura del equipo en el
 * instante del sondeo).
 *
 * Honestidad (espejo de Rust):
 * - Cada campo `null`/vacío es desconocido declarado: la interfaz lo muestra
 *   «no disponible» con su motivo (`unknownReason`/`probeNotes`), jamás lo
 *   rellena con suposiciones.
 * - Un fallo parcial del sondeo (p. ej. NVML ausente) llega como hechos
 *   parciales con motivo: NUNCA como un error global.
 * - Privacidad: los hechos no incluyen UUID ni números de serie de GPU ni
 *   identificadores del equipo (el backend no los lee).
 */

import { formatDecimal } from "./format";
import { invoke } from "@tauri-apps/api/core";
import { ES, type I18n } from "../i18n";
import { ContractShapeError } from "./contractError";
import { isNullableUiText, isUiText, isUiTextArray, type UiTextDto } from "./uiText";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** SO de este equipo según los hechos del backend; `null` = fuera del
 *  catálogo (desconocido). */
export type SystemOsDto = "windows" | "linux" | "macos";

/** Arquitectura de este equipo según los hechos del backend. */
export type SystemArchDto = "x64" | "arm64";

/** Extensión de CPU detectada (catálogo cerrado del backend). */
export type CpuExtensionDto = "avx2" | "avx512f";

/** Vendor de una GPU detectada por el sondeo; catálogo cerrado. */
export type GpuVendorDto = "nvidia" | "amd" | "intel" | "apple" | "other";

/** Tipo de memoria de una GPU detectada: VRAM dedicada o memoria
 *  unificada (Apple Silicon; NO es VRAM dedicada). */
export type GpuMemoryKindDto = "vram" | "unified";

/** GPU detectada por el sondeo (T1.4B). Cada campo `null` es «no
 *  disponible»; el motivo se declara en `unknownReason`. */
export interface GpuFactsDto {
  /** Índice nativo de la fuente del sondeo (NO es una identidad estable
   *  entre reinicios: es el identificador de esta detección). */
  index: number;
  vendor: GpuVendorDto;
  /** Nombre comercial (p. ej. «NVIDIA GeForce RTX 5060 Ti»); `null` = no
   *  legible en esta fuente. */
  name: string | null;
  memoryKind: GpuMemoryKindDto;
  /** VRAM total o memoria unificada (según `memoryKind`), en bytes. */
  memoryTotalBytes: number | null;
  memoryFreeBytes: number | null;
  /** Compute capability CUDA en forma «M.m»; solo tiene sentido en GPUs
   *  NVIDIA (`null` = no disponible o no aplicable). */
  computeCapability: string | null;
  /** Arquitectura de las AMD, como la nombra ROCm («gfx1032»); `null` en las
   *  demás, o si no se sabe. */
  architecture: string | null;
  driverVersion: string | null;
  /** Versión MAYOR de la API CUDA del driver (NUNCA un número de driver). */
  cudaDriverApi: number | null;
  /** Bus PCI de la GPU (NO es un UUID ni un número de serie). */
  pciBus: string | null;
  /** Motivo declarado de los campos desconocidos de ESTA GPU. */
  unknownReason: UiTextDto | null;
}

/** Fuente del candidato de Python base hallado (T1.4C). Espejo EXACTO del
 *  enum Rust `PythonBaseSource` (camelCase): `path` | `knownDirectory`. */
export type PythonBaseSourceDto = "path" | "knownDirectory";

/** Candidato de Python base del equipo (T1.4C): hallado por lectura de
 *  archivos (PATH y directorios de instalación conocidos). `version` solo
 *  se afirma con evidencia de archivo (p. ej. `python312.dll` al lado). */
export interface PythonBaseCandidateDto {
  exePath: string;
  source: PythonBaseSourceDto;
  /** Versión del intérprete leída de EVIDENCIA de archivo; `null` = sin
   *  evidencia (la versión no se afirma). */
  version: string | null;
  /** Evidencia concreta de la versión (p. ej. «python312.dll junto al
   *  ejecutable»); `null` = sin evidencia. */
  versionEvidence: UiTextDto | null;
}

/** Candidato de Python base EXCLUIDO del equipo (T1.4C): el alias
 *  WindowsApps o un ejecutable de 0 bytes. Se declara para transparencia. */
export interface ExcludedPythonCandidateDto {
  exePath: string;
  reason: UiTextDto;
}

/** Hechos del sistema de este equipo. Los campos de compilación (T1.4A),
 *  los del sondeo bajo demanda (T1.4B) y los de dependencias (T1.4C);
 *  `null`/vacío = desconocido declarado. */
export interface SystemFactsDto {
  os: SystemOsDto | null;
  /** Versión del SO en forma comparable; `null` = no determinada por el
   *  sondeo (el motivo viaja en `probeNotes`). */
  osVersion: string | null;
  arch: SystemArchDto | null;
  cpuExtensions: CpuExtensionDto[];
  /** Nombre del SO tal cual lo reporta el sistema. */
  osName: string | null;
  /** Modelo de la CPU; `null` = no legible. */
  cpuModel: string | null;
  physicalCores: number | null;
  logicalCores: number | null;
  ramTotalBytes: number | null;
  /** Módulos de RAM y ranuras libres, según la placa (T12); `null` = no se sabe. */
  ramSlots: { modules: number; empty: number } | null;
  /** Valor instantáneo del sondeo (no una métrica continua). */
  ramAvailableBytes: number | null;
  /** Espacio libre del volumen de la carpeta de datos de la app. */
  diskFreeBytes: number | null;
  gpus: GpuFactsDto[];
  /** Avisos del sondeo: limitaciones y fallos parciales declarados. */
  probeNotes: UiTextDto[];
  /** ¿La detección de GPUs NVIDIA CONCLUYÓ? `false`: la ausencia de GPUs
   *  NVIDIA en `gpus` NO prueba que no existan. */
  nvidiaDetectionConclusive: boolean;
  /** Candidatos de Python base del equipo (T1.4C): hallados por lectura de
   *  archivos; la versión solo se afirma con evidencia. Vacío = ninguno. */
  pythonBase: PythonBaseCandidateDto[];
  /** Candidatos de Python base excluidos (T1.4C): declarados con motivo. */
  pythonBaseExcluded: ExcludedPythonCandidateDto[];
  /** Directorios de búsqueda de bibliotecas del equipo (T1.4C): PATH +
   *  rutas de CUDA (`%CUDA_PATH%` en Windows; `LD_LIBRARY_PATH` +
   *  `/usr/local/cuda/lib64` en Linux). */
  librarySearchDirectories: string[];
}

/** Un sondeo del backend y la marca de tiempo de la detección. */
export interface CachedSystemFactsDto {
  facts: SystemFactsDto;
  /** Ms desde el epoch UNIX del sondeo. */
  probedAtMs: number;
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const SYSTEM_OS_VALUES: readonly string[] = ["windows", "linux", "macos"];
const SYSTEM_ARCH_VALUES: readonly string[] = ["x64", "arm64"];
const CPU_EXTENSIONS: readonly string[] = ["avx2", "avx512f"];
const GPU_VENDORS: readonly string[] = [
  "nvidia",
  "amd",
  "intel",
  "apple",
  "other",
];
const GPU_MEMORY_KINDS: readonly string[] = ["vram", "unified"];
const PYTHON_BASE_SOURCES: readonly string[] = ["path", "knownDirectory"];

function isNullableString(value: unknown): boolean {
  return value === null || typeof value === "string";
}

function isNonNegativeInteger(value: unknown): boolean {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

function isNullableNonNegativeInteger(value: unknown): boolean {
  return value === null || isNonNegativeInteger(value);
}

/** Reconoce una GPU detectada bien formada (catálogos cerrados). */
export function isGpuFacts(value: unknown): value is GpuFactsDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (!isNonNegativeInteger(candidate.index)) return false;
  if (
    typeof candidate.vendor !== "string" ||
    !GPU_VENDORS.includes(candidate.vendor)
  ) {
    return false;
  }
  if (
    typeof candidate.memoryKind !== "string" ||
    !GPU_MEMORY_KINDS.includes(candidate.memoryKind)
  ) {
    return false;
  }
  if (!isNullableString(candidate.name)) return false;
  if (!isNullableNonNegativeInteger(candidate.memoryTotalBytes)) return false;
  if (!isNullableNonNegativeInteger(candidate.memoryFreeBytes)) return false;
  if (!isNullableString(candidate.computeCapability)) return false;
  if (!isNullableString(candidate.architecture)) return false;
  if (!isNullableString(candidate.driverVersion)) return false;
  if (!isNullableNonNegativeInteger(candidate.cudaDriverApi)) return false;
  if (!isNullableString(candidate.pciBus)) return false;
  if (!isNullableUiText(candidate.unknownReason)) return false;
  return true;
}

/** Reconoce un candidato de Python base bien formado (T1.4C). */
export function isPythonBaseCandidate(
  value: unknown,
): value is PythonBaseCandidateDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.exePath !== "string" || candidate.exePath === "") {
    return false;
  }
  if (
    typeof candidate.source !== "string" ||
    !PYTHON_BASE_SOURCES.includes(candidate.source)
  ) {
    return false;
  }
  if (!isNullableString(candidate.version)) return false;
  if (!isNullableUiText(candidate.versionEvidence)) return false;
  return true;
}

/** Reconoce un candidato de Python base excluido bien formado (T1.4C). */
export function isExcludedPythonCandidate(
  value: unknown,
): value is ExcludedPythonCandidateDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.exePath === "string" &&
    candidate.exePath !== "" &&
    isUiText(candidate.reason)
  );
}

/** Reconoce los hechos del sistema bien formados (catálogos cerrados). */
export function isSystemFacts(value: unknown): value is SystemFactsDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (
    candidate.os !== null &&
    (typeof candidate.os !== "string" ||
      !SYSTEM_OS_VALUES.includes(candidate.os))
  ) {
    return false;
  }
  if (!isNullableString(candidate.osVersion)) return false;
  if (
    candidate.arch !== null &&
    (typeof candidate.arch !== "string" ||
      !SYSTEM_ARCH_VALUES.includes(candidate.arch))
  ) {
    return false;
  }
  if (!Array.isArray(candidate.cpuExtensions)) return false;
  if (
    !candidate.cpuExtensions.every(
      (extension) =>
        typeof extension === "string" && CPU_EXTENSIONS.includes(extension),
    )
  ) {
    return false;
  }
  // Campos del sondeo bajo demanda (T1.4B).
  if (!isNullableString(candidate.osName)) return false;
  if (!isNullableString(candidate.cpuModel)) return false;
  if (!isNullableNonNegativeInteger(candidate.physicalCores)) return false;
  if (!isNullableNonNegativeInteger(candidate.logicalCores)) return false;
  if (!isNullableNonNegativeInteger(candidate.ramTotalBytes)) return false;
  if (!isNullableNonNegativeInteger(candidate.ramAvailableBytes)) return false;
  if (candidate.ramSlots !== null) {
    const slots = candidate.ramSlots as { modules?: unknown; empty?: unknown } | undefined;
    if (!isNonNegativeInteger(slots?.modules) || !isNonNegativeInteger(slots?.empty)) return false;
  }
  if (!isNullableNonNegativeInteger(candidate.diskFreeBytes)) return false;
  if (!Array.isArray(candidate.gpus)) return false;
  if (!candidate.gpus.every(isGpuFacts)) return false;
  if (!Array.isArray(candidate.probeNotes)) return false;
  if (!isUiTextArray(candidate.probeNotes)) {
    return false;
  }
  if (typeof candidate.nvidiaDetectionConclusive !== "boolean") return false;
  // Campos de dependencias (T1.4C).
  if (!Array.isArray(candidate.pythonBase)) return false;
  if (!candidate.pythonBase.every(isPythonBaseCandidate)) return false;
  if (!Array.isArray(candidate.pythonBaseExcluded)) return false;
  if (!candidate.pythonBaseExcluded.every(isExcludedPythonCandidate)) {
    return false;
  }
  if (!Array.isArray(candidate.librarySearchDirectories)) return false;
  if (
    !candidate.librarySearchDirectories.every(
      (directory) => typeof directory === "string",
    )
  ) {
    return false;
  }
  return true;
}

/** Reconoce el último sondeo conservado bien formado. */
export function isCachedSystemFacts(
  value: unknown,
): value is CachedSystemFactsDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (!isNonNegativeInteger(candidate.probedAtMs)) return false;
  return isSystemFacts(candidate.facts);
}

/* ─────────────── Consulta de hechos del sistema ─────────────── */

/**
 * Hechos del sistema de este equipo, sondeados bajo demanda (solo lectura,
 * SIN red). `refresh = false` se conforma con lo leído hace un momento, y con un
 * motor en marcha da la memoria libre de antes de arrancarlo; `refresh = true`
 * lee lo de ahora.
 *
 * Si el backend rechaza el comando, el rechazo se propaga: la interfaz
 * muestra el error real, jamás unos hechos inventados.
 */
export async function systemFactsGet(
  refresh: boolean,
): Promise<CachedSystemFactsDto> {
  const response = await invoke("system_facts_get", { refresh });
  if (!isCachedSystemFacts(response)) {
    throw new ContractShapeError("systemFacts");
  }
  return response;
}

/* ─────────────── Etiquetas y formato para la interfaz ─────────────── */

/** Etiquetas legibles de los SO del catálogo cerrado (espejo de Rust). */
export const SYSTEM_OS_LABEL: Record<SystemOsDto, string> = {
  windows: "Windows",
  linux: "Linux",
  macos: "macOS",
};

/** Etiquetas legibles de los vendors de GPU del catálogo cerrado. */
export const GPU_VENDOR_LABEL: Record<GpuVendorDto, string> = {
  nvidia: "NVIDIA",
  amd: "AMD",
  intel: "Intel",
  apple: "Apple",
  other: "otro vendor",
};

/** Nombre del vendor en el idioma dado (solo «otro» cambia). */
export function gpuVendorLabel(vendor: GpuVendorDto, i18n: I18n = ES): string {
  return vendor === "other" ? i18n.t.start.machine.otherVendor : GPU_VENDOR_LABEL[vendor];
}

/** Etiqueta legible de una extensión de CPU. */
export function cpuExtensionLabel(extension: CpuExtensionDto): string {
  return extension === "avx512f" ? "AVX-512 (avx512f)" : "AVX2";
}

/** Descripción legible de la plataforma de los hechos del sistema. */
export function systemFactsLabel(facts: SystemFactsDto, i18n: I18n = ES): string {
  const t = i18n.t.start.machine;
  const os = facts.os === null ? t.osUnknown : SYSTEM_OS_LABEL[facts.os];
  const arch = facts.arch === null ? t.archUnknown : facts.arch;
  const extensions =
    facts.cpuExtensions.length === 0
      ? ""
      : ` · CPU: ${facts.cpuExtensions.map(cpuExtensionLabel).join(", ")}`;
  return `${os} ${arch}${extensions}`;
}

/** Bytes a GiB legible («15,9 GiB»); `null` → «no disponible». */
export function formatGiB(bytes: number | null, i18n: I18n = ES): string {
  if (bytes === null) return i18n.t.common.notAvailable;
  const gib = bytes / 1024 ** 3;
  return `${formatDecimal(gib, gib >= 100 ? 0 : 1, i18n.language)} GiB`;
}

/** Núcleos legibles («12 físicos · 24 lógicos»); lo no legible se declara. */
export function formatCores(facts: SystemFactsDto, i18n: I18n = ES): string {
  const t = i18n.t.start.machine;
  const na = i18n.t.common.notAvailable;
  const physical = facts.physicalCores === null ? na : t.physicalCores(facts.physicalCores);
  const logical = facts.logicalCores === null ? na : t.logicalCores(facts.logicalCores);
  return `${physical} · ${logical}`;
}

/** Nombre legible de una GPU detectada: el comercial si se lee; si no, el
 *  vendor declarado (nunca se inventa un modelo). */
export function gpuDisplayName(gpu: GpuFactsDto, i18n: I18n = ES): string {
  return gpu.name ?? i18n.t.start.machine.gpuNoName(gpuVendorLabel(gpu.vendor, i18n));
}

/* ─────────────── Modo sencillo: UNA frase sin jerga ─────────────── */

/** GB en GiB redondeado AL SUPERIOR al entero: lo que anuncia el
 *  fabricante de memoria (RAM/VRAM): 15,9 → 16; 63,2 → 64. `null` →
 *  `null` (el llamador declara «no disponible»). */
export function formatSimpleMemoryGiB(bytes: number | null): string | null {
  if (bytes === null) return null;
  return String(Math.ceil(bytes / 1024 ** 3));
}

/** GB DECIMALES redondeados al entero: lo que anuncia el fabricante de
 *  discos (1 GB = 10^9 bytes). `null` → `null`. */
export function formatSimpleDiskGB(bytes: number | null): string | null {
  if (bytes === null) return null;
  return String(Math.round(bytes / 1000 ** 3));
}

/** Etiqueta de SO para el modo sencillo. Windows: «Windows 11» si el build
 *  de la versión comparable («10.0.{build}») es ≥ 22000 y «Windows 10» si
 *  es menor (dato público de Microsoft: Windows 11 empieza en el build
 *  22000). El resto de SO: el nombre que reporta el sistema. Sin versión
 *  analizable, el nombre reportado (nunca se deriva un número de release). */
export function simpleOsLabel(facts: SystemFactsDto, i18n: I18n = ES): string {
  if (facts.os === "windows") {
    const build = /^10\.0\.(\d+)$/.exec(facts.osVersion?.trim() ?? "");
    if (build !== null) {
      return Number(build[1]) >= 22000 ? "Windows 11" : "Windows 10";
    }
    return facts.osName ?? SYSTEM_OS_LABEL.windows;
  }
  return (
    facts.osName ??
    (facts.os !== null ? SYSTEM_OS_LABEL[facts.os] : i18n.t.start.machine.osUnknown)
  );
}

/** Cláusula de GPUs del modo sencillo (sin jerga: ni «VRAM», ni siglas
 *  técnicas). GPUs idénticas se agrupan con su número («2 tarjetas
 *  gráficas … de 16 GB»); las distintas se enumeran. Sin GPU detectada de
 *  forma CONCLUYENTE se declara que no se ha encontrado ninguna
 *  compatible; si la detección NO concluyó se declara que no se ha podido
 *  comprobar (la ausencia nunca se afirma). */
function simpleGpuClause(facts: SystemFactsDto, i18n: I18n): string {
  const t = i18n.t.start.machine;
  if (facts.gpus.length === 0) {
    return facts.nvidiaDetectionConclusive ? t.noGpu : t.gpuUnchecked;
  }
  // Con una tarjeta de verdad, la que va en el procesador no pinta nada: los modelos no la usan.
  const cards = facts.gpus.filter((gpu) => gpu.memoryKind === "vram");
  type Group = { descriptor: string; size: string | null; count: number };
  const groups: Group[] = [];
  for (const gpu of cards.length > 0 ? cards : facts.gpus) {
    // Memoria unificada (Apple Silicon): comparte la RAM del sistema (que
    // la frase ya anuncia) → no se le atribuye un tamaño propio.
    const size =
      gpu.memoryKind === "unified"
        ? null
        : formatSimpleMemoryGiB(gpu.memoryTotalBytes);
    const descriptor =
      gpu.name ??
      (gpu.memoryKind === "unified"
        ? t.gpuIntegrated
        : gpu.vendor === "other"
          ? t.gpuOtherVendor
          : GPU_VENDOR_LABEL[gpu.vendor]);
    const existing = groups.find(
      (group) => group.descriptor === descriptor && group.size === size,
    );
    if (existing !== undefined) {
      existing.count += 1;
    } else {
      groups.push({ descriptor, size, count: 1 });
    }
  }
  return groups.map((group) => t.gpuGroup(group.count, group.descriptor, group.size)).join(t.and);
}

/** Un dato del equipo en llano, con de qué es (para su icono). */
export interface MachineFact {
  readonly kind: "os" | "cpu" | "memory" | "gpu" | "disk";
  readonly text: string;
}

/** SO, CPU, memoria, GPUs y disco libre, sin jerga técnica. Lo que no se
 *  puede afirmar se declara («no disponible», «no hemos podido comprobar»),
 *  nunca se rellena con suposiciones. */
export function simpleMachineFacts(facts: SystemFactsDto, i18n: I18n = ES): MachineFact[] {
  const t = i18n.t.start.machine;
  const ram = formatSimpleMemoryGiB(facts.ramTotalBytes);
  const free = formatSimpleDiskGB(facts.diskFreeBytes);
  return [
    { kind: "os", text: simpleOsLabel(facts, i18n) },
    { kind: "cpu", text: facts.cpuModel ?? t.cpuUnknown },
    { kind: "memory", text: ram === null ? t.memoryUnknown : t.memory(ram) },
    { kind: "gpu", text: simpleGpuClause(facts, i18n) },
    { kind: "disk", text: free === null ? t.diskUnknown : t.disk(free) },
  ];
}

/** La ÚNICA frase del modo sencillo de la tarjeta «Este equipo»: los mismos
 *  datos, seguidos. */
export function simpleMachineSentence(facts: SystemFactsDto, i18n: I18n = ES): string {
  const [os, ...rest] = simpleMachineFacts(facts, i18n).map((fact) => fact.text);
  // La frase es una oración: cierra con punto.
  return `${[i18n.t.start.machine.sentenceStart(os!), ...rest].join(" · ")}.`;
}
