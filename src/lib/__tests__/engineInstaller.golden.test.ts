/**
 * Regresión golden de los contratos de instalación (T1.5A, corrección).
 *
 * Los goldens son el JSON REALMENTE serializado por Rust (los genera la
 * prueba `los_contratos_de_instalación_dejan_goldens_para_la_interfaz` de
 * `src-tauri/src/engines/install.rs`): aquí se verifica que las guardas TS
 * los aceptan —no un fixture escrito a mano—. Si un contrato cambia, la
 * prueba Rust COMPARA y falla (modo comparación); la regeneración es un
 * acto deliberado (`LAWA_UPDATE_GOLDEN=1`).
 */
import { describe, expect, it } from "vitest";
import prepareErrorGolden from "./fixtures/engine_prepare_error.golden.json";
import prepareProgressGolden from "./fixtures/engine_prepare_progress.golden.json";
import prepareReportGolden from "./fixtures/engine_prepare_report.golden.json";
import prepareStatusGolden from "./fixtures/engine_prepare_status.golden.json";
import errorGolden from "./fixtures/engine_install_error.golden.json";
import progressGolden from "./fixtures/engine_install_progress.golden.json";
import reportGolden from "./fixtures/engine_install_report.golden.json";
import statusGolden from "./fixtures/engine_install_status.golden.json";
import {
  asInstallCommandError,
  isInstallProgress,
  isInstallReport,
  isInstallStatus,
  isPrepareProgress,
  isPrepareReport,
  isPrepareStatus,
  isPreparationOutcome,
} from "../engineInstaller";
import { ES } from "../../i18n";
import { isUiText, uiText, type UiTextDto } from "../uiText";

