/**
 * «Hacer sitio» (T12): los programas abiertos que más memoria ocupan, y «Cerrar» en cada uno.
 * Cerrar es pedírselo, como al pulsar su X: puede preguntar si hay algo sin guardar, y nunca se
 * insiste. Solo mira al abrirse, al pedirlo, después de cerrar uno y, en Sistema, si la memoria
 * libre cambia mucho.
 */
import { useCallback, useEffect, useState } from "react";
import { AppWindow, CircleAlert, RefreshCw, X } from "lucide-react";
import { Button } from "../../components";
import type { I18n } from "../../i18n";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { formatDownloadGb } from "../../lib/recommender";
import { roomClose, roomPrograms, type CloseDto, type ProgramDto, type RoomDto } from "../../lib/room";
import "./make-room.css";

/** Menos que esto en la tarjeta es lo que ocupa cualquier ventana. */
const CARD_WORTH = 200e6;

const total = ({ ramBytes, cardBytes }: ProgramDto) => ramBytes + (cardBytes ?? 0);

/** Cómo se escribe una cantidad: como las descargas o, en Sistema, como la memoria de al lado. */
type Format = (bytes: number, i18n: I18n) => string;

/** Lo que ocupa, comparado con quien más. */
const Bar = ({ share }: { share: number }) => (
  <span className="law-programs__bar" aria-hidden="true">
    <span style={{ width: `${100 * share}%` }} />
  </span>
);

