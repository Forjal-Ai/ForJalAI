/**
 * «Instrucciones de esta conversación» (T8, fase 1b): un botón junto al título,
 * igual en Sencillo y en Avanzado, que dice de un vistazo si las hay, y el
 * panel para leerlas y cambiarlas.
 *
 * Solo presentación: quien lo usa guarda (`onSave`) y conserva lo que está a
 * medio escribir (`edit`), así que cerrar el panel sin guardar no lo pierde.
 */
import { useEffect, useId, useRef, useState } from "react";
import { ScrollText } from "lucide-react";
import { Button } from "../../components";
import { numberFormat } from "../../i18n/format";
import { useI18n } from "../../i18n/I18nProvider";
import { useDismiss } from "../../lib/useDismiss";

/** Máximo que admite Rust (`MAX_INSTRUCTIONS_CHARS`, `storage/types.rs`). */
export const MAX_INSTRUCTIONS_CHARS = 4_000;

/** Caracteres como los cuenta Rust: un emoji es uno. */
const length = (text: string): number => [...text.trim()].length;

export interface InstructionsProps {
  /** Las que tiene la conversación; vacío = ninguna. */
  value: string;
  /** Lo que se está escribiendo; `null` = nada. */
  edit: string | null;
  onEdit: (text: string | null) => void;
  /** Las guarda. Rechaza con el motivo, ya en palabras. */
  onSave: (text: string) => Promise<void>;
  /** Ya hay mensajes: al cambiarlas, el modelo los vuelve a leer todos. */
  started: boolean;
  /** Ahora no se puede guardar (respuesta en marcha u otra operación). */
  waiting: boolean;
}

export function Instructions({ value, edit, onEdit, onSave, started, waiting }: InstructionsProps) {
  const { t: all, language } = useI18n();
  const t = all.chat.instructions;
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const panelId = useId();
  const root = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  useDismiss(open, root, toggle, () => setOpen(false));
  useEffect(() => {
    if (open) field.current?.focus();
  }, [open]);

  const text = edit ?? value;
  const used = length(text);
  const tooLong = used > MAX_INSTRUCTIONS_CHARS;
  const figure = numberFormat(language).format;

  const close = (): void => {
    setOpen(false);
    toggle.current?.focus();
  };
  const save = async (next: string): Promise<void> => {
    setSaving(true);
    setError(null);
    try {
      await onSave(next.trim());
      onEdit(null);
      close();
    } catch (rejection) {
      setError(rejection instanceof Error ? rejection.message : String(rejection));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="law-instructions" ref={root}>
      <button
        type="button"
        ref={toggle}
        className={`law-instructions__toggle${value === "" ? "" : " law-instructions__toggle--set"}`}
        aria-expanded={open}
        aria-controls={panelId}
        aria-label={value === "" ? t.none : t.some}
        title={t.title}
        onClick={() => {
          setError(null);
          setOpen((shown) => !shown);
        }}
      >
        <ScrollText size={15} aria-hidden="true" />
        <span className="law-instructions__label">{value === "" ? t.none : t.some}</span>
      </button>
      {open && (
        <div id={panelId} className="law-instructions__panel" role="dialog" aria-label={t.title}>
          <p className="law-instructions__title">{t.title}</p>
          <p className="law-instructions__hint">{t.hint}</p>
          <textarea
            ref={field}
            className="law-instructions__field"
            aria-label={t.title}
            aria-invalid={tooLong}
            placeholder={t.placeholder}
            rows={6}
            value={text}
            onChange={(event) => onEdit(event.target.value)}
          />
          <p
            className={`law-instructions__count${tooLong ? " law-instructions__count--over" : ""}`}
            role={tooLong ? "alert" : undefined}
          >
            {t.used(figure(used), figure(MAX_INSTRUCTIONS_CHARS))}
          </p>
          {started && <p className="law-instructions__hint">{t.rereads}</p>}
          {error !== null && (
            <p className="law-workspace__error" role="alert">
              {error}
            </p>
          )}
          <div className="law-instructions__actions">
            {value !== "" && (
              <Button
                size="sm"
                variant="ghost"
                className="law-instructions__remove"
                disabled={waiting || saving}
                onClick={() => void save("")}
              >
                {t.remove}
              </Button>
            )}
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                onEdit(null);
                setError(null);
                close();
              }}
            >
              {all.common.cancel}
            </Button>
            <Button
              size="sm"
              variant="primary"
              disabled={waiting || saving || tooLong}
              onClick={() => void save(text)}
            >
              {all.common.save}
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}
