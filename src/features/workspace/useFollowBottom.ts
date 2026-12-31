/**
 * Seguimiento del final de la conversación (T3, fase 2).
 *
 * - Mientras el usuario está abajo, el texto que llega se sigue solo.
 * - Si sube a leer, no se le mueve: `atBottom` pasa a `false` y la vista
 *   ofrece «Ir al final».
 * - Al cambiar de conversación (`resetKey`) se va al final.
 * - Si cambia el sitio que hay (otra ventana, «Detalles», un cuadro más alto), quien estaba
 *   abajo sigue abajo: lo último puede ser una aplicación que espera permiso.
 */

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { isNearBottom } from "./layout";

export function useFollowBottom(contentKey: string, resetKey: string | null) {
  const ref = useRef<HTMLDivElement | null>(null);
  const following = useRef(true);
  const [atBottom, setAtBottom] = useState(true);

  const scrollToEnd = useCallback(() => {
    const element = ref.current;
    if (element === null) return;
    element.scrollTop = element.scrollHeight;
  }, []);

  const onScroll = useCallback(() => {
    const element = ref.current;
    if (element === null) return;
    const near = isNearBottom(element);
    following.current = near;
    setAtBottom(near);
  }, []);

  const goToEnd = useCallback(() => {
    following.current = true;
    setAtBottom(true);
    scrollToEnd();
  }, [scrollToEnd]);

  useLayoutEffect(() => {
    following.current = true;
    setAtBottom(true);
    scrollToEnd();
  }, [resetKey, scrollToEnd]);

  useLayoutEffect(() => {
    if (following.current) scrollToEnd();
  }, [contentKey, scrollToEnd]);

  useEffect(() => {
    const element = ref.current;
    if (element === null || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (following.current) scrollToEnd();
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [resetKey, scrollToEnd]);

  return { ref, onScroll, atBottom, goToEnd };
}
