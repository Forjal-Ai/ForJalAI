/**
 * Raíz de composición del runtime de almacenamiento (T0.I2).
 *
 * Toda la suite es DETERMINISTA: el almacén es un puerto guionizado que
 * registra cada llamada (sondeo, listado, lectura, escritura) y permite
 * RETENER respuestas hasta que la prueba decide resolverlas; el transporte
 * de inferencia es el `FakeTransport` del kit compartido. Las promesas
 * diferidas (`deferred`) hacen que cada carrera sea reproducible sin esperas
 * reales: el único plazo que se vence es el del sondeo, inyectado y de
 * pocos milisegundos.
 *
 * Garantías que fija esta suite (matriz de 27 casos):
 * 1. Construcción completa feliz: runtime publicado con los tres componentes.
 * 2. Identidad compartida: el MISMO puerto y el MISMO controlador en los
 *    tres componentes (no copias).
 * 3. La puerta consulta al hidratador REAL y conserva sus veredictos íntegros.
 * 4. Antes de enlazar el hidratador la puerta RECHAZA (fail-closed), nunca
 *    permite; tras `dispose()` vuelve a rechazar.
 * 5. Preservación exacta de veredictos (desconocido `null`, listado sin
 *    leer, en carga, ausente).
 * 6. Inicialización concurrente: la MISMA promesa, un sondeo, un listado.
 * 7. Referencias estables: éxito y fracaso devuelven SIEMPRE el mismo
 *    resultado; sin reapertura.
 * 8. Una sola suscripción al transporte (y una sola baja al dispose).
 * 9-12. Sondeo fail-closed con los códigos estables del dominio:
 *    `storageOccupied`, `storageLockUnavailable`, `incompatibleSchema`,
 *    `corrupted` (disponibilidad declarada `false` con motivo).
 * 13. Rechazo IPC sin forma reconocible → `ipcRejected` (motivo conservado).
 * 14. Rechazo tipado del sondeo → código conservado íntegro.
 * 15. Plazo excedido → fallo declarado; la llamada IPC NO se cancela.
 * 16. Respuesta tardía tras el plazo: sin efecto, no resucita, no reintenta.
 * 17. Sin reintentos automáticos: un sondeo por inicialización, estable.
 * 18. Fallo de construcción del hidratador + limpieza de lo ya construido.
 * 19. Fallo de construcción del reconciliador + limpieza.
 * 20. `loadList` lee metadatos EXACTAMENTE una vez.
 * 21. Fallo del listado: NO se convierte en historial vacío; falla closed.
 * 22. Cero lecturas individuales de conversaciones durante la inicialización.
 * 23. Cero reconciliaciones automáticas.
 * 24. `reload` cableado a `hydrator.reloadConversation`.
 * 25. `hydrationPending` cableado a `hydrator.needsRehydration`.
 * 26. Cero escrituras y cero inferencia durante la inicialización.
 * 27. La suite previa (399 pruebas) se conserva intacta: verificación de
 *    suite completa y `npm run build` (pasos finales de verificación).
 */

import { describe, expect, it } from "vitest";

import {
  ConversationController,
  type HistoryVerdict,
} from "../inferenceController";
import { ConversationHydrator } from "../storageHydration";
import { ConversationReconciler } from "../storageReconciliation";
import {
  createStorageRuntime,
  type StorageRuntimeHandle,
  type StorageRuntimeInitResult,
  type StorageRuntimeOptions,
} from "../storageRuntime";
import {
  type ConversationStoragePort,
  type ConversationSummaryDto,
  type ConversationWithMessagesDto,
  type MessageFinishInputDto,
  type MessageProgressInputDto,
  type NewConversationInputDto,
  type NewMessageInputDto,
  type StorageCommandErrorDto,
  type StorageStatusDto,
} from "../storage";
import { FakeTransport, deferred, flush, type Deferred } from "./inferenceTestKit";

/* ─────────────── Puerto falso guionizado ─────────────── */

type DeferredStatus = Deferred<StorageStatusDto>;
type DeferredList = Deferred<ConversationSummaryDto[]>;

/**
 * Puerto único de la composición, guionizado: cada prueba decide QUÉ
 * responde el almacén y CUÁNDO. Registra todas las llamadas (sondeo,
 * listado, lecturas, escrituras) para que un efecto involuntario sea
 * visible y fallable, nunca invisible.
 */
class ScriptedRuntimePort implements ConversationStoragePort {
  statusCalls = 0;
  listCalls = 0;
  readonly getCalls: string[] = [];
  /** Operaciones de ESCRITURA ejecutadas, en orden: durante la
   *  inicialización debe quedar SIEMPRE vacío. */
  readonly writes: string[] = [];

  /** Hook síncrono ejecutado en CADA `status()`: permite la reentrada
   *  deliberada de la prueba E-02 desde la primera ejecución del sondeo. */
  onStatus: (() => void) | null = null;

  private statusResponder: () => Promise<StorageStatusDto> = () =>
    Promise.resolve({ available: true, schemaVersion: 1, error: null });
  private listResponder: () => Promise<ConversationSummaryDto[]> = () =>
    Promise.resolve([]);
  private getResponder: (id: string) => Promise<ConversationWithMessagesDto | null> =
    () => Promise.resolve(null);

  /* ── Guion del sondeo ── */

  /** Retiene la respuesta del sondeo hasta que la prueba la resuelva. */
  holdStatus(): DeferredStatus {
    const held = deferred<StorageStatusDto>();
    this.statusResponder = () => held.promise;
    return held;
  }

