/**
 * Markdown del asistente (T3, fase 1).
 *
 * Seguridad (reglas de T3):
 * - Nunca HTML crudo: sin `rehype-raw` ni `dangerouslySetInnerHTML`.
 *   `react-markdown` convierte los nodos HTML del Markdown en TEXTO literal
 *   (comportamiento con `skipHtml: false`, comprobado por prueba): el usuario
 *   ve lo que mandó el modelo y nada se interpreta.
 * - Lista BLANCA de elementos; lo no permitido se desenvuelve (su texto se
 *   conserva).
 * - Enlaces: jamás `<a href>` (navegaría la ventana principal fuera de la app
 *   e invalidaría la sesión protegida). Solo `http/https` se muestran como
 *   enlace visual no navegable con host visible y «Copiar enlace»; cualquier
 *   otro esquema queda como texto.
 * - Imágenes: jamás `<img>` (la CSP permite `data:`): texto «[imagen: …]».
 * - Código: etiqueta de lenguaje, «Copiar» con el texto exacto y resaltado
 *   por árbol (`highlight.tsx`), solo con lenguajes registrados.
 */

import { memo, type ReactNode } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { CopyButton } from "../CopyButton";
import { useT } from "../../../i18n/I18nProvider";
import { renderHighlight } from "./highlight";
import { safeHttpUrl, urlHost } from "./safeUrl";
import "./markdown.css";

/** Elementos que el Markdown del modelo puede producir. */
export const ALLOWED_ELEMENTS: readonly string[] = [
  "p",
  "br",
  "strong",
  "em",
  "del",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "ul",
  "ol",
  "li",
  "input",
  "blockquote",
  "code",
  "pre",
  "hr",
  "table",
  "thead",
  "tbody",
  "tr",
  "th",
  "td",
  "a",
  "img",
  "sup",
  "section",
];

/** Forma mínima de los nodos hast que entrega react-markdown. */
interface HastLike {
  type: string;
  value?: string;
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: HastLike[];
}

function hastText(node: HastLike | undefined): string {
  if (node === undefined) return "";
  if (node.type === "text") return node.value ?? "";
  return (node.children ?? []).map(hastText).join("");
}

/** Lenguaje declarado en la valla (` ```ts `) → `language-ts`. */
function languageOf(code: HastLike | undefined): string | null {
  const className = code?.properties?.className;
  if (!Array.isArray(className)) return null;
  for (const name of className) {
    if (typeof name === "string" && name.startsWith("language-")) {
      const language = name.slice("language-".length).trim();
      return language === "" ? null : language;
    }
  }
  return null;
}

/** URL de enlaces e imágenes: solo `http/https`; el resto, vacío. */
function urlTransform(url: string): string {
  return safeHttpUrl(url) ?? "";
}

function plainText(children: ReactNode): string | null {
  if (typeof children === "string") return children;
  if (Array.isArray(children) && children.every((child) => typeof child === "string")) {
    return children.join("");
  }
  return null;
}

function SafeLink({ href, children }: { href?: string; children?: ReactNode }) {
  const safe = safeHttpUrl(href);
  if (safe === null) {
    return <span className="law-md__link-text">{children}</span>;
  }
  const text = plainText(children);
  const showsUrl = text !== null && (text === href || text === safe);
  const t = useT().chat;
  return (
    <span className="law-md__link" title={safe}>
      <span className="law-md__link-label">{children}</span>
      {!showsUrl && <span className="law-md__link-host"> ({urlHost(safe)})</span>}
      <CopyButton
        text={safe}
        ariaLabel={t.copyLink(safe)}
        label={null}
        className="law-copy--inline"
      />
    </span>
  );
}

function ImageAsText({ src, alt }: { src?: string; alt?: string }) {
  const safe = safeHttpUrl(src);
  const description = alt !== undefined && alt.trim() !== "" ? `: ${alt}` : "";
  const t = useT().chat;
  return (
    <span className="law-md__image" title={safe ?? undefined}>
      [{t.imageWord}{description}]
      {safe !== null && (
        <CopyButton
          text={safe}
          ariaLabel={t.copyImageLink(safe)}
          label={null}
          className="law-copy--inline"
        />
      )}
    </span>
  );
}

function CodeBlock({ node }: { node?: HastLike }) {
  const code = node?.children?.find(
    (child) => child.type === "element" && child.tagName === "code",
  );
  const language = languageOf(code);
  // remark añade el salto final de la valla: no forma parte del código.
  const text = hastText(code).replace(/\n$/, "");
  const highlighted = language === null ? null : renderHighlight(language, text);
  const t = useT().chat;
  return (
    <div className="law-md__code">
      <div className="law-md__code-header">
        <span className="law-md__code-lang">{language ?? t.plainTextLanguage}</span>
        <CopyButton text={text} ariaLabel={t.copyCode} />
      </div>
      <pre className="law-md__code-body">
        <code className={highlighted === null ? undefined : "hljs"}>
          {highlighted ?? text}
        </code>
      </pre>
    </div>
  );
}

const COMPONENTS: Components = {
  a: ({ href, children }) => <SafeLink href={href}>{children}</SafeLink>,
  img: ({ src, alt }) => (
    <ImageAsText src={typeof src === "string" ? src : undefined} alt={alt} />
  ),
  pre: ({ node }) => <CodeBlock node={node as unknown as HastLike | undefined} />,
  input: ({ type, checked }) =>
    type === "checkbox" ? (
      <input type="checkbox" checked={checked === true} disabled readOnly />
    ) : null,
  table: ({ children }) => (
    <div className="law-md__table-wrap">
      <table>{children}</table>
    </div>
  ),
};

const REMARK_PLUGINS = [remarkGfm];

export interface MarkdownViewProps {
  text: string;
}

/** Memorizado: un mensaje terminado no se vuelve a analizar. */
export const MarkdownView = memo(function MarkdownView({ text }: MarkdownViewProps) {
  return (
    <div className="law-md">
      <ReactMarkdown
        remarkPlugins={REMARK_PLUGINS}
        allowedElements={ALLOWED_ELEMENTS}
        unwrapDisallowed
        skipHtml={false}
        urlTransform={urlTransform}
        components={COMPONENTS}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
});
