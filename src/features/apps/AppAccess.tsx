/**
 * Qué puede tocar una aplicación (T9, fase 2b): si va encerrada, sus carpetas, Internet y
 * sus claves. Cada cambio vale en el acto; si cambia cómo arranca, hay que confirmarla
 * otra vez, y eso lo decide Rust.
 */
import { useId, useState, type ReactNode } from "react";
import { FolderOpen, Plus, ShieldCheck, ShieldOff, X } from "lucide-react";
import { Button } from "../../components";
import type { AppChange, AppDto, AppVariableDto, FolderAccess } from "../../lib/apps";
import { usePreferences } from "../../lib/preferences";
import { useI18n } from "../../i18n/I18nProvider";

export interface AccessActions {
  readonly change: (change: AppChange) => void;
  readonly addFolder: () => void;
  /** `null` = se la quita. */
  readonly setFolder: (path: string, access: FolderAccess | null) => void;
  readonly setKey: (name: string, value: string | null) => void;
}

function Line({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="law-app-line">
      <span className="law-app-line__label">{label}</span>
      <div className="law-app-line__body">{children}</div>
    </div>
  );
}

/** Una clave: se escribe y no se vuelve a ver. */
function KeyRow({
  variable,
  busy,
  onSet,
}: {
  variable: AppVariableDto;
  busy: boolean;
  onSet: (value: string | null) => void;
}) {
  const t = useI18n().t.apps;
  const id = useId();
  const { name, filled } = variable;
  const [value, setValue] = useState("");
  const [writing, setWriting] = useState(false);
  const open = !filled || writing;
  return (
    <form
      className="law-app-key"
      onSubmit={(event) => {
        event.preventDefault();
        if (value === "") return;
        onSet(value);
        setValue("");
        setWriting(false);
      }}
    >
      <label htmlFor={id} className="law-app-key__name">
        {name}
      </label>
      {open ? (
        <>
          <input
            id={id}
            type="password"
            value={value}
            autoComplete="off"
            spellCheck={false}
            placeholder={t.keyMissing}
            aria-label={t.keyLabel(name)}
            onChange={(event) => setValue(event.target.value)}
          />
          <Button size="sm" type="submit" disabled={busy || value === ""}>
            {t.keySave}
          </Button>
        </>
      ) : (
        <>
          <span className="law-app-key__saved">{t.keySaved}</span>
          <Button size="sm" disabled={busy} onClick={() => setWriting(true)}>
            {t.keyChange}
          </Button>
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => onSet(null)}>
            {t.keyDrop}
          </Button>
        </>
      )}
    </form>
  );
}

/** Los argumentos y los nombres de las variables, para quien quiera tocarlos. */
function HowItStarts({
  app,
  busy,
  onChange,
}: {
  app: AppDto;
  busy: boolean;
  onChange: (change: AppChange) => void;
}) {
  const t = useI18n().t.apps;
  const id = useId();
  const [args, setArgs] = useState(app.args.join("\n"));
  const [names, setNames] = useState(app.variables.map(({ name }) => name).join("\n"));
  const listOf = (text: string) => text.split("\n").filter((line) => line.trim() !== "");
  return (
    <details className="law-app-start">
      <summary>{t.startLabel}</summary>
      <div className="law-skill-form">
        <div className="law-skill-form__field">
          <label htmlFor={`${id}-args`}>{t.args}</label>
          <textarea
            id={`${id}-args`}
            className="law-app-lines"
            rows={3}
            value={args}
            spellCheck={false}
            onChange={(event) => setArgs(event.target.value)}
          />
          <p>{t.argsHint}</p>
        </div>
        <div className="law-skill-form__field">
          <label htmlFor={`${id}-names`}>{t.variables}</label>
          <textarea
            id={`${id}-names`}
            className="law-app-lines"
            rows={2}
            value={names}
            spellCheck={false}
            onChange={(event) => setNames(event.target.value)}
          />
          <p>{t.variablesHint}</p>
        </div>
        <Button
          size="sm"
          className="law-app-start__save"
          disabled={busy}
          onClick={() =>
            onChange({ args: listOf(args), variables: listOf(names).map((name) => name.trim()) })
          }
        >
          {t.startSave}
        </Button>
      </div>
    </details>
  );
}

