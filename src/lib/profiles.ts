/**
 * Perfiles de inferencia (Fase 2.1E.1): DTOs que viajan desde el backend Rust
 * y wrappers sobre los comandos IPC `profiles_*`.
 *
 * Los DTOs espejan la serialización `camelCase` de `src-tauri/src/engines`
 * (`config.rs` y `store.rs`). La validación definitiva vive en Rust: estos
 * tipos solo transportan datos; la interfaz nunca escribe en disco.
 */

import type { Tuning } from "./tuning";
import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./engine";
import { errorText } from "./contractError";
import { ES, type I18n } from "../i18n";
import { isUiText, type UiTextDto } from "./uiText";
import type { LastLaunchEngine } from "./lastLaunch";

/* ─────────────── DTOs (espejo exacto de Rust) ─────────────── */

/** Selección de GPUs (`--gpu`). `auto` = la app no pasa el flag. */
export type GpuSelectionDto =
  | { kind: "auto" }
  | { kind: "all" }
  | { kind: "cards"; cards: number[] };

/** Modo multi-GPU (`--gpu-mode`). `tensor` no existe en Basalt 0.5.7. */
export type GpuModeDto = "peer" | "split";

/** Cuantización de la caché KV (`--kv`). */
export type KvCacheDto = "fp16" | "int8" | "q4_0" | "k8v4" | "fp8" | "nvfp4";

/** Lectura de la tabla n-gram del disco o fijada en RAM (`--ple-io`, T1.6B).
 * `direct` (defecto documentado: las filas se leen del SSD) o `ram` (la tabla
 * entera se fija en RAM al inicio; «A rotational disk needs ram»). Solo
 * aplica a las familias que la documentación nombra (Qwen4-35B-A3B, DeepSeek
 * y Hy4-flash); `null` = sin valor (el motor usa su defecto y los perfiles
 * existentes no cambian). */
export type PleIoDto = "direct" | "ram";

/** Valor de `--expert-cache`: auto o cifra exacta de blobs. */
export type ExpertCacheDto = { mode: "auto" } | { mode: "count"; value: number };

/** Perfil de arranque de Basalt; campos verificados en BASALT_CAPABILITIES.md. */
export interface EngineProfileDto {
  id: string;
  name: string;
  exePath: string;
  pythonPath: string | null;
  modelPath: string;
  port: number;
  maxContext: number;
  gpu: GpuSelectionDto;
  gpuMode: GpuModeDto | null;
  gpuShare: number[];
  peerReserveMib: number;
  kv: KvCacheDto;
  kvResident: number;
  expertCache: ExpertCacheDto;
  vramReserveMib: number;
  ramReserveMib: number;
  residentExperts: boolean;
  parallel: number;
  slotFullContext: boolean;
  /** Lectura de la tabla n-gram (`--ple-io`, T1.6B). OPCIONAL en el cable:
   * Rust omite la clave cuando no hay valor (`skip_serializing_if`), así que
   * los perfiles existentes se serializan y leen igual que en T1.6. `null`/
   * ausente = el motor usa su defecto documentado (`direct`). */
  pleIo?: PleIoDto | null;
  /** Ajustes finos (`tuning.ts`). Sin ninguno, Rust omite la clave. */
  tuning?: Tuning;
}

/** Sobre de almacenamiento: metadatos + perfil. */
export interface StoredProfileDto {
  schemaVersion: number;
  createdAtMs: number;
  updatedAtMs: number;
  profile: EngineProfileDto;
}

/** De quién es un perfil (T6, 1d; espejo de `ProfileOrigin`): `app` = motor
 *  y modelo que gestiona ForJalAI; `external` = usa alguno ajeno. Lo deduce
 *  Rust al listar; no se guarda. */
export type ProfileOriginDto = "app" | "external";

/** Perfil tal como lo devuelven las dos listas: el sobre y su procedencia. */
export type Listed<T> = T & { origin: ProfileOriginDto };

/** Procedencia de un perfil listado. Lo que no se reconoce no se da por
 *  nuestro. */
export function profileOrigin(listed: { origin?: unknown }): ProfileOriginDto {
  return listed.origin === "app" ? "app" : "external";
}

/** Gravedad de un hallazgo de validación. */
export type SeverityDto = "error" | "warning";

/** Hallazgo concreto sobre un campo del perfil. */
export interface ValidationIssueDto {
  field: string;
  code: string;
  message: UiTextDto;
  severity: SeverityDto;
}

