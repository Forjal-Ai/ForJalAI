/**
 * «Proponer reparto» en el editor de llama.cpp (T7, fase 3b; rehecho en T10, fase 2): primero
 * la respuesta en una línea; después, lo de ahora y lo propuesto, uno al lado del otro; y al
 * final qué se puede hacer. Todas las cifras, de dónde salen y lo que no se sabe, plegado.
 *
 * Aceptar solo rellena el formulario: guardar sigue siendo cosa del usuario.
 * Compararlos es la prueba de velocidad de Rendimiento, que tampoco guarda
 * nada por su cuenta.
 *
 * El cálculo es de la app, no de la página (`keptState`): sigue aunque se vaya
 * a otra sección, y al volver está su resultado.
 */
import { useEffect, useId, useRef, useState } from "react";
import {
  Check,
  ChevronRight,
  CircleAlert,
  CircleCheck,
  Gpu,
  Loader2,
  MemoryStick,
  Timer,
  TrendingUp,
  Wand2,
  type LucideIcon,
} from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { dateFormat, formatInteger } from "../../i18n/format";
import { errorText } from "../../lib/contractError";
import { useKeptState } from "../../lib/keptState";
import {
  splitPropose,
  type PlaceDto,
  type SplitDto,
  type SplitProposalDto,
} from "../../lib/splitProposal";
import { formatGiB } from "../../lib/systemFacts";
import { sameTuning, type Tuning } from "../../lib/tuning";
import { useSpeedTest } from "../performance/SpeedTestProvider";
import { useMounted } from "./guided/useMounted";

/** Un cálculo y para qué se pidió: con otros ajustes ya no vale. */
interface Job {
  /** Solo cuenta el último pedido. */
  seq: number;
  exePath: string;
  modelPath: string;
  tuning: Tuning;
  /** `null` = calculando. */
  result: { proposal: SplitProposalDto; atMs: number } | { error: unknown } | null;
  /** Ya se ha mandado comparar. */
  compared: boolean;
}

