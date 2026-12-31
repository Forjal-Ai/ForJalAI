/**
 * Habilidades (T9, fase 1a): las que hay, añadirlas de una carpeta o un .zip, escribir
 * una y mirarlas. Ninguna se añade sin verla antes, y ninguna se ejecuta. Dónde se
 * encienden es cosa del cuadro de escribir (`SkillsMenu`). En la otra pestaña, las
 * aplicaciones (T9, fase 2b).
 *
 * Los originales se miran al entrar aquí, y nada más: en reposo no se vigila el disco.
 */
import { useCallback, useEffect, useState, type ReactNode } from "react";
import {
  ChevronDown,
  CircleAlert,
  Eye,
  FileArchive,
  FolderOpen,
  LayoutGrid,
  LoaderCircle,
  MoreHorizontal,
  Pencil,
  Plus,
  Puzzle,
  Trash2,
  TriangleAlert,
} from "lucide-react";
import { Button, Card, EmptyState, PageHeader, Tabs } from "../../components";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { useKeptState } from "../../lib/keptState";
import {
  skillAdd,
  skillCompare,
  skillPreview,
  skillRemove,
  skillSettle,
  skillsLook,
  skillView,
  skillWrite,
  type FoundSkillDto,
  type SkillChangesDto,
  type SkillDto,
  type SkillText,
  type SkillViewDto,
} from "../../lib/skills";
import { getSkillStore, useSkills } from "../../lib/skillStore";
import { uiText } from "../../lib/uiText";
import { useI18n } from "../../i18n/I18nProvider";
import { AppsTab } from "../apps/AppsTab";
import { useSkillsTab, type SkillsTab } from "../apps/useAppsScreen";
import { Diff } from "../coding/Changes";
import { Menu, type MenuAction } from "./Menu";
import { SkillContent } from "./SkillContent";
import { EMPTY_SKILL, SkillForm } from "./SkillForm";
import "./skills.css";

/** Qué se ve. Sigue ahí al ir a otra sección y volver. */
export type SkillsScreen =
  | { readonly kind: "list" }
  | { readonly kind: "found"; readonly found: readonly FoundSkillDto[] }
  | {
      readonly kind: "preview";
      readonly view: SkillViewDto;
      readonly found: readonly FoundSkillDto[];
      /** Cuál es de las encontradas. */
      readonly index: number;
    }
  | { readonly kind: "view"; readonly name: string }
  | { readonly kind: "changes"; readonly name: string }
  /** `editing`: cómo estaba la que se cambia; `null` = es una nueva. */
  | { readonly kind: "write"; readonly editing: SkillText | null };

const LIST: SkillsScreen = { kind: "list" };
/** Para abrir la sección por una habilidad, desde otra página. */
export const useSkillsScreen = () => useKeptState<SkillsScreen>("skills.screen", LIST);

/** Algo que se está leyendo de una habilidad guardada. */
function useLoaded<T>(load: () => Promise<T>): { value: T | null; error: unknown } {
  const [state, setState] = useState<{ value: T | null; error: unknown }>({
    value: null,
    error: null,
  });
  useEffect(() => {
    let mine = true;
    load().then(
      (value) => mine && setState({ value, error: null }),
      (error: unknown) => mine && setState({ value: null, error }),
    );
    return () => {
      mine = false;
    };
  }, [load]);
  return state;
}

function Loading({ text }: { text: string }) {
  return (
    <p className="law-skill-view__loading" role="status">
      <LoaderCircle size={16} className="law-steps__spin" aria-hidden="true" />
      {text}
    </p>
  );
}

function Failure({ error }: { error: unknown }) {
  const i18n = useI18n();
  return (
    <p className="law-skill-view__error" role="alert">
      {errorText(error, i18n)}
    </p>
  );
}

function Head({ title, place }: { title: string; place?: string | null }) {
  const t = useI18n().t.skills;
  return (
    <div className="law-skill-view__head">
      <h3 className="law-skill-view__title">{title}</h3>
      {place != null && <span className="law-skill-view__from">{t.from(place)}</span>}
    </div>
  );
}

