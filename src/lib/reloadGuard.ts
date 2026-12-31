/**
 * Recargar la ventana deja el chat sin quien lo guarde (decisión 59), y solo queda cerrar ForJalAI y
 * abrirla otra vez. F5 es una costumbre del navegador y aquí no sirve para nada, así que se quitan sus
 * teclas y, del botón derecho, el menú que ofrece «Actualizar» (T16). El de copiar y pegar se queda.
 */
const EDITABLE = "input, textarea, [contenteditable=''], [contenteditable='true'], img";

const isReload = ({ key, ctrlKey }: KeyboardEvent): boolean =>
  key === "F5" || (ctrlKey && key.toLowerCase() === "r");

/** Devuelve cómo quitarlo. */
export function installReloadGuard(target: Window): () => void {
  const onKey = (event: KeyboardEvent) => {
    if (isReload(event)) event.preventDefault();
  };
  const onMenu = (event: MouseEvent) => {
    const onText = event.target instanceof Element && event.target.closest(EDITABLE) !== null;
    if (!onText && (target.getSelection()?.isCollapsed ?? true)) event.preventDefault();
  };
  // Antes que nadie: ninguna pantalla puede quedarse la tecla para sí.
  target.addEventListener("keydown", onKey, true);
  target.addEventListener("contextmenu", onMenu);
  return () => {
    target.removeEventListener("keydown", onKey, true);
    target.removeEventListener("contextmenu", onMenu);
  };
}
