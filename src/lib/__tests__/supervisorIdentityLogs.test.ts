/**
 * Pruebas del contrato T1.7B (corrección): identidad POR MOTOR en la
 * tarjeta del motor gestionado y líneas REALES del registro de la ejecución.
 *
 * Dos defectos corregidos se fijan aquí:
 * - la identidad verificada se etiquetaba «Basalt verificado» SIN MIRAR el
 *   motor que lanzó la ejecución (una ejecución de Strata sana se leía como
 *   Basalt): el DTO ahora trae `engine` y la etiqueta se compone por motor;
 * - el modo avanzado del fallo de arranque no podía enseñar lo que el motor
 *   dijo de veras (el diagnóstico cita la evidencia por secuencia pero no
 *   lleva el texto): el comando `managed_run_logs` expone las últimas líneas
 *   reales —ya saneadas y redactadas por el backend— con sus indicadores de
 *   integridad.
 *
 * Ningún puerto real se consulta y ningún proceso se lanza: el puente IPC de
 * Tauri se sustituye por un backend guionizado.
 */
import { afterEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));

import {
  MANAGED_ENGINE_LABEL,
  isManagedEngineStatus,
  isManagedRunLogRecord,
  isManagedRunLogs,
  managedIdentityLabel,
  managedRunLogs,
  managedRunLogsDetailLines,
  type ManagedEngineStatusDto,
  type ManagedRunLogRecordDto,
  type ManagedRunLogsDto,
} from "../supervisor";
import {
  asStrataCommandError,
  isStrataCommandError,
  StrataCommandError,
} from "../strataModels";
import { ui } from "../../i18n/__tests__/englishKit";
import { uiText } from "../uiText";
import { ES } from "../../i18n";
import { errorText } from "../contractError";

afterEach(() => {
  invokeMock.mockReset();
});

/* ─────────────── Identidad POR MOTOR (T1.7B corrección) ─────────────── */

describe("managedIdentityLabel: la identidad se etiqueta con el motor que la lanzó", () => {
  it("«verified» lleva el nombre del motor (nunca el de otro)", () => {
    expect(managedIdentityLabel("verified", "basalt")).toBe("Basalt verificado");
    expect(managedIdentityLabel("verified", "strata")).toBe("Strata verificado");
  });

  it("«mismatch» dice qué motor NO es", () => {
    expect(managedIdentityLabel("mismatch", "basalt")).toBe("No es Basalt");
    expect(managedIdentityLabel("mismatch", "strata")).toBe("No es Strata");
  });

  it("sin motor reconocible, redacción NEUTRA: no se adivina el nombre", () => {
    expect(managedIdentityLabel("verified", null)).toBe("Servicio verificado");
    expect(managedIdentityLabel("mismatch", null)).toBe(
      "El servicio no se identifica como el motor gestionado",
    );
  });

  it("«notChecked» no depende del motor", () => {
    expect(managedIdentityLabel("notChecked", "basalt")).toBe("Identidad sin comprobar");
    expect(managedIdentityLabel("notChecked", "strata")).toBe("Identidad sin comprobar");
    expect(managedIdentityLabel("notChecked", null)).toBe("Identidad sin comprobar");
  });

  it("los nombres legibles de los motores son los declarados", () => {
    expect(MANAGED_ENGINE_LABEL.basalt).toBe("Basalt");
    expect(MANAGED_ENGINE_LABEL.strata).toBe("Strata");
  });
});

