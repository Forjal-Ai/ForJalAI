import { useId } from "react";
import "./brand.css";

/**
 * Logo de ForJalAI (T3b). SVG en línea (sin recursos externos; compatible con
 * la CSP). Sus colores son los de la marca y no siguen el tema: es la única
 * excepción a la regla «todos los colores en tokens.css» (la prueba
 * `tokens.test.ts` admite solo `src/brand/`). El rojo de las chispas es la
 * única excepción a la regla de color con significado.
 *
 * - `size` > 32 px: logo completo, con borde y chispas con un brillo de neón
 *   suave. Al aparecer, el martillo golpea una vez y saltan (sin movimiento si
 *   está reducido).
 * - `size` ≤ 32 px: versión pequeña, sin chispas ni borde, legible a 16 px.
 */
export interface ForjalLogoProps {
  /** Lado en píxeles. */
  size?: number;
  /**
   * Nombre accesible. Sin él, el logo es decorativo (`aria-hidden`): úsalo
   * así cuando va junto al wordmark o a un texto que ya dice «ForJalAI».
   */
  title?: string;
  className?: string;
}

/** A partir de este lado (incluido hacia abajo) se usa la versión pequeña. */
export const FORJAL_SMALL_MAX = 32;

const SPARKS = (
  <>
    <path d="M86 50 L88 56 L94 58 L88 60 L86 66 L84 60 L78 58 L84 56Z" fill="#ff3b3b" />
    <path
      d="M78 40 L79.3 44 L83 45.3 L79.3 46.6 L78 50.6 L76.7 46.6 L73 45.3 L76.7 44Z"
      fill="#ff3b3b"
    />
  </>
);

export function ForjalLogo({ size = 28, title, className }: ForjalLogoProps) {
  const small = size <= FORJAL_SMALL_MAX;
  // Identificador válido dentro de `url(#…)` (useId puede traer «:» u otros signos).
  const glowId = `law-forjal-glow-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const a11y = title
    ? ({ role: "img", "aria-label": title } as const)
    : ({ "aria-hidden": true, focusable: "false" } as const);

  return (
    <svg
      className={`law-logo${small ? " law-logo--small" : ""}${className ? ` ${className}` : ""}`}
      viewBox="0 0 100 100"
      width={size}
      height={size}
      data-variant={small ? "small" : "full"}
      {...a11y}
    >
      <rect width="100" height="100" rx="24" fill="#0b0b0c" />
      {!small && (
        <rect
          x="1"
          y="1"
          width="98"
          height="98"
          rx="23"
          fill="none"
          stroke="#fff"
          strokeOpacity=".12"
          strokeWidth="2"
        />
      )}
      <path
        d="M14 68 H70 L86 62 V70 Q76 75 66 77 V79 H58 L60 84 H70 V90 H32 V84 H42 L44 79 H36 V77 Q22 75 14 68Z"
        fill="#f2f2f3"
      />
      {/* Aparte del giro del dibujo: el CSS sustituiría a `transform`. */}
      <g className={small ? undefined : "law-logo__hammer"}>
        <g transform="rotate(18 50 62)">
          <rect x="46" y="14" width="8" height="28" rx="2" fill="#8a8a92" />
          <rect x="44" y="8" width="12" height="7" rx="2" fill="#f2f2f3" />
          <path d="M31 40 H69 L73 44 V58 L69 62 H31 L27 58 V44Z" fill="#f2f2f3" />
          <path d="M31 46 H69 V56 H31Z" fill="#bdbdc4" />
        </g>
      </g>
      {!small && (
        <>
          <defs>
            <filter id={glowId} x="-50%" y="-50%" width="200%" height="200%">
              <feGaussianBlur stdDeviation="2.2" />
            </filter>
          </defs>
          {/* Brillo: copia desenfocada de las chispas, detrás de ellas. */}
          <g className="law-logo__glow" filter={`url(#${glowId})`}>
            {SPARKS}
          </g>
          <g className="spark law-logo__spark">{SPARKS}</g>
        </>
      )}
    </svg>
  );
}

/** El nombre, para ir junto al logo. */
export function ForjalWordmark({ className }: { className?: string }) {
  return <span className={`law-wordmark${className ? ` ${className}` : ""}`}>ForJalAI</span>;
}
