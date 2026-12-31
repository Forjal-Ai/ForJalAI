/**
 * «Iniciar…» de un perfil (Motores › Perfiles, T6; antes el selector del
 * supervisor). Primero se comprueba el perfil (solo Basalt: los demás se
 * comprueban al arrancar) y se pide confirmación avisando si ya responde otro
 * motor en el puerto configurado; después se arranca con el comando de su
 * motor. Con un motor en marcha no se ofrece: hay que detenerlo antes.
 *
 * Al control solo viaja el `profileId`: Rust resuelve y revalida el resto.
 * Solo el supervisor afirma «listo»; un rechazo se muestra con su código.
 */

import { useEffect, useRef, useState } from "react";
import { CircleAlert, Info, Play } from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { useEngineStatus } from "../../lib/engineStatus";
import { describeRejection, profilesValidate, type ValidationIssueDto } from "../../lib/profiles";
import { llamaServiceStart } from "../../lib/llamaService";
import { guidedEngineLabel } from "../../lib/strataGuided";
import { strataServiceStart } from "../../lib/strataService";
import { asSupervisorError, type SupervisorCommandErrorDto } from "../../lib/supervisor";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { uiText } from "../../lib/uiText";
import { CommandRejection } from "./CommandRejection";
import { SlowStartAsk } from "./SlowStartAsk";
import { shortageOf } from "../../lib/room";
import { slowStartOf } from "../../lib/slowStart";
import { useMounted } from "./guided/useMounted";
import type { KnownProfile } from "./useKnownProfiles";

/** Validación del perfil según el backend (nunca por sospecha). */
type Validity = "unknown" | "checking" | "valid" | "invalid";

/** Puerto de una URL de motor (`http://127.0.0.1:8081`). */
export function portFromUrl(url: string): number | null {
  try {
    const port = Number(new URL(url).port);
    return Number.isInteger(port) && port > 0 ? port : null;
  } catch {
    return null;
  }
}

export function ProfileLaunch({ profile, title }: { profile: KnownProfile; title: string }) {
  const i18n = useI18n();
  const t = i18n.t.supervisor;
  const mounted = useMounted();
  const { status, unsupported, command, publish } = useSupervisorStatus();
  const external = useEngineStatus().result;
  const [validity, setValidity] = useState<Validity>("unknown");
  const [issues, setIssues] = useState<ValidationIssueDto[]>([]);
  const [validateError, setValidateError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [starting, setStarting] = useState(false);
  const [rejection, setRejection] = useState<SupervisorCommandErrorDto | null>(null);
  const request = useRef(0);

  // Basalt: el backend comprueba el perfil al desplegarlo.
  const basalt = profile.basalt;
  useEffect(() => {
    const mine = ++request.current;
    setValidity("unknown");
    setIssues([]);
    setValidateError(null);
    if (basalt === null || unsupported) return;
    setValidity("checking");
    profilesValidate(basalt)
      .then((report) => {
        if (mine !== request.current || !mounted.current) return;
        setValidity(report.ok ? "valid" : "invalid");
        setIssues(report.issues.filter((issue) => issue.severity === "error"));
      })
      .catch((reason) => {
        if (mine !== request.current || !mounted.current) return;
        // El fallo se declara: no se da el perfil por válido.
        setValidateError(describeRejection(reason, i18n));
      });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [basalt, unsupported]);

  const start = async () => {
    setStarting(true);
    setRejection(null);
    setConfirming(false);
    try {
      if (profile.engine === "strata") publish(await strataServiceStart(profile.id));
      else if (profile.engine === "llama-cpp") publish(await llamaServiceStart(profile.id));
      else await command("start", profile.id);
    } catch (reason) {
      if (mounted.current) {
        setRejection(
          asSupervisorError(reason, i18n) ?? {
            code: "unexpected",
            message: { code: "common.data.literal", params: { text: describeRejection(reason, i18n) } },
            issues: [],
          },
        );
      }
    } finally {
      if (mounted.current) setStarting(false);
    }
  };

  if (unsupported || status === null) return null;
  const stopped = status.state === "stopped" || status.state === "error";
  const canStart = stopped && !starting && validity !== "invalid" && validity !== "checking";
  const port = (profile.basalt ?? profile.strata ?? profile.llama)?.port ?? null;
  const externalUrl = external?.reachable === true ? external.url : null;
  const externalPort = externalUrl === null ? null : portFromUrl(externalUrl);
  const slow = rejection === null ? null : slowStartOf(rejection, profile.id);

  return (
    <>
      {confirming ? (
        <div className="law-supervisor__confirm" role="group" aria-label={t.confirmStart(title)}>
          <p>
            <strong>{t.confirmStart(title)}</strong> {t.confirmStartNote}
          </p>
          <p className="law-supervisor__hint">
            <Info size={14} aria-hidden="true" />
            {t.recheck[profile.engine]}
          </p>
          {externalUrl !== null ? (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" />
              {t.externalBefore} <code>{externalUrl}</code>
              {t.externalAfter}
              {externalPort !== null && externalPort === port ? t.samePort : ""}
            </p>
          ) : (
            <p className="law-supervisor__hint">
              <Info size={14} aria-hidden="true" />
              {t.noExternal(externalPort)}
            </p>
          )}
          <div className="law-guided__buttons">
            <Button size="sm" disabled={!canStart} onClick={() => void start()}>
              {t.confirmYes}
            </Button>
            <Button variant="secondary" size="sm" onClick={() => setConfirming(false)}>
              {i18n.t.common.cancel}
            </Button>
          </div>
        </div>
      ) : (
        <Button
          size="sm"
          disabled={!canStart}
          title={stopped ? undefined : t.stopFirst}
          onClick={() => setConfirming(true)}
          icon={<Play size={14} aria-hidden="true" />}
        >
          {starting ? i18n.t.engines.supervisorAction.start : t.startEllipsis}
        </Button>
      )}
      {!stopped && !starting && <p className="law-engine__hint">{t.stopFirst}</p>}
      {basalt === null ? (
        <p className="law-supervisor__hint">
          <Info size={14} aria-hidden="true" />
          {t.checkedAtStart(guidedEngineLabel(profile.engine))}
        </p>
      ) : (
        <p className="law-supervisor__hint">
          <Info size={14} aria-hidden="true" />
          {t.validity[validity] ?? null}
        </p>
      )}
      {validateError !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.validateFailed(validateError)}
        </p>
      )}
      {issues.length > 0 && (
        <ul className="law-supervisor__issues" role="alert">
          {issues.map((issue) => (
            <li key={`${issue.field}:${issue.code}`}>
              <code>{issue.field}</code> [{issue.code}] {uiText(issue.message, i18n)}
            </li>
          ))}
        </ul>
      )}
      {rejection !== null &&
        (slow === null ? (
          <CommandRejection error={rejection} />
        ) : (
          <SlowStartAsk
            slow={slow}
            reason={uiText(rejection.message, i18n)}
            shortage={shortageOf(rejection)}
            busy={!canStart}
            onAnyway={() => void start()}
          />
        ))}
    </>
  );
}
