/** Empezar un proyecto de cero (T10): se escribe su nombre y ForJalAI crea la carpeta. De
 *  entrada en `Documentos\\ForJalAI`; se puede elegir otro sitio, y lo recuerda (fase 2). */
import { useEffect, useId, useState } from "react";
import { FolderPlus, FolderSearch } from "lucide-react";
import { Button } from "../../components";
import { errorText } from "../../lib/contractError";
import { projectBirthplace, type BirthplaceDto } from "../../lib/projects";
import { getProjectStore } from "../../lib/projectStore";
import { useI18n } from "../../i18n/I18nProvider";

/** Espejo de `protected/projects.rs`. */
const MAX_NAME = 60;

export function NewProject({ disabled, onDone }: { disabled: boolean; onDone?: () => void }) {
  const i18n = useI18n();
  const t = i18n.t.coding.create;
  const id = useId();
  const [name, setName] = useState("");
  const [place, setPlace] = useState<BirthplaceDto | null>(null);
  const [error, setError] = useState<unknown>(null);
  const clean = name.trim();
  const title = t.chooseTitle;
  useEffect(() => {
    let gone = false;
    projectBirthplace("see", title).then(
      (seen) => !gone && setPlace(seen),
      // Sin saberlo se crea igual, en la de siempre.
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [title]);
  const change = (action: "choose" | "reset") => () => {
    setError(null);
    projectBirthplace(action, title).then(setPlace, setError);
  };
  return (
    <form
      className="law-coding__new"
      onSubmit={(event) => {
        event.preventDefault();
        if (clean === "" || disabled) return;
        onDone?.();
        void getProjectStore().create(clean);
      }}
    >
      <label htmlFor={id}>{t.name}</label>
      <div>
        <input
          id={id}
          type="text"
          className="law-input"
          value={name}
          maxLength={MAX_NAME}
          placeholder={t.placeholder}
          autoComplete="off"
          spellCheck={false}
          autoFocus
          onChange={(event) => setName(event.target.value)}
        />
        <Button type="submit" variant="primary" disabled={disabled || clean === ""}>
          <FolderPlus size={16} aria-hidden="true" />
          {t.create}
        </Button>
      </div>
      {place !== null && (
        <div className="law-coding__place" role="group" aria-label={t.where}>
          <p>
            <span>{t.where}</span>
            {/* La ruta puede no caber: lo que importa es el final. */}
            <code title={place.path}>
              <bdi>{`${place.path}\\${clean === "" ? t.placeholder : clean}`}</bdi>
            </code>
          </p>
          <Button type="button" size="sm" disabled={disabled} onClick={change("choose")}>
            <FolderSearch size={14} aria-hidden="true" />
            {t.choose}
          </Button>
          {!place.usual && (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={disabled}
              onClick={change("reset")}
            >
              {t.usual}
            </Button>
          )}
        </div>
      )}
      {error !== null && (
        <p className="law-workspace__error" role="alert">
          {errorText(error, i18n)}
        </p>
      )}
    </form>
  );
}
