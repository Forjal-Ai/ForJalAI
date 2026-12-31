/**
 * La pestaña «Aplicaciones» (T9, fase 2b): las que hay, añadirlas, ajustarlas y el
 * interruptor que las apaga todas. Dónde se encienden es cosa del cuadro de escribir
 * (`AppsMenu`). Mientras nada se instala ni está en marcha, no se vuelve a mirar nada.
 */
import { useCallback, useEffect, useState, type ReactNode } from "react";
import {
  BookOpen,
  ChevronDown,
  CircleAlert,
  ClipboardPaste,
  FileText,
  Globe,
  Pencil,
  Plus,
} from "lucide-react";
import { Button, Card, EmptyState, PageHeader, Toggle } from "../../components";
import {
  appAdd,
  appChange,
  appChoose,
  appFolderAdd,
  appFolderSet,
  appInstall,
  appInstallCancel,
  appKey,
  appLog,
  appOpen,
  appRead,
  appRemove,
  appsSwitchAll,
  appStop,
  appWrite,
  type AddAppInput,
  type AppDto,
  type AppsDto,
  type FoundAppDto,
  type ReadyApp,
} from "../../lib/apps";
import { getAppStore, useApps, useAppsWatch } from "../../lib/appStore";
import { errorText } from "../../lib/contractError";
import { isTauriRuntime } from "../../lib/engine";
import { useKeptState } from "../../lib/keptState";
import { useI18n } from "../../i18n/I18nProvider";
import { Menu, type MenuAction } from "../skills/Menu";
import {
  Adopt,
  ByHand,
  EMPTY_HAND,
  FoundList,
  handWritten,
  Offer,
  Paste,
  Working,
  type HandForm,
} from "./AddApp";
import type { AccessActions } from "./AppAccess";
import { AppRow } from "./AppRow";
import { appName } from "./facts";
import { OneApp } from "./OneApp";
import { APPS_LIST, useAppsScreen, type AppsScreen } from "./useAppsScreen";
import "../skills/skills.css";
import "./apps.css";

const READY_ICONS = { documents: FileText, internet: Globe, context7: BookOpen };