function Program({
  program,
  share,
  format,
  enough,
  closing,
  disabled,
  onClose,
}: {
  program: ProgramDto;
  /** De 0 a 1, comparado con quien más ocupa. */
  share: number;
  format: Format;
  /** Con lo que ocupa este ya cabría. */
  enough: boolean;
  closing: boolean;
  disabled: boolean;
  onClose: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.system.makeRoom;
  const { name, ramBytes, cardBytes, windows } = program;
  return (
    <li className="law-programs__one">
      <strong className="law-programs__name">{name}</strong>
      <Bar share={share} />
      <span className="law-programs__room">
        <strong>{format(ramBytes, i18n)}</strong>
        {(cardBytes ?? 0) >= CARD_WORTH && <span>{t.andCard(format(cardBytes!, i18n))}</span>}
        {enough && <em>{t.enough}</em>}
      </span>
      {windows === 0 ? (
        <span className="law-programs__note">{t.noWindow}</span>
      ) : (
        <Button
          size="sm"
          disabled={disabled}
          aria-label={t.closeOne(name)}
          title={t.closeHint}
          icon={<X size={14} aria-hidden="true" />}
          onClick={onClose}
        >
          {closing ? t.closing : windows === 1 ? t.close : t.closeWindows(windows)}
        </Button>
      )}
    </li>
  );
}

/** `shortage` = los bytes que faltaban para que cupiera un modelo; `null` = solo se está mirando.
 *  `onRoom` = qué hacer en cuanto quepa. `moves` = al cambiar, se vuelve a mirar. */
export function MakeRoom({
  shortage,
  onRoom,
  moves = 0,
  format = formatDownloadGb,
}: {
  shortage: number | null;
  onRoom?: () => void;
  moves?: number;
  format?: Format;
}) {
  const i18n = useI18n();
  const t = i18n.t.system.makeRoom;
  const [room, setRoom] = useState<RoomDto | null>(null);
  /** La RAM que había libre al empezar, y la de la tarjeta que ha dejado lo cerrado aquí. */
  const [start, setStart] = useState<number | null>(null);
  const [freedCard, setFreedCard] = useState(0);
  const [looking, setLooking] = useState(true);
  const [closing, setClosing] = useState<string | null>(null);
  const [done, setDone] = useState<{ name: string; result: CloseDto } | null>(null);
  const [error, setError] = useState<unknown>(null);

  const look = useCallback(async () => {
    setLooking(true);
    try {
      const now = await roomPrograms();
      setRoom(now);
      setStart((first) => first ?? now.freeRamBytes);
      setError(null);
    } catch (reason) {
      setError(reason);
    } finally {
      setLooking(false);
    }
  }, []);
  useEffect(() => {
    void look();
  }, [look, moves]);

  /** Lo que falta todavía: también cuenta lo que se cierre por fuera. */
  const missing =
    shortage === null ? null : shortage - freedCard - Math.max(0, (room?.freeRamBytes ?? 0) - (start ?? Infinity));
  const fits = missing !== null && missing <= 0;
  useEffect(() => {
    if (fits) onRoom?.();
    // Una vez, al caber: que cambie la función no es motivo para repetirlo.
  }, [fits]);

  const close = async ({ id, name, cardBytes }: ProgramDto) => {
    setClosing(id);
    setDone(null);
    setError(null);
    try {
      const result = await roomClose(id);
      setDone({ name, result });
      if (result.outcome === "closed") setFreedCard((before) => before + (cardBytes ?? 0));
      await look();
    } catch (reason) {
      await look();
      setError(reason);
    } finally {
      setClosing(null);
    }
  };

  const outcome =
    done === null
      ? null
      : done.result.outcome === "closed"
        ? t.closed(done.name, done.result.freeRamBytes === null ? null : format(done.result.freeRamBytes, i18n))
        : t[done.result.outcome](done.name);
  const busy = looking || closing !== null;
  const system = room?.systemRamBytes ?? null;
  const most = Math.max(1, system ?? 0, ...(room?.programs ?? []).map(({ ramBytes }) => ramBytes));
  return (
    <div className="law-programs">
      <div className="law-programs__head">
        <p className={fits ? "law-programs__fits" : "law-programs__intro"}>
          {fits ? t.fits : missing === null ? t.intro : t.missing(format(missing, i18n))}
        </p>
        <Button
          size="sm"
          variant="ghost"
          disabled={busy}
          icon={<RefreshCw size={14} aria-hidden="true" />}
          onClick={() => {
            setDone(null);
            void look();
          }}
        >
          {looking ? t.looking : t.again}
        </Button>
      </div>
      {outcome !== null && (
        <p className="law-programs__outcome" role="status">
          {outcome}
        </p>
      )}
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {errorText(error, i18n)}
        </p>
      )}
      {room !== null && room.programs.length === 0 && <p className="law-programs__intro">{t.none}</p>}
      {room !== null && room.programs.length > 0 && (
        <ul className="law-programs__list">
          {room.programs.map((program) => (
            <Program
              key={program.id}
              program={program}
              share={program.ramBytes / most}
              format={format}
              enough={missing !== null && !fits && program.windows > 0 && total(program) >= missing}
              closing={closing === program.id}
              disabled={busy}
              onClose={() => void close(program)}
            />
          ))}
        </ul>
      )}
      {system !== null && (
        <p className="law-programs__one law-programs__one--system">
          <span className="law-programs__name">{t.system}</span>
          <Bar share={system / most} />
          <span className="law-programs__room">
            <strong>{format(system, i18n)}</strong>
          </span>
          <span className="law-programs__note">{t.systemStays}</span>
        </p>
      )}
    </div>
  );
}

/** Junto a un fallo por falta de memoria, o a un modelo que va a ir justo (`tight`): el botón que
 *  abre la lista ahí mismo. */
export function MakeRoomOffer({
  shortage,
  tight = false,
  onRoom,
}: {
  shortage: number | null;
  tight?: boolean;
  onRoom?: () => void;
}) {
  const t = useI18n().t.system.makeRoom;
  const [open, setOpen] = useState(false);
  if (shortage === null && !tight) return null;
  return open ? (
    <MakeRoom shortage={shortage} onRoom={onRoom} />
  ) : (
    <Button size="sm" icon={<AppWindow size={14} aria-hidden="true" />} onClick={() => setOpen(true)}>
      {t.title}
    </Button>
  );
}
