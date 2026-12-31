/**
 * Cuánto sitio queda (T16): de cada tarjeta, de la memoria y de cada disco, lo que queda libre, en
 * grande, y quién usa lo demás. Debajo, los programas que más memoria ocupan, para cerrarlos.
 */
import { useState } from "react";
import { Gpu, HardDrive, MemoryStick } from "lucide-react";
import { Card } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { joinList } from "../../i18n/format";
import { formatGiB } from "../../lib/systemFacts";
import type { LiveDiskDto, ReadingDto, SystemLiveDto } from "../../lib/systemLive";
import { MakeRoom } from "./MakeRoom";
import { Device, Missing } from "./readings";

/** Lo que tiene que moverse la memoria libre para que la lista de programas ya no valga. */
const MOVED = 1024 ** 3;

/** Lo que queda de un total; `null` si falta una de las dos lecturas. */
export function freeOf(used: ReadingDto, total: ReadingDto): number | null {
  return used.value === null || total.value === null ? null : Math.max(0, total.value - used.value);
}

interface Part {
  id: "engine" | "others" | "used";
  label: string;
  reading: ReadingDto;
}

/** Una parte de lo que no está libre, con su color y su cifra. */
function PartRow({ part }: { part: Part }) {
  const i18n = useI18n();
  return (
    <div className="law-room__part">
      <dt>
        <span className="law-room__swatch" data-part={part.id} aria-hidden="true" />
        {part.label}
      </dt>
      <dd>
        {part.reading.value === null ? <Missing reading={part.reading} /> : formatGiB(part.reading.value, i18n)}
      </dd>
    </div>
  );
}

/** Lo que queda libre de una memoria o de un disco, y quién usa el resto. */
function Room({
  title,
  used,
  total,
  parts,
}: {
  title: string;
  used: ReadingDto;
  total: ReadingDto;
  /** Quién usa lo que no está libre; vacío = no se reparte. */
  parts: readonly Part[];
}) {
  const i18n = useI18n();
  const t = i18n.t.system;
  const free = freeOf(used, total);
  if (free === null || total.value === null || total.value <= 0) {
    const missing = used.value === null ? used : total;
    return (
      <p className="law-room__free">
        {missing.value === null ? <Missing reading={missing} /> : formatGiB(missing.value, i18n)}
      </p>
    );
  }
  const all = total.value;
  const share = (bytes: number) => ({ flexGrow: (100 * bytes) / all });
  // Sin repartir, lo usado es una sola parte y no hace falta decir cuánto: es lo que falta.
  const drawn = parts.length > 0 ? parts : [{ id: "used" as const, label: t.inUse, reading: used }];
  const shown = drawn.filter(({ reading }) => (reading.value ?? 0) > 0);
  const amounts = shown.map(({ label, reading }) => `${label}: ${formatGiB(reading.value!, i18n)}`);
  return (
    <>
      <p className="law-room__free">
        <strong>{formatGiB(free, i18n)}</strong> {t.freeOfTotal(formatGiB(total.value, i18n))}
      </p>
      <div
        className="law-room__bar"
        role="img"
        aria-label={t.roomLabel(title, amounts.join(", "), formatGiB(free, i18n), formatGiB(total.value, i18n))}
      >
        {shown.map(({ id, reading }) => (
          <span key={id} data-part={id} style={share(reading.value!)} />
        ))}
        <span data-part="free" style={share(free)} />
      </div>
      {parts.length > 0 && (
        <dl className="law-room__parts">
          {parts.map((part) => (
            <PartRow key={part.id} part={part} />
          ))}
        </dl>
      )}
    </>
  );
}

/** Quién usa una memoria: el motor y lo demás, si se sabe cuánto es de cada uno. */
function sharedBy(
  used: ReadingDto,
  engine: ReadingDto | null,
  t: ReturnType<typeof useI18n>["t"]["system"],
): Part[] {
  if (used.value === null) return [];
  if (engine === null) return [{ id: "used", label: t.inUse, reading: used }];
  if (engine.value === null) {
    return [
      { id: "used", label: t.inUse, reading: used },
      { id: "engine", label: t.byEngine, reading: engine },
    ];
  }
  const own = Math.min(engine.value, used.value);
  return [
    { id: "engine", label: t.byEngine, reading: { value: own, reason: null } },
    { id: "others", label: t.byOthers, reading: { value: used.value - own, reason: null } },
  ];
}

function DiskRoom({ disk }: { disk: LiveDiskDto }) {
  const t = useI18n().t.system;
  const { mount, freeBytes, totalBytes, uses } = disk;
  const title = t.disk(mount);
  const used: ReadingDto =
    freeBytes.value === null || totalBytes.value === null
      ? freeBytes.value === null
        ? freeBytes
        : totalBytes
      : { value: Math.max(0, totalBytes.value - freeBytes.value), reason: null };
  return (
    <Device title={title} icon={HardDrive}>
      <Room title={title} used={used} total={totalBytes} parts={[]} />
      {uses.length > 0 && (
        <p className="law-live__reason">{t.diskUses(joinList(uses.map((use) => t.diskUse[use]), t.and))}</p>
      )}
    </Device>
  );
}

/** Cambia cada vez que la memoria libre se mueve de verdad: porque se ha cerrado o cargado algo. */
function useMoves(free: number | null): number {
  const [seen, setSeen] = useState({ free, moves: 0 });
  if (free !== null && (seen.free === null || Math.abs(free - seen.free) > MOVED)) {
    setSeen({ free, moves: seen.free === null ? 0 : seen.moves + 1 });
  }
  return seen.moves;
}

export function RoomCard({ live }: { live: SystemLiveDto }) {
  const t = useI18n().t.system;
  const { gpus, ram, disks, engine } = live;
  const moves = useMoves(freeOf(ram.usedBytes, ram.totalBytes));
  return (
    <Card role="region" aria-label={t.roomTitle} title={t.roomTitle} description={t.roomDescription}>
      <div className="law-devices">
        {gpus.map((gpu) => {
          const title = gpus.length === 1 ? t.gpu : t.gpuNumber(gpu.index + 1);
          // Con varias tarjetas se sabe lo que usa el motor en total, no cuánto en cada una.
          const own = gpus.length === 1 ? (engine?.vramBytes ?? null) : null;
          return (
            <Device key={gpu.index} title={title} name={gpu.name} icon={Gpu}>
              <Room
                title={title}
                used={gpu.memoryUsedBytes}
                total={gpu.memoryTotalBytes}
                parts={sharedBy(gpu.memoryUsedBytes, own, t)}
              />
            </Device>
          );
        })}
        {gpus.length === 0 && (
          <Device title={t.gpu} icon={Gpu}>
            <p className="law-room__free">
              <Missing reading={{ value: null, reason: live.gpusReason }} />
            </p>
          </Device>
        )}
        {gpus.length > 1 && engine !== null && (
          <Device title={t.engine} icon={Gpu}>
            <dl className="law-room__parts">
              <PartRow part={{ id: "engine", label: t.engineGpuMemory, reading: engine.vramBytes }} />
            </dl>
          </Device>
        )}
        <Device title={t.memory} icon={MemoryStick}>
          <Room
            title={t.memory}
            used={ram.usedBytes}
            total={ram.totalBytes}
            parts={sharedBy(ram.usedBytes, engine?.ramBytes ?? null, t)}
          />
        </Device>
        {disks.map((disk) => (
          <DiskRoom key={disk.mount} disk={disk} />
        ))}
      </div>
      <div className="law-card__more">
        <MakeRoom shortage={null} moves={moves} format={formatGiB} />
      </div>
    </Card>
  );
}
