import type { ReactNode } from "react";

export interface PageHeaderProps {
  /** Solo si dice algo que no diga ya la cabecera de la app (el nombre de la
   *  sección está siempre ahí). */
  title?: string;
  description?: string;
  actions?: ReactNode;
}

/** Cabecera de página dentro del área de contenido. */
export function PageHeader({ title, description, actions }: PageHeaderProps) {
  return (
    <header className="law-page-header">
      <div className="law-page-header__heading">
        {title !== undefined && <h2 className="law-page-header__title">{title}</h2>}
        {description !== undefined && (
          <p className="law-page-header__description">{description}</p>
        )}
      </div>
      {actions !== undefined && (
        <div className="law-page-header__actions">{actions}</div>
      )}
    </header>
  );
}
