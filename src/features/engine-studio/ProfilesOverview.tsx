/**
 * Perfiles guardados de UN motor (pestaña «Perfiles», T1.8 ajustes 11 y 12):
 * lista compacta, una línea por perfil. Primero los creados
 * por la app y, aparte, los «Externos» (T6, 1d): los que usan un motor o un
 * archivo de modelo ajenos. Aquí es donde se prueban, con «Añadir motor o
 * modelo externo…». Cada línea lleva lo suyo
 * (modelo legible, contexto, versión del motor y última vez usado) con el
 * detalle plegado (nombre guardado, identificador, rutas y configuración).
 *
 * - «Eliminar…» borra un perfil tras confirmar (nunca el que está en
 *   marcha). El modelo descargado no se borra.
 * - «Quitar perfiles repetidos» propone, con confirmación y la lista de lo
 *   que se borra, dejar uno de cada grupo de perfiles equivalentes (mismos
 *   valores salvo id y nombre). NUNCA propone el último usado ni el que
 *   está en marcha.
 *
 * - «Editar…» y «Nuevo perfil» abren el editor (`EngineProfiles`).
 * - «Iniciar…» (T6, antes en el panel del supervisor) arranca ese perfil
 *   tras comprobarlo y confirmar; no se ofrece con un motor en marcha.
 *
 * Tras borrar se avisa a los demás consumidores («Tu motor», Sistema).
 */

import { useEffect, useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Copy,
  FolderPlus,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
  Wand2,
} from "lucide-react";
import { Badge, Button, Card, EmptyState } from "../../components";
import { isTauriRuntime } from "../../lib/engine";
import {
  describeRejection,
  notifyProfilesChanged,
  type GpuSelectionDto,
  type ProfileOriginDto,
} from "../../lib/profiles";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { readLastLaunch, type LastLaunchEngine } from "../../lib/lastLaunch";
import { readProfileUsage, usageKey } from "../../lib/profileUsage";
import {
  basaltDuplicateGroups,
  llamaDuplicateGroups,
  strataDuplicateGroups,
  type DuplicateGroup,
} from "../../lib/profileEquivalence";
import { engineWithVersion, profileTitle } from "../../lib/engineDisplay";
import { formatDateTime } from "../../lib/format";
import { guidedEngineLabel } from "../../lib/strataGuided";
import { DELETE_PROFILE } from "./UnreadableProfiles";
import { useKnownProfiles, type KnownProfile } from "./useKnownProfiles";
import { ProfileLaunch } from "./ProfileLaunch";
import { profileIssues } from "./profileIssues";
import { useMounted } from "./guided/useMounted";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import type { I18n } from "../../i18n";
import type { ValidationIssueDto } from "../../lib/profiles";
import { uiText } from "../../lib/uiText";

const ORIGINS: readonly ProfileOriginDto[] = ["app", "external"];


