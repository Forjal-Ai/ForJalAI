/** Lo que se envía a una aplicación (T9, fase 2c), entero: cada dato con su nombre, y lo
 *  que no se ve de un texto, marcado. Lo ha escrito el modelo. */
import { shownArgs } from "../../lib/apps";
import { useI18n } from "../../i18n/I18nProvider";
import { Said } from "./ToolPicker";

export function Args({
  args,
  label,
  none,
}: {
  args: Readonly<Record<string, unknown>>;
  label: string;
  /** Lo que se dice si no lleva ninguno. */
  none: string;
}) {
  const shown = shownArgs(args);
  if (shown.length === 0) return <p className="law-args__none">{none}</p>;
  return (
    // Con el teclado también se puede recorrer, si es largo.
    <dl className="law-args" tabIndex={0} role="group" aria-label={label}>
      {shown.map(({ name, value }) => (
        <ArgRow key={name} name={name} value={value} />
      ))}
    </dl>
  );
}

function ArgRow({ name, value }: { name: string; value: string }) {
  const empty = useI18n().t.apps.emptyValue;
  return (
    <>
      <dt>
        <Said text={name} />
      </dt>
      <dd>{value === "" ? <i>{empty}</i> : <Said text={value} />}</dd>
    </>
  );
}
