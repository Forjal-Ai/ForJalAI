/**
 * Registro de motores (T1.1 — Núcleo del gestor modular de motores).
 *
 * DTOs que viajan desde el backend Rust (`src-tauri/src/engines/registry.rs`)
 * y wrapper del comando IPC `engines_list` (solo lectura).
 *
 * Reglas del registro (espejo de Rust):
 * - Cada capacidad es tri-estado: `supported` (evidencia verificada),
 *   `notSupported` (rechazo o ausencia positivo documentado) o `unknown`
 *   (sin evidencia). La interfaz nunca rellena lo desconocido.
 * - `integration` es un código cerrado: `functional` (integrado con
 *   comportamiento real verificado) o `planned` (integración futura
 *   documentada). Solo los motores `functional` pueden anunciarse como
 *   disponibles para ejecutar; los `planned` NUNCA son opciones de ejecución
 *   ni instalación.
 * - Existir en el registro no significa estar instalado ni disponible: la
 *   instalación se verifica aparte y la disponibilidad la firma el servicio
 *   real (comprobaciones de motor), nunca este listado.
 */

import { invoke } from "@tauri-apps/api/core";
import { isCatalogSource } from "./engineCatalog";
import type { CatalogSourceDto } from "./engineCatalog";
import { isUiText, type UiTextDto } from "./uiText";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Estado de integración de un motor; código cerrado. */
export type EngineIntegrationDto = "functional" | "planned";

/** Estado de una capacidad; tri-estado con evidencia. */
export type CapabilitySupportDto = "supported" | "notSupported" | "unknown";

/** Plataforma verificada; catálogo cerrado del backend. */
export type PlatformDto = "windows";

/** Formato de modelo; etiqueta tal como lo serializa Rust. */
export type ModelFormatDto =
  | { kind: "basalt" }
  | { kind: "gguf" }
  | { kind: "other"; value: string };

/** Capacidades conocidas de un motor; todo lo no verificable es `unknown`. */
export interface EngineCapabilitiesDto {
  modelListing: CapabilitySupportDto;
  serviceIdentity: CapabilitySupportDto;
  chatInference: CapabilitySupportDto;
  streaming: CapabilitySupportDto;
  remoteCancelConfirmation: CapabilitySupportDto;
  runtimeModelLoading: CapabilitySupportDto;
}

/** Evidencia verificada de una versión concreta de un motor. */
export interface VersionEvidenceDto {
  version: string;
  whatWasVerified: UiTextDto;
}

/** Identidad estable de una familia de motores. */
export interface EngineDefinitionDto {
  id: string;
  displayName: string;
  integration: EngineIntegrationDto;
  /** `null` = ninguna plataforma verificada (desconocidas). */
  platforms: PlatformDto[] | null;
  modelFormats: ModelFormatDto[];
  capabilities: EngineCapabilitiesDto;
  verifiedVersions: VersionEvidenceDto[];
  /**
   * Fuente oficial del catálogo remoto (T1.3). OBLIGATORIO en el contrato:
   * Rust lo serializa siempre (`null` en los motores sin fuente verificada).
   * La ausencia de la clave NO significa «sin fuente»: es una forma
   * inválida que la guarda rechaza (no se interpreta silenciosamente).
   */
  catalogSource: CatalogSourceDto | null;
}

/* ─────────────── Guardas (defensa ante formas inesperadas) ─────────────── */

const INTEGRATIONS: readonly string[] = ["functional", "planned"];
const SUPPORTS: readonly string[] = ["supported", "notSupported", "unknown"];

/**
 * Catálogo cerrado de plataformas, espejo del enum `Platform` de Rust: hoy
 * solo existe `windows`. Una plataforma desconocida NO es una plataforma
 * válida: añadir una exige actualizar este conjunto y el backend a la vez.
 */
const PLATFORMS: readonly string[] = ["windows"];

function isPlatform(value: unknown): value is PlatformDto {
  return typeof value === "string" && PLATFORMS.includes(value);
}

/** Reconoce el objeto de capacidades (los seis campos, códigos cerrados). */
export function isEngineCapabilities(value: unknown): value is EngineCapabilitiesDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  const fields = [
    "modelListing",
    "serviceIdentity",
    "chatInference",
    "streaming",
    "remoteCancelConfirmation",
    "runtimeModelLoading",
  ];
  return fields.every((field) => SUPPORTS.includes(candidate[field] as string));
}

