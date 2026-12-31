/**
 * El uso de algo en el último minuto, de 0 a 100 (T10, fase 2). La cifra de ahora va escrita
 * al lado: esto solo enseña cómo viene. Se redibuja con cada lectura y no se anima.
 */
import { RECENT_READINGS } from "./useSystemLive";

const WIDTH = 120;
const HEIGHT = 30;
/** Para que la línea no se corte arriba ni abajo. */
const EDGE = 1.5;

/** Los tramos seguidos: donde falta una lectura, la línea se parte. */
function stretches(values: readonly (number | null)[]): string[] {
  const from = RECENT_READINGS - values.length;
  const found: string[][] = [[]];
  values.forEach((value, index) => {
    if (value === null) {
      found.push([]);
      return;
    }
    const x = ((from + index) / (RECENT_READINGS - 1)) * WIDTH;
    const y = HEIGHT - EDGE - (Math.min(100, value) / 100) * (HEIGHT - 2 * EDGE);
    found[found.length - 1]!.push(`${x.toFixed(1)} ${y.toFixed(1)}`);
  });
  return found.filter((points) => points.length > 0).map((points) => points.join(" L "));
}

export function Spark({ values }: { values: readonly (number | null)[] }) {
  return (
    <svg
      className="law-spark"
      viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      {stretches(values).map((points, index) => {
        const [first, last] = [points.split(" ")[0], points.split(" L ").pop()!.split(" ")[0]];
        return (
          <g key={index}>
            <path className="law-spark__area" d={`M ${first} ${HEIGHT} L ${points} L ${last} ${HEIGHT} Z`} />
            <path className="law-spark__line" d={`M ${points} L ${points.split(" L ").pop()!}`} />
          </g>
        );
      })}
    </svg>
  );
}
