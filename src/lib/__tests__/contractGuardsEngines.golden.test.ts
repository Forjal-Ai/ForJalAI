/**
 * Las guardas TS de los contratos que cambiaron en la T3b 4b-3 y 4b-4
 * (búsqueda de instalaciones, catálogo, instalación, compatibilidad,
 * dependencias, preparación, descargas, hechos del equipo, perfiles, motor en
 * marcha y diagnóstico) frente a la salida REAL de Rust: los golden que
 * escriben sus pruebas, nunca una forma escrita a mano. Es la continuación
 * de `contractGuards.golden.test.ts` (4b-1 y 4b-2), con el mismo método:
 * 1. cada guarda, y la de cada pieza, acepta todos los golden de su contrato;
 * 2. una pieza con una frase suelta en lugar del texto con código se rechaza;
 * 3. cobertura: todo campo lleva valor en algún golden. Lo que ningún golden
 *    rellena está en una lista cerrada, con su motivo.
 */
import { describe, expect, it } from "vitest";
import basaltErrorsGolden from "./fixtures/basalt_model_download_errors.golden.json";
import basaltStatusGolden from "./fixtures/basalt_model_download_status.golden.json";
import compatibilityGolden from "./fixtures/engine_compatibility.golden.json";
import catalogErrorsGolden from "./fixtures/engine_catalog_errors.golden.json";
import catalogGolden from "./fixtures/engine_catalog_get.golden.json";
import dependenciesGolden from "./fixtures/engine_installation_dependencies.golden.json";
import scanGolden from "./fixtures/engine_installations_scan.golden.json";
import installErrorGolden from "./fixtures/engine_install_error.golden.json";
import installReportGolden from "./fixtures/engine_install_report.golden.json";
import installStatusGolden from "./fixtures/engine_install_status.golden.json";
import cardFitGolden from "./fixtures/engine_card_fit.golden.json";
import prepareErrorGolden from "./fixtures/engine_prepare_error.golden.json";
import prepareReportGolden from "./fixtures/engine_prepare_report.golden.json";
import prepareStatusGolden from "./fixtures/engine_prepare_status.golden.json";
import enginesListGolden from "./fixtures/engines_list.golden.json";
import diagnosticsGolden from "./fixtures/managed_run_diagnostics.golden.json";
import managedServiceGolden from "./fixtures/managed_service_status.golden.json";
import pathsGolden from "./fixtures/paths_check.golden.json";
import profilesErrorGolden from "./fixtures/profiles_error.golden.json";
import profilesValidateGolden from "./fixtures/profiles_validate.golden.json";
import strataDownloadErrorGolden from "./fixtures/strata_model_download_error.golden.json";
import strataReadyGolden from "./fixtures/strata_service_status.golden.json";
import strataLoadingGolden from "./fixtures/strata_service_status_cargando.golden.json";
import strataFailedGolden from "./fixtures/strata_service_status_fallo.golden.json";
import supervisorErrorGolden from "./fixtures/supervisor_error.golden.json";
import supervisorStatusGolden from "./fixtures/supervisor_status.golden.json";
import systemFactsGolden from "./fixtures/system_facts_get.golden.json";
import { EN, ES } from "../../i18n";
import { asBasaltDownloadError, isBasaltDownloadCommandError, isBasaltDownloadStatus } from "../basaltModels";
import { isCardFit } from "../cardFit";
import { errorText } from "../contractError";
import {
  isCatalogErrorInfo,
  isCatalogLocalScan,
  isCatalogRelease,
  isCatalogReport,
  isUpdateCandidate,
} from "../engineCatalog";
import {
  isAxisVerdict,
  isCompatibilityOverview,
  isDependencyCheckResult,
  isInstallationDependenciesCheck,
  isInstallationDependencyReport,
  isPackageEvaluation,
  isPackageRecommendation,
  isReleaseCompatibility,
  isRequirementEvaluation,
} from "../engineCompatibility";
import {
  asInstallCommandError,
  isInstallReport,
  isInstallStatus,
  isPreparationOutcome,
  isPrepareReport,
  isPrepareStatus,
} from "../engineInstaller";
import { isDiscoveryWarning, isEngineInstallation } from "../engineInstallations";
import { isEngineDefinition } from "../engineRegistry";
import { asCommandError, isValidationIssue } from "../profiles";
import { asStrataCommandError, isStrataCommandError, StrataCommandError } from "../strataModels";
import { isStrataFailure, isStrataServiceStatus } from "../strataService";
import {
  asSupervisorError,
  isDiagnostic,
  isManagedEngineStatus,
  isManagedRunDiagnostics,
  isSupervisorStatus,
} from "../supervisor";
import {
  isCachedSystemFacts,
  isExcludedPythonCandidate,
  isGpuFacts,
  isPythonBaseCandidate,
  isSystemFacts,
} from "../systemFacts";
import { isUiText, uiText, type UiTextDto } from "../uiText";

