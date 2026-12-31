import type { HTMLAttributes, ReactNode } from "react";

export type BadgeVariant =
  | "neutral"
  | "accent"
  | "success"
  | "warning"
  | "danger"
  | "info";

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  variant?: BadgeVariant;
  dot?: boolean;
  children: ReactNode;
}

/** Etiqueta compacta de estado o categoría. */
export function Badge({
  variant = "neutral",
  dot = false,
  className,
  children,
  ...rest
}: BadgeProps) {
  return (
    <span
      className={`law-badge law-badge--${variant}${className ? ` ${className}` : ""}`}
      {...rest}
    >
      {dot && <span className="law-badge__dot" aria-hidden="true" />}
      {children}
    </span>
  );
}
