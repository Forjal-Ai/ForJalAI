/**
 * Procedencia de los perfiles (T6, 1d) con la salida real de Rust
 * (`profile_origin.rs`): el sobre de siempre más `origin`.
 */
import { describe, expect, it } from "vitest";
import golden from "./fixtures/profiles_list.golden.json";
import { profileOrigin } from "../profiles";
import { isStrataProfileEnvelope } from "../strataService";

describe("procedencia de los perfiles", () => {
  it("las dos listas de Rust la traen sin estropear el perfil", () => {
    expect(golden.basalt.map(profileOrigin)).toEqual(["external"]);
    expect(golden.strata.map(profileOrigin)).toEqual(["app"]);
    expect(golden.strata.every(isStrataProfileEnvelope)).toBe(true);
    expect(golden.basalt[0]!.profile.modelPath).toBe("E:\\suelto\\c.basalt");
  });

  it("lo que falta o no se reconoce no se da por nuestro", () => {
    expect(profileOrigin({})).toBe("external");
    expect(profileOrigin({ origin: "APP" })).toBe("external");
    expect(profileOrigin({ origin: null })).toBe("external");
  });
});