type Json = Record<string, unknown>;
const list = (value: unknown): Json[] => (Array.isArray(value) ? (value as Json[]) : []);
const obj = (value: unknown): Json => value as Json;

/** Cada campo de `piece` que lleva un texto con código, cambiado por la
 *  frase que llegaba antes de la 4b-3: la guarda debe rechazarlo. */
function expectRejectsPhrases(guard: (value: unknown) => boolean, piece: Json): void {
  const fields = Object.entries(piece).filter(([, value]) => isUiText(value));
  expect(fields.length).toBeGreaterThan(0);
  for (const [field, text] of fields) {
    const phrase = uiText(text as UiTextDto, ES);
    expect(guard({ ...piece, [field]: phrase }), `${field} como frase`).toBe(false);
  }
}

describe("cada guarda acepta la salida real de Rust de su contrato, pieza a pieza (4b-3/4b-4)", () => {
  it("registro de motores", () => {
    const engines = list(enginesListGolden);
    expect(engines.length).toBeGreaterThan(0);
    for (const engine of engines) {
      expect(isEngineDefinition(engine), String(engine.id)).toBe(true);
      for (const verified of list(engine.verifiedVersions)) expect(isUiText(verified.whatWasVerified)).toBe(true);
    }
  });

  it("compatibilidad: hechos, requisitos, dependencias, releases, paquetes y ejes", () => {
    const overviews = list(compatibilityGolden);
    // Compatible, no compatible y no compatible solo por la tarjeta (T6).
    expect(overviews.length).toBe(3);
    for (const overview of overviews) {
      expect(isCompatibilityOverview(overview)).toBe(true);
      expect(isSystemFacts(overview.facts)).toBe(true);
      for (const requirement of list(overview.requirements)) {
        expect(isRequirementEvaluation(requirement), String(requirement.id)).toBe(true);
        expectRejectsPhrases(isRequirementEvaluation, requirement);
      }
      for (const dependency of list(overview.dependencies)) {
        expect(isDependencyCheckResult(dependency), String(dependency.requirementId)).toBe(true);
        expectRejectsPhrases(isDependencyCheckResult, dependency);
      }
      for (const release of list(overview.releases)) {
        expect(isReleaseCompatibility(release), String(release.tag)).toBe(true);
        if (release.recommended !== null) {
          expect(isPackageRecommendation(release.recommended)).toBe(true);
          expectRejectsPhrases(isPackageRecommendation, obj(release.recommended));
        }
        if (release.installableAnyway !== null) {
          expect(isPackageRecommendation(release.installableAnyway)).toBe(true);
          const broken = { ...obj(release.installableAnyway), detail: "frase" };
          expect(isReleaseCompatibility({ ...release, installableAnyway: broken })).toBe(false);
        }
        // Un Rust anterior (sin el campo) no se toma por «no se puede».
        const { installableAnyway: _, ...older } = release;
        expect(isReleaseCompatibility(older)).toBe(false);
        for (const asset of list(release.assets)) {
          expect(isPackageEvaluation(asset), String(asset.assetName)).toBe(true);
          expectRejectsPhrases(isPackageEvaluation, asset);
          for (const axis of [asset.hardware, asset.dependencies]) {
            if (axis === null) continue;
            expect(isAxisVerdict(axis)).toBe(true);
            expectRejectsPhrases(isAxisVerdict, obj(axis));
          }
        }
      }
    }
  });

  it("dependencias de las instalaciones: cada informe, cada comprobación y cada aviso", () => {
    expect(isInstallationDependenciesCheck(dependenciesGolden)).toBe(true);
    for (const report of list(dependenciesGolden.reports)) {
      expect(isInstallationDependencyReport(report), String(report.exePath)).toBe(true);
      for (const check of list(report.checks)) {
        expect(isDependencyCheckResult(check), String(check.requirementId)).toBe(true);
        expectRejectsPhrases(isDependencyCheckResult, check);
      }
    }
    expect(isInstallationDependenciesCheck({ ...dependenciesGolden, searchNotes: ["frase"] })).toBe(false);
  });

  it("instalación y preparación: informes, estados y desenlaces", () => {
    expect(isInstallReport(installReportGolden)).toBe(true);
    for (const status of list(installStatusGolden)) expect(isInstallStatus(status)).toBe(true);
    // T11: el motor y la tarjeta.
    expect(cardFitGolden.length).toBe(3);
    for (const fit of list(cardFitGolden)) expect(isCardFit(fit)).toBe(true);
    expect(isPrepareReport(prepareReportGolden)).toBe(true);
    expectRejectsPhrases(isPrepareReport, obj(prepareReportGolden));
    for (const status of list(prepareStatusGolden)) expect(isPrepareStatus(status)).toBe(true);
    // Los desenlaces del flujo continuo, con el informe y los errores reales.
    expect(isPreparationOutcome({ status: "prepared", report: prepareReportGolden })).toBe(true);
    for (const error of list(prepareErrorGolden)) {
      const failed = { status: "failed", code: error.code, message: error.message };
      expect(isPreparationOutcome(failed), String(error.code)).toBe(true);
      expectRejectsPhrases(isPreparationOutcome, failed);
    }
  });

  it.each([
    ["engine_install_error", installErrorGolden],
    ["engine_prepare_error", prepareErrorGolden],
  ])("%s: cada rechazo conserva su código y se redacta en los dos idiomas", (_, golden) => {
    expect(golden.length).toBeGreaterThan(5);
    for (const rejection of golden) {
      const error = asInstallCommandError(rejection);
      expect(error.code).toBe(rejection.code);
      const text = rejection.message as unknown as UiTextDto;
      // Ni la frase de respaldo («rechazo sin forma») ni el objeto a pelo.
      expect(errorText(error, ES)).toBe(uiText(text, ES));
      expect(errorText(error, EN)).toBe(uiText(text, EN));
    }
  });

  it("descargas de modelos de Basalt y Strata: estado y cada error con su detalle", () => {
    for (const status of list(basaltStatusGolden)) expect(isBasaltDownloadStatus(status)).toBe(true);
    for (const rejection of basaltErrorsGolden as unknown as Json[]) {
      expect(isBasaltDownloadCommandError(rejection), String(rejection.code)).toBe(true);
      expectRejectsPhrases(isBasaltDownloadCommandError, rejection);
      const error = asBasaltDownloadError(rejection);
      expect(error.code).toBe(rejection.code);
      expect(errorText(error, EN)).toBe(uiText(rejection.message as UiTextDto, EN));
      expect(error.detail).toEqual(rejection.detail ?? null);
    }
    expect(isStrataCommandError(strataDownloadErrorGolden)).toBe(true);
    expectRejectsPhrases(isStrataCommandError, obj(strataDownloadErrorGolden));
  });

  it("un rechazo de Strata conserva código y texto al pasar por el supervisor", () => {
    const wrapped = asStrataCommandError(strataDownloadErrorGolden);
    expect(asSupervisorError(wrapped)).toEqual({ ...strataDownloadErrorGolden, issues: [] });
    expect(asSupervisorError(strataDownloadErrorGolden)).toEqual({
      ...strataDownloadErrorGolden,
      issues: [],
    });
    // Alerta de la app: conserva su código y sale en el idioma pedido.
    const alert = asSupervisorError(
      new StrataCommandError("ipcRejected", ES.t.contract.shape.strataService),
      EN,
    );
    expect(alert?.code).toBe("ipcRejected");
    expect(uiText(alert!.message, EN)).toBe(EN.t.contract.shape.strataService);
    // Y lo que no es un error de la app ni de Rust no se reconoce.
    expect(asSupervisorError({ code: "x", message: "frase" })).toBeNull();
    expect(asSupervisorError(new Error("frase"))).toBeNull();
  });

  it("motor en marcha: diagnóstico y estado del servicio de Strata", () => {
    expect(isManagedRunDiagnostics(diagnosticsGolden)).toBe(true);
    for (const finding of list(diagnosticsGolden.findings)) {
      expect(isDiagnostic(finding)).toBe(true);
      expectRejectsPhrases(isDiagnostic, finding);
    }
    for (const status of [strataReadyGolden, strataLoadingGolden, strataFailedGolden]) {
      expect(isStrataServiceStatus(status), status.state).toBe(true);
    }
    expect(isStrataFailure(strataFailedGolden.failure)).toBe(true);
    expectRejectsPhrases(isStrataFailure, obj(strataFailedGolden.failure));
  });

  it("búsqueda de instalaciones: cada instalación y cada aviso", () => {
    expect(scanGolden.installations.length).toBe(3);
    for (const installation of list(scanGolden.installations)) {
      expect(isEngineInstallation(installation), String(installation.id)).toBe(true);
    }
    expect(scanGolden.warnings.length).toBe(8);
    for (const warning of list(scanGolden.warnings)) {
      expect(isDiscoveryWarning(warning), String(warning.code)).toBe(true);
      expectRejectsPhrases(isDiscoveryWarning, warning);
    }
  });

  it("catálogo: informes, releases, escaneo local, actualizaciones y cada error", () => {
    expect(catalogGolden.length).toBe(4);
    for (const report of list(catalogGolden)) {
      expect(isCatalogReport(report)).toBe(true);
      for (const release of list(report.releases)) expect(isCatalogRelease(release)).toBe(true);
      for (const update of list(report.updates)) expect(isUpdateCandidate(update)).toBe(true);
      if (report.localScan === null) continue;
      const scan = obj(report.localScan);
      expect(isCatalogLocalScan(scan)).toBe(true);
      // Un aviso con una frase suelta invalida el informe entero: la tarjeta
      // lo redacta, y con una cadena no habría qué redactar.
      const [warning] = list(scan.warnings);
      const broken = { ...scan, warnings: [{ ...warning, message: "frase" }] };
      expect(isCatalogReport({ ...report, localScan: broken })).toBe(false);
      expect(isCatalogReport({ ...report, localScan: {} })).toBe(false);
    }
    expect(catalogErrorsGolden.length).toBe(11);
    for (const error of list(catalogErrorsGolden)) {
      expect(isCatalogErrorInfo(error), String(error.code)).toBe(true);
      expectRejectsPhrases(isCatalogErrorInfo, error);
      expect(isCatalogReport({ ...catalogGolden[0], error })).toBe(true);
      expect(isCatalogReport({ ...catalogGolden[0], error: { ...error, message: "frase" } })).toBe(false);
    }
  });

  it("hechos del equipo: tarjetas, Python encontrados y descartados, y notas", () => {
    expect(systemFactsGolden.length).toBe(2);
    for (const cached of list(systemFactsGolden)) {
      expect(isCachedSystemFacts(cached)).toBe(true);
      const facts = obj(cached.facts);
      expect(isSystemFacts(facts)).toBe(true);
      for (const gpu of list(facts.gpus)) expect(isGpuFacts(gpu)).toBe(true);
      for (const python of list(facts.pythonBase)) expect(isPythonBaseCandidate(python)).toBe(true);
      for (const excluded of list(facts.pythonBaseExcluded)) {
        expect(isExcludedPythonCandidate(excluded), String(excluded.exePath)).toBe(true);
        expectRejectsPhrases(isExcludedPythonCandidate, excluded);
      }
      expect(isCachedSystemFacts({ ...cached, facts: { ...facts, probeNotes: ["frase"] } })).toBe(false);
    }
    const [read] = systemFactsGolden;
    expectRejectsPhrases(isGpuFacts, obj(read!.facts.gpus[1]));
    expectRejectsPhrases(isPythonBaseCandidate, obj(read!.facts.pythonBase[0]));
  });

  it("perfiles: cada hallazgo de la validación y de las rutas, y cada rechazo", () => {
    const issues = [...profilesValidateGolden.flatMap((report) => list(report.issues)), ...list(pathsGolden)];
    expect(issues.length).toBeGreaterThan(25);
    for (const issue of issues) {
      expect(isValidationIssue(issue), String(issue.code)).toBe(true);
      expectRejectsPhrases(isValidationIssue, issue);
    }
    expect(profilesErrorGolden.length).toBe(8);
    for (const rejection of list(profilesErrorGolden)) {
      expect(asCommandError(rejection), String(rejection.code)).toEqual(rejection);
      expect(asCommandError({ ...rejection, message: "frase" })).toBeNull();
    }
  });

  it("supervisor: cada estado, cada rechazo y el servicio gestionado", () => {
    for (const status of list(supervisorStatusGolden)) {
      expect(isSupervisorStatus(status)).toBe(true);
      if (status.lastError !== null) expectRejectsPhrases(isSupervisorStatus, status);
    }
    for (const rejection of list(supervisorErrorGolden)) {
      // Rust omite `issues` cuando el fallo no es del perfil.
      const expected = { ...rejection, issues: rejection.issues ?? [] };
      expect(asSupervisorError(rejection), String(rejection.code)).toEqual(expected);
      expect(asSupervisorError({ ...rejection, message: "frase" })).toBeNull();
    }
    for (const status of list(managedServiceGolden)) {
      expect(isManagedEngineStatus(status), String(status.errorCode)).toBe(true);
      if (status.error !== null) expectRejectsPhrases(isManagedEngineStatus, status);
    }
  });
});