describe("isManagedEngineStatus: el motor viaja en el DTO y se valida", () => {
  function dto(overrides: Partial<ManagedEngineStatusDto> = {}): ManagedEngineStatusDto {
    return {
      present: true,
      state: "ready",
      generation: 1,
      profileId: "perfil-1",
      engine: "basalt",
      port: 8080,
      url: "http://127.0.0.1:8080",
      checkedAtMs: 0,
      httpStatus: 200,
      identity: "verified",
      serviceVerified: true,
      models: [],
      errorCode: null,
      error: null,
      ...overrides,
    };
  }

  it("acepta los motores declarados y la ausencia de motor", () => {
    expect(isManagedEngineStatus(dto({ engine: "basalt" }))).toBe(true);
    expect(isManagedEngineStatus(dto({ engine: "strata" }))).toBe(true);
    expect(isManagedEngineStatus(dto({ engine: null, present: false }))).toBe(true);
  });

  it("rechaza un motor inventado (se declara la forma inesperada)", () => {
    expect(isManagedEngineStatus(dto({ engine: "otro-motor" as never }))).toBe(false);
  });

  it("rechaza el DTO sin el campo motor (el backend SIEMPRE lo serializa)", () => {
    const sinMotor = dto();
    delete (sinMotor as Partial<ManagedEngineStatusDto>).engine;
    expect(isManagedEngineStatus(sinMotor)).toBe(false);
  });
});

/* ─────────────── Error de comando de Strata con detalle (T1.7B) ─────────────── */

describe("asStrataCommandError: el detalle REAL de la ejecución es opcional", () => {
  // T3b 4b-3 (D6 A): mensaje y detalle son textos con código.
  it("conserva el detalle cuando el backend lo serializa (texto con código)", () => {
    const detail = ui("task.output.detail", {
      parts: [ui("task.output.exitCode", { code: 1 }), ui("task.output.stream", { label: "stderr", text: "no NVIDIA GPU found" })],
    });
    const error = asStrataCommandError({
      code: "strataInstallFailed",
      message: ui("strataDownload.setup.failed"),
      detail,
    });
    expect(error).toBeInstanceOf(StrataCommandError);
    expect(error.code).toBe("strataInstallFailed");
    expect(error.detail).toEqual(detail);
    expect(uiText(error.detail!, ES)).toBe("código de salida 1 · stderr: no NVIDIA GPU found");
    expect(errorText(error, ES)).toBe(uiText(ui("strataDownload.setup.failed"), ES));
  });

  it("sin detalle declarado, `detail` es `null` (nunca vacío inventado)", () => {
    const error = asStrataCommandError({ code: "cancelled", message: "Cancelada." });
    expect(error.detail).toBeNull();
  });

  it("un detalle de forma inesperada se declara como ausencia de detalle", () => {
    const error = asStrataCommandError({
      code: "strataInstallFailed",
      message: "Falló.",
      detail: 42,
    });
    expect(error.detail).toBeNull();
  });

  it("los rechazos sin forma reconocida siguen declarándose `ipcRejected`", () => {
    expect(asStrataCommandError("pluma suelta").code).toBe("ipcRejected");
    expect(asStrataCommandError(null).code).toBe("ipcRejected");
    expect(asStrataCommandError({}).code).toBe("ipcRejected");
  });
});

describe("isStrataCommandError: el detalle opcional se valida si viene", () => {
  it("acepta `{code, message}` y `{code, message, detail}` con detalle string", () => {
    const message = ui("strataDownload.error.cancelled");
    expect(isStrataCommandError({ code: "cancelled", message })).toBe(true);
    expect(
      isStrataCommandError({ code: "strataInstallFailed", message, detail: ui("task.output.noExitCode") }),
    ).toBe(true);
    // T3b 4b-3 (D6 A): las frases sueltas ya no son la forma del contrato.
    expect(isStrataCommandError({ code: "cancelled", message: "Cancelada." })).toBe(false);
    expect(isStrataCommandError({ code: "strataInstallFailed", message, detail: "x" })).toBe(false);
  });

  it("rechaza un detalle de forma inesperada", () => {
    expect(
      isStrataCommandError({ code: "x", message: "m", detail: 7 }),
    ).toBe(false);
  });
});

/* ─────────────── Líneas REALES del registro (T1.7B corrección) ─────────────── */