describe("regresión de los contratos de instalación con el JSON real de Rust (golden files)", () => {
  it("isInstallReport acepta el RESULTADO realmente serializado por Rust", () => {
    // El informe de instalación completada: claves camelCase y tipos que la
    // interfaz consume (identidad de ruta, entrypoint, digest, tamaño).
    // T1.5B: el campo `preparation` es ADITIVO — el golden lo trae a `null`
    // (nada que preparar) y la guarda lo exige presente.
    expect(isInstallReport(reportGolden)).toBe(true);
    expect((reportGolden as { preparation?: unknown }).preparation).toBeNull();
  });

  it("asInstallCommandError reconoce los ERRORES realmente serializados por Rust", () => {
    // Rechazos con código estable (digest ausente, tamaño excedido anidado
    // en la descarga, cancelación y entrypoint ausente con diagnóstico): la
    // forma `{code, message}` es reconocida (jamás cae en `ipcRejected`).
    const errors = errorGolden as unknown[];
    expect(Array.isArray(errors)).toBe(true);
    expect(errors.length).toBeGreaterThanOrEqual(1);
    for (const raw of errors) {
      const error = asInstallCommandError(raw);
      expect(error.code).not.toBe("ipcRejected");
      expect(error.message).not.toBe("");
    }
    // T1.5A (corrección del fallo real): el mensaje de `entrypointMissing`
    // lleva el diagnóstico de qué se encontró en el primer nivel (lo lee el
    // modo avanzado para facilitar el diagnóstico).
    const entrypointRaw = errors.find(
      (raw) => (raw as { code?: string }).code === "entrypointMissing",
    );
    expect(entrypointRaw, "el golden incluye el rechazo entrypointMissing").toBeTruthy();
    const entrypointError = asInstallCommandError(entrypointRaw);
    expect(entrypointError.code).toBe("entrypointMissing");
    expect(entrypointError.message).toContain("bin");
    expect(entrypointError.message).toContain("serve");
    // T1.5A (corrección del fallo INTERMITENTE): «no se pudo comprobar» es
    // SU PROPIO código (`entrypointCheckFailed`, con el error real del
    // sistema en el mensaje) — nunca se confunde con «no existe».
    const checkFailedRaw = errors.find(
      (raw) => (raw as { code?: string }).code === "entrypointCheckFailed",
    );
    expect(
      checkFailedRaw,
      "el golden incluye el rechazo entrypointCheckFailed",
    ).toBeTruthy();
    const checkFailedError = asInstallCommandError(checkFailedRaw);
    expect(checkFailedError.message).not.toBe("");
    expect(checkFailedError.code).not.toBe("entrypointMissing");
    // T1.7A — verificación post-extracción del segundo motor (Strata): si
    // falla, el contrato `install.ps1` es explícito — NO se instaló nada—.
    const feedFailedRaw = errors.find(
      (raw) => (raw as { code?: string }).code === "strataFeedCheckFailed",
    );
    expect(feedFailedRaw, "el golden incluye el rechazo strataFeedCheckFailed").toBeTruthy();
    const feedFailedError = asInstallCommandError(feedFailedRaw);
    expect(feedFailedError.message).toContain("No se instaló nada");
    const feedIncompleteRaw = errors.find(
      (raw) => (raw as { code?: string }).code === "strataFeedCheckIncomplete",
    );
    expect(
      feedIncompleteRaw,
      "el golden incluye el rechazo strataFeedCheckIncomplete",
    ).toBeTruthy();
    const feedIncompleteError = asInstallCommandError(feedIncompleteRaw);
    expect(feedIncompleteError.message).toContain("No se instaló nada");
  });

  it("isInstallProgress acepta el PROGRESO realmente serializado por Rust (una por fase)", () => {
    // Descarga (bytes recibidos/total) + extracción + verificación + las
    // TRES fases del flujo continuo de preparación (T1.5B): la guarda
    // acepta las seis formas. T1.5B (corrección): los nombres de fase son
    // los del módulo de preparación (`creatingEnvironment`,
    // `installingPackages`, `verifyingEnvironment`) y el contrato trae el
    // conteo REAL «X de Y» de pip en la fase de paquetes.
    const progresses = progressGolden as unknown[];
    expect(Array.isArray(progresses)).toBe(true);
    expect(progresses).toHaveLength(6);
    for (const raw of progresses) {
      expect(isInstallProgress(raw)).toBe(true);
    }
    // Las fases de preparación están presentes y son reconocidas.
    const phases = progresses.map((progress) => (progress as { phase: string }).phase);
    expect(phases).toContain("creatingEnvironment");
    expect(phases).toContain("installingPackages");
    expect(phases).toContain("verifyingEnvironment");
    // El conteo «X de Y» SOLO viaja en la fase de paquetes (5 de 9 en el
    // fixture determinista); el resto de fases viaja sin números.
    const installing = progresses.find(
      (progress) => (progress as { phase: string }).phase === "installingPackages",
    ) as { packagesCollected: number | null; packagesTotal: number | null };
    expect(installing.packagesCollected).toBe(5);
    expect(installing.packagesTotal).toBe(9);
    for (const progress of progresses) {
      const candidate = progress as { phase: string; packagesCollected?: unknown };
      if (candidate.phase === "installingPackages") continue;
      expect(candidate.packagesCollected ?? null).toBeNull();
    }
  });

  it("isInstallStatus acepta el ESTADO realmente serializado por Rust (activa + inactiva)", () => {
    const statuses = statusGolden as unknown[];
    expect(Array.isArray(statuses)).toBe(true);
    expect(statuses).toHaveLength(2);
    for (const raw of statuses) {
      expect(isInstallStatus(raw)).toBe(true);
    }
  });

  // T1.5B — Contratos de la preparación del entorno Python.
  it("isPrepareReport acepta el INFORME de preparación realmente serializado por Rust", () => {
    // El informe de preparación completada reutiliza el informe de
    // dependencias de T1.4C (la MISMA forma que ve la interfaz en
    // «Ver versiones»). T1.5B (corrección): los nombres de fase son
    // los del módulo de preparación y el contrato trae el conteo REAL de
    // pip + el texto declarado de la comprobación de espacio.
    expect(isPrepareReport(prepareReportGolden)).toBe(true);
    const report = prepareReportGolden as {
      phasesCompleted: string[];
      packagesCollected: number | null;
      packagesTotal: number | null;
      spaceCheck: UiTextDto | null;
      dependencies: { checks: unknown[]; version: string | null; appManaged: boolean };
    };
    expect(report.phasesCompleted).toEqual([
      "creatingEnvironment",
      "installingPackages",
      "verifyingEnvironment",
    ]);
    expect(report.packagesCollected).toBe(9);
    expect(report.packagesTotal).toBe(9);
    // T3b 4b-3 (D6 A): texto con código; en español, la frase de siempre.
    expect(isUiText(report.spaceCheck)).toBe(true);
    expect(uiText(report.spaceCheck as unknown as UiTextDto, ES)).toMatch(/^comprobado antes de ejecutar/);
    // T1.5B (fix 3): el informe de dependencias anidado lleva versión +
    // procedencia (presencia del recibo).
    expect(report.dependencies.version).toBe("0.7.2");
    expect(report.dependencies.appManaged).toBe(true);
    expect(report.dependencies.checks.length).toBeGreaterThan(0);
  });

  it("isPrepareProgress acepta el PROGRESO de preparación realmente serializado por Rust", () => {
    // Una actualización por fase: el conteo «X de Y» SOLO viaja en la fase
    // de paquetes cuando la salida REAL de pip lo permite (nunca se
    // inventan números). T1.7A: la cuarta fase es la del segundo motor
    // (Strata), sin conteo (nunca se inventa).
    const progresses = prepareProgressGolden as unknown[];
    expect(Array.isArray(progresses)).toBe(true);
    expect(progresses).toHaveLength(4);
    for (const raw of progresses) {
      expect(isPrepareProgress(raw)).toBe(true);
    }
    const phases = progresses.map((progress) => (progress as { phase: string }).phase);
    expect(phases).toEqual([
      "creatingEnvironment",
      "installingPackages",
      "verifyingEnvironment",
      "updatingEngine",
    ]);
    const installing = progresses.find(
      (progress) => (progress as { phase: string }).phase === "installingPackages",
    ) as { packagesCollected: number | null; packagesTotal: number | null };
    expect(installing.packagesCollected).toBe(5);
    expect(installing.packagesTotal).toBe(9);
  });

  it("isPrepareStatus acepta el ESTADO de preparación realmente serializado por Rust (activa + inactiva)", () => {
    const statuses = prepareStatusGolden as unknown[];
    expect(Array.isArray(statuses)).toBe(true);
    expect(statuses).toHaveLength(2);
    for (const raw of statuses) {
      expect(isPrepareStatus(raw)).toBe(true);
    }
  });

  it("asInstallCommandError reconoce los ERRORES de preparación realmente serializados por Rust", () => {
    // Los rechazos de preparación viajan con la MISMA forma `{code, message}`
    // que los de instalación (la interfaz los reconoce con la misma guarda).
    // T1.5B (corrección): el golden cubre el ESPACIO COMPLETO de códigos de
    // la preparación (espejo de `PrepareError::code()`): los nombres son los
    // nuevos (`venvCreationFailed`, `packageInstallFailed`,
    // `operationInProgress`, `notAppManaged`…).
    const errors = prepareErrorGolden as unknown[];
    expect(Array.isArray(errors)).toBe(true);
    expect(errors.length).toBeGreaterThanOrEqual(1);
    for (const raw of errors) {
      const error = asInstallCommandError(raw);
      expect(error.code).not.toBe("ipcRejected");
      expect(error.message).not.toBe("");
    }
    // El Python base faltante lleva la frase orientativa (sin enlaces).
    const pythonRaw = errors.find(
      (raw) => (raw as { code?: string }).code === "pythonBaseMissing",
    );
    expect(pythonRaw, "el golden incluye el rechazo pythonBaseMissing").toBeTruthy();
    const pythonError = asInstallCommandError(pythonRaw);
    expect(pythonError.message).toContain("página oficial");
    expect(pythonError.message).not.toContain("http");
    // El espacio COMPLETO de códigos está cubierto (nada de códigos muertos:
    // `venvFailed`/`requirementsFailed`/`prepareInProgress` ya NO existen).
    const codes = new Set(
      errors.map((raw) => (raw as { code?: string }).code ?? ""),
    );
    for (const esperado of [
      "notAppManaged",
      "pythonBaseMissing",
      "inUse",
      "outsideScope",
      "cancelled",
      "operationInProgress",
      "venvCreationFailed",
      "packageInstallFailed",
      "noBinaryWheel",
      "networkUnavailable",
      "inactivityTimeout",
      "timeout",
      "insufficientSpace",
      "unsupportedPlatform",
      "pipCheckFailed",
      "spawnFailed",
      "storageError",
      "manifestIncomplete",
      // T1.7A — códigos del segundo motor (Strata): la preparación ejecuta
      // el comando documentado del propio paquete.
      "updateFailed",
      "bundledRuntimeMissing",
      "internalError",
    ]) {
      expect(codes.has(esperado), `el golden incluye el código ${esperado}`).toBe(true);
    }
    for (const muerto of ["venvFailed", "requirementsFailed", "prepareInProgress", "installationNotFound"]) {
      expect(codes.has(muerto), `el código muerto ${muerto} NO está en el golden`).toBe(false);
    }
  });

  it("isPreparationOutcome reconoce el resultado de preparación del flujo continuo", () => {
    // El campo `preparation` del informe de instalación admite los cuatro
    // estados (ready/prepared/failed/cancelled) o `null`.
    expect(isPreparationOutcome(null)).toBe(false);
    expect(isPreparationOutcome({ status: "ready" })).toBe(false); // sin report
    // T3b 4b-3 (D6 A): el mensaje es un texto con código; una frase suelta ya
    // no es la forma del contrato.
    const fallo = { code: "prepare.error.venvCreation", params: { detail: { code: "common.data.literal", params: { text: "x" } } } };
    expect(
      isPreparationOutcome({ status: "failed", code: "venvCreationFailed", message: fallo }),
    ).toBe(true);
    expect(isPreparationOutcome({ status: "cancelled", message: { code: "prepare.error.cancelled", params: {} } })).toBe(true);
    expect(
      isPreparationOutcome({ status: "failed", code: "venvCreationFailed", message: "fallo" }),
    ).toBe(false);
    expect(isPreparationOutcome({ status: "cancelled", message: "cancelada" })).toBe(false);
    expect(isPreparationOutcome({ status: "desconocido" })).toBe(false);
  });
});
