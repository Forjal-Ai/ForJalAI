/**
 * Asistente — paso 2: los modelos que ya hay en el equipo. Una sola lista para
 * los tres motores: nombre, tamaño y si cabe; la carpeta, en avanzado.
 */

import { Badge } from "../../../components";
import { useI18n } from "../../../i18n/I18nProvider";
import type { FitVerdictDto, InventoryModelDto } from "../../../lib/modelInventory";
import { modelTitle } from "../../model-studio/ModelRow";
import { strataFitVariant } from "./labels";

export interface ListedModel {
  /** Ruta del archivo: identifica la opción. */
  path: string;
  title: string;
  /** Tamaño ya escrito; `null` = no se conoce. */
  size: string | null;
  fit: FitVerdictDto | null;
  /** Aclaración que se ve siempre (p. ej. que no se reconoce). */
  note?: string;
  /** Detalle técnico, solo en avanzado. */
  detail?: string;
}

/** Nombre de un modelo entre los de su lista: en sencillo el corto, salvo que
 *  haya otro que se llame igual (entonces, el que los distingue). */
export function titleAmong(
  model: InventoryModelDto,
  all: readonly InventoryModelDto[],
  simple: boolean,
): string {
  const short = modelTitle(model, simple);
  const repeated = all.filter(
    (other) => other.engine === model.engine && modelTitle(other, simple) === short,
  );
  return repeated.length > 1 ? modelTitle(model, false) : short;
}

/** Carpeta de un archivo. */
export function folderOf(path: string): string {
  return path.replace(/[\\/][^\\/]*$/, "");
}

export function ModelList({
  simple,
  models,
  chosen,
  empty,
  onChoose,
}: {
  simple: boolean;
  models: readonly ListedModel[];
  chosen: string | null;
  /** Qué decir cuando no hay ninguno. */
  empty: string;
  onChoose: (path: string) => void;
}) {
  const t = useI18n().t.guided;
  return (
    <fieldset className="law-guided__list">
      <legend>{t.presentModels}</legend>
      {models.length === 0 && <p className="law-engine__hint">{empty}</p>}
      {models.map((model) => (
        <label key={model.path} className="law-guided__option">
          <input
            type="radio"
            name="guided-model"
            checked={model.path === chosen}
            onChange={() => onChoose(model.path)}
          />
          <span>
            <span>{model.title}</span>
            {model.size !== null && <small> · {model.size}</small>}
            {model.fit !== null && (
              <>
                {" "}
                <Badge variant={strataFitVariant(model.fit)}>{t.fit[model.fit]}</Badge>
              </>
            )}
            {model.note !== undefined && <small> · {model.note}</small>}
            {!simple && model.detail !== undefined && <small> · {model.detail}</small>}
          </span>
        </label>
      ))}
    </fieldset>
  );
}
