/**
 * La lista que sale al escribir `/` (T9, fase 1b). El cuadro sigue teniendo el foco:
 * flechas para moverse, Intro o Tabulador para elegir y Escape para cerrarla.
 */
import { useEffect, useId, useMemo, useState, type KeyboardEvent, type ReactNode } from "react";
import { useI18n } from "../../i18n/I18nProvider";
import { slashMatches, slashQuery } from "./slash";

/** Algo que se puede llamar: una habilidad o una aplicación. */
export interface SlashItem {
  readonly key: string;
  /** Lo que se escribe detrás de «/». */
  readonly name: string;
  /** Para qué es. */
  readonly text: string;
  /** Qué es, si no es una habilidad. */
  readonly tag?: string;
  readonly pick: (caret: number) => void;
}

export interface Slash {
  /** La lista; `null` = no hay nada que enseñar. */
  readonly menu: ReactNode;
  /** Lo que se le dice al cuadro de escribir para los lectores de pantalla. */
  readonly aria: {
    readonly "aria-autocomplete"?: "list";
    readonly "aria-controls"?: string;
    readonly "aria-activedescendant"?: string;
  };
  /** Dónde está el cursor: cambia al escribir y al moverse. */
  readonly onCaret: (caret: number) => void;
  /** `true` = la tecla era para la lista. */
  readonly onKeyDown: (event: KeyboardEvent) => boolean;
}

export function useSlash({
  text,
  items,
}: {
  text: string;
  /** Lo que se puede usar; vacío = `/` es un carácter más. */
  items: readonly SlashItem[];
}): Slash {
  const t = useI18n().t.skills.picker;
  const id = useId();
  const [caret, setCaret] = useState(0);
  const [index, setIndex] = useState(0);
  /** Se ha cerrado con Escape para este mismo texto. */
  const [closed, setClosed] = useState<string | null>(null);
  const query = items.length === 0 || closed === text ? null : slashQuery(text, caret);
  const found = useMemo(
    () => (query === null ? [] : slashMatches(items, query)),
    [items, query],
  );
  useEffect(() => setIndex(0), [query]);
  const at = Math.min(index, found.length - 1);
  const optionId = (position: number) => `${id}-${position}`;

  if (found.length === 0) {
    return { menu: null, aria: {}, onCaret: setCaret, onKeyDown: () => false };
  }
  return {
    aria: {
      "aria-autocomplete": "list",
      "aria-controls": id,
      "aria-activedescendant": optionId(at),
    },
    onCaret: setCaret,
    onKeyDown: (event) => {
      if (event.nativeEvent.isComposing || event.shiftKey) return false;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        const step = event.key === "ArrowDown" ? 1 : -1;
        setIndex((at + step + found.length) % found.length);
      } else if (event.key === "Enter" || event.key === "Tab") {
        found[at]!.pick(caret);
      } else if (event.key === "Escape") {
        setClosed(text);
      } else {
        return false;
      }
      event.preventDefault();
      return true;
    },
    menu: (
      <div id={id} className="law-slash" role="listbox" aria-label={t.slash}>
        {found.map((item, position) => (
          <div
            key={item.key}
            id={optionId(position)}
            role="option"
            aria-selected={position === at}
            className="law-slash__item"
            // Sin quitarle el foco al cuadro.
            onMouseDown={(event) => event.preventDefault()}
            onMouseMove={() => setIndex(position)}
            onClick={() => item.pick(caret)}
          >
            <span className="law-slash__name">/{item.name}</span>
            <span className="law-slash__when">{item.text}</span>
            {item.tag !== undefined && <span className="law-slash__tag">{item.tag}</span>}
          </div>
        ))}
      </div>
    ),
  };
}
