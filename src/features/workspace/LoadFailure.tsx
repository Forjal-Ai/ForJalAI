/** Un modelo que no se ha podido cargar, o que se ha parado solo: por qué, y
 *  qué se puede hacer sin salir del chat (T6, fase 5d). O que va a ir muy
 *  despacio: se pregunta antes de cargarlo (decisión 199). */
import { useState } from "react";
import { AppWindow, CircleAlert, Hourglass, X } from "lucide-react";
import { Button } from "../../components";
import { useT } from "../../i18n/I18nProvider";
import { acceptSlowStart } from "../../lib/slowStart";
import { MakeRoom } from "../system/MakeRoom";
import type { ModelChoice, ModelFailure } from "./useModelSwitch";

export interface LoadFailureProps {
  failure: ModelFailure;
  /** Avanzado: de una parada, también cómo acabó el proceso. */
  technical: boolean;
  onUse: (choice: ModelChoice) => void;
  onChoose: () => void;
  onDismiss: () => void;
}

export function LoadFailure({ failure, technical, onUse, onChoose, onDismiss }: LoadFailureProps) {
  const { chat, common, system } = useT();
  const [making, setMaking] = useState(false);
  const t = chat.models;
  const { choice, previous, died, message, shortage, slow } = failure;
  const asks = slow !== null;
  const Icon = asks ? Hourglass : CircleAlert;
  const said = died
    ? t.died(choice.model, technical ? message : null)
    : (asks ? t.notYet : t.failed)(choice.model, message);
  const again = () => {
    if (asks) acceptSlowStart(slow);
    onUse(choice);
  };
  const notice = (
    <div className={`law-chat__notice law-chat__notice--${asks ? "asks" : "failed"}`} role="alert">
      <Icon size={16} className="law-chat__notice-icon" aria-hidden="true" />
      <span>{said}</span>
      <span className="law-chat__notice-actions">
        <Button size="sm" onClick={again}>
          {asks ? common.startAnyway : died ? t.load(choice.model) : common.retry}
        </Button>
        {shortage !== null && !making && (
          <Button size="sm" icon={<AppWindow size={14} aria-hidden="true" />} onClick={() => setMaking(true)}>
            {system.makeRoom.title}
          </Button>
        )}
        {previous !== null && (
          <Button size="sm" onClick={() => onUse(previous)}>
            {t.backTo(previous.model)}
          </Button>
        )}
        <Button size="sm" variant="ghost" onClick={onChoose}>
          {t.chooseOther}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          aria-label={common.close}
          title={common.close}
          onClick={onDismiss}
          icon={<X size={14} aria-hidden="true" />}
        />
      </span>
    </div>
  );
  if (shortage === null || !making) return notice;
  return (
    <>
      {notice}
      <div className="law-chat__notice law-chat__room">
        <MakeRoom shortage={shortage} />
      </div>
    </>
  );
}
