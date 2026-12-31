/**
 * Una aplicación por dentro (T9, fase 2b): qué puede tocar y qué puede pedirle el modelo.
 * Al añadirla va en dos pasos, con la ventana de Windows en medio; después, todo junto.
 */
import { useEffect, useState } from "react";
import { Button, Card } from "../../components";
import type { AppDto } from "../../lib/apps";
import { uiText } from "../../lib/uiText";
import { useI18n } from "../../i18n/I18nProvider";
import { AppAccess, type AccessActions } from "./AppAccess";
import { Warning, Working } from "./AddApp";
import { Installing } from "./AppRow";
import { appName, originText } from "./facts";
import { ToolPicker } from "./ToolPicker";

/** El nombre con el que se ve. Se guarda al salir del cuadro o con Intro. */
function Name({
  app,
  busy,
  onName,
}: {
  app: AppDto;
  busy: boolean;
  onName: (name: string) => void;
}) {
  const i18n = useI18n();
  const shown = appName(app.name, i18n);
  const [name, setName] = useState(shown);
  useEffect(() => setName(shown), [shown]);
  const save = () => {
    const next = name.trim();
    if (next === "") setName(shown);
    else if (next !== shown) onName(next);
  };
  return (
    <form
      className="law-skill-form"
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
    >
      <label className="law-skill-form__field">
        <span className="law-app-line__label">{i18n.t.apps.name}</span>
        <input
          className="law-skill-form__name"
          value={name}
          disabled={busy}
          autoComplete="off"
          onChange={(event) => setName(event.target.value)}
          onBlur={save}
        />
      </label>
    </form>
  );
}

export function OneApp({
  app,
  adding,
  busy,
  starting,
  actions,
  onStart,
  onStop,
  onInstall,
  onStopInstall,
  onChoose,
  onLeave,
}: {
  app: AppDto;
  adding: boolean;
  busy: boolean;
  /** Se está arrancando para ver qué sabe hacer. */
  starting: boolean;
  actions: AccessActions;
  onStart: () => void;
  onStop: () => void;
  onInstall: () => void;
  onStopInstall: () => void;
  onChoose: (tools: readonly string[], seen: string) => void;
  onLeave: () => void;
}) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const name = appName(app.name, i18n);
  const { state, folders, needsFolder, problem } = app;
  const waiting = state === "installing" || state === "unfinished";
  /** Ya se sabe qué sabe hacer, y es la que se confirmó. */
  const met = !waiting && state !== "unconfirmed";
  const lacksFolder = needsFolder && folders.length === 0;
  const access = !adding || !met;
  const title = adding ? t.addTitle(name) : t.adjustTitle(name);
  const leave = (
    <Button variant="ghost" onClick={onLeave}>
      {adding ? t.later : t.back}
    </Button>
  );
  return (
    <Card className="law-skill-view" aria-label={title}>
      <div className="law-skill-view__head">
        <h3 className="law-skill-view__title">{title}</h3>
        <span className="law-skill-view__from">
          {adding ? (met ? t.stepTools : t.stepAccess) : originText(app.origin, i18n)}
        </span>
      </div>
      {waiting && (
        <Installing app={app} busy={busy} onRetry={onInstall} onStop={onStopInstall} />
      )}
      {!waiting && problem !== null && <Warning>{uiText(problem, i18n)}</Warning>}
      {!adding && <Name app={app} busy={busy} onName={(next) => actions.change({ name: next })} />}
      {access && (
        <>
          {!adding && <h4 className="law-app-section">{t.accessLabel}</h4>}
          <AppAccess app={app} busy={busy || starting} actions={actions} />
        </>
      )}
      {met && (
        <>
          {!adding && <h4 className="law-app-section">{t.toolsLabel}</h4>}
          <ToolPicker
            key={app.toolsSeen}
            app={app}
            busy={busy || starting}
            done={adding ? t.add : state === "changed" ? t.accept : t.save}
            onChoose={onChoose}
          >
            {leave}
            {!adding && (
              <Button disabled={busy || starting} onClick={onStart}>
                {t.lookAgain}
              </Button>
            )}
          </ToolPicker>
        </>
      )}
      {starting ? (
        <div className="law-app-starting">
          <Working text={t.starting} />
          <Button size="sm" onClick={onStop}>
            {t.stop}
          </Button>
        </div>
      ) : (
        !waiting &&
        !met && (
          <p className="law-skill-view__note" role="note">
            {lacksFolder
              ? uiText({ code: "app.error.needsFolder", params: {} }, i18n)
              : app.tools.length > 0
                ? t.changed
                : t.notYet}
          </p>
        )
      )}
      {!met && (
        <div className="law-skill-view__foot">
          {leave}
          <Button
            variant="primary"
            disabled={busy || starting || waiting || lacksFolder}
            onClick={onStart}
          >
            {t.start}
          </Button>
        </div>
      )}
    </Card>
  );
}
