import { llamaProfileCheck } from "../../lib/llamaService";
import { pathsCheck, type ValidationIssueDto } from "../../lib/profiles";
import { strataProfileCheck } from "../../lib/strataService";
import type { KnownProfile } from "./useKnownProfiles";

/** Comprobación en disco de los archivos de un perfil, según su motor. */
export async function profileIssues({
  basalt,
  strata,
  llama,
}: KnownProfile): Promise<ValidationIssueDto[]> {
  if (basalt !== null) return pathsCheck(basalt);
  if (strata !== null) {
    return (await strataProfileCheck(strata.installRoot, strata.runConfig, strata.tuning)).issues;
  }
  if (llama !== null) return (await llamaProfileCheck(llama.exePath, llama.modelPath, llama.tuning)).issues;
  return [];
}
