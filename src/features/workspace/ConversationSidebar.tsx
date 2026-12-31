/**
 * Barra de conversaciones del chat (T3, fase 2; rediseño T3b, fase 3).
 *
 * Solo presentación: las operaciones (crear, abrir, renombrar, eliminar) y
 * sus reglas viven en `Workspace` y en las capas de conversación. Conserva
 * el comportamiento de T0.I5: renombrado y borrado persistentes con
 * confirmación previa cuando hay ruta con base; en la rama sin ruta, borrar
 * es directo (memoria de sesión).
 *
 * T3b: título «Conversaciones» con el botón de ocultar; «Nueva conversación»
 * (Ctrl+N, lo captura `Workspace`); buscador por título (en memoria, sin
 * consultas nuevas); cada fila con su título y cuándo fue (en modo técnico,
 * debajo, «modelo · hora/día»; T6: en Sencillo, una línea por fila); renombrar
 * guardar en un archivo (T8, fase 1b; solo con la ruta protegida) y eliminar,
 * dentro de un menú «⋯» que solo se ve en la fila activa, al pasar
 * el ratón o con el foco. Sin nota explicativa ni número de mensajes.
 *
 * Orden y agrupación: de la más reciente a la más antigua, por día local
 * (`groupConversations`).
 */

import { useEffect, useRef, useState } from "react";
import {
  FileDown,
  MoreHorizontal,
  PanelLeftClose,
  Pencil,
  Plus,
  Search,
  Trash2,
} from "lucide-react";
import { Button } from "../../components";
import type { ConversationDto } from "../../lib/inferenceController";
import { conversationMeta, filterConversations, groupConversations, whenLabel } from "./layout";
import { useI18n, useT } from "../../i18n/I18nProvider";

export interface ConversationSidebarProps {
  /** Dentro de otra barra, que ya lleva su cabecera (Programar). */
  embedded?: boolean;
  conversations: readonly ConversationDto[];
  activeId: string | null;
  nowMs: number;
  /** Hay ruta con base: renombrar/eliminar persistentes con confirmación. */
  persistent: boolean;
  /** Escritura en curso o turno vivo: renombrar/eliminar deshabilitados. */
  managing: boolean;
  /** Escritura en curso: confirmar ahora no haría nada (el núcleo atiende una
   *  a la vez), así que «Guardar» y «Sí, eliminar» esperan. */
  busy?: boolean;
  /** Está a la vista la conversación nueva, que aún no existe (T6, fase 5). */
  creatingNew?: boolean;
  /** Avanzado (o ventana experimental): errores con su código. */
  technical: boolean;
  loading: boolean;
  loadError: { code: string; message: string } | null;
  renamingId: string | null;
  renameDraft: string;
  deletingId: string | null;
  onHide: () => void;
  onCreate: () => void;
  onSelect: (conversation: ConversationDto) => void;
  onRenameDraft: (value: string) => void;
  onStartRename: (conversation: ConversationDto) => void;
  onCommitRename: () => void;
  onCancelRename: () => void;
  onStartDelete: (conversation: ConversationDto) => void;
  onCancelDelete: () => void;
  onDelete: (conversation: ConversationDto) => void;
  /** «Guardar conversación…»; sin ella, la opción no sale. */
  onSave?: (conversation: ConversationDto) => void;
  /** Ya hay un diálogo de guardar abierto. */
  saving?: boolean;
}

