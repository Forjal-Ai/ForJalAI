import { useEffect, useRef, type RefObject } from "react";

/**
 * Lo que cierra un menú abierto: pulsar fuera o Escape. Con Escape el foco
 * vuelve al botón que lo abrió, para que no se quede en algo que deja de verse.
 */
export function useDismiss(
  open: boolean,
  root: RefObject<HTMLElement | null>,
  toggle: RefObject<HTMLElement | null>,
  close: () => void,
): void {
  const act = useRef(close);
  act.current = close;
  useEffect(() => {
    if (!open) return undefined;
    const onPointer = (event: MouseEvent) => {
      if (root.current !== null && !root.current.contains(event.target as Node)) act.current();
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (root.current?.contains(document.activeElement) === true) toggle.current?.focus();
      act.current();
    };
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("keydown", onKey);
    };
  }, [open, root, toggle]);
}
