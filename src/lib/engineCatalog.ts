/**
 * Catálogo dinámico remoto de motores (T1.3 — GitHub Releases).
 *
 * DTOs que viajan desde el backend Rust (`src-tauri/src/engines/catalog.rs`)
 * y wrappers de los comandos IPC `engine_catalog_get` / `engine_catalog_refresh`
 * (solo lectura: el catálogo informa; no descarga paquetes ni ejecuta nada).
 *
 * Reglas del catálogo (espejo de Rust):
 * - La fuente oficial la declara el registro (`catalogSource`); la interfaz
 *   nunca aporta URLs. Las consultas van solo a la fuente autorizada.
 * - Los metadatos publicados (nombres, tamaños, digest, URLs de descarga) son
 *   datos no confiables de la fuente: se muestran tal cual, validados en
 *   forma, y lo inválido se descarta (declarado por `skippedReleases` /
 *   `skippedAssets`).
 * - `stale` = los datos mostrados son de una consulta anterior y el último
 *   intento falló: se etiquetan EXPLÍCITAMENTE como antiguos.
 * - Una versión publicada no es una versión probada: `compatibility` solo es
 *   `supported` con evidencia de ejecución real (lo que la interfaz llama
 *   «probada con esta app»); el resto es `unknown` («no probada con esta
 *   app»). Este concepto NO es la compatibilidad con este equipo (T1.4A).
 * - Una «posible actualización» solo afirma que hay una versión estable
 *   publicada más reciente que la versión CANDIDATA instalada (nunca
 *   verificada): no promete nada ni instala nada.
 */

import { invoke } from "@tauri-apps/api/core";
import { ES, type I18n } from "../i18n";
import { dateFormat, numberFormat } from "../i18n/format";
import {
  isDiscoveryWarning,
  type DiscoveryWarningDto,
  type VersionBasisDto,
} from "./engineInstallations";
import { ContractShapeError } from "./contractError";
import { isUiText, type UiTextDto } from "./uiText";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Fuente oficial del catálogo; código cerrado (catálogo cerrado de fuentes). */
export interface CatalogSourceDto {
  kind: "githubReleases";
  owner: string;
  repo: string;
}

/** Sistema operativo candidato de un paquete (deducido del nombre). */
export type AssetOsDto = "windows" | "linux";

/** Arquitectura candidata de un paquete (deducida del nombre). */
export type AssetArchDto = "x64" | "arm64";

/** Candidatura de plataforma y arquitectura de un paquete. */
export interface AssetPlatformDto {
  os: AssetOsDto;
  arch: AssetArchDto;
}

/** Canal de una release publicada; código cerrado. */
export type ReleaseChannelDto = "stable" | "prerelease";

/** Compatibilidad con evidencia; mismo tri-estado del registro. */
export type CatalogCompatibilityDto = "supported" | "notSupported" | "unknown";

/** Archivo publicado asociado a una release (dato no confiable). */
export interface CatalogAssetDto {
  /**
   * Identificador del asset en la fuente (GitHub API). Identidad estable del
   * paquete publicado (T1.5A: la consume el instalador para la procedencia del
   * recibo). OBLIGATORIO en el contrato: Rust lo serializa siempre; la
   * ausencia es una forma inválida que la guarda rechaza.
   *
   * Límite declarado: viaja como número JSON; los identificadores reales de la
   * fuente caben con mucho en el rango seguro de `number` (2^53-1).
   */
  assetId: number;
  name: string;
  /** `null` = tamaño no publicado. */
  sizeBytes: number | null;
  /**
   * URL de descarga oficial publicada (dato crudo). El instalador (T1.5A) la
   * contrasta contra la forma esperada a partir de la fuente tipada antes de
   * usarla; la interfaz solo la muestra.
   */
  downloadUrl: string;
  /**
   * Digest publicado (p. ej. `sha256:…`); `null` = no publicado. El instalador
   * verifica el paquete descargado contra este digest; sin digest publicado no
   * instala (no existe «instalar sin verificar»).
   */
  digest: string | null;
  /** `null` = plataforma/arquitectura no deducibles del nombre. */
  platform: AssetPlatformDto | null;
}

