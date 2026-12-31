/**
 * Los cambios que propone el modelo, debajo de su respuesta (T8, fase 3). Una
 * tarjeta por archivo, con las líneas que quita y las que pone. Nada se escribe
 * hasta «Aplicar», y «Deshacer» devuelve el archivo a como estaba.
 */
import { memo, useMemo, useState } from "react";
import { Check, FilePen, FilePlus2, PenLine, TriangleAlert, Undo2 } from "lucide-react";
import { Button } from "../../components";
import type { ChangeDto, WritingDto } from "../../lib/changes";
import { errorText } from "../../lib/contractError";
import { isTerminalPhase, type AssistantMessageDto } from "../../lib/inferenceController";
import { getProjectStore, useProjects } from "../../lib/projectStore";
import { uiText } from "../../lib/uiText";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { renderHighlight } from "../workspace/markdown/highlight";
import { diffRows, languageOf, showSpaces, type DiffRow } from "./diffRows";
import { Packages } from "./Packages";
import { isUntested } from "./stepText";
import "../workspace/markdown/markdown.css";
import "./changes.css";

/** Filas que se ven sin pedirlo. */
const FEW_ROWS = 18;

const MARKS = { same: " ", out: "−", in: "+", gap: "" };

const Row = memo(function Row({
  row,
  language,
  creates,
}: {
  row: DiffRow;
  language: string | null;
  creates: boolean;
}) {
  const t = useI18n().t.coding.changes;
  if (row.kind === "gap") {
    return (
      <div className="law-diff__row law-diff__row--gap" aria-hidden="true">
        ⋯
      </div>
    );
  }
  const code = row.spaces
    ? showSpaces(row.text)
    : ((language === null ? null : renderHighlight(language, row.text)) ?? row.text);
  return (
    <div className={`law-diff__row law-diff__row--${row.kind}`}>
      {!creates && <span className="law-diff__number">{row.before}</span>}
      <span className="law-diff__number">{row.after}</span>
      <span className="law-diff__mark">{MARKS[row.kind]}</span>
      <code className="law-diff__code">
        {code}
        {row.bare && <span className="law-diff__bare"> {t.noNewline}</span>}
      </code>
    </div>
  );
});

export function Diff({ change }: { change: Pick<ChangeDto, "path" | "creates" | "hunks"> }) {
  const i18n = useI18n();
  const t = i18n.t.coding.changes;
  const rows = useMemo(() => diffRows(change), [change]);
  const [all, setAll] = useState(false);
  const language = languageOf(change.path);
  // Por unas pocas de más no se corta.
  const short = !all && rows.length > FEW_ROWS + 6;
  const shown = short ? rows.slice(0, FEW_ROWS) : rows;
  return (
    <>
      <div
        className={`law-diff${short ? " law-diff--short" : ""}`}
        tabIndex={0}
        role="group"
        aria-label={t.linesOf(change.path)}
      >
        <div className="law-diff__rows">
          {shown.map((row, index) => (
            <Row key={index} row={row} language={language} creates={change.creates} />
          ))}
        </div>
      </div>
      {rows.length > FEW_ROWS + 6 && (
        <button type="button" className="law-change__more" onClick={() => setAll(!all)}>
          {all ? t.showLess : t.showAll(numberFormat(i18n.language).format(rows.length))}
        </button>
      )}
    </>
  );
}

