/**
 * «Crear o editar un perfil» (Avanzado · Perfiles, T6): el formulario del
 * motor elegido arriba. Cada motor aporta el suyo en `EDITORS`; para un motor
 * nuevo basta con añadirlo ahí.
 *
 * Cada formulario se monta la primera vez que se le pide un perfil y ya no se
 * desmonta: lo escrito en uno no se pierde por mirar el otro.
 */
import type { ComponentType } from "react";
import { Info } from "lucide-react";
import { Card, EmptyState } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import type { LastLaunchEngine } from "../../lib/lastLaunch";
import { profilesSupported } from "../../lib/profiles";
import { LlamaProfileStudio } from "./LlamaProfileStudio";
import { ProfileStudio } from "./ProfileStudio";
import { StrataProfileStudio } from "./StrataProfileStudio";

/** Perfil que se pide abrir (`null` = uno nuevo). Cada petición lleva un
 *  `seq` mayor; con cambios sin guardar, el formulario pregunta antes. */
export interface ProfileRequest {
  id: string | null;
  seq: number;
  /** Abrirlo por «Proponer reparto» (solo llama.cpp). */
  split?: boolean;
}

/** Lo que recibe el formulario de cada motor. */
export interface EngineProfileEditorProps {
  request?: ProfileRequest;
  /** Hay, o deja de haber, cambios sin guardar. */
  onDirtyChange?: (engine: LastLaunchEngine, dirty: boolean) => void;
  /** Ir a «Pruebas de velocidad». */
  onOpenSpeedTests?: () => void;
}

const EDITORS: Readonly<Record<LastLaunchEngine, ComponentType<EngineProfileEditorProps>>> = {
  basalt: ProfileStudio,
  strata: StrataProfileStudio,
  "llama-cpp": LlamaProfileStudio,
};
const ENGINES = Object.keys(EDITORS) as LastLaunchEngine[];

/** ¿La app sabe guardar perfiles de este motor? */
export function hasProfiles(engineId: string): engineId is LastLaunchEngine {
  return (ENGINES as string[]).includes(engineId);
}

export function ProfileEditor({
  engine,
  requests,
  onDirtyChange,
  onOpenSpeedTests,
}: {
  engine: LastLaunchEngine;
  requests: Partial<Record<LastLaunchEngine, ProfileRequest>>;
  onDirtyChange?: EngineProfileEditorProps["onDirtyChange"];
  onOpenSpeedTests?: () => void;
}) {
  const t = useI18n().t.profiles;
  if (!profilesSupported()) {
    return (
      <Card className="law-profiles" title={t.editorTitle}>
        <EmptyState
          icon={<Info size={20} aria-hidden="true" />}
          title={t.managementUnavailable}
          description={t.managementUnavailableDescription}
        />
      </Card>
    );
  }
  return ENGINES.filter((id) => requests[id] !== undefined).map((id) => {
    const Editor = EDITORS[id];
    return (
      <div key={id} hidden={id !== engine}>
        <Editor request={requests[id]} onDirtyChange={onDirtyChange} onOpenSpeedTests={onOpenSpeedTests} />
      </div>
    );
  });
}
