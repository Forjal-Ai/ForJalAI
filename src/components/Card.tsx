import type { HTMLAttributes, ReactNode } from "react";

export interface CardProps extends Omit<HTMLAttributes<HTMLDivElement>, "title"> {
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children?: ReactNode;
}

/** Contenedor de superficie con título opcional. */
export function Card({
  title,
  description,
  actions,
  className,
  children,
  ...rest
}: CardProps) {
  const hasHeader =
    title !== undefined || description !== undefined || actions !== undefined;

  return (
    <div className={`law-card${className ? ` ${className}` : ""}`} {...rest}>
      {hasHeader && (
        <div className="law-card__header">
          <div className="law-card__heading">
            {title !== undefined && (
              <h3 className="law-card__title">{title}</h3>
            )}
            {description !== undefined && (
              <p className="law-card__description">{description}</p>
            )}
          </div>
          {actions !== undefined && (
            <div className="law-card__actions">{actions}</div>
          )}
        </div>
      )}
      {children}
    </div>
  );
}
