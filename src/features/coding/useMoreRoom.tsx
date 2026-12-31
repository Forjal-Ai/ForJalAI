/**
 * Más sitio para programar (T8, fase 2c). Con poco contexto se avisa y se deja
 * preguntar igual; si se pide, se calcula el mayor que cabe en el equipo, con la
 * misma cuenta que «Proponer reparto».
 *
 * La cuenta necesita la memoria libre sin el modelo, así que lo para. Por eso son
 * dos pasos: calcular, y decidir con la cifra y su coste a la vista.
 */
import { useEffect, type ReactNode } from "react";
import { Gauge, LoaderCircle } from "lucide-react";
import { Button } from "../../components";
import { errorText } from "../../lib/contractError";
import { useKeptState } from "../../lib/keptState";
import { llamaProfilesList, llamaProfilesUpdate, type LlamaProfileDto } from "../../lib/llamaService";
import { notifyProfilesChanged } from "../../lib/profiles";
import { contextPropose, type ContextProposalDto } from "../../lib/projects";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import type { KnownProfile } from "../engine-studio/useKnownProfiles";
import { choiceOf, type ModelChoice } from "../workspace/useModelSwitch";

/** Con menos, un proyecto mediano no cabe: seis lecturas de las grandes. */
export const ENOUGH_TOKENS = 16_384;
/** Lo que ocupa una línea de código, más o menos: 400 líneas, unos 5.000 tokens;
 *  y solo tres cuartas partes del contexto son para leer. */
const TOKENS_PER_LINE = 13;

type Work =
  | { readonly phase: "measuring" }
  | { readonly phase: "offer"; readonly proposal: NonNullable<ContextProposalDto["proposed"]> }
  | { readonly phase: "none" }
  /** El perfil ya no es el que se midió. */
  | { readonly phase: "changed" }
  | { readonly phase: "failed"; readonly error: unknown };

interface Kept {
  readonly choice: ModelChoice;
  readonly profile: LlamaProfileDto;
  readonly before: number;
  readonly work: Work;
}

/** ¿Arrancarían igual? El nombre no cuenta. */
function sameEngine(one: LlamaProfileDto, other: LlamaProfileDto): boolean {
  const facts = ({ exePath, modelPath, tuning }: LlamaProfileDto) =>
    JSON.stringify([exePath, modelPath, Object.entries(tuning ?? {}).sort()]);
  return facts(one) === facts(other);
}