export function SplitProposal({
  exePath,
  modelPath,
  tuning,
  savedId,
  onAccept,
  onOpenSpeedTests,
  bringUp = false,
  onBroughtUp,
}: {
  exePath: string;
  modelPath: string;
  /** Los ajustes que hay en el formulario. */
  tuning: Tuning;
  /** El perfil, si está guardado tal como se ve. `null` = hay algo sin guardar. */
  savedId: string | null;
  onAccept: (tuning: Tuning) => void;
  /** Ir a «Pruebas de velocidad», donde se sigue la comparación. */
  onOpenSpeedTests?: () => void;
  /** Se ha llegado aquí por el botón de la lista: poner esta parte a la vista. */
  bringUp?: boolean;
  onBroughtUp?: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.profiles.split;
  const mounted = useMounted();
  const { start, running } = useSpeedTest();
  const [job, setJob] = useKeptState<Job | null>("engines.split", null);
  const [accepted, setAccepted] = useKeptState<Tuning | null>("engines.split.accepted", null);
  const [comparing, setComparing] = useState(false);
  const [compareError, setCompareError] = useState<unknown>(null);

  const mine = job !== null && job.exePath === exePath && job.modelPath === modelPath;
  const upToDate = mine && sameTuning(job.tuning, tuning);
  const proposing = job !== null && job.result === null;
  const busy = proposing || comparing;
  const done = upToDate && job.result !== null && "proposal" in job.result ? job.result : null;
  const current = done?.proposal ?? null;
  const proposed = current?.proposed ?? null;
  const error = compareError ?? (upToDate && job.result !== null && "error" in job.result ? job.result.error : null);

  const panel = useRef<HTMLElement>(null);
  const broughtUp = useRef(onBroughtUp);
  broughtUp.current = onBroughtUp;
  // Al volver de otra sección con un cálculo hecho o en marcha, se vuelve a él.
  const [returning, setReturning] = useState(mine && (proposing || upToDate));
  useEffect(() => {
    if (!bringUp && !returning) return;
    setReturning(false);
    // Después de que la lista ceda el foco al editor.
    const timer = window.setTimeout(() => {
      panel.current?.scrollIntoView?.({ block: "start" });
      panel.current?.focus({ preventScroll: true });
      broughtUp.current?.();
    });
    if (bringUp) return () => window.clearTimeout(timer);
  }, [bringUp, returning]);

  const ask = async () => {
    const seq = (job?.seq ?? 0) + 1;
    setAccepted(null);
    setCompareError(null);
    setJob({ seq, exePath, modelPath, tuning, result: null, compared: false });
    let result: Job["result"];
    try {
      result = { proposal: await splitPropose(exePath, modelPath, tuning), atMs: Date.now() };
    } catch (reason) {
      result = { error: reason };
    }
    setJob((last) => (last?.seq === seq ? { ...last, result } : last));
  };
  const compare = async (id: string, other: Tuning) => {
    setComparing(true);
    setCompareError(null);
    try {
      await start({ profileId: id, compareWith: other, reuse: false });
      setJob((last) => last && { ...last, compared: true });
    } catch (reason) {
      if (mounted.current) setCompareError(reason);
    } finally {
      if (mounted.current) setComparing(false);
    }
  };

  return (
    <section ref={panel} tabIndex={-1} className="law-split" aria-label={t.title}>
      <header className="law-split__head">
        <div>
          <h3 className="law-tuning__title">{t.title}</h3>
          <p className="law-split__intro">{t.intro}</p>
        </div>
        <Button
          variant={current === null ? "primary" : "secondary"}
          size="sm"
          disabled={busy || running !== null}
          icon={
            proposing ? (
              <Loader2 size={14} aria-hidden="true" className="law-split__spin" />
            ) : (
              <Wand2 size={14} aria-hidden="true" />
            )
          }
          onClick={() => void ask()}
        >
          {proposing ? t.asking : current === null ? t.ask : t.askAgain}
        </Button>
        <small className="law-profiles__hint" role="status">
          {proposing
            ? t.askingHint
            : done !== null
              ? t.askedAt(dateFormat(i18n.language, { timeStyle: "medium" }).format(done.atMs))
              : mine && !upToDate && accepted === null
                ? t.outdated
                : t.askHint}
        </small>
      </header>
      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {errorText(error, i18n)}
        </p>
      )}
      {accepted !== null && sameTuning(accepted, tuning) && savedId === null && (
        <p className="law-split__done" role="status">
          <CircleCheck size={18} aria-hidden="true" />
          {t.accepted}
        </p>
      )}
      {current !== null && (
        <div className="law-split__answer">
          <Verdict proposal={current} tuning={tuning} />
          <div className="law-split__sides">
            <Side label={t.now} split={current.now} />
            {proposed !== null && (
              <Side label={t.proposed} split={proposed.split} from={current.now} chosen />
            )}
          </div>
          <Legend withCopies={tuning.moeCacheMib !== undefined} />
          <DiskNote proposal={current} />
          {proposed !== null && (
            <div className="law-split__menu" role="group" aria-label={t.next}>
              <p className="law-split__next">{t.next}</p>
              <Option
                icon={Timer}
                title={t.compare}
                hint={
                  job?.compared === true
                    ? running !== null
                      ? t.comparing
                      : t.comparedDone
                    : savedId === null
                      ? t.saveFirst
                      : t.compareHint
                }
                disabled={busy || savedId === null || running !== null}
                onClick={() => void compare(savedId!, proposed.tuning)}
              />
              {job?.compared === true && onOpenSpeedTests !== undefined && (
                <Button size="sm" onClick={onOpenSpeedTests}>
                  {t.seeComparison}
                </Button>
              )}
              <Option
                icon={Check}
                title={t.accept}
                hint={acceptHint(proposed, tuning, i18n)}
                disabled={busy || running !== null}
                onClick={() => {
                  setAccepted(proposed.tuning);
                  onAccept(proposed.tuning);
                }}
              />
            </div>
          )}
          <details className="law-split__why">
            <summary>{t.details}</summary>
            <Figures proposal={current} withCopies={tuning.moeCacheMib !== undefined} />
            <p className="law-profiles__field-label">{t.why}</p>
            <ul>
              <li>
                {t.whyFree(formatGiB(current.freeCardBytes, i18n), formatGiB(current.freeRamBytes, i18n))}
              </li>
              <li>{t.whyEngine}</li>
              <li>{t.whyAutomatic}</li>
              <li>{t.diskStart(formatGiB(current.readAtStartBytes, i18n))}</li>
            </ul>
            <p className="law-profiles__field-label">{t.unknown}</p>
            <ul>
              <li>{t.unknownSpeed}</li>
              <li>{t.unknownOthers}</li>
              <li>{t.unknownRam}</li>
            </ul>
          </details>
        </div>
      )}
    </section>
  );
}

