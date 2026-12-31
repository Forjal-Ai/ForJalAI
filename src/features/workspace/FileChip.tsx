/**
 * La ficha de un archivo que ha leído ForJalAI (T13): qué es, cuánto tiene y, al pulsarla, lo
 * que se ha leído. Es la misma en el cuadro de escribir y en la pregunta enviada.
 */
import { useState, type ReactNode } from "react";
import {
  FileArchive,
  FileSpreadsheet,
  FileText,
  LoaderCircle,
  Presentation,
  TriangleAlert,
  X,
} from "lucide-react";
import { useI18n } from "../../i18n/I18nProvider";
import type { FileDto, ReadProgress } from "../../lib/attachments";
import { fileSize, fileWarnings, progressText, type DraftFile } from "./files";
import { FileView } from "./FileView";
import { Shot } from "./Shot";
import "./files.css";

const ICONS: Readonly<Record<string, typeof FileText>> = {
  sheet: FileSpreadsheet,
  slides: Presentation,
  zip: FileArchive,
};

/** Un archivo ya leído. */
export function FileChip({
  file,
  conversationId,
  children,
}: {
  file: FileDto;
  /** De qué conversación es; `null` = de una que aún no existe. */
  conversationId: string | null;
  /** Lo que va al final de la ficha: el botón de quitarlo. */
  children?: ReactNode;
}) {
  const i18n = useI18n();
  const [open, setOpen] = useState(false);
  const Icon = ICONS[file.format] ?? FileText;
  const size = fileSize(file, i18n);
  const warnings = fileWarnings(file, i18n);
  return (
    <span className="law-attach__chip law-file">
      <button
        type="button"
        className="law-file__open"
        aria-label={[i18n.t.files.open(file.name), size, ...warnings].filter(Boolean).join(". ")}
        aria-haspopup="dialog"
        title={[file.name, ...warnings].join("\n")}
        onClick={() => setOpen(true)}
      >
        <Icon size={14} className="law-file__icon" aria-hidden="true" />
        <span className="law-attach__name">{file.name}</span>
        {size !== "" && <span className="law-attach__size">{size}</span>}
        {warnings.length > 0 && (
          <TriangleAlert size={13} className="law-file__warning" aria-hidden="true" />
        )}
      </button>
      {children}
      {open && (
        <FileView file={file} conversationId={conversationId} onClose={() => setOpen(false)} />
      )}
    </span>
  );
}

/** Uno del borrador, leyéndose o ya leído, con su botón para quitarlo. Una imagen se ve en
 *  pequeño (`Shot`). */
export function DraftFileChip({
  file,
  progress,
  conversationId,
  locked,
  onRemove,
}: {
  file: DraftFile;
  progress: ReadProgress | null;
  /** La conversación en la que se escribe: al cambiar una pregunta, sus archivos son de ella. */
  conversationId: string | null;
  locked: boolean;
  onRemove: () => void;
}) {
  const i18n = useI18n();
  const reading = file.state === "reading";
  const name = reading ? file.name : file.attachment.name;
  const label = reading ? i18n.t.files.stop(name) : i18n.t.chat.removeAttachment(name);
  const remove = (
    <button
      type="button"
      className="law-attach__remove"
      aria-label={label}
      title={i18n.t.chat.removeTitle}
      disabled={locked}
      onClick={onRemove}
    >
      <X size={12} aria-hidden="true" />
    </button>
  );
  if (!reading) {
    return file.attachment.kind === "image" ? (
      <Shot image={file.attachment} conversationId={conversationId} blob={file.picture?.shown}>
        {remove}
      </Shot>
    ) : (
      <FileChip file={file.attachment} conversationId={conversationId}>
        {remove}
      </FileChip>
    );
  }
  const fraction =
    progress === null || progress.total === 0 ? null : progress.done / progress.total;
  return (
    <span className="law-attach__chip law-file law-file--reading" role="status">
      <LoaderCircle size={14} className="law-steps__spin" aria-hidden="true" />
      <span className="law-attach__name" title={name}>
        {name}
      </span>
      <span className="law-attach__size">{progressText(progress, i18n)}</span>
      {remove}
      {fraction !== null && (
        <span className="law-file__bar" aria-hidden="true">
          <span style={{ transform: `scaleX(${fraction})` }} />
        </span>
      )}
    </span>
  );
}
