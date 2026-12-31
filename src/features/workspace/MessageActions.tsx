/**
 * Lo que se puede hacer con una pregunta y su respuesta (T8, fase 1c): cambiar
 * la pregunta, pedir otra respuesta, a este modelo o a otro, y pasar de una
 * versión a otra. Solo presentación: las reglas son de `Workspace`.
 */
import { useRef, useState, type ReactNode } from "react";
import { ChevronLeft, ChevronRight, ChevronUp, Pencil, RefreshCw } from "lucide-react";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { useDismiss } from "../../lib/useDismiss";

/** Lo que pide cada botón. Es siempre el mismo objeto: los mensajes que no
 *  cambian no se repintan. */
export interface MessageActions {
  readonly edit: (questionId: string) => void;
  readonly again: (questionId: string) => void;
  /** Enseña esa versión de la pregunta. */
  readonly show: (questionId: string) => void;
  /** Abre el menú de modelos de esa pregunta; `null` = lo cierra. */
  readonly models: (questionId: string | null) => void;
}

export interface MessageToolsProps {
  actions: MessageActions;
  /** La pregunta: la del propio mensaje o la que contesta. */
  questionId: string;
  /** Sus versiones, si tiene más de una. */
  versions: readonly string[] | undefined;
  /** Hay una respuesta en marcha u otra operación: todo espera. */
  locked: boolean;
  /** En la conversación no cabe nada más. */
  full: boolean;
}

/** «‹ 2 de 3 ›»; nada si solo hay una. */
function VersionSwitch({ actions, questionId, versions, locked }: MessageToolsProps) {
  const { t: all, language } = useI18n();
  if (versions === undefined) return null;
  const t = all.chat.versions;
  const figure = numberFormat(language).format;
  const at = versions.indexOf(questionId);
  const arrow = (step: -1 | 1, label: string, icon: ReactNode) => {
    const target = versions[at + step];
    return (
      <button
        type="button"
        className="law-copy law-versions__arrow"
        aria-label={label}
        title={label}
        disabled={locked || target === undefined}
        onClick={() => target !== undefined && actions.show(target)}
      >
        {icon}
      </button>
    );
  };
  return (
    <span className="law-versions" role="group" aria-label={t.label}>
      {arrow(-1, t.previous, <ChevronLeft size={15} aria-hidden="true" />)}
      <span>{t.position(figure(at + 1), figure(versions.length))}</span>
      {arrow(1, t.next, <ChevronRight size={15} aria-hidden="true" />)}
    </span>
  );
}

/** Bajo una pregunta. Las flechas van bajo su respuesta; si no la tiene, aquí. */
export function QuestionTools({ answered, ...props }: MessageToolsProps & { answered: boolean }) {
  const t = useI18n().t.chat.versions;
  return (
    <div className="law-workspace__question-actions">
      <button
        type="button"
        className="law-copy"
        title={t.editTitle}
        disabled={props.locked || props.full}
        onClick={() => props.actions.edit(props.questionId)}
      >
        <Pencil size={13} aria-hidden="true" />
        {t.edit}
      </button>
      {!answered && <VersionSwitch {...props} />}
    </div>
  );
}

/** Lado del menú si hay sitio, y lo que se separa del borde. */
const MENU_PX = 352;
const EDGE_PX = 12;

interface MenuPlace {
  readonly up: boolean;
  /** Medidas en píxeles; `left`, desde el botón. */
  readonly style: { readonly left: number; readonly width: number; readonly maxHeight: number };
}

/** Dónde se abre el menú. La conversación recorta lo que sale de ella: va hacia
 *  donde queda más hueco y no es mayor que ese hueco. */
function placeMenu(button: HTMLElement): MenuPlace {
  const area = (
    button.closest(".law-chat__scroll") ?? document.documentElement
  ).getBoundingClientRect();
  const at = button.getBoundingClientRect();
  const above = at.top - area.top;
  const below = area.bottom - at.bottom;
  // Hacia arriba no tapa lo que viene después: basta con que quepa.
  const up = above >= Math.min(MENU_PX, below);
  const width = Math.min(MENU_PX, area.width - 2 * EDGE_PX);
  return {
    up,
    style: {
      left: Math.max(area.left + EDGE_PX, Math.min(at.left, area.right - EDGE_PX - width)) - at.left,
      width,
      maxHeight: Math.max(160, Math.min(MENU_PX, (up ? above : below) - 2 * EDGE_PX)),
    },
  };
}

/** «Contestar con…» y su menú de modelos. */
function AnswerWith({
  actions,
  questionId,
  locked,
  full,
  menu,
}: MessageToolsProps & { menu: ReactNode | undefined }) {
  const t = useI18n().t.chat.versions;
  const [place, setPlace] = useState<MenuPlace | null>(null);
  const root = useRef<HTMLSpanElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const open = menu !== undefined;
  useDismiss(open, root, toggle, () => actions.models(null));
  return (
    <span className="law-chip-menu" ref={root}>
      <button
        type="button"
        ref={toggle}
        className="law-copy"
        title={t.withTitle}
        aria-expanded={open}
        disabled={locked || full}
        onClick={(event) => {
          setPlace(placeMenu(event.currentTarget));
          actions.models(open ? null : questionId);
        }}
      >
        {t.with}
        <ChevronUp size={13} aria-hidden="true" />
      </button>
      {open && (
        <span
          className={`law-chip-menu__panel law-answer-with__panel${
            place?.up === false ? " law-answer-with__panel--down" : ""
          }`}
          style={place?.style}
          role="group"
          aria-label={t.with}
        >
          {menu}
        </span>
      )}
    </span>
  );
}

/** Bajo una respuesta terminada. */
export function AnswerTools({
  ready,
  retryable,
  menu,
  ...props
}: MessageToolsProps & {
  /** Hay un modelo listo para contestar. */
  ready: boolean;
  /** Ya sale «Reintentar», que es lo que toca con una que no terminó. */
  retryable: boolean;
  menu: ReactNode | undefined;
}) {
  const t = useI18n().t.chat.versions;
  return (
    <>
      {!retryable && (
        <button
          type="button"
          className="law-copy"
          title={t.againTitle}
          disabled={props.locked || props.full || !ready}
          onClick={() => props.actions.again(props.questionId)}
        >
          <RefreshCw size={13} aria-hidden="true" />
          {t.again}
        </button>
      )}
      <AnswerWith {...props} menu={menu} />
      <VersionSwitch {...props} />
    </>
  );
}
