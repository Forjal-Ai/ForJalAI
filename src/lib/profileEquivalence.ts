/**
 * Perfiles equivalentes (T1.8, ajuste 11): dos perfiles del MISMO motor son
 * equivalentes si arrancan exactamente lo mismo, es decir, si coinciden en
 * todos sus valores salvo el identificador y el nombre (el backend numera
 * los nombres repetidos: «… (2)»). Las rutas se comparan como las compara
 * Windows: sin distinguir mayúsculas ni el tipo de barra.
 *
 * Sirve para dos cosas:
 * - «Crear y arrancar» REUTILIZA un perfil equivalente en vez de crear otro;
 * - «Quitar perfiles repetidos» (Avanzado) propone borrar los sobrantes de
 *   cada grupo, conservando siempre el último usado.
 *
 * Funciones puras: no leen ni escriben ningún almacén.
 */

import type { LlamaProfileDto, LlamaProfileEnvelopeDto } from "./llamaService";
import type { EngineProfileDto, StoredProfileDto } from "./profiles";
import type { StrataProfileDto, StrataProfileEnvelopeDto } from "./strataService";

/** Ruta normalizada para comparar (Windows: sin mayúsculas ni tipo de barra). */
function normalizedPath(path: string | null | undefined): string | null {
  return path == null ? null : path.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
}

/** JSON con las claves ordenadas (el orden de las claves no cuenta). */
function canonicalJson(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  if (value !== null && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>)
      .filter(([, inner]) => inner !== undefined)
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
    return `{${entries.map(([key, inner]) => `${JSON.stringify(key)}:${canonicalJson(inner)}`).join(",")}}`;
  }
  return JSON.stringify(value);
}

/** Clave de equivalencia de un perfil de Basalt (todo menos id y nombre). */
function basaltKey(profile: EngineProfileDto): string {
  const { id: _id, name: _name, ...values } = profile;
  return canonicalJson({
    ...values,
    exePath: normalizedPath(values.exePath),
    modelPath: normalizedPath(values.modelPath),
    pythonPath: normalizedPath(values.pythonPath),
    // Ausente y `null` significan lo mismo (el motor usa su defecto).
    pleIo: values.pleIo ?? null,
    tuning: values.tuning ?? {},
  });
}

/** Valores de un perfil de Strata que deciden qué se arranca. */
export type StrataProfileValues = Omit<StrataProfileDto, "id" | "name">;

/** Clave de equivalencia de un perfil de Strata (todo menos id y nombre). */
function strataKey(profile: StrataProfileValues): string {
  return canonicalJson({
    installRoot: normalizedPath(profile.installRoot),
    runConfig: normalizedPath(profile.runConfig),
    family: profile.family,
    model: profile.model,
    contextTokens: profile.contextTokens,
    port: profile.port,
    tuning: profile.tuning ?? {},
  });
}

/** Valores de un perfil de llama.cpp que deciden qué se arranca. */
export type LlamaProfileValues = Omit<LlamaProfileDto, "id" | "name">;

/** Clave de equivalencia de un perfil de llama.cpp (todo menos id y nombre). */
function llamaKey(profile: LlamaProfileValues): string {
  return canonicalJson({
    exePath: normalizedPath(profile.exePath),
    modelPath: normalizedPath(profile.modelPath),
    port: profile.port,
    tuning: profile.tuning ?? {},
  });
}

export function basaltProfilesEquivalent(a: EngineProfileDto, b: EngineProfileDto): boolean {
  return basaltKey(a) === basaltKey(b);
}

export function strataProfilesEquivalent(a: StrataProfileValues, b: StrataProfileValues): boolean {
  return strataKey(a) === strataKey(b);
}

/** El más antiguo primero; a igual fecha, por identificador (estable). */
function oldestFirst<T extends { createdAtMs: number; id: string }>(a: T, b: T): number {
  return a.createdAtMs - b.createdAtMs || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}

/** Perfil de Basalt ya guardado equivalente al borrador (el más antiguo si
 *  hay varios); `null` = ninguno. */
