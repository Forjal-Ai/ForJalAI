/** Lo que comparten los bloques de Sistema › Ahora: una lectura, o por qué falta. */
import type { ReactNode } from "react";
import type { LucideIcon } from "lucide-react";
import { useI18n } from "../../i18n/I18nProvider";
import type { ReadingDto } from "../../lib/systemLive";
import { uiText } from "../../lib/uiText";

/** Por qué falta una lectura. */
export function Missing({ reading }: { reading: ReadingDto }) {
  const i18n = useI18n();
  return (
    <span className="law-live__none">
      {i18n.t.common.notAvailable}
      {reading.reason !== null && (
        <span className="law-live__reason">{uiText(reading.reason, i18n)}</span>
      )}
    </span>
  );
}

/** Una cosa del equipo dentro de su bloque: la tarjeta, la memoria, un disco. */
export function Device({
  title,
  name,
  icon: Icon,
  children,
}: {
  title: string;
  /** Cómo se llama ese aparato en concreto. */
  name?: string | null;
  icon: LucideIcon;
  children: ReactNode;
}) {
  return (
    <div className="law-device" role="group" aria-label={title}>
      <h4 className="law-device__head">
        <Icon size={16} aria-hidden="true" />
        {title}
        {name != null && <span title={name}>{name}</span>}
      </h4>
      {children}
    </div>
  );
}