/* ─────────────── Cobertura: ningún campo solo vacío ─────────────── */

/** Campos (`$.a.b[].c`) que ningún golden rellena. Un texto con código es
 *  una hoja: su interior lo comprueba `isUiText`. */
function neverFilled(...goldens: unknown[]): string[] {
  const seen = new Map<string, boolean>();
  const visit = (value: unknown, path: string): void => {
    const filled = value !== null && !(Array.isArray(value) && value.length === 0);
    seen.set(path, (seen.get(path) ?? false) || filled);
    if (isUiText(value)) return;
    if (Array.isArray(value)) for (const item of value) visit(item, `${path}[]`);
    else if (typeof value === "object" && value !== null) {
      for (const [key, item] of Object.entries(value)) visit(item, `${path}.${key}`);
    }
  };
  for (const golden of goldens) visit(golden, "$");
  return [...seen].filter(([, filled]) => !filled).map(([path]) => path).sort();
}

describe("cobertura: qué campos rellenan los golden reales (4b-3/4b-4)", () => {
  it("contratos con todos sus campos rellenos en algún golden", () => {
    expect(neverFilled(installErrorGolden)).toEqual([]);
    expect(neverFilled(prepareErrorGolden)).toEqual([]);
    expect(neverFilled(basaltErrorsGolden)).toEqual([]);
    expect(neverFilled(strataDownloadErrorGolden)).toEqual([]);
    expect(neverFilled(diagnosticsGolden)).toEqual([]);
    expect(neverFilled(enginesListGolden)).toEqual([]);
    expect(neverFilled(prepareStatusGolden)).toEqual([]);
    expect(neverFilled(basaltStatusGolden)).toEqual([]);
    expect(neverFilled(scanGolden)).toEqual([]);
    expect(neverFilled(catalogGolden)).toEqual([]);
    expect(neverFilled(catalogErrorsGolden)).toEqual([]);
    expect(neverFilled(systemFactsGolden)).toEqual([]);
    expect(neverFilled(cardFitGolden)).toEqual([]);
    expect(neverFilled(profilesValidateGolden)).toEqual([]);
    expect(neverFilled(pathsGolden)).toEqual([]);
    expect(neverFilled(profilesErrorGolden)).toEqual([]);
    expect(neverFilled(supervisorStatusGolden)).toEqual([]);
    expect(neverFilled(supervisorErrorGolden)).toEqual([]);
  });

  // Lista cerrada: un campo que deje de rellenarse (o uno nuevo siempre
  // vacío) rompe la prueba. Lo que está aquí no lo prueba ningún golden:
  // son los huecos de los golden de Rust, declarados en T3b.md.
  it("campos que ningún golden rellena todavía", () => {
    expect(neverFilled(compatibilityGolden)).toEqual([
      "$[].appliesToMax", // el manifiesto de Basalt no pone tope de versión
      "$[].dependencyNotes", // con valor en `engine_installation_dependencies.searchNotes`
      // Hechos del equipo sin sondear: con valor en `system_facts_get`.
      "$[].facts.cpuModel",
      "$[].facts.diskFreeBytes",
      "$[].facts.gpus[].architecture",
      "$[].facts.gpus[].memoryFreeBytes",
      "$[].facts.gpus[].unknownReason",
      "$[].facts.logicalCores",
      "$[].facts.osName",
      "$[].facts.physicalCores",
      "$[].facts.probeNotes",
      "$[].facts.pythonBaseExcluded",
      "$[].facts.ramAvailableBytes",
      "$[].facts.ramSlots",
      "$[].facts.ramTotalBytes",
    ]);
    expect(neverFilled(dependenciesGolden)).toEqual(["$.reports[].notes"]);
    expect(neverFilled(prepareReportGolden)).toEqual(["$.dependencies.notes"]);
    // La preparación del flujo continuo: con valor en `engine_prepare_report`.
    expect(neverFilled(installReportGolden)).toEqual(["$.preparation"]);
    // Conteo de paquetes: con valor en `engine_prepare_status`.
    expect(neverFilled(installStatusGolden)).toEqual([
      "$[].progress.packagesCollected",
      "$[].progress.packagesTotal",
    ]);
    expect(neverFilled(strataReadyGolden, strataLoadingGolden, strataFailedGolden)).toEqual([
      "$.lastError", // con valor en `supervisor_status`
      "$.lifecycle.events[].message",
      "$.lifecycle.events[].profile",
    ]);
    // Basalt no declara modalidades y el auxiliar de la prueba imita su
    // respuesta; el parser que las lee tiene sus pruebas en Rust.
    expect(neverFilled(managedServiceGolden)).toEqual([
      "$[].models[].inputModalities",
      "$[].models[].outputModalities",
    ]);
  });
});
