/**
 * Asistente — paso 3 (Strata): propuesta local SOLO con lo documentado
 * (decisión 73) + creación de perfil NUEVO y arranque gestionado. En
 * avanzado, nombre, contexto, puerto y tarjetas son editables.
 */

import { CircleAlert, Info, Play } from "lucide-react";
import { Badge, Button } from "../../../../components";
import { useI18n } from "../../../../i18n/I18nProvider";
import { formatInteger } from "../../../../i18n/format";
import {
  STRATA_CONTEXT_MAX_TOKENS,
  STRATA_CONTEXT_MIN_TOKENS,
} from "../../../../lib/strataGuided";
import { uiText } from "../../../../lib/uiText";
import { NumberField } from "../../field-helpers";
import { certaintyVariant } from "../labels";
import type { GuidedLaunch } from "../useGuidedLaunch";
import type { StrataModels } from "./useStrataModels";
import type { StrataProposalState } from "./useStrataProposal";

/**
 * Control de edición de la propuesta (solo modo avanzado): nombre,
 * contexto y puerto son editables; el modelo y el acceso solo tienen lo
 * documentado. La validación definitiva la hace el backend al crear el
 * perfil (un perfil inválido nunca se escribe).
 */
function StrataFieldEditor({
  field,
  strata,
  proposal,
}: {
  field: string;
  strata: StrataModels;
  proposal: StrataProposalState;
}) {
  const i18n = useI18n();
  const t = i18n.t.guided;
  switch (field) {
    case "name":
      return (
        <label className="law-profiles__field">
          <span className="law-profiles__field-label">{t.profileName}</span>
          <input
            className="law-profiles__input"
            value={proposal.proposedName ?? ""}
            onChange={(event) => proposal.setProfileName(event.target.value)}
          />
        </label>
      );
    case "context":
      return (
        <NumberField
          label={t.contextTokens}
          hint={t.contextHint(
            formatInteger(STRATA_CONTEXT_MIN_TOKENS, i18n.language),
            formatInteger(STRATA_CONTEXT_MAX_TOKENS, i18n.language),
          )}
          value={proposal.contextTokens}
          onCommit={(next) => proposal.setContextTokens(next)}
        />
      );
    case "port":
      return (
        <NumberField
          label={t.port}
          hint={t.portHint}
          value={proposal.port}
          onCommit={(next) => proposal.setPort(next)}
        />
      );
    case "cards": {
      // Elección de tarjetas (modo avanzado). La recomendación del plan se
      // sigue salvo anulación explícita; la anulación se aplica al lanzar:
      // si difiere de las tarjetas QUE ESCRIBE la run config, se reescribe
      // con el comando documentado de Strata (sin volver a descargar).
      const row = strata.strataChoice?.row;
      if (row === null || row === undefined) return null;
      if (row.cardPlan.gpuIndex === null) {
        return (
          <p className="law-engine__hint">
            <Info size={14} aria-hidden="true" />{" "}
            {/* Con una AMD no hay qué elegir: la tarjeta la pone Strata (T11). */}
            {row.cardPlan.gpuName === null
              ? t.noReadableVram
              : uiText(row.cardPlan.reason, i18n)}
          </p>
        );
      }
      const effectiveMode =
        proposal.cardsOverride ?? (row.cardPlan.mode === "single" ? "single" : "all");
      return (
        <div className="law-profiles__field">
          <label className="law-guided__option">
            <input
              type="radio"
              name="strata-proposal-cards"
              checked={effectiveMode === "single"}
              onChange={() => proposal.setCardsOverride("single")}
            />
            <span>
              {t.oneCard}
              {row.cardPlan.gpuName !== null ? ` (${row.cardPlan.gpuName})` : ""}{" "}
              <small>{t.mainCard}</small>
            </span>
          </label>
          <label className="law-guided__option">
            <input
              type="radio"
              name="strata-proposal-cards"
              checked={effectiveMode === "all"}
              onChange={() => proposal.setCardsOverride("all")}
            />
            <span>
              {t.allCards} <small>{t.installerSplits}</small>
            </span>
          </label>
          <p className="law-engine__hint">{uiText(row.cardPlan.reason, i18n)}</p>
        </div>
      );
    }
    default:
      // model y access: solo lo documentado; no hay control de edición.
      return null;
  }
}

