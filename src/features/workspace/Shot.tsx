/**
 * Una imagen adjunta (T13): en pequeño en el cuadro de escribir, más grande en la pregunta
 * enviada y entera al pulsarla. Se queda siempre a la vista: un modelo pequeño lee mal algún
 * nombre, y así se puede comprobar.
 */
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ImageOff, X } from "lucide-react";
import { numberFormat } from "../../i18n/format";
import { useI18n } from "../../i18n/I18nProvider";
import { loadImage, type ImageDto } from "../../lib/attachments";
import "./files.css";

/** Su dirección dentro de la ventana; `null` = cargándose, `"gone"` = ya no está. */
function usePicture(
  image: ImageDto,
  conversationId: string | null,
  blob: Blob | undefined,
): string | null {
  const [url, setUrl] = useState<string | null>(null);
  const { id, format } = image;
  useEffect(() => {
    let alive = true;
    let own: string | null = null;
    const show = (found: Blob | null): void => {
      if (!alive) return;
      own = found === null ? null : URL.createObjectURL(found);
      setUrl(own ?? "gone");
    };
    if (blob !== undefined) show(blob);
    else {
      loadImage(conversationId, { id, format } as ImageDto)
        .then(show)
        .catch(() => show(null));
    }
    return () => {
      alive = false;
      if (own !== null) URL.revokeObjectURL(own);
    };
  }, [id, format, conversationId, blob]);
  return url;
}

export function Shot({
  image,
  conversationId,
  blob,
  children,
}: {
  image: ImageDto;
  conversationId: string | null;
  /** La imagen, si aún está a mano. */
  blob?: Blob;
  /** El botón de quitarla. */
  children?: ReactNode;
}) {
  const t = useI18n().t.files.picture;
  const url = usePicture(image, conversationId, blob);
  const [open, setOpen] = useState(false);
  const { width, height } = image.facts;
  return (
    <span className="law-shot">
      {url === "gone" ? (
        <span className="law-shot__gone" title={image.name}>
          <ImageOff size={16} aria-hidden="true" />
          {t.gone(image.name)}
        </span>
      ) : (
        <button
          type="button"
          className="law-shot__open"
          aria-label={t.open(image.name)}
          aria-haspopup="dialog"
          title={image.name}
          onClick={() => setOpen(true)}
        >
          {/* Con sus medidas: así no se mueve nada al llegar. */}
          <img
            src={url ?? undefined}
            alt=""
            width={width || undefined}
            height={height || undefined}
            draggable={false}
          />
        </button>
      )}
      {children}
      {open && url !== null && (
        <PictureView image={image} url={url} onClose={() => setOpen(false)} />
      )}
    </span>
  );
}

/** La imagen entera, sobre todo lo demás. */
function PictureView({
  image,
  url,
  onClose,
}: {
  image: ImageDto;
  url: string;
  onClose: () => void;
}) {
  const { t, language } = useI18n();
  const dialog = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const count = numberFormat(language, { useGrouping: false }).format;
  useEffect(() => {
    const element = dialog.current;
    if (element === null || element.open) return;
    if (typeof element.showModal === "function") element.showModal();
    else element.setAttribute("open", "");
  }, []);
  const { width, height } = image.facts;
  return createPortal(
    <dialog
      ref={dialog}
      className="law-look"
      aria-labelledby={titleId}
      onClose={onClose}
      onCancel={onClose}
    >
      <header className="law-look__bar">
        <h2 id={titleId}>{image.name}</h2>
        {width > 0 && (
          <span>
            {count(width)} × {count(height)}
          </span>
        )}
        <button type="button" aria-label={t.files.view.close} onClick={onClose}>
          <X size={18} aria-hidden="true" />
        </button>
      </header>
      {/* Pulsar en cualquier sitio la cierra. */}
      <div className="law-look__picture" onClick={onClose}>
        <img src={url} alt={image.name} />
      </div>
    </dialog>,
    document.body,
  );
}
