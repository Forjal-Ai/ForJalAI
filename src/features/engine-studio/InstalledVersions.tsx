/**
 * Versiones instaladas de un motor (T6, 1b), en la pestaña «Versiones»:
 * preparar, desinstalar y, en Avanzado, comprobar sus componentes. Sustituye
 * a la sección «Instalaciones locales» (T1.2–T1.5), que además buscaba
 * instalaciones ajenas: esas solo se usan ya desde un perfil externo.
 *
 * - Solo instalaciones hechas por la app (las que llevan recibo). El backend
 *   valida la ruta antes de borrar y rechaza con `inUse` si un motor en
 *   marcha o un perfil la usa, sin tocar los perfiles.
 * - La comprobación de componentes es de solo lectura: no ejecuta nada.
 * - La lista es la del disco: tras desinstalar se vuelve a leer, nunca se
 *   quita una fila a mano.
 */

import { useCallback, useEffect, useState } from "react";
import { CircleAlert } from "lucide-react";
import { Badge, Button } from "../../components";
import {
  DEPENDENCY_STATUS_VARIANT,
  engineInstallationDependencies,
  type DependencyCheckResultDto,
  type InstallationDependenciesCheckDto,
  type InstallationDependencyReportDto,
} from "../../lib/engineCompatibility";
import type { EngineInstallationDto } from "../../lib/engineInstallations";
import {
  asInstallCommandError,
  engineUninstall,
  type EngineInstallError,
} from "../../lib/engineInstaller";
import { missingComponentGuidance } from "../../lib/engineOverview";
import { usePreferences } from "../../lib/preferences";
import { PrepareProgress } from "./InstallProgress";
import type { EngineOffersState } from "./useEngineOffers";
import type { EngineRow } from "./useEngineRows";
import { useMounted } from "./guided/useMounted";
import { useI18n } from "../../i18n/I18nProvider";
import type { I18n } from "../../i18n";
import { errorText } from "../../lib/contractError";
import { uiText } from "../../lib/uiText";

export interface InstalledVersionsProps {
  row: EngineRow;
  offers: EngineOffersState;
  /** Hay otra operación de motor en curso (el backend solo admite una). */
  busy: boolean;
}