/** Release publicada de un motor. */
export interface CatalogReleaseDto {
  id: number;
  /** Tag publicado tal cual (dato crudo de la fuente). */
  tag: string;
  name: string | null;
  /** Versión analizada del tag; `null` = tag no analizable. */
  version: string | null;
  /** Epoch ms de publicación; `null` = no disponible. */
  publishedAtMs: number | null;
  channel: ReleaseChannelDto;
  compatibility: CatalogCompatibilityDto;
  assets: CatalogAssetDto[];
}

/** Posible actualización de una instalación local detectada. */
export interface UpdateCandidateDto {
  installationId: string;
  engineId: string;
  exePath: string;
  /** Versión CANDIDATA instalada (inferida, nunca verificada). */
  installedVersion: string | null;
  installedVersionBasis: VersionBasisDto;
  /** La versión instalada es analizable para comparar. */
  installedVersionRecognized: boolean;
  /** Última versión estable publicada; `null` = ninguna en el catálogo. */
  latestStableVersion: string | null;
  /** Hay una estable publicada más reciente que la candidata instalada. */
  newerStableAvailable: boolean;
  latestCompatibility: CatalogCompatibilityDto;
  windowsX64PackageAvailable: boolean;
}

/** Error del catálogo: código estable + mensaje legible. */
export interface CatalogErrorInfoDto {
  code: string;
  message: UiTextDto;
}

/** Escaneo local de solo lectura que acompaña a la consulta. */
export interface CatalogLocalScanDto {
  scannedAtMs: number;
  installationCount: number;
  warnings: DiscoveryWarningDto[];
}

/** Estado del catálogo de un motor. */
export interface CatalogReportDto {
  engineId: string;
  /** Epoch ms de la última consulta EXITOSA; `null` = nunca consultado. */
  fetchedAtMs: number | null;
  lastAttemptMs: number | null;
  /** Datos de una consulta anterior + último intento fallido. */
  stale: boolean;
  /** Toca volver a preguntar: nunca se ha consultado, o hace más de seis horas. */
  outdated: boolean;
  /** Límite de páginas alcanzado: listado posiblemente incompleto. */
  truncated: boolean;
  skippedReleases: number;
  skippedAssets: number;
  error: CatalogErrorInfoDto | null;
  releases: CatalogReleaseDto[];
  localScan: CatalogLocalScanDto | null;
  updates: UpdateCandidateDto[];
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const CHANNELS: readonly string[] = ["stable", "prerelease"];
const COMPATIBILITIES: readonly string[] = ["supported", "notSupported", "unknown"];
const OS_VALUES: readonly string[] = ["windows", "linux"];
const ARCH_VALUES: readonly string[] = ["x64", "arm64"];
const VERSION_BASES: readonly string[] = ["known", "inferred", "unknown"];

function isNullableInteger(value: unknown): boolean {
  return value === null || (typeof value === "number" && Number.isInteger(value));
}

function isNonNegativeInteger(value: unknown): boolean {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

function isNullableString(value: unknown): boolean {
  return value === null || typeof value === "string";
}

function isAssetPlatform(value: unknown): boolean {
  if (value === null) return true;
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.os === "string" &&
    OS_VALUES.includes(candidate.os) &&
    typeof candidate.arch === "string" &&
    ARCH_VALUES.includes(candidate.arch)
  );
}

/** Reconoce una fuente oficial de catálogo bien formada (catálogo cerrado:
 *  hoy solo existe `githubReleases`). */
export function isCatalogSource(value: unknown): value is CatalogSourceDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    candidate.kind === "githubReleases" &&
    typeof candidate.owner === "string" &&
    candidate.owner !== "" &&
    typeof candidate.repo === "string" &&
    candidate.repo !== ""
  );
}

