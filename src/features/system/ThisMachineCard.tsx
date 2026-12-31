/**
 * Tarjeta «Este equipo» (T1.4B): hechos reales del equipo, solo lectura.
 *
 * Una lectura BAJO DEMANDA del sistema (comando `system_facts_get`): SO,
 * CPU, RAM, disco y GPUs (NVML de carga dinámica en Windows/Linux). Sin
 * bucles, sin histórico, sin métricas: lo que se muestra es el instante del
 * sondeo (con su fecha) y el botón «Volver a detectar» sondea de nuevo.
 *
 * Honestidad (espejo del backend):
 * - **Modo sencillo = UNA frase resumen sin jerga** (y nada más, salvo el
 *   botón y la fecha): ni siglas técnicas, ni unidades crudas, ni avisos del
 *   sondeo. Lo que no se puede afirmar se declara en la propia frase.
 * - **Modo avanzado**: el detalle completo (GiB con un decimal, núcleos,
 *   compute capability, driver, API CUDA, bus PCI) con cada dato no
 *   disponible declarado con su motivo (`unknownReason`/`probeNotes`). Lo
 *   que está libre no: lo dice «Cuánto sitio queda», y al momento (T16).
 * - Un fallo parcial (p. ej. sin driver NVIDIA) NO bloquea la tarjeta: los
 *   campos afectados dicen «no disponible» y el motivo se declara.
 * - La detección de GPUs no concluyente se declara: «no hay GPU» solo se
 *   afirma si la detección concluyó.
 */

import { formatDateTime } from "../../lib/format";
import { useCallback, useEffect, useState } from "react";
import { CircleAlert, RefreshCw } from "lucide-react";
import { Button, Card } from "../../components";
import { usePreferences } from "../../lib/preferences";
import { isTauriRuntime } from "../../lib/engine";
import {
  SYSTEM_OS_LABEL,
  formatCores,
  formatGiB,
  gpuDisplayName,
  simpleMachineSentence,
  systemFactsGet,
  type CachedSystemFactsDto,
  type GpuFactsDto,
} from "../../lib/systemFacts";
import { useI18n } from "../../i18n/I18nProvider";
import { errorText } from "../../lib/contractError";
import { uiText } from "../../lib/uiText";

/** Fila «dato: valor» del modo avanzado, con el detalle declarado. */
function FactRow({
  label,
  value,
  detail,
}: {
  label: string;
  value: string;
  detail?: string | null;
}) {
  return (
    <div className="law-engine__status-item">
      <dt>{label}</dt>
      <dd>
        {value}
        {detail != null && detail !== "" && (
          <span className="law-engine__warning-detail">{detail}</span>
        )}
      </dd>
    </div>
  );
}

/** Una GPU detectada en el modo avanzado: nombre + memoria + detalle
 *  técnico con los motivos desconocidos declarados. */
function GpuRow({ gpu }: { gpu: GpuFactsDto }) {
  const i18n = useI18n();
  const t = i18n.t.engines;
  const memory =
    gpu.memoryKind === "unified"
      ? t.unifiedMemory(formatGiB(gpu.memoryTotalBytes, i18n))
      : t.vram(formatGiB(gpu.memoryTotalBytes, i18n));
  // Cada uno trae ya su « · » delante.
  const details = [
    memory,
    gpu.computeCapability === null ? "" : t.computeCapability(gpu.computeCapability),
    gpu.architecture === null ? "" : t.architecture(gpu.architecture),
    gpu.driverVersion === null ? "" : t.driver(gpu.driverVersion),
    gpu.cudaDriverApi === null ? "" : t.cudaApi(gpu.cudaDriverApi),
    gpu.pciBus === null ? "" : t.pciBus(gpu.pciBus),
    gpu.unknownReason == null ? "" : ` · ${uiText(gpu.unknownReason, i18n)}`,
  ];
  return (
    <div className="law-engine__status-item">
      <dt>GPU {gpu.index}</dt>
      <dd>
        {gpuDisplayName(gpu, i18n)}
        <span className="law-engine__warning-detail">{details.join("")}</span>
      </dd>
    </div>
  );
}

