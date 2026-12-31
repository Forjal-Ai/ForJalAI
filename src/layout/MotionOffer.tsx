/**
 * Con las animaciones apagadas en el sistema —en Windows, muchos equipos de
 * juego las quitan por rendimiento—, ForJalAI no enseñaría ninguna sin que nadie
 * sepa por qué. Se pregunta una vez; lo que se responda se cambia en Ajustes.
 */
import { Button } from "../components";
import { useT } from "../i18n/I18nProvider";
import { usePreferences } from "../lib/preferences";

export function MotionOffer() {
  const { animations, animationsAsked, systemReducedMotion, setAnimations } = usePreferences();
  const t = useT().settings;
  if (!systemReducedMotion || animations !== "system" || animationsAsked) return null;
  return (
    <aside className="law-offer" aria-label={t.motionOffer}>
      <strong>{t.motionOffer}</strong>
      <p>{t.motionOfferText}</p>
      <div className="law-offer__actions">
        <Button size="sm" variant="primary" onClick={() => setAnimations("on")}>
          {t.motionOfferYes}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setAnimations("system")}>
          {t.motionOfferNo}
        </Button>
      </div>
    </aside>
  );
}
