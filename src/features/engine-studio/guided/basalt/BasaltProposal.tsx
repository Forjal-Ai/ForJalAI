/**
 * Asistente — paso 3 (Basalt): sugerencia (`guided_setup_suggest`) con
 * frases llanas en sencillo y explicación/certeza/evidencia por valor en
 * avanzado (con su editor); «Crear y arrancar» crea un perfil NUEVO
 * (`guided_setup_confirm`, nunca sobrescribe) y lo lanza por el supervisor.
 */

import { CircleAlert, Info, Play, RotateCcw } from "lucide-react";
import { Badge, Button, Select, Table, Toggle } from "../../../../components";
import {
  formatModelSize,
  guidedSetupErrorSimpleMessage,
} from "../../../../lib/guidedSetup";
import { uiText } from "../../../../lib/uiText";
import type { EngineProfileDto } from "../../../../lib/profiles";
import { NumberField, NumberListField } from "../../field-helpers";
import {
  gpuKindOptions,
  gpuModeOptions,
  kvOptions,
  pleIoOptions,
  certaintyVariant,
} from "../labels";
import type { GuidedLaunch } from "../useGuidedLaunch";
import type { BasaltSetup } from "./useBasaltSetup";
import { useI18n } from "../../../../i18n/I18nProvider";
import { formatInteger } from "../../../../i18n/format";
import { messageText } from "../../../../lib/contractError";

/**
 * Control de edición de un valor propuesto (modo avanzado). Los campos no
 * editables aquí (rutas, estrategia de expertos, encaje) se leen en sus
 * pasos o se declaran: la validación definitiva la hace el backend al
 * confirmar (un perfil inválido nunca se escribe).
 */
function BasaltFieldEditor({
  field,
  draft,
  updateDraft,
}: {
  field: string;
  draft: EngineProfileDto;
  updateDraft: (patch: Partial<EngineProfileDto>) => void;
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
            value={draft.name}
            onChange={(event) => updateDraft({ name: event.target.value })}
          />
        </label>
      );
    case "port":
      return (
        <NumberField label={t.port} value={draft.port} onCommit={(next) => updateDraft({ port: next })} />
      );
    case "maxContext":
      return (
        <NumberField
          label={t.contextTokens}
          value={draft.maxContext}
          onCommit={(next) => updateDraft({ maxContext: next })}
        />
      );
    case "kv":
      return (
        <Select
          label={t.kvCache}
          options={kvOptions(i18n)}
          value={draft.kv}
          onValueChange={(value) => updateDraft({ kv: value as EngineProfileDto["kv"] })}
        />
      );
    case "pleIo":
      // Solo las familias que documentan `ple-io` tienen esta entrada;
      // `null`/vacío = sin valor (el motor usa su defecto).
      return (
        <Select
          label={t.pleIo}
          options={pleIoOptions(i18n)}
          value={draft.pleIo ?? ""}
          onValueChange={(value) =>
            updateDraft({
              pleIo: value === "" ? null : (value as EngineProfileDto["pleIo"]),
            })
          }
        />
      );
    case "kvResident":
      return (
        <NumberField
          label={t.kvResident}
          hint={t.kvResidentHint(formatInteger(20_480, i18n.language))}
          value={draft.kvResident}
          onCommit={(next) => updateDraft({ kvResident: next })}
        />
      );
    case "parallel":
      return (
        <NumberField
          label={t.parallel}
          hint={t.parallelHint}
          value={draft.parallel}
          onCommit={(next) => updateDraft({ parallel: Math.min(64, Math.max(1, next)) })}
        />
      );
    case "vramReserveMib":
      return (
        <NumberField
          label={t.vramReserve}
          value={draft.vramReserveMib}
          onCommit={(next) => updateDraft({ vramReserveMib: next })}
        />
      );
    case "ramReserveMib":
      return (
        <NumberField
          label={t.ramReserve}
          value={draft.ramReserveMib}
          onCommit={(next) => updateDraft({ ramReserveMib: next })}
        />
      );
    case "peerReserveMib":
      return (
        <NumberField
          label={t.peerReserve}
          value={draft.peerReserveMib}
          onCommit={(next) => updateDraft({ peerReserveMib: next })}
        />
      );
    case "residentExperts":
      return (
        <Toggle
          label={t.residentExperts}
          checked={draft.residentExperts}
          onChange={(checked) => updateDraft({ residentExperts: checked })}
        />
      );
    case "gpuMode":
      return (
        <Select
          label={t.gpuMode}
          options={gpuModeOptions(i18n)}
          value={draft.gpuMode ?? ""}
          onValueChange={(value) =>
            updateDraft({
              gpuMode: value === "" ? null : (value as EngineProfileDto["gpuMode"]),
            })
          }
        />
      );
    case "gpu":
      return (
        <>
          <Select
            label={t.gpus}
            options={gpuKindOptions(i18n)}
            value={draft.gpu.kind}
            onValueChange={(value) =>
              updateDraft({
                gpu:
                  value === "auto"
                    ? { kind: "auto" }
                    : value === "all"
                      ? { kind: "all" }
                      : draft.gpu.kind === "cards"
                        ? draft.gpu
                        : { kind: "cards", cards: [] },
              })
            }
          />
          {draft.gpu.kind === "cards" && (
            <NumberListField
              label={t.cardIndexes}
              values={draft.gpu.cards}
              onCommit={(next) => updateDraft({ gpu: { kind: "cards", cards: next } })}
            />
          )}
        </>
      );
    case "slotFullContext":
      return (
        <p className="law-engine__hint">
          <Info size={14} aria-hidden="true" />
          {t.slotRetired}
        </p>
      );
    case "expertCache":
      return <p className="law-engine__hint">{t.expertCacheAuto}</p>;
    default:
      // exePath, pythonPath, modelPath y fit: se eligen en sus pasos o se
      // declaran como estimación; no hay control de edición aquí.
      return null;
  }
}

