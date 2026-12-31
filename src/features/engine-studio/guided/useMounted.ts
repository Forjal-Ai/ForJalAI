import { useEffect, useRef, type MutableRefObject } from "react";

/** Bandera de montaje: corta las escrituras de estado tras desmontar (el
 *  remonte del doble efecto de StrictMode la restablece). */
export function useMounted(): MutableRefObject<boolean> {
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  return mounted;
}
