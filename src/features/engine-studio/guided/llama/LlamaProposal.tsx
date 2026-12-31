/**
 * Asistente — paso 3 (llama.cpp): la configuración que propone ForJalAI. En
 * avanzado, su nombre, contexto y puerto son editables.
 */

import type { ReactNode } from "react";
import { CircleAlert, Info, Play } from "lucide-react";
import { Badge, Button } from "../../../../components";
import { useI18n } from "../../../../i18n/I18nProvider";
import { formatTokens } from "../../../../lib/engine";
import { uiText } from "../../../../lib/uiText";
import { modelTitle } from "../../../model-studio/ModelRow";
import { NumberField } from "../../field-helpers";
import { certaintyVariant } from "../labels";
import type { GuidedLaunch } from "../useGuidedLaunch";
import type { LlamaSetup } from "./useLlamaSetup";

interface Entry {
  field: string;
  label: string;
  certainty: "documented" | "estimated" | "prudentDefault" | "machineFact";
  value: string;
  explanation: string;
  evidence: string;
  editor?: ReactNode;
}

export interface LlamaProposalProps {
  simple: boolean;
  llama: LlamaSetup;
  launch: GuidedLaunch;
  onBack: () => void;
}

export function LlamaProposal({ simple, llama, launch, onBack }: LlamaProposalProps) {
  const i18n = useI18n();
  const t = i18n.t.guided;
  const l = t.llama;
  const { model, contextTokens, doesNotFit } = llama;
  const { launching, confirmError, overrideConfirmed, setOverrideConfirmed } = launch;

  if (model === null || llama.draft === null) {
    return (
      <div className="law-guided__step">
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.choiceUnusable}
        </p>
        <div className="law-guided__buttons">
          <Button variant="ghost" size="sm" onClick={onBack}>
            {t.back}
          </Button>
        </div>
      </div>
    );
  }

  const title = modelTitle(model, simple);
  const lines = [
    t.strata.present(title),
    ...(model.fit === null ? [] : [uiText(model.fit.reason, i18n)]),
    contextTokens === null ? t.contextAuto : t.conversations(formatTokens(contextTokens, i18n)),
    t.strata.localOnly,
  ];
  const entries: Entry[] = [
    {
      field: "name",
      label: t.profileName,
      certainty: "prudentDefault",
      value: llama.name,
      explanation: t.strata.nameExplanation,
      evidence: l.nameEvidence,
      editor: (
        <label className="law-profiles__field">
          <span className="law-profiles__field-label">{t.profileName}</span>
          <input
            className="law-profiles__input"
            value={llama.name}
            onChange={(event) => llama.setProfileName(event.target.value)}
          />
        </label>
      ),
    },
    {
      field: "model",
      label: t.strata.model,
      certainty: "machineFact",
      value: title,
      explanation: model.path,
      evidence: l.modelEvidence,
    },
    {
      field: "context",
      label: t.contextTokens,
      certainty: "estimated",
      value: contextTokens === null ? l.auto : formatTokens(contextTokens, i18n),
      explanation: contextTokens === null ? t.contextAuto : l.contextExplanation,
      evidence: l.contextEvidence,
      editor: contextTokens !== null && (
        <NumberField label={t.contextTokens} value={contextTokens} onCommit={llama.setContextTokens} />
      ),
    },
    {
      field: "port",
      label: t.port,
      certainty: "prudentDefault",
      value: String(llama.port),
      explanation: t.strata.portExplanation,
      evidence: t.strata.portEvidence,
      editor: <NumberField label={t.port} hint={t.portHint} value={llama.port} onCommit={llama.setPort} />,
    },
    {
      field: "access",
      label: t.strata.access,
      certainty: "prudentDefault",
      value: t.strata.accessValue,
      explanation: t.strata.localOnly,
      evidence: l.accessEvidence,
    },
  ];

  return (
    <div className="law-guided__step">
      {simple ? (
        <ul className="law-guided__simple">
          {lines.map((line, index) => (
            <li key={index}>{line}</li>
          ))}
        </ul>
      ) : (
        <ul className="law-guided__entries">
          {entries.map((entry) => (
            <li key={entry.field} className="law-guided__entry">
              <div className="law-guided__entry-head">
                <span className="law-guided__entry-label">{entry.label}</span>
                <Badge variant={certaintyVariant(entry.certainty)}>{t.certainty[entry.certainty]}</Badge>
                <span className="law-guided__entry-value">{entry.value}</span>
              </div>
              <p className="law-guided__entry-explanation">{entry.explanation}</p>
              <p className="law-guided__entry-evidence">{t.source(entry.evidence)}</p>
              {entry.editor}
            </li>
          ))}
        </ul>
      )}

      {llama.fitUnverified && (
        <p className="law-engine__hint">
          <Info size={14} aria-hidden="true" />
          {simple ? t.fitUnverifiedSimple : t.fitUnverifiedAdvanced}
        </p>
      )}
      {confirmError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.createFailed(confirmError)}
        </p>
      )}
      {/* Si claramente no cabe: el mismo criterio que con Basalt y Strata. */}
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
            {launching ? t.creatingStarting : t.createStart}
          </Button>
        )}
        <Button variant="ghost" size="sm" disabled={launching} onClick={onBack}>
          {t.back}
        </Button>
      </div>
    </div>
  );
}