export function findEquivalentBasalt(
  stored: readonly StoredProfileDto[],
  draft: EngineProfileDto,
): StoredProfileDto | null {
  const key = basaltKey(draft);
  const matches = stored
    .filter((entry) => basaltKey(entry.profile) === key)
    .map((entry) => ({ entry, createdAtMs: entry.createdAtMs, id: entry.profile.id }))
    .sort(oldestFirst);
  return matches[0]?.entry ?? null;
}

/** Perfil de Strata ya guardado equivalente a esos valores (el más antiguo
 *  si hay varios); `null` = ninguno. */
export function findEquivalentStrata(
  stored: readonly StrataProfileEnvelopeDto[],
  values: StrataProfileValues,
): StrataProfileEnvelopeDto | null {
  const key = strataKey(values);
  const matches = stored
    .filter((entry) => strataKey(entry.profile) === key)
    .map((entry) => ({ entry, createdAtMs: entry.createdAtMs, id: entry.profile.id }))
    .sort(oldestFirst);
  return matches[0]?.entry ?? null;
}

/** Perfil de llama.cpp ya guardado equivalente a esos valores (el más antiguo
 *  si hay varios); `null` = ninguno. */
export function findEquivalentLlama(
  stored: readonly LlamaProfileEnvelopeDto[],
  values: LlamaProfileValues,
): LlamaProfileEnvelopeDto | null {
  const key = llamaKey(values);
  const matches = stored
    .filter((entry) => llamaKey(entry.profile) === key)
    .map((entry) => ({ entry, createdAtMs: entry.createdAtMs, id: entry.profile.id }))
    .sort(oldestFirst);
  return matches[0]?.entry ?? null;
}

/** Perfil mínimo para planificar la limpieza. */
export interface ProfileRef {
  id: string;
  name: string;
  createdAtMs: number;
}

/** Un grupo de perfiles equivalentes: el que se conserva y los que sobran. */
export interface DuplicateGroup {
  keep: ProfileRef;
  remove: ProfileRef[];
}

/**
 * Grupos de repetidos de UN almacén. Los perfiles protegidos (el último
 * usado, el que está en marcha) NUNCA se proponen para borrar: se conserva
 * el primero protegido del grupo o, si no hay, el más antiguo. Los grupos
 * sin nada que borrar no aparecen.
 */
function duplicateGroups(
  entries: readonly { key: string; ref: ProfileRef }[],
  protectedIds: readonly string[],
): DuplicateGroup[] {
  const byKey = new Map<string, ProfileRef[]>();
  for (const { key, ref } of entries) {
    const group = byKey.get(key);
    if (group === undefined) byKey.set(key, [ref]);
    else group.push(ref);
  }
  const groups: DuplicateGroup[] = [];
  for (const members of byKey.values()) {
    if (members.length < 2) continue;
    const sorted = [...members].sort(oldestFirst);
    const keep = sorted.find((member) => protectedIds.includes(member.id)) ?? sorted[0]!;
    const remove = sorted.filter(
      (member) => member !== keep && !protectedIds.includes(member.id),
    );
    if (remove.length > 0) groups.push({ keep, remove });
  }
  return groups.sort((a, b) => oldestFirst(a.keep, b.keep));
}

export function basaltDuplicateGroups(
  stored: readonly StoredProfileDto[],
  protectedIds: readonly string[],
): DuplicateGroup[] {
  return duplicateGroups(
    stored.map((entry) => ({
      key: basaltKey(entry.profile),
      ref: { id: entry.profile.id, name: entry.profile.name, createdAtMs: entry.createdAtMs },
    })),
    protectedIds,
  );
}

export function strataDuplicateGroups(
  stored: readonly StrataProfileEnvelopeDto[],
  protectedIds: readonly string[],
): DuplicateGroup[] {
  return duplicateGroups(
    stored.map((entry) => ({
      key: strataKey(entry.profile),
      ref: { id: entry.profile.id, name: entry.profile.name, createdAtMs: entry.createdAtMs },
    })),
    protectedIds,
  );
}

export function llamaDuplicateGroups(
  stored: readonly LlamaProfileEnvelopeDto[],
  protectedIds: readonly string[],
): DuplicateGroup[] {
  return duplicateGroups(
    stored.map((entry) => ({
      key: llamaKey(entry.profile),
      ref: { id: entry.profile.id, name: entry.profile.name, createdAtMs: entry.createdAtMs },
    })),
    protectedIds,
  );
}
