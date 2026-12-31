/**
 * Asistente — paso 1: instalaciones detectadas de Basalt, Strata y llama.cpp
 * (solo lectura). Si solo hay una instalación se elige sola (lo decide el
 * orquestador). Sencillo (T1.8): solo las instalaciones de la app, como
 * «Basalt 0.7.2», sin rutas ni procedencia. Avanzado: todas, con versión,
 * ruta y procedencia, y la ruta elegida con el diálogo seguro (Basalt).
 * Instalar y preparar está arriba, en el panel del motor.
 */

import { CircleAlert, FolderOpen } from "lucide-react";
import { Button, EmptyState } from "../../../components";
import type { EngineInstallationDto } from "../../../lib/engineInstallations";
import { filePickerSupported } from "../../../lib/filePicker";
import { guidedEngineLabel, type GuidedEngineId } from "../../../lib/strataGuided";
import { installationLabel } from "./labels";
import { useI18n } from "../../../i18n/I18nProvider";

export interface StepEngineProps {
  simple: boolean;
  /** Motor elegido arriba: solo se listan sus versiones. */
  engine: string | null;
  installations: EngineInstallationDto[] | null;
  installationsError: string | null;
  engineId: GuidedEngineId | null;
  exePath: string | null;
  strataInstallation: EngineInstallationDto | null;
  onSelect: (installation: EngineInstallationDto) => void;
  onPickExe: () => void;
  onRescan: () => void;
  onContinue: () => void;
}

/** Etiqueta llana de Sencillo: motor y versión, nada más. */
function simpleInstallationLabel(installation: EngineInstallationDto): string {
  const engine = guidedEngineLabel(installation.engineId);
  return installation.version === null ? engine : `${engine} ${installation.version}`;
}

export function StepEngine({
  simple,
  engine,
  installations,
  installationsError,
  engineId,
  exePath,
  strataInstallation,
  onSelect,
  onPickExe,
  onRescan,
  onContinue,
}: StepEngineProps) {
  const i18n = useI18n();
  const t = i18n.t.guided;
  const installationIsCustom =
    exePath !== null &&
    (installations ?? []).every((installation) => installation.exePath !== exePath);

  return (
    <div className="law-guided__step">
      {installationsError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {installationsError}
        </p>
      )}
      {installations === null ? (
        <p className="law-engine__hint" role="status">
          {t.searchingInstallations}
        </p>
      ) : installations.length === 0 && exePath === null && strataInstallation === null ? (
        engine !== null ? (
          <EmptyState
            title={t.engineMissingTitle(guidedEngineLabel(engine))}
            description={t.engineMissingDescription}
          />
        ) : simple ? (
          <EmptyState title={t.noEngineTitle} description={t.noEngineDescription} />
        ) : (
          <EmptyState title={t.noInstallationsTitle} description={t.noInstallationsDescription} />
        )
      ) : (
        <fieldset className="law-guided__list">
          <legend>{!simple
              ? t.detectedInstallations
              : engine === null
                ? t.chooseEngine
                : t.chooseVersion(guidedEngineLabel(engine))}</legend>
          {installations.map((installation) => {
            const checked =
              installation.engineId === "strata"
                ? strataInstallation?.id === installation.id
                : exePath === installation.exePath;
            return (
              <label key={installation.id} className="law-guided__option">
                <input
                  type="radio"
                  name="guided-exe"
                  checked={checked}
                  onChange={() => onSelect(installation)}
                />
                {simple ? (
                  <span>{simpleInstallationLabel(installation)}</span>
                ) : (
                  <span>
                    <strong>{guidedEngineLabel(installation.engineId)}</strong> ·{" "}
                    {installationLabel(installation, i18n)}{" "}
                    <small>· {t.installationSource[installation.source]}</small>
                  </span>
                )}
              </label>
            );
          })}
          {installationIsCustom && (
            <label className="law-guided__option law-guided__option--custom">
              <input type="radio" name="guided-exe" checked readOnly />
              <span>
                {t.chosenPath(exePath)} <small>{t.chosenByYouFem}</small>
              </span>
            </label>
          )}
        </fieldset>
      )}
      <div className="law-guided__buttons">
        {!simple && filePickerSupported() && (engine ?? engineId ?? "basalt") === "basalt" && (
          <Button
            variant="secondary"
            size="sm"
            icon={<FolderOpen size={14} aria-hidden="true" />}
            onClick={onPickExe}
          >
            {t.pickExe}
          </Button>
        )}
        {installations !== null && (
          <Button variant="ghost" size="sm" onClick={onRescan}>
            {simple ? t.searchAgain : t.rescan}
          </Button>
        )}
        <Button variant="primary" size="sm" disabled={engineId === null} onClick={onContinue}>
          {t.continue}
        </Button>
      </div>
    </div>
  );
}
