/** Un panel del cuadro de escribir se abre hacia arriba: nunca más alto que el sitio que
 *  hay, ni fuera de la ventana (T9). */
import { useLayoutEffect, type RefObject } from "react";

/** Lo que se deja hasta el borde de la ventana. */
const EDGE = 16;

export function usePanelPlace(
  open: boolean,
  panel: RefObject<HTMLElement | null>,
  toggle: RefObject<HTMLElement | null>,
): void {
  useLayoutEffect(() => {
    if (!open) return undefined;
    const place = () => {
      const [box, button] = [panel.current, toggle.current];
      if (box === null || button === null) return;
      const { top, left } = button.getBoundingClientRect();
      if (top > EDGE) box.style.setProperty("--law-skills-room", `${Math.floor(top - EDGE)}px`);
      const over = left + box.offsetWidth + EDGE - window.innerWidth;
      box.style.left = `${-Math.max(0, Math.ceil(over))}px`;
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [open, panel, toggle]);
}
