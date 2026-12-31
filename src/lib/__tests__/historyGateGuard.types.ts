/**
 * T0.I1 — Prueba negativa de TYPES del contrato de construcción del
 * `ConversationController` (unión discriminada por `storage`).
 *
 * Este archivo NO lo ejecuta Vitest (su patrón de inclusión solo casa con
 * archivos `.test.ts`/`.test.tsx`, y este es `.types.ts`): lo comprueba
 * `tsc` —el primer paso de `npm run build`—, que es exactamente la
 * comprobación real del compilador que exige el contrato. Cada
 * `@ts-expect-error` marca una construcción que
 * NO debe compilar; si la unión se debilita y la construcción vuelve a ser
 * válida, la directiva queda SIN uso y `tsc` falla con "Unused
 * '@ts-expect-error' directive".
 *
 * Los valores son `declare const`: no tienen contrapartida en runtime porque
 * aquí nada se instancia de verdad. Las pruebas de runtime del mismo contrato
 * viven en `historyGateGuard.test.ts`.
 */

import {
  ConversationController,
  type HistoryGate,
  type InferenceTransport,
} from "../inferenceController";
import type { ConversationStoragePort } from "../storage";

declare const transport: InferenceTransport;
declare const port: ConversationStoragePort;
declare const gate: HistoryGate;

/* ─────────────── Construcciones VÁLIDAS (deben compilar) ─────────────── */

// Modo memoria: sin puerto y sin puerta. Comportamiento 3B.4 intacto.
new ConversationController({ transport });
// Modo memoria con puerta cableada: composición existente de T3 —un
// hidratador sin puerto puede declararse y bloquear envíos con
// `historyStorageUnavailable` (storageHydration.test.ts).
new ConversationController({ transport, historyGate: gate });
// Modo persistido: puerto + puerta funcional. La única forma de construir
// con almacenamiento.
new ConversationController({ transport, storage: port, historyGate: gate });

/* ─────────── Construcciones INVÁLIDAS (no deben compilar) ─────────── */

// Persistido SIN puerta: el defecto que I1 impide por tipos.
// @ts-expect-error T0.I1
new ConversationController({ transport, storage: port });
// Persistido con puerta `null`: no es una función que responda veredictos.
// @ts-expect-error T0.I1
new ConversationController({ transport, storage: port, historyGate: null });
// Persistido con puerta `undefined`: ausencia de puerta, no otra cosa.
// @ts-expect-error T0.I1
new ConversationController({ transport, storage: port, historyGate: undefined });
// Persistido con una puerta que no es función (el runtime la rechaza con
// `storageGateMissing`; los tipos la descartan antes).
// @ts-expect-error T0.I1
new ConversationController({ transport, storage: port, historyGate: "no-es-una-función" });
// @ts-expect-error T0.I1
new ConversationController({ transport, storage: port, historyGate: 42 });
// Un puerto tipado `Port | null` SIN puerta queda rechazado: TS resuelve la
// rama persistida (que exige `historyGate`) — la forma que podría acabar
// «persistido sin puerta» en runtime no compila.
// @ts-expect-error T0.I1
new ConversationController({ transport, storage: maybePort });
// NOTA: `Port | null` CON una puerta funcional SÍ compila (TS 6.0.3 no
// estrecha el valor), y es seguro por construcción: si el runtime da `null`
// es modo memoria (puerta opcional) y si da puerto es modo persistido con
// puerta real. El fixture de hidratación estrecha igualmente el valor y
// construye en dos ramas, para declarar el modo en cada rama.
declare const maybePort2: ConversationStoragePort | null;
new ConversationController({ transport, storage: maybePort2, historyGate: gate });
