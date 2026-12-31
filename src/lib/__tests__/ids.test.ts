/**
 * Fábrica de identificadores de identidad (Fase 2.1E.3B.6.4-A, T1).
 *
 * Aquí se fija lo que el controlador delega: la entropía y la forma de los ids.
 * No hay mocks del controlador —eso lo cubre `conversationIdentity.test.ts`—,
 * solo las reglas del módulo: formato canónico, unicidad sin contador, bits de
 * versión/variante impuestos, y DECLARACIÓN de fallo cuando el entorno no
 * ofrece ninguna fuente criptográfica (jamás degradar en silencio a un
 * generador previsible).
 */

import { afterEach, describe, expect, it } from "vitest";
import {
  SecureRandomUnavailableError,
  createSecureIdFactory,
  isCanonicalUuidV4,
  uuidV4FromBytes,
  type ByteSource,
} from "../ids";

const CANONICAL_UUID_V4 =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

/** Fuente de bytes determinista: los mismos bytes, el mismo uuid. */
function fixedBytes(...values: number[]): ByteSource {
  const bytes = Uint8Array.from(values);
  return {
    getRandomValues(buffer: Uint8Array): Uint8Array {
      buffer.set(bytes.subarray(0, Math.min(buffer.length, bytes.length)));
      return buffer;
    },
  };
}

/** Fuente pseudorandom determinista: basta para probar la ruta de reserva. */
function counterSource(seed: number): ByteSource {
  let next = seed;
  return {
    getRandomValues(buffer: Uint8Array): Uint8Array {
      for (let i = 0; i < buffer.length; i += 1) {
        next = (next * 1103515245 + 12345) % 2147483648;
        buffer[i] = (next >>> 8) & 0xff;
      }
      return buffer;
    },
  };
}

describe("isCanonicalUuidV4", () => {
  it("acepta uuid v4 canónicos y rechaza lo demás", () => {
    expect(isCanonicalUuidV4("3f2504e0-4f89-41d3-9a0c-0305e82c3301")).toBe(true);
    expect(isCanonicalUuidV4("00000000-0000-4000-8000-000000000000")).toBe(true);
    // Versión distinta, variante distinta, mayúsculas, longitudes torcidas.
    expect(isCanonicalUuidV4("3f2504e0-4f89-11d3-9a0c-0305e82c3301")).toBe(false);
    expect(isCanonicalUuidV4("3f2504e0-4f89-41d3-0a0c-0305e82c3301")).toBe(false);
    expect(isCanonicalUuidV4("3F2504E0-4F89-41D3-9A0C-0305E82C3301")).toBe(false);
    expect(isCanonicalUuidV4("3f2504e0-4f89-41d3-9a0c-0305e82c330")).toBe(false);
    expect(isCanonicalUuidV4("conv-1")).toBe(false);
    expect(isCanonicalUuidV4("")).toBe(false);
  });
});

describe("uuidV4FromBytes", () => {
  it("impone los bits de versión y variante sobre cualquier entrada", () => {
    // Bytes deliberadamente incompatibles con v4: deben quedar normalizados.
    const uuid = uuidV4FromBytes(fixedBytes(0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
      0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff));
    expect(uuid).toMatch(CANONICAL_UUID_V4);
    expect(uuid).toBe("ffffffff-ffff-4fff-bfff-ffffffffffff");
  });

  it("es determinista para los mismos bytes y conserva los bits aleatorios", () => {
    const bytes = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    const first = uuidV4FromBytes(fixedBytes(...bytes));
    const second = uuidV4FromBytes(fixedBytes(...bytes));
    expect(second).toBe(first);
    expect(first).toBe("00010203-0405-4607-8809-0a0b0c0d0e0f");
    // Solo cambian los bits de versión (octeto 6) y variante (octeto 8).
    expect(first.slice(14, 15)).toBe("4");
    expect(first.slice(19, 20)).toBe("8");
  });

  it("produce ids canónicos a partir de una fuente byte a byte", () => {
    const source = counterSource(7);
    const ids = Array.from({ length: 500 }, () => uuidV4FromBytes(source));
    expect(new Set(ids).size).toBeGreaterThan(490);
    for (const id of ids) expect(id).toMatch(CANONICAL_UUID_V4);
  });
});

describe("createSecureIdFactory", () => {
  const originalCrypto = Object.getOwnPropertyDescriptor(globalThis, "crypto");

  afterEach(() => {
    if (originalCrypto !== undefined) {
      Object.defineProperty(globalThis, "crypto", originalCrypto);
    }
  });

  it("emite uuid v4 únicos sin ningún contador por instancia", () => {
    const factory = createSecureIdFactory();
    const ids = Array.from({ length: 20_000 }, () => factory());
    expect(new Set(ids).size).toBe(20_000);
    for (const id of ids) {
      expect(id).toMatch(CANONICAL_UUID_V4);
      expect(id.length).toBe(36);
    }
  });

  it("dos fábricas distintas de la misma instancia no producen ids comunes", () => {
    // El punto del diseño: la unicidad no depende de estado por instancia.
    const first = createSecureIdFactory();
    const second = createSecureIdFactory();
    const idsFirst = Array.from({ length: 1000 }, () => first());
    const idsSecond = Array.from({ length: 1000 }, () => second());
    expect(idsFirst.some((id) => idsSecond.includes(id))).toBe(false);
  });

  it("usa la ruta de reserva cuando el entorno solo expone getRandomValues", () => {
    const source = counterSource(42);
    Object.defineProperty(globalThis, "crypto", {
      configurable: true,
      value: { getRandomValues: (buffer: Uint8Array) => source.getRandomValues(buffer) },
    });
    const factory = createSecureIdFactory();
    const ids = Array.from({ length: 200 }, () => factory());
    for (const id of ids) expect(id).toMatch(CANONICAL_UUID_V4);
    expect(new Set(ids).size).toBeGreaterThan(190);
  });

  it("declara el fallo si el entorno no ofrece fuente criptográfica", () => {
    Object.defineProperty(globalThis, "crypto", {
      configurable: true,
      value: {},
    });
    expect(() => createSecureIdFactory()).toThrow(SecureRandomUnavailableError);
  });

  it("declara el fallo si crypto anuncia randomUUID y devuelve otra forma", () => {
    // `Math.random` disfrazada: un entorno así no puede dar identidad.
    Object.defineProperty(globalThis, "crypto", {
      configurable: true,
      value: { randomUUID: () => `conv-${Math.floor(Math.random() * 1000)}` },
    });
    const factory = createSecureIdFactory();
    expect(() => factory()).toThrow(SecureRandomUnavailableError);
  });
});