/** Qué hace la propuesta, y qué quita de lo puesto a mano. */
function acceptHint(
  proposed: NonNullable<SplitProposalDto["proposed"]>,
  tuning: Tuning,
  i18n: ReturnType<typeof useI18n>,
): string {
  const t = i18n.t.profiles.split;
  const removed = Object.keys(tuning)
    .filter((id) => !(id in proposed.tuning))
    .map((id) => `«${i18n.t.tuning.knobs[id]?.label ?? id}»`);
  return [
    t.automatic(formatInteger(proposed.reserveMib, i18n.language)),
    ...(removed.length > 0 ? [t.removes(removed.join(", "))] : []),
    t.acceptHint,
  ].join(" ");
}

/** La respuesta, en una línea: se puede pasar más, ya está bien, o no cabe. */
function Verdict({ proposal, tuning }: { proposal: SplitProposalDto; tuning: Tuning }) {
  const i18n = useI18n();
  const t = i18n.t.profiles.split;
  const { now, proposed } = proposal;
  const missing = now.card.missingBytes;
  const moved = proposed === null ? 0 : now.ram.weightsBytes - proposed.split.ram.weightsBytes;
  const [tone, Icon, title, text]: [string, LucideIcon, string, string] =
    missing > 0
      ? ["warning", CircleAlert, t.overflow(formatGiB(missing, i18n)), proposed?.split.card.missingBytes === 0 ? t.fitsWithProposal : t.nothingFits]
      : proposed === null
        ? ["ok", CircleCheck, t.nothing, tuning.vramReserveMib === undefined ? t.nothingWhy : t.nothingKept]
        : ["better", TrendingUp, moved > 0 ? t.moves(formatGiB(moved, i18n)) : t.otherWay, t.movesHint];
  return (
    <div className={`law-split__verdict law-split__verdict--${tone}`} role="status">
      <Icon size={22} aria-hidden="true" />
      <div>
        <p className="law-split__headline">{title}</p>
        <p>{text}</p>
      </div>
    </div>
  );
}

const PARTS = ["weights", "conversation", "working"] as const;

/** Un reparto entero: cuánto del modelo va en la tarjeta, y cómo quedan las dos memorias. */
function Side({
  label,
  split,
  from,
  chosen = false,
}: {
  label: string;
  split: SplitDto;
  /** El de ahora, para decir cuánto cambia. */
  from?: SplitDto;
  chosen?: boolean;
}) {
  const i18n = useI18n();
  const t = i18n.t.profiles.split;
  const share = ({ card, ram }: SplitDto) =>
    Math.round((100 * card.weightsBytes) / Math.max(1, card.weightsBytes + ram.weightsBytes));
  const change = from === undefined ? 0 : share(split) - share(from);
  return (
    <div
      className={`law-split__side${chosen ? " law-split__side--proposed" : ""}`}
      role="group"
      aria-label={label}
    >
      <p className="law-split__side-name">{label}</p>
      <p className="law-split__share">
        <strong>{t.percent(formatInteger(share(split), i18n.language))}</strong> {t.shareOnCard}
        {change !== 0 && (
          <span className="law-split__change">
            {t.points(`${change > 0 ? "+" : "−"}${formatInteger(Math.abs(change), i18n.language)}`)}
          </span>
        )}
      </p>
      <Memory icon={Gpu} label={t.place.card} place={split.card} />
      <Memory icon={MemoryStick} label={t.place.ram} place={split.ram} />
    </div>
  );
}

/** Una de las dos memorias: lo que ocupa cada cosa de lo que hay libre, y lo que queda. */
function Memory({ icon: Icon, label, place }: { icon: LucideIcon; label: string; place: PlaceDto }) {
  const i18n = useI18n();
  const t = i18n.t.profiles.split;
  const bytes = { weights: place.weightsBytes, conversation: place.conversationBytes, working: place.workingBytes };
  const all = Math.max(1, bytes.weights + bytes.conversation + bytes.working + place.leftBytes);
  const shown = PARTS.filter((part) => bytes[part] > 0);
  const left =
    place.missingBytes > 0
      ? t.missing(formatGiB(place.missingBytes, i18n))
      : t.leftFree(formatGiB(place.leftBytes, i18n));
  const share = (amount: number) => ({ flexGrow: (100 * amount) / all });
  const spoken = shown.map((part) => `${t[part]}: ${formatGiB(bytes[part], i18n)}`);
  return (
    <div className="law-split__memory">
      <p>
        <span>
          <Icon size={14} aria-hidden="true" />
          {label}
        </span>
        <span className={place.missingBytes > 0 ? "law-split__missing" : undefined}>{left}</span>
      </p>
      <div className="law-split__bar" role="img" aria-label={`${label}: ${[...spoken, left].join(", ")}`}>
        {shown.map((part) => (
          <span key={part} data-split={part} style={share(bytes[part])} />
        ))}
        {place.missingBytes > 0 ? (
          <span data-split="missing" style={share(place.missingBytes)} />
        ) : (
          place.leftBytes > 0 && <span data-split="left" style={share(place.leftBytes)} />
        )}
      </div>
    </div>
  );
}

