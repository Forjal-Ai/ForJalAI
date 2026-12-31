/**
 * Las aplicaciones en el cuadro de escribir (T9, fase 2c): cuáles hay, cuáles están
 * encendidas en esta conversación y cuál se elige para la próxima pregunta.
 *
 * **En el Chat** se encienden por conversación, y lo encendido lo guarda Rust: en una que
 * aún no existe espera en su borrador. **En Programar** no se encienden: se elige una en
 * cada pregunta. Con ellas siempre a mano, gpt-oss encontraba 23 de 30 fallos plantados en
 * vez de 28 (2026-12-23).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { appsHere, appsSwitchAll, appSwitch, isUsable, type AppDto } from "../../lib/apps";
import { getAppStore, useApps } from "../../lib/appStore";
import type { StepDto } from "../../lib/inference";
import { toSkillName } from "../../lib/skills";
import { useI18n } from "../../i18n/I18nProvider";
import type { Draft } from "../workspace/useDrafts";
import { isAppStep } from "./appSteps";
import { appName } from "./facts";

export interface AppPickerRow {
  readonly app: AppDto;
  /** Como se enseña, y como se escribe detrás de «/». */
  readonly name: string;
  readonly slash: string;
  /** El modelo la puede usar: está confirmada y tiene herramientas elegidas. */
  readonly usable: boolean;
  readonly on: boolean;
  /** Es la de la próxima pregunta. */
  readonly called: boolean;
}

export interface AppPicker {
  readonly rows: readonly AppPickerRow[];
  /** Cuántas hay encendidas. */
  readonly on: number;
  /** El interruptor general. */
  readonly allowed: boolean;
  /** Ya se sabe cuáles hay. */
  readonly ready: boolean;
  readonly error: unknown;
  /** La de la próxima pregunta. */
  readonly called: AppPickerRow | null;
  readonly refresh: () => void;
  readonly setOn: (row: AppPickerRow, on: boolean) => void;
  readonly use: (row: AppPickerRow) => void;
  readonly drop: () => void;
  readonly allow: () => void;
}

/** La primera aplicación que se usó en una respuesta. En Programar solo pudo ser la que
 *  eligió el usuario. */
export const firstAppIn = (steps: readonly StepDto[] | undefined): string | null =>
  steps?.find(isAppStep)?.tool.split("/")[0] ?? null;

export function useAppPicker({
  enabled,
  inProject,
  conversationId,
  draft,
  change,
  answering,
}: {
  enabled: boolean;
  inProject: boolean;
  /** `null` = la conversación aún no existe. */
  conversationId: string | null;
  draft: Draft;
  change: (next: (draft: Draft) => Draft) => void;
  /** El modelo está contestando. */
  answering: boolean;
}): AppPicker {
  const i18n = useI18n();
  const { value, error: listError } = useApps();
  const place = inProject ? null : conversationId;
  const [here, setHere] = useState<{ place: string | null; on: readonly string[] }>({
    place: null,
    on: [],
  });
  const [error, setError] = useState<unknown>(null);
  /** Lo de otra conversación que llegue tarde no cuenta. */
  const current = useRef(place);
  current.current = place;

  useEffect(() => {
    if (enabled && getAppStore().getSnapshot().value === null) void getAppStore().load();
  }, [enabled]);

  const some = (value?.apps.length ?? 0) > 0;
  const readHere = useCallback(async (): Promise<void> => {
    // Sin ninguna añadida no hay nada que preguntar.
    if (!enabled || place === null || !some) return;
    try {
      const on = await appsHere(place);
      if (current.current === place) setHere({ place, on });
    } catch (reason) {
      if (current.current === place) setError(reason);
    }
  }, [enabled, place, some]);
  // Al abrir una conversación, y al acabar una respuesta: lo que se encendió antes de que
  // existiera ya está guardado.
  useEffect(() => {
    if (!answering) void readHere();
  }, [readHere, answering]);
  useEffect(() => setError(null), [place]);

  const saved = here.place === place ? here.on : [];
  const rows = useMemo(
    () =>
      (value?.apps ?? []).map((app): AppPickerRow => {
        const name = appName(app.name, i18n);
        const usable = isUsable(app);
        return {
          app,
          name,
          slash: toSkillName(name),
          usable,
          on: !inProject && usable && (saved.includes(app.id) || draft.apps.includes(app.id)),
          called: usable && draft.app === app.id,
        };
      }),
    // `saved` es otra lista en cada pintado si no hay ninguna.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [value, i18n, inProject, saved.join(), draft.apps, draft.app],
  );

  // El borrador suelta las que Rust ya tiene guardadas y las que ya no se pueden usar: si
  // no, la pregunta se rechazaría por una que no está a la vista.
  const latest = useRef(change);
  latest.current = change;
  const kept = saved.join();
  const usable = value === null ? null : value.apps.filter(isUsable).map(({ id }) => id).join();
  useEffect(() => {
    if (usable === null) return;
    const [here, valid] = [kept.split(","), usable.split(",")];
    const app = draft.app !== null && valid.includes(draft.app) ? draft.app : null;
    const apps = draft.apps.filter((id) => valid.includes(id) && !here.includes(id));
    if (app === draft.app && apps.length === draft.apps.length) return;
    latest.current((draft) => ({ ...draft, app, apps }));
  }, [draft.app, draft.apps, kept, usable]);

  /** Enciende o apaga. `false` = no se ha podido. */
  const turn = async (id: string, on: boolean): Promise<boolean> => {
    setError(null);
    const hold = (held: readonly string[]): void =>
      change((draft) => ({
        ...draft,
        apps: [...draft.apps.filter((one) => one !== id), ...held],
      }));
    if (place === null) {
      hold(on ? [id] : []);
      return true;
    }
    try {
      const now = await appSwitch(place, id, on);
      if (current.current === place) setHere({ place, on: now });
      hold([]);
      return true;
    } catch (reason) {
      if (current.current === place) setError(reason);
      // Habrá cambiado: que se vea.
      void getAppStore().load();
      return false;
    }
  };
  const drop = (): void => change((draft) => ({ ...draft, app: null }));

  return {
    rows,
    on: rows.filter((row) => row.on).length,
    allowed: value?.on !== false,
    ready: value !== null,
    error: error ?? listError,
    called: rows.find((row) => row.called) ?? null,
    refresh: () => {
      setError(null);
      void getAppStore().load();
      void readHere();
    },
    setOn: (row, on) => {
      if (!on && row.called) drop();
      void turn(row.app.id, on);
    },
    use: (row) => {
      void (async () => {
        if (!inProject && !row.on && !(await turn(row.app.id, true))) return;
        change((draft) => ({ ...draft, app: row.app.id }));
      })();
    },
    drop,
    allow: () => {
      setError(null);
      appsSwitchAll(true).then((next) => getAppStore().put(next), setError);
    },
  };
}