  rejectStatus(rejection: unknown): void {
    this.statusResponder = () => Promise.reject(rejection);
  }

  /** Disponibilidad declarada `false` con motivo del dominio. */
  unavailableStatus(error: StorageCommandErrorDto): void {
    this.statusResponder = () =>
      Promise.resolve({ available: false, schemaVersion: null, error });
  }

  /** Disponibilidad `false` SIN motivo declarado. */
  unavailableStatusWithoutReason(): void {
    this.statusResponder = () =>
      Promise.resolve({ available: false, schemaVersion: null, error: null });
  }

  /** Respuesta con forma inválida (la guard la rechaza). */
  malformedStatus(): void {
    this.statusResponder = () =>
      Promise.resolve({ available: "yes" } as unknown as StorageStatusDto);
  }

  /** Estado CONTRADICTORIO (E-03): `available: true` convive con un error
   *  declarado. El store real nunca lo produce (`ipc.rs`: `available` y
   *  `error` son mutuamente excluyentes); la prueba verifica que el sondeo
   *  NO lo presenta como disponibilidad confirmada. */
  contradictoryStatus(error: StorageCommandErrorDto): void {
    this.statusResponder = () =>
      Promise.resolve({ available: true, schemaVersion: 1, error });
  }

  /* ── Guion del listado ── */

  listWith(records: readonly ConversationSummaryDto[]): void {
    const copy = [...records];
    this.listResponder = () => Promise.resolve(copy);
  }

  failListWith(error: StorageCommandErrorDto): void {
    this.listResponder = () => Promise.reject(error);
  }

  holdList(): DeferredList {
    const held = deferred<ConversationSummaryDto[]>();
    this.listResponder = () => held.promise;
    return held;
  }

  /* ── Guion de lecturas individuales ── */

  getWith(id: string, record: ConversationWithMessagesDto | null): void {
    this.getOverrides.set(id, () => Promise.resolve(record));
  }

  failGet(id: string, error: StorageCommandErrorDto): void {
    this.getOverrides.set(id, () => Promise.reject(error));
  }

  holdGet(id: string): Deferred<ConversationWithMessagesDto | null> {
    const held = deferred<ConversationWithMessagesDto | null>();
    this.getOverrides.set(id, () => held.promise);
    return held;
  }

  private readonly getOverrides = new Map<
    string,
    () => Promise<ConversationWithMessagesDto | null>
  >();

  /* ── Puerto ── */

  status(): Promise<StorageStatusDto> {
    this.statusCalls += 1;
    this.onStatus?.();
    return this.statusResponder();
  }

  listConversations(): Promise<ConversationSummaryDto[]> {
    this.listCalls += 1;
    return this.listResponder();
  }

  getConversation(conversationId: string): Promise<ConversationWithMessagesDto | null> {
    this.getCalls.push(conversationId);
    const override = this.getOverrides.get(conversationId);
    if (override !== undefined) return override();
    return this.getResponder(conversationId);
  }

  createConversation(input: NewConversationInputDto): Promise<never> {
    this.writes.push(`createConversation:${input.id}`);
    return Promise.reject(new Error("escritura involuntaria durante la inicialización"));
  }

  renameConversation(conversationId: string, newTitle: string): Promise<never> {
    this.writes.push(`renameConversation:${conversationId}:${newTitle}`);
    return Promise.reject(new Error("escritura involuntaria durante la inicialización"));
  }

  deleteConversation(conversationId: string): Promise<never> {
    this.writes.push(`deleteConversation:${conversationId}`);
    return Promise.reject(new Error("escritura involuntaria durante la inicialización"));
  }

  appendMessage(
    conversationId: string,
    _input: NewMessageInputDto,
  ): Promise<never> {
    this.writes.push(`appendMessage:${conversationId}`);
    return Promise.reject(new Error("escritura involuntaria durante la inicialización"));
  }

  saveProgress(messageId: string, _input: MessageProgressInputDto): Promise<never> {
    this.writes.push(`saveProgress:${messageId}`);
    return Promise.reject(new Error("escritura involuntaria durante la inicialización"));
  }

  finishMessage(messageId: string, _input: MessageFinishInputDto): Promise<never> {
    this.writes.push(`finishMessage:${messageId}`);
    return Promise.reject(new Error("escritura involuntaria durante la inicialización"));
  }
}

/* ─────────────── Fábricas y fixture de composición ─────────────── */

function summary(id: string): ConversationSummaryDto {
  return {
    id,
    title: `Historial ${id}`,
    createdAtMs: 1_000,
    updatedAtMs: 2_000,
    messageCount: 2,
  };
}

/** Secuencia determinista de ids; al agotarse, ids propios distintos. */
function ids(sequence: readonly string[]): () => string {
  let index = 0;
  return () => {
    const next = sequence[index];
    index += 1;
    return next ?? `local-${index}`;
  };
}

interface Composition {
  handle: StorageRuntimeHandle;
  port: ScriptedRuntimePort;
  transport: FakeTransport;
  /** Opciones EXACTAS recibidas por las costuras de construcción (solo si la
   *  prueba las pide): identidad y cableado son observables. */
  captured: {
    hydrator?: import("../storageHydration").ConversationHydratorOptions;
    reconciler?: import("../storageReconciliation").ConversationReconcilerOptions;
    builtHydrator?: ConversationHydrator;
  };
}

/**
 * Fixture de composición: puerto guionizado + transporte falso + reloj e ids
 * deterministas. Las costuras de construcción (SOLO pruebas) capturan por
 * defecto las opciones exactas y delegan en los constructores reales
 * (comportamiento idéntico al de producción, con identidad observable);
 * `overrides` se fusiona ENCIMA para inyectar fallos de construcción.
 */
