/**
 * Pestaña «Perfiles» del motor elegido (Avanzado): su lista y, solo al crear
 * o editar uno, el editor en su lugar.
 *
 * El editor no se desmonta al volver a la lista ni al mirar otro motor: lo
 * escrito a medias sigue ahí y la lista lo avisa. Tampoco se pierde al cambiar
 * de sección (`keptState`).
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, CircleAlert } from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { useKeptState } from "../../lib/keptState";
import type { LastLaunchEngine } from "../../lib/lastLaunch";
import { ProfileEditor, type ProfileRequest } from "./ProfileEditor";
import { ProfilesOverview } from "./ProfilesOverview";

type PerEngine<T> = Partial<Record<LastLaunchEngine, T>>;

export function EngineProfiles({
  engine,
  onOpenSpeedTests,
}: {
  engine: LastLaunchEngine;
  /** Ir a «Pruebas de velocidad». */
  onOpenSpeedTests?: () => void;
}) {
  const t = useI18n().t.profiles;
  const [requests, setRequests] = useKeptState<PerEngine<ProfileRequest>>("engines.requests", {});
  const [editing, setEditing] = useKeptState<PerEngine<boolean>>("engines.editing", {});
  const [unsaved, setUnsaved] = useState<PerEngine<boolean>>({});
  const list = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLDivElement>(null);
  /** Qué recibe el foco tras cambiar entre la lista y el editor. */
  const focusNext = useRef<"list" | "editor" | null>(null);

  const open = editing[engine] === true;
  useEffect(() => {
    const target = focusNext.current === "editor" ? editor.current : focusNext.current === "list" ? list.current : null;
    focusNext.current = null;
    target?.scrollIntoView?.({ block: "nearest" });
    target?.focus({ preventScroll: true });
  }, [open]);

  const show = (shown: boolean) => {
    focusNext.current = shown ? "editor" : "list";
    setEditing((current) => ({ ...current, [engine]: shown }));
  };
  const edit = (id: string | null, split = false) => {
    setRequests((current) => ({ ...current, [engine]: { id, split, seq: (current[engine]?.seq ?? 0) + 1 } }));
    show(true);
  };
  const onDirtyChange = useCallback(
    (id: LastLaunchEngine, dirty: boolean) => setUnsaved((current) => ({ ...current, [id]: dirty })),
    [],
  );

  return (
    <>
      <div ref={list} tabIndex={-1} hidden={open} className="law-profiles__anchor">
        {unsaved[engine] === true && (
          <p className="law-engine__hint law-profiles__pending" role="status">
            <CircleAlert size={14} aria-hidden="true" />
            {t.pendingEdit}
            <Button variant="secondary" size="sm" onClick={() => show(true)}>
              {t.keepEditing}
            </Button>
          </p>
        )}
        <ProfilesOverview key={engine} engine={engine} onEdit={edit} onProposeSplit={(id) => edit(id, true)} />
      </div>
      <div ref={editor} tabIndex={-1} hidden={!open} className="law-profiles__anchor">
        <div className="law-guided__buttons law-profiles__back">
          <Button
            variant="ghost"
            size="sm"
            icon={<ArrowLeft size={14} aria-hidden="true" />}
            onClick={() => show(false)}
          >
            {t.backToList}
          </Button>
        </div>
        <ProfileEditor engine={engine} requests={requests} onDirtyChange={onDirtyChange} onOpenSpeedTests={onOpenSpeedTests} />
      </div>
    </>
  );
}
