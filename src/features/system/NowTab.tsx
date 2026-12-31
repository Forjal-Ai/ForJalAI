/**
 * Sistema › Ahora (T6; rehecho en T10 y en T16). Arriba, cómo está el motor y si falta sitio. Después,
 * una pregunta por bloque: cuánto sitio queda y qué lo ocupa, qué está trabajando y qué equipo es.
 * Todo son lecturas reales: lo que no se puede leer dice «no disponible» y por qué.
 */
import { CircleAlert, MessageSquare, Square } from "lucide-react";
import { Button } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { isTauriRuntime } from "../../lib/engine";
import { useSupervisorStatus } from "../../lib/supervisorStatus";
import { formatGiB } from "../../lib/systemFacts";
import type { SystemLiveDto } from "../../lib/systemLive";
import { uiText } from "../../lib/uiText";
import type { PageId } from "../../pages";
import { useRunningEngine } from "../engine-studio/useRunningEngine";
import { FindingList } from "./FindingList";
import { engineFinding, type Finding } from "./findings";
import { RoomCard, freeOf } from "./RoomCard";
import { ThisMachineCard } from "./ThisMachineCard";
import { useLiveError, useSystemLive } from "./useSystemLive";
import { WorkCard } from "./WorkCard";

/** Con menos memoria libre que esto, Windows empieza a tirar del disco. */
const LOW_MEMORY = 1.5 * 1024 ** 3;
/** Con menos disco libre que esto no cabe casi ningún modelo. */
const LOW_DISK = 10 * 1024 ** 3;

/** Lo que hay que saber antes que las cifras: si va a faltar sitio. */
function shortages(live: SystemLiveDto, i18n: ReturnType<typeof useI18n>): Finding[] {
  const t = i18n.t.system;
  const memory = freeOf(live.ram.usedBytes, live.ram.totalBytes);
  return [
    ...(memory !== null && memory < LOW_MEMORY
      ? [{ tone: "warning" as const, text: t.lowMemory(formatGiB(memory, i18n)) }]
      : []),
    ...live.disks
      .filter(({ uses, freeBytes }) => uses.length > 0 && freeBytes.value !== null && freeBytes.value < LOW_DISK)
      .map(({ mount, freeBytes }) => ({
        tone: "warning" as const,
        text: t.lowDisk(mount, formatGiB(freeBytes.value!, i18n)),
      })),
  ];
}

export function NowTab({ navigate }: { navigate: (id: PageId) => void }) {
  const i18n = useI18n();
  const t = i18n.t.system;
  const { live, error, recent } = useSystemLive();
  const supervisor = useSupervisorStatus();
  const { status } = supervisor;
  const running = useRunningEngine();
  const failure = useLiveError(error);

  // El tiempo en marcha se leyó hace un rato: se le suma lo que ha pasado.
  const upMs =
    status?.uptimeMs == null
      ? null
      : status.uptimeMs + Math.max(0, Date.now() - (supervisor.checkedAtMs ?? Date.now()));
  const lastError = status?.lastError == null ? null : uiText(status.lastError, i18n);
  const findings = [
    ...(status === null ? [] : [engineFinding(running, upMs, lastError, i18n)]),
    ...(live === null ? [] : shortages(live, i18n)),
  ];

  return (
    <>
      {findings.length > 0 && (
        <section className="law-now" aria-label={t.standing}>
          <FindingList findings={findings} />
          <div className="law-now__actions">
            {!running.testing && (
              <Button
                size="sm"
                onClick={() => navigate("playground")}
                icon={<MessageSquare size={14} aria-hidden="true" />}
              >
                {i18n.t.engines.openChat}
              </Button>
            )}
            {running.active && !running.testing && (
              <Button
                size="sm"
                disabled={running.state === "stopping"}
                onClick={() => void running.stop()}
                icon={<Square size={14} aria-hidden="true" />}
              >
                {i18n.t.supervisor.stop}
              </Button>
            )}
          </div>
          {running.stopError !== null && (
            <p className="law-engine__error" role="alert">
              <CircleAlert size={14} aria-hidden="true" />
              {i18n.t.guided.stopFailed(running.stopError)}
            </p>
          )}
        </section>
      )}
      {failure !== null ? (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {failure}
        </p>
      ) : live === null ? (
        <p className="law-engine__hint">{isTauriRuntime() ? t.reading : i18n.t.engines.machineDesktopOnly}</p>
      ) : (
        <>
          <RoomCard live={live} />
          <WorkCard live={live} recent={recent} />
        </>
      )}
      <ThisMachineCard />
    </>
  );
}
