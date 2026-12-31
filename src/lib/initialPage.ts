/**
 * Pantalla inicial (T2, ajuste 1): «Empezar» si no hay ningún perfil
 * (de ningún motor) y nada en marcha; si no, el Chat, que es donde está «Tu motor» desde T10
 * (fase 2). Si algo no se puede leer, Motores: la elección nunca bloquea el arranque de la app.
 */

import { isTauriRuntime } from "./engine";
import { llamaProfilesList } from "./llamaService";
import { profilesList } from "./profiles";
import { strataProfilesList } from "./strataService";
import { supervisorStatus } from "./supervisor";

export type InitialPageId = "start" | "playground" | "engine-studio";

export interface InitialPageFacts {
  basaltProfiles: number;
  strataProfiles: number;
  llamaProfiles: number;
  runActive: boolean;
}

export function chooseInitialPage(facts: InitialPageFacts): InitialPageId {
  const profiles = facts.basaltProfiles + facts.strataProfiles + facts.llamaProfiles;
  return profiles === 0 && !facts.runActive ? "start" : "playground";
}

export async function resolveInitialPage(): Promise<InitialPageId> {
  if (!isTauriRuntime()) return "engine-studio";
  try {
    const [basalt, strata, llama, status] = await Promise.all([
      profilesList(),
      strataProfilesList(),
      llamaProfilesList(),
      supervisorStatus(),
    ]);
    return chooseInitialPage({
      basaltProfiles: basalt.length,
      strataProfiles: strata.length,
      llamaProfiles: llama.length,
      runActive: status.active === true,
    });
  } catch {
    return "engine-studio";
  }
}
