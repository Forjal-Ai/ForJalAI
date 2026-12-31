/**
 * Perfiles conocidos de todos los almacenes (uno por motor) con nombres en
 * llano (T1.8): modelo legible (etiqueta del catálogo de Strata o nombre del
 * archivo de Basalt), contexto y versión del motor de la instalación que usa
 * cada perfil. Lo comparten «Tu motor», el supervisor y la sección
 * «Perfiles» de Avanzado, para que un perfil se llame igual en todas partes
 * y sin redundancia («Inkling-2-Mini GSQ-RCO-IQ3_S (Strata 0.2.29)», nunca
 * «Strata · Strata 0.2.29 · …»).
 *
 * Solo lectura: listas de perfiles, escaneo de instalaciones y catálogo
 * documentado de Strata (local, sin red). Se releen cuando cambian los
 * perfiles (`onProfilesChanged`).
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  describeRejection,
  onProfilesChanged,
  profileOrigin,
  profilesList,
  profilesUnreadable,
  type EngineProfileDto,
  type Listed,
  type ProfileOriginDto,
  type StoredProfileDto,
  type UnreadableProfileDto,
} from "../../lib/profiles";
import {
  llamaProfilesList,
  type LlamaProfileDto,
  type LlamaProfileEnvelopeDto,
} from "../../lib/llamaService";
import {
  strataProfilesList,
  type StrataProfileDto,
  type StrataProfileEnvelopeDto,
} from "../../lib/strataService";
import {
  engineInstallationsScan,
  type EngineInstallationDto,
} from "../../lib/engineInstallations";
import { strataModelCatalog, type StrataCatalogRowDto } from "../../lib/strataModels";
import {
  basaltModelLabel,
  basaltProfileVersion,
  ggufModelLabel,
  strataCatalogLabel,
  strataProfileVersion,
} from "../../lib/engineDisplay";
import type { LastLaunchEngine } from "../../lib/lastLaunch";
import { useMounted } from "./guided/useMounted";
import { useI18n } from "../../i18n/I18nProvider";

/** Perfil conocido en alguno de los almacenes. */
export interface KnownProfile {
  engine: LastLaunchEngine;
  id: string;
  name: string;
  /** Modelo del perfil, legible (sin rutas; etiqueta del catálogo de
   *  Strata cuando existe). */
  model: string;
  /** Etiqueta del catálogo documentado (solo Strata; `null` = sin fila). */
  catalogLabel: string | null;
  /** Versión del motor de la instalación que usa el perfil (`null` = no
   *  se sabe). */
  engineVersion: string | null;
  /** Contexto máximo del perfil, en tokens; `null` = lo decide el motor. */
  contextTokens: number | null;
  createdAtMs: number;
  /** Creado por la app o con un motor o un modelo ajenos. */
  origin: ProfileOriginDto;
  /** El perfil tal cual lo guarda su almacén (para el detalle). */
  basalt: EngineProfileDto | null;
  strata: StrataProfileDto | null;
  llama: LlamaProfileDto | null;
}

function knownProfiles(
  basalt: Listed<StoredProfileDto>[] | null,
  strata: Listed<StrataProfileEnvelopeDto>[] | null,
  llama: Listed<LlamaProfileEnvelopeDto>[] | null,
  strataRows: StrataCatalogRowDto[] | null,
  installations: EngineInstallationDto[] | null,
): KnownProfile[] {
  return [
    ...(basalt ?? []).map(
      (stored): KnownProfile => ({
        engine: "basalt",
        id: stored.profile.id,
        name: stored.profile.name,
        model: basaltModelLabel(stored.profile.modelPath),
        catalogLabel: null,
        engineVersion: basaltProfileVersion(installations, stored.profile.exePath),
        contextTokens: stored.profile.maxContext,
        createdAtMs: stored.createdAtMs,
        origin: profileOrigin(stored),
        basalt: stored.profile,
        strata: null,
        llama: null,
      }),
    ),
    ...(strata ?? []).map((envelope): KnownProfile => {
      const catalogLabel = strataCatalogLabel(
        strataRows,
        envelope.profile.family,
        envelope.profile.model,
      );
      return {
        engine: "strata",
        id: envelope.profile.id,
        name: envelope.profile.name,
        model: catalogLabel ?? envelope.profile.model,
        catalogLabel,
        engineVersion: strataProfileVersion(installations, envelope.profile.installRoot),
        contextTokens: envelope.profile.contextTokens,
        createdAtMs: envelope.createdAtMs,
        origin: profileOrigin(envelope),
        basalt: null,
        strata: envelope.profile,
        llama: null,
      };
    }),
    ...(llama ?? []).map((envelope): KnownProfile => {
      const context = envelope.profile.tuning?.maxContext;
      return {
        engine: "llama-cpp",
        id: envelope.profile.id,
        name: envelope.profile.name,
        model: ggufModelLabel(envelope.profile.modelPath),
        catalogLabel: null,
        // ForJalAI no lo instaló: no sabe qué versión es.
        engineVersion: null,
        contextTokens: typeof context === "number" ? context : null,
        createdAtMs: envelope.createdAtMs,
        origin: profileOrigin(envelope),
        basalt: null,
        strata: null,
        llama: envelope.profile,
      };
    }),
  ];
}

