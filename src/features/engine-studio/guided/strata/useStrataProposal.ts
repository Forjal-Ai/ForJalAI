/**
 * Asistente — rama Strata, paso 3: propuesta local SOLO con lo documentado
 * (decisión 73): nombre, contexto y puerto editables en avanzado, elección
 * de tarjetas (anulación explícita de la recomendación del plan).
 */

import { useCallback, useEffect, useMemo, useState } from "react";
import type { EngineInstallationDto } from "../../../../lib/engineInstallations";
import {
  STRATA_DEFAULT_CONTEXT_TOKENS,
  STRATA_DEFAULT_PORT,
  buildStrataProposal,
  presentFit,
  type GuidedEngineId,
  type StrataCardsOverride,
} from "../../../../lib/strataGuided";
import type { StrataModelChoice } from "../labels";
import { useI18n } from "../../../../i18n/I18nProvider";

export interface StrataProposalInput {
  engineId: GuidedEngineId | null;
  strataInstallation: EngineInstallationDto | null;
  strataChoice: StrataModelChoice | null;
  installRoot: string | null;
  /** Claves cuyo cambio descarta la propuesta anterior. */
  exePath: string | null;
  modelPath: string | null;
  strataKey: string | null;
}

export function useStrataProposal({
  engineId,
  strataInstallation,
  strataChoice,
  installRoot,
  exePath,
  modelPath,
  strataKey,
}: StrataProposalInput) {
  const i18n = useI18n();
  const [profileName, setProfileName] = useState<string | null>(null);
  const [contextTokens, setContextTokens] = useState<number>(STRATA_DEFAULT_CONTEXT_TOKENS);
  const [port, setPort] = useState<number>(STRATA_DEFAULT_PORT);
  const [cardsOverride, setCardsOverride] = useState<StrataCardsOverride>(null);

  // Al cambiar la instalación o el modelo la propuesta vuelve a sus
  // valores prudentes; la elección de tarjetas vuelve a la recomendación del
  // plan (un plan distinto merece su propia recomendación).
  useEffect(() => {
    setProfileName(null);
    setContextTokens(STRATA_DEFAULT_CONTEXT_TOKENS);
    setPort(STRATA_DEFAULT_PORT);
    setCardsOverride(null);
  }, [exePath, modelPath, engineId, strataKey]);

  /** Nombre de perfil propuesto: legible, con la versión de la instalación
   *  si la hay (nunca se inventa una versión). */
  const defaultName = useCallback(
    (modelLabel: string): string => {
      const version = strataInstallation?.version ?? null;
      return version !== null ? `Strata ${version} · ${modelLabel}` : `Strata · ${modelLabel}`;
    },
    [strataInstallation],
  );

  /** Nombre de perfil propuesto (editable en avanzado). */
  const proposedName =
    strataChoice !== null && strataChoice.row !== null
      ? (profileName ?? defaultName(strataChoice.row.label))
      : null;

  const proposal = useMemo(() => {
    if (engineId !== "strata" || strataChoice === null || strataChoice.row === null) {
      return null;
    }
    if (installRoot === null || proposedName === null) return null;
    const fit = presentFit(strataChoice.row);
    return buildStrataProposal({
      profileName: proposedName,
      modelLabel: strataChoice.row.label,
      modelEvidence: strataChoice.row.source,
      fitVerdict: fit.verdict,
      fitDetail: fit.detail,
      contextTokens,
      port,
      cardPlan: strataChoice.row.cardPlan,
      cardsOverride,
    }, i18n);
  }, [engineId, strataChoice, installRoot, proposedName, contextTokens, port, cardsOverride, i18n]);

  return {
    profileName,
    setProfileName,
    contextTokens,
    setContextTokens,
    port,
    setPort,
    cardsOverride,
    setCardsOverride,
    defaultName,
    proposedName,
    proposal,
  };
}

export type StrataProposalState = ReturnType<typeof useStrataProposal>;
