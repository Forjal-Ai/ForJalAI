/** Antes de arrancar un modelo que va a ir muy despacio: por qué, y arrancarlo igual (decisión 199). */
import type { ReactNode } from "react";
import { Hourglass } from "lucide-react";
import { Button } from "../../components";
import { useT } from "../../i18n/I18nProvider";
import { acceptSlowStart, type SlowStart } from "../../lib/slowStart";
import { MakeRoomOffer } from "../system/MakeRoom";

export interface SlowStartAskProps {
  slow: SlowStart;
  /** Por qué, ya en su idioma. */
  reason: string;
  /** Memoria que habría que liberar para ir sin apuros, en bytes; `null` = no es eso. */
  shortage: number | null;
  busy: boolean;
  onAnyway: () => void;
  /** Lo demás que se puede hacer. */
  children?: ReactNode;
}

export function SlowStartAsk({ slow, reason, shortage, busy, onAnyway, children }: SlowStartAskProps) {
  const { common } = useT();
  return (
    <div className="law-supervisor__confirm" role="alert">
      <p className="law-slow-start__why">
        <Hourglass size={16} aria-hidden="true" />
        <span>{reason}</span>
      </p>
      <div className="law-guided__buttons">
        <Button
          size="sm"
          disabled={busy}
          onClick={() => {
            acceptSlowStart(slow);
            onAnyway();
          }}
        >
          {common.startAnyway}
        </Button>
        {children}
        {/* La última: al abrirse ocupa todo el ancho, debajo. */}
        <MakeRoomOffer shortage={shortage} />
      </div>
    </div>
  );
}
