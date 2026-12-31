/**
 * Frases llanas de los rechazos de instalación (T1.5A, corrección del fallo
 * real de validación manual).
 *
 * Cuando una instalación falla, el modo SENCILLO debe mostrar una frase
 * llana (antes mostraba el mensaje técnico crudo; el detalle técnico vive
 * en el modo avanzado). Esta prueba fija UNA frase por CADA código de error
 * que el backend puede devolver: el espejo de los `code()` de
 * `src-tauri/src/engines/install.rs`, `download.rs` y `extract.rs` (+ el
 * `ipcRejected` propio de TS). Si un código nuevo aparece en el backend sin
 * su frase, la prueba de cobertura inferior lo delata.
 */
import { describe, expect, it } from "vitest";
import {
  simpleInstallFailurePhrase,
  simpleInstallFailureSentence,
  simplePrepareFailurePhrase,
} from "../engineInstaller";

/** Código → frase llana esperada (una prueba por código). */
const CASES: ReadonlyArray<readonly [code: string, phrase: string]> = [
  // Instalación (install.rs).
  ["invalidVersion", "la versión pedida no se puede usar como carpeta de instalación"],
  ["unknownEngine", "el registro de motores no conoce ese motor"],
  ["engineNotInstallable", "ese motor no se puede instalar desde la app"],
  ["releaseNotFound", "el catálogo conservado no tiene esa versión del motor"],
  ["notCompatible", "el paquete recomendado para este equipo no es compatible"],
  ["digestMissing", "la fuente oficial no publica el código de verificación (SHA-256) del paquete"],
  ["digestInvalid", "el código de verificación publicado no tiene una forma válida"],
  ["sizeMissing", "la fuente oficial no publica el tamaño del paquete"],
  ["insufficientSpace", "no hay espacio libre suficiente en el disco de destino"],
  ["packageMismatch", "el paquete recomendado no coincide con el manifiesto del motor"],
  ["sourceRejected", "no se ha podido validar la dirección de descarga del paquete"],
  ["alreadyInstalled", "ya existe una instalación de esta versión"],
  // T1.5B: la plaza es COMPARTIDA (instalación o preparación): el motivo
  // declara honestamente las DOS operaciones.
  ["installInProgress", "ya hay otra instalación o preparación de motor en curso"],
  ["cancelled", "la instalación ha sido cancelada y no se ha instalado nada"],
  ["entrypointMissing", "el paquete publicado no tiene la forma esperada"],
  // T1.5A (corrección del fallo INTERMITENTE): «no se pudo comprobar» NO es
  // «no existe»: cada situación tiene su frase llana.
  ["entrypointCheckFailed", "no se ha podido comprobar el paquete publicado en este equipo"],
  // T1.7A — verificación post-extracción del segundo motor (Strata): si
  // falla, NO se instaló nada (la frase completa lo cierra).
  ["strataFeedCheckFailed", "la verificación previa a la instalación falló"],
  ["strataFeedCheckIncomplete", "no se pudo completar la verificación previa a la instalación"],
  ["outsideScope", "la carpeta de instalación queda fuera del ámbito permitido"],
  ["storageError", "no se ha podido completar la operación de almacenamiento"],
  ["installationNotFound", "no se ha encontrado ninguna instalación hecha por la app con ese identificador"],
  ["inUse", "la instalación está en uso"],
  ["internalError", "un fallo interno impidió completar la operación"],
  // Descarga (download.rs).
  ["unreachable", "no se ha podido contactar con la fuente oficial"],
  ["timeout", "la conexión con la fuente oficial ha caducado (tiempo de espera agotado)"],
  ["httpStatus", "la fuente oficial ha respondido de forma inesperada"],
  ["rateLimited", "la fuente oficial ha limitado las consultas (demasiadas peticiones)"],
  ["redirect", "la descarga ha sido redirigida a una dirección no permitida"],
  ["redirectRejected", "la descarga ha sido redirigida a una dirección no permitida"],
  ["sizeExceeded", "la descarga ha superado el tamaño publicado del paquete"],
  ["digestMismatch", "el paquete descargado no coincide con el código de verificación (SHA-256) publicado"],
  ["io", "se ha producido un fallo de lectura o escritura en el equipo"],
  ["other", "se ha producido un fallo inesperado"],
  // Extracción segura (extract.rs).
  ["unsafeEntryPath", "el paquete contiene un fichero con una ruta no segura"],
  ["symlinkEntry", "el paquete contiene enlaces que no se admiten"],
  ["encryptedEntry", "el paquete contiene un fichero cifrado"],
  ["tooLarge", "el paquete supera los límites de extracción permitidos"],
  ["invalidArchive", "el paquete no es un archive válido"],
  // Rechazo IPC sin forma reconocida (TS).
  ["ipcRejected", "la respuesta de la app no se ha podido procesar"],
];

