import { useEffect, useId, useState, type ReactNode } from "react";
import { FolderOpen } from "lucide-react";
import { Button } from "../../components";
import { filePickerSupported, pickPath, type PathPickerKind } from "../../lib/filePicker";
import { useI18n } from "../../i18n/I18nProvider";
import type { ValidationReportDto } from "../../lib/profiles";
import { ES, type I18n } from "../../i18n";
import { uiText } from "../../lib/uiText";

/**
 * Primitivas de formulario del Editor de perfiles.
 *
 * Los campos numéricos guardan el texto crudo del usuario y solo proponen un
 * número cuando el texto se parsea entero: así se puede teclear "-" o vaciar
 * el campo sin que el estado controlado introduzca valores fantasma.
 */
export function NumberField({
  label,
  value,
  onCommit,
  invalid,
  hint,
  readOnly,
}: {
  label: string;
  value: number;
  onCommit: (next: number) => void;
  invalid?: boolean;
  hint?: string;
  readOnly?: boolean;
}) {
  const [raw, setRaw] = useState(() => String(value));

  useEffect(() => {
    // Cambios externos (seleccionar otro perfil, reestablecer) reprimen el texto.
    setRaw((current) => {
      const parsed = Number.parseInt(current, 10);
      return Number.isNaN(parsed) || parsed !== value ? String(value) : current;
    });
  }, [value]);

  const commit = (text: string) => {
    setRaw(text);
    const trimmed = text.trim();
    if (trimmed.length > 0) {
      const parsed = Number.parseInt(trimmed, 10);
      if (!Number.isNaN(parsed)) onCommit(parsed);
    }
  };

  return (
    <label className="law-profiles__field">
      <span className="law-profiles__field-label">{label}</span>
      <input
        inputMode="numeric"
        value={raw}
        onChange={(event) => commit(event.target.value)}
        className={invalid ? "law-profiles__input law-profiles__input--invalid" : "law-profiles__input"}
        readOnly={readOnly}
      />
      {hint ? <small className="law-profiles__hint">{hint}</small> : null}
    </label>
  );
}

/**
 * Campos de listas de números (p. ej. GPU offload) sobre un array controlado.
 * Se editan como texto separado por comas; el array solo se actualiza si el
 * texto contiene exclusivamente números separados por comas.
 */
export function NumberListField({
  label,
  values,
  onCommit,
  invalid,
  readOnly,
}: {
  label: string;
  values: number[];
  onCommit: (next: number[]) => void;
  invalid?: boolean;
  readOnly?: boolean;
}) {
  const [raw, setRaw] = useState(() => values.join(", "));

  useEffect(() => {
    setRaw((current) => {
      const reparsed = current
        .split(",")
        .map((part) => Number.parseInt(part.trim(), 10))
        .filter((n) => !Number.isNaN(n));
      return sameNumberArray(reparsed, values) ? current : values.join(", ");
    });
  }, [values]);

  const commit = (text: string) => {
    setRaw(text);
    const parts = text.split(",").map((part) => part.trim()).filter((part) => part.length > 0);
    if (parts.length === 0) {
      onCommit([]);
      return;
    }
    const parsed = parts.map((part) => Number.parseInt(part, 10));
    if (parsed.every((n) => !Number.isNaN(n))) onCommit(parsed);
  };

  return (
    <label className="law-profiles__field">
      <span className="law-profiles__field-label">{label}</span>
      <input
        value={raw}
        onChange={(event) => commit(event.target.value)}
        placeholder="0, 1"
        className={invalid ? "law-profiles__input law-profiles__input--invalid" : "law-profiles__input"}
        readOnly={readOnly}
      />
    </label>
  );
}

function sameNumberArray(a: number[], b: number[]): boolean {
  return a.length === b.length && a.every((value, index) => value === b[index]);
}

/**
 * Campo de ruta de archivo con selector nativo (Fase 2.1E.1A). La edición
 * manual se conserva: el botón solo añade la comodidad del diálogo de Windows.
 * Cancelar el diálogo devuelve `null` y no toca el valor anterior. Los fallos
 * del diálogo se notifican por `onError` sin alterar el valor.
 */
