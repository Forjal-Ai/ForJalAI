/**
 * Motores (T6): un desplegable para elegir motor y, debajo, SOLO lo de ese
 * motor, en pestañas:
 *
 * - «Resumen»: qué conviene hacer ahora (instalar, preparar, «Actualizar a X»
 *   o configurar un modelo).
 * - «Versiones»: las instaladas y las publicadas.
 * - «Perfiles» (Avanzado): los suyos, y su editor.
 *
 * Lo pendiente de los motores que no se están mirando sale en un aviso, para
 * que elegir uno no esconda nada.
 *
 * - Solo cuentan las instalaciones hechas por la app. Las ajenas se usan
 *   desde Perfiles › Externos.
 * - Con versión nueva se dice qué será de los modelos: los de llama.cpp prueban
 *   la nueva al cargarlos (`ModelVersions`); los de Basalt y Strata siguen en la
 *   suya.
 * - «Instalar de todos modos…» (1c) solo sale si Rust dice que lo ÚNICO que
 *   falla es la tarjeta gráfica, y pide confirmación explicando el riesgo. El
 *   recomendador no cambia por ello.
 */

import { useState } from "react";
import { ArrowRight, CircleAlert, Info, SlidersHorizontal } from "lucide-react";
import { Badge, Button, Select, Tabs } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { I18n } from "../../i18n";
import { errorText } from "../../lib/contractError";
import { useKeptState } from "../../lib/keptState";
import { formatCatalogSize } from "../../lib/engineCatalog";
import { simplePrepareFailurePhrase } from "../../lib/engineInstaller";
import { ENGINE_ROW_STATE_VARIANT, incompatibilityText } from "../../lib/engineOverview";
import { uiText } from "../../lib/uiText";
import { usePreferences } from "../../lib/preferences";
import { EngineProfiles } from "./EngineProfiles";
import { InstalledVersions, missingGuidance } from "./InstalledVersions";
import { InstallOutcome, InstallProgressCell, PrepareProgress } from "./InstallProgress";
import { ModelVersions } from "./ModelVersions";
import { hasProfiles } from "./ProfileEditor";
import { RemoteCatalog } from "./RemoteCatalog";
import type { EngineChoice } from "./useEngineChoice";
import { EngineSwapNotice } from "./EngineSwapNotice";
import type { EngineOffersState } from "./useEngineOffers";
import { installedVersions, type EngineRow } from "./useEngineRows";

type EngineTab = "overview" | "versions" | "profiles";

/** Aviso antes de instalar un motor que no es compatible con el equipo. El
 *  foco va a «Cancelar»: aceptar es siempre un gesto deliberado. */
