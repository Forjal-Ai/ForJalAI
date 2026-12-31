/**
 * Un modelo de «Mis modelos» (T5, fase 2). Solo enseña lo que dice Rust y
 * ofrece las acciones que Rust admite para esa fila:
 *
 * - «Empezar con este»: el flujo de «Instalar y empezar» de T2 con el
 *   candidato de la fila (apunta a ESTE archivo); un modelo sin identificar
 *   va al asistente de Engine Studio (D10).
 * - «Actualizar a la versión publicada» (D5).
 * - «Borrar del disco…» solo para lo descargado por la app, con
 *   confirmación: espacio que se libera, que no se puede deshacer y los
 *   perfiles afectados con la casilla de quitarlos marcada (D2, D3).
 * - «Quitar de la lista» solo para lo que está únicamente en tus carpetas.
 */

import { useState } from "react";
import { ChevronDown, ChevronRight, Download, EyeOff, Eye, Play, Trash2, Wand2 } from "lucide-react";
import { Badge, Button, Card, type BadgeVariant } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { formatDownloadGb } from "../../lib/recommender";
import type { FitVerdictDto, InventoryModelDto, VersionStatusDto } from "../../lib/modelInventory";
import { uiText } from "../../lib/uiText";

const FIT_VARIANT: Record<FitVerdictDto, BadgeVariant> = {
  fits: "success",
  doesNotFit: "danger",
  unverified: "warning",
};

const VERSION_VARIANT: Record<VersionStatusDto, BadgeVariant> = {
  current: "success",
  earlier: "info",
  unknown: "neutral",
};

export interface ModelRowProps {
  model: InventoryModelDto;
  simple: boolean;
  /** Otra acción en curso en la página: los botones esperan. */
  busy: boolean;
  /** Progreso de «Actualizar» de esta fila (texto ya redactado). */
  updateProgress: string | null;
  onStart: (model: InventoryModelDto) => void;
  onAssistant: (model: InventoryModelDto) => void;
  onUpdate: (model: InventoryModelDto) => void;
  onStopUpdate: () => void;
  onDelete: (model: InventoryModelDto, removeProfiles: boolean) => void;
  onSetHidden: (model: InventoryModelDto, hidden: boolean) => void;
}

/** Nombre visible: en Sencillo, el del modelo (sin etiqueta técnica). */
export function modelTitle(model: InventoryModelDto, simple: boolean): string {
  const id = model.identification;
  if (simple) return id.modelName ?? model.name;
  return id.label ?? model.name;
}