describe("managedRunLogs: las últimas líneas reales del registro de la ejecución", () => {
  function record(overrides: Partial<ManagedRunLogRecordDto> = {}): ManagedRunLogRecordDto {
    return {
      sequence: 1,
      timestampMs: 1_700_000_000_000,
      generation: 2,
      source: "stderr",
      severity: "error",
      message: "línea real de prueba",
      truncated: false,
      ...overrides,
    };
  }

  function logs(overrides: Partial<ManagedRunLogsDto> = {}): ManagedRunLogsDto {
    return {
      generation: 2,
      records: [record()],
      recordsInBuffer: 1,
      snapshotCapped: false,
      bufferDiscontinuity: false,
      droppedRecords: 0,
      clearedRecords: 0,
      truncatedRecords: 0,
      ...overrides,
    };
  }

  it("isManagedRunLogs acepta la forma real y rechaza formas inesperadas", () => {
    expect(isManagedRunLogs(logs())).toBe(true);
    expect(isManagedRunLogs(logs({ records: [record({ source: "otro" as never })] }))).toBe(
      false,
    );
    expect(isManagedRunLogs(logs({ records: [record({ truncated: "no" as never })] }))).toBe(
      false,
    );
    expect(isManagedRunLogs({ generation: 2 })).toBe(false);
  });

  it("isManagedRunLogRecord exige los campos del registro real", () => {
    expect(isManagedRunLogRecord(record())).toBe(true);
    expect(isManagedRunLogRecord(record({ severity: "fatal" as never }))).toBe(false);
    expect(isManagedRunLogRecord({ sequence: 1 })).toBe(false);
  });

  it("devuelve la respuesta validada del backend (sin límite)", async () => {
    const dto = logs();
    invokeMock.mockResolvedValueOnce(dto);
    const result = await managedRunLogs();
    expect(invokeMock).toHaveBeenCalledWith("managed_run_logs", {});
    expect(result).toEqual(dto);
  });

  it("propaga el límite pedido al backend", async () => {
    invokeMock.mockResolvedValueOnce(logs({ records: [] }));
    await managedRunLogs(50);
    expect(invokeMock).toHaveBeenCalledWith("managed_run_logs", { limit: 50 });
  });

  it("una forma inesperada se DECLARA como error (jamás se pinta un registro inventado)", async () => {
    invokeMock.mockResolvedValueOnce({ generation: "dos" });
    await expect(managedRunLogs()).rejects.toThrow(/forma inesperada/);
  });

  it("las líneas de detalle declaran integridad y citan cada registro real", () => {
    const lines = managedRunLogsDetailLines(
      logs({
        records: [
          record({ sequence: 7, message: "still starting (20 s)..." }),
          record({ sequence: 8, source: "stdout", severity: "info", message: "listo", truncated: true }),
        ],
        recordsInBuffer: 40,
        snapshotCapped: true,
        bufferDiscontinuity: true,
        droppedRecords: 2,
        clearedRecords: 1,
        truncatedRecords: 3,
      }),
    );
    // Generación y conteos reales.
    expect(lines[0]).toContain("Generación consultada: 2");
    expect(lines[0]).toContain("40");
    // La copia cortada y las pérdidas se DECLARAN.
    expect(lines.some((line) => line.includes("quedó cortada"))).toBe(true);
    expect(lines.some((line) => line.includes("descartes: 2, limpiezas: 1, truncados: 3"))).toBe(
      true,
    );
    // Cada registro real viaja con secuencia, conducto, severidad y marca.
    expect(lines.some((line) => line.includes("[#7] stderr/error: still starting (20 s)..."))).toBe(
      true,
    );
    expect(lines.some((line) => line.includes("[#8] stdout/info: listo (cortada por un límite)"))).toBe(
      true,
    );
  });

  it("sin ejecución alguna se declara el vacío (nunca «sin errores»)", () => {
    const lines = managedRunLogsDetailLines(logs({ generation: 0, records: [], recordsInBuffer: 0 }));
    expect(lines).toEqual(["No hubo ninguna ejecución que registrar."]);
  });
});