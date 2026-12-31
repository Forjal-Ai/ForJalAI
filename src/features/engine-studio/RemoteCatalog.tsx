/**
 * Versiones publicadas de un motor (T1.3, T1.5A), en la pestaña «Versiones»
 * de su tarjeta (T6, 1b): consulta de la fuente oficial —la declara el
 * registro de motores, jamás la interfaz— e instalación del paquete
 * recomendado para este equipo.
 *
 * Honestidad de lo que se muestra:
 * - «Instalar» solo se ofrece con veredicto `compatible` (el backend lo
 *   REVALIDA) y si esa versión no está ya instalada. Descargar y extraer no
 *   ejecuta nada; la preparación posterior, sí, bajo control de la app.
 * - Una versión publicada no es una versión probada («Probada con esta app»
 *   exige evidencia de ejecución real), y eso no es la compatibilidad con
 *   este equipo (sección propia).
 * - Una «posible actualización» solo compara versiones; la instalada fuera
 *   de la app es una candidata inferida, nunca verificada.
 * - Si una consulta o una instalación falla, lo anterior se conserva,
 *   etiquetado como antiguo.
 * - Sencillo: lo comprensible, en frases. Avanzado: además, metadatos,
 *   archivos, posibles actualizaciones y evidencia de los requisitos.
 */

import { useCallback, useEffect, useState } from "react";
import { CircleAlert, RefreshCw } from "lucide-react";
import {
  Badge,
  Button,
  Card,
  EmptyState,
  Table,
  type TableColumn,
} from "../../components";
import { usePreferences } from "../../lib/preferences";
import { Pager, usePaged } from "./Pager";
import { isTauriRuntime } from "../../lib/engine";
import { useI18n } from "../../i18n/I18nProvider";
import { ES, type I18n } from "../../i18n";
import type { EngineDefinitionDto } from "../../lib/engineRegistry";
import {
  catalogSourceLabel,
  engineCatalogGet,
  engineCatalogRefresh,
  formatCatalogSize,
  formatCatalogTime,
  type CatalogReportDto,
  type CatalogReleaseDto,
} from "../../lib/engineCatalog";
import {
  AXIS_STATUS_VARIANT,
  PACKAGE_STATUS_VARIANT,
  REQUIREMENT_STATUS_VARIANT,
  compareReleaseVersions,
  engineCompatibility,
  simpleRecommendationSentence,
  systemFactsLabel,
  type AxisVerdictDto,
  type CompatibilityOverviewDto,
  type PackageEvaluationDto,
  type PackageRecommendationDto,
  type ReleaseCompatibilityDto,
} from "../../lib/engineCompatibility";
import { InstallProgressCell, isStrataEngine } from "./InstallProgress";
import type { EngineOffersState } from "./useEngineOffers";
import { errorText } from "../../lib/contractError";
import { uiText } from "../../lib/uiText";

const CHANNEL_VARIANT: Record<CatalogReleaseDto["channel"], "success" | "warning"> = {
  stable: "success",
  prerelease: "warning",
};

/* Variante de insignia del concepto de T1.3 («probada con esta app»):
 * veredicto de ejecución real verificada (verified_versions del registro).
 * NO es la compatibilidad con este equipo (T1.4A): son conceptos distintos
 * con nombres distintos en la interfaz. */
const TESTED_VARIANT: Record<
  CatalogReleaseDto["compatibility"],
  "success" | "neutral"
> = {
  supported: "success",
  notSupported: "neutral",
  unknown: "neutral",
};

interface RemoteCatalogProps {
  /** Motor de la tarjeta (con fuente oficial verificada). */
  engine: EngineDefinitionDto;
  /** Versiones ya instaladas por la app (no se instalan dos veces). */
  appInstalledVersions: readonly string[];
  /** La instalación es la misma de la tarjeta: una sola para todos. */
  offers: EngineOffersState;
}

/** T1.4A — Evaluación de compatibilidad de un asset concreto (lookup por
 *  release y nombre; `null` = sin evaluación conservada). */
function findAssetEvaluation(
  compatibility: CompatibilityOverviewDto | null,
  releaseId: number,
  assetName: string,
) {
  const release = compatibility?.releases.find(
    (candidate) => candidate.releaseId === releaseId,
  );
  return (
    release?.assets.find((asset) => asset.assetName === assetName) ?? null
  );
}

