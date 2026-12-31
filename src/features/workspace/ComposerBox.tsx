/**
 * Cuadro de escritura del chat: avisos, adjuntos, texto y la barra con el
 * motor, el modelo y «Enviar»/«Detener». Solo presentación: qué se puede hacer
 * y por qué lo decide `Workspace`.
 */
import type { ClipboardEvent, KeyboardEvent, MouseEvent, ReactNode, RefObject } from "react";
import { ArrowUp, Clock, FileText, Paperclip, Square, X } from "lucide-react";
import { Badge, Button, type BadgeVariant } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { ReadProgress } from "../../lib/attachments";
import type { Slash } from "../skills/useSlash";
import { formatSize } from "./attachments";
import { DraftFileChip } from "./FileChip";
import type { DraftFile } from "./files";
import type { Draft } from "./useDrafts";

export interface ComposerBoxProps {
  inputRef: RefObject<HTMLTextAreaElement | null>;
  /** El que abre la ventana para elegir archivos. */
  fileInputRef: RefObject<HTMLInputElement | null>;
  draft: Draft;
  placeholder: string;
  /** Se puede escribir, aunque quizá aún no enviar. */
  writable: boolean;
  /** Se está creando la conversación de este texto: se ve, pero no se toca. */
  locked: boolean;
  onText: (text: string) => void;
  onKeyDown: (event: KeyboardEvent<HTMLTextAreaElement>) => void;
  onPaste: (event: ClipboardEvent<HTMLTextAreaElement>) => void;
  attach: {
    enabled: boolean;
    title: string;
    label: string;
    onFiles: (files: readonly File[]) => void;
    onRemove: (id: string) => void;
    /** Los que lee Rust: cómo va cada uno, quitarlo, y de qué conversación son. */
    progress: ReadonlyMap<string, ReadProgress>;
    onRemoveFile: (file: DraftFile) => void;
    conversationId: string | null;
    /** «Adjuntos: 3 KB de 24 KB»; `null` en Sencillo. */
    budget: string | null;
  };
  /** Habilidades (T9, fase 1b): las que se llaman en esta pregunta, y la lista que
   *  sale al escribir `/`. */
  chips?: ReactNode;
  slash?: Slash;
  /** Avisos encima del cuadro (motor, conversación llena, errores…). */
  notices: ReactNode;
  status: {
    label: string;
    variant: BadgeVariant;
    engine: string | null;
    model: string | null;
    detail: string | null;
  };
  /** Se está cargando un modelo: parte del tiempo que suele tardar (0–1), o
   *  `null` si aún no se ha visto cuánto tarda. */
  loading: { fraction: number | null } | null;
  /** Menú del modelo: se abre pulsando en cualquier punto del chip. */
  menu: ReactNode;
  /** Si el motor sirve varios modelos, el selector. */
  tools: ReactNode;
  canSend: boolean;
  sendLabel: string;
  onSend: () => void;
  /** Hay una respuesta en curso, o un envío que espera al modelo: ese botón en
   *  lugar de «Enviar». */
  stop: { label: string; waiting?: boolean; run: () => void } | null;
  /** La respuesta espera a que el usuario conteste, que puede tardar: nadie trabaja, y nada se
   *  mueve. */
  paused?: boolean;
}

const isShot = (file: DraftFile): boolean =>
  file.state === "ready" && file.attachment.kind === "image";

/** «Enviar» y «Detener» ocupan el mismo sitio: el segundo clic de un doble clic
 *  no corta lo que el primero acaba de enviar (ni envía al detener). */
const firstClick = (run: () => void) => (event: MouseEvent) => {
  if (event.detail < 2) run();
};