function createComposition(
  extraOptions: Partial<StorageRuntimeOptions> = {},
  overrides?: StorageRuntimeOptions["constructionOverrides"],
): Composition {
  const port = new ScriptedRuntimePort();
  const transport = new FakeTransport();
  const captured: Composition["captured"] = {};
  const handle = createStorageRuntime({
    port,
    transport,
    profileId: "profile-a",
    idFactory: ids(["conv-1", "conv-2"]),
    now: () => 5_000,
    constructionOverrides: {
      hydrator: (hydratorOptions) => {
        captured.hydrator = hydratorOptions;
        const built = new ConversationHydrator(hydratorOptions);
        captured.builtHydrator = built;
        return built;
      },
      reconciler: (reconcilerOptions) => {
        captured.reconciler = reconcilerOptions;
        return new ConversationReconciler(reconcilerOptions);
      },
      ...overrides,
    },
    ...extraOptions,
  });
  return { handle, port, transport, captured };
}

/** Veredicto de composición incompleta: el código existente más cercano y un
 *  mensaje que DISTINGUE este caso del «listado sin leer» del hidratador. */
function expectCompositionIncomplete(
  verdict: HistoryVerdict | null | undefined,
): void {
  expect(verdict).not.toBeNull();
  expect(verdict?.code).toBe("historyNotHydrated");
  expect(verdict?.message).toContain("no está completa");
}

/* ─────────────── 1. Construcción completa (camino feliz) ─────────────── */

describe("storageRuntime: construcción completa", () => {
  it("publica un runtime completo: controlador, hidratador y reconciliador", async () => {
    const { handle, port } = createComposition();
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();

    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const { runtime } = result;
    expect(runtime.controller).toBeInstanceOf(ConversationController);
    expect(runtime.hydrator).toBeInstanceOf(ConversationHydrator);
    expect(runtime.reconciler).toBeInstanceOf(ConversationReconciler);
    // El listado de metadatos quedó legible y la puerta ya consulta al
    // hidratador real: lo listado sin leer se declara.
    expect(runtime.hydrator.getSnapshot().list.status).toBe("ready");
    expect(port.listCalls).toBe(1);
    // `dispose()` es idempotente: una doble limpieza no tiene efectos.
    runtime.dispose();
    runtime.dispose();
    expect(runtime.controller.disposed).toBe(true);
    expect(runtime.hydrator.disposed).toBe(true);
  });
});

/* ─────────────── 2. Identidad compartida ─────────────── */

describe("storageRuntime: identidad compartida", () => {
  it("los tres componentes comparten el MISMO puerto y el MISMO controlador", async () => {
    const { handle, port, captured } = createComposition();
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;

    // Hidratador: el puerto y el controlador que recibió SON los de la
    // composición (identidad, no copias).
    expect(captured.hydrator?.storage).toBe(port);
    expect(captured.hydrator?.controller).toBe(result.runtime.controller);
    expect(captured.builtHydrator).toBe(result.runtime.hydrator);
    // Reconciliador: mismo puerto y mismo controlador publicados.
    expect(captured.reconciler?.port).toBe(port);
    expect(captured.reconciler?.controller).toBe(result.runtime.controller);
  });
});

/* ─────────────── 3–5. Puerta ↔ hidratador real ─────────────── */

describe("storageRuntime: puerta de historial", () => {
  it("enlazada, la puerta DELEGA íntegramente en el hidratador real", async () => {
    const { handle, port } = createComposition();
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const { runtime } = result;

    // Id desconocido (conversación genuinamente nueva): `null`, permitido.
    expect(handle.gate("conv-nueva")).toBeNull();
    expect(runtime.hydrator.sendVerdict("conv-nueva")).toBeNull();
    // Listada sin leer: el veredicto EXACTO del hidratador real.
    const listedVerdict = runtime.hydrator.sendVerdict("conv-listada");
    expect(listedVerdict?.code).toBe("historyNotHydrated");
    expect(handle.gate("conv-listada")).toEqual(listedVerdict);
  });

  it("el controlador de la composición consulta ESA puerta (fin a fin)", async () => {
    const { handle, port, transport } = createComposition();
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const { runtime } = result;
    const listedVerdict = runtime.hydrator.sendVerdict("conv-listada");

    // Listada sin leer: la puerta BLOQUEA con el motivo exacto del
    // hidratador real — el controlador usa la puerta de la composición.
    await expect(
      runtime.controller.sendMessage({ conversationId: "conv-listada", text: "hola" }),
    ).rejects.toMatchObject({
      code: "historyNotHydrated",
      message: listedVerdict?.message,
    });
    // Id genuinamente nuevo: la puerta LO PERMITE (`null`) y el fallo
    // posterior es `invalidConversation`, no un bloqueo de la puerta.
    await expect(
      runtime.controller.sendMessage({ conversationId: "conv-nueva", text: "hola" }),
    ).rejects.toMatchObject({ code: "invalidConversation" });
    // En los dos casos: cero escrituras y cero inferencia.
    expect(port.writes).toEqual([]);
    expect(transport.sendInputs).toEqual([]);
    expect(transport.cancelCalls).toEqual([]);
  });

  it("preserva los veredictos del hidratador en cada estado (loading → missing)", async () => {
    const { handle, port } = createComposition();
    port.listWith([summary("conv-listada")]);
    const heldGet = port.holdGet("conv-listada");

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const { runtime } = result;

    // Listada sin leer: `historyNotHydrated` (listada, no leída).
    expect(handle.gate("conv-listada")).toEqual(runtime.hydrator.sendVerdict("conv-listada"));
    expect(handle.gate("conv-listada")?.code).toBe("historyNotHydrated");

    // Lectura en curso: `historyLoading`, veredicto íntegro del hidratador.
    const loading = runtime.hydrator.loadConversation("conv-listada");
    expect(handle.gate("conv-listada")).toEqual(runtime.hydrator.sendVerdict("conv-listada"));
    expect(handle.gate("conv-listada")?.code).toBe("historyLoading");

    // Registro ausente al resolver: `historyRecordMissing`.
    heldGet.resolve(null);
    await loading;
    expect(handle.gate("conv-listada")).toEqual(runtime.hydrator.sendVerdict("conv-listada"));
    expect(handle.gate("conv-listada")?.code).toBe("historyRecordMissing");
  });
});

