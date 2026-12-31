/**
 * T0.I2 — Prueba negativa de TYPES del contrato de composición del runtime
 * de almacenamiento (`storageRuntime.ts`).
 *
 * Este archivo NO lo ejecuta Vitest (su patrón de inclusión solo casa con
 * archivos `.test.ts`/`.test.tsx`, y este es `.types.ts`): lo comprueba
 * `tsc` —el primer paso de `npm run build`—, con el mismo criterio que
 * `historyGateGuard.types.ts` en T0.I1. Cada `@ts-expect-error` marca una
 * construcción que NO debe compilar; si el contrato se debilita, la
 * directiva queda SIN uso y `tsc` falla con "Unused '@ts-expect-error'
 * directive".
 *
 * Los valores son `declare const`: no tienen contrapartida en runtime porque
 * aquí nada se instancia de verdad. Las pruebas de runtime viven en
 * `storageRuntime.test.ts`.
 */

import {
  ConversationController,
  type HistoryGate,
  type InferenceTransport,
} from "../inferenceController";
import type { ConversationHydrator } from "../storageHydration";
import type { ConversationReconciler } from "../storageReconciliation";
import {
  createStorageRuntime,
  type StorageRuntime,
  type StorageRuntimeHandle,
  type StorageRuntimeInitResult,
  type StorageRuntimeOptions,
} from "../storageRuntime";

declare const transport: InferenceTransport;
declare const result: StorageRuntimeInitResult;

/* ─────────────── Construcciones VÁLIDAS (deben compilar) ─────────────── */

// Opciones completas del launcher: puerto + transporte + inyecciones de
// pruebas (timeout del sondeo, reloj, ids).
const validOptions: StorageRuntimeOptions = {
  port: null as unknown as StorageRuntimeOptions["port"],
  transport,
  profileId: "profile-a",
  idFactory: () => "id",
  now: () => 0,
  statusTimeoutMs: 10,
};
const handle: StorageRuntimeHandle = createStorageRuntime(validOptions);

// El launcher se construye con opciones mínimas (puerto + transporte).
const minimalHandle = createStorageRuntime({
  port: validOptions.port,
  transport,
});
void minimalHandle;

// La costura de construcción (SOLO pruebas) recibe las opciones exactas que
// el runtime pasaría a los constructores reales; si lanza, la inicialización
// falla en esa fase. El tipo la admite con la forma real de las opciones.
const overriddenHandle = createStorageRuntime({
  port: validOptions.port,
  transport,
  constructionOverrides: {
    hydrator: (options) => {
      void options.controller;
      void options.storage;
      throw new Error("fallo de construcción inyectado");
    },
    reconciler: (options) => {
      void options.port;
      void options.controller;
      void options.reload;
      void options.hydrationPending;
      throw new Error("fallo de construcción inyectado");
    },
  },
});
void overriddenHandle;

// La puerta del handle es una `HistoryGate` legible (función de id a
// veredicto o `null`), expuesta para LECTURA: sin setter público.
const compositionGate: HistoryGate = handle.gate;
void compositionGate("conv-1");

// El resultado es una unión discriminada por `ok`: ambas ramas son válidas.
if (result.ok) {
  const runtime: StorageRuntime = result.runtime;
  const controller: ConversationController = runtime.controller;
  const hydrator: ConversationHydrator = runtime.hydrator;
  const reconciler: ConversationReconciler = runtime.reconciler;
  void controller;
  void hydrator;
  void reconciler;
  runtime.dispose();
} else {
  const failure = result.failure;
  void failure.phase;
  void failure.code;
  void failure.message;
}

// `initialize()` devuelve SIEMPRE la misma promesa estable; el tipo no
// admite una segunda forma de resultado.
const initialized = handle.initialize();
void initialized;

/* ─────────── Construcciones INVÁLIDAS (no deben compilar) ─────────── */

// Sin puerto: la composición NO existe sin almacén (no hay modo memoria en
// el runtime: eso es el controlador suelto, fuera de I2).
// @ts-expect-error T0.I2
createStorageRuntime({ transport });
// @ts-expect-error T0.I2
createStorageRuntime({ port: validOptions.port });

// Puerto con tipo incorrecto: no es `ConversationStoragePort`.
// @ts-expect-error T0.I2
createStorageRuntime({ port: "no-es-un-puerto", transport });

// Transporte con tipo incorrecto.
// @ts-expect-error T0.I2
createStorageRuntime({ port: validOptions.port, transport: 42 });

// El timeout del sondeo es número; una cadena no es un timeout.
// @ts-expect-error T0.I2
createStorageRuntime({ port: validOptions.port, transport, statusTimeoutMs: "pronto" });

// El reloj inyectable es función; un número no es un reloj.
// @ts-expect-error T0.I2
createStorageRuntime({ port: validOptions.port, transport, now: 123 });

// La fábrica de ids es función; un objeto no es una fábrica.
// @ts-expect-error T0.I2
createStorageRuntime({ port: validOptions.port, transport, idFactory: {} });

// El perfil gestionado es cadena o `null`; un número no es un perfil.
// @ts-expect-error T0.I2
createStorageRuntime({ port: validOptions.port, transport, profileId: 7 });

// El runtime NO se construye directamente con `new`: es una interfaz de
// composición devuelta por la inicialización exitosa.
// @ts-expect-error T0.I2
new StorageRuntime();

// Un `StorageRuntime` no tiene setters públicos: los componentes son de solo
// lectura. La puerta se enlaza de forma diferida DENTRO de la inicialización,
// nunca desde fuera: el `gate` del handle también es de solo lectura.
declare const runtime: StorageRuntime;
// @ts-expect-error T0.I2 el hidratador es de solo lectura
runtime.hydrator = null;
// @ts-expect-error T0.I2 el controlador es de solo lectura
runtime.controller = null;
// @ts-expect-error T0.I2 la puerta del handle es de solo lectura
handle.gate = null;

// La costura de construcción exige funciones: un número no es un override.
// @ts-expect-error T0.I2
createStorageRuntime({ port: validOptions.port, transport, constructionOverrides: { hydrator: 42 } });
