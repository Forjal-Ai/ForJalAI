/** «3 aplicaciones»: cuántas y de qué (T9, fase 2c). Donde no cabe se queda el número: lo
 *  decide la hoja de estilo, y el nombre entero lo dice el botón. */
export function CountLabel({ text }: { text: string }) {
  const at = text.indexOf(" ");
  return (
    <>
      {text.slice(0, at)}
      <span className="law-thinking__word">{text.slice(at)}</span>
    </>
  );
}