export function ThisMachineCard() {
  const { userMode } = usePreferences();
  const advanced = userMode === "advanced";
  const desktopRuntime = isTauriRuntime();
  const i18n = useI18n();
  const t = i18n.t.engines;
  const na = i18n.t.common.notAvailable;

  const [cached, setCached] = useState<CachedSystemFactsDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Al montar: una lectura de ahora. La que conserva el backend es para decidir, y con
  // un motor en marcha no lleva la memoria libre de ahora. Sin bucles ni sondeo
  // periódico.
  useEffect(() => {
    if (!desktopRuntime) return;
    let active = true;
    setLoading(true);
    systemFactsGet(true)
      .then((result) => {
        if (active) {
          setCached(result);
          setError(null);
        }
      })
      .catch((reason: unknown) => {
        if (active) {
          setError(errorText(reason, i18n));
        }
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [desktopRuntime]);

  const redetect = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setCached(await systemFactsGet(true));
    } catch (reason) {
      setError(errorText(reason, i18n));
    } finally {
      setLoading(false);
    }
  }, []);

  const facts = cached?.facts ?? null;

  return (
    <Card
      className="law-engine__this-machine"
      title={t.machineTitle}
      description={
        <>
          {t.machineDescription}
          {cached !== null && (
            <span className="law-machine__when">
              {t.lastDetection(formatDateTime(cached.probedAtMs, i18n.language))}
            </span>
          )}
        </>
      }
      actions={
        desktopRuntime ? (
          <Button
            variant="secondary"
            size="sm"
            disabled={loading}
            onClick={() => void redetect()}
          >
            <RefreshCw size={14} aria-hidden="true" />
            {loading ? t.detecting : t.redetect}
          </Button>
        ) : undefined
      }
    >
      {!desktopRuntime && (
        <p className="law-engine__hint">{t.machineDesktopOnly}</p>
      )}

      {error !== null && (
        <p className="law-engine__error" role="alert">
          <CircleAlert size={14} aria-hidden="true" />
          {t.probeFailed(error)}
        </p>
      )}

      {desktopRuntime && cached === null && error === null && (
        <p className="law-engine__hint">
          {loading ? t.probing : t.notProbed}
        </p>
      )}

      {cached !== null && facts !== null && (
        <>
          {advanced ? (
            <>
              <dl className="law-engine__status">
                <FactRow
                  label={t.os}
                  value={
                    facts.osName === null
                      ? na
                      : [facts.osName, facts.osVersion ?? t.osVersionNA].join(" ")
                  }
                  detail={
                    // Solo si no se llama igual: «Windows · catálogo: Windows» no dice nada.
                    facts.os === null || SYSTEM_OS_LABEL[facts.os] === facts.osName
                      ? null
                      : t.osCatalog(SYSTEM_OS_LABEL[facts.os])
                  }
                />
                <FactRow
                  label="CPU"
                  value={facts.cpuModel ?? t.cpuModelNA}
                  detail={formatCores(facts, i18n)}
                />
                <FactRow
                  label="RAM"
                  value={t.ramTotal(formatGiB(facts.ramTotalBytes, i18n))}
                  detail={
                    facts.ramSlots === null ? null : t.ramSlots(facts.ramSlots.modules, facts.ramSlots.empty)
                  }
                />
                {facts.gpus.map((gpu) => (
                  <GpuRow key={`${gpu.index}-${gpu.vendor}`} gpu={gpu} />
                ))}
                {facts.gpus.length === 0 && (
                  <FactRow
                    label="GPU"
                    value={t.noGpuDetected}
                    detail={facts.nvidiaDetectionConclusive ? t.conclusive : t.notConclusive}
                  />
                )}
              </dl>

              {/* Los avisos del sondeo (limitaciones y fallos parciales)
                  son detalle técnico: SOLO modo avanzado. */}
              {facts.probeNotes.length > 0 && (
                <div className="law-engine__warnings">
                  <p className="law-machine__notes">{t.probeNotes(facts.probeNotes.length)}</p>
                  <ul>
                    {facts.probeNotes.map((note, index) => (
                      <li key={index}>
                        <CircleAlert size={12} aria-hidden="true" />
                        <span>{uiText(note, i18n)}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}

              {!facts.nvidiaDetectionConclusive && facts.gpus.length === 0 && (
                <p className="law-engine__hint">{t.noGpuClaim}</p>
              )}
            </>
          ) : (
            /* Modo sencillo: UNA frase resumen sin jerga. Ni filas, ni
               unidades técnicas, ni avisos del sondeo (todo eso vive en
               modo avanzado). */
            <p className="law-machine__sentence">{simpleMachineSentence(facts, i18n)}</p>
          )}
          {facts.ramSlots?.modules === 1 && facts.ramSlots.empty > 0 && (
            <p className="law-engine__hint">{t.oneRamModule}</p>
          )}
        </>
      )}
    </Card>
  );
}