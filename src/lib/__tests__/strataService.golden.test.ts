/**
 * Regresión golden del estado del servicio de Strata (T1.7B-2).
 *
 * Los goldens son el JSON REALMENTE serializado por Rust (los generan las
 * pruebas `el_estado_del_servicio_deja_un_golden` y
 * `el_estado_en_fallo_deja_un_golden` de
 * `src-tauri/src/engines/strata_serve.rs`): aquí se verifica que las
 * guardas TS los aceptan —no un fixture escrito a mano—. Si un contrato
 * cambia, la prueba Rust COMPARA y falla (modo comparación); la
 * regeneración es un acto deliberado (`LAWA_UPDATE_GOLDEN=1`).
 */
import { describe, expect, it } from "vitest";
import statusGolden from "./fixtures/strata_service_status.golden.json";
import failureGolden from "./fixtures/strata_service_status_fallo.golden.json";
import loadingGolden from "./fixtures/strata_service_status_cargando.golden.json";
import {
  isStrataFailure,
  isStrataLifecycle,
  isStrataLifecycleEvent,
  isStrataServiceStatus,
} from "../strataService";
import { ES } from "../../i18n";
import { uiText, type UiTextDto } from "../uiText";

describe("regresión del estado del servicio de Strata con el JSON real de Rust (golden files)", () => {
  it("isStrataServiceStatus acepta el ESTADO realmente serializado por Rust", () => {
    expect(isStrataServiceStatus(statusGolden)).toBe(true);
    const status = statusGolden as {
      state: string;
      engine: string | null;
      profileId: string | null;
      lifecycle: { events: { event: string }[]; garbageLines: number } | null;
      failure: unknown;
    };
    expect(status.state).toBe("ready");
    expect(status.engine).toBe("strata");
    expect(status.profileId).toBe("strata-golden");
    // La evidencia viaja con la forma cerrada del ciclo de vida de `serve`.
    expect(status.lifecycle).not.toBeNull();
    const lifecycle = status.lifecycle as { events: { event: string }[] };
    expect(lifecycle.events.map((event) => event.event)).toEqual([
      "starting",
      "ready",
    ]);
    expect(lifecycle.events.every(isStrataLifecycleEvent)).toBe(true);
    expect(isStrataLifecycle(status.lifecycle)).toBe(true);
    // Éxito no es fallo: el contrato de fallo viene `null`.
    expect(status.failure).toBeNull();
  });

  it("isStrataServiceStatus acepta el ESTADO en FALLO realmente serializado por Rust", () => {
    expect(isStrataServiceStatus(failureGolden)).toBe(true);
    const status = failureGolden as {
      state: string;
      engine: string | null;
      exitCode: number | null;
      lifecycle: { events: { event: string }[] } | null;
      failure: {
        phase: string | null;
        exitCode: number | null;
        phrase: UiTextDto;
      } | null;
    };
    expect(status.state).toBe("error");
    expect(status.engine).toBe("strata");
    // El fallo lleva fase, código y frase LLANA (modo sencillo).
    expect(isStrataFailure(status.failure)).toBe(true);
    const failure = status.failure as {
      phase: string | null;
      exitCode: number | null;
      phrase: UiTextDto;
    };
    expect(failure.phase).toBe("startup");
    expect(failure.exitCode).toBe(6);
    // T3b 4b-3 (D6 A): texto con código; en español, la frase de siempre.
    expect(uiText(failure.phrase, ES)).toContain("no pudo arrancar");
    // La evidencia jsonl conservada declara el evento `failed`.
    expect(status.lifecycle?.events.map((event) => event.event)).toEqual([
      "failed",
    ]);
  });

  it("isStrataServiceStatus acepta el ARRANQUE con el modelo cargando (T1.8)", () => {
    expect(isStrataServiceStatus(loadingGolden)).toBe(true);
    const status = loadingGolden as { state: string; startingDetail: string | null };
    expect(status.state).toBe("starting");
    expect(status.startingDetail).toBe("loadingModel");
    // Los otros goldens declaran el subestado vacío (no se adivina).
    expect((statusGolden as { startingDetail: unknown }).startingDetail).toBeNull();
    expect((failureGolden as { startingDetail: unknown }).startingDetail).toBeNull();
  });

  it("la guarda exige `startingDetail` y su código cerrado (T1.8)", () => {
    const { startingDetail: _omitted, ...withoutKey } = loadingGolden as Record<string, unknown>;
    expect(isStrataServiceStatus(withoutKey)).toBe(false);
    expect(isStrataServiceStatus({ ...loadingGolden, startingDetail: "loading" })).toBe(false);
    expect(isStrataServiceStatus({ ...loadingGolden, startingDetail: true })).toBe(false);
  });

  it("las guardas rechazan formas inesperadas (jamás se pinta un evento inventado)", () => {
    // Evento con etiqueta ajena al código cerrado del ciclo de vida.
    expect(isStrataLifecycleEvent({ event: "otro-evento", pid: 1 })).toBe(false);
    // Evento sin etiqueta.
    expect(isStrataLifecycleEvent({ pid: 1 })).toBe(false);
    // Estado con motor inventado (no se adivina).
    expect(
      isStrataServiceStatus({
        ...(statusGolden as object),
        engine: "otro-motor",
      }),
    ).toBe(false);
    // Estado con una forma de evidencia inesperada.
    expect(
      isStrataServiceStatus({
        ...(statusGolden as object),
        lifecycle: { events: [{ event: "starting" }], garbageLines: "x" },
      }),
    ).toBe(false);
  });
});