export function PathField({
  label,
  value,
  onCommit,
  kind,
  placeholder,
  invalid,
  issue,
  trailing,
  onPicked,
  onError,
}: {
  label: string;
  value: string;
  onCommit: (next: string) => void;
  kind: PathPickerKind;
  placeholder?: string;
  invalid?: boolean;
  issue?: FieldIssue;
  /** Controles o explicaciones extra bajo el campo (p. ej. autodetección). */
  trailing?: ReactNode;
  /** Solo cuando la ruta llega del diálogo nativo, no al teclear. */
  onPicked?: (path: string) => void;
  onError?: (message: string) => void;
}) {
  const id = useId();
  const i18n = useI18n();
  const [picking, setPicking] = useState(false);

  const browse = async () => {
    setPicking(true);
    try {
      // El valor actual del campo sirve de punto de partida del diálogo:
      // Windows abre entonces en la carpeta de la ruta ya escrita (BUG-001).
      const picked = await pickPath(kind, value, i18n);
      // Cancelación: null → no se modifica nada.
      if (picked !== null) {
        onCommit(picked);
        onPicked?.(picked);
      }
    } catch {
      onError?.(i18n.t.engines.pickerFailedManual);
    } finally {
      setPicking(false);
    }
  };

  return (
    <div className="law-profiles__field law-profiles__field--wide">
      <label htmlFor={id} className="law-profiles__field-label">
        {label}
      </label>
      <div className="law-profiles__path-row">
        <input
          id={id}
          className={invalid ? "law-profiles__input law-profiles__input--invalid" : "law-profiles__input"}
          value={value}
          onChange={(event) => onCommit(event.target.value)}
          placeholder={placeholder}
          spellCheck={false}
        />
        {filePickerSupported() && (
          <Button
            variant="secondary"
            size="sm"
            icon={<FolderOpen size={14} aria-hidden="true" />}
            disabled={picking}
            onClick={() => void browse()}
          >
            {picking ? i18n.t.engines.opening : i18n.t.engines.browse}
          </Button>
        )}
      </div>
      {trailing}
      <FieldMsg issue={issue} />
    </div>
  );
}

export function FieldMsg({ issue }: { issue?: FieldIssue }) {
  if (issue === undefined) return null;
  return (
    <small
      className={
        issue.level === "error"
          ? "law-profiles__msg law-profiles__msg--error"
          : "law-profiles__msg law-profiles__msg--warning"
      }
      role={issue.level === "error" ? "alert" : undefined}
    >
      {issue.message}
    </small>
  );
}

export type FieldIssue = { level: "error" | "warning"; message: string };

/**
 * Los informes de Rust ya vienen indexados por el nombre del campo del DTO
 * (`exePath`, `gpuMode`, `kvResident`…), que coincide con las claves de la
 * UI, así que el mapa es directo. Un error siempre gana a un aviso.
 */
export function mapIssues(
  report: ValidationReportDto,
  i18n: I18n = ES,
): Record<string, FieldIssue> {
  const map: Record<string, FieldIssue> = {};
  for (const issue of report.issues) {
    const level: FieldIssue["level"] = issue.severity === "error" ? "error" : "warning";
    const existing = map[issue.field];
    if (!existing || level === "error") map[issue.field] = { level, message: uiText(issue.message, i18n) };
  }
  return map;
}

export function errorFor(issues: Record<string, FieldIssue>, path: string): string | undefined {
  const issue = issues[path];
  return issue && issue.level === "error" ? issue.message : undefined;
}

export function warningFor(issues: Record<string, FieldIssue>, path: string): string | undefined {
  const issue = issues[path];
  return issue && issue.level === "warning" ? issue.message : undefined;
}

export function hasError(issues: Record<string, FieldIssue>, paths: string[]): boolean {
  return paths.some((path) => issues[path]?.level === "error");
}

export function useDebounced<T>(value: T, delayMs: number): T {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = window.setTimeout(() => setDebounced(value), delayMs);
    return () => window.clearTimeout(timer);
  }, [value, delayMs]);
  return debounced;
}
