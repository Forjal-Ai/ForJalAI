/**
 * Detección del motor Basalt (Fase 2.0): tipos que viajan desde el backend
 * Rust y helpers para el estado de conexión.
 *
 * Los DTOs espejan la serialización `camelCase` de `src-tauri/src/engines`.
 * El frontend nunca envía URL: solo un puerto; la URL la construye el backend
 * siempre contra 127.0.0.1.
 */

import { ES, type I18n, type Language } from "../i18n";
import { dateFormat, numberFormat } from "../i18n/format";
import { invoke } from "@tauri-apps/api/core";
import type { BadgeVariant } from "../components";
import type { UiTextDto } from "./uiText";

/** Identidad del servidor según lo verificable por el backend. */
export type ServerIdentity = "notChecked" | "verified" | "mismatch";

/** Modelo devuelto por `GET /v1/models` del motor. */
export interface EngineModelDto {
  id: string;
  created: number | null;
  /** Autorreporte del servidor; no verifica la identidad. */
  ownedBy: string | null;
  /** Estado declarado por el motor; no comprueba que pueda generar. */
  status: string | null;
  asleep: boolean | null;
  contextTokens: number | null;
  /** Modalidades declaradas por el motor (`architecture.*`); `null` = no
   *  reportadas (desconocidas, nunca incompatibles). */
  inputModalities: string[] | null;
  outputModalities: string[] | null;
}

/** Resultado de una comprobación; los fallos viajan dentro (nunca como error de IPC). */
export interface EngineCheckResultDto {
  engine: string;
  url: string;
  reachable: boolean;
  httpStatus: number | null;
  identity: ServerIdentity;
  models: EngineModelDto[];
  checkedAtMs: number;
  errorCode: string | null;
  error: UiTextDto | null;
}

/** Rango de puertos admitido (coincide con la validación del backend). */
export const MIN_ENGINE_PORT = 1024;
export const MAX_ENGINE_PORT = 65_535;

/** Interpreta el texto del campo de puerto; devuelve el puerto o `null`. */
export function parseEnginePort(raw: string): number | null {
  const value = Number(raw);
  if (!Number.isInteger(value) || value < MIN_ENGINE_PORT || value > MAX_ENGINE_PORT) {
    return null;
  }
  return value;
}

/** La app debe funcionar también en el navegador (Vite) sin backend Rust. */
export function isTauriRuntime(): boolean {
  return "__TAURI_INTERNALS__" in window;
}

/** Lanza la comprobación real en el backend (solo lectura). */
export async function engineCheck(port: number): Promise<EngineCheckResultDto> {
  return invoke<EngineCheckResultDto>("engine_check", { port });
}

/* ─────────────── Estado de presentación ─────────────── */

/** Estado de conexión tal y como lo muestra la interfaz. */
export type EngineUiState =
  | "notConfigured"
  | "unsupported"
  | "checking"
  | "notChecked"
  | "apiAccessible"
  | "disconnected"
  | "apiError";

export interface EngineUiStateInput {
  readonly port: number | null;
  readonly runtimeAvailable: boolean;
  readonly checking: boolean;
  readonly result: EngineCheckResultDto | null;
}

/** Deriva el estado visual a partir del último resultado (nunca lo inventa). */
export function deriveEngineUiState(input: EngineUiStateInput): EngineUiState {
  const { port, runtimeAvailable, checking, result } = input;
  if (port === null) return "notConfigured";
  if (!runtimeAvailable) return "unsupported";
  if (checking) return "checking";
  if (result === null) return "notChecked";
  if (result.errorCode === null) return "apiAccessible";
  // Sin respuesta HTTP: no hay nada escuchando (o tarda demasiado).
  return result.reachable ? "apiError" : "disconnected";
}

export const ENGINE_UI_STATE_LABEL: Record<EngineUiState, string> = {
  notConfigured: "Sin configurar",
  unsupported: "No disponible",
  checking: "Conectando…",
  notChecked: "Sin comprobar",
  apiAccessible: "API accesible",
  disconnected: "Desconectado",
  apiError: "API accesible con errores",
};

export const SERVER_IDENTITY_LABEL: Record<ServerIdentity, string> = {
  notChecked: "Identidad sin verificar (el motor no expone /health)",
  verified: "Basalt verificado (/health)",
  mismatch: "El servicio no se identifica como Basalt",
};

export const SERVER_IDENTITY_VARIANT: Record<ServerIdentity, BadgeVariant> = {
  notChecked: "neutral",
  verified: "success",
  mismatch: "warning",
};

/* ─────────────── Formato ─────────────── */

// T3b · fase 4a: formatos del idioma activo (español por defecto).
export function formatCheckTime(checkedAtMs: number, language: Language = "es"): string {
  return dateFormat(language, { hour: "2-digit", minute: "2-digit", second: "2-digit" }).format(
    new Date(checkedAtMs),
  );
}

export function formatTokens(tokens: number | null, i18n: I18n = ES): string {
  return tokens === null
    ? i18n.t.common.notAvailable
    : `${numberFormat(i18n.language).format(tokens)} tokens`;
}