/* ─────────────── 4. Rechazo antes de enlazar ─────────────── */

describe("storageRuntime: puerta sin enlazar (fail-closed)", () => {
  it("antes de inicializar, la puerta RECHAZA: nunca permite", () => {
    const { handle } = createComposition();
    expectCompositionIncomplete(handle.gate("cualquier-id"));
  });

  it("durante la inicialización (sondeo retenido), la puerta sigue rechazando", async () => {
    const { handle, port } = createComposition();
    const held = port.holdStatus();

    const initializing = handle.initialize();
    // La composición está en curso: todavía no hay hidratador enlazado.
    expectCompositionIncomplete(handle.gate("cualquier-id"));

    held.resolve({ available: true, schemaVersion: 1, error: null });
    const result = await initializing;
    expect(result.ok).toBe(true);
  });

  it("tras `dispose()`, la puerta vuelve a rechazar: sin resurrección", async () => {
    const { handle, port } = createComposition();
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    const { runtime } = result;
    expect(handle.gate("conv-listada")?.code).toBe("historyNotHydrated");

    runtime.dispose();
    // La puerta se cierra al liberar: ya no consulta al hidratador liberado.
    expectCompositionIncomplete(handle.gate("conv-listada"));
  });
});

/* ─────────────── 6–7. Inicialización única y resultado estable ─────────────── */

describe("storageRuntime: inicialización única y estable", () => {
  it("llamadas concurrentes reciben la MISMA promesa: un sondeo, un listado", async () => {
    const { handle, port } = createComposition();
    const held = port.holdList();

    const first = handle.initialize();
    const second = handle.initialize();
    // Reserva single-flight: la MISMA referencia de promesa, antes de
    // cualquier operación asíncrona completada.
    expect(second).toBe(first);
    // El sondeo ya se hizo una vez (reserva antes del primer await).
    expect(port.statusCalls).toBe(1);

    held.resolve([summary("conv-listada")]);
    const [r1, r2] = await Promise.all([first, second]);
    expect(r1.ok).toBe(true);
    expect(r2).toBe(r1);
    expect(port.listCalls).toBe(1);
  });

  it("éxito: el resultado es estable (mismo runtime) y sin reapertura", async () => {
    const { handle, port } = createComposition();
    port.listWith([summary("conv-listada")]);

    const first = await handle.initialize();
    const second = await handle.initialize();
    expect(second).toBe(first);
    if (!first.ok || !second.ok) return;
    expect(second.runtime).toBe(first.runtime);
    expect(port.statusCalls).toBe(1);
    expect(port.listCalls).toBe(1);
  });

  it("fracaso: el resultado es estable (mismo fracaso) y sin reapertura", async () => {
    const { handle, port } = createComposition();
    port.unavailableStatus({
      code: "storageOccupied",
      message: "otra instancia tiene la base en exclusiva",
    });

    const first = await handle.initialize();
    const second = await handle.initialize();
    expect(second).toBe(first);
    expect(first.ok).toBe(false);
    if (first.ok) return;
    expect(first.failure.phase).toBe("probe");
    expect(first.failure.code).toBe("storageOccupied");
    // Sin reintentos: un único sondeo en toda la vida del handle.
    expect(port.statusCalls).toBe(1);
  });
});

/* ─────────────── 8. Suscripción única al transporte ─────────────── */

describe("storageRuntime: transporte único", () => {
  it("el controlador se suscribe UNA vez; `dispose()` da de baja UNA vez", async () => {
    const { handle, port, transport } = createComposition();
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;
    expect(transport.subscribeCount).toBe(1);
    expect(transport.unsubscribeCount).toBe(0);

    result.runtime.dispose();
    expect(transport.unsubscribeCount).toBe(1);
    // Idempotente: una doble baja no vuelve a tocar el transporte.
    result.runtime.dispose();
    expect(transport.unsubscribeCount).toBe(1);
  });
});

/* ─────────────── 9–14. Sondeo fail-closed ─────────────── */

