/**
 * «Tu motor» (T10, fase 2): en el Chat y en Programar, solo mientras no hay ninguno en marcha.
 * Qué modelo se cargaría, con qué motor y cuánto suele tardar. Antes estaba en Motores, donde
 * se confundía con los perfiles.
 *
 * Si el motor no es para la tarjeta de este equipo, lo dice aquí y se cambia aquí (T11).
 */
import { Cpu, Play } from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { engineWithVersion } from "../../lib/engineDisplay";
import { guidedEngineLabel } from "../../lib/strataGuided";
import { EngineSwapNotice } from "../engine-studio/EngineSwapNotice";
import { useEngineInstall } from "../engine-studio/hooks/useEngineInstall";
import { useEnginePrepare } from "../engine-studio/hooks/useEnginePrepare";
import { useEngineSwap } from "../engine-studio/useEngineSwap";
import type { KnownProfile } from "../engine-studio/useKnownProfiles";
import { formatDuration } from "./details";

export function YourEngine({
  profile,
  others,
  usualMs,
  onStart,
  onChoose,
}: {
  /** El último que se usó, o el único; `null` = hay varios y ninguno se ha usado. */
  profile: KnownProfile | null;
  /** Hay más entre los que elegir. */
  others: boolean;
  /** Lo que suele tardar en estar listo, si se ha visto. */
  usualMs: number | null;
  onStart: () => void;
  onChoose: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.chat;
  const { models } = t;
  const swap = useEngineSwap({
    enabled: profile !== null,
    installer: useEngineInstall(),
    preparer: useEnginePrepare({ displayName: guidedEngineLabel }),
    // Lo que se quería era usarlo.
    onSwapped: onStart,
  });
  const fit = swap.fitOf(profile?.engine ?? null);
  const details =
    profile === null
      ? []
      : [
          engineWithVersion(guidedEngineLabel(profile.engine), profile.engineVersion),
          ...(usualMs === null ? [] : [models.usually(formatDuration(usualMs, i18n.language))]),
        ];
  return (
    <section className="law-chat__motor" aria-label={t.yourEngine}>
      <span className="law-chat__motor-icon" aria-hidden="true">
        <Cpu size={20} />
      </span>
      <div className="law-chat__motor-text">
        <span className="law-chat__motor-title">
          {t.yourEngine} · {models.idle}
        </span>
        <span className="law-chat__motor-model" title={profile?.model}>
          {profile?.model ?? models.unloaded}
        </span>
        {details.length > 0 && <span className="law-chat__motor-detail">{details.join(" · ")}</span>}
      </div>
      <div className="law-chat__motor-actions">
        {profile !== null && fit === null && (
          <Button
            size="sm"
            variant="primary"
            aria-label={models.load(profile.model)}
            onClick={onStart}
          >
            <Play size={14} aria-hidden="true" />
            {models.start}
          </Button>
        )}
        {(profile === null || others) && (
          <Button size="sm" onClick={onChoose}>
            {profile === null ? models.choose : models.chooseOther}
          </Button>
        )}
      </div>
      {profile !== null && (
        <EngineSwapNotice swap={swap} fit={fit}>
          {/* Sin el que le falta, Strata no arranca. */}
          {fit?.problem !== "missing" && (
            <Button size="sm" aria-label={models.load(profile.model)} onClick={onStart}>
              <Play size={14} aria-hidden="true" />
              {fit?.problem === "unused" ? i18n.t.engines.cardFit.startAnyway : models.start}
            </Button>
          )}
        </EngineSwapNotice>
      )}
    </section>
  );
}
