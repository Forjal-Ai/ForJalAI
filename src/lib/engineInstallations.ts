/**
 * Descubrimiento de instalaciones locales (T1.2).
 *
 * DTOs que viajan desde el backend Rust (`src-tauri/src/engines/discovery.rs`)
 * y wrapper del comando IPC `engine_installations_scan` (solo lectura).
 *
 * Reglas del descubrimiento (espejo de Rust):
 * - Localizar un ejecutable NO demuestra identidad, autenticidad ni
 *   compatibilidad: `verification` es el estado del archivo y `compatibility`
 *   es `unknown` salvo evidencia real (verificarla exigiría ejecutar el
 *   motor, prohibido en esta fase).
 * - `versionBasis` es un código cerrado: `known` (verificación real: la
 *   instalación de la app registra la versión de un paquete con digest sha256
 *   verificado por el instalador), `inferred` (candidata inferida de un
 *   nombre de directorio; NUNCA prueba definitiva) o `unknown` (sin
 *   candidato).
 * - `source` es la procedencia del descubrimiento: instalación de la app,
 *   perfil guardado, directorio conocido, PATH del sistema o carpeta elegida
 *   por el usuario.
 * - Los problemas parciales viajan dentro de `warnings`: nunca descartan a
 *   los candidatos encontrados correctamente.
 * - Las instalaciones detectadas NO son motores en ejecución: el ciclo de
 *   vida es exclusivo del supervisor.
 */

import { invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";
import { isUiText, type UiTextDto } from "./uiText";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Procedencia de una instalación; código cerrado del backend. */
export type DiscoverySourceDto =
  | "appInstallation"
  | "profile"
  | "knownDirectory"
  | "systemPath"
  | "userDirectory";

/** Base de la versión declarada; código cerrado. */
export type VersionBasisDto = "known" | "inferred" | "unknown";

/** Estado de verificación del ejecutable; código cerrado. */
export type InstallationVerificationDto =
  | "notChecked"
  | "exeExists"
  | "exeMissing"
  | "notAFile"
  | "exeUnreadable";

/** Compatibilidad; mismo tri-estado con evidencia del registro. */
export type InstallationCompatibilityDto = "supported" | "notSupported" | "unknown";

/** Plataforma verificada; catálogo cerrado del backend. */
export type InstallationPlatformDto = "windows";

/** Instalación detectada (espejo de `EngineInstallation` en Rust). */
export interface EngineInstallationDto {
  id: string;
  engineId: string;
  exePath: string;
  /** `null` = sin candidato de versión (ver `versionBasis`). */
  version: string | null;
  versionBasis: VersionBasisDto;
  /** `null` = desconocida. */
  platform: InstallationPlatformDto | null;
  verification: InstallationVerificationDto;
  compatibility: InstallationCompatibilityDto;
  source: DiscoverySourceDto;
}

/** Aviso parcial del descubrimiento (no descarta candidatos). */
export interface DiscoveryWarningDto {
  source: DiscoverySourceDto;
  path: string | null;
  code: string;
  message: UiTextDto;
}

/** Informe completo de `engine_installations_scan`. */
export interface DiscoveryReportDto {
  installations: EngineInstallationDto[];
  warnings: DiscoveryWarningDto[];
  /** Momento del cierre del escaneo (epoch en milisegundos). */
  scannedAtMs: number;
  /** `true` si se alcanzó el límite de candidatos del backend. */
  truncated: boolean;
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const SOURCES: readonly string[] = [
  "appInstallation",
  "profile",
  "knownDirectory",
  "systemPath",
  "userDirectory",
];
const VERSION_BASES: readonly string[] = ["known", "inferred", "unknown"];
const VERIFICATIONS: readonly string[] = [
  "notChecked",
  "exeExists",
  "exeMissing",
  "notAFile",
  "exeUnreadable",
];
const COMPATIBILITIES: readonly string[] = ["supported", "notSupported", "unknown"];

/** Reconoce una instalación detectada completa y bien formada. */
export function isEngineInstallation(value: unknown): value is EngineInstallationDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.id !== "string" || candidate.id === "") return false;
  if (typeof candidate.engineId !== "string" || candidate.engineId === "") return false;
  if (typeof candidate.exePath !== "string" || candidate.exePath === "") return false;
  // La versión es `null` (sin candidato) o una cadena; cualquier otro valor
  // se rechaza (no se interpreta a medias).
  if (candidate.version !== null && typeof candidate.version !== "string") return false;
  if (typeof candidate.versionBasis !== "string") return false;
  if (!VERSION_BASES.includes(candidate.versionBasis)) return false;
  if (
    candidate.platform !== null &&
    !(candidate.platform === "windows")
  ) {
    return false;
  }
  if (typeof candidate.verification !== "string") return false;
  if (!VERIFICATIONS.includes(candidate.verification)) return false;
  if (typeof candidate.compatibility !== "string") return false;
  if (!COMPATIBILITIES.includes(candidate.compatibility)) return false;
  if (typeof candidate.source !== "string") return false;
  return SOURCES.includes(candidate.source);
}

/** Reconoce un aviso parcial bien formado. */
export function isDiscoveryWarning(value: unknown): value is DiscoveryWarningDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.source !== "string" || !SOURCES.includes(candidate.source)) {
    return false;
  }
  if (candidate.path !== null && typeof candidate.path !== "string") return false;
  if (typeof candidate.code !== "string" || candidate.code === "") return false;
  if (!isUiText(candidate.message)) return false;
  return true;
}

/* ─────────────── Consulta del descubrimiento ─────────────── */

/**
 * Lanza el descubrimiento de solo lectura. `userDirectories` son carpetas
 * elegidas por el usuario en el diálogo seguro (el backend las valida antes
 * de escanearlas).
 *
 * La forma del informe se valida: las entradas que no cuadran con el contrato
 * se DESCARTAN (declarado por ausencia), nunca se interpretan a medias. Si el
 * backend no responde o la forma global no es la del contrato, el rechazo se
 * propaga: la interfaz muestra el error real, jamás un informe inventado.
 */
export async function engineInstallationsScan(
  userDirectories?: string[],
): Promise<DiscoveryReportDto> {
  const response = await invoke("engine_installations_scan", {
    userDirectories:
      userDirectories !== undefined && userDirectories.length > 0 ? userDirectories : null,
  });
  if (typeof response !== "object" || response === null) {
    throw new ContractShapeError("discovery");
  }
  const candidate = response as Record<string, unknown>;
  if (!Array.isArray(candidate.installations) || !Array.isArray(candidate.warnings)) {
    throw new ContractShapeError("discovery");
  }
  if (typeof candidate.scannedAtMs !== "number" || typeof candidate.truncated !== "boolean") {
    throw new ContractShapeError("discovery");
  }
  return {
    installations: candidate.installations.filter(isEngineInstallation),
    warnings: candidate.warnings.filter(isDiscoveryWarning),
    scannedAtMs: candidate.scannedAtMs,
    truncated: candidate.truncated,
  };
}
