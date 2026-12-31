/**
 * «Guardar conversación…» (T8, fase 1b). Rust lee la conversación, pregunta
 * dónde guardarla (diálogo nativo) y escribe el Markdown; aquí solo salen los
 * textos, en el idioma de la interfaz.
 */
import { invoke } from "@tauri-apps/api/core";
import type { I18n } from "../i18n";
import { ContractShapeError } from "./contractError";

/** Dónde ha quedado, o `null` si se canceló. */
export async function exportConversation(
  conversationId: string,
  i18n: I18n,
): Promise<string | null> {
  const path = await invoke("protected_conversation_export", {
    request: { conversationId, ...i18n.t.chat.file },
  });
  if (path !== null && typeof path !== "string") throw new ContractShapeError("conversationFile");
  return path;
}
