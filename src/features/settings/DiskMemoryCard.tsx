/**
 * «Memoria en disco» (T12, segunda parte): encenderla o apagarla, lo que ocupa, hasta cuánto y
 * «Vaciar». Lo guardado se puede volver a hacer releyendo, así que nada pide confirmación.
 */
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { Trash2 } from "lucide-react";
import { Button, Card, Toggle } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { numberFormat } from "../../i18n/format";
import {
  diskMemoryClear,
  diskMemoryLimit,
  diskMemoryStatus,
  formatKept,
  formatMax,
  type DiskMemoryDto,
} from "../../lib/diskMemory";
import { supervisorSupported } from "../../lib/supervisor";
import "./disk-memory.css";

/** Con lo que se enciende si no se había elegido otra cosa. */
const USUAL_GB = 10;

export function DiskMemoryCard() {
  const { t: all, language } = useI18n();
  const t = all.settings.diskMemory;
  const [memory, setMemory] = useState<DiskMemoryDto | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const hintId = useId();
  /** Lo último elegido: al apagarla y encenderla, vuelve. */
  const chosen = useRef(USUAL_GB);

  const take = useCallback((next: DiskMemoryDto) => {
    if (next.maxGb > 0) chosen.current = next.maxGb;
    setMemory(next);
  }, []);

  useEffect(() => {
    if (!supervisorSupported()) return;
    let active = true;
    diskMemoryStatus().then(
      (now) => active && take(now),
      () => active && setProblem(t.unreadable),
    );
    return () => {
      active = false;
    };
    // Solo al entrar: con otro idioma no cambia lo que ocupa.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [take]);

  const change = async (work: () => Promise<DiskMemoryDto>): Promise<void> => {
    setBusy(true);
    setProblem(null);
    try {
      take(await work());
    } catch {
      setProblem(t.failed);
    } finally {
      setBusy(false);
    }
  };

  const isOn = memory !== null && memory.maxGb > 0;
  const used = memory === null ? 0 : memory.bytes;
  const max = memory === null ? 0 : memory.maxGb * 1e9;
  const nothing = memory !== null && memory.bytes === 0 && memory.strataBytes === 0;
  const notices =
    memory === null
      ? []
      : [
          // Strata, con Inkling, guarda las suyas por su cuenta.
          isOn && memory.otherEngine && memory.strataBytes === 0 ? t.otherEngine : null,
          isOn && memory.diskIsFull ? t.diskIsFull : null,
          isOn && !memory.diskIsFull && memory.enoughToday ? t.enoughToday : null,
          memory.strataBytes > 0 ? t.strata(formatKept(memory.strataBytes, language)) : null,
        ].filter((notice) => notice !== null);

  return (
    <Card title={t.title}>
      <Toggle
        checked={isOn}
        disabled={memory === null || busy}
        onChange={(on) => void change(() => diskMemoryLimit(on ? chosen.current : 0))}
        label={t.on}
        description={t.hint}
      />
      {memory !== null && (isOn || !nothing) && (
        <div className="law-disk-memory">
          {isOn && (
            <div className="law-disk-memory__use">
              <div
                className="law-disk-memory__bar"
                role="meter"
                aria-label={t.title}
                aria-valuemin={0}
                aria-valuemax={max}
                aria-valuenow={Math.min(used, max)}
                aria-valuetext={t.used(formatKept(used, language), formatMax(memory.maxGb))}
              >
                <span style={{ width: `${((Math.min(used, max) / max) * 100).toFixed(1)}%` }} />
              </div>
              <p>
                {memory.conversations === 0
                  ? t.empty
                  : `${t.used(formatKept(used, language), formatMax(memory.maxGb))} · ${t.count(
                      memory.conversations,
                      numberFormat(language).format(memory.conversations),
                    )}`}
              </p>
            </div>
          )}
          <div className="law-disk-memory__controls">
            {isOn && (
              <label className="law-disk-memory__max">
                {t.max}
                <select
                  className="law-select__control"
                  value={String(memory.maxGb)}
                  disabled={busy}
                  onChange={(event) => {
                    const gb = Number(event.target.value);
                    void change(() => diskMemoryLimit(gb));
                  }}
                >
                  {memory.choicesGb
                    .filter((gb) => gb > 0)
                    .map((gb) => (
                      <option key={gb} value={String(gb)}>
                        {formatMax(gb)}
                      </option>
                    ))}
                </select>
              </label>
            )}
            <Button
              size="sm"
              icon={<Trash2 size={14} aria-hidden="true" />}
              disabled={busy || nothing}
              aria-describedby={hintId}
              onClick={() => void change(diskMemoryClear)}
            >
              {t.clear}
            </Button>
          </div>
          {!nothing && (
            <p id={hintId} className="law-disk-memory__hint">
              {t.clearHint}
            </p>
          )}
          {notices.map((notice) => (
            <p key={notice} className="law-disk-memory__notice" role="note">
              {notice}
            </p>
          ))}
        </div>
      )}
      {problem !== null && (
        <p className="law-disk-memory__problem" role="alert">
          {problem}
        </p>
      )}
    </Card>
  );
}
