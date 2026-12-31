/**
 * Raíz de composición del runtime de almacenamiento (T0.I2).
 *
 * Módulo AISLADO y agnóstico de React: coordina `ConversationController`,
 * `ConversationHydrator` y `ConversationReconciler` sobre un ÚNICO puerto
 * (`ConversationStoragePort`) y un único transporte, con una inicialización
 * única y segura. No sustituye a la integración I3 (la seguridad IPC entre
 * generaciones de JS sigue siendo bloqueante y pertenece a I3).
 *
 * Invariantes que este módulo fija:
 * - **Sondeo fail-closed con plazo**: la disponibilidad se sondea con
 *   `port.status()` antes de construir nada. Un rechazo, una forma inválida
 *   o un plazo excedido (`statusTimeoutMs`, por defecto 2000 ms) se DECLARAN
 *   como fallo; el plazo NO cancela la llamada IPC y una respuesta tardía no
 *   tiene ningún efecto (nadie la vuelve a leer). No hay reintentos
 *   automáticos ni mecanismo de reapertura: `initialize()` resuelve SIEMPRE
 *   la misma promesa estable, con éxito o con fracaso.
 * - **Sin degradación silenciosa a modo memoria**: el runtime exige puerto;
 *   un fallo de inicialización nunca publica un runtime «memoria».
 * - **Construcción en fases con limpieza**: controlador → hidratador →
 *   listado → reconciliador. Si una fase falla, lo ya construido se libera
 *   con sus `dispose()` en orden inverso de construcción y el motivo se
 *   conserva íntegro. Cada `dispose()` de la limpieza se ejecuta AISLADO:
 *   uno que lanza no impede liberar el resto ni convierte el desenlace en
 *   una promesa rechazada (E-03). Ninguna respuesta tardía resucita un
 *   runtime fallido.
 * - **Puerta de historial enlazada de forma diferida**: el controlador se
 *   construye con una puerta (cierre privado) que consulta al hidratador
 *   REAL una vez enlazado. ANTES del enlace la puerta RECHAZA (fail-closed):
 *   nunca hay un `hydrator?.sendVerdict(...) ?? null` permisivo. El enlace
 *   ocurre dentro de `initialize()` SOLO cuando la composición está
 *   COMPLETA y lista para publicarse —nunca durante el sondeo, la
 *   construcción ni la carga del listado: un hidratador a medio camino
 *   respondería `null` (permite) a lo persistido que todavía no conoce— y
 *   jamás desde fuera (sin setters públicos; el handle solo expone la
 *   puerta para LECTURA).
 * - **El listado se lee UNA vez** con `loadList()` (solo metadatos): cero
 *   lecturas individuales de conversaciones, cero reconciliaciones
 *   automáticas, cero escrituras y cero inferencia durante la inicialización.
 *   Un fallo de lectura del listado NO se convierte en historial vacío: se
 *   declara y la inicialización falla (fail-closed bajo incertidumbre: sin
 *   listado declarado, la puerta no podría distinguir histórico ajeno).
 * - **Reconciliador cableado, nunca autoejecutado**: `reload` →
 *   `hydrator.reloadConversation` y `hydrationPending` →
 *   `hydrator.needsRehydration`. El algoritmo del reconciliador no se
 *   modifica y nada lo ejecuta durante la inicialización.
 *
 * Deudas técnicas declaradas (hasta I3):
 * - `constructionOverrides` es una costura SOLO de pruebas: los
 *   constructores reales de hidratador/reconciliador no pueden fallar con
 *   entradas válidas, y sin ella los casos «fallo de construcción +
 *   limpieza» y el cableado `reload`/`hydrationPending` no son observables.
 *   La producción nunca la establece.
 * - El veredicto de la puerta antes del enlace reutiliza el código
 *   existente `historyNotHydrated` con mensaje propio: no se inventan
 *   códigos nuevos y el mensaje distingue «composición incompleta» de
 *   «histórico listado sin leer».
 * - El plazo del sondeo se declara con el código existente
 *   `storageUnavailable` (disponibilidad NO establecida): el dominio
 *   almacén no tiene un código de plazo propio y no se fabrica ninguno.
 */

