/**
 * Qué se ve en «Habilidades»: la pestaña y, en la de aplicaciones, su pantalla (T9, fase
 * 2b). Sigue ahí al ir a otra sección y volver, y desde el chat se puede abrir por una.
 */
import { useKeptState } from "../../lib/keptState";
import type { FoundAppDto, ReadyApp } from "../../lib/apps";

export type SkillsTab = "skills" | "apps";
export const useSkillsTab = () => useKeptState<SkillsTab>("skills.tab", "skills");

export type AppsScreen =
  | { readonly kind: "list" }
  | { readonly kind: "offer"; readonly which: ReadyApp }
  | { readonly kind: "paste" }
  | { readonly kind: "write" }
  | { readonly kind: "found"; readonly found: readonly FoundAppDto[] }
  | {
      readonly kind: "adopt";
      readonly found: readonly FoundAppDto[];
      /** Cuál es de las encontradas. */
      readonly at: number;
    }
  /** `adding`: se acaba de añadir, y va paso a paso. */
  | { readonly kind: "app"; readonly id: string; readonly adding: boolean }
  | { readonly kind: "log"; readonly id: string };

export const APPS_LIST: AppsScreen = { kind: "list" };
export const useAppsScreen = () => useKeptState<AppsScreen>("apps.screen", APPS_LIST);
