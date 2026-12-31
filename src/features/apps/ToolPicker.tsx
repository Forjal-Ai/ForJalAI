/**
 * Qué puede pedirle el modelo a una aplicación (T9, fase 2b): sus herramientas, lo que
 * dice cada una de sí misma y lo que ocupa. Si alguna ha cambiado desde que se miró, sale
 * la primera y con lo que cambia.
 */
import { useEffect, useId, useMemo, useState, type ReactNode } from "react";
import { TriangleAlert } from "lucide-react";
import { Button } from "../../components";
import {
  appSizes,
  MUCH_ROOM,
  toolsSize,
  type AppDto,
  type AppToolDto,
  type ToolSizesDto,
} from "../../lib/apps";
import { showHidden } from "../../lib/skills";
import { usePreferences } from "../../lib/preferences";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { Diff } from "../coding/Changes";
import { sizeText } from "./facts";
import { useRoom } from "./useRoom";

/** Desde aquí la descripción se enseña cortada: hay quien pone su manual. */
const LONG_ABOUT = 220;

/** Un texto que ha escrito otro, con lo que no se ve marcado. */
export function Said({ text }: { text: string }) {
  const t = useI18n().t.skills;
  const pieces = useMemo(() => showHidden(text), [text]);
  return (
    <>
      {pieces.map((piece, index) =>
        piece.hidden ? (
          <mark key={index} className="law-skill-text__hidden" title={t.hiddenChar(piece.text)}>
            {piece.text}
          </mark>
        ) : (
          piece.text
        ),
      )}
    </>
  );
}

function ToolRow({
  tool,
  checked,
  size,
  onToggle,
}: {
  tool: AppToolDto;
  checked: boolean;
  /** Lo que ocupa, ya escrito; `null` en Sencillo. */
  size: string | null;
  onToggle: () => void;
}) {
  const t = useI18n().t.apps;
  const id = useId();
  const [whole, setWhole] = useState(false);
  const [inside, setInside] = useState(false);
  const { name, about, changed, inputs } = tool;
  const long = about.length > LONG_ABOUT;
  const gone = changed?.gone === true;
  return (
    <li className="law-app-tool">
      <label className="law-app-tool__pick">
        <input
          type="checkbox"
          checked={checked && !gone}
          disabled={gone}
          aria-labelledby={`${id}-name`}
          aria-describedby={`${id}-facts ${id}-about`}
          onChange={onToggle}
        />
        <span id={`${id}-name`} className="law-app-tool__name">
          <Said text={name} />
        </span>
        <span id={`${id}-facts`} className="law-app-tool__facts">
          <span>{tool.saysReadOnly && t.saysReadOnly}</span>
          <span>{!gone && size}</span>
        </span>
      </label>
      {changed !== null && (
        <p className="law-app-tool__changed">
          <TriangleAlert size={14} aria-hidden="true" />
          {gone ? t.toolGone : t.toolChanged}
        </p>
      )}
      {about !== "" && !gone && (
        <p id={`${id}-about`} className="law-app-tool__about">
          <Said text={whole || !long ? about : `${about.slice(0, LONG_ABOUT).trimEnd()}…`} />
          {long && (
            <>
              {" "}
              <button type="button" className="law-app-more" onClick={() => setWhole(!whole)}>
                {whole ? t.readLess : t.readMore}
              </button>
            </>
          )}
        </p>
      )}
      {inputs !== "" && !gone && (
        <div className="law-app-tool__about">
          <button
            type="button"
            className="law-app-more"
            aria-expanded={inside}
            onClick={() => setInside(!inside)}
          >
            {inside ? t.inputsHide : t.inputs}
          </button>
          {inside && (
            <pre className="law-skill-text" tabIndex={0} role="group" aria-label={t.inputs}>
              <Said text={inputs} />
            </pre>
          )}
        </div>
      )}
      {changed !== null && changed.hunks.length > 0 && (
        <Diff change={{ path: name, hunks: changed.hunks, creates: false }} />
      )}
    </li>
  );
}