/** Menú «⋯» de una fila: Renombrar (con base), Guardar y Eliminar. */
function RowMenu({
  conversation,
  persistent,
  managing,
  open,
  onOpenChange,
  onRename,
  onDelete,
  onSave,
  saving,
}: {
  conversation: ConversationDto;
  persistent: boolean;
  managing: boolean;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onRename: () => void;
  onDelete: () => void;
  onSave?: () => void;
  saving: boolean;
}) {
  const t = useT().chat;
  const rootRef = useRef<HTMLSpanElement>(null);
  const panelId = `law-convo-menu-${conversation.id}`;

  useEffect(() => {
    if (!open) return undefined;
    const onPointer = (event: MouseEvent) => {
      if (rootRef.current !== null && !rootRef.current.contains(event.target as Node)) {
        onOpenChange(false);
      }
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onOpenChange(false);
    };
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open, onOpenChange]);

  const run = (action: () => void) => () => {
    onOpenChange(false);
    action();
  };

  return (
    <span
      className={`law-convo-menu${open ? " law-convo-menu--open" : ""}`}
      ref={rootRef}
    >
      <button
        type="button"
        className="law-convo-menu__toggle"
        aria-label={t.moreActionsFor(conversation.title)}
        title={t.moreActions}
        aria-expanded={open}
        aria-controls={panelId}
        onClick={() => onOpenChange(!open)}
      >
        <MoreHorizontal size={16} aria-hidden="true" />
      </button>
      {open && (
        <span
          id={panelId}
          className="law-convo-menu__panel"
          role="group"
          aria-label={t.actionsOf(conversation.title)}
        >
          {persistent && (
            <button
              type="button"
              className="law-convo-menu__item"
              disabled={managing}
              aria-label={t.renameOf(conversation.title)}
              onClick={run(onRename)}
            >
              <Pencil size={14} aria-hidden="true" />
              {t.rename}
            </button>
          )}
          {onSave !== undefined && (
            <button
              type="button"
              className="law-convo-menu__item"
              disabled={saving}
              aria-label={t.saveConversationOf(conversation.title)}
              onClick={run(onSave)}
            >
              <FileDown size={14} aria-hidden="true" />
              {t.saveConversation}
            </button>
          )}
          <button
            type="button"
            className="law-convo-menu__item"
            disabled={persistent && managing}
            aria-label={t.removeOf(conversation.title)}
            onClick={run(onDelete)}
          >
            <Trash2 size={14} aria-hidden="true" />
            {t.remove}
          </button>
        </span>
      )}
    </span>
  );
}

