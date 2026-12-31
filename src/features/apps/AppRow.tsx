/** Una aplicación de la lista (T9, fase 2b): cómo está, qué puede tocar y qué se hace con
 *  ella. */
import type { ReactNode } from "react";
import {
  FolderOpen,
  Globe,
  MoreHorizontal,
  Power,
  ScrollText,
  Settings2,
  ShieldCheck,
  ShieldOff,
  Trash2,
  TriangleAlert,
  Wrench,
} from "lucide-react";
import { Button } from "../../components";
import type { AppDto } from "../../lib/apps";
import { uiText } from "../../lib/uiText";
import { useI18n } from "../../i18n/I18nProvider";
import { Menu, type MenuAction } from "../skills/Menu";
import { formatSize } from "../workspace/attachments";
import { appName, chosenTools, originText, reach } from "./facts";

/** Cómo va una instalación, o por qué no se acabó. */
export function Installing({
  app,
  busy,
  onRetry,
  onStop,
}: {
  app: AppDto;
  busy: boolean;
  onRetry: () => void;
  onStop: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const name = appName(app.name, i18n);
  const { installing, problem } = app;
  if (app.state === "unfinished") {
    return (
      <div className="law-app-installing">
        <span className="law-skill-view__error">
          {problem === null ? t.tags.unfinished : uiText(problem, i18n)}
        </span>
        <Button size="sm" disabled={busy} aria-label={t.retryOf(name)} onClick={onRetry}>
          {t.retry}
        </Button>
      </div>
    );
  }
  const stage = installing?.stage ?? "package";
  const { received, total } = installing ?? { received: 0, total: 0 };
  const known = stage !== "installing" && total > 0;
  const amount = (bytes: number) => formatSize(bytes, i18n.language);
  const text = known
    ? t.stages[stage](amount(received), amount(total))
    : stage === "installing"
      ? t.stages.installing
      : t.stages.preparing;
  return (
    <div className="law-app-installing">
      <span className="law-app-installing__text" role="status">
        {text}
      </span>
      <Button size="sm" aria-label={t.stopOf(name)} onClick={onStop}>
        {t.stop}
      </Button>
      <progress aria-label={text} {...(known ? { value: received, max: total } : {})} />
    </div>
  );
}

function Tag({ kind, children }: { kind: "good" | "warning"; children: ReactNode }) {
  return (
    <span
      className={`law-skill-tag ${kind === "good" ? "law-app-tag--good" : "law-skill-tag--warning"}`}
    >
      {children}
    </span>
  );
}

export interface RowActions {
  readonly open: () => void;
  readonly log: () => void;
  readonly close: () => void;
  readonly install: () => void;
  readonly stopInstall: () => void;
  readonly askRemove: () => void;
  readonly keep: () => void;
  readonly remove: () => void;
}

export function AppRow({
  app,
  busy,
  removing,
  actions,
}: {
  app: AppDto;
  busy: boolean;
  /** Se está preguntando si se quita. */
  removing: boolean;
  actions: RowActions;
}) {
  const i18n = useI18n();
  const { apps: t, common } = i18n.t;
  const name = appName(app.name, i18n);
  const { state, caged, ramBytes, conversations, origin } = app;
  const waiting = state === "installing" || state === "unfinished";
  const { files, internet } = reach(app, i18n);
  const goOn = state === "unconfirmed" || state === "noTools";
  const more: MenuAction[] = [
    ...(state === "changed" ? [{ label: t.adjust, icon: Settings2, run: actions.open }] : []),
    ...(ramBytes === null
      ? []
      : [{ label: t.close, hint: t.closeHint, icon: Power, run: actions.close }]),
    ...(waiting ? [] : [{ label: t.log, icon: ScrollText, run: actions.log }]),
    { label: t.remove, icon: Trash2, run: actions.askRemove },
  ];
  return (
    <li className="law-skill-row">
      <div className="law-skill-row__head">
        <span className="law-skill-row__name">{name}</span>
        {state !== "ready" ? (
          <Tag kind="warning">
            <TriangleAlert size={12} aria-hidden="true" />
            {t.tags[state]}
          </Tag>
        ) : (
          caged && (
            <Tag kind="good">
              <ShieldCheck size={12} aria-hidden="true" />
              {t.caged}
            </Tag>
          )
        )}
        {!caged && (
          <Tag kind="warning">
            <ShieldOff size={12} aria-hidden="true" />
            {t.loose}
          </Tag>
        )}
        {ramBytes !== null && (
          <span className="law-app-live">{t.running(formatSize(ramBytes, i18n.language))}</span>
        )}
      </div>
      <p className="law-skill-row__when">
        {app.ready === null ? originText(origin, i18n) : t.ready[app.ready].what}
      </p>
      {waiting ? (
        <Installing
          app={app}
          busy={busy}
          onRetry={actions.install}
          onStop={actions.stopInstall}
        />
      ) : (
        <p className="law-skill-row__facts law-app-facts">
          <span className={caged ? undefined : "law-app-facts__all"}>
            <FolderOpen size={13} aria-hidden="true" />
            {files}
          </span>
          <span className={caged ? undefined : "law-app-facts__all"}>
            <Globe size={13} aria-hidden="true" />
            {internet}
          </span>
          {app.tools.length > 0 && (
            <span>
              <Wrench size={13} aria-hidden="true" />
              {t.toolsOf(chosenTools(app).length, app.tools.length)}
            </span>
          )}
          {conversations > 0 && <span>{t.onIn(conversations)}</span>}
        </p>
      )}
      <div className="law-skill-row__actions">
        {!waiting && (
          <Button
            size="sm"
            aria-label={
              state === "changed"
                ? t.seeChangesOf(name)
                : goOn
                  ? t.goOnOf(name)
                  : t.adjustOf(name)
            }
            onClick={actions.open}
          >
            {state === "changed" ? t.seeChanges : goOn ? t.goOn : t.adjust}
          </Button>
        )}
        <Menu label={t.more(name)} className="law-skill-row__more" actions={more}>
          <MoreHorizontal size={16} aria-hidden="true" />
        </Menu>
      </div>
      {removing && (
        <div className="law-skill-row__confirm" role="alertdialog" aria-label={t.removeOf(name)}>
          <span>{t.removeAsk(name, conversations, origin.kind === "here")}</span>
          <Button size="sm" variant="danger" disabled={busy} onClick={actions.remove}>
            {t.remove}
          </Button>
          {/* El foco, en lo que no pierde nada: un Intro de más no la quita. */}
          <Button size="sm" autoFocus onClick={actions.keep}>
            {common.cancel}
          </Button>
        </div>
      )}
    </li>
  );
}