/**
 * T1.8 — Paquetes de una versión (Avanzado): SOLO el recomendado para este
 * equipo (nombre, tamaño y compatibilidad); la lista completa de archivos
 * publicados (con digest y el veredicto de cada uno) queda plegada en «Ver
 * todos los archivos (N)», cerrada por defecto y sin montar mientras lo
 * está.
 */
function ReleasePackages({
  release,
  compatibility,
}: {
  release: CatalogReleaseDto;
  compatibility: CompatibilityOverviewDto | null;
}) {
  const i18n = useI18n();
  const t = i18n.t.catalog;
  const [open, setOpen] = useState(false);
  const recommendation = findRecommendation(compatibility, release.id);
  // Con los archivos que lo acompañan: es lo que se descarga.
  const files =
    recommendation === null ? [] : [recommendation.assetName, ...(recommendation.companions ?? [])];
  const sizes = files.map((name) => release.assets.find((asset) => asset.name === name)?.sizeBytes);
  const totalSize = sizes.every((size) => size != null)
    ? sizes.reduce<number>((total, size) => total + (size ?? 0), 0)
    : null;
  return (
    <div className="law-engine__catalog-packages">
      {recommendation !== null ? (
        <p className="law-engine__catalog-recommended">
          <span>{files.join(" + ")}</span>
          {totalSize !== null && <span> · {formatCatalogSize(totalSize, i18n)}</span>}{" "}
          <Badge variant={PACKAGE_STATUS_VARIANT[recommendation.status]} title={uiText(recommendation.detail, i18n)}>
            {t.packageStatus[recommendation.status]}
          </Badge>
        </p>
      ) : (
        <p className="law-engine__catalog-recommended">
          {release.assets.length === 0 ? t.noPackages : t.noRecommended}
        </p>
      )}
      {release.assets.length > 0 && (
        <>
          <Button
            variant="ghost"
            size="sm"
            aria-expanded={open}
            onClick={() => setOpen((value) => !value)}
          >
            {open ? t.hideFiles : t.showFiles(release.assets.length)}
          </Button>
          {open && (
            <ul>
              {release.assets.map((asset) => {
                // T1.4A — estado de compatibilidad de cada paquete con este
                // equipo (lo evalúa el backend sin red; `null` = sin
                // evaluación conservada).
                const evaluation = findAssetEvaluation(compatibility, release.id, asset.name);
                return (
                  <li key={asset.name}>
                    <span>
                      {asset.name} · {formatCatalogSize(asset.sizeBytes, i18n)}
                      {asset.digest !== null ? (
                        <span className="law-engine__catalog-digest" title={asset.digest}>
                          {t.digest(asset.digest.slice(0, 19))}
                        </span>
                      ) : (
                        <span className="law-engine__catalog-digest">{t.noDigest}</span>
                      )}
                      {evaluation !== null && (
                        <span className="law-engine__catalog-digest" title={uiText(evaluation.detail, i18n)}>
                          {" "}
                          · {t.packageStatus[evaluation.status]}
                        </span>
                      )}
                    </span>
                  </li>
                );
              })}
            </ul>
          )}
        </>
      )}
    </div>
  );
}

/** T1.5A — Paquete recomendado para este equipo en una release (`null` =
 *  sin evaluación conservada o sin recomendado). */
function findRecommendation(
  compatibility: CompatibilityOverviewDto | null,
  releaseId: number,
): PackageRecommendationDto | null {
  return (
    compatibility?.releases.find(
      (candidate) => candidate.releaseId === releaseId,
    )?.recommended ?? null
  );
}

/** T1.5A — Motivo por el que una release NO es instalable (honesto: se
 *  declara por qué el botón está deshabilitado, nunca se adivina). */
function installBlockReason(
  release: CatalogReleaseDto,
  recommendation: PackageRecommendationDto | null,
  i18n: I18n = ES,
): string {
  const t = i18n.t.catalog;
  if (release.version === null) {
    return t.blockUnparsable;
  }
  if (recommendation === null) {
    return t.blockNoRecommended;
  }
  return t.blockIncompatible(t.packageStatus[recommendation.status]);
}

