/**
 * Botón «Copiar» reutilizable del chat (T3): mensaje, bloque de código y
 * enlace. Copia el texto EXACTO recibido por props; declara el resultado
 * («Copiado» / «No se pudo copiar») y vuelve al reposo a los 2 s.
 */

import { useEffect, useRef, useState } from "react";
import { Check, Copy } from "lucide-react";
import { useT } from "../../i18n/I18nProvider";

export const COPY_RESET_MS = 2000;

export interface CopyButtonProps {
  text: string;
  /** Nombre accesible (p. ej. «Copiar código»). */
  ariaLabel: string;
  /** Texto visible en reposo; `null` = solo icono; sin dar, «Copiar». */
  label?: string | null;
  className?: string;
}

export function CopyButton({ text, ariaLabel, label, className }: CopyButtonProps) {
  const t = useT().chat;
  const [state, setState] = useState<"idle" | "done" | "fail">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) clearTimeout(timer.current);
    },
    [],
  );

  const copy = async (): Promise<void> => {
    let next: "done" | "fail";
    try {
      await navigator.clipboard.writeText(text);
      next = "done";
    } catch {
      next = "fail";
    }
    setState(next);
    if (timer.current !== null) clearTimeout(timer.current);
    timer.current = setTimeout(() => setState("idle"), COPY_RESET_MS);
  };

  const status = state === "done" ? t.copied : state === "fail" ? t.copyFailed : null;
  const visible = status ?? (label === undefined ? t.copy : label);

  return (
    <button
      type="button"
      className={`law-copy${className === undefined ? "" : ` ${className}`}`}
      onClick={() => void copy()}
      aria-label={ariaLabel}
      title={status ?? ariaLabel}
    >
      {state === "done" ? (
        <Check size={14} aria-hidden="true" />
      ) : (
        <Copy size={14} aria-hidden="true" />
      )}
      {visible !== null && <span className="law-copy__label">{visible}</span>}
    </button>
  );
}