function ChangeCard({
  messageId,
  change,
  ready,
}: {
  messageId: string;
  change: ChangeDto;
  /** La respuesta ha terminado: ya se puede decidir. */
  ready: boolean;
}) {
  const i18n = useI18n();
  const t = i18n.t.coding.changes;
  const { current, deciding } = useProjects();
  const store = getProjectStore();
  const [open, setOpen] = useState<boolean | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const { state, path } = change;
  const zip = current?.kind === "zip";
  const count = (value: number) => numberFormat(i18n.language).format(value);
  // Lo decidido se pliega: lo que importa es lo que falta por decidir.
  const shown = open ?? state === "proposed";
  const problem = change.problem ?? null;
  const blocked = !ready || deciding || current === null || current.problem !== null;
  const run = (work: () => Promise<unknown>) => () => {
    setError(null);
    setSaved(null);
    setOpen(null);
    void work().catch(setError);
  };
  const apply = run(() => store.applyChange(messageId, change, i18n));
  const Icon = change.creates ? FilePlus2 : FilePen;
  const wait = ready ? undefined : t.waitAnswer;
  return (
    <article className={`law-change law-change--${state}`} aria-label={t.changeIn(path)}>
      <header className="law-change__head">
        <Icon size={16} className="law-change__icon" aria-hidden="true" />
        <button
          type="button"
          className="law-change__path"
          aria-expanded={shown}
          title={shown ? t.hide : t.show}
          onClick={() => setOpen(!shown)}
        >
          {path}
        </button>
        <span className="law-change__count">
          {change.creates && <span className="law-change__new">{t.newFile}</span>}
          <span className="law-change__in">+{count(change.added)}</span>
          {!change.creates && <span className="law-change__out">−{count(change.removed)}</span>}
        </span>
        <span className="law-change__actions">
          {state === "proposed" ? (
            <>
              <Button
                size="sm"
                variant="primary"
                disabled={blocked || problem !== null}
                title={wait}
                aria-label={zip ? t.unpackIn(path) : t.applyIn(path)}
                onClick={apply}
              >
                {zip ? t.unpack : t.apply}
              </Button>
              <Button
                size="sm"
                disabled={blocked}
                title={wait}
                aria-label={t.rejectIn(path)}
                onClick={run(() => store.rejectChange(messageId, change))}
              >
                {t.reject}
              </Button>
            </>
          ) : state === "applied" ? (
            <>
              <span className="law-change__state law-change__state--applied">
                <Check size={14} aria-hidden="true" />
                {t.applied}
              </span>
              <Button
                size="sm"
                icon={<Undo2 size={14} aria-hidden="true" />}
                disabled={blocked || problem !== null}
                aria-label={t.undoIn(path)}
                onClick={run(() => store.undoChange(messageId, change))}
              >
                {t.undo}
              </Button>
            </>
          ) : (
            <>
              <span className="law-change__state">
                {state === "undone" ? t.undone : t.rejected}
              </span>
              <Button
                size="sm"
                disabled={blocked || problem !== null || zip}
                aria-label={t.applyIn(path)}
                onClick={apply}
              >
                {t.apply}
              </Button>
            </>
          )}
        </span>
      </header>
      {change.moved && state !== "applied" && problem === null && (
        <p className="law-change__note" role="status">
          {t.moved}
        </p>
      )}
      {problem !== null && state !== "rejected" && (
        <p className="law-change__note law-change__note--problem" role="status">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>
            {uiText(problem, i18n)}
            {change.copyLeft === true && (
              <>
                {" "}
                <button
                  type="button"
                  className="law-change__link"
                  disabled={deciding}
                  onClick={run(async () => setSaved(await store.saveCopy(messageId, change, i18n)))}
                >
                  {t.saveCopy}
                </button>
              </>
            )}
          </span>
        </p>
      )}
      {saved !== null && (
        <p className="law-change__note" role="status">
          {t.copySaved(saved)}
        </p>
      )}
      {error !== null && (
        <p className="law-change__note law-change__note--problem" role="alert">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{errorText(error, i18n)}</span>
        </p>
      )}
      {shown && <Diff change={change} />}
    </article>
  );
}

