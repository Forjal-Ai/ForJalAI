/**
 * Resumir una conversación (T10, fase 2; espejo de `protected/compaction.rs`). El modelo la
 * resume y desde entonces lee el resumen; los mensajes se quedan como estaban.
 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { ContractShapeError } from "./contractError";
import {
  isInferenceEvent,
  isSummary,
  type ChatMessageInputDto,
  type SummaryDto,
  type WorkingDto,
} from "./inference";

export interface CompactInput {
  conversationId: string;
  profileId: string;
  model: string | null;
  /** La conversación como se enviaría, sin ninguna pregunta nueva. */
  messages: ChatMessageInputDto[];
}

/** Contesta al acabar. Rechaza con `{ code, message }`: `cancelled` si se ha parado. */
export async function conversationCompact(
  input: CompactInput,
  onWorking: (working: WorkingDto) => void,
): Promise<SummaryDto> {
  const onEvent = new Channel<unknown>((event) => {
    if (isInferenceEvent(event) && event.type === "working" && event.working !== null) {
      onWorking(event.working);
    }
  });
  const answer: unknown = await invoke("conversation_compact", { input, onEvent });
  if (!isSummary(answer)) throw new ContractShapeError("summary");
  return answer;
}

export const conversationCompactStop = (): Promise<unknown> => invoke("conversation_compact_stop");

/** El modelo vuelve a leer esa parte entera, si le cabe. */
export const conversationSummaryRemove = (messageId: string): Promise<unknown> =>
  invoke("conversation_summary_remove", { messageId });