export function RemoteCatalog({
  engine,
  appInstalledVersions,
  offers,
}: RemoteCatalogProps) {
  const { userMode } = usePreferences();
  const advanced = userMode === "advanced";
  const desktopRuntime = isTauriRuntime();
  const i18n = useI18n();
  const t = i18n.t.catalog;
  // Una sola operación de motor a la vez (instalar o preparar): es lo que
  // admite el backend. Aquí solo se envía motor y versión: Rust resuelve el
  // paquete y REVALIDA la compatibilidad.
  const { installJob, install, cancelInstall, reload } = offers;
  const busy = installJob !== null || offers.prepare.prepareBusy;

  const [report, setReport] = useState<CatalogReportDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [commandError, setCommandError] = useState<string | null>(null);
  const [detailsOpen, setDetailsOpen] = useState(false);
  // T1.8 — el listado de versiones se pagina (10 por página).
  const pagedReleases = usePaged(report?.releases ?? [], engine.id);

  // T1.4A — Compatibilidad del catálogo conservado con este equipo: se
  // evalúa SIN red (el backend cruza el manifiesto incorporado del motor,
  // los hechos del sistema y las releases conservadas por el catálogo).
  const [compatibility, setCompatibility] =
    useState<CompatibilityOverviewDto | null>(null);
  const [compatError, setCompatError] = useState<string | null>(null);

  useEffect(() => {
    setReport(null);
    setCommandError(null);
  }, [engine.id]);
  // Lectura del estado conservado (sin red; «nunca consultado» si no hay
  // nada). Otra vez cuando la tarjeta de arriba acaba de consultarlo.
  const askedAtMs = offers.rows?.find((row) => row.engine.id === engine.id)?.askedAtMs ?? null;
  useEffect(() => {
    let active = true;
    engineCatalogGet(engine.id, { compare: true })
      .then((cached) => {
        if (active) setReport(cached);
      })
      .catch((error: unknown) => {
        if (active) setCommandError(errorText(error, i18n));
      });
    return () => {
      active = false;
    };
  }, [engine.id, askedAtMs]);

  // T1.4A — Compatibilidad con este equipo: al montar, al cambiar de motor y
  // tras cada actualización del informe (la compatibilidad evalúa el estado
  // conservado del catálogo, que acaba de poder cambiar). Sin red propia.
  useEffect(() => {
    if (!desktopRuntime) return;
    let active = true;
    setCompatibility(null);
    setCompatError(null);
    engineCompatibility(engine.id)
      .then((overview) => {
        if (active) setCompatibility(overview);
      })
      .catch((error: unknown) => {
        if (active)
          setCompatError(errorText(error, i18n));
      });
    return () => {
      active = false;
    };
    // `report` como disparador deliberado: cada lectura/actualización del
    // catálogo re-evalúa la compatibilidad contra el estado conservado
    // vigente (la evaluación es sin red y barata).
  }, [engine.id, desktopRuntime, report]);

  const refresh = useCallback(async () => {
    setLoading(true);
    setCommandError(null);
    setDetailsOpen(false);
    try {
      setReport(await engineCatalogRefresh(engine.id));
      // La tarjeta relee lo que ofrece (comparten la memoria del backend).
      void reload();
    } catch (error) {
      // El rechazo real se muestra tal cual: jamás un catálogo inventado.
      setCommandError(errorText(error, i18n));
    } finally {
      setLoading(false);
    }
  }, [engine, i18n, reload]);

  /* Columnas: modo sencillo comprensible; avanzado añade metadatos técnicos. */
  const columns: TableColumn<CatalogReleaseDto>[] = [
    {
      key: "version",
      header: t.colVersion,
      render: (release) => release.version ?? release.tag,
    },
    {
      key: "channel",
      header: t.colChannel,
      render: (release) => (
        <Badge variant={CHANNEL_VARIANT[release.channel]}>
          {t.channel[release.channel]}
        </Badge>
      ),
    },
    {
      key: "published",
      header: t.colPublished,
      render: (release) => formatCatalogTime(release.publishedAtMs, i18n),
    },
    {
      key: "windowsX64",
      header: t.colWindows,
      render: (release) => {
        const asset = release.assets.find(
          (candidate) =>
            candidate.platform?.os === "windows" && candidate.platform?.arch === "x64",
        );
        return asset === undefined ? t.notPublished : formatCatalogSize(asset.sizeBytes, i18n);
      },
    },
    {
      key: "compatibility",
      header: t.colTested,
      render: (release) => (
        <Badge variant={TESTED_VARIANT[release.compatibility]}>
          {t.tested[release.compatibility]}
        </Badge>
      ),
    },
    {
      // T1.5A — Instalación del paquete recomendado para este equipo. Solo
      // se ofrece cuando el veredicto global es `compatible` (el backend lo
      // REVALIDA antes de instalar: la interfaz no afirma compatibilidad sola).
      key: "install",
      header: t.colInstall,
      render: (release) => {
        if (!desktopRuntime) return "—";
        const recommendation = findRecommendation(compatibility, release.id);
        const installable =
          release.version !== null &&
          recommendation !== null &&
          recommendation.status === "compatible";
        // T1.5B (fix 1): ESTA versión ya está instalada por la app: no hay
        // nada que instalar (el backend la rechazaría con `alreadyInstalled`:
        // el directorio de instalación existe). Se declara con un estado
        // deshabilitado —sencillo: «Ya está instalada»; avanzado:
        // «Instalada ✓»—, nunca un clic inútil.
        const installedByApp =
          release.version !== null && appInstalledVersions.includes(release.version);
        // T1.5A (corrección): la instalación en curso de ESTA versión se
        // muestra con su progreso real + «Cancelar»; con OTRA instalación
        // en curso, el botón se deshabilita (el backend solo permite una
        // operación a la vez: plaza compartida `installInProgress` /
        // `operationInProgress`).
        const isThisJob =
          installJob !== null &&
          release.version !== null &&
          installJob.engineId === engine.id &&
          installJob.version === release.version;
        return (
          <span className="law-engine__buttons">
            {isThisJob && installJob !== null ? (
              <InstallProgressCell
                job={installJob}
                onCancel={cancelInstall}
              />
            ) : installedByApp ? (
              <Button
                variant="secondary"
                size="sm"
                disabled
                title={t.alreadyInstalledTitle}
              >
                {advanced ? t.installedCheck : t.alreadyInstalled}
              </Button>
            ) : (
              <Button
                variant={installable ? "primary" : "secondary"}
                size="sm"
                disabled={!installable || busy}
                title={
                  busy
                    ? t.busyTitle
                    : !advanced
                      ? installable
                        ? t.installSimpleTitle
                        : t.blockSimple
                      : installable
                        ? engine.id === "llama-cpp"
                          ? t.installLlamaTitle
                          : isStrataEngine(engine.id)
                            ? t.installStrataTitle
                            : t.installBasaltTitle
                        : installBlockReason(release, recommendation, i18n)
                }
                onClick={() => {
                  if (release.version !== null) install(engine.id, release.version);
                }}
              >
                {t.install}
              </Button>
            )}
            {advanced && installable && recommendation !== null && (
              <span className="law-engine__warning-detail" title={uiText(recommendation.detail, i18n)}>
                {recommendation.assetName}
              </span>
            )}
          </span>
        );
      },
    },
  ];
  if (advanced) {
    columns.push(
      {
        key: "tag",
        header: t.colTag,
        render: (release) => <code>{release.tag}</code>,
      },
      {
        key: "packages",
        header: t.colPackages,
        render: (release) => (
          <ReleasePackages release={release} compatibility={compatibility} />
        ),
      },
    );
  }

  const sourceLabel = engine.catalogSource != null ? catalogSourceLabel(engine.catalogSource) : null;
  // Con un error a la vista sí se ha consultado: solo que no salió.
  const neverQueried = report !== null && report.fetchedAtMs === null && report.error === null;

  return (
    <Card
      className="law-engine__remote-catalog"
      title={t.title(engine.displayName)}
      description={
        !advanced
          ? t.descriptionSimple
          : engine.id === "llama-cpp"
            ? t.descriptionLlama
            : isStrataEngine(engine.id)
              ? t.descriptionStrata
              : t.descriptionBasalt
      }
      actions={
        report !== null && report.releases.length > 0 && !loading ? (
          <Badge variant={report.stale ? "warning" : "accent"}>
            {t.releases(report.releases.length, report.stale)}
          </Badge>
        ) : undefined
      }
    >
      {!desktopRuntime && (
        <p className="law-engine__hint">{t.desktopOnly}</p>
      )}

      {desktopRuntime && (
        <>
          <div className="law-engine__buttons">
            <Button
              variant="primary"
              size="sm"
              disabled={loading}
              onClick={() => void refresh()}
            >
              <RefreshCw size={14} aria-hidden="true" />
              {loading ? t.querying : report?.fetchedAtMs != null ? t.refresh : t.query}
            </Button>
            {sourceLabel !== null && (
              <span className="law-engine__hint" style={{ margin: 0 }}>
                {t.officialSource(sourceLabel)}
              </span>
            )}
          </div>

          {commandError !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" />
              {commandError}
            </p>
          )}

          {report !== null && !loading && (
            <>
              <dl className="law-engine__status">
                <div className="law-engine__status-item">
                  <dt>{t.lastQuery}</dt>
                  <dd>{formatCatalogTime(report.fetchedAtMs, i18n)}</dd>
                </div>
                <div className="law-engine__status-item">
                  <dt>{t.lastAttempt}</dt>
                  <dd>{formatCatalogTime(report.lastAttemptMs, i18n)}</dd>
                </div>
              </dl>

              {/* Repetir lo recién consultado no es un fallo. */}
              {report.error?.code === "cooldown" && (
                <p className="law-engine__hint" role="status">
                  {uiText(report.error.message, i18n)}
                </p>
              )}
              {report.error !== null && report.error.code !== "cooldown" && (
                <p className="law-engine__error" role="alert">
                  <CircleAlert size={14} aria-hidden="true" />
                  <span>
                    {report.stale && (
                      <strong>{t.staleData}</strong>
                    )}
                    {uiText(report.error.message, i18n)}
                    {advanced && (
                      <span className="law-engine__warning-detail">
                        {report.error.code}
                      </span>
                    )}
                  </span>
                </p>
              )}

              {neverQueried && (
                <p className="law-engine__hint">{t.neverQueried}</p>
              )}

              {report.stale && report.error === null && (
                <p className="law-engine__hint">{t.staleNote}</p>
              )}

              {report.truncated && (
                <p className="law-engine__hint">{t.truncated}</p>
              )}

              {report.releases.length > 0 && (
                <>
                  <Table
                    columns={columns}
                    rows={pagedReleases.rows}
                    rowKey={(release) => String(release.id)}
                  />
                  <Pager paged={pagedReleases} noun={t.versionsNoun} />
                </>
              )}

              {neverQueried ||
              (report.releases.length === 0 && report.error === null) ? (
                report.fetchedAtMs !== null ? (
                  <EmptyState
                    title={t.noReleasesTitle}
                    description={t.noReleasesDescription}
                  />
                ) : null
              ) : null}

              {advanced && (report.skippedReleases > 0 || report.skippedAssets > 0) && (
                <p className="law-engine__hint">
                  {report.skippedReleases > 0 &&
                    t.skippedReleases(report.skippedReleases)}
                  {report.skippedReleases > 0 && report.skippedAssets > 0 && " · "}
                  {report.skippedAssets > 0 &&
                    t.skippedAssets(report.skippedAssets)}
                  .
                </p>
              )}

              {/* T1.4A — Compatibilidad del catálogo conservado con este
                  equipo: en modo sencillo, una sola frase sin jerga para la
                  versión recomendada; en avanzado, el detalle completo
                  (hechos del sistema, versiones en rango, agrupación de las
                  fuera de rango y requisitos con evidencia). Solo lectura y
                  sin red: la evalúa el backend. */}
              <CompatSection
                compatibility={compatibility}
                compatError={compatError}
                advanced={advanced}
                engineName={engine.displayName}
              />

              {advanced && (
                <CatalogUpdates
                  report={report}
                  detailsOpen={detailsOpen}
                  onToggleDetails={() => setDetailsOpen((open) => !open)}
                />
              )}
            </>
          )}
        </>
      )}
    </Card>
  );
}