function InstallAnywayConfirm({
  row,
  reason,
  offer,
  disabled,
  onConfirm,
  onCancel,
}: {
  row: EngineRow;
  reason: string;
  offer: { version: string; sizeBytes: number | null };
  disabled: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.engines.anyway;
  const name = row.engine.displayName;
  return (
    <div className="law-engines__confirm" role="group" aria-label={t.label(name)}>
      <p>
        <strong>{t.title(name, offer.version)}</strong>
      </p>
      <ul>
        <li>{t.why(name, reason)}</li>
        <li>{t.risk}</li>
        <li>{offer.sizeBytes === null ? t.sizeUnknown : t.size(formatCatalogSize(offer.sizeBytes, i18n))}</li>
        <li>{t.undo}</li>
      </ul>
      <div className="law-guided__buttons">
        <Button variant="secondary" size="sm" autoFocus onClick={onCancel}>
          {i18n.t.common.cancel}
        </Button>
        <Button variant="danger" size="sm" disabled={disabled} onClick={onConfirm}>
          {t.confirm}
        </Button>
      </div>
    </div>
  );
}

/** La operación es única en el backend: la de OTRO motor también bloquea. */
function isBusy({ installJob, prepare }: EngineOffersState): boolean {
  return installJob !== null || prepare.prepareBusy;
}

function preparingJob(row: EngineRow, { prepare }: EngineOffersState) {
  return row.installation !== null && prepare.prepareJob?.installationId === row.installation.id
    ? prepare.prepareJob
    : null;
}

/** Estado de un motor en una palabra (desplegable y avisos). */
function stateText(row: EngineRow, i18n: I18n): string {
  const t = i18n.t.engines;
  return row.installation === null && row.incompatibility !== null
    ? t.notCompatible
    : t.rowState[row.state];
}

/** «Resumen»: qué conviene hacer ahora con el motor. */
function EngineOverview({
  row,
  offers,
  onConfigure,
  onOpenVersions,
}: {
  row: EngineRow;
  offers: EngineOffersState;
  onConfigure: (() => void) | null;
  onOpenVersions: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.engines;
  const name = row.engine.displayName;
  const { installJob, prepare } = offers;
  const [confirming, setConfirming] = useState(false);
  const busy = isBusy(offers);
  const installing = installJob !== null && installJob.engineId === row.engine.id ? installJob : null;
  const preparing = preparingJob(row, offers);
  const reason =
    row.incompatibility === null ? null : incompatibilityText(row.incompatibility, i18n);
  const version = row.recommendedVersion;
  const anyway =
    reason !== null &&
    row.installAnyway !== null &&
    !installedVersions(row.installations).includes(row.installAnyway.version)
      ? row.installAnyway
      : null;
  const fit = offers.swap.fitOf(row.engine.id);
  // llama.cpp lo trae todo: si le falta algo, lo pone el usuario. Y si a Strata le falta el motor
  // de la tarjeta, su aviso ya trae el botón que prepara.
  const preparable = row.engine.id !== "llama-cpp" && fit?.problem !== "missing";
  const hasAction =
    (version !== null && (row.state === "notInstalled" || row.state === "updateAvailable")) ||
    (row.state === "needsPrepare" && preparable) ||
    anyway !== null;
  const guidance = row.dependencies === null ? null : missingGuidance(row.dependencies, i18n);
  const usable = row.installation !== null && row.state !== "needsPrepare";
  const wrongCard = fit !== null;
  const why = row.offerProblem === null ? "" : ` ${uiText(row.offerProblem, i18n)}`;
  const updates = row.offerPending
    ? t.updatePending
    : row.offerUnknown
      ? t.updateUnknown + why
      : version !== null
        ? t.upToDate
        : null;

  return (
    <div className="law-engines__overview">
      <EngineSwapNotice swap={offers.swap} fit={fit} tellsError={false} />
      {reason !== null && !confirming && (
        <p className="law-engine__hint">{t.incompatible(name, reason)}</p>
      )}

      {/* Con el aviso puesto, el progreso va en él. */}
      {(installing !== null || preparing !== null) && wrongCard ? null : installing !== null ? (
        <InstallProgressCell job={installing} onCancel={offers.cancelInstall} />
      ) : preparing !== null ? (
        <PrepareProgress job={preparing} onCancel={() => void prepare.cancelPrepare()} />
      ) : confirming && reason !== null && anyway !== null ? (
        <InstallAnywayConfirm
          row={row}
          reason={reason}
          offer={anyway}
          disabled={busy}
          onCancel={() => setConfirming(false)}
          onConfirm={() => {
            setConfirming(false);
            offers.install(row.engine.id, anyway.version, true);
          }}
        />
      ) : hasAction ? (
        <div className="law-guided__buttons">
          {row.state === "notInstalled" && version !== null && (
            <Button
              variant="primary"
              size="sm"
              disabled={busy}
              onClick={() => offers.install(row.engine.id, version)}
            >
              {t.install(name, version)}
            </Button>
          )}
          {row.state === "updateAvailable" && version !== null && (
            <Button
              variant="primary"
              size="sm"
              disabled={busy}
              onClick={() => offers.install(row.engine.id, version)}
            >
              {t.updateTo(version)}
            </Button>
          )}
          {row.state === "needsPrepare" && preparable && (
            <Button
              variant="primary"
              size="sm"
              disabled={busy}
              onClick={() => {
                if (row.installation !== null) offers.runPrepare(row.installation);
              }}
            >
              {t.prepare}
            </Button>
          )}
          {anyway !== null && (
            <Button variant="secondary" size="sm" disabled={busy} onClick={() => setConfirming(true)}>
              {t.anyway.open}
            </Button>
          )}
        </div>
      ) : null}

      {row.state === "needsPrepare" && guidance !== null && (
        <p className="law-engine__hint">
          <Info size={14} aria-hidden="true" /> {guidance}
        </p>
      )}
      {row.state === "updateAvailable" && row.installation?.version != null && (
        <p className="law-engine__hint">
          <Info size={14} aria-hidden="true" />{" "}
          {row.engine.id === "llama-cpp"
            ? t.updateNoteLlama(row.installation.version)
            : t.updateNote(name, row.installation.version)}
        </p>
      )}
      {row.state === "notInstalled" && version === null && reason === null && (
        <p className="law-engine__hint">
          {row.offerPending
            ? t.offerPending
            : row.offerUnknown
              ? t.offerUnknown + why
              : row.missingComponent !== null
                ? uiText(row.missingComponent, i18n)
                : t.noOffer}
        </p>
      )}

      {row.state === "ready" && reason === null && !wrongCard && updates !== null && (
        <p className="law-engine__hint">{updates}</p>
      )}
      {usable && onConfigure !== null && (
        <div className="law-guided__buttons">
          <Button
            variant="secondary"
            size="sm"
            icon={<SlidersHorizontal size={14} aria-hidden="true" />}
            onClick={onConfigure}
          >
            {t.configureWith(name)}
          </Button>
        </div>
      )}
      {row.engine.id === "llama-cpp" && (
        <ModelVersions installations={row.installations} onOpenVersions={onOpenVersions} />
      )}
    </div>
  );
}

/** Lo pendiente de los motores que no se están mirando. */
function OtherEngines({
  rows,
  offers,
  onOpen,
}: {
  rows: readonly EngineRow[];
  offers: EngineOffersState;
  onOpen: (engineId: string) => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.engines;
  const notices = rows.flatMap((row) => {
    const text =
      offers.installJob?.engineId === row.engine.id
        ? t.installingNow
        : preparingJob(row, offers) !== null
          ? t.preparingNow
          : row.state === "updateAvailable" || row.state === "needsPrepare"
            ? t.rowState[row.state]
            : null;
    return text === null ? [] : [{ id: row.engine.id, name: row.engine.displayName, text }];
  });
  if (notices.length === 0) return null;
  return (
    <ul className="law-engines__others" aria-label={t.othersLabel}>
      {notices.map(({ id, name, text }) => (
        <li key={id}>
          <Info size={14} aria-hidden="true" />
          <span>
            <strong>{name}</strong>: {text}
          </span>
          <Button
            variant="ghost"
            size="sm"
            icon={<ArrowRight size={14} aria-hidden="true" />}
            onClick={() => onOpen(id)}
          >
            {t.goTo(name)}
          </Button>
        </li>
      ))}
    </ul>
  );
}

function SelectedEngine({
  row,
  rows,
  offers,
  tab,
  onTab,
  onSelect,
  onConfigure,
  onOpenSpeedTests,
}: {
  row: EngineRow;
  rows: readonly EngineRow[];
  offers: EngineOffersState;
  tab: EngineTab;
  onTab: (tab: EngineTab) => void;
  onSelect: (engineId: string) => void;
  onConfigure: (() => void) | null;
  onOpenSpeedTests?: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.engines;
  const advanced = usePreferences().userMode === "advanced";
  const { id, displayName: name } = row.engine;
  const profiles = advanced && hasProfiles(id) ? id : null;
  const problem = offers.swap.fitOf(id)?.problem;
  const shown = tab === "profiles" && profiles === null ? "overview" : tab;
  // «Perfiles» se monta al abrirla y ya no se desmonta: puede haber un perfil
  // a medio escribir.
  const [profilesOpened, setProfilesOpened] = useState(tab === "profiles");
  const changeTab = (next: EngineTab) => {
    if (next === "profiles") setProfilesOpened(true);
    onTab(next);
  };

  return (
    <div className="law-engines__row" role="group" aria-label={name}>
      <div className="law-engines__head">
        <Select
          label={t.engine}
          className="law-engines__select"
          // El estado del elegido ya está al lado: solo se dice el de los demás.
          options={rows.map((option) => ({
            value: option.engine.id,
            label:
              option.engine.id === id
                ? option.engine.displayName
                : `${option.engine.displayName} · ${stateText(option, i18n)}`,
          }))}
          value={id}
          onValueChange={onSelect}
        />
        <div className="law-engines__facts">
          {row.installation?.version != null && <span>{t.version(row.installation.version)}</span>}
          {(row.installation !== null || row.incompatibility === null) && (
            <Badge variant={ENGINE_ROW_STATE_VARIANT[row.state]}>{t.rowState[row.state]}</Badge>
          )}
          {(problem === "unused" || problem === "missing") && (
            <Badge variant="warning">{t.cardFit.badge[problem]}</Badge>
          )}
          {row.incompatibility !== null && <Badge variant="warning">{t.notCompatible}</Badge>}
        </div>
      </div>

      <Tabs
        tabs={[
          { id: "overview", label: t.tabs.overview },
          { id: "versions", label: t.tabs.versions },
          ...(profiles === null ? [] : [{ id: "profiles", label: t.tabs.profiles }]),
        ]}
        activeId={shown}
        onActiveChange={(next) => changeTab(next as EngineTab)}
      >
        {shown === "overview" && (
          <EngineOverview
            key={id}
            row={row}
            offers={offers}
            onConfigure={onConfigure}
            onOpenVersions={() => changeTab("versions")}
          />
        )}
        {shown === "versions" && (
          <div key={id} className="law-engines__versions">
            <InstalledVersions row={row} offers={offers} busy={isBusy(offers)} />
            <RemoteCatalog
              engine={row.engine}
              appInstalledVersions={installedVersions(row.installations)}
              offers={offers}
            />
          </div>
        )}
        {profilesOpened && profiles !== null && (
          <div hidden={shown !== "profiles"}>
            <EngineProfiles engine={profiles} onOpenSpeedTests={onOpenSpeedTests} />
          </div>
        )}
      </Tabs>
    </div>
  );
}

export interface EnginePanelProps {
  offers: EngineOffersState;
  choice: EngineChoice;
  /** Abre el asistente; `null` = ya está abierto o hay un motor en marcha. */
  onConfigure?: (() => void) | null;
  /** Ir a «Pruebas de velocidad». */
  onOpenSpeedTests?: () => void;
}

export function EnginePanel({ offers, choice, onConfigure = null, onOpenSpeedTests }: EnginePanelProps) {
  const i18n = useI18n();
  const t = i18n.t.engines;
  const advanced = usePreferences().userMode === "advanced";
  const [tab, setTab] = useKeptState<EngineTab>("engines.tab", "overview");
  const { rows, error, prepare } = offers;
  if (!offers.supported) return null;
  const selected = rows?.find((row) => row.engine.id === choice.selectedId);

  return (
    <section className="law-engines" aria-label={t.cardsLabel}>
      {selected === undefined && rows?.length !== 0 && (
        <p className="law-engine__hint" role="status">
          {t.checkingEngines}
        </p>
      )}
      {rows !== null && selected !== undefined && (
        <>
          <SelectedEngine
            row={selected}
            rows={rows}
            offers={offers}
            tab={tab}
            onTab={setTab}
            onSelect={choice.select}
            onConfigure={onConfigure}
            onOpenSpeedTests={onOpenSpeedTests}
          />
          <OtherEngines
            rows={rows.filter((row) => row !== selected)}
            offers={offers}
            onOpen={(id) => {
              choice.select(id);
              setTab("overview");
            }}
          />
        </>
      )}
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.readFailed(error)}
        </p>
      )}
      <InstallOutcome offers={offers} />
      {prepare.prepareMessage !== null && (
        <p className="law-engine__hint" role="status">
          {prepare.prepareMessage}
        </p>
      )}
      {prepare.prepareError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          <span>
            {prepare.prepareErrorIsRetry ? t.retryPrefix : null}
            {t.prepareFailed(simplePrepareFailurePhrase(prepare.prepareError.code, i18n))}
            {advanced && (
              <span className="law-engine__warning-detail">
                {errorText(prepare.prepareError, i18n)} · {prepare.prepareError.code}
              </span>
            )}
          </span>
        </p>
      )}
    </section>
  );
}
