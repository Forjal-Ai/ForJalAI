/**
 * Generación de identificadores de identidad (Fase 2.1E.3B.6.4-A, T1).
 *
 * Los ids de conversación y de mensaje son las **claves primarias** del
 * almacén local (`src-tauri/src/storage/schema.rs`): su unicidad no es un
 * detalle de presentación, es la identidad de las filas. Hasta 3B.6.3-B el
 * controlador los generaba con un contador **por instancia** (`conv-1`,
 * `msg-1`, …), que vuelve a cero en cada arranque: la segunda sesión reemitía
 * ids ya escritos. El almacén rechaza el `create` duplicado, pero sí acepta un
 * `appendMessage` sobre una conversación existente, de modo que el riesgo real
 * era escribir mensajes de una sesión dentro de la conversación de otra.
 *
 * Reglas de este módulo (verificadas por `ids.test.ts`):
 * - Un id es un **UUID v4 canónico** (36 caracteres, `8-4-4-4-12`, minúsculas).
 * - La entropía viene de una fuente **criptográficamente segura**:
 *   `crypto.randomUUID()` cuando el entorno lo expone —Node ≥ 19 y el WebView2
 *   de Chromium ≥ 92 lo exponen, verificado por prueba— y, si no, 16 bytes de
 *   `crypto.getRandomValues()` con los bits de versión y variante de RFC 4122
 *   fijados a mano.
 * - Prohibido `Math.random()`, marcas de tiempo y contadores: la probabilidad
 *   de colisión no puede depender de cuántas instancias o sesiones haya.
 * - Si el entorno no ofrece ninguna de las dos fuentes, se DECLARA el fallo con
 *   un error propio; nunca se degrada en silencio a un generador débil.
 *
 * Compatibilidad con el almacén: el formato encaja en `validate_id` de
 * `store.rs` (no vacío, sin caracteres de control, longitud <= 128).
 */

/** Fábrica de ids inyectable: el controlador la usa para cada conversación y
 *  cada mensaje. En pruebas se sustituye por una secuencia determinista. */
export type IdFactory = () => string;

/** UUID v4 canónico: versión 4 (`4` al inicio del tercer grupo) y variante
 *  RFC 4122 (`8`, `9`, `a` o `b` al inicio del cuarto). */
const CANONICAL_UUID_V4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

/** Lo que este módulo necesita del entorno criptográfico (detectado en tiempo
 *  de ejecución; ningún import de `node:crypto`: el mismo código corre en el
 *  WebView2 de Tauri y en Node). */
interface CryptoLike {
  randomUUID?: () => string;
  getRandomValues?: (buffer: Uint8Array) => Uint8Array;
}

/** Fuente mínima de bytes aleatorios (inyectable para pruebas deterministas). */
export interface ByteSource {
  getRandomValues(buffer: Uint8Array): Uint8Array;
}

export function isCanonicalUuidV4(value: string): boolean {
  return CANONICAL_UUID_V4.test(value);
}

/**
 * UUID v4 a partir de 16 bytes de la fuente dada, con versión y variante
 * impuestas (los bits aleatorios restantes son los 122 bits de entropía).
 * No añade entropía propia: si la fuente no es criptográfica, el resultado
 * tampoco lo es; el llamante es responsable de elegir una fuente segura.
 */
export function uuidV4FromBytes(source: ByteSource): string {
  const bytes = new Uint8Array(16);
  source.getRandomValues(bytes);
  bytes[6] = (bytes[6] & 0x0f) | 0x40; // versión 4
  bytes[8] = (bytes[8] & 0x3f) | 0x80; // variante RFC 4122
  let hex = "";
  for (let i = 0; i < bytes.length; i += 1) {
    hex += bytes[i].toString(16).padStart(2, "0");
  }
  const groups = [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)];
  return groups.join("-");
}

/** Fallo declarado: el entorno no ofrece ninguna fuente de aleatoriedad
 *  criptográfica. Se prefiere parar la creación de conversaciones a devolver
 *  ids previsibles. */
export class SecureRandomUnavailableError extends Error {
  readonly code = "secureRandomUnavailable";
  constructor() {
    super(
      "El entorno no expone `crypto.randomUUID()` ni `crypto.getRandomValues()`; " +
        "no se generan identificadores sin fuente criptográfica.",
    );
    this.name = "SecureRandomUnavailableError";
  }
}

/**
 * Fábrica por defecto del controlador: UUID v4 criptográficos, únicos entre
 * instancias, sesiones y reinicios. Valida la forma en cada llamada: si el
 * entorno anuncia `randomUUID` y devuelve otra cosa, se declara el fallo en
 * vez de propagar un id que el almacén podría rechazar.
 */
export function createSecureIdFactory(): IdFactory {
  const cryptoObject = (globalThis as { crypto?: CryptoLike }).crypto;
  if (typeof cryptoObject?.randomUUID === "function") {
    const randomUUID = cryptoObject.randomUUID;
    return () => {
      const candidate = randomUUID.call(cryptoObject);
      if (typeof candidate !== "string" || !isCanonicalUuidV4(candidate)) {
        throw new SecureRandomUnavailableError();
      }
      return candidate;
    };
  }
  if (typeof cryptoObject?.getRandomValues === "function") {
    const getRandomValues = cryptoObject.getRandomValues;
    const source: ByteSource = {
      getRandomValues: (buffer: Uint8Array): Uint8Array =>
        getRandomValues.call(cryptoObject, buffer),
    };
    return () => uuidV4FromBytes(source);
  }
  throw new SecureRandomUnavailableError();
}