/** Informe de `profiles_validate`; nunca viaja como error de IPC. */
export interface ValidationReportDto {
  ok: boolean;
  issues: ValidationIssueDto[];
}

/** Error estructurado de los comandos que pueden fallar. */
export interface ProfileCommandErrorDto {
  /** Código estable: `invalidId`, `profileNotFound`, `idAlreadyExists`,
   * `invalidProfile`, `corrupted`, `incompatibleSchema`, `tooLarge`,
   * `storageUnavailable`. */
  code: string;
  message: UiTextDto;
  issues: ValidationIssueDto[];
}

/** Resultado de `python_detect` (Fase 2.1E.1A). */
export interface PythonDetectionDto {
  /** Se pudo derivar la ruta verificada `<exe>\..\.venv\Scripts\python.exe`. */
  detected: boolean;
  /** Ruta derivada; `null` si no era derivable. */
  path: string | null;
  /** true solo si el archivo existe en disco (comprobado, no supuesto). */
  exists: boolean;
}

/* ─────────────── Valores por defecto de un borrador ─────────────── */

/**
 * Borrador vacío: los valores por defecto salen de `docs/BASALT_CAPABILITIES.md`
 * (verificado contra Basalt 0.5.7). `id` vacío: lo asigna Rust al crear.
 */
export function newProfileDraft(): EngineProfileDto {
  return {
    id: "",
    name: "",
    exePath: "",
    pythonPath: null,
    modelPath: "",
    port: 8080,
    maxContext: 8192,
    gpu: { kind: "auto" },
    gpuMode: null,
    gpuShare: [],
    peerReserveMib: 600,
    kv: "fp16",
    kvResident: 0,
    expertCache: { mode: "auto" },
    vramReserveMib: 700,
    ramReserveMib: 2048,
    residentExperts: false,
    parallel: 1,
    slotFullContext: false,
    // T1.6B: sin valor propuesto (el motor usa su defecto documentado); el
    // asistente guiado solo lo fija cuando la documentación lo exige.
    pleIo: null,
  };
}

/** Opciones de la cuantización KV (valores literales del motor). */
export const KV_OPTIONS: { value: KvCacheDto; label: string }[] = [
  { value: "fp16", label: "fp16 (precisión completa)" },
  { value: "int8", label: "int8" },
  { value: "q4_0", label: "q4_0 (Hadamard; sin KV residente)" },
  { value: "k8v4", label: "k8v4 (K int8 + V q4_0; sin KV residente)" },
  { value: "fp8", label: "fp8" },
  { value: "nvfp4", label: "nvfp4" },
];

/* ─────────────── Comparación de borradores ─────────────── */

/** Dos perfiles son iguales si serializan idénticos (mismo esquema de campos). */
export function profilesEqual(a: EngineProfileDto, b: EngineProfileDto): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/* ─────────────── Errores IPC ─────────────── */

/** Reconoce el error estructurado devuelto por los comandos `profiles_*`. */
export function asCommandError(rejection: unknown): ProfileCommandErrorDto | null {
  if (typeof rejection !== "object" || rejection === null) return null;
  const candidate = rejection as Record<string, unknown>;
  if (typeof candidate.code !== "string" || !isUiText(candidate.message)) {
    return null;
  }
  return {
    code: candidate.code,
    message: candidate.message,
    issues: Array.isArray(candidate.issues) ? candidate.issues.filter(isValidationIssue) : [],
  };
}

/** Reconoce un hallazgo de validación (T3b 4b-3: su mensaje es un texto con
 *  código). */
export function isValidationIssue(value: unknown): value is ValidationIssueDto {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.field === "string" &&
    typeof candidate.code === "string" &&
    isUiText(candidate.message) &&
    (candidate.severity === "error" || candidate.severity === "warning")
  );
}

/** Mensaje legible para un rechazo de IPC cualquiera, en el idioma de
 *  `i18n`: los textos con código de Rust (T3b 4b-3), sueltos o dentro de un
 *  error `{code, message}`; las alertas de la app (respuesta con forma
 *  inesperada, backend sin respuesta), traducidas; los mensajes del sistema,
 *  tal cual. */
export function describeRejection(rejection: unknown, i18n: I18n = ES): string {
  if (
    rejection instanceof Error ||
    isUiText(rejection) ||
    (typeof rejection === "object" && rejection !== null && "message" in rejection) ||
    (typeof rejection === "string" && rejection.trim() !== "")
  ) {
    const text = errorText(rejection, i18n);
    if (text !== "[object Object]") return text;
  }
  return i18n.t.contract.noResponse;
}

