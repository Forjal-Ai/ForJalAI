/**
 * «Compactar» (T10, fase 2): el modelo resume la conversación cuando lo pide el usuario.
 * Mientras tanto no se puede preguntar, y se puede parar.
 */
import { useCallback, useState } from "react";
import {
  conversationCompact,
  conversationCompactStop,
  conversationSummaryRemove,
} from "../../lib/compaction";
import type { WorkingDto } from "../../lib/inference";
import type { ConversationController } from "../../lib/inferenceController";
import type { I18n } from "../../i18n";
import { workingText } from "../coding/stepText";
import { rejectionReason } from "./plainText";

export interface Compaction {
  /** Cómo va, en la conversación en la que se ha pedido; `null` = no se está resumiendo. */
  readonly running: { readonly conversationId: string; readonly text: string } | null;
  readonly error: string | null;
  start: (conversationId: string) => void;
  stop: () => void;
  remove: (conversationId: string, messageId: string) => Promise<void>;
}

export function useCompaction(
  controller: ConversationController,
  profileId: string | null,
  model: string | null,
  i18n: I18n,
): Compaction {
  const [running, setRunning] = useState<{
    conversationId: string;
    working: WorkingDto;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const start = useCallback(
    (conversationId: string) => {
      if (profileId === null) return;
      const tell = (working: WorkingDto) => setRunning({ conversationId, working });
      tell({ stage: "summarizing", done: 0, total: 0 });
      setError(null);
      const messages = controller.messagesToSend(conversationId);
      conversationCompact({ conversationId, profileId, model, messages }, tell)
        .then((summary) => controller.setSummary(conversationId, summary.messageId, summary))
        .catch((reason: unknown) => {
          const stopped = (reason as { code?: unknown } | null)?.code === "cancelled";
          setError(stopped ? null : rejectionReason(reason, i18n));
        })
        .finally(() => setRunning(null));
    },
    [controller, profileId, model, i18n],
  );
  const stop = useCallback(() => void conversationCompactStop(), []);
  const remove = useCallback(
    async (conversationId: string, messageId: string) => {
      await conversationSummaryRemove(messageId);
      controller.setSummary(conversationId, messageId, null);
    },
    [controller],
  );
  return {
    running:
      running === null
        ? null
        : {
            conversationId: running.conversationId,
            text: workingText(running.working, i18n),
          },
    error,
    start,
    stop,
    remove,
  };
}
