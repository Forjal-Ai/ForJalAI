/**
 * Barra del editor de perfiles, común a todos los motores (T6): elegir el
 * perfil, crearlo, guardarlo, duplicarlo o eliminarlo, con la pregunta por
 * los cambios sin guardar y la confirmación de borrado. No sabe de campos:
 * eso es de cada motor (`ProfileEditor`).
 */
import { useState } from "react";
import { CircleAlert, Copy, Plus, Save, Trash2 } from "lucide-react";
import { Button, Select, type SelectOption } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";

export interface ProfileToolbarProps {
  /** Perfiles guardados del motor (`value` = identificador). */
  profiles: SelectOption[];
  selectedId: string | null;
  /** Nombre del perfil abierto, para la confirmación de borrado. */
  name: string;
  busy: boolean;
  dirty: boolean;
  /** Perfil al que se quiere pasar con cambios sin guardar. */
  pendingSwitch: { id: string | null } | null;
  onSwitch: (id: string | null) => void;
  onSave: () => void;
  onSaveAndSwitch: () => void;
  onDiscardAndSwitch: () => void;
  onCancelSwitch: () => void;
  /** Ausente = este motor no duplica perfiles. */
  onDuplicate?: () => void;
  /** `true` si se borró. */
  onRemove: () => Promise<boolean>;
  error: string | null;
}

export function ProfileToolbar({
  profiles,
  selectedId,
  name,
  busy,
  dirty,
  pendingSwitch,
  onSwitch,
  onSave,
  onSaveAndSwitch,
  onDiscardAndSwitch,
  onCancelSwitch,
  onDuplicate,
  onRemove,
  error,
}: ProfileToolbarProps) {
  const i18n = useI18n();
  const t = i18n.t.profiles;
  const isExisting = selectedId !== null;
  // La confirmación es del perfil abierto: al cambiar de perfil, se cierra.
  const [confirmingId, setConfirmingId] = useState<string | null>(null);

  return (
    <>
      <div className="law-profiles__toolbar">
        <Select
          label={t.profile}
          options={[{ value: "", label: t.newProfile }, ...profiles]}
          value={selectedId ?? ""}
          onValueChange={(id) => onSwitch(id === "" ? null : id)}
          disabled={busy}
          className="law-profiles__select"
        />
        <div className="law-profiles__buttons">
          <Button
            variant="secondary"
            size="sm"
            icon={<Plus size={14} aria-hidden="true" />}
            disabled={busy || (!dirty && !isExisting)}
            onClick={() => onSwitch(null)}
          >
            {t.new}
          </Button>
          <Button
            variant="primary"
            size="sm"
            icon={<Save size={14} aria-hidden="true" />}
            disabled={busy || !dirty}
            onClick={onSave}
          >
            {busy ? t.saving : isExisting ? i18n.t.common.save : t.create}
          </Button>
          {onDuplicate !== undefined && (
            <Button
              variant="secondary"
              size="sm"
              icon={<Copy size={14} aria-hidden="true" />}
              disabled={busy || !isExisting || dirty}
              onClick={onDuplicate}
            >
              {t.duplicate}
            </Button>
          )}
          <Button
            variant="ghost"
            size="sm"
            icon={<Trash2 size={14} aria-hidden="true" />}
            disabled={busy || !isExisting}
            onClick={() => setConfirmingId(selectedId)}
          >
            {t.delete}
          </Button>
        </div>
      </div>

      {isExisting && (
        <p className="law-profiles__id">
          {t.technicalId} <code>{selectedId}</code>
        </p>
      )}

      {pendingSwitch !== null && (
        <div className="law-profiles__banner" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          <span>{t.unsavedChanges}</span>
          <div className="law-profiles__banner-actions">
            <Button variant="primary" size="sm" disabled={busy} onClick={onSaveAndSwitch}>
              {t.saveAndSwitch}
            </Button>
            <Button variant="secondary" size="sm" onClick={onDiscardAndSwitch}>
              {t.discardChanges}
            </Button>
            <Button variant="ghost" size="sm" onClick={onCancelSwitch}>
              {i18n.t.common.cancel}
            </Button>
          </div>
        </div>
      )}

      {isExisting && confirmingId === selectedId && (
        <div className="law-profiles__banner law-profiles__banner--danger" role="alert">
          <Trash2 size={14} aria-hidden="true" />
          <span>{t.deleteWarning(name)}</span>
          <div className="law-profiles__banner-actions">
            <Button
              variant="danger"
              size="sm"
              disabled={busy}
              onClick={() => {
                void onRemove().then((removed) => {
                  if (removed) setConfirmingId(null);
                });
              }}
            >
              {t.confirmDelete}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => setConfirmingId(null)}>
              {i18n.t.common.cancel}
            </Button>
          </div>
        </div>
      )}

      {error !== null && (
        <p className="law-profiles__msg law-profiles__msg--error" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
