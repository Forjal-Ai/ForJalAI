/**
 * Las habilidades en el cuadro de escribir (T9, fase 1b): cuáles están encendidas en
 * esta conversación o en este proyecto, cuáles tiene ya cargadas el modelo y a cuál se
 * llama en la próxima pregunta.
 *
 * Lo encendido lo guarda Rust. En una conversación que aún no existe espera en su
 * borrador y se guarda con su primera pregunta.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ChatMessageDto } from "../../lib/inferenceController";
import {
  skillsHere,
  skillSwitch,
  type SkillPlace,
  type SkillsHereDto,
  type SwitchDto,
} from "../../lib/skills";
import { getSkillStore, useSkills } from "../../lib/skillStore";
import { loadsSkill } from "../coding/stepText";
import type { Draft } from "../workspace/useDrafts";

export interface PickerRow extends SwitchDto {
  readonly description: string;
  /** Su carpeta en el proyecto; `null` = es una de ForJalAI. */
  readonly path: string | null;
  readonly on: boolean;
  /** Ya no es la que se vio: no vale hasta que se mire. */
  readonly touched: boolean;
  /** El modelo la tiene delante en esta conversación. */
  readonly loaded: boolean;
  /** Se llama en la próxima pregunta. */
  readonly called: boolean;
}

export interface SkillPicker {
  /** Las de ForJalAI, y las que trae el proyecto. */
  readonly own: readonly PickerRow[];
  readonly fromProject: readonly PickerRow[];
  /** Cuántas hay encendidas. */
  readonly on: number;
  /** Ya se sabe cuáles hay. */
  readonly ready: boolean;
  readonly error: unknown;
  /** Vuelve a mirar: se han podido tocar por fuera. */
  readonly refresh: () => void;
  readonly setOn: (row: PickerRow, on: boolean) => void;
  /** La llama en la próxima pregunta; si estaba apagada, la enciende. */
  readonly use: (row: PickerRow) => void;
  readonly drop: (name: string) => void;
}

const NOWHERE: SkillsHereDto = { on: [], fromProject: [] };
/** Las que se cargaron en esas respuestas; con `byUser`, solo las que llamó el
 *  usuario. */
export function loadedIn(messages: readonly ChatMessageDto[], byUser = false): string[] {
  const names = messages.flatMap((message) =>
    message.role === "assistant"
      ? (message.steps ?? [])
          .filter((step) => loadsSkill(step) && (!byUser || step.tool === "use_skill"))
          .flatMap(({ target }) => (target === null ? [] : [target]))
      : [],
  );
  return [...new Set(names)];
}

export function useSkillPicker({
  enabled,
  place,
  draft,
  change,
  messages,
  answering,
}: {
  enabled: boolean;
  /** `null` = la conversación aún no existe. */
  place: SkillPlace | null;
  draft: Draft;
  change: (next: (draft: Draft) => Draft) => void;
  messages: readonly ChatMessageDto[];
  /** El modelo está contestando. */
  answering: boolean;
}): SkillPicker {
  const { list, error: listError } = useSkills();
  const key = place === null ? "" : `${place.kind}:${place.id}`;
  const [here, setHere] = useState<{ key: string; value: SkillsHereDto }>({
    key: "",
    value: NOWHERE,
  });
  const [error, setError] = useState<unknown>(null);
  /** Lo de otra conversación que llegue tarde no cuenta. */
  const current = useRef(key);
  current.current = key;

  useEffect(() => {
    if (enabled && getSkillStore().getSnapshot().list === null) void getSkillStore().load(false);
  }, [enabled]);

  const readHere = useCallback(async (): Promise<void> => {
    if (!enabled || place === null) return;
    try {
      const value = await skillsHere(place);
      if (current.current === key) setHere({ key, value });
    } catch (reason) {
      if (current.current === key) setError(reason);
    }
    // `key` es `place` en una cadena: el objeto es otro en cada pintado.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, key]);

  // Al abrir una conversación o un proyecto, y al acabar una respuesta: lo que se
  // encendió antes de que existiera ya está guardado.
  useEffect(() => {
    if (!answering) void readHere();
  }, [readHere, answering]);
  useEffect(() => setError(null), [key]);

  const { on: saved, fromProject } = here.key === key ? here.value : NOWHERE;
  const loaded = useMemo(() => loadedIn(messages), [messages]);
  const switches = useMemo<readonly SwitchDto[]>(
    () => [...saved, ...draft.skills.filter(({ name }) => !saved.some((one) => one.name === name))],
    [saved, draft.skills],
  );

  const rows = useMemo(() => {
    const rowOf = (
      base: SwitchDto & { description: string; path: string | null },
      whole: boolean,
    ): PickerRow => {
      const mine = switches.find(({ kind, name }) => kind === base.kind && name === base.name);
      const on = whole && mine?.fingerprint === base.fingerprint;
      return {
        ...base,
        on,
        touched: !whole || (mine !== undefined && !on),
        loaded: on && loaded.includes(base.name),
        called: on && draft.calls.includes(base.name),
      };
    };
    return {
      own: (list ?? []).map(({ name, description, fingerprint, whole }) =>
        rowOf({ kind: "skill", name, description, fingerprint, path: null }, whole),
      ),
      fromProject: fromProject.map(({ name, description, fingerprint, path }) =>
        rowOf({ kind: "projectSkill", name, description, fingerprint, path }, true),
      ),
    };
  }, [list, fromProject, switches, loaded, draft.calls]);

  // Rust ya las tiene guardadas: el borrador las suelta.
  const latest = useRef(change);
  latest.current = change;
  useEffect(() => {
    if (!draft.skills.some(({ name }) => saved.some((one) => one.name === name))) return;
    latest.current((draft) => ({
      ...draft,
      skills: draft.skills.filter(({ name }) => !saved.some((one) => one.name === name)),
    }));
  }, [draft.skills, saved]);

  /** Enciende o apaga. `false` = no se ha podido. */
  const turn = async ({ kind, name, fingerprint }: SwitchDto, on: boolean): Promise<boolean> => {
    setError(null);
    const wanted: SwitchDto = { kind, name, fingerprint };
    const hold = (held: readonly SwitchDto[]): void =>
      change((draft) => ({
        ...draft,
        skills: [...draft.skills.filter((one) => one.name !== name), ...held],
      }));
    if (place === null) {
      hold(on ? [wanted] : []);
      return true;
    }
    try {
      const value = await skillSwitch(place, wanted, on);
      if (current.current === key) setHere({ key, value });
      hold([]);
      return true;
    } catch (reason) {
      if (current.current === key) setError(reason);
      // Habrá cambiado por fuera: que se vea.
      void getSkillStore().load(false);
      void readHere();
      return false;
    }
  };
  const drop = (name: string): void =>
    change((draft) => ({ ...draft, calls: draft.calls.filter((one) => one !== name) }));

  return {
    ...rows,
    on: [...rows.own, ...rows.fromProject].filter((row) => row.on).length,
    ready: list !== null,
    error: error ?? listError,
    refresh: () => {
      setError(null);
      void getSkillStore().load(false);
      void readHere();
    },
    setOn: (row, on) => {
      if (!on) drop(row.name);
      void turn(row, on);
    },
    use: (row) => {
      void (async () => {
        if (!row.on && !(await turn(row, true))) return;
        change((draft) => ({
          ...draft,
          calls: [...draft.calls.filter((one) => one !== row.name), row.name],
        }));
      })();
    },
    drop,
  };
}