export function ComposerBox(props: ComposerBoxProps) {
  const { draft, attach, status, stop, slash, fileInputRef } = props;
  const { t: all, language } = useI18n();
  const t = all.chat;
  const round = stop === null ? "send" : stop.waiting === true ? "wait" : "stop";
  const chip = (file: DraftFile) => (
    <li key={file.ticket}>
      <DraftFileChip
        file={file}
        progress={attach.progress.get(file.ticket) ?? null}
        conversationId={attach.conversationId}
        locked={props.locked}
        onRemove={() => attach.onRemoveFile(file)}
      />
    </li>
  );
  // Las imágenes, en su propia fila, debajo de los archivos.
  const shots = draft.files.filter(isShot);
  const files = draft.files.filter((file) => !isShot(file));

  return (
    <section className="law-chat__composer" aria-label={t.composerLabel}>
      {props.notices}
      <div className="law-workspace__composer" aria-busy={props.locked || undefined}>
        {props.loading !== null && (
          <span
            className={`law-chat__loading${props.loading.fraction === null ? " law-chat__loading--open" : ""}`}
            aria-hidden="true"
          >
            <span style={{ transform: `scaleX(${props.loading.fraction ?? 1})` }} />
          </span>
        )}
        {round === "stop" && props.paused !== true && (
          <span className="law-chat__live" aria-hidden="true">
            <span />
          </span>
        )}
        {draft.attachments.length + draft.files.length > 0 && (
          <div className="law-attach">
            {files.length + draft.attachments.length > 0 && (
              <ul className="law-attach__list" aria-label={t.attachmentsLabel}>
                {files.map(chip)}
                {draft.attachments.map((item) => (
                  <li key={item.id} className="law-attach__chip">
                    <FileText size={14} aria-hidden="true" />
                    <span className="law-attach__name" title={item.name}>
                      {item.name}
                    </span>
                    <span className="law-attach__size">{formatSize(item.sizeBytes, language)}</span>
                    <button
                      type="button"
                      className="law-attach__remove"
                      aria-label={t.removeAttachment(item.name)}
                      title={t.removeTitle}
                      disabled={props.locked}
                      onClick={() => attach.onRemove(item.id)}
                    >
                      <X size={12} aria-hidden="true" />
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {shots.length > 0 && (
              <ul className="law-attach__list" aria-label={all.files.picture.sent}>
                {shots.map(chip)}
              </ul>
            )}
            {attach.budget !== null && draft.attachments.length > 0 && (
              <span className="law-attach__budget">{attach.budget}</span>
            )}
          </div>
        )}
        {draft.notices.length > 0 && (
          <div className="law-attach__notices" role="alert">
            {draft.notices.map((notice) => (
              <p key={notice}>{notice}</p>
            ))}
          </div>
        )}
        {slash?.menu}
        {props.chips}
        <textarea
          {...slash?.aria}
          ref={props.inputRef}
          className="law-workspace__composer-textarea"
          aria-label={t.messageLabel}
          rows={2}
          placeholder={props.placeholder}
          value={draft.text}
          disabled={!props.writable}
          readOnly={props.locked}
          onChange={(event) => {
            slash?.onCaret(event.target.selectionStart);
            props.onText(event.target.value);
          }}
          onSelect={(event) => slash?.onCaret(event.currentTarget.selectionStart)}
          onKeyDown={props.onKeyDown}
          onPaste={props.onPaste}
        />
        <div className="law-chat__composer-bar">
          <button
            type="button"
            className="law-attach__add"
            aria-label={attach.label}
            title={attach.title}
            disabled={!attach.enabled}
            onClick={() => fileInputRef.current?.click()}
          >
            <Paperclip size={18} aria-hidden="true" />
          </button>
          <input
            ref={fileInputRef}
            type="file"
            multiple
            hidden
            tabIndex={-1}
            aria-hidden="true"
            className="law-attach__input"
            onChange={(event) => {
              attach.onFiles(Array.from(event.target.files ?? []));
              event.target.value = "";
            }}
          />
          {/* T0.I6-A — Indicación contextual (situación real del motor/ruta;
              sin porcentajes inventados) + T3: motor y modelo activos en el
              mismo chip; T3b: en modo técnico, con la versión del motor y el
              id exacto del modelo. */}
          <div className="law-chat__engine">
            <p
              className="law-workspace__composer-context law-chat__chip"
              role="status"
              aria-label={t.chatStatus}
            >
              <Badge variant={status.variant} dot>
                {status.label}
              </Badge>
              {status.engine !== null && (
                <span className="law-chat__chip-engine">{status.engine}</span>
              )}
              {status.model !== null && (
                <span className="law-chat__chip-model" title={status.model}>
                  {status.model}
                </span>
              )}
              {status.detail !== null && (
                <span className="law-workspace__composer-context-detail">{status.detail}</span>
              )}
            </p>
            {props.menu}
          </div>
          {props.tools}
          <span className="law-chat__composer-send">
            <Button
              variant={stop === null ? "primary" : "secondary"}
              className="law-chat__round"
              data-state={round}
              aria-label={stop?.label ?? props.sendLabel}
              title={stop?.label ?? props.sendLabel}
              disabled={stop === null && !props.canSend}
              onClick={firstClick(stop?.run ?? props.onSend)}
            >
              {round === "stop" && props.paused !== true && (
                <span className="law-chat__round-ring" aria-hidden="true" />
              )}
              <ArrowUp className="law-chat__round-send" size={18} strokeWidth={2.4} aria-hidden="true" />
              <Square
                className="law-chat__round-stop"
                size={12}
                fill="currentColor"
                aria-hidden="true"
              />
              <Clock className="law-chat__round-wait" size={16} aria-hidden="true" />
            </Button>
          </span>
        </div>
      </div>
    </section>
  );
}