import {
  ConversationController,
  type HistoryGate,
  type HistoryVerdict,
  type InferenceTransport,
} from "./inferenceController";
import type { IdFactory } from "./ids";
import {
  ConversationHydrator,
  type ConversationHydratorOptions,
} from "./storageHydration";
import {
  ConversationReconciler,
  type ConversationReconcilerOptions,
} from "./storageReconciliation";
import {
  asStorageError,
  isStorageStatusDto,
  type ConversationStoragePort,
  type StorageCommandErrorDto,
} from "./storage";

/** Plazo del sondeo de disponibilidad (`port.status()`), en ms. */
const DEFAULT_STATUS_TIMEOUT_MS = 2000;

/* ─────────────── Contrato del resultado de inicialización ─────────────── */

/**
 * Fase de la inicialización en la que se produjo (o se declara) el fallo:
 * sondeo de disponibilidad → construcción del controlador → construcción
 * del hidratador → lectura del listado → construcción del reconciliador.
 */
export type StorageRuntimeInitPhase =
  | "probe"
  | "controller"
  | "hydrator"
  | "list"
  | "reconciler";

/**
 * Fracaso declarado de la inicialización. El código es el del dominio
 * origen cuando existe (rechazo tipado del puerto, error del listado…): se
 * conserva íntegro, nunca se re-mapea. La fase dice DÓNDE se declaró.
 */
export interface StorageRuntimeInitFailure {
  readonly phase: StorageRuntimeInitPhase;
  readonly code: string;
  readonly message: string;
}

/**
 * Resultado de `initialize()`: unión discriminada por `ok`. No hay tercera
 * rama: sin runtime publicado o hay uno completo, o se declara el fallo.
 */
export type StorageRuntimeInitResult =
  | { readonly ok: true; readonly runtime: StorageRuntime }
  | { readonly ok: false; readonly failure: StorageRuntimeInitFailure };

/**
 * Runtime publicado: los tres componentes sobre el ÚNICO puerto y el único
 * transporte de la composición. `dispose()` libera en orden inverso de
 * construcción (reconciliador → hidratador → controlador), cierra la puerta
 * (fail-closed a partir de ahí) y es idempotente. No hay reapertura.
 */
export interface StorageRuntime {
  readonly controller: ConversationController;
  readonly hydrator: ConversationHydrator;
  readonly reconciler: ConversationReconciler;
  dispose(): void;
}

/* ─────────────── Opciones del launcher y handle ─────────────── */

/**
 * Opciones de composición. El puerto y el transporte son obligatorios: el
 * runtime NO existe sin almacén (el modo memoria es el controlador suelto,
 * fuera del alcance de I2). El resto son inyecciones para pruebas
 * deterministas y la costura de construcción declarada abajo.
 */
export interface StorageRuntimeOptions {
  /** ÚNICO puerto de la composición: lo comparten controlador, hidratador
   *  y reconciliador (identidad compartida, no copias). */
  port: ConversationStoragePort;
  /** Único transporte del canal de inferencia (una sola suscripción). */
  transport: InferenceTransport;
  /** Perfil gestionado contra el que se envía (lo fija el supervisor). */
  profileId?: string | null;
  /** Fábrica de ids (secuencias deterministas en pruebas). */
  idFactory?: IdFactory;
  /** Reloj inyectable para timestamps deterministas. */
  now?: () => number;
  /** Plazo del sondeo de disponibilidad en ms (por defecto 2000). Se
   *  inyecta en pruebas para producir el vencimiento sin esperas reales. */
  statusTimeoutMs?: number;
  /**
   * Costura SOLO de pruebas (deuda técnica declarada): sustituye el paso de
   * construcción de cada componente. Cada override recibe las opciones
   * EXACTAS que el runtime pasaría al constructor real y su valor devuelto
   * se usa como componente; si lanza, la inicialización falla en esa fase y
   * se limpia lo ya construido. La producción nunca la establece: los
   * constructores reales no pueden fallar con entradas válidas, así que sin
   * esta costura los casos «fallo de construcción + limpieza» no son
   * observables. No modifica el comportamiento de ningún componente.
   */
  constructionOverrides?: {
    hydrator?: (
      options: ConversationHydratorOptions,
    ) => ConversationHydrator;
    reconciler?: (
      options: ConversationReconcilerOptions,
    ) => ConversationReconciler;
  };
}