/** Lo que va escribiendo: un archivo entero puede llevar minutos. */
function Writing({ writing }: { writing: WritingDto }) {
  const i18n = useI18n();
  const t = i18n.t.coding.changes;
  const lines = numberFormat(i18n.language).format(writing.lines);
  return (
    <article className="law-change law-change--writing" aria-label={t.writing}>
      <header className="law-change__head">
        <PenLine size={16} className="law-change__icon" aria-hidden="true" />
        <span className="law-change__path">
          {writing.target === null ? t.writing : t.writingIn(writing.target)}
        </span>
        {writing.lines > 0 && (
          <span className="law-change__count">{t.lines(writing.lines, lines)}</span>
        )}
      </header>
      {writing.tail !== "" && <pre className="law-change__tail">{writing.tail}</pre>}
    </article>
  );
}

/** Lo de todos a la vez, si hay más de uno que decidir o que deshacer. */
function AllAtOnce({ message, ready }: { message: AssistantMessageDto; ready: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.coding.changes;
  const { current, deciding } = useProjects();
  const store = getProjectStore();
  const [error, setError] = useState<unknown>(null);
  const can = (state: ChangeDto["state"]) =>
    (message.changes ?? []).filter(
      (change) => change.state === state && (change.problem ?? null) === null,
    );
  const [proposed, applied] = [can("proposed"), can("applied")];
  const blocked = !ready || deciding || current === null || current.problem !== null;
  const run = (work: () => Promise<void>) => () => {
    setError(null);
    void work().catch(setError);
  };
  return (
    <>
      {proposed.length > 1 ? (
        <Button
          size="sm"
          variant="primary"
          disabled={blocked}
          title={ready ? undefined : t.waitAnswer}
          onClick={run(() => store.applyAll(message.id, proposed, i18n))}
        >
          {current?.kind === "zip" ? t.unpackAll : t.applyAll(proposed.length)}
        </Button>
      ) : (
        applied.length > 1 && (
          <Button
            size="sm"
            icon={<Undo2 size={14} aria-hidden="true" />}
            disabled={blocked}
            onClick={run(() => store.undoAll(message.id, applied))}
          >
            {t.undoAll(applied.length)}
          </Button>
        )
      )}
      {error !== null && (
        <span className="law-changes__error" role="alert">
          {errorText(error, i18n)}
        </span>
      )}
    </>
  );
}

/** Ese cambio, ya aplicado, dice qué paquetes necesita el proyecto. */
const asksForPackages = ({ path, state }: ChangeDto): boolean =>
  state === "applied" && /(^|\/)package\.json$/i.test(path);

export function Changes({ message }: { message: AssistantMessageDto }) {
  const i18n = useI18n();
  const t = i18n.t.coding.changes;
  const { current, abilities } = useProjects();
  const changes = message.changes ?? [];
  const writing = message.writing ?? null;
  if (changes.length === 0 && writing === null) return null;
  const ready = isTerminalPhase(message.phase);
  const waiting = changes.filter(({ state }) => state === "proposed").length;
  /** Se escriben al acabar, sin preguntar (T10, fase 1). */
  const alone = abilities?.write === true && abilities.canWrite;
  return (
    <section className="law-changes" aria-label={t.label}>
      {changes.length > 1 && (
        <div className="law-changes__title">
          <span>{t.summary(changes.length, waiting)}</span>
          <AllAtOnce message={message} ready={ready} />
        </div>
      )}
      {changes.map((change) => (
        <ChangeCard key={change.position} messageId={message.id} change={change} ready={ready} />
      ))}
      {changes.some(asksForPackages) && <Packages quiet />}
      {writing !== null && <Writing writing={writing} />}
      {ready && changes.length > 0 && isUntested(message.steps ?? []) && (
        <p className="law-changes__note">{t.untested}</p>
      )}
      {waiting > 0 && (ready || alone) && (
        <p className="law-changes__note">
          {current?.kind === "zip"
            ? t.zipNote
            : !alone
              ? t.note
              : ready
                ? t.notWritten
                : t.willWrite}
        </p>
      )}
    </section>
  );
}