export function ConversationSidebar(props: ConversationSidebarProps) {
  const { conversations, activeId, persistent, managing, technical } = props;
  const i18n = useI18n();
  const t = i18n.t.chat;
  const [query, setQuery] = useState("");
  /** Fila con el menú «⋯» abierto (una a la vez). */
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const visible = filterConversations(conversations, query);
  const groups = groupConversations(visible, props.nowMs, i18n);
  const searching = query.trim() !== "";

  const Bar = props.embedded === true ? "div" : "aside";
  return (
    <Bar
      className={`${props.embedded === true ? "law-chat__list" : "law-chat__sidebar"}${
        technical ? " law-chat__sidebar--technical" : ""
      }`}
      aria-label={props.embedded === true ? undefined : t.conversations}
    >
      <div className="law-chat__sidebar-top">
        {props.embedded !== true && (
          <div className="law-chat__sidebar-head">
            <h2 className="law-chat__sidebar-title">{t.conversations}</h2>
            <Button
              size="sm"
              variant="ghost"
              aria-label={t.hideConversations}
              title={t.hideConversations}
              onClick={props.onHide}
              icon={<PanelLeftClose size={18} aria-hidden="true" />}
            />
          </div>
        )}
        <Button
          size="sm"
          variant="secondary"
          className="law-chat__new"
          aria-current={props.creatingNew ? "page" : undefined}
          aria-keyshortcuts="Control+N"
          title={t.newConversationShortcut}
          onClick={props.onCreate}
        >
          <Plus size={14} aria-hidden="true" />
          {t.newConversation}
          <kbd className="law-chat__kbd" aria-hidden="true">
            Ctrl+N
          </kbd>
        </Button>
        {conversations.length > 0 && (
          <label className="law-chat__search">
            <Search size={14} aria-hidden="true" />
            <input
              type="search"
              className="law-chat__search-input"
              aria-label={t.searchConversations}
              placeholder={t.searchPlaceholder}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </label>
        )}
      </div>
      {props.loading && conversations.length === 0 && (
        <p className="law-workspace__conversations-note" role="status">
          {t.loadingConversations}
        </p>
      )}
      {conversations.length === 0 && !props.loading ? (
        <p className="law-workspace__conversations-note">{t.noConversations}</p>
      ) : searching && visible.length === 0 ? (
        <p className="law-workspace__conversations-note" role="status">
          {t.noMatch}
        </p>
      ) : (
        <nav className="law-chat__groups" aria-label={t.conversationList}>
          {groups.map((group) => (
            <div key={group.id} className="law-chat__group">
              <h3 className="law-chat__group-title">{group.label}</h3>
              <ul className="law-workspace__conversations-list">
                {group.items.map((conversation) => {
                  const active = conversation.id === activeId;
                  const renaming = persistent && props.renamingId === conversation.id;
                  const deleting = persistent && props.deletingId === conversation.id;
                  return (
                    <li
                      key={conversation.id}
                      className={`law-workspace__conversations-item${
                        active ? " law-workspace__conversations-item--active" : ""
                      }`}
                    >
                      {renaming ? (
                        <span className="law-workspace__convo-rename">
                          <input
                            className="law-workspace__convo-rename-input"
                            aria-label={t.newTitleOf(conversation.title)}
                            value={props.renameDraft}
                            onChange={(event) => props.onRenameDraft(event.target.value)}
                            onKeyDown={(event) => {
                              if (event.key === "Enter") {
                                event.preventDefault();
                                if (!props.busy) props.onCommitRename();
                              } else if (event.key === "Escape") {
                                event.preventDefault();
                                props.onCancelRename();
                              }
                            }}
                            autoFocus
                          />
                          <Button size="sm" disabled={props.busy} onClick={props.onCommitRename}>
                            {i18n.t.common.save}
                          </Button>
                          <Button size="sm" variant="ghost" onClick={props.onCancelRename}>
                            {i18n.t.common.cancel}
                          </Button>
                        </span>
                      ) : (
                        <>
                          <button
                            type="button"
                            className="law-workspace__convo"
                            aria-pressed={active}
                            // Nombre propio («Abrir …», como «Renombrar …» y
                            // «Eliminar …»): una conversación titulada «Nueva
                            // conversación» no se confunde con el botón de crear.
                            aria-label={t.openConversation(conversation.title)}
                            title={conversation.title}
                            onClick={() => props.onSelect(conversation)}
                          >
                            <span className="law-workspace__convo-title">
                              {conversation.title}
                            </span>
                            <span className="law-workspace__convo-meta">
                              {technical
                                ? conversationMeta(conversation, props.nowMs, i18n)
                                : whenLabel(conversation.updatedAtMs, props.nowMs, i18n)}
                            </span>
                          </button>
                          {!deleting && (
                            <RowMenu
                              conversation={conversation}
                              persistent={persistent}
                              managing={managing}
                              open={menuFor === conversation.id}
                              onOpenChange={(open) => setMenuFor(open ? conversation.id : null)}
                              onRename={() => props.onStartRename(conversation)}
                              onDelete={() =>
                                persistent
                                  ? props.onStartDelete(conversation)
                                  : props.onDelete(conversation)
                              }
                              onSave={
                                props.onSave === undefined
                                  ? undefined
                                  : () => props.onSave?.(conversation)
                              }
                              saving={props.saving === true}
                            />
                          )}
                        </>
                      )}
                      {deleting && (
                        <span className="law-workspace__convo-confirm" role="alert">
                          <span>{t.confirmDelete(conversation.title)}</span>
                          <Button
                            size="sm"
                            variant="danger"
                            disabled={props.busy}
                            onClick={() => props.onDelete(conversation)}
                          >
                            {t.yesDelete}
                          </Button>
                          <Button size="sm" variant="ghost" onClick={props.onCancelDelete}>
                            {i18n.t.common.no}
                          </Button>
                        </span>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </nav>
      )}
      {props.loadError !== null && (
        <p className="law-workspace__error" role="alert">
          {technical
            ? t.loadErrorTechnical(props.loadError.code, props.loadError.message)
            : t.loadError(props.loadError.message)}
        </p>
      )}
    </Bar>
  );
}