/** Sección «posibles actualizaciones»: catálogo remoto × instalaciones
 *  locales detectadas. Solo afirma lo comparable; nunca promete
 *  compatibilidad ni ofrece instalar. */
function CatalogUpdates({
  report,
  detailsOpen,
  onToggleDetails,
}: {
  report: CatalogReportDto;
  detailsOpen: boolean;
  onToggleDetails: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.catalog;
  if (report.updates.length === 0) {
    return report.localScan !== null ? <p className="law-engine__hint">{t.noLocal}</p> : null;
  }
  const newerCount = report.updates.filter((update) => update.newerStableAvailable).length;
  return (
    <div className="law-engine__catalog-updates">
      <h4 className="law-engine__catalog-updates-title">{t.updatesTitle}</h4>
      <p className="law-engine__hint">{newerCount === 0 ? t.noneNewer : t.newer(newerCount)}</p>
      <ul className="law-engine__catalog-updates-list">
        {report.updates.map((update) => (
          <li key={update.installationId}>
            <span className="law-engine__catalog-updates-path" title={update.exePath}>
              {update.exePath}
            </span>
            <span>
              {update.installedVersion === null
                ? t.installedUnknown
                : !update.installedVersionRecognized
                  ? t.installedUnrecognized(update.installedVersion)
                  : update.newerStableAvailable && update.latestStableVersion !== null
                    ? t.possibleUpdate(
                        update.installedVersion,
                        update.latestStableVersion,
                        update.windowsX64PackageAvailable,
                        t.tested[update.latestCompatibility],
                      )
                    : t.noUpdate(update.installedVersion, update.latestStableVersion)}
            </span>
            <span className="law-engine__warning-detail">
              {update.installationId}
              {t.versionBasis(update.installedVersionBasis)}
              {update.latestStableVersion !== null && t.latestStable(update.latestStableVersion)}
            </span>
          </li>
        ))}
      </ul>
      {report.localScan !== null && report.localScan.warnings.length > 0 && (
        <div className="law-engine__warnings">
          <div className="law-engine__warnings-summary">
            <p className="law-engine__hint">
              {t.scanWarnings(report.localScan.warnings.length)}
            </p>
            <Button variant="secondary" size="sm" onClick={onToggleDetails}>
              {detailsOpen ? t.hideDetails : t.showDetails}
            </Button>
          </div>
          {detailsOpen && (
            <ul>
              {report.localScan.warnings.map((warning, index) => (
                <li key={`${warning.code}-${index}`}>
                  <CircleAlert size={12} aria-hidden="true" />
                  <span>
                    {uiText(warning.message, i18n)}{" "}
                    <span className="law-engine__warning-detail">
                      {warning.code}
                      {warning.path !== null ? ` · ${warning.path}` : ""}
                    </span>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}

/** Un eje del veredicto de un paquete (T1.4B): insignia de su estado + el
 *  motivo declarado (el detalle del backend ya nombra el eje). Los ejes se
 *  muestran SEPARADOS: «hardware compatible» no es «paquete compatible»
 *  mientras las dependencias queden pendientes de comprobar. */
function AxisLine({ verdict }: { verdict: AxisVerdictDto }) {
  const i18n = useI18n();
  const t = i18n.t.catalog;
  return (
    <span className="law-engine__compat-release-asset">
      <Badge variant={AXIS_STATUS_VARIANT[verdict.status]}>
        {t.axisStatus[verdict.status]}
      </Badge>{" "}
      {uiText(verdict.detail, i18n)}
    </span>
  );
}

/** Sección «Compatibilidad con este equipo» (T1.4A + ejes T1.4B). Solo
 *  lectura y SIN red: la evalúa el backend (`engine_compatibility`) contra
 *  el estado conservado del catálogo (T1.3) y los hechos sonreados del
 *  equipo (`system_facts_get`).
 *
 * - **Modo sencillo**: SOLO una frase para la versión recomendada (la más
 *   reciente en rango con paquete para esta plataforma), sin jerga (nada de
 *   «manifiesto», «acelerador», «compute capability», «runtime»,
 *   identificadores de requisito) y sin listas.
 * - **Modo avanzado**: el detalle completo (hechos del sistema, versiones
 *   en rango con sus DOS ejes del veredicto, las fuera de rango agrupadas
 *   en una línea plegable y los requisitos con su evidencia).
 *
 * Honestidad: lo que no tiene hecho verificable se muestra «desconocido»/«sin
 * verificar», nunca como compatible ni como incompatible; el fallo de
 * evaluación se declara, jamás se inventa un veredicto. */
function CompatSection({
  compatibility,
  compatError,
  advanced,
  engineName,
}: {
  compatibility: CompatibilityOverviewDto | null;
  compatError: string | null;
  advanced: boolean;
  engineName: string;
}) {
  const i18n = useI18n();
  const t = i18n.t.catalog;
  return (
    <div className="law-engine__compat">
      <h4 className="law-engine__compat-title">{t.compatTitle}</h4>

      {compatError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.compatFailed(compatError)}
        </p>
      )}

      {compatibility === null && compatError === null && (
        <p className="law-engine__hint">{t.compatEvaluating}</p>
      )}

      {compatibility !== null &&
        (advanced ? (
          <CompatDetail compatibility={compatibility} />
        ) : (
          <CompatSimple compatibility={compatibility} engineName={engineName} />
        ))}
    </div>
  );
}

/** Modo sencillo: una sola frase, sin jerga y sin listas. Si el catálogo no
 *  tiene versiones conservadas, se declara (sin lists ni términos
 *  técnicos); la frase recomendada la construye `simpleRecommendationSentence`
 *  (selección por versión, nunca por orden de catálogo). */
function CompatSimple({
  compatibility,
  engineName,
}: {
  compatibility: CompatibilityOverviewDto;
  engineName: string;
}) {
  const i18n = useI18n();
  if (compatibility.releases.length === 0) {
    return <p className="law-engine__hint">{i18n.t.catalog.compatNoReleases}</p>;
  }
  return (
    <p className="law-engine__hint">
      {simpleRecommendationSentence(compatibility, engineName, i18n)}
    </p>
  );
}

/** Resumen de la agrupación de versiones fuera de rango del manifiesto
 *  (modo avanzado): una sola línea con el conteo; si TODAS son anteriores al
 *  mínimo del manifiesto y sus versiones son analizables, se dice «anteriores
 *  a {mínimo}»; en cualquier otro caso (posteriores al máximo, versión no
 *  reconocida o mezcla) se declara «fuera del rango» sin inventar cuál es la
 *  causa. */
function outOfRangeSummary(
  outOfRange: readonly ReleaseCompatibilityDto[],
  appliesToMin: string | null,
  i18n: I18n = ES,
): string {
  const t = i18n.t.catalog;
  const count = outOfRange.length;
  const allOlderThanMin =
    appliesToMin !== null &&
    outOfRange.every(
      (release) =>
        release.version !== null &&
        compareReleaseVersions(release.version, appliesToMin) < 0,
    );
  if (allOlderThanMin) {
    return t.olderThan(count, appliesToMin);
  }
  return t.outOfRange(count);
}

/** Modo avanzado: detalle completo de la evaluación. */
function CompatDetail({
  compatibility,
}: {
  compatibility: CompatibilityOverviewDto;
}) {
  const i18n = useI18n();
  const t = i18n.t.catalog;
  const [outOfRangeOpen, setOutOfRangeOpen] = useState(false);
  const [dependencyNotesOpen, setDependencyNotesOpen] = useState(false);
  const inRange = compatibility.releases.filter((release) => release.inRange);
  const outOfRange = compatibility.releases.filter((release) => !release.inRange);
  // T1.8 — 10 versiones por página, como el listado del catálogo.
  const pagedInRange = usePaged(inRange, compatibility.engineId);

  return (
    <>
      <p className="law-engine__hint">
        {t.facts(
          systemFactsLabel(compatibility.facts, i18n),
          compatibility.appliesToMin !== null || compatibility.appliesToMax !== null
            ? t.range(compatibility.appliesToMin, compatibility.appliesToMax)
            : t.rangeOpen,
        )}
      </p>

      {compatibility.releases.length === 0 ? (
        <p className="law-engine__hint">{t.noReleasesKept}</p>
      ) : (
        <>
          {inRange.length > 0 && (
            <ul className="law-engine__compat-releases">
              {pagedInRange.rows.map((release) => (
                <li key={release.releaseId}>
                  {/* El tag identifica la release (no la versión analizada:
                      la tabla de releases ya la muestra; duplicarla no
                      aporta información). */}
                  <span className="law-engine__compat-release-version">
                    {release.tag}
                  </span>
                  {release.recommended === null ? (
                    <span>{t.noRecommended}</span>
                  ) : (
                    <>
                      <Badge
                        variant={
                          PACKAGE_STATUS_VARIANT[release.recommended.status]
                        }
                      >
                        {t.packageStatus[release.recommended.status]}
                      </Badge>
                      <span
                        className="law-engine__compat-release-asset"
                        title={uiText(release.recommended.detail, i18n)}
                      >
                        {release.recommended.assetName}
                      </span>
                      {/* Los DOS ejes del veredicto del paquete recomendado
                          (T1.4B), cada uno con su motivo. El detalle global
                          del asset repetiría los mismos textos: los ejes lo
                          llevan todo. */}
                      {(() => {
                        const evaluation: PackageEvaluationDto | null =
                          release.assets.find(
                            (asset) =>
                              asset.assetName === release.recommended?.assetName,
                          ) ?? null;
                        if (
                          evaluation === null ||
                          evaluation.hardware === null ||
                          evaluation.dependencies === null
                        ) {
                          return (
                            <span className="law-engine__warning-detail">
                              {uiText(release.recommended.detail, i18n)}
                            </span>
                          );
                        }
                        return (
                          <>
                            <AxisLine verdict={evaluation.hardware} />
                            <AxisLine verdict={evaluation.dependencies} />
                          </>
                        );
                      })()}
                    </>
                  )}
                </li>
              ))}
            </ul>
          )}
          <Pager paged={pagedInRange} noun={t.versionsNoun} />

          {/* Versiones fuera del rango del manifiesto: UNA línea de resumen
              con la lista plegable (ruido aplazado, nunca oculto). */}
          {outOfRange.length > 0 && (
            <div className="law-engine__warnings">
              <div className="law-engine__warnings-summary">
                <p className="law-engine__hint">
                  {outOfRangeSummary(outOfRange, compatibility.appliesToMin, i18n)}
                </p>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setOutOfRangeOpen((open) => !open)}
                >
                  {outOfRangeOpen ? t.hideDetails : t.showDetails}
                </Button>
              </div>
              {outOfRangeOpen && (
                <ul>
                  {outOfRange.map((release) => (
                    <li key={release.releaseId}>
                      <CircleAlert size={12} aria-hidden="true" />
                      <span>
                        {release.tag}
                        {release.versionRecognized ? "" : t.versionUnrecognized}
                        {t.outOfRangeRelease}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </>
      )}

      {compatibility.requirements.length > 0 && (
        <>
          <h5 className="law-engine__compat-subtitle">{t.requirementsTitle}</h5>
          <ul className="law-engine__compat-requirements">
            {compatibility.requirements.map((requirement) => (
              <li key={requirement.id}>
                <Badge variant={REQUIREMENT_STATUS_VARIANT[requirement.status]}>
                  {t.requirementStatus[requirement.status]}
                </Badge>
                <span className="law-engine__compat-requirement-text">
                  <span>
                    <code>{requirement.id}</code> ·{" "}
                    {t.requirementKind[requirement.kind]}
                  </span>
                  <span>{uiText(requirement.detail, i18n)}</span>
                  <span className="law-engine__warning-detail">
                    {requirement.evidenceSource !== null
                      ? t.evidence(uiText(requirement.evidenceSource, i18n))
                      : t.assumed}
                    {requirement.note !== null ? ` · ${uiText(requirement.note, i18n)}` : ""}
                  </span>
                </span>
              </li>
            ))}
          </ul>
        </>
      )}

      {/* Avisos de la búsqueda de componentes en el EQUIPO (T1.4C): dependen
          del PATH del equipo, no de cada paquete. Se muestran UNA sola vez,
          agrupados y plegados (solo en modo avanzado). Un directorio que no
          existe es informativo, no un fallo. */}
      {compatibility.dependencyNotes.length > 0 && (
        <div className="law-engine__warnings">
          <div className="law-engine__warnings-summary">
            <p className="law-engine__hint">
              {t.searchNotes(compatibility.dependencyNotes.length)}
            </p>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setDependencyNotesOpen((open) => !open)}
            >
              {dependencyNotesOpen ? t.hideDetails : t.showDetails}
            </Button>
          </div>
          {dependencyNotesOpen && (
            <ul>
              {compatibility.dependencyNotes.map((note, index) => (
                <li key={`dependency-note-${index}`}>
                  <CircleAlert size={12} aria-hidden="true" />
                  <span>{uiText(note, i18n)}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </>
  );
}
