/**
 * Aviso de los perfiles guardados que no se pueden leer (Sencillo y Avanzado).
 *
 * Uno dañado no esconde a los demás: se salta y aquí se dice cuál es, con
 * «Eliminar…». Si el archivo solo está ocupado, lo que se ofrece es volver a
 * leerlo: puede estar bien.
 */

import { useState } from "react";
import { CircleAlert, RefreshCw, Trash2 } from "lucide-react";
import { Button, Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { LastLaunchEngine } from "../../lib/lastLaunch";
import { llamaProfilesDelete } from "../../lib/llamaService";
import {
  describeRejection,
  notifyProfilesChanged,
  profilesDelete,
  type UnreadableProfileDto,
} from "../../lib/profiles";
import { guidedEngineLabel } from "../../lib/strataGuided";
import { strataProfilesDelete } from "../../lib/strataService";
import { uiText } from "../../lib/uiText";
import { useMounted } from "./guided/useMounted";

/** Borrar un perfil de cada motor. Sirve también con el archivo dañado. */
export const DELETE_PROFILE: Readonly<Record<LastLaunchEngine, (id: string) => Promise<unknown>>> = {
  basalt: profilesDelete,
  strata: strataProfilesDelete,
  "llama-cpp": llamaProfilesDelete,
};

export function UnreadableProfiles({
  profiles,
  runningId,
}: {
  profiles: readonly UnreadableProfileDto[];
  /** El del motor en marcha: no se borra. */
  runningId: string | null;
}) {
  const i18n = useI18n();
  const t = i18n.t.engines.unreadable;
  const own = i18n.t.profiles;
  const mounted = useMounted();
  const [confirming, setConfirming] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (profiles.length === 0) return null;

  const remove = async (profile: UnreadableProfileDto) => {
    setBusy(true);
    setError(null);
    try {
      await DELETE_PROFILE[profile.engine](profile.id);
      if (mounted.current) setConfirming(null);
      notifyProfilesChanged();
    } catch (rejection) {
      if (mounted.current) setError(describeRejection(rejection, i18n));
    } finally {
      if (mounted.current) setBusy(false);
    }
  };

  return (
    <Card
      className="law-unreadable"
      role="region"
      aria-label={t.title(profiles.length)}
      title={t.title(profiles.length)}
      description={t.rest}
    >
      <ul>
        {profiles.map((profile) => {
          const key = `${profile.engine}:${profile.id}`;
          return (
            <li key={key}>
              <p>
                <strong>{profile.id}</strong> ({guidedEngineLabel(profile.engine)}) — {uiText(profile.message, i18n)}
              </p>
              {confirming === key ? (
                <div className="law-guided__buttons" role="group" aria-label={own.confirmDeleteLabel}>
                  <span>{own.confirmDeleteOne}</span>
                  <Button variant="danger" size="sm" disabled={busy} onClick={() => void remove(profile)}>
                    {busy ? own.deleting : own.confirmDelete}
                  </Button>
                  <Button variant="secondary" size="sm" disabled={busy} onClick={() => setConfirming(null)}>
                    {i18n.t.common.cancel}
                  </Button>
                </div>
              ) : profile.code === "storageUnavailable" ? (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={notifyProfilesChanged}
                  icon={<RefreshCw size={14} aria-hidden="true" />}
                >
                  {t.readAgain}
                </Button>
              ) : (
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={busy || runningId === profile.id}
                  title={runningId === profile.id ? own.cannotDeleteRunning : undefined}
                  onClick={() => {
                    setError(null);
                    setConfirming(key);
                  }}
                  icon={<Trash2 size={14} aria-hidden="true" />}
                >
                  {own.deleteEllipsis}
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {own.deleteFailed(error)}
        </p>
      )}
    </Card>
  );
}
