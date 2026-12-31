/**
 * Estado llano de cada motor que ForJalAI sabe usar (lo pinta `EnginePanel`),
 * calculado SOLO con datos reales:
 *
 * - instalaciones hechas por la app (`engine_installations_scan`, solo
 *   lectura). T6 (1b): las ajenas no cuentan; solo se usan desde un perfil
 *   externo;
 * - dependencias de la instalación representativa
 *   (`engine_installation_dependencies`);
 * - catálogo conservado (`engine_catalog_get`), también de otras veces. Si
 *   nunca se consultó, o hace horas (`outdated`), se consulta la fuente
 *   oficial UNA vez por montaje (`engine_catalog_refresh`, que respeta su
 *   espera mínima); mientras, se enseña lo que ya se sabía;
 * - compatibilidad con este equipo (`engine_compatibility`, sin red).
 *
 * Lo que hay instalado se enseña en cuanto se sabe, sin esperar a Internet: la
 * consulta a la fuente oficial va detrás, la de todos a la vez, y cada motor se
 * completa cuando contesta la suya.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { isTauriRuntime } from "../../lib/engine";
import { enginesList, type EngineDefinitionDto } from "../../lib/engineRegistry";
import {
  engineInstallationsScan,
  type DiscoveryWarningDto,
  type EngineInstallationDto,
} from "../../lib/engineInstallations";
import {
  compareReleaseVersions,
  engineCompatibility,
  engineInstallationDependencies,
  newestInstallableAnyway,
  newestRecommendedRelease,
  type InstallationDependencyReportDto,
} from "../../lib/engineCompatibility";
import {
  engineCatalogGet,
  engineCatalogRefresh,
  type CatalogReportDto,
} from "../../lib/engineCatalog";
import {
  engineIncompatibility,
  engineRowState,
  missingComponentGuidance,
  primaryInstallation,
  type EngineIncompatibility,
  type EngineRowState,
} from "../../lib/engineOverview";
import type { UiTextDto } from "../../lib/uiText";
import { useMounted } from "./guided/useMounted";
import { errorText } from "../../lib/contractError";
import { useI18n } from "../../i18n/I18nProvider";

export interface EngineRow {
  engine: EngineDefinitionDto;
  /** La que representa al motor: la versión más nueva utilizable. */
  installation: EngineInstallationDto | null;
  /** Todas las hechas por la app, también las que perdieron su ejecutable
   *  (para poder desinstalarlas); la más nueva, primero. */
  installations: EngineInstallationDto[];
  dependencies: InstallationDependencyReportDto | null;
  /** Versión recomendada para este equipo; `null` = ninguna o sin datos. */
  recommendedVersion: string | null;
  state: EngineRowState;
  /** Motivo de incompatibilidad (también si está instalado: se pudo
   *  instalar «de todos modos»); `null` = no se afirma nada. La frase la
   *  pone la interfaz en su idioma (`incompatibilityText`). */
  incompatibility: EngineIncompatibility | null;
  /** T6 (1c) — Versión que se puede instalar «de todos modos» (lo decide
   *  Rust) y lo que ocupa su descarga; `null` = ninguna. */
  installAnyway: { version: string; sizeBytes: number | null } | null;
  /** Sin versión que ofrecer porque falta un componente que pone el usuario:
   *  qué instalar. `null` = no es ese el motivo. */
  missingComponent: UiTextDto | null;
  /** No se pudo saber qué versión ofrecer (catálogo o compatibilidad). */
  offerUnknown: boolean;
  /** Por qué no se pudo, si lo dice la consulta. */
  offerProblem: UiTextDto | null;
  /** Se está preguntando a la fuente oficial: de versiones aún no se dice nada. */
  offerPending: boolean;
  /** De cuándo es lo que se sabe de sus versiones; `null` = de nunca. */
  askedAtMs: number | null;
}

/** Lo que depende del catálogo. */
type EngineOffer = Pick<
  EngineRow,
  | "recommendedVersion"
  | "incompatibility"
  | "installAnyway"
  | "missingComponent"
  | "offerUnknown"
  | "offerProblem"
  | "offerPending"
  | "askedAtMs"
>;

const NO_OFFER: EngineOffer = {
  recommendedVersion: null,
  incompatibility: null,
  installAnyway: null,
  missingComponent: null,
  offerUnknown: false,
  offerProblem: null,
  offerPending: false,
  askedAtMs: null,
};
const PENDING: EngineOffer = { ...NO_OFFER, offerPending: true };
const UNKNOWN: EngineOffer = { ...NO_OFFER, offerUnknown: true };

/** Preguntas a la fuente oficial que están en camino, una por motor. No son de la página: quien se va y
 *  vuelve antes de que contesten espera a la misma. Otra seguida la rechazaría la espera mínima. */
const inFlight = new Map<string, Promise<CatalogReportDto>>();

function askSource(engineId: string): Promise<CatalogReportDto> {
  const asked =
    inFlight.get(engineId) ??
    engineCatalogRefresh(engineId).finally(() => inFlight.delete(engineId));
  inFlight.set(engineId, asked);
  return asked;
}

