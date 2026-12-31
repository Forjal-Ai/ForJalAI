import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  icon?: ReactNode;
  iconPosition?: "left" | "right";
}

/** Botón base del sistema visual. */
export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  (
    {
      variant = "secondary",
      size = "md",
      icon,
      iconPosition = "left",
      className,
      children,
      type = "button",
      ...rest
    },
    ref,
  ) => {
    const classes = [
      "law-button",
      `law-button--${variant}`,
      `law-button--${size}`,
      icon !== undefined && children === undefined ? "law-button--icon-only" : "",
      className ?? "",
    ]
      .filter(Boolean)
      .join(" ");

    return (
      <button ref={ref} type={type} className={classes} {...rest}>
        {icon !== undefined && iconPosition === "left" && (
          <span className="law-button__icon">{icon}</span>
        )}
        {children}
        {icon !== undefined && iconPosition === "right" && (
          <span className="law-button__icon">{icon}</span>
        )}
      </button>
    );
  },
);

Button.displayName = "Button";
