/** Las versiones de llama.cpp y sus modelos, siempre al día: se leen al entrar y cuando cambian los
 *  perfiles, que es también lo que se avisa cuando un modelo acaba de arrancar. */
import { useCallback, useEffect, useState } from "react";
import { useI18n } from "../i18n/I18nProvider";
import { errorText } from "./contractError";
import {
  chooseLlamaVersion,
  llamaVersions,
  seenLlamaVersion,
  type LlamaVersionsDto,
} from "./llamaVersions";
import { notifyProfilesChanged, onProfilesChanged } from "./profiles";

/** `installations`: lo que hay instalado. Si cambia, se vuelve a leer. */
export function useLlamaVersions(installations?: unknown) {
  const i18n = useI18n();
  const [versions, setVersions] = useState<LlamaVersionsDto | null>(null);
  const [changing, setChanging] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    const read = async () => {
      // Si no se puede leer, no se dice nada: los modelos se cargan igual.
      const now = await llamaVersions().catch(() => null);
      if (alive) setVersions(now);
    };
    void read();
    const stop = onProfilesChanged(() => void read());
    return () => {
      alive = false;
      stop();
    };
  }, [installations]);

  const choose = useCallback(
    async (profileId: string, version: string): Promise<void> => {
      setChanging(true);
      setError(null);
      try {
        setVersions(await chooseLlamaVersion(profileId, version));
        notifyProfilesChanged();
      } catch (rejection) {
        setError(errorText(rejection, i18n));
      } finally {
        setChanging(false);
      }
    },
    [i18n],
  );

  const seen = useCallback(async (profileId: string): Promise<void> => {
    setVersions(
      (now) =>
        now && {
          ...now,
          models: now.models.map((one) =>
            one.profileId === profileId ? { ...one, news: false } : one,
          ),
        },
    );
    await seenLlamaVersion(profileId).catch(() => undefined);
  }, []);

  return { versions, choose, changing, error, seen };
}
