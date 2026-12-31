/** Nombres llanos de «Tu motor» (T1.8): etiqueta del catálogo y versión
 *  de la instalación del perfil; sin coincidencia no se adivina. */
import { describe, expect, it } from "vitest";
import strataCatalogGolden from "./fixtures/strata_model_catalog.golden.json";
import type { StrataCatalogRowDto } from "../strataModels";
import type { EngineInstallationDto } from "../engineInstallations";
import {
  exeVersion,
  engineWithVersion,
  strataCatalogLabel,
  strataLabelForModelId,
  strataProfileVersion,
} from "../engineDisplay";

const rows = strataCatalogGolden.rows as unknown as StrataCatalogRowDto[];

function installation(
  engineId: string,
  exePath: string,
  version: string | null,
): EngineInstallationDto {
  return {
    id: `${engineId}-${version}`,
    engineId,
    exePath,
    version,
    versionBasis: "known",
    platform: "windows",
    verification: "exeExists",
    compatibility: "unknown",
    source: "appInstallation",
  };
}

describe("engineDisplay", () => {
  it("traduce familia + modelo y el modelId de Strata a la etiqueta del catálogo", () => {
    expect(strataCatalogLabel(rows, "inkling-2-mini", "GSQ-RCO-IQ3_S")).toBe(
      "Inkling-2-Mini GSQ-RCO-IQ3_S",
    );
    expect(strataLabelForModelId(rows, "inkling-2-mini-gsq-rco-iq3_s")).toBe(
      "Inkling-2-Mini GSQ-RCO-IQ3_S",
    );
    expect(strataCatalogLabel(rows, "inkling-2-mini", "NO-EXISTE")).toBeNull();
    expect(strataLabelForModelId(rows, "modelo-raro")).toBeNull();
    expect(strataLabelForModelId(null, "inkling-2-mini-gsq-rco-iq3_s")).toBeNull();
  });

  it("saca la versión de la instalación que usa el perfil", () => {
    const list = [
      installation("basalt", "C:\\Apps\\engines\\basalt\\0.7.2\\bin\\basalt.exe", "0.7.2"),
      installation("strata", "C:\\Apps\\engines\\strata\\0.2.29\\bin\\strata.cmd", "0.2.29"),
    ];
    expect(exeVersion(list, "basalt", "c:/apps/engines/basalt/0.7.2/bin/basalt.exe")).toBe("0.7.2");
    // El mismo programa no puede ser de otro motor.
    expect(exeVersion(list, "llama-cpp", "c:/apps/engines/basalt/0.7.2/bin/basalt.exe")).toBeNull();
    expect(strataProfileVersion(list, "C:\\Apps\\engines\\strata\\0.2.29")).toBe("0.2.29");
    expect(strataProfileVersion(list, "C:\\Otra\\strata")).toBeNull();
    expect(exeVersion(null, "basalt", "C:\\x.exe")).toBeNull();
  });

  it("compone «Motor versión» y, sin versión, solo el motor", () => {
    expect(engineWithVersion("Strata", "0.2.29")).toBe("Strata 0.2.29");
    expect(engineWithVersion("Basalt", null)).toBe("Basalt");
  });
});