export function AppAccess({
  app,
  busy,
  actions,
}: {
  app: AppDto;
  busy: boolean;
  actions: AccessActions;
}) {
  const t = useI18n().t.apps;
  const advanced = usePreferences().userMode === "advanced";
  const id = useId();
  const { caged, internet, folders, needsFolder, variables } = app;
  const choice = (is: boolean, title: ReactNode, text: string, Icon: typeof ShieldCheck) => (
    <label className="law-app-choice">
      <input
        type="radio"
        name={id}
        checked={caged === is}
        disabled={busy}
        onChange={() => actions.change({ caged: is })}
      />
      <span className="law-app-choice__title">
        <Icon size={15} aria-hidden="true" />
        {title}
      </span>
      <span className="law-app-choice__text">{text}</span>
    </label>
  );
  return (
    <div className="law-app-access" role="group" aria-label={t.accessLabel}>
      {choice(
        true,
        <>
          {t.caged}
          <span className="law-skill-tag law-app-tag--good">{t.recommended}</span>
        </>,
        t.cagedText,
        ShieldCheck,
      )}
      <div className="law-app-access__inside">
        {/* A la que las recibe en su orden le hacen falta también sin encerrar. */}
        {(caged || needsFolder) && (
          <Line label={t.folders}>
            {folders.length === 0 && <p className="law-skill-view__note">{t.noFolders}</p>}
            {folders.map(({ path, access }) => (
              <div key={path} className="law-app-folder">
                <span className="law-app-folder__path" title={path}>
                  <FolderOpen size={14} aria-hidden="true" />
                  <span>{path}</span>
                </span>
                {caged && (
                  <select
                    className="law-select__control"
                    aria-label={t.folderAccess(path)}
                    value={access}
                    disabled={busy}
                    onChange={(event) =>
                      actions.setFolder(path, event.target.value as FolderAccess)
                    }
                  >
                    <option value="read">{t.access.read}</option>
                    <option value="change">{t.access.change}</option>
                  </select>
                )}
                <button
                  type="button"
                  className="law-skill-row__more"
                  aria-label={t.dropFolder(path)}
                  title={t.dropFolder(path)}
                  disabled={busy}
                  onClick={() => actions.setFolder(path, null)}
                >
                  <X size={15} aria-hidden="true" />
                </button>
              </div>
            ))}
            <Button size="sm" disabled={busy} onClick={actions.addFolder}>
              <Plus size={14} aria-hidden="true" />
              {t.addFolder}
            </Button>
          </Line>
        )}
        {caged && (
          <Line label={t.internet}>
            <span className="law-app-internet">
              <button
                type="button"
                role="switch"
                aria-checked={internet}
                aria-label={t.internet}
                aria-describedby={`${id}-internet`}
                className="law-toggle__switch"
                disabled={busy}
                onClick={() => actions.change({ internet: !internet })}
              >
                <span className="law-toggle__thumb" />
              </button>
              <span id={`${id}-internet`} className="law-skill-view__note">
                {internet ? t.internetOn : t.internetOff}
              </span>
            </span>
          </Line>
        )}
        <Line label={t.keys}>
          {variables.length === 0 ? (
            <p className="law-skill-view__note">{t.noKeys}</p>
          ) : (
            <>
              {variables.map((variable) => (
                <KeyRow
                  key={variable.name}
                  variable={variable}
                  busy={busy}
                  onSet={(value) => actions.setKey(variable.name, value)}
                />
              ))}
              <p className="law-app-hint">{t.keyHint}</p>
            </>
          )}
        </Line>
      </div>
      {choice(false, t.loose, t.looseText, ShieldOff)}
      {/* Las preparadas arrancan como se probaron: ahí no hay nada que tocar. */}
      {advanced && app.ready === null && (
        <HowItStarts
          key={`${app.args.join("\n")}|${variables.map(({ name }) => name).join("\n")}`}
          app={app}
          busy={busy}
          onChange={actions.change}
        />
      )}
    </div>
  );
}