/**
 * Handle de composición. `gate` es la puerta de historial de la composición
 * (lectura pura, sin setter): falla closed (fail-closed) durante TODA la
 * inicialización —sondeo, construcción, carga del listado— y hasta que la
 * composición está completa y `initialize()` enlaza el hidratador real.
 * `initialize()` reserva la inicialización ANTES de ejecutar una sola línea
 * de código de inicialización o de dependencia externa: una llamada
 * reentrante —incluso desde dentro del primer `port.status()`— recibe la
 * MISMA promesa estable (E-02).
 */
export interface StorageRuntimeHandle {
  readonly gate: HistoryGate;
  initialize(): Promise<StorageRuntimeInitResult>;
}

/* ─────────────── Puerta de historial enlazada de forma diferida ─────────────── */

/**
 * Resuelve la dependencia circular controlador ↔ hidratador SIN invertirla:
 * el controlador recibe una puerta (cierre) que consulta a un hidratador que
 * aún no existe. La referencia al hidratador real se enlaza DE FORMA
 * DIFERIDA dentro de `initialize()` —nunca desde fuera— y antes del enlace
 * la puerta RECHAZA todo (fail-closed): nadie puede iniciar un turno sobre
 * un histórico cuya composición está en curso, falló o se liberó.
 *
 * Tras el enlace, la puerta DELEGA íntegramente en `sendVerdict` del
 * hidratador real: sus veredictos (`null` para ids desconocidos —conversaciones
 * genuinamente nuevas— y códigos exactos para lo listado sin leer, en carga,
 * ausente, rechazado, en reconciliación o con lectura fallida) se conservan
 * sin transformación alguna.
 */
function createDeferredGate(): {
  gate: HistoryGate;
  link: (hydrator: Pick<ConversationHydrator, "sendVerdict">) => void;
  unlink: () => void;
} {
  let linked: Pick<ConversationHydrator, "sendVerdict"> | null = null;
  const gate: HistoryGate = (conversationId: string): HistoryVerdict | null => {
    const hydrator = linked;
    if (hydrator === null) {
      // Fail-closed: composición incompleta. Se rechaza, JAMÁS se permite.
      // El código es el existente más cercano (no se fabrica ninguno) y el
      // mensaje distingue este caso del «listado sin leer» del hidratador.
      return {
        code: "historyNotHydrated",
        message:
          "La composición del runtime de almacenamiento no está completa " +
          "(inicialización en curso, fallida o runtime liberado): ningún " +
          "histórico puede declararse legible todavía y, sin esa declaración, " +
          "no se admite escribir sobre él.",
      };
    }
    return hydrator.sendVerdict(conversationId);
  };
  return {
    gate,
    link: (hydrator) => {
      linked = hydrator;
    },
    unlink: () => {
      linked = null;
    },
  };
}

/* ─────────────── Sondeo de disponibilidad (fail-closed con plazo) ─────────────── */

type ProbeOutcome =
  | { ok: true }
  | { ok: false; error: StorageCommandErrorDto };

/** Desenlace de `port.status()` capturado: nunca rechaza hacia afuera. */
type StatusSettlement =
  | { kind: "value"; value: unknown }
  | { kind: "error"; error: unknown };

const TIMEOUT_MARKER: unique symbol = Symbol("storageRuntime.probeTimeout");

/**
 * Declara el motivo de un fracaso: un rechazo tipado del puerto se
 * conserva íntegro (`asStorageError`); un `Error` sin forma tipada
 * conserva su mensaje ORIGINAL (el motivo no se pierde) bajo el código
 * ya establecido `ipcRejected`. No se fabrica ningún código.
 */
function declareReason(source: unknown): StorageCommandErrorDto {
  const declared = asStorageError(source);
  if (
    declared.code === "ipcRejected" &&
    source instanceof Error &&
    source.message !== ""
  ) {
    return { code: declared.code, message: source.message };
  }
  return declared;
}

