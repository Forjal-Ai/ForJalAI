/**
 * Los paquetes de npm del proyecto (T10, fase 2): si faltan los que pide `package.json`, se
 * instalan con un botón; y mientras se bajan o se copian, cómo va. Va en los permisos y,
 * debajo de un cambio de `package.json` aplicado, en la respuesta.
 */
import { useId } from "react";
import { Package } from "lucide-react";
import { Button } from "../../components";
import { getProjectStore, useProjects } from "../../lib/projectStore";
import type { PackagesDto } from "../../lib/projects";
import { uiText } from "../../lib/uiText";
import { useI18n } from "../../i18n/I18nProvider";
import { workingText } from "./stepText";
import "./coding.css";

/** Los que se nombran de los que faltan. */
const NAMED = 4;

/** Hay algo que contar de ellos. */
const hasPackages = (packages: PackagesDto | null): packages is PackagesDto =>
  packages !== null &&
  (packages.asked > 0 || packages.working !== null || packages.problem !== null);

export function Packages({ quiet = false }: { quiet?: boolean }) {
  const i18n = useI18n();
  const t = i18n.t.coding.packages;
  const { packages } = useProjects();
  const id = useId();
  if (!hasPackages(packages)) return null;
  const { asked, missing, names, manager, canInstall, working, problem } = packages;
  const store = getProjectStore();
  const idle = working === null;
  const complete = missing === 0;
  const state = !idle
    ? workingText(working, i18n)
    : complete
      ? t.ready(asked)
      : manager !== null
        ? t.other(missing, manager)
        : t.missing(missing, asked);
  return (
    <div className="law-packages" role="group" aria-label={t.title}>
      <Package size={16} className="law-packages__icon" aria-hidden="true" />
      <div className="law-packages__text">
        {!quiet && <span className="law-packages__title">{t.title}</span>}
        <span
          id={id}
          className={idle && complete ? "law-powers__ready" : "law-powers__state"}
          role="status"
        >
          {state}
        </span>
        {idle && !complete && (
          <span className="law-packages__names">
            {names.slice(0, NAMED).join(", ")}
            {missing > NAMED && "…"}
          </span>
        )}
        {idle && !complete && manager === null && !canInstall && (
          <span className="law-powers__state">{t.noNode}</span>
        )}
        {problem !== null && (
          <span className="law-powers__problem" role="alert">
            {uiText(problem, i18n)}
          </span>
        )}
      </div>
      {!idle ? (
        <Button size="sm" onClick={() => void store.installPackages("cancel")}>
          {t.cancel}
        </Button>
      ) : (
        !complete &&
        manager === null && (
          <Button
            size="sm"
            variant="primary"
            disabled={!canInstall}
            aria-describedby={id}
            title={t.installHint}
            onClick={() => void store.installPackages("install")}
          >
            {t.install}
          </Button>
        )
      )}
    </div>
  );
}
