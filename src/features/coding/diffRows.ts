/**
 * De los trozos que cambian a las filas que se pintan (T8, fase 3). Lógica pura.
 */
import type { ChangeDto } from "../../lib/changes";

export interface DiffRow {
  readonly kind: "same" | "out" | "in" | "gap";
  /** Su número antes y después; `null` donde no está. */
  readonly before: number | null;
  readonly after: number | null;
  readonly text: string;
  /** Se queda sin salto de línea al final. */
  readonly bare: boolean;
  /** Solo cambian los espacios: hay que enseñarlos o no se vería nada. */
  readonly spaces: boolean;
}

const squash = (text: string): string => text.replace(/\s+/g, "");

/** Los espacios, a la vista. */
export const showSpaces = (text: string): string => text.replace(/ /g, "·").replace(/\t/g, "→\t");

export function diffRows(change: Pick<ChangeDto, "hunks">): DiffRow[] {
  const rows: DiffRow[] = [];
  change.hunks.forEach((hunk, index) => {
    if (index > 0) {
      rows.push({ kind: "gap", before: null, after: null, text: "", bare: false, spaces: false });
    }
    let before = hunk.oldStart;
    let after = hunk.newStart;
    for (const line of hunk.lines) {
      const text = line.slice(1);
      const row = { text, bare: false, spaces: false };
      if (line[0] === "\\") {
        const last = rows.pop();
        if (last !== undefined) rows.push({ ...last, bare: true });
      } else if (line[0] === "-") {
        rows.push({ ...row, kind: "out", before, after: null });
        before += 1;
      } else if (line[0] === "+") {
        rows.push({ ...row, kind: "in", before: null, after });
        after += 1;
      } else {
        rows.push({ ...row, kind: "same", before, after });
        before += 1;
        after += 1;
      }
    }
  });
  return markSpaces(rows);
}

/** Cada línea quitada con la que se pone en su lugar: si solo se diferencian en
 *  los espacios, se marcan las dos. */
function markSpaces(rows: DiffRow[]): DiffRow[] {
  const marked = [...rows];
  for (let at = 0; at < rows.length; at += 1) {
    if (rows[at]!.kind !== "out") continue;
    let first = at;
    while (rows[at]?.kind === "out") at += 1;
    for (let next = at; rows[next]?.kind === "in" && first < at; next += 1, first += 1) {
      const [old, now] = [rows[first]!, rows[next]!];
      if (old.text !== now.text && squash(old.text) === squash(now.text)) {
        marked[first] = { ...old, spaces: true };
        marked[next] = { ...now, spaces: true };
      }
    }
  }
  return marked;
}

/** El lenguaje de un archivo, para colorearlo; `null` si no se sabe. Las
 *  extensiones que son un alias conocido (`ts`, `py`, `rs`…) valen tal cual. */
export function languageOf(path: string): string | null {
  const name = path.split("/").pop() ?? "";
  const dot = name.lastIndexOf(".");
  if (dot < 0) return null;
  const extension = name.slice(dot + 1).toLowerCase();
  const others: Record<string, string> = { mjs: "js", cjs: "js", htm: "html", vue: "html", psm1: "ps1" };
  return others[extension] ?? extension;
}
