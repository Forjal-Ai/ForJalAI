/**
 * Las configuraciones guardadas, en el menú del modelo del chat (T6, fase 5d):
 * cuál está en marcha, con qué motor va cada una y a qué velocidad ha
 * respondido en este equipo. Solo presentación: el cambio es de `useModelSwitch`.
 */
import { useEffect, useState } from "react";
import { Check, Eye } from "lucide-react";
import { useI18n } from "../../i18n/I18nProvider";
import type { I18n } from "../../i18n";
import { engineWithVersion } from "../../lib/engineDisplay";
import { performanceReport, speedFigure, type GroupSpeedDto } from "../../lib/performance";
import { guidedEngineLabel } from "../../lib/strataGuided";
import type { KnownProfile } from "../engine-studio/useKnownProfiles";
import { speedWord } from "./speedWord";
import { choiceOf, type ModelChoice } from "./useModelSwitch";

type Speeds = ReadonlyMap<string, GroupSpeedDto | null>;

/** Velocidad medida de cada configuración. Una que ha servido a dos modelos
 *  (se editó) queda sin cifra: no se sabe de cuál sería. */
function useSpeeds(): Speeds {
  const [speeds, setSpeeds] = useState<Speeds>(new Map());
  useEffect(() => {
    let alive = true;
    performanceReport()
      .then((report) => {
        const found = new Map<string, GroupSpeedDto | null>();
        for (const profile of report.models.flatMap((model) => model.profiles)) {
          if (profile.id !== null) found.set(profile.id, found.has(profile.id) ? null : profile);
        }
        if (alive) setSpeeds(found);
      })
      // Sin cifras: los modelos salen igual, «sin medir».
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);
  return speeds;
}

function speedText(speed: GroupSpeedDto | null | undefined, technical: boolean, i18n: I18n): string {
  const t = i18n.t.chat.models;
  const figure = speed?.tokensPerSecond ?? null;
  if (figure === null) return t.unmeasured;
  if (technical) return `${speedFigure(figure, false, i18n.language)} tok/s`;
  return speed?.enough === true ? t.speed[speedWord(figure)] : t.unmeasured;
}

export interface ModelListProps {
  profiles: readonly KnownProfile[];
  settled: boolean;
  /** Configuración cargada. */
  currentId: string | null;
  /** Las que ven imágenes (T13), y si leen bien la letra pequeña. */
  seeing?: ReadonlyMap<string, boolean>;
  /** Por qué no se puede cambiar ahora; `null` si se puede. */
  blocked: string | null;
  technical: boolean;
  onUse: (choice: ModelChoice) => void;
}

export function ModelList({
  profiles,
  settled,
  currentId,
  seeing,
  blocked,
  technical,
  onUse,
}: ModelListProps) {
  const i18n = useI18n();
  const t = i18n.t.chat.models;
  const speeds = useSpeeds();
  if (profiles.length === 0) {
    return <span className="law-picker__note">{settled ? t.none : t.loading}</span>;
  }
  const names = profiles.map((profile) => profile.model);
  return (
    <>
      <span className="law-picker__title">{t.title}</span>
      {blocked !== null && <span className="law-picker__note">{blocked}</span>}
      <span className="law-picker" role="group" aria-label={t.title}>
        {profiles.map((profile) => {
          const loaded = profile.id === currentId;
          const repeated = names.filter((name) => name === profile.model).length > 1;
          const details = [
            // Dos del mismo modelo solo se distinguen por el nombre que les diste.
            repeated || technical ? profile.name : "",
            technical
              ? engineWithVersion(guidedEngineLabel(profile.engine), profile.engineVersion)
              : guidedEngineLabel(profile.engine),
            speedText(speeds.get(profile.id), technical, i18n),
          ];
          return (
            <button
              key={`${profile.engine}:${profile.id}`}
              type="button"
              className="law-picker__item"
              aria-current={loaded || undefined}
              disabled={blocked !== null || loaded}
              onClick={() => onUse(choiceOf(profile))}
            >
              <span className="law-picker__name" title={profile.model}>
                {profile.model}
              </span>
              <span className="law-picker__detail">
                {details.filter((part) => part !== "").join(" · ")}
                {seeing?.has(profile.id) === true && (
                  <span className="law-picker__sees">
                    <Eye size={12} aria-hidden="true" />
                    {seeing.get(profile.id) === true
                      ? i18n.t.files.picture.sees
                      : i18n.t.files.picture.seesLarge}
                  </span>
                )}
              </span>
              {loaded && (
                <span className="law-picker__current">
                  <Check size={14} aria-hidden="true" />
                  {t.current}
                </span>
              )}
            </button>
          );
        })}
      </span>
    </>
  );
}