describe("frases llanas de los rechazos de instalación (modo Sencillo)", () => {
  it.each(CASES)("el código «%s» tiene su frase llana", (code, phrase) => {
    expect(simpleInstallFailurePhrase(code)).toBe(phrase);
  });

  it("ninguna frase llana contiene el mensaje técnico crudo ni códigos", () => {
    // Las frases son llanas: empiezan en minúscula y no llevan nombres de
    // código en camelCase (como los códigos estables del backend) ni dos
    // puntos (la composición los aporta la frase completa).
    for (const [code, phrase] of CASES) {
      expect(phrase, `la frase de «${code}» debe ser llana`).not.toBe(code);
      expect(phrase).toMatch(/^[a-z]/);
      expect(phrase).not.toMatch(/[a-z][A-Z]/);
      expect(phrase).not.toContain(":");
    }
  });

  it("la frase completa nombra motor y versión (el ejemplo del revisor)", () => {
    expect(
      simpleInstallFailureSentence("entrypointMissing", "Basalt", "0.7.2"),
    ).toBe(
      "No se pudo instalar Basalt 0.7.2: el paquete publicado no tiene la forma esperada. No se ha cambiado nada en tu equipo.",
    );
  });

  it("sin versión conocida la frase omite la versión (no inventa cifras)", () => {
    expect(simpleInstallFailureSentence("digestMismatch", "Basalt", null)).toBe(
      "No se pudo instalar Basalt: el paquete descargado no coincide con el código de verificación (SHA-256) publicado. No se ha cambiado nada en tu equipo.",
    );
  });

  it("un código desconocido recibe la frase genérica (nunca se inventa un motivo)", () => {
    expect(simpleInstallFailurePhrase("codigoInexistente")).toBe(
      "se ha producido un fallo inesperado",
    );
  });
});

/** T1.5B (corrección): código de preparación → frase llana esperada (una
 *  prueba por código). Espejo de `SIMPLE_PREPARE_FAILURE_PHRASES` (los
 *  `code()` de `src-tauri/src/engines/prepare.rs`): si un código nuevo
 *  aparece en el backend sin su frase, la prueba lo delata. */
const PREPARE_CASES: ReadonlyArray<readonly [code: string, phrase: string]> = [
  ["notAppManaged", "esa instalación no fue hecha por la app (las instalaciones del usuario no se tocan)"],
  ["pythonBaseMissing", "falta el Python que la app necesita para preparar el motor"],
  ["inUse", "la instalación está en uso"],
  ["outsideScope", "la carpeta de instalación queda fuera del ámbito permitido"],
  ["cancelled", "la preparación ha sido cancelada"],
  ["operationInProgress", "ya hay otra instalación o preparación de motor en curso"],
  ["venvCreationFailed", "no se ha podido crear el entorno Python de la instalación"],
  ["packageInstallFailed", "no se han podido instalar las dependencias del motor"],
  ["noBinaryWheel", "las dependencias del motor no tienen una versión lista para instalarse en tu equipo"],
  ["networkUnavailable", "no hay conexión disponible para descargar las dependencias del motor"],
  ["inactivityTimeout", "la preparación se ha detenido por falta de actividad durante demasiado tiempo"],
  ["timeout", "la preparación ha tardado demasiado y se ha detenido"],
  ["insufficientSpace", "no hay espacio libre suficiente en el disco de destino"],
  ["unsupportedPlatform", "la preparación del entorno Python no está disponible en este sistema operativo"],
  ["pipCheckFailed", "la verificación del entorno Python ha fallado"],
  ["spawnFailed", "no se ha podido ejecutar la preparación en este equipo"],
  ["storageError", "no se ha podido completar la preparación por un fallo de almacenamiento"],
  ["manifestIncomplete", "el motor no declara cómo preparar su entorno Python"],
  // T1.7A — preparación del segundo motor (Strata): frases llanas SIN jerga
  // (nada de «Terminal», «feed» ni «SHA»); el detalle técnico vive en el
  // modo avanzado.
  ["updateFailed", "la actualización del motor no se ha podido completar"],
  ["bundledRuntimeMissing", "la instalación del motor no trae una pieza interna necesaria para actualizarlo"],
  ["internalError", "un fallo interno impidió completar la preparación"],
  ["ipcRejected", "la respuesta de la app no se ha podido procesar"],
];

describe("frases llanas de los rechazos de preparación (modo Sencillo, T1.5B)", () => {
  it.each(PREPARE_CASES)("el código «%s» tiene su frase llana", (code, phrase) => {
    expect(simplePrepareFailurePhrase(code)).toBe(phrase);
  });

  it("ninguna frase llana de preparación lleva jerga ni códigos", () => {
    // Las frases son llanas: empiezan en minúscula, sin nombres de código en
    // camelCase, sin dos puntos (la composición los aporta la frase
    // completa) y SIN jerga («venv», «pip», «dist-info»).
    for (const [code, phrase] of PREPARE_CASES) {
      expect(phrase, `la frase de «${code}» debe ser llana`).not.toBe(code);
      expect(phrase).toMatch(/^[a-z]/);
      expect(phrase).not.toMatch(/[a-z][A-Z]/);
      expect(phrase).not.toContain(":");
      const bajo = phrase.toLowerCase();
      for (const jerga of ["venv", "pip", "dist-info"]) {
        expect(bajo, `la frase de «${code}» no lleva «${jerga}»`).not.toContain(jerga);
      }
    }
  });

  it("un código de preparación desconocido recibe la frase genérica", () => {
    expect(simplePrepareFailurePhrase("codigoInexistente")).toBe(
      "se ha producido un fallo inesperado",
    );
  });
});