describe("storageRuntime: sondeo de disponibilidad fail-closed", () => {
  const unavailableCases: ReadonlyArray<readonly [string, string]> = [
    ["storageOccupied", "otra instancia tiene la base en exclusiva"],
    ["storageLockUnavailable", "no se pudo garantizar la exclusividad"],
    ["incompatibleSchema", "el esquema del almacén es incompatible"],
    ["corrupted", "el almacén está corrupto"],
  ];

  it.each(unavailableCases)(
    "disponibilidad `false` con %s: se declara el motivo íntegro, sin construir nada",
    async (code, reason) => {
      const { handle, port } = createComposition();
      port.unavailableStatus({ code, message: reason });

      const result = await handle.initialize();

      expect(result.ok).toBe(false);
      if (result.ok) return;
      expect(result.failure.phase).toBe("probe");
      // El código estable del dominio se conserva SIN re-mapeo.
      expect(result.failure.code).toBe(code);
      expect(result.failure.message).toBe(reason);
      // Nada construido ni leído: el fallo se declara antes de tocar nada.
      expect(port.statusCalls).toBe(1);
      expect(port.listCalls).toBe(0);
      expect(port.getCalls).toEqual([]);
      expect(port.writes).toEqual([]);
    },
  );

  it("disponibilidad `false` SIN motivo declarado: se declara no disponible", async () => {
    const { handle, port } = createComposition();
    port.unavailableStatusWithoutReason();

    const result = await handle.initialize();
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("probe");
    expect(result.failure.code).toBe("storageUnavailable");
  });

  it("rechazo IPC sin forma reconocible: `ipcRejected` y motivo conservado", async () => {
    const { handle, port } = createComposition();
    port.rejectStatus(new Error("el motor respondió sin forma reconocible"));

    const result = await handle.initialize();
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("probe");
    expect(result.failure.code).toBe("ipcRejected");
    // El motivo original NO se pierde.
    expect(result.failure.message).toBe("el motor respondió sin forma reconocible");
  });

  it("rechazo tipado del sondeo: el código se conserva íntegro", async () => {
    const { handle, port } = createComposition();
    port.rejectStatus({ code: "corrupted", message: "fila corrupta en el listado" });

    const result = await handle.initialize();
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("probe");
    expect(result.failure.code).toBe("corrupted");
    expect(result.failure.message).toBe("fila corrupta en el listado");
  });

  it("respuesta del sondeo con forma inválida: `storageShapeRejected`", async () => {
    const { handle, port } = createComposition();
    port.malformedStatus();

    const result = await handle.initialize();
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("probe");
    expect(result.failure.code).toBe("storageShapeRejected");
  });
});

/* ─────────────── 15–17. Plazo, respuesta tardía y sin reintentos ─────────────── */

describe("storageRuntime: plazo del sondeo", () => {
  it("plazo excedido: fallo declarado; la llamada IPC NO se cancela", async () => {
    const { handle, port } = createComposition({ statusTimeoutMs: 5 });
    const held = port.holdStatus();

    const result = await handle.initialize();

    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("probe");
    expect(result.failure.code).toBe("storageUnavailable");
    expect(result.failure.message).toContain("plazo");
    // La llamada IPC NO se cancela (no existe cancelación en el contrato
    // del puerto): se hizo UN sondeo y la respuesta real sigue su curso —
    // la prueba siguiente demuestra que llega tarde y sin efecto.
    expect(port.statusCalls).toBe(1);
    held.resolve({ available: true, schemaVersion: 1, error: null });
  });

  it("respuesta tardía tras el plazo: sin efecto, no resucita ni reintenta", async () => {
    const { handle, port } = createComposition({ statusTimeoutMs: 5 });
    const held = port.holdStatus();

    const failed = await handle.initialize();
    expect(failed.ok).toBe(false);

    // La respuesta real llega TARDE: nadie la vuelve a leer.
    held.resolve({ available: true, schemaVersion: 1, error: null });
    await flush();

    // El resultado sigue siendo el MISMO fracaso: sin resurrección.
    const again = await handle.initialize();
    expect(again).toBe(failed);
    expect(again.ok).toBe(false);
    // Sin reintentos automáticos: un único sondeo en toda la vida.
    expect(port.statusCalls).toBe(1);
    expect(port.listCalls).toBe(0);
    // La puerta sigue fallando closed: nada resucitó.
    expectCompositionIncomplete(handle.gate("cualquier-id"));
  });

  it("tras cualquier fracaso del sondeo NO hay reintentos ni reapertura", async () => {
    const { handle, port } = createComposition();
    port.rejectStatus(new Error("rechazo sin forma"));

    const first = await handle.initialize();
    expect(first.ok).toBe(false);

    // Cada nueva llamada recibe el mismo resultado estable: ni un
    // sondeo nuevo, ni un runtime tardío.
    const second = await handle.initialize();
    const third = await handle.initialize();
    expect(second).toBe(first);
    expect(third).toBe(first);
    expect(port.statusCalls).toBe(1);
    expect(port.listCalls).toBe(0);
  });
});

/* ─────────────── 18–19. Fallo de construcción + limpieza ─────────────── */