/**
 * Sondea la disponibilidad del almacén con plazo inyectable.
 *
 * El plazo NO cancela la llamada IPC (no existe cancelación en el contrato
 * del puerto): si vence, se DECLARA el fallo y la respuesta real —aunque
 * llegue tarde— queda sin efecto porque nadie la vuelve a leer. Un rechazo
 * se transforma con `asStorageError` (se conserva el código tipado; lo
 * irreconocible se declara `ipcRejected`). Una forma que la guard rechaza
 * se declara `storageShapeRejected`. `available: false` propaga el error
 * declarado por el store; sin motivo declarado, se declara
 * `storageUnavailable` (no se finge disponibilidad).
 *
 * Un estado CONTRADICTORIO —`available: true` conviviendo con un error
 * declarado— NO se presenta como disponibilidad confirmada (E-03): bajo
 * contradicción se aplica fail-closed y el motivo declarado por el store
 * manda, íntegro. El store real no produce esa combinación (en su
 * contrato `available` y `error` son mutuamente excluyentes), así que
 * aceptarla solo enrarecería una regresión de contrato.
 */
async function probeStorageAvailability(
  port: ConversationStoragePort,
  timeoutMs: number,
): Promise<ProbeOutcome> {
  let settlement: Promise<StatusSettlement>;
  try {
    settlement = port.status().then(
      (value: unknown): StatusSettlement => ({ kind: "value", value }),
      (error: unknown): StatusSettlement => ({ kind: "error", error }),
    );
  } catch (error) {
    // Rechazo síncrono del puerto: también se declara.
    return { ok: false, error: declareReason(error) };
  }
  let timer: ReturnType<typeof setTimeout> | null = null;
  const winner = await Promise.race([
    settlement,
    new Promise<typeof TIMEOUT_MARKER>((resolve) => {
      timer = setTimeout(() => resolve(TIMEOUT_MARKER), timeoutMs);
    }),
  ]);
  if (timer !== null) clearTimeout(timer);
  if (winner === TIMEOUT_MARKER) {
    return {
      ok: false,
      error: {
        code: "storageUnavailable",
        message:
          `El sondeo de disponibilidad del almacén excedió el plazo de ${timeoutMs} ms: ` +
          "sin respuesta a tiempo la disponibilidad se DECLARA no establecida " +
          "(fail-closed). La llamada IPC no se cancela y una respuesta tardía " +
          "no tiene efecto; no hay reintentos automáticos.",
      },
    };
  }
  if (winner.kind === "error") {
    return { ok: false, error: declareReason(winner.error) };
  }
  if (!isStorageStatusDto(winner.value)) {
    return {
      ok: false,
      error: {
        code: "storageShapeRejected",
        message:
          "El sondeo de disponibilidad devolvió una forma que la guard rechazó; " +
          "no se interpreta a medias ni se rellena: se declara.",
      },
    };
  }
  if (winner.value.available && winner.value.error !== null) {
    // Estado CONTRADICTORIO (E-03): `available: true` con un error
    // declarado NO es disponibilidad confirmada. Fail-closed: el motivo
    // declarado por el store manda y se conserva íntegro (código estable
    // del dominio, sin re-mapeo y sin código inventado).
    return { ok: false, error: winner.value.error };
  }
  if (winner.value.available) return { ok: true };
  if (winner.value.error !== null) {
    // El store declaró el motivo (código estable del dominio): se conserva íntegro.
    return { ok: false, error: winner.value.error };
  }
  return {
    ok: false,
    error: {
      code: "storageUnavailable",
      message:
        "El almacén se declaró no disponible sin motivo declarado: se declara " +
        "la no disponibilidad, no se finge nada.",
    },
  };
}

/* ─────────────── Launcher ─────────────── */

/**
 * Crea el handle de composición. NO inicializa nada: la inicialización es
 * única, explícita y segura (`initialize()`), con la reserva creada antes de
 * ejecutar código de inicialización o dependencias externas y resultado
 * estable (éxito o fracaso, sin reapertura).
 */