export function ModelRow({
  model,
  simple,
  busy,
  updateProgress,
  onStart,
  onAssistant,
  onUpdate,
  onStopUpdate,
  onDelete,
  onSetHidden,
}: ModelRowProps) {
  const i18n = useI18n();
  const t = i18n.t.models;
  const [open, setOpen] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [removeProfiles, setRemoveProfiles] = useState(true);
  const title = modelTitle(model, simple);
  const identified = model.identification.status === "identified";
  const size =
    model.sizeBytes === null
      ? t.sizeUnknown
      : model.sizeSource === "documented"
        ? t.sizeDocumented(formatDownloadGb(model.sizeBytes, i18n))
        : formatDownloadGb(model.sizeBytes, i18n);
  const profiles = model.usedBy.map((use) => use.profileName).join(", ");
  const { actions } = model;

  return (
    <Card className={`law-model${model.hidden ? " law-model--hidden" : ""}`}>
      <div className="law-model__head">
        <div className="law-model__heading">
          <h3 className="law-model__title">{title}</h3>
          <div className="law-model__badges">
            <Badge variant="neutral">{t.engine[model.engine]}</Badge>
            {!identified && <Badge variant="warning">{t.unidentified}</Badge>}
            {model.fit !== null && (
              <Badge variant={FIT_VARIANT[model.fit.verdict]}>{t.fit[model.fit.verdict]}</Badge>
            )}
            {identified && (
              <Badge variant={VERSION_VARIANT[model.version.status]}>
                {t.version[model.version.status]}
              </Badge>
            )}
            {model.hidden && <Badge variant="neutral">{t.hiddenBadge}</Badge>}
          </div>
        </div>
      </div>

      <p className="law-model__facts">
        {[size, ...model.origins.map((origin) => t.origin[origin])].join(" · ")}
      </p>
      {model.usedBy.length > 0 && <p className="law-model__facts">{t.usedBy(profiles)}</p>}
      {model.fit !== null && model.fit.verdict !== "fits" && (
        <p className="law-model__reason">{uiText(model.fit.reason, i18n)}</p>
      )}
      {!simple && model.identification.reason !== null && (
        <p className="law-model__reason">{uiText(model.identification.reason, i18n)}</p>
      )}

      {updateProgress !== null ? (
        <div className="law-model__progress" role="status">
          <span>{updateProgress}</span>
          <Button size="sm" variant="ghost" onClick={onStopUpdate}>
            {t.updateStop}
          </Button>
        </div>
      ) : (
        <div className="law-model__actions">
          {actions.start === "flow" && (
            <Button
              size="sm"
              variant="primary"
              icon={<Play size={14} />}
              disabled={busy}
              onClick={() => onStart(model)}
            >
              {t.start}
            </Button>
          )}
          {actions.start === "assistant" && (
            <Button
              size="sm"
              icon={<Wand2 size={14} />}
              disabled={busy}
              onClick={() => onAssistant(model)}
            >
              {t.startAssistant}
            </Button>
          )}
          {actions.update !== null && (
            <Button
              size="sm"
              icon={<Download size={14} />}
              disabled={busy}
              title={actions.update === "downloadPublished" ? t.downloadPublishedHint : undefined}
              onClick={() => onUpdate(model)}
            >
              {actions.update === "replace" ? t.update : t.downloadPublished}
            </Button>
          )}
          {actions.hide && (
            <Button
              size="sm"
              variant="ghost"
              icon={model.hidden ? <Eye size={14} /> : <EyeOff size={14} />}
              disabled={busy}
              title={model.hidden ? undefined : t.hideHint}
              onClick={() => onSetHidden(model, !model.hidden)}
            >
              {model.hidden ? t.unhide : t.hide}
            </Button>
          )}
          {actions.delete && !confirming && (
            <Button
              size="sm"
              variant="ghost"
              icon={<Trash2 size={14} />}
              disabled={busy}
              onClick={() => {
                setRemoveProfiles(true);
                setConfirming(true);
              }}
            >
              {t.remove}
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            icon={open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
            aria-expanded={open}
            onClick={() => setOpen((value) => !value)}
          >
            {open ? t.hideDetails : t.details}
          </Button>
        </div>
      )}

      {confirming && (
        <div className="law-model__confirm" role="group" aria-label={t.confirm.title(title)}>
          <p>
            <strong>{t.confirm.title(title)}</strong>
          </p>
          <p>
            {t.confirm.body(
              model.sizeBytes === null ? t.sizeUnknown : formatDownloadGb(model.sizeBytes, i18n),
            )}
          </p>
          {model.usedBy.length > 0 && (
            <>
              <p>{t.confirm.profiles(profiles)}</p>
              <label className="law-model__check">
                <input
                  type="checkbox"
                  checked={removeProfiles}
                  onChange={(event) => setRemoveProfiles(event.target.checked)}
                />
                {t.confirm.removeProfiles}
              </label>
            </>
          )}
          <div className="law-model__actions">
            <Button
              size="sm"
              variant="danger"
              disabled={busy}
              onClick={() => {
                setConfirming(false);
                onDelete(model, model.usedBy.length > 0 && removeProfiles);
              }}
            >
              {t.confirm.accept}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
              {t.confirm.cancel}
            </Button>
          </div>
        </div>
      )}

      {open && (
        <dl className="law-model__details">
          <dt>{t.pathLabel}</dt>
          <dd>
            <code>{model.path}</code>
          </dd>
          {model.identification.label !== null && (
            <>
              <dt>{t.variantLabel}</dt>
              <dd>{model.identification.label}</dd>
            </>
          )}
          <dt>{t.versionLabel}</dt>
          <dd>{uiText(model.version.detail, i18n)}</dd>
          {model.identification.reason !== null && (
            <>
              <dt>{t.reasonLabel}</dt>
              <dd>{uiText(model.identification.reason, i18n)}</dd>
            </>
          )}
        </dl>
      )}
    </Card>
  );
}
