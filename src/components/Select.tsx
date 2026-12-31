import { useId, type SelectHTMLAttributes } from "react";

export interface SelectOption {
  value: string;
  label: string;
}

export interface SelectProps
  extends Omit<SelectHTMLAttributes<HTMLSelectElement>, "onChange"> {
  label: string;
  options: SelectOption[];
  value: string;
  onValueChange: (value: string) => void;
}

/** Select nativo accesible con etiqueta asociada. */
export function Select({
  label,
  options,
  value,
  onValueChange,
  className,
  ...rest
}: SelectProps) {
  const id = useId();

  return (
    <div className={`law-select${className ? ` ${className}` : ""}`}>
      <label className="law-select__label" htmlFor={id}>
        {label}
      </label>
      <select
        id={id}
        className="law-select__control"
        value={value}
        onChange={(e) => onValueChange(e.target.value)}
        {...rest}
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
    </div>
  );
}