describe("storageRuntime: fallo de construcción y limpieza", () => {
  it("fallo del hidratador: fase declarada, motivo conservado, controlador liberado", async () => {
    const { handle, port, transport } = createComposition({}, {
      hydrator: () => {
        throw { code: "storageOccupied", message: "fallo inyectado del hidratador" };
      },
    });
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();

    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("hydrator");
    // El motivo tipado se conserva íntegro.
    expect(result.failure.code).toBe("storageOccupied");
    expect(result.failure.message).toBe("fallo inyectado del hidratador");
    // Limpieza: lo ya construido (el controlador) se liberó con su
    // `dispose()` — observable en la baja única del transporte.
    expect(transport.subscribeCount).toBe(1);
    expect(transport.unsubscribeCount).toBe(1);
    // Nunca llegó a leer el listado ni escribió nada.
    expect(port.listCalls).toBe(0);
    expect(port.writes).toEqual([]);
    // La puerta vuelve a fallar closed: la composición fallida no queda
    // con un hidratador enlazado.
    expectCompositionIncomplete(handle.gate("cualquier-id"));
    // El resultado es estable: una segunda llamada no reintenta.
    const again = await handle.initialize();
    expect(again).toBe(result);
    expect(port.statusCalls).toBe(1);
  });

  it("fallo del hidratador con `Error` sin forma: conserva el mensaje original", async () => {
    const { handle } = createComposition({}, {
      hydrator: () => {
        throw new Error("el hidratador rechazó la composición");
      },
    });

    const result = await handle.initialize();
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("hydrator");
    expect(result.failure.code).toBe("ipcRejected");
    expect(result.failure.message).toBe("el hidratador rechazó la composición");
  });

  it("fallo del reconciliador: fase declarada, hidratador y controlador liberados", async () => {
    const { handle, port, transport, captured } = createComposition({}, {
      reconciler: () => {
        throw {
          code: "storageLockUnavailable",
          message: "fallo inyectado del reconciliador",
        };
      },
    });
    port.listWith([summary("conv-listada")]);

    const result = await handle.initialize();

    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("reconciler");
    expect(result.failure.code).toBe("storageLockUnavailable");
    expect(result.failure.message).toBe("fallo inyectado del reconciliador");
    // Limpieza en orden inverso: el hidratador YA construido y enlazado se
    // liberó (observable: `disposed` y sus operaciones rechazan) y el
    // controlador también (baja única del transporte).
    expect(captured.builtHydrator?.disposed).toBe(true);
    expect(transport.unsubscribeCount).toBe(1);
    // La puerta se desenlazó: falla closed de nuevo.
    expectCompositionIncomplete(handle.gate("conv-listada"));
    expect(port.writes).toEqual([]);
  });
});

/* ─────────────── 20–22. Listado único y cero lecturas individuales ─────────────── */

