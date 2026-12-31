/**
 * Lo que se ha leído de un archivo (T13): página a página, y las tablas como tablas. Sirve
 * para comprobarlo, sobre todo si estaba escaneado.
 */
import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { TriangleAlert, X } from "lucide-react";
import { Button } from "../../components";
import { numberFormat } from "../../i18n/format";
import { useI18n } from "../../i18n/I18nProvider";
import { readDocument, type FileDto, type ReadDocumentDto } from "../../lib/attachments";
import { fileWarnings, skippedReasons } from "./files";

type Read = ReadDocumentDto | "loading" | "gone" | "failed";

export function FileView({
  file,
  conversationId,
  onClose,
}: {
  file: FileDto;
  conversationId: string | null;
  onClose: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.files;
  const [chosen, setChosen] = useState(0);
  const [read, setRead] = useState<Read>("loading");
  const dialog = useRef<HTMLDialogElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const count = (value: number) => numberFormat(i18n.language).format(value);
  // Sin puntos de millar: puede ser un año o un número de factura.
  const figure = numberFormat(i18n.language, {
    useGrouping: false,
    maximumFractionDigits: 10,
  }).format;

  // Encima de todo, con el resto de la ventana apartado: lo hace el propio navegador, que
  // también lo cierra con Escape y devuelve el foco.
  useEffect(() => {
    const element = dialog.current;
    if (element === null || element.open) return;
    if (typeof element.showModal === "function") element.showModal();
    else element.setAttribute("open", "");
  }, []);

  useEffect(() => {
    let alive = true;
    setRead("loading");
    readDocument(conversationId, file.id, chosen)
      .then((found) => alive && setRead(found ?? "gone"))
      .catch(() => alive && setRead("failed"));
    body.current?.scrollTo?.({ top: 0 });
    return () => {
      alive = false;
    };
  }, [conversationId, file.id, chosen]);

  const warnings = [...fileWarnings(file, i18n, false), ...skippedReasons(file, i18n)];
  const { documents } = file.facts;
  return createPortal(
    <dialog
      ref={dialog}
      className="law-file-view"
      aria-labelledby={titleId}
      onClose={onClose}
      onCancel={onClose}
      // Pulsar fuera: el propio diálogo es lo que hay detrás de su contenido.
      onClick={(event) => event.target === event.currentTarget && onClose()}
    >
      <div className="law-file-view__panel">
        <header className="law-file-view__header">
          <div>
            <h2 id={titleId}>{t.view.title(file.name)}</h2>
            <p>{t.view.about}</p>
          </div>
          <Button size="sm" variant="ghost" aria-label={t.view.close} onClick={onClose}>
            <X size={16} aria-hidden="true" />
          </Button>
        </header>
        {warnings.length > 0 && (
          <ul className="law-file-view__warnings">
            {warnings.map((warning) => (
              <li key={warning}>
                <TriangleAlert size={14} aria-hidden="true" />
                <span>{warning}</span>
              </li>
            ))}
          </ul>
        )}
        {documents.length > 1 && (
          <nav className="law-file-view__documents" aria-label={t.view.documents}>
            {documents.map((document, at) => (
              <button
                key={document.name}
                type="button"
                aria-pressed={at === chosen}
                onClick={() => setChosen(at)}
              >
                {document.name}
              </button>
            ))}
          </nav>
        )}
        <div className="law-file-view__body" ref={body} tabIndex={0}>
          {typeof read === "string" ? (
            <p className="law-file-view__note" role="status">
              {t.view[read]}
            </p>
          ) : (
            <>
              {read.tables.map((table, at) => (
                <section key={`${at}-${table.name}`} className="law-file-view__table">
                  <h3>
                    {table.name}
                    {table.title !== "" && <span> · {table.title}</span>}
                  </h3>
                  <div>
                    <table>
                      <thead>
                        <tr>
                          {table.columns.map((column, index) => (
                            <th key={index} scope="col">
                              {column}
                            </th>
                          ))}
                        </tr>
                      </thead>
                      <tbody>
                        {table.rows.map((row, index) => (
                          <tr key={index}>
                            {row.map((cell, column) =>
                              typeof cell === "number" ? (
                                <td key={column} className="law-file-view__number">
                                  {figure(cell)}
                                </td>
                              ) : (
                                <td key={column}>{cell}</td>
                              ),
                            )}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                  {table.rows.length < table.total && (
                    <p className="law-file-view__note">
                      {t.view.firstRows(count(table.rows.length), count(table.total))}
                    </p>
                  )}
                </section>
              ))}
              {read.parts.map((part, at) => (
                <section key={at} className="law-file-view__page">
                  {(read.unit !== "part" || read.lines.length > 1) && (
                    <h3>
                      {read.unit === "part"
                        ? t.view.line(count(read.lines[at] ?? 1))
                        : t.view[read.unit](count(at + 1))}
                    </h3>
                  )}
                  {part.trim() === "" ? (
                    <p className="law-file-view__note">{t.view.empty}</p>
                  ) : (
                    <pre>{part.trim()}</pre>
                  )}
                </section>
              ))}
              {read.cut && <p className="law-file-view__note">{t.view.more}</p>}
            </>
          )}
        </div>
      </div>
    </dialog>,
    document.body,
  );
}
