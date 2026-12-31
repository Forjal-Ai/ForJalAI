/**
 * Conversación nueva (T3b, fase 3): logo, «¿En qué te ayudo hoy?», quién
 * responde y la promesa de privacidad. Las sugerencias van aparte
 * (`ChatSuggestions`), debajo del cuadro de escritura centrado: rellenan el
 * cuadro y nunca envían solas.
 *
 * «Tus conversaciones se quedan en tu equipo» y no «Todo se queda en tu
 * equipo»: la app sí sale a Internet para el catálogo y las descargas de
 * modelos (decisión de la fase 3 de T3b).
 */
import {
  Bug,
  Code2,
  FileText,
  Gamepad2,
  Globe,
  Lightbulb,
  Mail,
  Paperclip,
  Play,
  Search,
  type LucideIcon,
} from "lucide-react";
import { ForjalLogo } from "../../brand/ForjalLogo";
import type { Messages } from "../../i18n";
import { useT } from "../../i18n/I18nProvider";
import { es } from "../../i18n/es";

// Textos en español (los textos viven en el diccionario desde la fase 4a;
// estos nombres se conservan para las pruebas).
export const WELCOME_TITLE = es.chat.welcomeTitle;
export const PRIVACY_LINE = es.chat.privacyLine;

/** Sugerencias: el texto con el que se rellena el cuadro (sin enviar). */
export const CHAT_SUGGESTIONS = es.chat.suggestions;
/** Su icono, en el mismo orden que el diccionario. */
const SUGGESTION_ICONS: readonly LucideIcon[] = [Lightbulb, FileText, Mail, Code2];
const CODING_ICONS: readonly LucideIcon[] = [Lightbulb, Play, Bug, Search];
const EMPTY_ICONS: readonly LucideIcon[] = [Globe, Code2, Gamepad2, FileText];

/** De qué es la conversación nueva: del Chat, de un proyecto o de uno sin nada todavía. */
export type WelcomeKind = "chat" | "project" | "emptyProject";

/** Lo que se dice en cada una. */
function wordsOf(kind: WelcomeKind, { chat, coding }: Messages) {
  switch (kind) {
    case "chat":
      return { ...chat, welcomeLine: chat.privacyLine, icons: SUGGESTION_ICONS };
    case "project":
      return { ...coding, icons: CODING_ICONS };
    case "emptyProject":
      return { ...coding, ...coding.empty, icons: EMPTY_ICONS };
  }
}

export function ChatWelcome({
  modelName,
  kind = "chat",
}: {
  modelName: string | null;
  kind?: WelcomeKind;
}) {
  const all = useT();
  const { welcomeTitle, welcomeLine } = wordsOf(kind, all);
  return (
    <div className="law-welcome">
      <ForjalLogo size={56} />
      <h2 className="law-welcome__title law-spark-line">
        {welcomeTitle}
      </h2>
      <p className="law-welcome__line">
        {modelName !== null && (
          <>
            {all.chat.answeredBy} <strong className="law-welcome__model">{modelName}</strong> ·{" "}
          </>
        )}
        {welcomeLine}
      </p>
    </div>
  );
}

export function ChatSuggestions({
  disabled,
  onPick,
  onAttach,
  kind = "chat",
}: {
  kind?: WelcomeKind;
  disabled: boolean;
  onPick: (text: string) => void;
  /** Elegir archivos para preguntar por ellos (T13); sin esto, no se ofrece. */
  onAttach?: () => void;
}) {
  const t = useT();
  const { suggestions, suggestionsLabel, icons } = wordsOf(kind, t);
  return (
    <ul className="law-welcome__suggestions" aria-label={suggestionsLabel}>
      {suggestions.map((suggestion, index) => {
        const Icon = icons[index] ?? Lightbulb;
        return (
          <li key={suggestion.label}>
            <button
              type="button"
              className="law-welcome__suggestion"
              disabled={disabled}
              onClick={() => onPick(suggestion.text)}
            >
              <Icon size={16} aria-hidden="true" />
              {suggestion.label}
            </button>
          </li>
        );
      })}
      {onAttach !== undefined && (
        <li className="law-welcome__wide">
          <button
            type="button"
            className="law-welcome__suggestion"
            disabled={disabled}
            title={t.files.attachTitle}
            onClick={onAttach}
          >
            <Paperclip size={16} aria-hidden="true" />
            {t.files.ask}
          </button>
        </li>
      )}
    </ul>
  );
}
