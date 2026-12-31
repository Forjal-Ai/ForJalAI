import type { ReactNode } from "react";
import { useT } from "../i18n/I18nProvider";

export interface TableColumn<T> {
  key: string;
  header: ReactNode;
  render: (row: T) => ReactNode;
  align?: "left" | "center" | "right";
}

export interface TableProps<T> {
  columns: TableColumn<T>[];
  rows: T[];
  /** Clave estable por fila; si se omite se usa el índice. */
  rowKey?: (row: T, index: number) => string;
  /** Contenido alternativo cuando no hay filas. */
  emptyState?: ReactNode;
  caption?: string;
}

/** Tabla genérica tipada con estado vacío. */
export function Table<T>({
  columns,
  rows,
  rowKey,
  emptyState,
  caption,
}: TableProps<T>) {
  const t = useT();
  return (
    <div className="law-table-wrapper">
      <table className="law-table">
        {caption !== undefined && <caption className="law-table__caption">{caption}</caption>}
        <thead>
          <tr>
            {columns.map((column) => (
              <th
                key={column.key}
                scope="col"
                className={`law-table__th law-table__th--${column.align ?? "left"}`}
              >
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.length === 0 ? (
            <tr>
              <td className="law-table__empty" colSpan={columns.length}>
                {emptyState ?? t.engines.noData}
              </td>
            </tr>
          ) : (
            rows.map((row, index) => (
              <tr key={rowKey?.(row, index) ?? index}>
                {columns.map((column) => (
                  <td
                    key={column.key}
                    className={`law-table__td--${column.align ?? "left"}`}
                  >
                    {column.render(row)}
                  </td>
                ))}
              </tr>
            ))
          )}
        </tbody>
      </table>
    </div>
  );
}