/** Reconoce un asset publicado bien formado. */
export function isCatalogAsset(value: unknown): value is CatalogAssetDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  // Identidad del asset en la fuente: clave OBLIGATORIA del contrato (Rust la
  // serializa siempre). Ausente = forma inválida → se rechaza.
  if (!isNonNegativeInteger(candidate.assetId)) return false;
  if (typeof candidate.name !== "string" || candidate.name === "") return false;
  if (!isNullableInteger(candidate.sizeBytes)) return false;
  if (typeof candidate.downloadUrl !== "string" || candidate.downloadUrl === "") {
    return false;
  }
  if (!isNullableString(candidate.digest)) return false;
  return isAssetPlatform(candidate.platform);
}

/** Reconoce una release publicada bien formada. */
export function isCatalogRelease(value: unknown): value is CatalogReleaseDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (!isNullableInteger(candidate.id) || typeof candidate.id !== "number") return false;
  if (typeof candidate.tag !== "string" || candidate.tag === "") return false;
  if (!isNullableString(candidate.name)) return false;
  if (!isNullableString(candidate.version)) return false;
  if (!isNullableInteger(candidate.publishedAtMs)) return false;
  if (typeof candidate.channel !== "string") return false;
  if (!CHANNELS.includes(candidate.channel)) return false;
  if (typeof candidate.compatibility !== "string") return false;
  if (!COMPATIBILITIES.includes(candidate.compatibility)) return false;
  if (!Array.isArray(candidate.assets)) return false;
  return candidate.assets.every(isCatalogAsset);
}

/** Reconoce un candidato a posible actualización bien formado. */
export function isUpdateCandidate(value: unknown): value is UpdateCandidateDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.installationId !== "string" || candidate.installationId === "") {
    return false;
  }
  if (typeof candidate.engineId !== "string" || candidate.engineId === "") return false;
  if (typeof candidate.exePath !== "string") return false;
  if (!isNullableString(candidate.installedVersion)) return false;
  if (typeof candidate.installedVersionBasis !== "string") return false;
  if (!VERSION_BASES.includes(candidate.installedVersionBasis)) return false;
  if (typeof candidate.installedVersionRecognized !== "boolean") return false;
  if (!isNullableString(candidate.latestStableVersion)) return false;
  if (typeof candidate.newerStableAvailable !== "boolean") return false;
  if (typeof candidate.latestCompatibility !== "string") return false;
  if (!COMPATIBILITIES.includes(candidate.latestCompatibility)) return false;
  if (typeof candidate.windowsX64PackageAvailable !== "boolean") return false;
  return true;
}

/** Reconoce el error del catálogo (T3b 4b-3: el mensaje es un texto con
 *  código). */
export function isCatalogErrorInfo(value: unknown): value is CatalogErrorInfoDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return typeof candidate.code === "string" && candidate.code !== "" && isUiText(candidate.message);
}

/** Reconoce el escaneo local que acompaña a la consulta, aviso a aviso (la
 *  tarjeta redacta sus mensajes, que son textos con código). */
export function isCatalogLocalScan(value: unknown): value is CatalogLocalScanDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.scannedAtMs === "number" &&
    typeof candidate.installationCount === "number" &&
    Array.isArray(candidate.warnings) &&
    candidate.warnings.every(isDiscoveryWarning)
  );
}

/** Reconoce el informe completo del catálogo. */
export function isCatalogReport(value: unknown): value is CatalogReportDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.engineId !== "string" || candidate.engineId === "") return false;
  if (!isNullableInteger(candidate.fetchedAtMs)) return false;
  if (!isNullableInteger(candidate.lastAttemptMs)) return false;
  if (typeof candidate.stale !== "boolean") return false;
  if (typeof candidate.truncated !== "boolean") return false;
  if (!isNullableInteger(candidate.skippedReleases)) return false;
  if (!isNullableInteger(candidate.skippedAssets)) return false;
  if (candidate.error !== null && !isCatalogErrorInfo(candidate.error)) return false;
  if (!Array.isArray(candidate.releases)) return false;
  if (!candidate.releases.every(isCatalogRelease)) return false;
  if (candidate.localScan !== null && !isCatalogLocalScan(candidate.localScan)) return false;
  if (!Array.isArray(candidate.updates)) return false;
  if (!candidate.updates.every(isUpdateCandidate)) return false;
  return true;
}