export interface BasaltProposalProps {
  simple: boolean;
  basalt: BasaltSetup;
  launch: GuidedLaunch;
  onBack: () => void;
}

export function BasaltProposal({ simple, basalt, launch, onBack }: BasaltProposalProps) {
  const { suggesting, suggestion, suggestError, draft, doesNotFit } = basalt;
  const { launching, confirmError, createdProfile, overrideConfirmed, setOverrideConfirmed } =
    launch;
  const i18n = useI18n();
  const t = i18n.t.guided;

  return (
    <div className="law-guided__step">
      {suggesting && (
        <p className="law-engine__hint" role="status">
          {t.consulting}
        </p>
      )}
      {suggestError !== null && !suggesting && (
        <div>
          <p className="law-engine__error" role="alert">
            <CircleAlert size={14} aria-hidden="true" />
            {simple
              ? guidedSetupErrorSimpleMessage(suggestError, i18n)
              : t.withCode(messageText(suggestError.message, i18n), suggestError.code)}
          </p>
          <Button
            variant="secondary"
            size="sm"
            icon={<RotateCcw size={14} aria-hidden="true" />}
            onClick={() => basalt.setSuggestError(null)}
          >
            {t.retry}
          </Button>
        </div>
      )}
      {suggestion !== null && (
        <>
          {simple ? (
            <ul className="law-guided__simple">
              {suggestion.simpleSummary.map((line, index) => (
                <li key={index}>{uiText(line, i18n)}</li>
              ))}
            </ul>
          ) : (
            <ul className="law-guided__entries">
              {suggestion.entries.map((entry) => (
                <li key={entry.field} className="law-guided__entry">
                  <div className="law-guided__entry-head">
                    <span className="law-guided__entry-label">{uiText(entry.label, i18n)}</span>
                    <Badge variant={certaintyVariant(entry.certainty)}>
                      {t.certainty[entry.certainty]}
                    </Badge>
                    <span className="law-guided__entry-value">{uiText(entry.value, i18n)}</span>
                  </div>
                  <p className="law-guided__entry-explanation">{uiText(entry.explanation, i18n)}</p>
                  <p className="law-guided__entry-evidence">{t.source(uiText(entry.evidence, i18n))}</p>
                  {draft !== null && (
                    <BasaltFieldEditor
                      field={entry.field}
                      draft={draft}
                      updateDraft={basalt.updateDraft}
                    />
                  )}
                </li>
              ))}
            </ul>
          )}
          {!simple && (
            // Declaración de la estimación de memoria (lo que se calculó y
            // lo que NO se pudo calcular: la caché KV por token).
            <p className="law-guided__entry-evidence">
              {t.estimateDeclaration(uiText(suggestion.fit.estimate, i18n))}
            </p>
          )}

          {/* Reparto de memoria en 3 niveles (solo modo avanzado y solo
              familia reconocida). ETIQUETADO como estimación: la cifra de
              cada nivel no es una medida. */}
          {!simple && suggestion.memoryPlan != null && (
            <div className="law-guided__plan">
              <div className="law-guided__entry-head">
                <span className="law-guided__entry-label">{t.memoryPlan}</span>
                <Badge
                  variant={
                    suggestion.memoryPlan.verdict === "doesNotFit"
                      ? "danger"
                      : suggestion.memoryPlan.verdict === "unknown"
                        ? "neutral"
                        : "success"
                  }
                >
                  {t.fitVerdict[suggestion.memoryPlan.verdict]}
                </Badge>
                <Badge variant="warning">{t.estimate}</Badge>
              </div>
              <p className="law-guided__entry-explanation">
                {uiText(suggestion.memoryPlan.verdictSimple, i18n)}
              </p>
              <Table
                columns={[
                  {
                    key: "level",
                    header: t.colLevel,
                    render: (level) => t.planLevel[level.level],
                  },
                  {
                    key: "bytes",
                    header: t.colFigure,
                    align: "right",
                    render: (level) => formatModelSize(level.bytes, i18n),
                  },
                  {
                    key: "certainty",
                    header: t.colCertainty,
                    render: (level) => (
                      <Badge variant={certaintyVariant(level.certainty)}>
                        {t.certainty[level.certainty]}
                      </Badge>
                    ),
                  },
                  {
                    key: "detail",
                    header: t.colDetail,
                    render: (level) => (
                      <>
                        <span>{uiText(level.description, i18n)}</span>
                        <br />
                        <small className="law-guided__entry-evidence">
                          {t.source(uiText(level.evidence, i18n))}
                        </small>
                      </>
                    ),
                  },
                ]}
                rows={suggestion.memoryPlan.levels}
                rowKey={(level) => level.level}
              />
            </div>
          )}

          {!suggestion.installation.ready && (
            <p className="law-engine__hint" role="status">
              <Info size={14} aria-hidden="true" />
              {t.missingComponents(
                suggestion.installation.pending
                  .map((component) => component.simpleLabel)
                  .join(", "),
              )}
            </p>
          )}
          {suggestion.excludedGpus.length > 0 && (
            <p className="law-engine__hint">
              {simple
                ? t.excludedSimple(
                    suggestion.excludedGpus.map((gpu) => gpu.name ?? t.theCard(gpu.index)).join(", "),
                    suggestion.excludedGpus.map((gpu) => uiText(gpu.simpleReason, i18n)).join("; "),
                  )
                : suggestion.excludedGpus
                    .map((gpu) => t.excludedAdvanced(gpu.index, gpu.name, uiText(gpu.reason, i18n)))
                    .join(" ")}
            </p>
          )}
          {suggestion.warnings.map((warning, index) => (
            <p key={index} className="law-engine__hint">
              <Info size={14} aria-hidden="true" /> {uiText(warning, i18n)}
            </p>
          ))}

          {confirmError !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" />
              {t.createFailed(confirmError)}
            </p>
          )}

          {/* Si CLARAMENTE no cabe, en el modo sencillo NO se ofrece «Crear
              y arrancar»; solo en avanzado, con confirmación explícita. */}
          {doesNotFit && simple && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" /> {t.doesNotFitBasalt}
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
                disabled={launching || draft === null || (doesNotFit && !overrideConfirmed)}
                onClick={() => void launch.launch()}
                icon={<Play size={14} aria-hidden="true" />}
              >
                {launching
                  ? createdProfile === null
                    ? t.creatingStarting
                    : t.starting
                  : createdProfile === null
                    ? t.createStart
                    : t.start}
              </Button>
            )}
            <Button variant="ghost" size="sm" disabled={launching} onClick={onBack}>
              {t.back}
            </Button>
          </div>
          {createdProfile !== null && (
            <p className="law-engine__hint">{t.createdBasalt(createdProfile.profile.name)}</p>
          )}
        </>
      )}
    </div>
  );
}
