/**
 * Paginación sencilla de listas largas de Avanzado (T1.8: catálogo de
 * versiones y su evaluación de compatibilidad, 10 por página). Sin datos
 * propios: recorta la lista que recibe y la página vuelve a la primera
 * cuando cambia `resetKey` (p. ej. otro motor).
 */

import { useEffect, useState } from "react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";

export const PAGE_SIZE = 10;

export interface Paged<T> {
  rows: T[];
  page: number;
  pageCount: number;
  total: number;
  setPage: (page: number) => void;
}

export function usePaged<T>(all: readonly T[], resetKey: string, pageSize = PAGE_SIZE): Paged<T> {
  const [page, setPage] = useState(0);
  useEffect(() => {
    setPage(0);
  }, [resetKey]);
  const pageCount = Math.max(1, Math.ceil(all.length / pageSize));
  const current = Math.min(page, pageCount - 1);
  return {
    rows: all.slice(current * pageSize, current * pageSize + pageSize),
    page: current,
    pageCount,
    total: all.length,
    setPage,
  };
}

export interface PagerProps {
  paged: Paged<unknown>;
  /** Qué se cuenta, en plural (p. ej. «versiones»). */
  noun: string;
  pageSize?: number;
}

/** Controles de página; no se pinta si todo cabe en una página. */
export function Pager({ paged, noun, pageSize = PAGE_SIZE }: PagerProps) {
  const t = useI18n().t.engines;
  if (paged.pageCount <= 1) return null;
  const first = paged.page * pageSize + 1;
  const last = Math.min(paged.total, first + pageSize - 1);
  return (
    <nav className="law-pager" aria-label={t.pagesOf(noun)}>
      <Button
        variant="secondary"
        size="sm"
        disabled={paged.page === 0}
        onClick={() => paged.setPage(paged.page - 1)}
      >
        {t.previous}
      </Button>
      <span className="law-pager__status" role="status">
        {t.pageStatus(first, last, paged.total, noun, paged.page + 1, paged.pageCount)}
      </span>
      <Button
        variant="secondary"
        size="sm"
        disabled={paged.page >= paged.pageCount - 1}
        onClick={() => paged.setPage(paged.page + 1)}
      >
        {t.next}
      </Button>
    </nav>
  );
}