/* ─────────────── Consulta del catálogo ─────────────── */

/**
 * Estado conservado del catálogo de un motor (sin red). Las entradas que no
 * cuadran con el contrato se DESCARTAN (declarado por ausencia), nunca se
 * interpretan a medias. Si el backend rechaza el comando (motor desconocido
 * o sin fuente oficial), el rechazo se propaga: la interfaz muestra el error
 * real, jamás un catálogo inventado.
 */
export async function engineCatalogGet(
  engineId: string,
  /** También lo relaciona con lo instalado (tarda más: lo busca en el disco). */
  { compare = false }: { compare?: boolean } = {},
): Promise<CatalogReportDto> {
  const response = await invoke("engine_catalog_get", compare ? { engineId, compare } : { engineId });
  if (!isCatalogReport(response)) {
    throw new ContractShapeError("engineCatalog");
  }
  return response;
}

/**
 * Actualización del catálogo de un motor (la pide el usuario, o toca según
 * `outdated`): consulta la fuente oficial
 * (paginación acotada y límite de peticiones) y relaciona el resultado con un
 * escaneo local de solo lectura. Nunca descarga paquetes.
 */
export async function engineCatalogRefresh(engineId: string): Promise<CatalogReportDto> {
  const response = await invoke("engine_catalog_refresh", { engineId });
  if (!isCatalogReport(response)) {
    throw new ContractShapeError("engineCatalog");
  }
  return response;
}

/* ─────────────── Etiquetas y formato para la interfaz ─────────────── */

/** Canal de una release, en lenguaje del usuario. */
export const RELEASE_CHANNEL_LABEL: Readonly<Record<ReleaseChannelDto, string>> =
  ES.t.catalog.channel;

/**
 * Etiqueta del concepto de T1.3 en la interfaz: qué versiones del motor han
 * sido PROBADAS CON ESTA APP (verificadas por ejecución real en T0; las fija
 * `verified_versions` del registro).
 *
 * Distinción deliberada de conceptos: esto NO es la compatibilidad con este
 * equipo (esa la evalúa el manifiesto de T1.4A y su sección propia). Una
 * versión puede estar «probada con esta app» y, aun así, no poder evaluarse
 * para este equipo (p. ej. la GPU todavía no se sondea): son preguntas
 * distintas y cada una lleva su propio nombre en la interfaz.
 */
export const CATALOG_TESTED_LABEL: Readonly<Record<CatalogCompatibilityDto, string>> =
  ES.t.catalog.tested;

/** Descripción legible de la fuente oficial del catálogo. */
export function catalogSourceLabel(source: CatalogSourceDto): string {
  switch (source.kind) {
    case "githubReleases":
      return `GitHub · ${source.owner}/${source.repo}`;
  }
}

const DATE_TIME_OPTIONS: Intl.DateTimeFormatOptions = {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
};

/** Fecha de una consulta o publicación; `null` = «no disponible». */
export function formatCatalogTime(epochMs: number | null, i18n: I18n = ES): string {
  if (epochMs === null) return i18n.t.catalog.notAvailable;
  return dateFormat(i18n.language, DATE_TIME_OPTIONS).format(new Date(epochMs));
}

/** Tamaño de paquete legible; `null` = «no publicado». */
export function formatCatalogSize(bytes: number | null, i18n: I18n = ES): string {
  if (bytes === null) return i18n.t.catalog.notPublished;
  const byteUnitFormat = numberFormat(i18n.language, { maximumFractionDigits: 1 });
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KiB", "MiB", "GiB", "TiB"] as const;
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${byteUnitFormat.format(value)} ${units[unit]}`;
}