/** Lo que viene marcado: lo que ya se eligió o, la primera vez, lo recomendado. */
const startingPick = ({ tools }: AppDto): readonly string[] => {
  const chosen = tools.filter((tool) => tool.chosen);
  return (chosen.length > 0 ? chosen : tools.filter((tool) => tool.suggested)).map(
    ({ name }) => name,
  );
};

export function ToolPicker({
  app,
  busy,
  onChoose,
  done,
  children,
}: {
  app: AppDto;
  busy: boolean;
  /** Las elegidas, con la huella de lo que se tenía delante. */
  onChoose: (tools: readonly string[], seen: string) => void;
  /** Cómo se llama guardarlo. */
  done: string;
  /** Los otros botones, delante de ese. */
  children: ReactNode;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const advanced = usePreferences().userMode === "advanced";
  const room = useRoom();
  const { id, tools, toolsSeen } = app;
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set(startingPick(app)));
  const [sizes, setSizes] = useState<ToolSizesDto | null>(null);
  // Contado por el motor, si hay uno que sepa. Si no, vale lo estimado.
  useEffect(() => {
    let mine = true;
    setSizes(null);
    if (room !== null) appSizes(id).then((value) => mine && setSizes(value), () => undefined);
    return () => {
      mine = false;
    };
  }, [id, toolsSeen, room]);
  const count = (value: number) => numberFormat(i18n.language).format(value);
  // Primero lo que hay que mirar.
  const sorted = useMemo(
    () => [...tools].sort((a, b) => Number(b.changed !== null) - Number(a.changed !== null)),
    [tools],
  );
  const there = tools.filter(({ changed }) => changed?.gone !== true);
  const chosen = there.filter(({ name }) => picked.has(name));
  const used = toolsSize(chosen, sizes);
  const much = room !== null && used > room.tokens * MUCH_ROOM;
  const facts = [
    t.picked(chosen.length, there.length),
    ...(chosen.length === 0
      ? []
      : [sizeText({ used, sizes, room, advanced }, i18n)].filter((one) => one !== null)),
  ];
  if (tools.length === 0) {
    return (
      <div className="law-skill-view__foot">
        <span className="law-skill-view__note">{t.noTools}</span>
        {children}
      </div>
    );
  }
  return (
    <>
      <div className="law-app-tools__head">
        <p className="law-skill-view__note">{t.toolsNote}</p>
        <span className="law-app-tools__all">
          <Button
            size="sm"
            variant="ghost"
            onClick={() => setPicked(new Set(there.map(({ name }) => name)))}
          >
            {t.all}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setPicked(new Set())}>
            {t.none}
          </Button>
        </span>
      </div>
      <ul className="law-app-tools" aria-label={t.toolsLabel}>
        {sorted.map((tool) => {
          const counted = sizes?.tokens[tool.name];
          return (
            <ToolRow
              key={tool.name}
              tool={tool}
              checked={picked.has(tool.name)}
              size={
                !advanced
                  ? null
                  : counted === undefined
                    ? t.about(count(tool.tokens))
                    : t.tokens(count(counted))
              }
              onToggle={() =>
                setPicked((current) => {
                  const next = new Set(current);
                  if (!next.delete(tool.name)) next.add(tool.name);
                  return next;
                })
              }
            />
          );
        })}
      </ul>
      {much && (
        <p className="law-app-warning" role="note">
          <TriangleAlert size={14} aria-hidden="true" />
          <span>{t.tooMuch(room.model)}</span>
        </p>
      )}
      <div className="law-skill-view__foot">
        <span className="law-skill-view__note">
          {chosen.length === 0 ? t.pickOne : `${facts.join(": ")}.`}
        </span>
        {children}
        <Button
          variant="primary"
          disabled={busy || chosen.length === 0}
          onClick={() =>
            onChoose(
              chosen.map(({ name }) => name),
              toolsSeen,
            )
          }
        >
          {done}
        </Button>
      </div>
    </>
  );
}
