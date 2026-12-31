/** Un modelo no arranca con la versión nueva de llama.cpp y sigue con la suya (T16): se dice una vez,
 *  con el modelo ya cargado. */
import { Info } from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { ModelVersionDto } from "../../lib/llamaVersions";
import { useLlamaVersions } from "../../lib/useLlamaVersions";
import { useKnownProfiles } from "../engine-studio/useKnownProfiles";

export function VersionNotice() {
  const { versions, seen } = useLlamaVersions();
  const model = versions?.models.find((one) => one.news);
  const newest = versions?.installed[0]?.version;
  if (model === undefined || newest === undefined) return null;
  return <Notice model={model} newest={newest} onSeen={() => void seen(model.profileId)} />;
}

function Notice({
  model,
  newest,
  onSeen,
}: {
  model: ModelVersionDto;
  newest: string;
  onSeen: () => void;
}) {
  const i18n = useI18n();
  const { profiles } = useKnownProfiles(true);
  const profile = profiles.find((one) => one.id === model.profileId);
  // Hasta saber cómo se llama.
  if (profile === undefined) return null;
  return (
    <div className="law-chat__notice" role="status">
      <Info size={16} className="law-chat__notice-icon" aria-hidden="true" />
      <span>{i18n.t.chat.models.stayed(profile.model, newest, model.version)}</span>
      <span className="law-chat__notice-actions">
        <Button size="sm" onClick={onSeen}>
          {i18n.t.notices.closing.dismiss}
        </Button>
      </span>
    </div>
  );
}
