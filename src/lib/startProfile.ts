/**
 * Arranca un perfil guardado, sea del motor que sea, y publica la respuesta
 * del backend. Devuelve el número de ese arranque, si se sabe. Los rechazos se
 * propagan a quien lo pide.
 */
import type { LastLaunch } from "./lastLaunch";
import { llamaServiceStart, type StartOptions } from "./llamaService";
import { strataServiceStart } from "./strataService";
import type { SupervisorStatusState } from "./supervisorStatus";

export async function startProfile(
  target: LastLaunch,
  supervisor: Pick<SupervisorStatusState, "command" | "publish">,
  /** Solo cambian algo con llama.cpp. */
  options: StartOptions = {},
): Promise<number | null> {
  if (target.engine === "basalt") {
    await supervisor.command("start", target.profileId);
    return null;
  }
  const status =
    target.engine === "strata"
      ? await strataServiceStart(target.profileId)
      : await llamaServiceStart(target.profileId, options);
  supervisor.publish(status);
  return status.generation;
}
