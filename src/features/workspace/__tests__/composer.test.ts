/**
 * Lógica pura del cuadro de escritura (T3, fase 3): alto del campo, chip de
 * motor y modelo, y aviso sin motor.
 */

import { describe, expect, it } from "vitest";
import {
  COMPOSER_MIN_HEIGHT_PX,
  composerHeight,
  composerMaxHeight,
  deriveEngineChip,
  deriveEngineNotice,
} from "../composer";
import type { WorkspaceEngineStatus } from "../engine-state";

describe("alto del campo", () => {
  it("crece con el texto entre el mínimo y el máximo; pasado el máximo, desplaza", () => {
    expect(composerHeight(10, 300)).toEqual({ height: COMPOSER_MIN_HEIGHT_PX, scrolls: false });
    expect(composerHeight(120, 300)).toEqual({ height: 120, scrolls: false });
    expect(composerHeight(300, 300)).toEqual({ height: 300, scrolls: false });
    expect(composerHeight(301, 300)).toEqual({ height: 300, scrolls: true });
  });

  it("el máximo es el 40 % de la ventana y nunca menor que el mínimo", () => {
    expect(composerMaxHeight(1000)).toBe(400);
    expect(composerMaxHeight(801)).toBe(320);
    expect(composerMaxHeight(50)).toBe(COMPOSER_MIN_HEIGHT_PX);
    expect(composerHeight(500, composerMaxHeight(50))).toEqual({
      height: COMPOSER_MIN_HEIGHT_PX,
      scrolls: true,
    });
  });
});

describe("chip de motor y modelo", () => {
  it("nombra el motor gestionado y el modelo verificado", () => {
    expect(deriveEngineChip({ engineKind: "basalt", experimental: false, modelId: "m" })).toEqual({
      engineName: "Basalt",
      modelName: "m",
    });
    expect(deriveEngineChip({ engineKind: "strata", experimental: false, modelId: null })).toEqual({
      engineName: "Strata",
      modelName: null,
    });
  });

  it("sin motor reconocible no adivina; en la ventana experimental es el motor de pruebas", () => {
    expect(deriveEngineChip({ engineKind: null, experimental: false, modelId: null }).engineName).toBeNull();
    expect(deriveEngineChip({ engineKind: "basalt", experimental: true, modelId: "x" }).engineName).toBe(
      "Motor de pruebas",
    );
  });
});

describe("aviso sin motor", () => {
  const silent: WorkspaceEngineStatus[] = [
    "unknown",
    "starting",
    "stopping",
    "verifying",
    "serviceReady",
    "modelChoice",
    "modelReady",
  ];

  it("sin motor o solo externo: texto llano con «Empezar» y «Tu motor»", () => {
    for (const status of ["noEngine", "externalOnly"] as const) {
      const notice = deriveEngineNotice(status, false);
      expect(notice?.actions).toEqual(["start", "engine"]);
      expect(notice?.text).toMatch(/motor/);
      expect(notice?.text).not.toMatch(/servicio|externo|supervisor|puerto/i);
    }
  });

  it("motor que no responde o error: solo «Tu motor»", () => {
    expect(deriveEngineNotice("unreachable", false)?.actions).toEqual(["engine"]);
    expect(deriveEngineNotice("error", false)?.actions).toEqual(["engine"]);
  });

  it("fuera de la app de escritorio: aviso sin accesos", () => {
    expect(deriveEngineNotice("unsupported", false)?.actions).toEqual([]);
  });

  it("mientras consulta, arranca, carga o está listo: sin aviso", () => {
    for (const status of silent) expect(deriveEngineNotice(status, false)).toBeNull();
  });

  it("ventana experimental: nunca aviso (sus páginas no existen allí)", () => {
    expect(deriveEngineNotice("noEngine", true)).toBeNull();
    expect(deriveEngineNotice("error", true)).toBeNull();
  });
});
