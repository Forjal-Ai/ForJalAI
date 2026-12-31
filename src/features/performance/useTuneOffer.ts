/**
 * Ofrecer «Afinar» al acabar de instalar un modelo (T12): lleva a Pruebas de velocidad con esa
 * configuración ya elegida. No empieza nada: allí se dice lo que tarda y se pulsa.
 */
import { useKeptState } from "../../lib/keptState";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import type { PageId } from "../../pages";
import { TUNE_PROFILE_KEY } from "./TuneUpCard";

/** `undefined` = ese motor todavía no se puede afinar. */
export function useTuneOffer(
  engineId: string | undefined,
  navigate: (id: PageId) => void,
  leave: () => void,
): (() => void) | undefined {
  const { status } = useSupervisorStatus();
  const [, choose] = useKeptState<string | null>(TUNE_PROFILE_KEY, null);
  if (engineId !== "llama-cpp") return undefined;
  return () => {
    // Lo que se acaba de instalar es lo que está en marcha.
    if (status?.profileId != null) choose(status.profileId);
    leave();
    navigate("benchmark");
  };
}
