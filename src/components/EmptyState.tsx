import type { ReactNode } from "react";

export interface EmptyStateProps {
  icon?: ReactNode;
  title: string;
  description?: string;
  action?: ReactNode;
}

/** Estado vacío o informativo a pantalla completa dentro de un área. */
export function EmptyState({ icon, title, description, action }: EmptyStateProps) {
  return (
    <div className="law-empty-state">
      {icon !== undefined && (
        <span className="law-empty-state__icon" aria-hidden="true">
          {icon}
        </span>
      )}
      <h3 className="law-empty-state__title">{title}</h3>
      {description !== undefined && (
        <p className="law-empty-state__description">{description}</p>
      )}
      {action !== undefined && <div className="law-empty-state__action">{action}</div>}
    </div>
  );
}
