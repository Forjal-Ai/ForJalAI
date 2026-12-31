/**
 * Alertas de las respuestas de Rust con forma inesperada (T3b, regresión de
 * la app real): salían en español con la interfaz en inglés.
 */
import { describe, expect, it } from "vitest";
import { EN, ES } from "../../i18n";
import {
  ContractShapeError,
  contractShapeMessage,
  errorText,
  localizeAppMessage,
  type ContractKey,
} from "../contractError";
import { describeRejection } from "../profiles";

const KEYS = Object.keys(ES.t.contract.shape) as ContractKey[];

describe("alertas de forma inesperada", () => {
  it("cada alerta tiene su frase en los dos idiomas, distinta de las demás", () => {
    expect(KEYS.length).toBeGreaterThanOrEqual(25);
    expect(new Set(KEYS.map((key) => ES.t.contract.shape[key])).size).toBe(KEYS.length);
    for (const key of KEYS) {
      expect(EN.t.contract.shape[key], key).toMatch(/^The backend returned .+\.$/);
      expect(EN.t.contract.shape[key], key).not.toMatch(/[áéíóúñ¿¡«»]/);
    }
  });

  it("el error lleva el texto español (el de los registros) y se pinta en el idioma de la interfaz", () => {
    for (const key of KEYS) {
      const error = new ContractShapeError(key);
      expect(error.contract).toBe(key);
      expect(error.message).toBe(contractShapeMessage(key));
      expect(errorText(error, ES)).toBe(ES.t.contract.shape[key]);
      expect(errorText(error, EN)).toBe(EN.t.contract.shape[key]);
      // También cuando otra capa la envolvió y solo queda el mensaje.
      expect(localizeAppMessage(error.message, EN)).toBe(EN.t.contract.shape[key]);
      expect(describeRejection(error, EN)).toBe(EN.t.contract.shape[key]);
      expect(describeRejection({ code: "ipcRejected", message: error.message }, EN)).toBe(
        EN.t.contract.shape[key],
      );
    }
  });

  it("los mensajes de Rust y del sistema pasan tal cual", () => {
    const rust = "El ejecutable «otro.exe» no corresponde a ningún motor integrado del registro.";
    expect(localizeAppMessage(rust, EN)).toBe(rust);
    expect(errorText(new Error(rust), EN)).toBe(rust);
    expect(errorText("texto suelto", EN)).toBe("texto suelto");
    expect(describeRejection({ code: "x", message: rust }, EN)).toBe(rust);
  });

  it("sin respuesta legible: la frase de reserva en el idioma de la interfaz", () => {
    expect(describeRejection(undefined, EN)).toBe(EN.t.contract.noResponse);
    expect(describeRejection(undefined)).toBe(ES.t.contract.noResponse);
  });

  it("ninguna llamada a Rust escribe ya la alerta a mano en español", () => {
    // Las fuentes de `src/lib` tal cual (Vite las da como texto).
    const sources = import.meta.glob("../*.{ts,tsx}", {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    expect(Object.keys(sources).length).toBeGreaterThan(20);
    const offenders = Object.entries(sources)
      .filter(([, text]) => /"El backend (devolvió|no respondió)/.test(text))
      .map(([name]) => name);
    expect(offenders).toEqual([]);
  });
});
