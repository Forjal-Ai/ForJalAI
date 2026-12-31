import { useId } from "react";

export interface ToggleProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  description?: string;
  disabled?: boolean;
}

/** Interruptor accesible (role="switch"). */
export function Toggle({
  checked,
  onChange,
  label,
  description,
  disabled = false,
}: ToggleProps) {
  const labelId = useId();
  const descId = useId();

  return (
    <div className="law-toggle">
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-labelledby={labelId}
        aria-describedby={description !== undefined ? descId : undefined}
        disabled={disabled}
        className="law-toggle__switch"
        onClick={() => onChange(!checked)}
      >
        <span className="law-toggle__thumb" />
      </button>
      <div className="law-toggle__text">
        <span id={labelId} className="law-toggle__label">
          {label}
        </span>
        {description !== undefined && (
          <span id={descId} className="law-toggle__description">
            {description}
          </span>
        )}
      </div>
    </div>
  );
}
