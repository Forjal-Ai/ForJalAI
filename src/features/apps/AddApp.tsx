/**
 * Añadir una aplicación (T9, fase 2b): una de las preparadas, pegar la configuración que
 * da su autor o escribirla a mano. Antes de bajar nada se dice qué es, quién lo publica y
 * cuánto ocupa. Lo pegado lo lee Rust; aquí no se ejecuta nada.
 */
import { useCallback, useEffect, useId, useState, type ReactNode } from "react";
import { LoaderCircle, TriangleAlert } from "lucide-react";
import { Button, Card } from "../../components";
import {
  appAbout,
  type AboutAppDto,
  type AddAppInput,
  type FoundAppDto,
  type HandWritten,
  type ReadyAppDto,
} from "../../lib/apps";
import { errorText } from "../../lib/contractError";
import { uiText } from "../../lib/uiText";
import { useI18n } from "../../i18n/I18nProvider";
import { formatSize } from "../workspace/attachments";
import { missingText, originText } from "./facts";

export function Working({ text, children }: { text: string; children?: ReactNode }) {
  return (
    <p className="law-skill-view__loading" role="status">
      <LoaderCircle size={16} className="law-steps__spin" aria-hidden="true" />
      {text}
      {children}
    </p>
  );
}

export function Warning({ children }: { children: ReactNode }) {
  return (
    <p className="law-app-warning" role="note">
      <TriangleAlert size={14} aria-hidden="true" />
      <span>{children}</span>
    </p>
  );
}

function Head({ title, facts }: { title: string; facts?: readonly string[] }) {
  return (
    <div>
      <h3 className="law-skill-view__title">{title}</h3>
      {facts !== undefined && facts.length > 0 && (
        <p className="law-skill-view__when">{facts.join(" · ")}</p>
      )}
    </div>
  );
}

