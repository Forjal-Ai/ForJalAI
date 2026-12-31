/**
 * El árbol de archivos de un proyecto (T8, fase 2a). Cada carpeta se lee al
 * abrirla. El punto marca lo que el modelo ha leído en la conversación que se ve, y
 * el lápiz, lo que propone cambiar o ya se ha cambiado (fase 3).
 */
import { useMemo } from "react";
import {
  ChevronRight,
  Cloud,
  Eye,
  File,
  Folder,
  FolderOpen,
  Link2,
  Lock,
  PenLine,
  RefreshCw,
} from "lucide-react";
import { Button } from "../../components";
import { errorText } from "../../lib/contractError";
import { useConversationSnapshot } from "../../lib/inferenceStore";
import { getProjectStore, useProjects, type ProjectsSnapshot } from "../../lib/projectStore";
import type { TreeItemDto } from "../../lib/projects";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { fileKey, fileMarks, type FileMark } from "./stepText";

/** Lo que ha hecho el modelo con cada archivo en la conversación abierta. */
function useMarks(): ReadonlyMap<string, FileMark> {
  const { conversations, activeConversationId } = useConversationSnapshot();
  const messages = conversations.find(({ id }) => id === activeConversationId)?.messages;
  // Mientras se escribe cambia el mensaje, no las marcas: el árbol no se repinta.
  const key = JSON.stringify([
    ...fileMarks(
      (messages ?? []).flatMap((message) => (message.role === "assistant" ? [message] : [])),
    ),
  ]);
  return useMemo(() => new Map(JSON.parse(key) as [string, FileMark][]), [key]);
}

/** Filas de una carpeta que se pintan. Con miles, la ventana se pararía. */
const MAX_ROWS = 500;

const LOCK_ICONS = { hidden: Lock, link: Link2, cloud: Cloud };

function Item({
  item,
  state,
  marks,
}: {
  item: TreeItemDto;
  state: ProjectsSnapshot;
  marks: ReadonlyMap<string, FileMark>;
}) {
  const t = useI18n().t.coding;
  const { read, change } = marks.get(fileKey(item.path)) ?? { read: false, change: null };
  const changeText = change === "applied" ? t.changes.appliedMark : t.changes.proposedMark;
  const store = getProjectStore();
  const open = state.expanded.has(item.path);
  const LockIcon = item.lock === null ? null : LOCK_ICONS[item.lock];
  const mark = LockIcon !== null && item.lock !== null && (
    <span className="law-tree__lock" title={t.lock[item.lock]}>
      <LockIcon size={13} aria-hidden="true" />
      <span className="law-sr-only">{t.lock[item.lock]}</span>
    </span>
  );
  const locked = item.lock === null ? "" : " law-tree__row--locked";
  if (item.folder) {
    const FolderIcon = open ? FolderOpen : Folder;
    // Un enlace no se abre: no se sabe a dónde lleva.
    const closed = item.lock === "link" || item.lock === "cloud";
    return (
      <li>
        <button
          type="button"
          className={`law-tree__row${locked}`}
          aria-expanded={closed ? undefined : open}
          disabled={closed}
          title={item.name}
          onClick={() => store.toggle(item.path)}
        >
          <ChevronRight size={14} className="law-tree__arrow" aria-hidden="true" />
          <FolderIcon size={15} aria-hidden="true" />
          <span className="law-tree__name">{item.name}</span>
          {mark}
        </button>
        {open && !closed && <Level path={item.path} state={state} marks={marks} />}
      </li>
    );
  }
  return (
    <li>
      <span className={`law-tree__row law-tree__row--file${locked}`} title={item.name}>
        <File size={15} aria-hidden="true" />
        <span className="law-tree__name">{item.name}</span>
        {item.shown && (
          <span className="law-tree__shown" title={t.shownMark}>
            <Eye size={13} aria-hidden="true" />
            <span className="law-sr-only">{t.shownMark}</span>
          </span>
        )}
        {read && (
          <span className="law-tree__read" title={t.readMark}>
            <span className="law-sr-only">{t.readMark}</span>
          </span>
        )}
        {change !== null && (
          <span className={`law-tree__change law-tree__change--${change}`} title={changeText}>
            <PenLine size={13} aria-hidden="true" />
            <span className="law-sr-only">{changeText}</span>
          </span>
        )}
        {mark}
        {item.lock === "hidden" && (
          <button
            type="button"
            className="law-tree__show"
            aria-label={t.showFile(item.name)}
            onClick={() => void store.show(item)}
          >
            {t.show}
          </button>
        )}
      </span>
    </li>
  );
}

function Level({
  path,
  state,
  marks,
}: {
  path: string;
  state: ProjectsSnapshot;
  marks: ReadonlyMap<string, FileMark>;
}) {
  const i18n = useI18n();
  const t = i18n.t.coding;
  const folder = state.folders[path];
  if (folder === undefined) return <p className="law-tree__note">{t.loadingFolder}</p>;
  if (folder.items === null) {
    return (
      <p className="law-tree__note law-tree__note--error" role="alert">
        {errorText(folder.error, i18n)}
      </p>
    );
  }
  const items = folder.items.filter((item) => state.withHidden || item.lock !== "hidden");
  if (items.length === 0) return <p className="law-tree__note">{t.emptyFolder}</p>;
  return (
    <ul className="law-tree__level" aria-label={path === "" ? t.fileTree : undefined}>
      {items.slice(0, MAX_ROWS).map((item) => (
        <Item key={item.path} item={item} state={state} marks={marks} />
      ))}
      {items.length > MAX_ROWS && (
        <li className="law-tree__note">
          {t.moreFiles(numberFormat(i18n.language).format(items.length - MAX_ROWS))}
        </li>
      )}
    </ul>
  );
}

export function ProjectFiles() {
  const i18n = useI18n();
  const t = i18n.t.coding;
  const state = useProjects();
  const marks = useMarks();
  const store = getProjectStore();
  const { hidden, withHidden } = state;
  return (
    <div className="law-tree">
      <div className="law-tree__scroll">
        <Level path="" state={state} marks={marks} />
      </div>
      <div className="law-tree__foot">
        {withHidden && <p className="law-tree__hint">{t.hiddenHint}</p>}
        <div className="law-tree__foot-row">
          {hidden !== null && hidden.hidden > 0 && (
            <>
              {!withHidden && (
                <span>
                  {t.hiddenCount(
                    numberFormat(i18n.language).format(hidden.hidden),
                    hidden.cut,
                  )}
                </span>
              )}
              <button
                type="button"
                className="law-tree__link"
                aria-pressed={withHidden}
                onClick={() => store.setWithHidden(!withHidden)}
              >
                {withHidden ? t.hideHidden : t.showHidden}
              </button>
            </>
          )}
          <Button
            size="sm"
            variant="ghost"
            className="law-tree__refresh"
            aria-label={t.refresh}
            title={t.refresh}
            onClick={() => void store.refresh()}
            icon={<RefreshCw size={14} aria-hidden="true" />}
          />
        </div>
      </div>
    </div>
  );
}