function Log({ app, onBack }: { app: AppDto; onBack: () => void }) {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const [lines, setLines] = useState<readonly string[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const { id } = app;
  const look = useCallback(() => {
    appLog(id).then(setLines, setError);
  }, [id]);
  useEffect(look, [look]);
  const title = t.logTitle(appName(app.name, i18n));
  return (
    <Card className="law-skill-view" aria-label={title}>
      <h3 className="law-skill-view__title">{title}</h3>
      {error !== null ? (
        <p className="law-skill-view__error" role="alert">
          {errorText(error, i18n)}
        </p>
      ) : lines !== null && lines.length === 0 ? (
        <p className="law-skill-view__note">{t.logEmpty}</p>
      ) : (
        <pre className="law-skill-text" tabIndex={0} role="group" aria-label={title}>
          {(lines ?? []).join("\n")}
        </pre>
      )}
      <div className="law-skill-view__foot">
        <Button variant="ghost" onClick={onBack}>
          {t.back}
        </Button>
      </div>
    </Card>
  );
}

export function AppsTab() {
  const i18n = useI18n();
  const t = i18n.t.apps;
  const store = getAppStore();
  const { value, error: loadError } = useApps();
  const [screen, setScreen] = useAppsScreen();
  /** Lo que se ha pegado y lo que se está escribiendo. */
  const [pasted, setPasted] = useKeptState("apps.pasted", "");
  const [form, setForm] = useKeptState<HandForm>("apps.form", EMPTY_HAND);
  const [busy, setBusy] = useState(false);
  /** La que se está arrancando para ver qué sabe hacer. */
  const [starting, setStarting] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [said, setSaid] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const desktop = isTauriRuntime();

  useEffect(() => {
    if (desktop) void store.load();
  }, [desktop, store]);
  useAppsWatch(desktop);

  const go = (next: AppsScreen): void => {
    setError(null);
    setSaid(null);
    setRemoving(null);
    setScreen(next);
  };
  const toList = (message?: string): void => {
    go(APPS_LIST);
    setPasted("");
    setForm(EMPTY_HAND);
    if (message !== undefined) setSaid(message);
  };
  /** Una cosa cada vez; si falla, se dice por qué. */
  const run = async (work: () => Promise<void>): Promise<void> => {
    if (busy) return;
    setBusy(true);
    setError(null);
    setSaid(null);
    try {
      await work();
    } catch (reason) {
      setError(reason);
      // Ha podido quedar a medias: que se vea cómo está.
      void store.load();
    } finally {
      setBusy(false);
    }
  };
  /** Algo que devuelve la lista como ha quedado. */
  const put = (work: () => Promise<AppsDto | null>): void =>
    void run(async () => {
      const next = await work();
      if (next !== null) store.put(next);
    });

  const showFound = (found: readonly FoundAppDto[]): void =>
    go(
      found.length === 1 && found[0]!.problem === null
        ? { kind: "adopt", found, at: 0 }
        : { kind: "found", found },
    );
  const add = (input: AddAppInput): void =>
    void run(async () => {
      const { id, apps } = await appAdd(input);
      store.put(apps);
      go({ kind: "app", id, adding: true });
      setPasted("");
      setForm(EMPTY_HAND);
    });
  const start = (id: string): void =>
    void run(async () => {
      setStarting(id);
      try {
        const next = await appOpen(id, i18n.language);
        if (next === null) setSaid(t.refused);
        else store.put(next);
      } finally {
        setStarting(null);
      }
    });
  const choose = (app: AppDto, adding: boolean, tools: readonly string[], seen: string): void =>
    void run(async () => {
      store.put(await appChoose(app.id, tools, seen));
      const name = appName(app.name, i18n);
      toList(adding ? t.added(name) : t.saved(name));
    });
  const remove = (app: AppDto): void =>
    void run(async () => {
      store.put(await appRemove(app.id));
      toList(t.removed(appName(app.name, i18n)));
    });
  const accessOf = (id: string): AccessActions => ({
    // El nombre se guarda al salir del cuadro, quizá pulsando otro botón: si los apagara,
    // ese clic se perdería.
    change: (change) =>
      change.name === undefined
        ? put(() => appChange(id, change))
        : void appChange(id, change).then((next) => store.put(next), setError),
    addFolder: () => put(() => appFolderAdd(id, "read", i18n)),
    setFolder: (path, access) => put(() => appFolderSet(id, path, access)),
    setKey: (name, key) => put(() => appKey(id, name, key)),
  });

  const shown = "id" in screen ? value?.apps.find(({ id }) => id === screen.id) : undefined;
  /** La que se miraba ya no está: la lista. */
  const lost = "id" in screen && value !== null && shown === undefined;
  const offered = (which: ReadyApp): MenuAction => ({
    label: t.ready[which].name,
    hint: t.ready[which].what,
    icon: READY_ICONS[which],
    run: () => go({ kind: "offer", which }),
  });
  const adding: MenuAction[] = [
    ...(value?.ready ?? []).map(({ which }) => offered(which)),
    {
      label: t.paste,
      hint: t.pasteHint,
      icon: ClipboardPaste,
      run: () => go({ kind: "paste" }),
    },
    { label: t.write, hint: t.writeHint, icon: Pencil, run: () => go({ kind: "write" }) },
  ];

  const list = (): ReactNode => {
    if (value === null) {
      return loadError === null ? (
        <Working text={t.loading} />
      ) : (
        <Card>
          <div role="alert">
            <EmptyState
              icon={<CircleAlert size={32} />}
              title={t.loadFailed}
              description={errorText(loadError, i18n)}
              action={
                <Button onClick={() => void store.load()}>{i18n.t.common.retry}</Button>
              }
            />
          </div>
        </Card>
      );
    }
    if (value.apps.length === 0) {
      return (
        <Card title={t.emptyTitle} description={t.emptyText}>
          <h4 className="law-app-section">{t.emptyList}</h4>
          <ul className="law-skill-list" aria-label={t.emptyList}>
            {value.ready.map(({ which }) => {
              const Icon = READY_ICONS[which];
              const { name, what } = t.ready[which];
              return (
                <li key={which} className="law-skill-row">
                  <div className="law-skill-row__head">
                    <Icon size={16} aria-hidden="true" />
                    <span className="law-skill-row__name">{name}</span>
                  </div>
                  <p className="law-skill-row__when">{what}</p>
                  <div className="law-skill-row__actions">
                    <Button
                      size="sm"
                      aria-label={t.addOf(name)}
                      onClick={() => go({ kind: "offer", which })}
                    >
                      {t.add}
                    </Button>
                  </div>
                </li>
              );
            })}
          </ul>
        </Card>
      );
    }
    return (
      <>
        <div className="law-app-master">
          <Toggle
            checked={value.on}
            disabled={busy}
            label={t.switchAll}
            description={value.on ? t.switchAllHint : t.allOff}
            onChange={(on) => put(() => appsSwitchAll(on))}
          />
        </div>
        <ul
          className={`law-skill-list law-skill-list--own${value.on ? "" : " law-app-list--off"}`}
          aria-label={t.tab}
        >
          {value.apps.map((app) => (
            <AppRow
              key={app.id}
              app={app}
              busy={busy}
              removing={removing === app.id}
              actions={{
                open: () =>
                  go({
                    kind: "app",
                    id: app.id,
                    // La que se quedó a medias de añadir sigue donde estaba.
                    adding:
                      app.state === "noTools" ||
                      (app.state === "unconfirmed" && app.tools.length === 0),
                  }),
                log: () => go({ kind: "log", id: app.id }),
                close: () => put(() => appStop(app.id)),
                install: () => put(() => appInstall(app.id)),
                stopInstall: () => void appInstallCancel(app.id).catch(setError),
                askRemove: () => setRemoving(app.id),
                keep: () => setRemoving(null),
                remove: () => remove(app),
              }}
            />
          ))}
        </ul>
      </>
    );
  };

  const body = (): ReactNode => {
    if (!desktop) return <p className="law-skill-view__note">{i18n.t.skills.desktopOnly}</p>;
    if (screen.kind === "offer") {
      const ready = value?.ready.find(({ which }) => which === screen.which);
      if (ready === undefined) return list();
      return (
        <Offer
          ready={ready}
          busy={busy}
          onAdd={() => add({ kind: "ready", which: ready.which })}
          onCancel={() => toList()}
        />
      );
    }
    if (screen.kind === "paste") {
      return (
        <Paste
          text={pasted}
          busy={busy}
          onText={setPasted}
          onRead={() => void run(async () => showFound(await appRead(pasted)))}
          onCancel={() => toList()}
        />
      );
    }
    if (screen.kind === "write") {
      return (
        <ByHand
          form={form}
          busy={busy}
          onForm={setForm}
          onNext={() => void run(async () => showFound(await appWrite(handWritten(form))))}
          onCancel={() => toList()}
        />
      );
    }
    /** Vuelve a lo que se había escrito. */
    const before: AppsScreen = pasted !== "" ? { kind: "paste" } : { kind: "write" };
    if (screen.kind === "found") {
      return (
        <FoundList
          found={screen.found}
          onLook={(at) => go({ kind: "adopt", found: screen.found, at })}
          onBack={() => go(before)}
        />
      );
    }
    if (screen.kind === "adopt") {
      return (
        <Adopt
          found={screen.found[screen.at]!}
          busy={busy}
          onAdd={add}
          onBack={() =>
            go(screen.found.length === 1 ? before : { kind: "found", found: screen.found })
          }
        />
      );
    }
    if (screen.kind === "log" && shown !== undefined) {
      return <Log app={shown} onBack={() => go(APPS_LIST)} />;
    }
    if (screen.kind === "app" && shown !== undefined) {
      const { id } = shown;
      return (
        <OneApp
          app={shown}
          adding={screen.adding}
          busy={busy}
          starting={starting === id}
          actions={accessOf(id)}
          onStart={() => start(id)}
          onStop={() => void appStop(id).catch(setError)}
          onInstall={() => put(() => appInstall(id))}
          onStopInstall={() => void appInstallCancel(id).catch(setError)}
          onChoose={(tools, seen) => choose(shown, screen.adding, tools, seen)}
          onLeave={() => toList()}
        />
      );
    }
    return list();
  };

  const onList = screen.kind === "list" || lost;
  const some = value !== null && value.apps.length > 0;
  return (
    <div className="law-engine">
      <PageHeader
        description={t.description}
        actions={
          desktop && onList ? (
            <Menu
              className="law-button law-button--primary law-button--md"
              disabled={busy}
              actions={adding}
            >
              <Plus size={16} aria-hidden="true" />
              {t.add}
              <ChevronDown size={14} aria-hidden="true" />
            </Menu>
          ) : undefined
        }
      />
      {error !== null && (
        <p className="law-skill-view__error" role="alert">
          {errorText(error, i18n)}
        </p>
      )}
      {said !== null && (
        <p className="law-skill-said" role="status">
          {said}
        </p>
      )}
      {body()}
      {desktop && onList && some && <p className="law-skill-view__note">{t.note}</p>}
    </div>
  );
}
