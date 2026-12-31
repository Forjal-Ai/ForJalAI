/**
 * Modelos cargados (Avanzado · Supervisor y diagnóstico): datos verificados
 * de la última comprobación, leídos de la API del motor gestionado o del
 * Basalt externo. Extraída tal cual de Engine Studio (T1.8).
 */

import { useState } from "react";
import { Badge, Card, EmptyState, Select, Table, type TableColumn } from "../../components";
import { deriveEngineUiState, formatTokens, type EngineModelDto } from "../../lib/engine";
import { useEngineStatus } from "../../lib/engineStatus";
import { useManagedEngineStatus } from "../../lib/managedEngineStatus";
import { usePreferences } from "../../lib/preferences";
import { useI18n } from "../../i18n/I18nProvider";
import type { I18n } from "../../i18n";

function modelColumns(i18n: I18n): TableColumn<EngineModelDto>[] {
  const t = i18n.t.engines;
  const na = i18n.t.common.notAvailable;
  return [
    { key: "id", header: t.colModel, render: (m) => m.id },
    { key: "status", header: t.colDeclaredState, render: (m) => m.status ?? na },
    {
      key: "asleep",
      header: t.colAsleep,
      render: (m) => (m.asleep === null ? na : m.asleep ? t.yes : i18n.t.common.no),
    },
    {
      key: "context",
      header: t.colContext,
      align: "right",
      render: (m) => formatTokens(m.contextTokens, i18n),
    },
    { key: "owner", header: t.colOwner, render: (m) => m.ownedBy ?? t.notDeclared },
  ];
}

export function LoadedModelsCard() {
  const { enginePort } = usePreferences();
  const { result, checking, runtimeAvailable } = useEngineStatus();
  const managed = useManagedEngineStatus();
  const i18n = useI18n();
  const t = i18n.t.engines;
  const [sourceOverride, setSourceOverride] = useState<"managed" | "external" | null>(null);
  const state = deriveEngineUiState({ port: enginePort, runtimeAvailable, checking, result });

  /* Fuentes de modelos verificadas (Fase 2.1E.3A): un servicio solo es
   * fuente si el backend lo comprobó de verdad. El gestionado exige además
   * posesión del puerto + identidad (serviceVerified). */
  const managedModels = managed.result?.models ?? [];
  const managedAvailable =
    managed.result !== null && managed.result.present && managed.result.serviceVerified;
  const externalAvailable = state === "apiAccessible";
  const sourceOptions: { value: "managed" | "external"; label: string }[] = [
    ...(managedAvailable
      ? [{ value: "managed" as const, label: t.sourceManaged }]
      : []),
    ...(externalAvailable
      ? [{ value: "external" as const, label: t.sourceExternal }]
      : []),
  ];
  const activeSource: "managed" | "external" =
    sourceOverride !== null && sourceOptions.some((s) => s.value === sourceOverride)
      ? sourceOverride
      : sourceOptions[0]?.value ?? "managed";
  const activeSourceAvailable =
    activeSource === "managed" ? managedAvailable : externalAvailable;
  const sourceModels = activeSource === "managed" ? managedModels : result?.models ?? [];

  return (
    <Card
      className="law-engine__models"
      title={t.loadedTitle}
      description={t.loadedDescription}
      actions={
        activeSourceAvailable && (
          <Badge variant={activeSource === "managed" ? "accent" : "neutral"}>
            {activeSource === "managed" ? t.badgeManaged : t.badgeExternal} ·{" "}
            {t.modelCount(sourceModels.length)}
          </Badge>
        )
      }
    >
      {sourceOptions.length > 1 && (
        <div className="law-engine__field" style={{ maxWidth: 320, marginBottom: 12 }}>
          <Select
            label={t.sourceLabel}
            options={sourceOptions}
            value={activeSource}
            onValueChange={(value) =>
              setSourceOverride(value === "managed" ? "managed" : "external")
            }
          />
          <span className="law-engine__hint">{t.sourceHint}</span>
        </div>
      )}
      {activeSourceAvailable ? (
        <Table
          columns={modelColumns(i18n)}
          rows={sourceModels}
          rowKey={(m) => m.id}
          emptyState={
            activeSource === "managed" ? (
              <EmptyState title={t.emptyManagedTitle} description={t.emptyManagedDescription} />
            ) : (
              <EmptyState title={t.emptyExternalTitle} description={t.emptyExternalDescription} />
            )
          }
        />
      ) : (
        <EmptyState title={t.unavailableTitle} description={t.unavailableDescription} />
      )}
    </Card>
  );
}
