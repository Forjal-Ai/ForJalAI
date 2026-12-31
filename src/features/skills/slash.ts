/**
 * Llamar a una habilidad escribiendo `/` al principio del mensaje (T9, fase 1b).
 * Lógica pura.
 */

/** Lo que se lleva escrito del nombre; `null` = no se está llamando a ninguna. Una
 *  ruta (`/home/yo`) no lo es, ni un `/` en mitad de una frase. */
export function slashQuery(text: string, caret: number): string | null {
  const start = /^\/([^\s/]*)$/.exec(text.slice(0, caret));
  // La palabra tiene que acabar donde está el cursor.
  if (start === null || /^[^\s]/.test(text.slice(caret))) return null;
  return start[1]!.toLowerCase();
}

/** El mensaje sin esa palabra. */
export const withoutSlash = (text: string, caret: number): string =>
  text.slice(caret).replace(/^\s+/, "");

/** Las que encajan con lo escrito: primero las que empiezan así. */
export function slashMatches<T extends { readonly name: string }>(
  items: readonly T[],
  query: string,
): T[] {
  const found = items.filter(({ name }) => name.includes(query));
  return [
    ...found.filter(({ name }) => name.startsWith(query)),
    ...found.filter(({ name }) => !name.startsWith(query)),
  ];
}
