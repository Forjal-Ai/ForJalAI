/**
 * Sección plegable de Avanzado (T1.8). Plegada, su contenido NO se monta:
 * no escanea, no consulta y no sondea nada. El estado abierto/plegado lo
 * guarda quien la usa (`DiagnosisTab`, en Sistema).
 */

import { useId, type ReactNode } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { Badge } from "../../components";

export interface CollapsibleSectionProps {
  title: string;
  /** Frase corta bajo el título (qué hay dentro). */
  summary?: string;
  /** Etiqueta discreta junto al título (p. ej. «Solo Basalt»). */
  tag?: string;
  open: boolean;
  onToggle: () => void;
  children: ReactNode;
}

export function CollapsibleSection({
  title,
  summary,
  tag,
  open,
  onToggle,
  children,
}: CollapsibleSectionProps) {
  const bodyId = useId();
  return (
    <section className="law-section" aria-label={title}>
      <button
        type="button"
        className="law-section__toggle"
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={onToggle}
      >
        {open ? (
          <ChevronDown size={16} aria-hidden="true" />
        ) : (
          <ChevronRight size={16} aria-hidden="true" />
        )}
        <span className="law-section__title">{title}</span>
        {tag !== undefined && <Badge variant="neutral">{tag}</Badge>}
        {summary !== undefined && <span className="law-section__summary">{summary}</span>}
      </button>
      {open && (
        <div className="law-section__body" id={bodyId}>
          {children}
        </div>
      )}
    </section>
  );
}
