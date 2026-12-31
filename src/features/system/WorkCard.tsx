/** Qué está trabajando (T16): cada tarjeta, el procesador y cada disco, ahora y en el último minuto. */
import type { ReactNode } from "react";
import { Cpu, Gpu, HardDrive, type LucideIcon } from "lucide-react";
import { Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import { usePreferences } from "../../lib/preferences";
import type { LiveGpuDto, ReadingDto, SystemLiveDto } from "../../lib/systemLive";
import { Device, Missing } from "./readings";
import { Spark } from "./Spark";
import type { Recent } from "./useSystemLive";

/** Cuánto trabaja algo: la cifra de ahora y cómo viene del último minuto. */
function Working({
  title,
  icon,
  reading,
  recent,
  children,
}: {
  title: string;
  icon: LucideIcon;
  reading: ReadingDto;
  recent: readonly (number | null)[] | undefined;
  children?: ReactNode;
}) {
  const i18n = useI18n();
  const whole = numberFormat(i18n.language, { maximumFractionDigits: 0 });
  return (
    <Device title={title} icon={icon}>
      <p className="law-working__now">
        {reading.value === null ? (
          <Missing reading={reading} />
        ) : (
          <strong>{i18n.t.system.percent(whole.format(reading.value))}</strong>
        )}
      </p>
      <Spark values={recent ?? []} />
      {children}
    </Device>
  );
}

/** La temperatura y el consumo. Lo que esa tarjeta no da nunca no se nombra; lo que ha fallado, sí. */
function Extras({ gpu }: { gpu: LiveGpuDto }) {
  const i18n = useI18n();
  const t = i18n.t.system;
  const advanced = usePreferences().userMode === "advanced";
  const whole = numberFormat(i18n.language, { maximumFractionDigits: 0 });
  const extras = [
    { label: t.temperature, reading: gpu.temperatureC, unit: "°C" },
    ...(advanced ? [{ label: t.power, reading: gpu.powerW, unit: "W" }] : []),
  ].filter(({ reading }) => reading.reason?.code !== "live.reason.notSupported");
  if (extras.length === 0) return null;
  return (
    <dl className="law-working__extras">
      {extras.map(({ label, reading, unit }) => (
        <div key={label} className="law-working__extra">
          <dt>{label}</dt>
          <dd>
            {reading.value === null ? <Missing reading={reading} /> : `${whole.format(reading.value)} ${unit}`}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export function WorkCard({ live, recent }: { live: SystemLiveDto; recent: Recent }) {
  const i18n = useI18n();
  const t = i18n.t.system;
  const rate = numberFormat(i18n.language, { maximumFractionDigits: 1 });
  const speed = (bytes: number) => t.perSecond(rate.format(bytes / 1e6));
  return (
    <Card role="region" aria-label={t.workTitle} title={t.workTitle} description={t.workDescription}>
      <div className="law-devices">
        {live.gpus.map((gpu) => (
          <Working
            key={gpu.index}
            title={live.gpus.length === 1 ? t.gpu : t.gpuNumber(gpu.index + 1)}
            icon={Gpu}
            reading={gpu.loadPercent}
            recent={recent.get(`gpu:${gpu.index}`)}
          >
            <Extras gpu={gpu} />
          </Working>
        ))}
        <Working title={t.cpu} icon={Cpu} reading={live.cpu.loadPercent} recent={recent.get("cpu")}>
          {live.cpu.name !== null && <p className="law-live__reason">{live.cpu.name}</p>}
        </Working>
        {/* Un disco que no está ya lo ha dicho arriba. */}
        {live.disks
          .filter(({ totalBytes }) => totalBytes.value !== null)
          .map(({ mount, activePercent, readBytesPerSecond: read, writtenBytesPerSecond: written }) => (
            <Working
              key={mount}
              title={t.disk(mount)}
              icon={HardDrive}
              reading={activePercent}
              recent={recent.get(`disk:${mount}`)}
            >
              {read.value !== null && written.value !== null && (
                <p className="law-live__reason">{t.diskSpeed(speed(read.value), speed(written.value))}</p>
              )}
            </Working>
          ))}
      </div>
    </Card>
  );
}
