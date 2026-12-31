/**
 * La barra de Programar (T8, fase 2): el proyecto, sus archivos y sus
 * conversaciones. Hace de la barra de conversaciones del Chat, en el mismo sitio.
 */
import { useId, useRef, useState, type ReactNode } from "react";
import {
  ChevronDown,
  FileArchive,
  Folder,
  FolderOpen,
  FolderPlus,
  LoaderCircle,
  PanelLeftClose,
  X,
} from "lucide-react";
import { Button, Tabs } from "../../components";
import { errorText } from "../../lib/contractError";
import { useKeptState } from "../../lib/keptState";
import { getProjectStore, useProjects } from "../../lib/projectStore";
import type { ProjectRecordDto } from "../../lib/projects";
import { useDismiss } from "../../lib/useDismiss";
import { useI18n } from "../../i18n/I18nProvider";
import { NewProject } from "./NewProject";
import { ProjectFiles } from "./ProjectFiles";

/** Los que se ofrecen para volver a abrir. */
const RECENT = 6;

export function RecentProjects({
  projects,
  disabled,
  onOpen,
}: {
  projects: readonly ProjectRecordDto[];
  disabled: boolean;
  onOpen: (id: string) => void;
}) {
  const t = useI18n().t.coding;
  const { unlisted } = useProjects();
  return (
    <>
      {projects.slice(0, RECENT).map((project) => {
        const Icon = project.kind === "zip" ? FileArchive : Folder;
        return (
          <div key={project.id} className="law-projects__row">
            <button
              type="button"
              className="law-projects__item"
              disabled={disabled}
              title={project.path}
              onClick={() => onOpen(project.id)}
            >
              <Icon size={16} aria-hidden="true" />
              <span className="law-projects__name">{project.name}</span>
              <span className="law-projects__path">{project.path}</span>
            </button>
            <button
              type="button"
              className="law-projects__unlist"
              disabled={disabled}
              aria-label={t.unlistOf(project.name)}
              title={t.unlist}
              onClick={() => void getProjectStore().unlist(project)}
            >
              <X size={14} aria-hidden="true" />
            </button>
          </div>
        );
      })}
      {unlisted !== null && (
        <p className="law-projects__note" role="status">
          {t.unlisted(unlisted.name, unlisted.conversations)}
        </p>
      )}
    </>
  );
}

function ProjectMenu({ busy }: { busy: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.coding;
  const { current, known, opening } = useProjects();
  const store = getProjectStore();
  const [open, setOpen] = useState(false);
  const [naming, setNaming] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  useDismiss(open, root, toggle, () => setOpen(false));
  if (current === null) return null;
  const Icon = current.kind === "zip" ? FileArchive : FolderOpen;
  const others = (known ?? []).filter(({ id }) => id !== current.id);
  const run = (action: () => void) => () => {
    setOpen(false);
    action();
  };
  const blocked = busy || opening;
  return (
    <div className="law-projects" ref={root}>
      <button
        type="button"
        ref={toggle}
        className="law-projects__toggle"
        aria-label={t.projectMenu(current.name)}
        aria-expanded={open}
        aria-controls={panelId}
        title={current.path}
        onClick={() => {
          setNaming(false);
          setOpen((shown) => !shown);
        }}
      >
        <Icon size={16} aria-hidden="true" />
        <span className="law-projects__current">{current.name}</span>
        <ChevronDown size={14} aria-hidden="true" />
      </button>
      <div id={panelId} className="law-projects__panel" hidden={!open}>
        {busy && <p className="law-projects__note">{t.waitTurn}</p>}
        {others.length > 0 && <p className="law-projects__title">{t.recent}</p>}
        <RecentProjects
          projects={others}
          disabled={blocked}
          onOpen={(id) => run(() => void store.open(id))()}
        />
        <div className="law-projects__actions">
          <button
            type="button"
            className="law-projects__item"
            disabled={blocked}
            onClick={run(() => void store.choose(false, i18n))}
          >
            <FolderOpen size={16} aria-hidden="true" />
            <span className="law-projects__name">{t.openFolder}</span>
          </button>
          <button
            type="button"
            className="law-projects__item"
            disabled={blocked}
            onClick={run(() => void store.choose(true, i18n))}
          >
            <FileArchive size={16} aria-hidden="true" />
            <span className="law-projects__name">{t.openZip}</span>
          </button>
          <button
            type="button"
            className="law-projects__item"
            disabled={blocked}
            aria-expanded={naming}
            onClick={() => setNaming(!naming)}
          >
            <FolderPlus size={16} aria-hidden="true" />
            <span className="law-projects__name">{t.create.open}</span>
          </button>
          {naming && <NewProject disabled={blocked} onDone={() => setOpen(false)} />}
          <button
            type="button"
            className="law-projects__item"
            disabled={blocked}
            onClick={run(() => void store.close())}
          >
            <X size={16} aria-hidden="true" />
            <span className="law-projects__name">{t.close}</span>
          </button>
        </div>
      </div>
    </div>
  );
}

export function ProjectSidebar({
  conversations,
  busy,
  onHide,
}: {
  /** La lista de conversaciones, la misma pieza que en el Chat. */
  conversations: ReactNode;
  /** El modelo está contestando: no se cambia de proyecto. */
  busy: boolean;
  onHide: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.coding;
  const [tab, setTab] = useKeptState<"files" | "conversations">("coding.tab", "files");
  const { current, error, opening } = useProjects();
  const readable = current?.problem === null;
  // Sin archivos que ver, quedan sus conversaciones.
  const shown = readable ? tab : "conversations";
  return (
    <aside className="law-chat__sidebar law-coding__sidebar" aria-label={t.title}>
      <div className="law-coding__head">
        <ProjectMenu busy={busy} />
        <Button
          size="sm"
          variant="ghost"
          aria-label={i18n.t.chat.hideConversations}
          title={i18n.t.chat.hideConversations}
          onClick={onHide}
          icon={<PanelLeftClose size={18} aria-hidden="true" />}
        />
      </div>
      {opening && (
        <p className="law-coding__status law-coding__status--side" role="status">
          <LoaderCircle size={16} className="law-steps__spin" aria-hidden="true" />
          {t.opening}
        </p>
      )}
      {error !== null && (
        <p className="law-tree__note law-tree__note--error" role="alert">
          {errorText(error, i18n)}
        </p>
      )}
      <Tabs
        tabs={[
          ...(readable ? [{ id: "files", label: t.files }] : []),
          { id: "conversations", label: t.conversations },
        ]}
        activeId={shown}
        onActiveChange={(id) => setTab(id === "files" ? "files" : "conversations")}
      >
        {shown === "files" ? <ProjectFiles /> : conversations}
      </Tabs>
    </aside>
  );
}