/** Una de las preparadas, antes de bajarla. */
export function Offer({
  ready,
  busy,
  onAdd,
  onCancel,
}: {
  ready: ReadyAppDto;
  busy: boolean;
  onAdd: () => void;
  onCancel: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const { name, what } = t.ready[ready.which];
  return (
    <Card className="law-skill-view" aria-label={t.addTitle(name)}>
      <Head
        title={t.addTitle(name)}
        facts={[
          originText(ready.origin, i18n),
          t.publishedBy(ready.publisher),
          t.licence(ready.licence),
          t.size(formatSize(ready.diskBytes, i18n.language)),
        ]}
      />
      <p>{what}</p>
      {ready.missing !== null && (
        <p className="law-skill-view__when">{missingText(ready.missing, i18n)}</p>
      )}
      <div className="law-skill-view__foot">
        <span className="law-skill-view__note">{t.whereTo}</span>
        <Button variant="ghost" onClick={onCancel}>
          {i18n.t.common.cancel}
        </Button>
        <Button variant="primary" disabled={busy} onClick={onAdd}>
          {t.download}
        </Button>
      </div>
    </Card>
  );
}

/** Pegar lo que dicen sus instrucciones. */
export function Paste({
  text,
  busy,
  onText,
  onRead,
  onCancel,
}: {
  text: string;
  busy: boolean;
  onText: (text: string) => void;
  onRead: () => void;
  onCancel: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const id = useId();
  return (
    <Card className="law-skill-view" aria-label={t.pasteTitle}>
      <Head title={t.pasteTitle} />
      <p className="law-skill-view__when">{t.pasteText}</p>
      <div className="law-skill-form">
        <div className="law-skill-form__field">
          <label htmlFor={id}>{t.pasteLabel}</label>
          <textarea
            id={id}
            className="law-skill-form__body"
            autoFocus
            value={text}
            spellCheck={false}
            placeholder={'{ "mcpServers": { … } }'}
            onChange={(event) => onText(event.target.value)}
          />
        </div>
      </div>
      <div className="law-skill-view__foot">
        <span className="law-skill-view__note">{t.pasteKeys}</span>
        <Button variant="ghost" onClick={onCancel}>
          {i18n.t.common.cancel}
        </Button>
        <Button variant="primary" disabled={busy || text.trim() === ""} onClick={onRead}>
          {busy ? t.reading : t.read}
        </Button>
      </div>
    </Card>
  );
}

/** Lo que se está escribiendo a mano: las listas, como se teclean. */
export interface HandForm {
  readonly name: string;
  readonly program: string;
  readonly args: string;
  readonly variables: string;
}
export const EMPTY_HAND: HandForm = { name: "", program: "", args: "", variables: "" };
const linesOf = (text: string): string[] =>
  text.split("\n").filter((line) => line.trim() !== "");
export const handWritten = (form: HandForm): HandWritten => ({
  name: form.name.trim(),
  program: form.program.trim(),
  args: linesOf(form.args),
  variables: linesOf(form.variables).map((name) => name.trim()),
});

export function ByHand({
  form,
  busy,
  onForm,
  onNext,
  onCancel,
}: {
  form: HandForm;
  busy: boolean;
  onForm: (form: HandForm) => void;
  onNext: () => void;
  onCancel: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const id = useId();
  const [incomplete, setIncomplete] = useState(false);
  const field = (
    key: keyof HandForm,
    label: string,
    hint: string,
    rows?: number,
  ): ReactNode => {
    const common = {
      id: `${id}-${key}`,
      value: form[key],
      spellCheck: false,
      autoComplete: "off",
      "aria-describedby": `${id}-${key}-hint`,
    };
    const set = (value: string) => {
      setIncomplete(false);
      onForm({ ...form, [key]: value });
    };
    return (
      <div className="law-skill-form__field">
        <label htmlFor={common.id}>{label}</label>
        {rows === undefined ? (
          <input {...common} onChange={(event) => set(event.target.value)} />
        ) : (
          <textarea
            {...common}
            rows={rows}
            className="law-app-lines"
            onChange={(event) => set(event.target.value)}
          />
        )}
        <p id={`${id}-${key}-hint`}>{hint}</p>
      </div>
    );
  };
  return (
    <Card className="law-skill-view" aria-label={t.writeTitle}>
      <form
        className="law-skill-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (form.name.trim() === "" || form.program.trim() === "") setIncomplete(true);
          else onNext();
        }}
      >
        <h3 className="law-skill-view__title">{t.writeTitle}</h3>
        {field("name", t.name, t.nameHint)}
        {field("program", t.program, t.programHint)}
        {field("args", t.args, t.argsHint, 3)}
        {field("variables", t.variables, t.variablesHint, 2)}
        {incomplete && (
          <p className="law-skill-view__error" role="alert">
            {t.missingData}
          </p>
        )}
        <div className="law-skill-view__foot">
          <Button variant="ghost" onClick={onCancel}>
            {i18n.t.common.cancel}
          </Button>
          <Button variant="primary" type="submit" disabled={busy}>
            {t.next}
          </Button>
        </div>
      </form>
    </Card>
  );
}

/** Las que hay en un texto con varias. */
export function FoundList({
  found,
  onLook,
  onBack,
}: {
  found: readonly FoundAppDto[];
  onLook: (at: number) => void;
  onBack: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  return (
    <Card title={t.foundTitle(found.length)} description={t.foundText}>
      <ul className="law-skill-list">
        {found.map((one, at) => (
          <li key={`${at}-${one.name}`} className="law-skill-row">
            <div className="law-skill-row__head">
              <span className="law-skill-row__name">{one.name}</span>
            </div>
            <p className="law-skill-row__when">
              {one.problem === null ? one.what : uiText(one.problem, i18n)}
            </p>
            <div className="law-skill-row__actions">
              {one.problem === null && (
                <Button size="sm" aria-label={t.addOf(one.name)} onClick={() => onLook(at)}>
                  {t.add}
                </Button>
              )}
            </div>
          </li>
        ))}
      </ul>
      <div className="law-skill-view__foot">
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
      </div>
    </Card>
  );
}

/** Una que ForJalAI no conoce: qué es, y los datos que le faltan. */
export function Adopt({
  found,
  busy,
  onAdd,
  onBack,
}: {
  found: FoundAppDto;
  busy: boolean;
  onAdd: (input: AddAppInput) => void;
  onBack: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const id = useId();
  const index = found.index ?? 0;
  const [about, setAbout] = useState<AboutAppDto | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [name, setName] = useState(found.name);
  const [args, setArgs] = useState(() => found.args.map((arg) => (arg.blank ? "" : arg.text)));
  const [values, setValues] = useState<Readonly<Record<string, string>>>({});
  const look = useCallback(() => {
    setError(null);
    appAbout(index).then(setAbout, setError);
  }, [index]);
  useEffect(look, [look]);

  const program = found.kind === "program";
  const facts =
    about === null
      ? []
      : program
        ? [about.path ?? found.what]
        : [
            originText(
              {
                kind: found.kind === "pyPi" ? "pyPi" : "npm",
                package: found.what,
                version: about.version ?? "",
              },
              i18n,
            ),
            ...(about.publisher === null ? [] : [t.publishedBy(about.publisher)]),
            about.licence === null ? t.noLicence : t.licence(about.licence),
          ];
  const blanks = found.args.flatMap((arg, at) => (arg.blank ? [{ text: arg.text, at }] : []));
  const complete =
    name.trim() !== "" && blanks.every(({ at }) => args[at]!.trim() !== "") && about !== null;
  const fixed = found.args.filter((arg) => !arg.blank).map((arg) => arg.text);
  return (
    <Card className="law-skill-view" aria-label={t.addTitle(found.name)}>
      <Head title={t.addTitle(found.name)} facts={facts} />
      {error !== null ? (
        <p className="law-skill-view__error" role="alert">
          {errorText(error, i18n)}{" "}
          <button type="button" className="law-app-more" onClick={look}>
            {i18n.t.common.retry}
          </button>
        </p>
      ) : (
        about === null && <Working text={t.looking} />
      )}
      {about?.retired === true && <Warning>{t.retired}</Warning>}
      {about !== null && !program && <Warning>{t.unknown}</Warning>}
      {about !== null && about.missing !== null && (
        <p className="law-skill-view__when">{missingText(about.missing, i18n)}</p>
      )}
      <div className="law-skill-form">
        <div className="law-skill-form__field">
          <label htmlFor={`${id}-name`}>{t.name}</label>
          <input
            id={`${id}-name`}
            className="law-skill-form__name"
            value={name}
            autoComplete="off"
            onChange={(event) => setName(event.target.value)}
          />
        </div>
        {blanks.length > 0 && (
          <fieldset className="law-skill-form__field law-app-blanks">
            <legend>{t.blanks}</legend>
            {blanks.map(({ text, at }) => (
              <input
                key={at}
                value={args[at]}
                placeholder={text}
                aria-label={t.blankOf(text)}
                autoComplete="off"
                spellCheck={false}
                onChange={(event) =>
                  setArgs((all) => all.map((one, n) => (n === at ? event.target.value : one)))
                }
              />
            ))}
            <p>{t.blankHint}</p>
          </fieldset>
        )}
        {found.variables.length > 0 && (
          <fieldset className="law-skill-form__field law-app-blanks">
            <legend>{t.keys}</legend>
            {found.variables.map(({ name: variable, filled }) => (
              <label key={variable} className="law-app-key">
                <span className="law-app-key__name">{variable}</span>
                <input
                  type="password"
                  value={values[variable] ?? ""}
                  placeholder={filled ? t.keySaved : t.keyMissing}
                  aria-label={t.keyLabel(variable)}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) =>
                    setValues((all) => ({ ...all, [variable]: event.target.value }))
                  }
                />
              </label>
            ))}
            <p>{t.keyHint}</p>
          </fieldset>
        )}
        <div className="law-skill-form__field">
          <span className="law-app-line__label">{t.args}</span>
          {fixed.length === 0 ? (
            <p>{t.argsNone}</p>
          ) : (
            <pre className="law-app-order">{fixed.join("\n")}</pre>
          )}
        </div>
      </div>
      <div className="law-skill-view__foot">
        {!program && <span className="law-skill-view__note">{t.whereTo}</span>}
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
        <Button
          variant="primary"
          disabled={busy || !complete}
          onClick={() => onAdd({ kind: "found", index, name: name.trim(), args, values })}
        >
          {program ? t.add : t.download}
        </Button>
      </div>
    </Card>
  );
}
