/** El modelo que está cargado y lo que le cabe; `null` = ninguno, o no lo dice. */
import { useMemo } from "react";
import { useManagedEngineStatus } from "../../lib/managedEngineStatus";
import type { Room } from "./facts";

export function useRoom(): Room | null {
  const { result } = useManagedEngineStatus();
  const loaded = result?.models.find(
    ({ status, contextTokens }) => status === "loaded" && contextTokens !== null,
  );
  const [model, tokens] = [loaded?.id ?? null, loaded?.contextTokens ?? null];
  return useMemo(
    () => (model === null || tokens === null ? null : { model, tokens }),
    [model, tokens],
  );
}
