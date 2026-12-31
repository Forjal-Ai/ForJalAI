/**
 * Qué versión de llama.cpp usa cada modelo (T16), en su «Resumen». Solo sale con más de una
 * instalada: con una no hay nada que contar.
 *
 * Cada modelo prueba la más nueva al cargarlo. Aquí hay una línea por situación, con sus modelos
 * dentro, y se puede decidir otra cosa para cualquiera. Solo se abre sola la de los que no arrancan
 * con la nueva. Cuando ninguno usa ya una versión, se dice: ocupa sitio para nada.
 */
import { ChevronRight, CircleAlert, TriangleAlert } from "lucide-react";
import { Badge, Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { ModelVersionDto } from "../../lib/llamaVersions";
import { formatDownloadGb } from "../../lib/recommender";
import { useLlamaVersions } from "../../lib/useLlamaVersions";
import { useKnownProfiles, type KnownProfile } from "./useKnownProfiles";

/** Primero lo que hay que mirar. */
const SITUATIONS = ["failed", "next", "chosen", "current"] as const;

const situationOf = ({ newer }: ModelVersionDto): (typeof SITUATIONS)[number] => newer ?? "current";

export function ModelVersions({
  installations,
  onOpenVersions,
}: {
  /** Lo que hay instalado: si cambia, se vuelve a mirar. */
  installations: unknown;
  /** Ir a «Versiones», donde se desinstalan. */
  onOpenVersions: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.engines.modelVersions;
  const { versions, choose, changing, error } = useLlamaVersions(installations);
  const { profiles } = useKnownProfiles(versions !== null && versions.installed.length > 1);
  const [newest, previous] = versions?.installed ?? [];
  if (versions === null || newest === undefined || previous === undefined) return null;

  const all = versions.models.flatMap((model) => {
    const profile = profiles.find((known) => known.id === model.profileId);
    return profile === undefined ? [] : [{ model, profile }];
  });
  // Dos del mismo modelo solo se distinguen por el nombre que les dio el usuario.
  const nameOf = ({ model, name }: KnownProfile) =>
    all.filter(({ profile }) => profile.model === model).length > 1 ? `${model} · ${name}` : model;
  /** Lo que se puede hacer con un modelo, y con qué versión se queda. */
  const actionOf = (model: ModelVersionDto): [text: string, version: string] => {
    switch (situationOf(model)) {
      case "failed":
        return [t.tryAgain(newest.version), newest.version];
      case "next":
        return [t.keep(model.version), model.version];
      case "chosen":
        return [t.tryIt(newest.version), newest.version];
      case "current":
        return [t.back(previous.version), previous.version];
    }
  };
  const unused = versions.installed.filter(
    ({ version }) =>
      version !== newest.version && versions.models.every((model) => model.version !== version),
  );

  return (
    <div className="law-model-versions" role="group" aria-label={t.title}>
      <h4 className="law-engine__compat-subtitle">{t.title}</h4>
      {SITUATIONS.map((situation) => {
        const rows = all.filter(({ model }) => situationOf(model) === situation);
        if (rows.length === 0) return null;
        const failed = situation === "failed";
        return (
          <details key={situation} open={failed}>
            <summary>
              <ChevronRight size={14} className="law-model-versions__arrow" aria-hidden="true" />
              {failed && (
                <TriangleAlert size={14} className="law-model-versions__alert" aria-hidden="true" />
              )}
              <span>{t[situation](rows.length, newest.version)}</span>
            </summary>
            <ul>
              {rows.map(({ model, profile }) => {
                const name = nameOf(profile);
                const [text, version] = actionOf(model);
                return (
                  <li key={model.profileId}>
                    <span className="law-model-versions__name" title={name}>
                      {name}
                    </span>
                    <Badge variant="neutral">{model.version}</Badge>
                    <Button
                      variant="ghost"
                      size="sm"
                      disabled={changing}
                      // Hay un botón igual por modelo.
                      aria-label={`${text}: ${name}`}
                      onClick={() => void choose(model.profileId, version)}
                    >
                      {text}
                    </Button>
                  </li>
                );
              })}
            </ul>
          </details>
        );
      })}
      {unused.map(({ version, bytes }) => (
        <p key={version} className="law-engine__hint law-model-versions__unused">
          <span>{t.unused(version, formatDownloadGb(bytes, i18n))}</span>
          <Button variant="secondary" size="sm" onClick={onOpenVersions}>
            {t.remove}
          </Button>
        </p>
      ))}
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          <span>{t.notChanged(error)}</span>
        </p>
      )}
    </div>
  );
}