/** Una guardada, por dentro. */
function Saved({
  skill,
  busy,
  onBack,
  onEdit,
  onRemove,
  onAccept,
}: {
  skill: SkillDto;
  busy: boolean;
  onBack: () => void;
  onEdit: () => void;
  onRemove: () => void;
  onAccept: (view: SkillViewDto) => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.skills;
  const { name, whole, origin } = skill;
  const { value: view, error } = useLoaded(useCallback(() => skillView(name), [name]));
  return (
    <Card className="law-skill-view" aria-label={name}>
      <Head title={name} place={view?.from} />
      {!whole && (
        <p className="law-skill-view__touched" role="note">
          <TriangleAlert size={16} aria-hidden="true" />
          {t.touchedNote}
        </p>
      )}
      {error !== null ? (
        <Failure error={error} />
      ) : view === null ? (
        <Loading text={t.loading} />
      ) : (
        <SkillContent view={view} />
      )}
      <div className="law-skill-view__foot">
        <span className="law-skill-view__note">{t.noPermission}</span>
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
        {!whole && (
          <Button disabled={busy} onClick={onRemove}>
            {t.remove}
          </Button>
        )}
        {!whole && (
          <Button
            variant="primary"
            disabled={busy || view === null}
            onClick={() => view !== null && onAccept(view)}
          >
            {t.accept}
          </Button>
        )}
        {whole && origin.kind === "written" && <Button onClick={onEdit}>{t.edit}</Button>}
      </div>
    </Card>
  );
}

/** Qué ha cambiado en la original, y qué se hace con ello. */
function Changed({
  name,
  busy,
  onBack,
  onSettle,
}: {
  name: string;
  busy: boolean;
  onBack: () => void;
  onSettle: (changes: SkillChangesDto, how: "update" | "keep") => void;
}) {
  const t = useI18n().t.skills;
  const { value, error } = useLoaded(useCallback(() => skillCompare(name), [name]));
  const files = value?.files ?? [];
  return (
    <Card className="law-skill-view" aria-label={t.changedTitle(name)}>
      <Head title={t.changedTitle(name)} place={value?.from} />
      <p className="law-skill-view__when">{t.changedText}</p>
      {error !== null && <Failure error={error} />}
      {error === null && value === null && <Loading text={t.loading} />}
      {value !== null && files.length === 0 && (
        <p className="law-skill-view__note">{t.changedSame}</p>
      )}
      {files.map(({ path, change, hunks }) => (
        <article key={path} className="law-change" aria-label={path}>
          <header className="law-change__head">
            <span className="law-change__path">{path}</span>
            {change !== "changed" && (
              <span className="law-change__new">
                {change === "added" ? t.fileAdded : t.fileRemoved}
              </span>
            )}
          </header>
          {hunks.length === 0 ? (
            change === "changed" && <p className="law-change__note">{t.binaryChanged}</p>
          ) : (
            <Diff change={{ path, hunks, creates: change === "added" }} />
          )}
        </article>
      ))}
      <div className="law-skill-view__foot">
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
        {value !== null && files.length > 0 && (
          <>
            <Button disabled={busy} onClick={() => onSettle(value, "keep")}>
              {t.keepMine}
            </Button>
            <Button variant="primary" disabled={busy} onClick={() => onSettle(value, "update")}>
              {t.update}
            </Button>
          </>
        )}
      </div>
    </Card>
  );
}

function Tag({ warning = false, children }: { warning?: boolean; children: ReactNode }) {
  return (
    <span className={`law-skill-tag${warning ? " law-skill-tag--warning" : ""}`}>
      {warning && <TriangleAlert size={12} aria-hidden="true" />}
      {children}
    </span>
  );
}

function SkillRow({
  skill,
  busy,
  removing,
  show,
  onEdit,
  onRemove,
  onKeep,
  onConfirm,
}: {
  skill: SkillDto;
  busy: boolean;
  /** Se está preguntando si se quita. */
  removing: boolean;
  show: (kind: "view" | "changes") => void;
  onEdit: () => void;
  onRemove: () => void;
  onKeep: () => void;
  onConfirm: () => void;
}) {
  const { skills: t, common } = useI18n().t;
  const { name, origin, whole, original, conversations, projects } = skill;
  const written = origin.kind === "written";
  const changed = whole && original === "changed";
  const place =
    origin.kind === "written"
      ? null
      : origin.kind === "zip" && origin.inside !== ""
        ? `${origin.path} › ${origin.inside}`
        : origin.path;
  const count = skill.files.length;
  const facts = [
    place === null
      ? t.ownFiles(count)
      : original === "gone"
        ? t.goneOrigin(place, count)
        : t.origin(place, count),
    ...(conversations + projects === 0 ? [] : [t.onIn(conversations, projects)]),
  ];
  const more: MenuAction[] = [
    ...(changed ? [{ label: t.view, icon: Eye, run: () => show("view") }] : []),
    ...(written && whole ? [{ label: t.edit, icon: Pencil, run: onEdit }] : []),
    { label: t.remove, icon: Trash2, run: onRemove },
  ];
  return (
    <li className="law-skill-row">
      <div className="law-skill-row__head">
        <span className="law-skill-row__name">{name}</span>
        {!whole ? (
          <Tag warning>{t.touchedTag}</Tag>
        ) : changed ? (
          <Tag warning>{t.changedTag}</Tag>
        ) : (
          written && <Tag>{t.written}</Tag>
        )}
        {whole && skill.warnings.includes("runs") && <Tag>{t.runsTag}</Tag>}
      </div>
      <p className="law-skill-row__when">{skill.description}</p>
      <p className="law-skill-row__facts">{facts.join(" · ")}</p>
      <div className="law-skill-row__actions">
        <Button
          size="sm"
          aria-label={
            !whole ? t.seeTouchedOf(name) : changed ? t.seeChangesOf(name) : t.viewOf(name)
          }
          onClick={() => show(changed ? "changes" : "view")}
        >
          {!whole ? t.seeTouched : changed ? t.seeChanges : t.view}
        </Button>
        <Menu label={t.more(name)} className="law-skill-row__more" actions={more}>
          <MoreHorizontal size={16} aria-hidden="true" />
        </Menu>
      </div>
      {removing && (
        <div className="law-skill-row__confirm" role="alertdialog" aria-label={t.removeOf(name)}>
          <span>{t.removeAsk(name, conversations, projects, written)}</span>
          <Button size="sm" variant="danger" disabled={busy} onClick={onConfirm}>
            {t.remove}
          </Button>
          {/* El foco, en lo que no pierde nada: un Intro de más no la quita. */}
          <Button size="sm" autoFocus onClick={onKeep}>
            {common.cancel}
          </Button>
        </div>
      )}
    </li>
  );
}

/** La sección, con sus dos pestañas. */
export function SkillsPage() {
  const { t } = useI18n();
  const [tab, setTab] = useSkillsTab();
  return (
    <div className="law-skills">
      <Tabs
        tabs={[
          { id: "skills", label: t.skills.title },
          { id: "apps", label: t.apps.tab },
        ]}
        activeId={tab}
        onActiveChange={(id) => setTab(id as SkillsTab)}
      >
        {tab === "skills" ? <SkillList /> : <AppsTab />}
      </Tabs>
    </div>
  );
}

function SkillList() {
  const i18n = useI18n();
  const t = i18n.t.skills;
  const store = getSkillStore();
  const { list, error: loadError } = useSkills();
  const [screen, setScreen] = useSkillsScreen();
  /** Lo que se está escribiendo. */
  const [form, setForm] = useKeptState<SkillText>("skills.form", EMPTY_SKILL);
  const [busy, setBusy] = useState(false);
  /** Se está eligiendo dónde, o buscando ahí. */
  const [looking, setLooking] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [said, setSaid] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const desktop = isTauriRuntime();

  useEffect(() => {
    if (desktop) void store.load(true);
  }, [desktop, store]);

  const go = (next: SkillsScreen): void => {
    setError(null);
    setSaid(null);
    setRemoving(null);
    setScreen(next);
  };
  /** Una cosa cada vez; si falla, se dice por qué. */
  const run = async (work: () => Promise<void>): Promise<void> => {
    if (busy) return;
    setBusy(true);
    setError(null);
    setSaid(null);
    try {
      await work();
    } catch (reason) {
      setError(reason);
    } finally {
      setBusy(false);
      setLooking(false);
    }
  };

  const preview = async (found: readonly FoundSkillDto[], index: number): Promise<void> => {
    const view = await skillPreview(index);
    go({ kind: "preview", view, found, index });
  };
  const look = (place: "folder" | "zip" | "known"): void =>
    void run(async () => {
      setLooking(true);
      const found = await skillsLook(place, i18n);
      if (found === null) return;
      if (found.length === 0) setSaid(place === "known" ? t.knownNone : t.foundNone);
      else if (found.length === 1 && found[0]!.problem === null) await preview(found, 0);
      else go({ kind: "found", found });
    });
  const add = ({ view, found, index }: Extract<SkillsScreen, { kind: "preview" }>): void =>
    void run(async () => {
      store.put(await skillAdd(view.fingerprint));
      // Con varias, se vuelve a la lista para seguir añadiendo.
      go(
        found.length === 1
          ? LIST
          : {
              kind: "found",
              found: found.map((one, at) => (at === index ? { ...one, known: true } : one)),
            },
      );
      setSaid(t.added(view.name));
    });

  const write = (text: SkillText): void => {
    go({ kind: "write", editing: null });
    setForm(text);
  };
  const edit = (name: string): void =>
    void run(async () => {
      const { description, body } = await skillView(name);
      const text = { name, description, body };
      go({ kind: "write", editing: text });
      setForm(text);
    });
  const save = (editing: boolean): void =>
    void run(async () => {
      const text = { ...form, name: form.name.replace(/-$/, "") };
      store.put(await skillWrite(text, editing));
      setForm(EMPTY_SKILL);
      go(LIST);
      setSaid(t.saved(text.name));
    });
  const remove = (name: string): void =>
    void run(async () => {
      store.put(await skillRemove(name));
      go(LIST);
      setSaid(t.removed(name));
    });
  const settle = (
    name: string,
    fingerprint: string,
    how: "update" | "keep" | "accept",
  ): void =>
    void run(async () => {
      store.put(await skillSettle(name, fingerprint, how));
      go(LIST);
      setSaid(how === "keep" ? t.kept(name) : t.updated(name));
    });

  const shown = "name" in screen ? list?.find(({ name }) => name === screen.name) : undefined;
  /** La que se miraba ya no está (la ha quitado otra ventana): la lista. */
  const lost = "name" in screen && list !== null && shown === undefined;
  const adding: MenuAction[] = [
    { label: t.addFolder, icon: FolderOpen, run: () => look("folder") },
    { label: t.addZip, icon: FileArchive, run: () => look("zip") },
    { label: t.addKnown, hint: t.addKnownHint, icon: LayoutGrid, run: () => look("known") },
  ];

  const body = (): ReactNode => {
    if (!desktop) return <p className="law-skill-view__note">{t.desktopOnly}</p>;
    if (screen.kind === "preview") {
      const { view } = screen;
      return (
        <Card className="law-skill-view" aria-label={view.name}>
          <Head
            title={view.replaces ? t.replaceTitle(view.name) : t.addTitle(view.name)}
            place={view.from}
          />
          {view.replaces && <p className="law-skill-view__note">{t.replaces}</p>}
          <SkillContent view={view} />
          <div className="law-skill-view__foot">
            <span className="law-skill-view__note">{t.noPermission}</span>
            <Button
              variant="ghost"
              onClick={() =>
                go(screen.found.length === 1 ? LIST : { kind: "found", found: screen.found })
              }
            >
              {i18n.t.common.cancel}
            </Button>
            <Button variant="primary" disabled={busy} onClick={() => add(screen)}>
              {view.replaces ? t.replace : t.add}
            </Button>
          </div>
        </Card>
      );
    }
    if (screen.kind === "found") {
      return (
        <Card title={t.foundTitle(screen.found.length)} description={t.foundText}>
          <ul className="law-skill-list">
            {screen.found.map((one, index) => (
              <li key={`${one.from}-${index}`} className="law-skill-row">
                <div className="law-skill-row__head">
                  <span className="law-skill-row__name">{one.name}</span>
                  {one.known && <Tag>{t.foundKnown}</Tag>}
                </div>
                <p className="law-skill-row__when">
                  {one.problem === null ? one.description : uiText(one.problem, i18n)}
                </p>
                <p className="law-skill-row__facts">{t.from(one.from)}</p>
                <div className="law-skill-row__actions">
                  {one.problem === null && (
                    <Button
                      size="sm"
                      disabled={busy}
                      aria-label={t.lookAt(one.name)}
                      onClick={() => void run(() => preview(screen.found, index))}
                    >
                      {t.look}
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
          <div className="law-skill-view__foot">
            <Button variant="ghost" onClick={() => go(LIST)}>
              {t.back}
            </Button>
          </div>
        </Card>
      );
    }
    if (screen.kind === "write") {
      return (
        <Card className="law-skill-view">
          <SkillForm
            value={form}
            editing={screen.editing}
            saving={busy}
            error={error}
            onChange={setForm}
            onSave={() => save(screen.editing !== null)}
            onCancel={() => {
              setForm(EMPTY_SKILL);
              go(LIST);
            }}
          />
        </Card>
      );
    }
    if (screen.kind === "view" && shown !== undefined) {
      return (
        <Saved
          key={shown.fingerprint}
          skill={shown}
          busy={busy}
          onBack={() => go(LIST)}
          onEdit={() => edit(shown.name)}
          onRemove={() => {
            go(LIST);
            setRemoving(shown.name);
          }}
          onAccept={(view) => settle(shown.name, view.fingerprint, "accept")}
        />
      );
    }
    if (screen.kind === "changes" && shown !== undefined) {
      return (
        <Changed
          name={shown.name}
          busy={busy}
          onBack={() => go(LIST)}
          onSettle={(changes, how) => settle(shown.name, changes.fingerprint, how)}
        />
      );
    }
    if (list === null) {
      return loadError === null ? (
        <Loading text={t.loading} />
      ) : (
        <Card>
          <div role="alert">
            <EmptyState
              icon={<CircleAlert size={32} />}
              title={t.loadFailed}
              description={errorText(loadError, i18n)}
              action={
                <Button onClick={() => void store.load(true)}>{i18n.t.common.retry}</Button>
              }
            />
          </div>
        </Card>
      );
    }
    if (list.length === 0) {
      return (
        <Card>
          <EmptyState
            icon={<Puzzle size={32} />}
            title={t.emptyTitle}
            description={t.emptyText}
            action={<Button onClick={() => write(t.sample)}>{t.emptyExample}</Button>}
          />
        </Card>
      );
    }
    return (
      <ul className="law-skill-list law-skill-list--own" aria-label={t.title}>
        {list.map((skill) => (
          <SkillRow
            key={skill.name}
            skill={skill}
            busy={busy}
            removing={removing === skill.name}
            show={(kind) => go({ kind, name: skill.name })}
            onEdit={() => edit(skill.name)}
            onRemove={() => setRemoving(skill.name)}
            onKeep={() => setRemoving(null)}
            onConfirm={() => remove(skill.name)}
          />
        ))}
      </ul>
    );
  };

  const onList = screen.kind === "list" || lost;
  return (
    <div className="law-engine">
      <PageHeader
        description={t.description}
        actions={
          desktop && onList ? (
            <>
              <Menu
                className="law-button law-button--secondary law-button--md"
                disabled={busy}
                actions={adding}
              >
                <Plus size={16} aria-hidden="true" />
                {t.add}
                <ChevronDown size={14} aria-hidden="true" />
              </Menu>
              <Button
                variant="primary"
                disabled={busy}
                icon={<Pencil size={16} aria-hidden="true" />}
                onClick={() => write(EMPTY_SKILL)}
              >
                {t.write}
              </Button>
            </>
          ) : undefined
        }
      />
      {looking && <Loading text={t.looking} />}
      {error !== null && screen.kind !== "write" && <Failure error={error} />}
      {said !== null && (
        <p className="law-skill-said" role="status">
          {said}
        </p>
      )}
      {body()}
      {desktop && onList && list !== null && <p className="law-skill-view__note">{t.note}</p>}
    </div>
  );
}