export function InstalledVersions({ row, offers, busy }: InstalledVersionsProps) {
  const advanced = usePreferences().userMode === "advanced";
  const i18n = useI18n();
  const t = i18n.t.installations;
  const mounted = useMounted();
  const name = row.engine.displayName;
  const { installations } = row;
  const { prepareJob, cancelPrepare } = offers.prepare;

  // Desinstalar, en dos pasos: el primer clic pregunta, el segundo borra.
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [uninstallingId, setUninstallingId] = useState<string | null>(null);
  const [uninstallError, setUninstallError] = useState<EngineInstallError | null>(null);
  const [uninstallMessage, setUninstallMessage] = useState<string | null>(null);

  const runUninstall = async (installation: EngineInstallationDto) => {
    setUninstallingId(installation.id);
    setUninstallError(null);
    setUninstallMessage(null);
    setConfirmId(null);
    try {
      const report = await engineUninstall(installation.id);
      if (mounted.current) setUninstallMessage(t.uninstalled(name, report.version));
      offers.changed();
    } catch (error) {
      // El mensaje de Rust (texto con código) se conserva tal cual.
      if (mounted.current) setUninstallError(asInstallCommandError(error));
    } finally {
      if (mounted.current) setUninstallingId(null);
    }
  };

  return (
    <div className="law-engine__installed">
      <h4 className="law-engine__compat-subtitle">{t.installedTitle}</h4>
      {installations.length === 0 ? (
        <p className="law-engine__hint">{t.none(name)}</p>
      ) : (
        <ul className="law-engine__installed-list">
          {installations.map((installation) => {
            const confirming = confirmId === installation.id;
            // La de la versión que representa al motor ya sale en su tarjeta.
            const preparing =
              prepareJob?.installationId === installation.id ? prepareJob : null;
            const blocked = busy || uninstallingId !== null;
            return (
              <li key={installation.id}>
                <span className="law-engine__compat-release-version">
                  {installation.version ?? t.versionUnknown}
                </span>
                {installation.verification !== "exeExists" && (
                  <Badge variant="warning">{t.broken}</Badge>
                )}
                <span className="law-engine__buttons">
                  {preparing !== null ? (
                    <PrepareProgress job={preparing} onCancel={() => void cancelPrepare()} />
                  ) : (
                    // llama.cpp no necesita preparación: lo trae todo.
                    !confirming &&
                    installation.engineId !== "llama-cpp" && (
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={blocked}
                        title={
                          advanced
                            ? installation.engineId === "strata"
                              ? t.prepareStrataTitle
                              : t.prepareBasaltTitle
                            : undefined
                        }
                        onClick={() => offers.runPrepare(installation)}
                      >
                        {i18n.t.engines.prepare}
                      </Button>
                    )
                  )}
                  <Button
                    variant={confirming ? "danger" : "secondary"}
                    size="sm"
                    disabled={blocked}
                    onClick={() => {
                      if (confirming) {
                        void runUninstall(installation);
                        return;
                      }
                      setConfirmId(installation.id);
                      setUninstallError(null);
                      setUninstallMessage(null);
                    }}
                  >
                    {uninstallingId === installation.id
                      ? t.uninstalling
                      : confirming
                        ? t.confirmUninstall
                        : t.uninstall}
                  </Button>
                  {confirming && (
                    <Button variant="secondary" size="sm" onClick={() => setConfirmId(null)}>
                      {i18n.t.common.cancel}
                    </Button>
                  )}
                </span>
                {advanced && (
                  <span className="law-engine__warning-detail">{installation.exePath}</span>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {uninstallMessage !== null && (
        <p className="law-engine__hint" role="status">
          {uninstallMessage}
        </p>
      )}
      {uninstallError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          <span>
            {t.uninstallFailed(errorText(uninstallError, i18n))}
            {advanced && <span className="law-engine__warning-detail">{uninstallError.code}</span>}
          </span>
        </p>
      )}
      {advanced && installations.length > 0 && (
        <DependencyCheck installations={installations} name={name} />
      )}
      {advanced && offers.warnings.length > 0 && (
        <WarningList
          summary={t.partialWarnings(offers.warnings.length)}
          items={offers.warnings.map((warning) => ({
            text: uiText(warning.message, i18n),
            detail: `${warning.code}${warning.path !== null ? ` · ${warning.path}` : ""}`,
          }))}
        />
      )}
    </div>
  );
}

/** Avisos agrupados: el resumen siempre, el detalle al pedirlo. */
function WarningList({
  summary,
  items,
}: {
  summary: string;
  items: ReadonlyArray<{ text: string; detail?: string }>;
}) {
  const t = useI18n().t.installations;
  const [open, setOpen] = useState(false);
  return (
    <div className="law-engine__warnings">
      <div className="law-engine__warnings-summary">
        <p className="law-engine__hint">{summary}</p>
        <Button
          variant="secondary"
          size="sm"
          aria-expanded={open}
          onClick={() => setOpen((value) => !value)}
        >
          {open ? t.hideDetails : t.showDetails}
        </Button>
      </div>
      {open && (
        <ul>
          {items.map((item, index) => (
            <li key={index}>
              <CircleAlert size={12} aria-hidden="true" />
              <span>
                {item.text}
                {item.detail !== undefined && (
                  <span className="law-engine__warning-detail">{item.detail}</span>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Comprobación de componentes de las versiones instaladas (Avanzado): solo
 *  lectura de sus carpetas, a petición. */
function DependencyCheck({
  installations,
  name,
}: {
  installations: readonly EngineInstallationDto[];
  name: string;
}) {
  const i18n = useI18n();
  const t = i18n.t.installations;
  const mounted = useMounted();
  const [check, setCheck] = useState<InstallationDependenciesCheckDto | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Una lectura nueva de las instalaciones caduca el informe anterior.
  useEffect(() => {
    setCheck(null);
    setError(null);
  }, [installations]);

  const run = useCallback(async () => {
    setChecking(true);
    setError(null);
    try {
      const result = await engineInstallationDependencies(
        installations.map((installation) => installation.exePath),
      );
      if (mounted.current) setCheck(result);
    } catch (rejection) {
      if (mounted.current) {
        setError(errorText(rejection, i18n));
        setCheck(null);
      }
    } finally {
      if (mounted.current) setChecking(false);
    }
  }, [installations, i18n, mounted]);

  return (
    <>
      <div className="law-engine__buttons">
        <Button variant="secondary" size="sm" disabled={checking} onClick={() => void run()}>
          {checking ? t.checking : check === null ? t.checkDependencies : t.recheck}
        </Button>
      </div>
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.dependenciesFailed(error)}
        </p>
      )}
      {check !== null && (
        <>
          {/* Dependen del equipo, no de cada instalación: una sola vez. */}
          {check.searchNotes.length > 0 && (
            <WarningList
              summary={t.searchNotes(check.searchNotes.length)}
              items={check.searchNotes.map((note) => ({ text: uiText(note, i18n) }))}
            />
          )}
          <div className="law-engine__dependency-reports">
            <h4 className="law-engine__compat-subtitle">{t.dependenciesTitle}</h4>
            <p className="law-engine__hint">{t.dependenciesNote}</p>
            <ul className="law-engine__compat-requirements">
              {check.reports.map((report) => (
                <DependencyReport key={report.exePath} report={report} name={name} />
              ))}
            </ul>
          </div>
        </>
      )}
    </>
  );
}

/** Una instalación: su estado y cada componente con su evidencia. Lo que
 *  prepara la app va en neutro; el rojo, para lo que debe resolver el
 *  usuario. */
function DependencyReport({
  report,
  name,
}: {
  report: InstallationDependencyReportDto;
  name: string;
}) {
  const i18n = useI18n();
  const t = i18n.t.installations;
  const provisionable = report.checks.filter((item) => item.status === "provisionable").length;
  return (
    <li>
      <span className="law-engine__compat-release-version" title={report.exePath}>
        {report.engineId === null ? t.notEvaluated : `${name} ${report.version ?? t.versionNotKnown}`}
      </span>
      {report.engineId === null ? (
        <span>{t.notEvaluatedReason}</span>
      ) : report.ready ? (
        <Badge variant="success">{t.readyToUse}</Badge>
      ) : (
        <>
          {report.pendingCount > 0 && <Badge variant="danger">{t.missing(report.pendingCount)}</Badge>}
          {provisionable > 0 && <Badge variant="neutral">{t.toPrepare(provisionable)}</Badge>}
        </>
      )}
      <ul>
        {report.checks.map((dependency) => (
          <DependencyCheckLine key={dependency.requirementId} check={dependency} />
        ))}
      </ul>
      {report.notes.length > 0 && (
        <ul>
          {report.notes.map((note, index) => (
            <li key={index}>
              <CircleAlert size={12} aria-hidden="true" />
              <span>{uiText(note, i18n)}</span>
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

/** Qué debe hacer el usuario cuando falta algo que la app no pone: la
 *  orientación del primer componente que falta (`null` = nada que hacer). */
export function missingGuidance(
  report: InstallationDependencyReportDto,
  i18n: I18n,
): string | null {
  const guidance = missingComponentGuidance(report.checks);
  return guidance === null ? null : uiText(guidance, i18n);
}

/** Una dependencia de una instalación (modo avanzado): insignia de estado,
 *  detalle declarado, rutas donde se encontró (evidencia) y orientación si
 *  falta (texto, SIN enlaces). */
function DependencyCheckLine({ check }: { check: DependencyCheckResultDto }) {
  const i18n = useI18n();
  const t = i18n.t.installations;
  return (
    <li>
      <Badge variant={DEPENDENCY_STATUS_VARIANT[check.status]}>
        {t.dependencyStatus[check.status]}
      </Badge>{" "}
      <span className="law-engine__compat-requirement-text">
        <span>{uiText(check.simpleLabel, i18n)}</span>
        <span>{uiText(check.detail, i18n)}</span>
        {check.foundPaths.length > 0 && (
          <span className="law-engine__warning-detail">
            {t.where(check.foundPaths.join(" · "))}
          </span>
        )}
        {check.guidance !== null && (
          <span className="law-engine__warning-detail">{uiText(check.guidance, i18n)}</span>
        )}
        {check.evidenceSource !== null && (
          <span className="law-engine__warning-detail">
            {t.evidence(uiText(check.evidenceSource, i18n))}
          </span>
        )}
      </span>
    </li>
  );
}