/** Reconoce una definición de motor completa y bien formada. */
export function isEngineDefinition(value: unknown): value is EngineDefinitionDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (typeof candidate.id !== "string" || candidate.id === "") return false;
  if (typeof candidate.displayName !== "string" || candidate.displayName === "") return false;
  if (typeof candidate.integration !== "string") return false;
  if (!INTEGRATIONS.includes(candidate.integration)) return false;
  // Plataformas: contrato cerrado — solo `null` (ninguna verificada) o una
  // matriz de plataformas del catálogo actual; cualquier otro valor se
  // rechaza (una plataforma desconocida no es una plataforma válida).
  if (
    !(
      candidate.platforms === null ||
      (Array.isArray(candidate.platforms) && candidate.platforms.every(isPlatform))
    )
  ) {
    return false;
  }
  if (!Array.isArray(candidate.modelFormats)) return false;
  if (!candidate.modelFormats.every(isModelFormat)) return false;
  if (!isEngineCapabilities(candidate.capabilities)) return false;
  if (!Array.isArray(candidate.verifiedVersions)) return false;
  if (
    !candidate.verifiedVersions.every(
      (entry) =>
        typeof entry === "object" &&
        entry !== null &&
        typeof (entry as VersionEvidenceDto).version === "string" &&
        isUiText((entry as VersionEvidenceDto).whatWasVerified),
    )
  ) {
    return false;
  }
  // Fuente oficial del catálogo (T1.3): clave OBLIGATORIA del contrato IPC
  // (Rust la serializa siempre). Ausente = forma inválida → se rechaza; no
  // se interpreta silenciosamente como «sin fuente». Presente: `null`
  // (sin fuente verificada) o la fuente del catálogo cerrado.
  if (!("catalogSource" in candidate)) return false;
  if (
    candidate.catalogSource !== null &&
    !isCatalogSource(candidate.catalogSource)
  ) {
    return false;
  }
  return true;
}

function isModelFormat(value: unknown): boolean {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  if (candidate.kind === "basalt" || candidate.kind === "gguf") return true;
  return candidate.kind === "other" && typeof candidate.value === "string";
}

/* ─────────────── Consulta del registro ─────────────── */

/**
 * Lista el registro de motores (solo lectura).
 *
 * Toda entrada se valida con la guarda anterior: lo que no cuadra con el
 * contrato se DESCARTA (declarado por ausencia), nunca se interpreta a medias
 * ni se rellena con suposiciones. Si el backend no responde, el rechazo se
 * propaga: la interfaz muestra el error real, jamás un registro inventado.
 */
export async function enginesList(): Promise<EngineDefinitionDto[]> {
  const response = await invoke("engines_list");
  if (!Array.isArray(response)) return [];
  return response.filter(isEngineDefinition);
}

/**
 * Motores anunciados como disponibles para ejecutar: solo los con
 * integración `functional`. Los `planned` son integraciones futuras
 * documentadas y nunca se ofrecen.
 */
export function functionalEngines(engines: readonly EngineDefinitionDto[]): EngineDefinitionDto[] {
  return engines.filter((engine) => engine.integration === "functional");
}

/**
 * Motores con fuente oficial de catálogo remoto verificada (T1.3): los únicos
 * consultables en el catálogo dinámico. Los sin fuente verificada (integraciones
 * planificadas y motores cuya fuente no se ha verificado) nunca se anuncian.
 */
export function catalogEngines(
  engines: readonly EngineDefinitionDto[],
): EngineDefinitionDto[] {
  return engines.filter((engine) => engine.catalogSource != null);
}

/* ─────────────── Motor que consulta `engine_check` ─────────────── */

/**
 * Identificador estable del motor que `engine_check` consulta: el backend
 * resuelve este identificador en el registro (`engine_check` →
 * `registry::basalt_id()`; hoy Basalt es el motor configurado en la
 * aplicación y el único funcional).
 *
 * Acoplamiento declarado: si el objetivo de consulta del backend cambia,
 * esta constante cambia con él. El identificador es un contrato estable
 * (no varía entre versiones de la aplicación).
 */
export const QUERIED_ENGINE_ID = "basalt";

/**
 * Definición del motor que `engine_check` consulta: la que coincide con
 * [`QUERIED_ENGINE_ID`], NUNCA la primera funcional de la lista (que podría
 * ser otro motor). `null` si el registro no la contiene: no se inventa
 * ninguna.
 */
export function findQueriedEngine(
  engines: readonly EngineDefinitionDto[],
): EngineDefinitionDto | null {
  return engines.find((engine) => engine.id === QUERIED_ENGINE_ID) ?? null;
}
