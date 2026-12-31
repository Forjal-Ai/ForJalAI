/**
 * Indicador discreto del menú: hay una descarga (o una instalación a medias)
 * y se puede ir a verla desde cualquier página. Dice la fase de AHORA:
 * descargando, instalando, configurando, arrancando o listo. En reposo no
 * pinta nada.
 */

import { CircleAlert, CircleCheck, Download } from "lucide-react";
import { Tooltip } from "../../components";
import { useI18n } from "../../i18n/I18nProvider";
import { usePreferences } from "../../lib/preferences";
import type { DownloadStage } from "../../lib/installAndStart";
import {
  activeDownloadPercent,
  activeDownloadStage,
  downloadName,
} from "../../lib/modelDownloads";
import { useDownloads } from "./DownloadsProvider";
import "./downloads.css";

export interface DownloadIndicatorProps {
  collapsed: boolean;
  onOpen: () => void;
}

export function DownloadIndicator({ collapsed, onOpen }: DownloadIndicatorProps) {
  const { active, last, candidate, flow } = useDownloads();
  const i18n = useI18n();
  const t = i18n.t.downloads.indicator;
  const simple = usePreferences().userMode !== "advanced";

  let text: string;
  let Icon = Download;
  let percent: number | null = null;
  let subject: { modelName: string; label: string; vision?: boolean };
  // Con el recorrido en marcha manda SU paso: la última lectura de la descarga
  // puede llegar tarde y no describe lo que se hace después.
  const step =
    candidate !== null &&
    flow.phase === "running" &&
    (active === null || active.target.variantId === candidate.variantId)
      ? (flow.steps.find((s) => s.status === "running")?.id ?? null)
      : null;
  if (active !== null || step !== null) {
    let stage: DownloadStage | "starting";
    if (step === "engine") stage = "installing";
    else if (step === "configure") stage = "configuring";
    else if (step === "start") stage = "starting";
    else stage = active === null ? "downloading" : activeDownloadStage(active);
    if (stage === "downloading" && active !== null) percent = activeDownloadPercent(active);
    text =
      stage !== "downloading"
        ? t[stage]
        : percent === null
          ? t.downloadingNoPercent
          : t.downloading(percent);
    subject = active?.target ?? candidate!;
  } else if (candidate !== null) {
    subject = candidate;
    if (flow.phase === "ready") {
      Icon = CircleCheck;
      text = t.ready;
    } else if (flow.phase === "running") {
      text = t.installing;
    } else {
      Icon = CircleAlert;
      text = t.continue;
    }
  } else if (
    last !== null &&
    last.outcome !== "cancelled" &&
    // Con lo que hace ver a un modelo no queda nada que hacer.
    !(last.outcome === "completed" && last.target.vision === true)
  ) {
    subject = last.target;
    const completed = last.outcome === "completed";
    Icon = completed ? CircleCheck : CircleAlert;
    text = completed ? t.continue : t.failed;
  } else {
    return null;
  }

  const label = t.open(text, downloadName(subject, simple, i18n));
  const button = (
    <button
      type="button"
      className="law-nav-item law-download-indicator"
      aria-label={label}
      onClick={onOpen}
    >
      <Icon size={18} className="law-nav-item__icon" aria-hidden="true" />
      <span className="law-nav-item__label">{text}</span>
      {percent !== null && (
        <span className="law-download-indicator__track" aria-hidden="true">
          <span style={{ width: `${percent}%` }} />
        </span>
      )}
    </button>
  );
  return (
    <li>
      {collapsed ? (
        <Tooltip content={label} placement="right">
          {button}
        </Tooltip>
      ) : (
        button
      )}
    </li>
  );
}