async function offerFrom(report: CatalogReportDto): Promise<EngineOffer> {
  if (report.fetchedAtMs === null) return { ...UNKNOWN, offerProblem: report.error?.message ?? null };
  const known = { ...NO_OFFER, askedAtMs: report.fetchedAtMs };
  const overview = await engineCompatibility(report.engineId);
  const recommendedVersion = newestRecommendedRelease(overview.releases)?.version ?? null;
  const incompatibility = engineIncompatibility(overview);
  if (recommendedVersion !== null) return { ...known, recommendedVersion, incompatibility };
  const forced = newestInstallableAnyway(overview.releases);
  const size = report.releases
    .find((release) => release.id === forced?.releaseId)
    ?.assets.find((asset) => asset.name === forced?.installableAnyway?.assetName)?.sizeBytes;
  return {
    ...known,
    incompatibility,
    installAnyway:
      forced?.version == null ? null : { version: forced.version, sizeBytes: size ?? null },
    missingComponent:
      incompatibility === null ? missingComponentGuidance(overview.dependencies) : null,
  };
}

/** Versiones conocidas de unas instalaciones. */
export function installedVersions(installations: readonly EngineInstallationDto[]): string[] {
  return installations.flatMap((installation) =>
    installation.version === null ? [] : [installation.version],
  );
}

export function useEngineRows() {
  const i18n = useI18n();
  const i18nRef = useRef(i18n);
  i18nRef.current = i18n;
  const mounted = useMounted();
  const desktop = isTauriRuntime();
  const [rows, setRows] = useState<EngineRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** Avisos de la búsqueda sobre las instalaciones de la app. */
  const [warnings, setWarnings] = useState<DiscoveryWarningDto[]>([]);
  /** Consulta automática a la fuente oficial de cada motor en este montaje
   *  (una sola por motor). Se guarda la PROMESA, no un «ya consultado»: una
   *  carga que llega mientras la consulta sigue en vuelo la espera en vez
   *  de leer la memoria aún vacía (ajuste 10: con la doble carga de
   *  StrictMode cada carga consultaba un motor y leía el otro vacío, y la
   *  última en terminar dejaba a Basalt sin versión que ofrecer). */
  const catalogRefreshes = useRef(new Map<string, Promise<CatalogReportDto>>());
  /** Lo último que se supo de cada motor: al releer no se vuelve a «Buscando…». */
  const offers = useRef(new Map<string, EngineOffer>());
  /** Solo la carga más reciente publica sus filas (una carga vieja nunca
   *  pisa a una nueva). */
  const loadSequence = useRef(0);

  const load = useCallback(async () => {
    loadSequence.current += 1;
    const sequence = loadSequence.current;
    const isLatest = () => mounted.current && sequence === loadSequence.current;
    // Sin escaneo: ningún motor se declara instalado ni «no instalado» con
    // certeza; la fila muestra lo que sí se sabe (catálogo).
    const scanning = engineInstallationsScan([]).catch(() => null);
    let engines: EngineDefinitionDto[];
    try {
      engines = (await enginesList()).filter((engine) => engine.catalogSource != null);
    } catch (rejection) {
      if (isLatest()) {
        setRows([]);
        setError(errorText(rejection, i18nRef.current));
      }
      return;
    }

    const scan = await scanning;
    const installations = (scan?.installations ?? []).filter(
      (installation) => installation.source === "appInstallation",
    );
    const scanWarnings = (scan?.warnings ?? []).filter(
      (warning) => warning.source === "appInstallation",
    );

    const primaries = new Map<string, EngineInstallationDto>();
    for (const engine of engines) {
      const primary = primaryInstallation(
        installations.filter(
          (installation) =>
            installation.engineId === engine.id && installation.verification === "exeExists",
        ),
      );
      if (primary !== null) primaries.set(engine.id, primary);
    }

    const dependencyByExe = new Map<string, InstallationDependencyReportDto>();
    if (primaries.size > 0) {
      try {
        const check = await engineInstallationDependencies(
          [...primaries.values()].map((installation) => installation.exePath),
        );
        for (const report of check.reports) dependencyByExe.set(report.exePath, report);
      } catch {
        // Sin comprobación: no se afirma «Falta preparar» (ver engineRowState).
      }
    }

    const publish = () => {
      if (!isLatest()) return;
      setRows(
        engines.map((engine) => {
          const offer = offers.current.get(engine.id) ?? PENDING;
          const installation = primaries.get(engine.id) ?? null;
          const dependencies =
            installation !== null ? (dependencyByExe.get(installation.exePath) ?? null) : null;
          const own = installations
            .filter((candidate) => candidate.engineId === engine.id)
            .sort((a, b) => compareReleaseVersions(b.version ?? "", a.version ?? ""));
          const state = engineRowState({
            installation,
            dependencies,
            recommendedVersion: offer.recommendedVersion,
            appInstalledVersions: installedVersions(own),
          });
          return { engine, installation, installations: own, dependencies, state, ...offer };
        }),
      );
      setWarnings(scanWarnings);
      setError(null);
    };
    const learn = async (engineId: string, report: Promise<CatalogReportDto>) => {
      offers.current.set(engineId, await report.then(offerFrom).catch(() => UNKNOWN));
    };

    // Lo que ya se consultó, aunque fuera otro día, se sabe enseguida.
    const outdated: string[] = [];
    await Promise.all(
      engines.map(async ({ id }) => {
        const asking = engineCatalogGet(id);
        const report = await asking.catch(() => null);
        if (report === null || report.fetchedAtMs !== null) await learn(id, asking);
        if (report?.outdated === true) outdated.push(id);
      }),
    );
    publish();
    await Promise.all(
      outdated.map(async (id) => {
        const refresh = catalogRefreshes.current.get(id) ?? askSource(id);
        catalogRefreshes.current.set(id, refresh);
        await learn(id, refresh);
        publish();
      }),
    );
  }, [mounted]);

  useEffect(() => {
    if (!desktop) return;
    void load();
  }, [desktop, load]);

  return { supported: desktop, rows, error, warnings, reload: load };
}