describe("storageRuntime: inicialización solo con metadatos", () => {
  it("`loadList` lee los metadatos EXACTAMENTE una vez", async () => {
    const { handle, port } = createComposition();
    const held = port.holdList();

    const initializing = handle.initialize();
    // El sondeo resuelve (respuesta por defecto inmediata) y la
    // inicialización llega al listado, que queda retenido.
    await flush();
    expect(port.listCalls).toBe(1);
    held.resolve([summary("conv-1"), summary("conv-2")]);
    const result = await initializing;
    expect(result.ok).toBe(true);

    // Una sola lectura de listado en toda la vida del runtime (ni el
    // reconciliador la repite por sí solo).
    await flush();
    expect(port.listCalls).toBe(1);
    if (result.ok) result.runtime.dispose();
    expect(port.listCalls).toBe(1);
  });

  it("cero lecturas individuales de conversaciones durante la inicialización", async () => {
    const { handle, port } = createComposition();
    port.listWith([summary("conv-1"), summary("conv-2"), summary("conv-3")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    await flush();

    // El listado trae metadatos: NINGUNA conversación se hidrata por su
    // cuenta durante la inicialización (la lectura es a demanda).
    expect(port.getCalls).toEqual([]);
    if (result.ok) {
      expect(result.runtime.hydrator.getSnapshot().list.entries).toHaveLength(3);
      expect(result.runtime.hydrator.getSnapshot().conversations.size).toBe(3);
      // Las tres siguen listadas sin leer: nadie pidió leerlas.
      for (const id of ["conv-1", "conv-2", "conv-3"]) {
        expect(result.runtime.hydrator.getSnapshot().conversations.get(id)?.status)
          .toBe("notHydrated");
      }
      result.runtime.dispose();
    }
  });

  it("el fallo del listado NO se convierte en historial vacío: falla closed", async () => {
    const { handle, port } = createComposition();
    port.failListWith({ code: "corrupted", message: "el listado está corrupto" });

    const result = await handle.initialize();

    expect(result.ok).toBe(false);
    if (result.ok) return;
    // El motivo declarado por el puerto se conserva íntegro: no se finge un
    // listado vacío legible.
    expect(result.failure.phase).toBe("list");
    expect(result.failure.code).toBe("corrupted");
    expect(result.failure.message).toBe("el listado está corrupto");
    expect(port.listCalls).toBe(1);
    // Limpieza: la composición fallida no queda con nada enlazado.
    expectCompositionIncomplete(handle.gate("conv-listada"));
  });

  it("el fallo del listado con código de no disponibilidad también bloquea", async () => {
    const { handle, port } = createComposition();
    port.failListWith({
      code: "storageOccupied",
      message: "otra instancia tiene la base en exclusiva",
    });

    const result = await handle.initialize();
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("list");
    expect(result.failure.code).toBe("storageOccupied");
    expect(result.failure.message).toBe("otra instancia tiene la base en exclusiva");
  });
});

/* ─────────────── 23 y 26. Cero reconciliación automática y cero efectos ─────────────── */

describe("storageRuntime: cero efectos involuntarios", () => {
  it("cero reconciliaciones automáticas tras la inicialización", async () => {
    const { handle, port } = createComposition();
    port.listWith([summary("conv-1"), summary("conv-2")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    await flush();
    await flush();

    // Si el reconciliador se hubiera autoejecutado, habría vuelto a listar
    // (candidatos) y/o leído conversaciones: nada de eso ocurrió.
    expect(port.listCalls).toBe(1);
    expect(port.getCalls).toEqual([]);
    expect(port.writes).toEqual([]);
    if (result.ok) result.runtime.dispose();
  });

  it("cero escrituras y cero inferencia durante y tras la inicialización", async () => {
    const { handle, port, transport } = createComposition();
    port.listWith([summary("conv-1")]);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    await flush();

    expect(port.writes).toEqual([]);
    expect(transport.sendInputs).toEqual([]);
    expect(transport.cancelCalls).toEqual([]);
    // El canal sigue suscrito una sola vez: la inicialización no abrió
    // ninguna suscripción extra.
    expect(transport.subscribeCount).toBe(1);
    if (result.ok) result.runtime.dispose();
  });
});

/* ─────────────── 24–25. Cableado del reconciliador ─────────────── */

describe("storageRuntime: cableado del reconciliador", () => {
  it("`reload` está cableado a `hydrator.reloadConversation`", async () => {
    const { handle, port, captured } = createComposition();
    port.listWith([summary("conv-listada")]);
    port.getWith("conv-listada", null);

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;

    // La opción `reload` recibida por el reconciliador REAL es la del
    // hidratador publicado: releer pasa por `reloadConversation`.
    expect(captured.reconciler?.reload).toBeInstanceOf(Function);
    await captured.reconciler?.reload?.("conv-listada");
    expect(port.getCalls).toContain("conv-listada");
    // Y el hidratador publicado registró el nuevo estado declarado.
    expect(
      result.runtime.hydrator.getSnapshot().conversations.get("conv-listada")?.status,
    ).toBe("missing");
  });

  it("`hydrationPending` está cableado a `hydrator.needsRehydration`", async () => {
    const { handle, port, captured } = createComposition();
    port.listWith([summary("conv-ok"), summary("conv-mala")]);
    port.failGet("conv-mala", { code: "corrupted", message: "fila corrupta" });

    const result = await handle.initialize();
    expect(result.ok).toBe(true);
    if (!result.ok) return;

    // Listada sin leer: NO hay hidratación pendiente (nadie pidió leerla).
    expect(captured.reconciler?.hydrationPending?.("conv-ok")).toBe(false);
    // Id jamás visto: tampoco.
    expect(captured.reconciler?.hydrationPending?.("conv-desconocido")).toBe(false);

    // Lectura fallida: el hidratador la declara pendiente de relectura y la
    // opción `hydrationPending` del reconciliador lo consulta allí.
    await result.runtime.hydrator.loadConversation("conv-mala");
    expect(result.runtime.hydrator.needsRehydration("conv-mala")).toBe(true);
    expect(captured.reconciler?.hydrationPending?.("conv-mala")).toBe(true);
  });
});

/* ═══════════ T0.I2.1 — Revisión y endurecimiento (E-01, E-02, E-03) ═══════════ */

describe("storageRuntime: puerta cerrada durante TODA la inicialización (E-01)", () => {
  it("mientras el listado está pendiente, la puerta RECHAZA: nunca es permisiva", async () => {
    const { handle, port } = createComposition();
    const held = port.holdList();

    const initializing = handle.initialize();
    // El sondeo resuelve y la composición llega al listado, que queda
    // retenido: sondeo superado, controlador e hidratador construidos,
    // listado AÚN en carga, reconciliador sin construir.
    await flush();
    expect(port.listCalls).toBe(1);

    // La conversación persistida aún es desconocida para el hidratador (el
    // listado no ha llegado): un hidratador ENLAZADO respondería `null`
    // (PERMITIRÍA). La puerta debe seguir fallando closed.
    expectCompositionIncomplete(handle.gate("conv-listada"));

    held.resolve([summary("conv-listada")]);
    const result = await initializing;
    expect(result.ok).toBe(true);
    // Publicada la composición completa: la puerta delega en el hidratador
    // real y conserva sus veredictos íntegros.
    if (result.ok) {
      const listedVerdict = result.runtime.hydrator.sendVerdict("conv-listada");
      expect(listedVerdict).not.toBeNull();
      expect(handle.gate("conv-listada")).toEqual(listedVerdict);
      result.runtime.dispose();
    }
  });

  it("tras un fallo del listado, la puerta sigue RECHAZANDO", async () => {
    const { handle, port } = createComposition();
    port.failListWith({ code: "corrupted", message: "el listado está corrupto" });

    const result = await handle.initialize();

    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("list");
    // La composición falló: la puerta no consulta a un hidratador a medio
    // camino; rechaza (composición incompleta), nunca permite.
    expectCompositionIncomplete(handle.gate("conv-listada"));
  });

  it("durante la construcción del reconciliador, la puerta sigue RECHAZANDO", async () => {
    const port = new ScriptedRuntimePort();
    const transport = new FakeTransport();
    port.listWith([summary("conv-listada")]);

    let verdictDuringConstruction: HistoryVerdict | null | undefined;
    let handleRef: StorageRuntimeHandle | null = null;
    const handle = createStorageRuntime({
      port,
      transport,
      profileId: "profile-a",
      constructionOverrides: {
        reconciler: (reconcilerOptions) => {
          // Observamos la puerta DESDE DENTRO de la construcción del
          // reconciliador: la composición aún no está completa.
          if (handleRef !== null) {
            verdictDuringConstruction = handleRef.gate("conv-listada");
          }
          return new ConversationReconciler(reconcilerOptions);
        },
      },
    });
    handleRef = handle;

    const result = await handle.initialize();

    expect(result.ok).toBe(true);
    // Durante la construcción del reconciliador la puerta rechaza: la
    // composición no estaba completa y no podía permitir ningún turno.
    expectCompositionIncomplete(verdictDuringConstruction);
    // Publicada: la puerta consulta al hidratador real con sus veredictos.
    if (result.ok) {
      expect(handle.gate("conv-listada")).toEqual(
        result.runtime.hydrator.sendVerdict("conv-listada"),
      );
      result.runtime.dispose();
    }
  });
});

describe("storageRuntime: reentrada desde el puerto (E-02)", () => {
  it("una llamada reentrante desde el primer `status()` recibe la MISMA promesa", async () => {
    const { handle, port, transport } = createComposition();
    port.listWith([summary("conv-listada")]);

    let reentrant!: Promise<StorageRuntimeInitResult>;
    port.onStatus = () => {
      // Reentrada deliberada desde la PRIMERA ejecución de `status()`: la
      // reserva de inicialización ya debe existir ANTES de ejecutar una
      // sola línea de código de inicialización o de dependencia externa.
      if (port.statusCalls === 1) reentrant = handle.initialize();
    };

    const first = handle.initialize();

    expect(reentrant).toBeDefined();
    // La llamada reentrante recibe EXACTAMENTE la misma promesa.
    expect(reentrant).toBe(first);

    const [r1, r2] = await Promise.all([first, reentrant]);
    expect(r1.ok).toBe(true);
    expect(r2).toBe(r1);
    // Un único sondeo, un único listado y UNA sola suscripción al
    // transporte: la reentrada no duplicó nada.
    expect(port.statusCalls).toBe(1);
    expect(port.listCalls).toBe(1);
    expect(transport.subscribeCount).toBe(1);
    if (r1.ok) r1.runtime.dispose();
  });

  it("la reentrada durante un sondeo que FALLA también recibe el mismo fracaso estable", async () => {
    const { handle, port, transport } = createComposition();
    port.unavailableStatus({
      code: "storageOccupied",
      message: "otra instancia tiene la base en exclusiva",
    });

    let reentrant!: Promise<StorageRuntimeInitResult>;
    port.onStatus = () => {
      if (port.statusCalls === 1) reentrant = handle.initialize();
    };

    const first = await handle.initialize();
    const second = await reentrant;

    expect(first.ok).toBe(false);
    // Mismo desenlace estable: la reentrada no creó una segunda
    // inicialización ni un segundo resultado.
    expect(second).toBe(first);
    expect(port.statusCalls).toBe(1);
    // Nada construido: el fallo se declaró antes de tocar el transporte.
    expect(transport.subscribeCount).toBe(0);
  });
});

describe("storageRuntime: resistencia de la limpieza y coherencia del sondeo (E-03)", () => {
  it("un `dispose()` que lanza durante la limpieza no impede liberar el resto ni rechaza `initialize()`", async () => {
    const { handle, port, transport } = createComposition({}, {
      hydrator: (hydratorOptions) => {
        const built = new ConversationHydrator(hydratorOptions);
        // Defecto inyectado (SOLO prueba): el `dispose()` del hidratador
        // lanza. La limpieza NO debe detenerse ahí ni convertir el fracaso
        // declarado en una promesa rechazada.
        built.dispose = () => {
          throw new Error("el dispose del hidratador lanzó");
        };
        return built;
      },
    });
    port.failListWith({ code: "corrupted", message: "el listado está corrupto" });

    const result = await handle.initialize();

    // `initialize()` RESUELVE (nunca rechaza) con el fracaso ORIGINAL del
    // listado: el motivo declarado se conserva íntegro.
    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("list");
    expect(result.failure.code).toBe("corrupted");
    expect(result.failure.message).toBe("el listado está corrupto");
    // El componente POSTERIOR en el orden de limpieza (el controlador) se
    // liberó pese al dispose que lanzó el hidratador: la baja única del
    // transporte lo demuestra.
    expect(transport.subscribeCount).toBe(1);
    expect(transport.unsubscribeCount).toBe(1);
    // La puerta sigue fallando closed.
    expectCompositionIncomplete(handle.gate("conv-listada"));
  });

  it("`available: true` con error declarado NO se confirma como disponible", async () => {
    const { handle, port } = createComposition();
    port.contradictoryStatus({
      code: "corrupted",
      message: "estado incoherente declarado por el store",
    });

    const result = await handle.initialize();

    expect(result.ok).toBe(false);
    if (result.ok) return;
    expect(result.failure.phase).toBe("probe");
    // Fail-closed bajo contradicción: el motivo declarado por el store
    // manda y se conserva íntegro; la disponibilidad NO se confirma.
    expect(result.failure.code).toBe("corrupted");
    expect(result.failure.message).toBe("estado incoherente declarado por el store");
    // Nada construido ni leído tras la contradicción.
    expect(port.listCalls).toBe(0);
    expect(port.getCalls).toEqual([]);
  });

  it("la unicidad es POR HANDLE: dos handles del mismo contexto se inicializan de forma independiente", async () => {
    const port = new ScriptedRuntimePort();
    const transport = new FakeTransport();
    port.listWith([summary("conv-listada")]);
    const handleA = createStorageRuntime({ port, transport });
    const handleB = createStorageRuntime({ port, transport });

    const [ra, rb] = await Promise.all([handleA.initialize(), handleB.initialize()]);

    expect(ra.ok).toBe(true);
    expect(rb.ok).toBe(true);
    // Cada handle reservó SU propia inicialización: dos sondeos, dos
    // listados y dos runtimes independientes. El singleton global por
    // contexto JavaScript NO existe (ni debe existir todavía): la
    // unicidad global pertenece a la integración de producción (I3).
    expect(port.statusCalls).toBe(2);
    expect(port.listCalls).toBe(2);
    if (ra.ok) ra.runtime.dispose();
    if (rb.ok) rb.runtime.dispose();
  });
});