function DetailRow({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="law-engine__status-item">
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function gpuLabel(gpu: GpuSelectionDto, i18n: I18n): string {
  const t = i18n.t.profiles;
  if (gpu.kind === "auto") return t.cardsAuto;
  if (gpu.kind === "all") return t.cardsAll;
  return t.cardsList(gpu.cards.join(", "));
}

/** Avisos sobre los archivos que usa un perfil (p. ej. un modelo externo que
 *  ya no está). Solo lectura, al desplegar. */
function PathIssues({ profile }: { profile: KnownProfile }) {
  const i18n = useI18n();
  const mounted = useMounted();
  const [issues, setIssues] = useState<ValidationIssueDto[]>([]);
  useEffect(() => {
    profileIssues(profile)
      .then((found) => {
        if (mounted.current) setIssues(found);
      })
      .catch(() => {
        // Sin comprobación no se afirma nada.
      });
  }, [profile, mounted]);
  return issues.map(({ message, severity }, index) =>
    severity === "warning" ? (
      <p key={index} className="law-engine__hint">
        <CircleAlert size={14} aria-hidden="true" /> {uiText(message, i18n)}
      </p>
    ) : (
      <p key={index} className="law-engine__error" role="alert">
        <CircleAlert size={14} aria-hidden="true" />
        {uiText(message, i18n)}
      </p>
    ),
  );
}

/** Detalle plegado: lo que guarda el perfil, tal cual. */
function ProfileDetail({ profile }: { profile: KnownProfile }) {
  const i18n = useI18n();
  const t = i18n.t.profiles;
  return (
    <dl className="law-engine__status">
      <DetailRow label={t.savedName}>{profile.name || "—"}</DetailRow>
      <DetailRow label={t.identifier}>
        <code>{profile.id}</code>
      </DetailRow>
      {profile.basalt !== null && (
        <>
          <DetailRow label={t.executable}>
            <code>{profile.basalt.exePath}</code>
          </DetailRow>
          <DetailRow label={t.model}>
            <code>{profile.basalt.modelPath}</code>
          </DetailRow>
          <DetailRow label={t.configuration}>
            {t.basaltConfig(
              profile.basalt.port,
              gpuLabel(profile.basalt.gpu, i18n),
              profile.basalt.kv,
              profile.basalt.parallel,
            )}
          </DetailRow>
        </>
      )}
      {profile.strata !== null && (
        <>
          <DetailRow label={t.installation}>
            <code>{profile.strata.installRoot}</code>
          </DetailRow>
          <DetailRow label={t.runConfig}>
            <code>{profile.strata.runConfig}</code>
          </DetailRow>
          <DetailRow label={t.configuration}>
            {t.strataConfig(profile.strata.family, profile.strata.model, profile.strata.port)}
          </DetailRow>
        </>
      )}
      {profile.llama !== null && (
        <>
          <DetailRow label={t.executable}>
            <code>{profile.llama.exePath}</code>
          </DetailRow>
          <DetailRow label={t.model}>
            <code>{profile.llama.modelPath}</code>
          </DetailRow>
          <DetailRow label={t.configuration}>
            {t.llamaConfig(profile.llama.port, Object.keys(profile.llama.tuning ?? {}).length)}
          </DetailRow>
        </>
      )}
    </dl>
  );
}

export interface ProfilesOverviewProps {
  engine: LastLaunchEngine;
  /** Abre el editor con ese perfil (`null` = uno nuevo). */
  onEdit: (id: string | null) => void;
  /** Abrirlo en «Reparto entre la tarjeta y la RAM» (solo llama.cpp). */
  onProposeSplit?: (id: string) => void;
}

export function ProfilesOverview({ engine, onEdit, onProposeSplit }: ProfilesOverviewProps) {
  const mounted = useMounted();
  const desktop = isTauriRuntime();
  const { status } = useSupervisorStatus();
  const known = useKnownProfiles(desktop);
  const i18n = useI18n();
  const t = i18n.t.profiles;
  const [openId, setOpenId] = useState<string | null>(null);
  const [confirmingId, setConfirmingId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [planOpen, setPlanOpen] = useState(false);
  const [removedCount, setRemovedCount] = useState<number | null>(null);

  const runningId = status?.active === true ? status.profileId : null;
  // Se releen en cada pintado: cambian al arrancar desde otras tarjetas.
  const lastLaunch = readLastLaunch();
  const usage = readProfileUsage();

  const own = known.profiles.filter((profile) => profile.engine === engine);
  const readError = known.errors[engine];

  const duplicates = useMemo<DuplicateGroup[]>(() => {
    const kept = [lastLaunch?.engine === engine ? lastLaunch.profileId : null, runningId].filter(
      (id): id is string => id !== null,
    );
    switch (engine) {
      case "basalt":
        return basaltDuplicateGroups(known.basaltProfiles ?? [], kept);
      case "strata":
        return strataDuplicateGroups(known.strataProfiles ?? [], kept);
      case "llama-cpp":
        return llamaDuplicateGroups(known.llamaProfiles ?? [], kept);
    }
    // `lastLaunch` se relee en cada pintado; basta con su identidad.
  }, [engine, known.basaltProfiles, known.strataProfiles, known.llamaProfiles, lastLaunch?.engine, lastLaunch?.profileId, runningId]);
  const removable = duplicates.reduce((total, group) => total + group.remove.length, 0);

  const deleteOne = DELETE_PROFILE[engine];

  const removeProfile = async (profile: KnownProfile) => {
    setBusy(true);
    setDeleteError(null);
    try {
      await deleteOne(profile.id);
      if (!mounted.current) return;
      setConfirmingId(null);
      notifyProfilesChanged();
    } catch (rejection) {
      if (mounted.current) setDeleteError(describeRejection(rejection, i18n));
    } finally {
      if (mounted.current) setBusy(false);
    }
  };

  const removeDuplicates = async () => {
    setBusy(true);
    setDeleteError(null);
    let removed = 0;
    try {
      for (const group of duplicates) {
        for (const ref of group.remove) {
          await deleteOne(ref.id);
          removed += 1;
        }
      }
      if (mounted.current) setPlanOpen(false);
    } catch (rejection) {
      // Se para en el primer rechazo y se dice cuántos se quitaron.
      if (mounted.current) setDeleteError(describeRejection(rejection, i18n));
    } finally {
      notifyProfilesChanged();
      if (mounted.current) {
        setRemovedCount(removed);
        setBusy(false);
      }
    }
  };

  const titleOf = (ref: { id: string }) => {
    const profile = own.find((item) => item.id === ref.id);
    return profile === undefined ? ref.id : profileTitle(profile);
  };

  return (
    <Card
      className="law-profiles-overview"
      title={t.savedTitle}
      description={t.savedDescription(guidedEngineLabel(engine))}
      actions={
        <div className="law-guided__buttons">
          {removable > 0 && (
            <Button
              variant="secondary"
              size="sm"
              disabled={busy}
              onClick={() => {
                setRemovedCount(null);
                setDeleteError(null);
                setPlanOpen(true);
              }}
              icon={<Copy size={14} aria-hidden="true" />}
            >
              {t.removeDuplicates}
            </Button>
          )}
          <Button
            variant="secondary"
            size="sm"
            disabled={!desktop || busy}
            onClick={() => void known.reload()}
            icon={<RefreshCw size={14} aria-hidden="true" />}
          >
            {t.refresh}
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={!desktop}
            onClick={() => onEdit(null)}
            icon={<Plus size={14} aria-hidden="true" />}
          >
            {t.newOne}
          </Button>
        </div>
      }
    >
      {!desktop ? (
        <EmptyState
          title={t.unavailableTitle}
          description={t.unavailableDescription}
        />
      ) : !known.settled ? (
        <p className="law-engine__hint" role="status">
          {t.readingProfiles}
        </p>
      ) : (
        <>
          {planOpen && (
            <div
              className="law-profiles-overview__plan"
              role="group"
              aria-label={t.confirmDuplicatesLabel}
            >
              <p>{t.duplicatesPlan(removable)}</p>
              <ul>
                {duplicates.map((group) => (
                  <li key={group.keep.id}>
                    <strong>{titleOf(group.keep)}</strong>
                    {t.kept} <code>{group.keep.id}</code>
                    {t.removed(group.remove.length)}{" "}
                    {group.remove.map((ref, index) => (
                      <span key={ref.id}>
                        {index > 0 && ", "}
                        <code>{ref.id}</code>
                      </span>
                    ))}
                    .
                  </li>
                ))}
              </ul>
              <div className="law-guided__buttons">
                <Button
                  variant="danger"
                  size="sm"
                  disabled={busy}
                  onClick={() => void removeDuplicates()}
                >
                  {busy ? t.removing : t.confirmRemove(removable)}
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={busy}
                  onClick={() => setPlanOpen(false)}
                >
                  {i18n.t.common.cancel}
                </Button>
              </div>
            </div>
          )}
          {removedCount !== null && removedCount > 0 && (
            <p className="law-engine__hint" role="status">
              {t.removedCount(removedCount)}
            </p>
          )}
          {readError !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" />
              {t.readFailed(guidedEngineLabel(engine), readError)}
            </p>
          )}
          {ORIGINS.map((origin) => {
            const list = own
              .filter((profile) => profile.origin === origin)
              .sort(
                (a, b) =>
                  a.model.localeCompare(b.model, i18n.language) ||
                  a.createdAtMs - b.createdAtMs,
              );
            return (
              <section
                key={origin}
                className="law-profiles-overview__group"
                aria-label={t.origin[origin].title}
              >
                <h4 className="law-profiles-overview__engine">
                  {t.origin[origin].title} <Badge variant="neutral">{list.length}</Badge>
                </h4>
                {origin === "external" && <p className="law-engine__hint">{t.externalNote}</p>}
                {list.length === 0 ? (
                  readError === null && <p className="law-engine__hint">{t.origin[origin].none}</p>
                ) : (
                  <ul className="law-profiles-overview__list">
                    {list.map((profile) => {
                      const key = usageKey(profile.engine, profile.id);
                      const usedAt = usage[key];
                      const isOpen = openId === key;
                      const running = runningId === profile.id;
                      return (
                        <li key={key} className="law-profiles-overview__row">
                          <button
                            type="button"
                            className="law-profiles-overview__line"
                            aria-expanded={isOpen}
                            onClick={() => setOpenId(isOpen ? null : key)}
                          >
                            {isOpen ? (
                              <ChevronDown size={14} aria-hidden="true" />
                            ) : (
                              <ChevronRight size={14} aria-hidden="true" />
                            )}
                            <span className="law-profiles-overview__model">{profile.model}</span>
                            <span className="law-profiles-overview__facts">
                              {profile.contextTokens === null
                                ? t.automaticContext
                                : t.tokens(numberFormat(i18n.language).format(profile.contextTokens))}{" "}
                              ·{" "}
                              {engineWithVersion(guidedEngineLabel(profile.engine), profile.engineVersion)} ·{" "}
                              {usedAt === undefined
                                ? t.neverUsed
                                : t.usedAt(formatDateTime(usedAt, i18n.language))}
                            </span>
                            {running && <Badge variant="success">{t.running}</Badge>}
                            {!running &&
                              lastLaunch?.engine === profile.engine &&
                              lastLaunch.profileId === profile.id && (
                                <Badge variant="neutral">{t.lastUsed}</Badge>
                              )}
                          </button>
                          {isOpen && (
                            <div className="law-profiles-overview__detail">
                              <ProfileDetail profile={profile} />
                              <PathIssues profile={profile} />
                              {!running && <ProfileLaunch profile={profile} title={profileTitle(profile)} />}
                              {confirmingId === key ? (
                                <div
                                  className="law-guided__buttons"
                                  role="group"
                                  aria-label={t.confirmDeleteLabel}
                                >
                                  <span>{t.confirmDeleteOne}</span>
                                  <Button
                                    variant="danger"
                                    size="sm"
                                    disabled={busy}
                                    onClick={() => void removeProfile(profile)}
                                  >
                                    {busy ? t.deleting : t.confirmDelete}
                                  </Button>
                                  <Button
                                    variant="secondary"
                                    size="sm"
                                    onClick={() => setConfirmingId(null)}
                                  >
                                    {i18n.t.common.cancel}
                                  </Button>
                                </div>
                              ) : (
                                <div className="law-guided__buttons">
                                  <Button
                                    variant="secondary"
                                    size="sm"
                                    disabled={busy}
                                    onClick={() => onEdit(profile.id)}
                                    icon={<Pencil size={14} aria-hidden="true" />}
                                  >
                                    {t.editEllipsis}
                                  </Button>
                                  {profile.engine === "llama-cpp" && onProposeSplit !== undefined && (
                                    <Button
                                      variant="secondary"
                                      size="sm"
                                      disabled={busy || running}
                                      onClick={() => onProposeSplit(profile.id)}
                                      icon={<Wand2 size={14} aria-hidden="true" />}
                                    >
                                      {t.proposeSplit}
                                    </Button>
                                  )}
                                  <Button
                                    variant="secondary"
                                    size="sm"
                                    disabled={busy || running}
                                    title={running ? t.cannotDeleteRunning : undefined}
                                    onClick={() => {
                                      setDeleteError(null);
                                      setConfirmingId(key);
                                    }}
                                    icon={<Trash2 size={14} aria-hidden="true" />}
                                  >
                                    {t.deleteEllipsis}
                                  </Button>
                                </div>
                              )}
                            </div>
                          )}
                        </li>
                      );
                    })}
                  </ul>
                )}
                {origin === "external" && (
                  <div className="law-guided__buttons">
                    <Button
                      variant="secondary"
                      size="sm"
                      icon={<FolderPlus size={14} aria-hidden="true" />}
                      onClick={() => onEdit(null)}
                    >
                      {t.addExternal}
                    </Button>
                  </div>
                )}
              </section>
            );
          })}
          {deleteError !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" />
              {t.deleteFailed(deleteError)}
            </p>
          )}
        </>
      )}
    </Card>
  );
}