export function useMoreRoom({
  enabled,
  technical,
  contextTokens,
  current,
  blocked,
  use,
  openEngines,
}: {
  enabled: boolean;
  technical: boolean;
  /** El del modelo cargado; `null` si no hay ninguno listo. */
  contextTokens: number | null;
  current: KnownProfile | null;
  /** Hay una respuesta en marcha o se está cambiando de modelo. */
  blocked: boolean;
  use: (choice: ModelChoice) => Promise<void>;
  openEngines: () => void;
}): {
  /** El modelo está parado por esto: lo demás no tiene que ofrecer cargarlo. */
  readonly holding: boolean;
  readonly notices: ReactNode;
} {
  const i18n = useI18n();
  const t = i18n.t.coding;
  const { command } = useSupervisorStatus();
  const [kept, setKept] = useKeptState<Kept | null>("coding.moreRoom", null);
  const count = (value: number) => numberFormat(i18n.language).format(value);
  // Ya hay un modelo listo, cargado desde otro sitio: no queda nada que decidir.
  const settled =
    kept !== null &&
    contextTokens !== null &&
    kept.work.phase !== "measuring" &&
    kept.work.phase !== "failed";
  useEffect(() => {
    if (settled) setKept(null);
  }, [settled, setKept]);
  if (!enabled) return { holding: false, notices: null };

  const measure = async (known: KnownProfile, profile: LlamaProfileDto, before: number) => {
    const base = { choice: choiceOf(known), profile, before };
    setKept({ ...base, work: { phase: "measuring" } });
    let work: Work;
    try {
      await command("stop", "");
      const { proposed } = await contextPropose(
        profile.exePath,
        profile.modelPath,
        profile.tuning ?? {},
      );
      work = proposed === null ? { phase: "none" } : { phase: "offer", proposal: proposed };
    } catch (error) {
      work = { phase: "failed", error };
    }
    setKept({ ...base, work });
  };
  const load = (choice: ModelChoice) => {
    setKept(null);
    void use(choice);
  };
  const apply = async (from: Kept, proposal: NonNullable<ContextProposalDto["proposed"]>) => {
    try {
      // El perfil, como está ahora: se ha podido cambiar en Motores.
      const now = (await llamaProfilesList())
        .map(({ profile }) => profile)
        .find(({ id }) => id === from.profile.id);
      if (now === undefined || !sameEngine(now, from.profile)) {
        setKept({ ...from, work: { phase: "changed" } });
        return;
      }
      await llamaProfilesUpdate({ ...now, tuning: proposal.tuning });
      notifyProfilesChanged();
    } catch (error) {
      setKept({ ...from, work: { phase: "failed", error } });
      return;
    }
    load(from.choice);
  };

  if (kept !== null && !settled) {
    const { work, choice } = kept;
    const back = (label: string) => (
      <Button size="sm" onClick={() => load(choice)}>
        {label}
      </Button>
    );
    const notices = (
      <div className="law-chat__notice" role="status">
        {work.phase === "measuring" ? (
          <LoaderCircle size={16} className="law-chat__notice-icon law-steps__spin" aria-hidden="true" />
        ) : (
          <Gauge size={16} className="law-chat__notice-icon" aria-hidden="true" />
        )}
        <span>
          {work.phase === "measuring"
            ? t.measuring
            : work.phase === "none"
              ? t.noLarger
              : work.phase === "changed"
                ? t.profileChanged
                : work.phase === "failed"
                ? t.measureFailed(errorText(work.error, i18n))
                : [
                    technical
                      ? t.largerTechnical(count(work.proposal.contextTokens))
                      : t.larger(count(Math.round(work.proposal.contextTokens / kept.before))),
                    ...(work.proposal.eightBits ? [t.eightBits] : []),
                  ].join(" ")}
        </span>
        {work.phase !== "measuring" && (
          <span className="law-chat__notice-actions">
            {work.phase === "offer" ? (
              <>
                <Button
                  size="sm"
                  variant="primary"
                  onClick={() => void apply(kept, work.proposal)}
                >
                  {work.proposal.eightBits ? t.applyEightBits : t.apply}
                </Button>
                {back(t.leave)}
              </>
            ) : (
              back(t.reload)
            )}
          </span>
        )}
      </div>
    );
    return { holding: true, notices };
  }

  const profile = current?.llama ?? null;
  const small = contextTokens !== null && contextTokens < ENOUGH_TOKENS;
  const fourBits = contextTokens !== null && profile?.tuning?.kv === "q4_0";
  return {
    holding: false,
    notices: (
      <>
        {small && (
          <div className="law-chat__notice" role="note">
            <Gauge size={16} className="law-chat__notice-icon" aria-hidden="true" />
            <span>
              {technical && `${t.smallTechnical(count(contextTokens))} `}
              {t.small(count(Math.round(contextTokens / TOKENS_PER_LINE / 100) * 100))}
            </span>
            {current !== null && profile !== null && (
              <span className="law-chat__notice-actions">
                <Button
                  size="sm"
                  title={t.measureHint}
                  disabled={blocked}
                  onClick={() => void measure(current, profile, contextTokens)}
                >
                  {t.measure}
                </Button>
              </span>
            )}
          </div>
        )}
        {fourBits && (
          <div className="law-chat__notice" role="note">
            <span>{t.fourBits}</span>
            <span className="law-chat__notice-actions">
              <Button size="sm" onClick={openEngines}>
                {t.engines}
              </Button>
            </span>
          </div>
        )}
      </>
    ),
  };
}
