import { useEffect, useState } from "react";
import { llamaProfilesList, type LlamaProfileDto } from "../../lib/llamaService";
import { onProfilesChanged } from "../../lib/profiles";

/** Configuraciones de llama.cpp guardadas, al día. `null` = aún sin leer. */
export function useLlamaProfiles() {
  const [profiles, setProfiles] = useState<LlamaProfileDto[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    let current = true;
    const load = () => {
      llamaProfilesList()
        .then((list) => {
          if (!current) return;
          setProfiles(list.map((item) => item.profile));
          setError(null);
        })
        .catch((reason: unknown) => current && setError(reason));
    };
    load();
    const stop = onProfilesChanged(load);
    return () => {
      current = false;
      stop();
    };
  }, []);
  return { profiles, error };
}

/** El nombre con el que se elige una: con su identificador si hay dos iguales. */
export function profileLabel(profile: LlamaProfileDto, all: readonly LlamaProfileDto[]): string {
  const repeated = all.filter(({ name }) => name === profile.name).length > 1;
  return repeated ? `${profile.name} (${profile.id})` : profile.name;
}