function Legend({ withCopies }: { withCopies: boolean }) {
  const t = useI18n().t.profiles.split;
  const names = { weights: t.weights, conversation: withCopies ? t.conversationAndCopies : t.conversation, working: t.working, left: t.left };
  return (
    <ul className="law-split__legend" aria-hidden="true">
      {([...PARTS, "left"] as const).map((part) => (
        <li key={part}>
          <span data-split={part} />
          {names[part]}
        </li>
      ))}
    </ul>
  );
}

/** Algo que se puede hacer: todo el recuadro es el botón. */
function Option({
  icon: Icon,
  title,
  hint,
  disabled,
  onClick,
}: {
  icon: LucideIcon;
  title: string;
  hint: string;
  disabled: boolean;
  onClick: () => void;
}) {
  const id = useId();
  return (
    <button
      type="button"
      className="law-split__option"
      aria-label={title}
      aria-describedby={id}
      disabled={disabled}
      onClick={onClick}
    >
      <Icon size={18} aria-hidden="true" />
      <span>
        <strong>{title}</strong>
        <small id={id}>{hint}</small>
      </span>
      <ChevronRight size={16} aria-hidden="true" />
    </button>
  );
}

function Figures({ proposal, withCopies }: { proposal: SplitProposalDto; withCopies: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.profiles.split;
  const splits = [proposal.now, ...(proposal.proposed === null ? [] : [proposal.proposed.split])];
  const left = (place: PlaceDto) =>
    place.missingBytes > 0 ? t.missing(formatGiB(place.missingBytes, i18n)) : formatGiB(place.leftBytes, i18n);
  const amount = (key: "weightsBytes" | "conversationBytes" | "workingBytes") => (place: PlaceDto) =>
    formatGiB(place[key], i18n);
  const rows: [string, (place: PlaceDto) => string][] = [
    [t.weights, amount("weightsBytes")],
    [withCopies ? t.conversationAndCopies : t.conversation, amount("conversationBytes")],
    [t.working, amount("workingBytes")],
    [t.left, left],
  ];
  return (
    <table className="law-split__table">
      <thead>
        <tr>
          <td />
          <th scope="col">{t.now}</th>
          {splits.length > 1 && <th scope="col">{t.proposed}</th>}
        </tr>
      </thead>
      {(["card", "ram"] as const).map((place) => (
        <tbody key={place}>
          <tr>
            <th scope="rowgroup" colSpan={splits.length + 1}>
              {t.place[place]}
            </th>
          </tr>
          {rows.map(([label, show]) => (
            <tr key={label}>
              <th scope="row">{label}</th>
              {splits.map((split, index) => (
                <td key={index}>{show(split[place])}</td>
              ))}
            </tr>
          ))}
        </tbody>
      ))}
      <tbody>
        <tr>
          <th scope="row">{t.context}</th>
          {splits.map(({ contextTokens }, index) => (
            <td key={index}>
              {contextTokens === null ? t.contextUnknown : `${formatInteger(contextTokens, i18n.language)} tokens`}
            </td>
          ))}
        </tr>
      </tbody>
    </table>
  );
}

/** Solo si lo que va a la RAM no cabe: entonces se lee del disco sin parar. */
function DiskNote({ proposal }: { proposal: SplitProposalDto }) {
  const i18n = useI18n();
  const t = i18n.t.profiles.split;
  const { missingBytes } = (proposal.proposed?.split ?? proposal.now).ram;
  if (missingBytes === 0) return null;
  return (
    <p className="law-tuning__notice">
      <CircleAlert size={16} aria-hidden="true" />
      {t.diskMissing(formatGiB(missingBytes, i18n))}
    </p>
  );
}
