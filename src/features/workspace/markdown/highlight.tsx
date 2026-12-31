/**
 * Resaltado de código (T3, fase 1).
 *
 * Una sola instancia de lowlight para toda la app, con una lista CERRADA de
 * lenguajes (los alias los aporta cada gramática: `sh`, `js`, `ts`, `py`,
 * `ps1`, `toml`, `html`…). No se usa `rehype-highlight`: importa el juego
 * `common` (37 lenguajes) aunque se le pase otra lista y crea una instancia
 * nueva —con sus expresiones regulares sin compilar— en cada análisis, es
 * decir, en cada fragmento recibido durante el streaming.
 *
 * Sin autodetección: un bloque sin lenguaje o con uno no registrado se
 * muestra como texto (la detección es lenta y se equivoca).
 *
 * La salida de lowlight es un ÁRBOL (nunca HTML en cadena): `renderHighlight`
 * lo convierte en `<span className>` + texto y descarta cualquier otro nodo.
 */

import type { ReactNode } from "react";
import { createLowlight } from "lowlight";
import bash from "highlight.js/lib/languages/bash";
import c from "highlight.js/lib/languages/c";
import cpp from "highlight.js/lib/languages/cpp";
import csharp from "highlight.js/lib/languages/csharp";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import go from "highlight.js/lib/languages/go";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import markdown from "highlight.js/lib/languages/markdown";
import powershell from "highlight.js/lib/languages/powershell";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import shell from "highlight.js/lib/languages/shell";
import sql from "highlight.js/lib/languages/sql";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";

export const HIGHLIGHT_LANGUAGES = {
  bash,
  c,
  cpp,
  csharp,
  css,
  diff,
  go,
  ini,
  java,
  javascript,
  json,
  markdown,
  powershell,
  python,
  rust,
  shell,
  sql,
  typescript,
  xml,
  yaml,
} as const;

const lowlight = createLowlight(HIGHLIGHT_LANGUAGES);

/** ¿El lenguaje (o alias) declarado está registrado? */
export function isHighlightable(language: string | null): language is string {
  return language !== null && language !== "" && lowlight.registered(language);
}

/** Forma mínima del árbol que devuelve lowlight (hast). */
interface HastNode {
  type: string;
  value?: string;
  tagName?: string;
  properties?: { className?: unknown };
  children?: HastNode[];
}

function classNameOf(node: HastNode): string | undefined {
  const value = node.properties?.className;
  if (!Array.isArray(value)) return undefined;
  const names = value.filter((name): name is string => typeof name === "string");
  return names.length > 0 ? names.join(" ") : undefined;
}

function renderNodes(nodes: readonly HastNode[], prefix: string): ReactNode[] {
  const out: ReactNode[] = [];
  nodes.forEach((node, index) => {
    if (node.type === "text" && typeof node.value === "string") {
      out.push(node.value);
    } else if (node.type === "element" && node.tagName === "span") {
      const key = `${prefix}.${index}`;
      out.push(
        <span key={key} className={classNameOf(node)}>
          {renderNodes(node.children ?? [], key)}
        </span>,
      );
    }
    // Cualquier otro tipo de nodo se descarta: solo `span` + texto.
  });
  return out;
}

/** Código resaltado como elementos React, o `null` si el lenguaje no está
 *  registrado o el resaltador falla (entonces se pinta como texto). */
export function renderHighlight(language: string, code: string): ReactNode[] | null {
  if (!isHighlightable(language)) return null;
  try {
    const tree = lowlight.highlight(language, code) as unknown as HastNode;
    return renderNodes(tree.children ?? [], "h");
  } catch {
    return null;
  }
}