export function createStorageRuntime(
  options: StorageRuntimeOptions,
): StorageRuntimeHandle {
  const gateState = createDeferredGate();
  /** Fase en curso: la declara el fallo inesperado de la red de seguridad. */
  const state = { phase: "probe" as StorageRuntimeInitPhase };
  /** Componentes ya construidos: lo que la limpieza debe liberar. */
  const built: {
    controller: ConversationController | null;
    hydrator: ConversationHydrator | null;
    reconciler: ConversationReconciler | null;
  } = { controller: null, hydrator: null, reconciler: null };

  /**
   * Limpieza de lo ya construido: orden INVERSO de construcción y puerta
   * cerrada primero (fail-closed antes de liberar). Todos los `dispose()`
   * son idempotentes, así que una doble limpieza no tiene efectos.
   *
   * Cada `dispose()` se ejecuta de forma AISLADA (E-03): si uno lanza, el
   * resto se libera IGUAL —ningún componente queda sin liberar por un
   * vecino fallido— y la limpieza NUNCA propaga: `initialize()` conserva
   * su contrato de resolver SIEMPRE con el desenlace original y el
   * `dispose()` del runtime no deja componentes colgando. Los disposed
   * reales son idempotentes y no lanzan; la contención es defensa en
   * profundidad y su decisión se declara en la revisión T0.I2.1.
   */
  const cleanup = (): void => {
    gateState.unlink();
    try {
      built.reconciler?.dispose();
    } catch {
      /* contenido: la limpieza continúa con el resto */
    }
    try {
      built.hydrator?.dispose();
    } catch {
      /* contenido: la limpieza continúa con el resto */
    }
    try {
      built.controller?.dispose();
    } catch {
      /* contenido: la limpieza continúa con el resto */
    }
    built.reconciler = null;
    built.hydrator = null;
    built.controller = null;
  };

  /**
   * Fracaso declarado: limpia y conserva el motivo. `source` es el rechazo
   * original (se transforma con `declareReason`); `override` es un motivo
   * ya declarado (p. ej. el estado del listado), que se usa tal cual sin
   * re-mapeo.
   */
  const fail = (
    source: unknown,
    override?: StorageCommandErrorDto,
  ): StorageRuntimeInitResult => {
    cleanup();
    const declared = override ?? declareReason(source);
    return {
      ok: false,
      failure: { phase: state.phase, code: declared.code, message: declared.message },
    };
  };

  const initializeOnce = async (): Promise<StorageRuntimeInitResult> => {
    // ── Fase 1: sondeo de disponibilidad (no se construye nada antes) ──
    const probe = await probeStorageAvailability(
      options.port,
      options.statusTimeoutMs ?? DEFAULT_STATUS_TIMEOUT_MS,
    );
    if (!probe.ok) return fail(null, probe.error);

    // ── Fase 2: controlador (puerta diferida; el enlace viene después) ──
    state.phase = "controller";
    let controller: ConversationController;
    try {
      controller = new ConversationController({
        transport: options.transport,
        storage: options.port,
        historyGate: gateState.gate,
        profileId: options.profileId ?? null,
        now: options.now,
        idFactory: options.idFactory,
      });
    } catch (error) {
      return fail(error);
    }
    built.controller = controller;

    // ── Fase 3: hidratador (falla de construcción → se libera el controlador) ──
    state.phase = "hydrator";
    let hydrator: ConversationHydrator;
    try {
      const hydratorOptions: ConversationHydratorOptions = {
        controller,
        storage: options.port,
      };
      const override = options.constructionOverrides?.hydrator;
      hydrator =
        override !== undefined
          ? override(hydratorOptions)
          : new ConversationHydrator(hydratorOptions);
    } catch (error) {
      return fail(error);
    }
    built.hydrator = hydrator;
    // El enlace a la puerta es DIFERIDO HASTA EL FINAL de la composición
    // (E-01): aquí la puerta SIGUE RECHAZANDO. Un hidratador sin listado
    // cargado respondería `null` (PERMITIRÍA) a conversaciones persistidas
    // que todavía no conoce; solo se enlaza cuando la composición está
    // completa y lista para publicarse (último paso antes del retorno).

    // ── Fase 4: listado (una sola lectura de metadatos; cero mensajes) ──
    state.phase = "list";
    try {
      await hydrator.loadList();
    } catch (error) {
      // `loadList` declara sus fallos en el snapshot; un rechazo aquí es
      // inesperado y se declara igual (fail-closed, nunca se simula).
      return fail(error);
    }
    const list = hydrator.getSnapshot().list;
    if (list.status !== "ready") {
      // Fallo de lectura del listado: NO es un historial vacío. Se conserva
      // el motivo declarado por el hidratador y la inicialización falla: sin
      // listado declarado la puerta no podría distinguir histórico ajeno y
      // publicar sería permisivo (justo el defecto que T0.I1 cierra).
      return fail(null, {
        code: list.error?.code ?? "storageUnavailable",
        message:
          list.error?.message ??
          "El listado del almacén no quedó declarado como legible y la " +
            "inicialización no puede publicar un runtime sin él.",
      });
    }

    // ── Fase 5: reconciliador (cableado al hidratador; NUNCA se ejecuta aquí) ──
    state.phase = "reconciler";
    let reconciler: ConversationReconciler;
    try {
      const reconcilerOptions: ConversationReconcilerOptions = {
        port: options.port,
        controller,
        reload: (conversationId: string) =>
          hydrator.reloadConversation(conversationId),
        hydrationPending: (conversationId: string) =>
          hydrator.needsRehydration(conversationId),
      };
      const override = options.constructionOverrides?.reconciler;
      reconciler =
        override !== undefined
          ? override(reconcilerOptions)
          : new ConversationReconciler(reconcilerOptions);
    } catch (error) {
      return fail(error);
    }
    built.reconciler = reconciler;

    // La composición está COMPLETA y lista para publicarse: se enlaza ahora
    // el hidratador REAL (E-01). Hasta aquí la puerta HA FALLADO CLOSED en
    // todas las fases (sondeo, construcción, carga del listado, construcción
    // del reconciliador); a partir de este enlace consulta al hidratador real
    // y conserva sus veredictos íntegros.
    gateState.link(hydrator);

    // ── Éxito: runtime publicado (los tres componentes, identidad compartida) ──
    const runtime: StorageRuntime = {
      controller,
      hydrator,
      reconciler,
      dispose: cleanup,
    };
    return { ok: true, runtime };
  };

  /**
   * Reserva single-flight de la inicialización. La promesa de reserva EXISTE
   * (`initPromise` asignada) ANTES de ejecutar una sola línea de código de
   * inicialización o de dependencia externa —incluso antes del primer
   * `port.status()`—: una llamada reentrante desde dentro del propio sondeo
   * recibe EXACTAMENTE la MISMA promesa y no dispara una segunda
   * inicialización (E-02).
   *
   * Se elige reserva con promesa diferida y NO un salto a microtarea
   * (`Promise.resolve().then(...)`): el salto diferiría el sondeo fuera del
   * síncrono y rompería la garantía observable de arranque inmediato (la
   * suite fija `statusCalls === 1` justo tras la primera llamada). La
   * reserva diferida conserva el arranque síncrono y cierra la reentrada.
   *
   * La red de seguridad declara cualquier rechazo inesperado: `initialize()`
   * NUNCA rechaza, siempre resuelve un resultado estable.
   */
  let initPromise: Promise<StorageRuntimeInitResult> | null = null;
  const handle: StorageRuntimeHandle = {
    gate: gateState.gate,
    initialize: (): Promise<StorageRuntimeInitResult> => {
      if (initPromise !== null) return initPromise;
      let settle: (result: StorageRuntimeInitResult) => void = () => {};
      const reservation: Promise<StorageRuntimeInitResult> = new Promise(
        (resolve) => {
          settle = resolve;
        },
      );
      // La reserva se asigna ANTES de invocar la inicialización: cualquier
      // reentrada (síncrona o posterior) recibe esta misma promesa.
      initPromise = reservation;
      void initializeOnce().then(
        (result: StorageRuntimeInitResult): void => {
          settle(result);
        },
        (error: unknown): void => {
          cleanup();
          const declared = declareReason(error);
          settle({
            ok: false,
            failure: {
              phase: state.phase,
              code: declared.code,
              message: declared.message,
            },
          });
        },
      );
      return reservation;
    },
  };
  return handle;
}