export function useKnownProfiles(enabled: boolean) {
  const mounted = useMounted();
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  const [basaltProfiles, setBasaltProfiles] = useState<Listed<StoredProfileDto>[] | null>(null);
  const [strataProfiles, setStrataProfiles] = useState<Listed<StrataProfileEnvelopeDto>[] | null>(null);
  const [llamaProfiles, setLlamaProfiles] = useState<Listed<LlamaProfileEnvelopeDto>[] | null>(null);
  const [basaltError, setBasaltError] = useState<string | null>(null);
  const [strataError, setStrataError] = useState<string | null>(null);
  const [llamaError, setLlamaError] = useState<string | null>(null);
  const [unreadable, setUnreadable] = useState<readonly UnreadableProfileDto[]>([]);
  /** La primera lectura de los almacenes terminó (bien o mal). */
  const [settled, setSettled] = useState(false);

  const loadProfiles = useCallback(async () => {
    // Antes que las listas: quien no encuentre en ellas un perfil tiene que
    // saber si falta o si no se pudo leer.
    try {
      const list = await profilesUnreadable();
      if (mounted.current) setUnreadable(list);
    } catch {
      // Sin saberlo no se afirma nada.
    }
    try {
      const list = await profilesList();
      if (mounted.current) {
        setBasaltProfiles(list);
        setBasaltError(null);
      }
    } catch (rejection) {
      // Sin lista legible: se declara, nunca se adivina.
      if (mounted.current) setBasaltError(describeRejection(rejection, i18nRef.current));
    }
    try {
      const list = await strataProfilesList();
      if (mounted.current) {
        setStrataProfiles(list);
        setStrataError(null);
      }
    } catch (rejection) {
      if (mounted.current) setStrataError(describeRejection(rejection, i18nRef.current));
    }
    try {
      const list = await llamaProfilesList();
      if (mounted.current) {
        setLlamaProfiles(list);
        setLlamaError(null);
      }
    } catch (rejection) {
      if (mounted.current) setLlamaError(describeRejection(rejection, i18nRef.current));
    }
    if (mounted.current) setSettled(true);
  }, [mounted]);

  // Instalaciones (solo lectura): la versión del motor de cada perfil. Se
  // releen con los perfiles (un perfil nuevo puede usar otra instalación).
  const [installations, setInstallations] = useState<EngineInstallationDto[] | null>(null);
  const loadInstallations = useCallback(async () => {
    try {
      const report = await engineInstallationsScan([]);
      if (mounted.current) setInstallations(report.installations);
    } catch {
      // Sin escaneo: la versión queda sin declarar.
    }
  }, [mounted]);

  useEffect(() => {
    if (!enabled) return;
    void loadProfiles();
    void loadInstallations();
    return onProfilesChanged(() => {
      void loadProfiles();
      void loadInstallations();
    });
  }, [enabled, loadProfiles, loadInstallations]);

  // Catálogo documentado de Strata (local, sin red; `refresh = false`
  // reutiliza los hechos del equipo ya leídos): solo si hay perfiles de
  // Strata, una vez por montaje.
  const [strataRows, setStrataRows] = useState<StrataCatalogRowDto[] | null>(null);
  const strataCatalogRequested = useRef(false);
  const hasStrataProfiles = (strataProfiles?.length ?? 0) > 0;
  useEffect(() => {
    if (!enabled || !hasStrataProfiles || strataCatalogRequested.current) return;
    strataCatalogRequested.current = true;
    void (async () => {
      try {
        const report = await strataModelCatalog(false);
        if (mounted.current) setStrataRows(report.rows);
      } catch {
        // Sin catálogo: se muestra el identificador del modelo tal cual.
      }
    })();
  }, [enabled, hasStrataProfiles, mounted]);

  const profiles = useMemo(
    () => knownProfiles(basaltProfiles, strataProfiles, llamaProfiles, strataRows, installations),
    [basaltProfiles, strataProfiles, llamaProfiles, strataRows, installations],
  );

  return {
    basaltProfiles,
    strataProfiles,
    llamaProfiles,
    /** Por qué no se pudo leer cada lista (`null` = se leyó). */
    errors: { basalt: basaltError, strata: strataError, "llama-cpp": llamaError } satisfies Record<
      LastLaunchEngine,
      string | null
    >,
    /** Qué listas se han leído ya. Un almacén dañado no estropea lo de los
     *  demás. */
    loaded: {
      basalt: basaltProfiles !== null,
      strata: strataProfiles !== null,
      "llama-cpp": llamaProfiles !== null,
    } satisfies Record<LastLaunchEngine, boolean>,
    settled,
    profiles,
    /** Guardados, pero dañados u ocupados: no están en `profiles`. */
    unreadable,
    strataRows,
    reload: loadProfiles,
  };
}
