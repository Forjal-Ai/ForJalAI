import {
  cloneElement,
  isValidElement,
  useId,
  useState,
  type CSSProperties,
  type ReactElement,
  type SyntheticEvent,
} from "react";

export interface TooltipProps {
  /** Contenido del tooltip. */
  content: string;
  /** Elemento disparador; debe aceptar props aria-*. */
  children: ReactElement;
  /**
   * Dónde sale la burbuja. «top» (por defecto): encima, dentro del flujo.
   * «right» (T3b): a la derecha, con posición fija calculada desde el
   * disparador, para que una columna con desplazamiento propio (el menú
   * plegado) no la recorte.
   */
  placement?: "top" | "right";
}

/** Separación entre el disparador y la burbuja lateral (px). */
const SIDE_GAP_PX = 8;

/** Tooltip accesible: se muestra al pasar el ratón o al recibir foco. */
export function Tooltip({ content, children, placement = "top" }: TooltipProps) {
  const id = useId();
  const [visible, setVisible] = useState(false);
  const [position, setPosition] = useState<CSSProperties | undefined>(undefined);

  if (!isValidElement(children)) return children;

  const show = (event: SyntheticEvent<Element>) => {
    if (placement === "right") {
      const rect = event.currentTarget.getBoundingClientRect();
      setPosition({ left: rect.right + SIDE_GAP_PX, top: rect.top + rect.height / 2 });
    }
    setVisible(true);
  };
  const hide = () => setVisible(false);

  const trigger = cloneElement(children as ReactElement<Record<string, unknown>>, {
    "aria-describedby": id,
    onMouseEnter: show,
    onMouseLeave: hide,
    onFocus: show,
    onBlur: hide,
  });

  return (
    <span className="law-tooltip">
      {trigger}
      <span
        id={id}
        role="tooltip"
        className={`law-tooltip__bubble${placement === "right" ? " law-tooltip__bubble--right" : ""}${
          visible ? " law-tooltip__bubble--visible" : ""
        }`}
        style={placement === "right" ? position : undefined}
      >
        {content}
      </span>
    </span>
  );
}