export interface StrataProposalProps {
  simple: boolean;
  strata: StrataModels;
  proposal: StrataProposalState;
  launch: GuidedLaunch;
  onBack: () => void;
}

export function StrataProposal({ simple, strata, proposal, launch, onBack }: StrataProposalProps) {
  const built = proposal.proposal;
  const doesNotFit = strata.doesNotFit;
  const {
    launching,
    confirmError,
    createdStrataProfile,
    overrideConfirmed,
    setOverrideConfirmed,
    strataCardsApplying,
  } = launch;
  const t = useI18n().t.guided;

  return (
    <div className="law-guided__step">
      {built === null ? (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.choiceUnusable}
        </p>
      ) : (
        <>
          {simple ? (
            <ul className="law-guided__simple">
              {built.simpleLines.map((line, index) => (
                <li key={index}>{line}</li>
              ))}
            </ul>
          ) : (
            <ul className="law-guided__entries">
              {built.entries.map((entry) => (
                <li key={entry.field} className="law-guided__entry">
                  <div className="law-guided__entry-head">
                    <span className="law-guided__entry-label">{entry.label}</span>
                    <Badge variant={certaintyVariant(entry.certainty)}>
                      {t.certainty[entry.certainty]}
                    </Badge>
                    <span className="law-guided__entry-value">{entry.value}</span>
                  </div>
                  <p className="law-guided__entry-explanation">{entry.explanation}</p>
                  <p className="law-guided__entry-evidence">{t.source(entry.evidence)}</p>
                  <StrataFieldEditor field={entry.field} strata={strata} proposal={proposal} />
                </li>
              ))}
            </ul>
          )}

          {strata.fitUnverified && (
            <p className="law-engine__hint">
              <Info size={14} aria-hidden="true" />
              {simple
                ? t.fitUnverifiedSimple
                : t.fitUnverifiedAdvanced}
            </p>
          )}

          {confirmError !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" />
              {t.createFailed(confirmError)}
            </p>
          )}

          {/* Si CLARAMENTE no cabe, el modo sencillo NO ofrece «Crear y
              arrancar»; el avanzado exige confirmación explícita. */}
          {doesNotFit && simple && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" /> {t.doesNotFitStrata}
            </p>
          )}
          {doesNotFit && !simple && (
            <label className="law-guided__option">
              <input
                type="checkbox"
                checked={overrideConfirmed}
                onChange={(event) => setOverrideConfirmed(event.target.checked)}
              />
              <span>{t.overrideConfirm}</span>
            </label>
          )}

          <div className="law-guided__buttons">
            {(!doesNotFit || !simple) && (
              <Button
                variant="primary"
                size="sm"
                disabled={launching || (doesNotFit && !overrideConfirmed)}
                onClick={() => void launch.launch()}
                icon={<Play size={14} aria-hidden="true" />}
              >
                {launching
                  ? strataCardsApplying
                    ? t.applyingCards
                    : createdStrataProfile === null
                      ? t.creatingStarting
                      : t.starting
                  : createdStrataProfile === null
                    ? t.createStart
                    : t.start}
              </Button>
            )}
            <Button variant="ghost" size="sm" disabled={launching} onClick={onBack}>
              {t.back}
            </Button>
          </div>
          {launching && strataCardsApplying && (
            <p className="law-engine__hint" role="status">
              <Info size={14} aria-hidden="true" /> {t.cardsOnlyRewrite}
            </p>
          )}
          {createdStrataProfile !== null && (
            <p className="law-engine__hint">{t.createdStrata(createdStrataProfile.profile.name)}</p>
          )}
        </>
      )}
    </div>
  );
}