/* ─────────────── Llamadas IPC ───────────── */

/** La gestión de perfiles solo existe en la app de escritorio. */
export function profilesSupported(): boolean {
  return isTauriRuntime();
}

/** Los de Basalt que se pueden leer; los demás, en `profilesUnreadable`. */
export function profilesList(): Promise<Listed<StoredProfileDto>[]> {
  return invoke<Listed<StoredProfileDto>[]>("profiles_list");
}

/** Perfil guardado que no se puede leer: las listas de los motores se lo
 *  saltan (espejo de `UnreadableProfile`). */
export interface UnreadableProfileDto {
  engine: LastLaunchEngine;
  /** El nombre del archivo: lo que lleva dentro no se sabe. */
  id: string;
  /** `corrupted`, `incompatibleSchema`, `tooLarge` o `storageUnavailable`
   *  (el archivo está ocupado, no dañado). */
  code: string;
  message: UiTextDto;
}

/** De los tres motores. */
export function profilesUnreadable(): Promise<UnreadableProfileDto[]> {
  return invoke<UnreadableProfileDto[]>("profiles_unreadable");
}

export function profilesGet(id: string): Promise<StoredProfileDto> {
  return invoke<StoredProfileDto>("profiles_get", { id });
}

/** Crea: con `id` vacío, Rust asigna el identificador definitivo. */
export function profilesCreate(profile: EngineProfileDto): Promise<StoredProfileDto> {
  return invoke<StoredProfileDto>("profiles_create", { profile });
}

export function profilesUpdate(profile: EngineProfileDto): Promise<StoredProfileDto> {
  return invoke<StoredProfileDto>("profiles_update", { profile });
}

export function profilesDuplicate(
  id: string,
  newName?: string,
): Promise<StoredProfileDto> {
  return invoke<StoredProfileDto>("profiles_duplicate", {
    id,
    newName: newName ?? null,
  });
}

export function profilesDelete(id: string): Promise<StoredProfileDto | null> {
  return invoke<StoredProfileDto | null>("profiles_delete", { id });
}

/** Valida sin escribir; los hallazgos viajan dentro, nunca como fallo IPC. */
export function profilesValidate(profile: EngineProfileDto): Promise<ValidationReportDto> {
  return invoke<ValidationReportDto>("profiles_validate", { profile });
}

/** Comprueba las rutas en disco (solo metadatos; Fase 2.1E.1A). Los hallazgos
 * usan los nombres de campo del perfil, como `profiles_validate`. */
export function pathsCheck(args: {
  exePath: string;
  modelPath: string;
  pythonPath: string | null;
}): Promise<ValidationIssueDto[]> {
  return invoke<ValidationIssueDto[]>("paths_check", {
    exePath: args.exePath,
    modelPath: args.modelPath,
    pythonPath: args.pythonPath,
  });
}

/** Autodetecta el Python verificado junto a la instalación (Fase 2.1E.1A). */
export function pythonDetect(exePath: string): Promise<PythonDetectionDto> {
  return invoke<PythonDetectionDto>("python_detect", { exePath });
}

/* ─────────────── Notificación de cambios del almacén (T0.I6-A) ─────────────── */

/** Suscriptores del cambio del almacén de perfiles (T0.I6-A; desde T1.8
 *  también del almacén de Strata: los consumidores releen los dos). El estudio de
 *  perfiles los notifica tras cada mutación exitosa (crear/modificar/
 *  duplicar/eliminar) y los consumidores de la lista (p. ej. el selector del
 *  supervisor) se re-suscriben para re-leer: los perfiles se reflejan SIN
 *  reiniciar la aplicación ni depender de un remontaje. Es un registro de
 *  módulo mínimo (sin estado de dominio): la fuente de verdad sigue siendo el
 *  almacén del backend (`profiles_list`). */
const profilesChangedListeners = new Set<() => void>();

/** Suscribe una re-lectura del almacén; devuelve el des-subscriptor. */
export function onProfilesChanged(listener: () => void): () => void {
  profilesChangedListeners.add(listener);
  return () => {
    profilesChangedListeners.delete(listener);
  };
}

/** Notifica a los consumidores que el almacén cambió (solo tras una mutación
 *  confirmada por el backend). */
export function notifyProfilesChanged(): void {
  for (const listener of [...profilesChangedListeners]) listener();
}
