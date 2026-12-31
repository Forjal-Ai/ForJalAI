// @vitest-environment node
/**
 * Cliente del transporte de pruebas del harness integrado (T0.I3.2-D).
 *
 * **Infraestructura de pruebas**: construye (cargo), lanza y habla con el
 * binario `turn_gateway_harness` (JSON líneas por stdio). Las operaciones
 * llegan al Rust REAL (gateway + autoridad + manager + SQLite temporal);
 * nada de esto se cablea a la aplicación de producción.
 *
 * Ciclo de vida: un harness por proceso de worker de vitest (singleton de
 * módulo). El proceso muere con `stopHarness()`; además, si el proceso padre
 * muere sin llamarlo, la tubería de stdin se cierra y el harness se demuele
 * solo (no deja procesos huérfanos).
 */

import {
  execFileSync,
  spawn,
  type ChildProcess,
} from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import type { InferenceEventDto } from "../lib/inference";
import type { SessionGatewayTransport } from "../lib/sessionTurnGateway";

/** Versión del protocolo que este cliente exige (ver `PROTOCOL_VERSION` en
 *  el harness Rust): un desacuerdo se declara, nunca se interpreta a ciegas. */
const EXPECTED_PROTOCOL = 1;

/** Límites de vida del arranque (la compilación incremental es rápida; el
 *  primer build en frío paga los enlaces). */
const BUILD_TIMEOUT_MS = 300_000;
const READY_TIMEOUT_MS = 60_000;

/** Tope de stderr retenido para diagnóstico (sin crecimiento sin límite). */
const STDERR_CAP_BYTES = 64 * 1024;

/** Rechazo del harness con la forma `{code, message}` del contrato (la
 *  traduce el cliente fino del gateway sin pérdida). */
export interface HarnessRejection {
  code: string;
  message: string;
}

/** Fallo puro del transporte (el proceso murió, la tubería se cerró…): no es
 *  un rechazo del dominio, es la infraestructura de pruebas caída. */
export class HarnessTransportError extends Error {
  readonly code = "harnessTransport";
  constructor(message: string) {
    super(message);
    this.name = "HarnessTransportError";
  }
}

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (reason: unknown) => void;
}

/** Cliente del harness: una instancia = un proceso de harness = una
 *  generación viva de autoridad + base + manager. */
export class HarnessClient implements SessionGatewayTransport {
  private readonly child: ChildProcess;
  private readonly pending = new Map<number, PendingCall>();
  private readonly listeners = new Set<
    (event: InferenceEventDto, epoch: number) => void
  >();
  private buffer = "";
  private stderrTail = "";
  private nextId = 1;
  private exited = false;
  private currentEpoch = 0;
  private sessionIdValue = "";
  private readyPromise: Promise<HarnessClient> | null = null;
  private readyResolve: ((client: HarnessClient) => void) | null = null;
  private readyReject: ((reason: unknown) => void) | null = null;
  private readyTimer: ReturnType<typeof setTimeout> | null = null;

  private constructor(child: ChildProcess) {
    this.child = child;
    child.stdout?.setEncoding("utf8");
    child.stdout?.on("data", (chunk: string) => this.consume(chunk));
    child.stderr?.setEncoding("utf8");
    child.stderr?.on("data", (chunk: string) => {
      this.stderrTail = (this.stderrTail + chunk).slice(-STDERR_CAP_BYTES);
    });
    child.on("error", (err) =>
      this.failAll(
        new HarnessTransportError(`El harness no pudo ejecutarse: ${err.message}`),
      ),
    );
    child.on("exit", (code, signal) =>
      this.failAll(
        new HarnessTransportError(
          `El harness terminó (code=${code}, signal=${signal}). stderr: ${this.stderrTail || "(vacío)"}`,
        ),
      ),
    );
  }

  /** Epoch de la generación vigente: los eventos de generaciones anteriores
   *  se descartan (un worker retrasado puede emitir con su epoch vieja). */
  get epoch(): number {
    return this.currentEpoch;
  }

  /** Identidad de sesión de la generación vigente. */
  get sessionId(): string {
    return this.sessionIdValue;
  }

  /** stderr retenido (diagnóstico de fallos del proceso). */
  get stderr(): string {
    return this.stderrTail;
  }

  /**
   * Construye el binario (cargo incremental), lo lanza y espera la línea
   * `ready`. Un fallo de compilación o un harness que no arranca se
   * declaran ruidosamente: la suite de integración NO degrada a mocks en
   * silencio.
   */
  static async start(): Promise<HarnessClient> {
    const here = path.dirname(fileURLToPath(import.meta.url));
    // src/testing → raíz del repositorio.
    const repoRoot = path.resolve(here, "..", "..");
    const manifest = path.join(repoRoot, "src-tauri", "Cargo.toml");
    const exeName =
      process.platform === "win32"
        ? "turn_gateway_harness.exe"
        : "turn_gateway_harness";
    const exe = path.join(repoRoot, "src-tauri", "target", "debug", exeName);

    try {
      execFileSync(
        "cargo",
        [
          "build",
          "--locked",
          "--quiet",
          "--bin",
          "turn_gateway_harness",
          "--features",
          "harness",
          "--manifest-path",
          manifest,
        ],
        {
          timeout: BUILD_TIMEOUT_MS,
          stdio: ["ignore", "ignore", "pipe"],
          encoding: "utf8",
          maxBuffer: 16 * 1024 * 1024,
        },
      );
    } catch (err) {
      const detail =
        typeof err === "object" && err !== null && "stderr" in err
          ? String((err as { stderr?: unknown }).stderr)
          : String(err);
      throw new HarnessTransportError(
        `No se pudo construir el harness (cargo build): ${detail.trim() || "desconocido"}`,
      );
    }
    if (!existsSync(exe)) {
      throw new HarnessTransportError(
        `El binario del harness no existe tras construir: ${exe}`,
      );
    }

    const child = spawn(exe, [], { stdio: ["pipe", "pipe", "pipe"] });
    const client = new HarnessClient(child);
    return client.waitReady();
  }

  /** Espera la línea `ready` (con límite de vida) y devuelve este cliente. */
  private waitReady(): Promise<HarnessClient> {
    if (this.readyPromise !== null) return this.readyPromise;
    if (this.exited) {
      return Promise.reject(
        new HarnessTransportError(
          `El harness terminó antes de estar listo. stderr: ${this.stderrTail || "(vacío)"}`,
        ),
      );
    }
    this.readyPromise = new Promise<HarnessClient>((resolve, reject) => {
      this.readyResolve = resolve;
      this.readyReject = reject;
      this.readyTimer = setTimeout(() => {
        reject(
          new HarnessTransportError(
            `El harness no publicó su línea ready en ${READY_TIMEOUT_MS} ms. stderr: ${this.stderrTail || "(vacío)"}`,
          ),
        );
      }, READY_TIMEOUT_MS);
    });
    return this.readyPromise;
  }

  /* ─────────────── Transporte ─────────────── */

  /** Invoca una operación del contrato y resuelve con el `result` del
   *  backend; rechaza con el `{code, message}` del rechazo o con un fallo
   *  puro de transporte. */
  async invoke<T>(op: string, params: unknown): Promise<T> {
    if (this.exited) {
      throw new HarnessTransportError(
        `El harness ya terminó; la operación «${op}» no puede enviarse.`,
      );
    }
    const id = this.nextId++;
    const line = JSON.stringify({ id, op, params });
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, {
        resolve: resolve as (value: unknown) => void,
        reject,
      });
      try {
        this.child.stdin?.write(`${line}\n`);
      } catch (err) {
        this.pending.delete(id);
        reject(
          new HarnessTransportError(
            `No se pudo escribir en la tubería del harness: ${String(err)}`,
          ),
        );
      }
    });
  }

  /** Suscripción a los eventos de inferencia del harness (canal de eventos
   *  del transporte). Sólo se entregan los eventos de la epoch vigente. */
  subscribeEvents(
    listener: (event: InferenceEventDto, epoch: number) => void,
  ): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  /** Aplica el desenlace de `harness.reset`: epoch y sesión nuevas (los
   *  eventos de la generación anterior dejan de entregarse). */
  adoptReset(result: { sessionId: string; epoch: number }): void {
    this.sessionIdValue = result.sessionId;
    this.currentEpoch = result.epoch;
  }

  /** Termina el proceso del harness. Cierre ordenado primero (stdin EOF →
   *  demolición → salida propia) con un `kill` de respaldo: el harness se
   *  autodestruye al cerrarse su stdin pase lo que pase, así que no queda
   *  proceso colgado en ningún escenario; el `kill` sólo acelera el final. */
  stop(): void {
    if (this.exited) return;
    try {
      this.child.stdin?.end();
    } catch {
      // La tubería ya estaba cerrada: el harness morirá igual (EOF).
    }
    const fallback = setTimeout(() => {
      try {
        this.child.kill();
      } catch {
        // El proceso ya murió: nada que terminar.
      }
    }, 2000);
    // Sin retener el proceso padre: si éste termina antes, el cierre de
    // stdin del harness sigue garantizando su autodestrucción. `unref` es
    // API de Node (`Timeout`); el `setTimeout` global tipado por DOM devuelve
    // un número, de modo que la capacidad se consulta sin suposiciones.
    (fallback as unknown as { unref?: () => void }).unref?.();
  }

  /* ─────────────── Parseo de stdio ─────────────── */

  private consume(chunk: string): void {
    this.buffer += chunk;
    let index: number;
    while ((index = this.buffer.indexOf("\n")) >= 0) {
      const line = this.buffer.slice(0, index).trim();
      this.buffer = this.buffer.slice(index + 1);
      if (line.length > 0) this.handleLine(line);
    }
  }

  private handleLine(line: string): void {
    let parsed: unknown;
    try {
      parsed = JSON.parse(line);
    } catch {
      // Una línea no JSON no es del protocolo: se ignora (el harness nunca
      // escribe a stdout algo que no sea protocolo).
      return;
    }
    if (typeof parsed !== "object" || parsed === null) return;
    const msg = parsed as Record<string, unknown>;

    if (msg.ready === true) {
      this.handleReady(msg);
      return;
    }
    if (msg.event === "inference") {
      this.handleEvent(msg);
      return;
    }
    this.handleResponse(msg);
  }

  private handleReady(msg: Record<string, unknown>): void {
    const protocol = msg.protocol;
    const sessionId = msg.sessionId;
    if (protocol !== EXPECTED_PROTOCOL || typeof sessionId !== "string") {
      const reason = new HarnessTransportError(
        `La línea ready del harness no cumple el protocolo esperado ` +
          `(protocol=${String(protocol)}, esperado=${EXPECTED_PROTOCOL}).`,
      );
      this.settleReadyReject(reason);
      return;
    }
    this.sessionIdValue = sessionId;
    // Las generaciones del harness empiezan en epoch 1 (`build_generation`).
    this.currentEpoch = 1;
    this.settleReadyResolve(this);
  }

  private settleReadyResolve(client: HarnessClient): void {
    if (this.readyTimer !== null) clearTimeout(this.readyTimer);
    this.readyResolve?.(client);
    this.readyResolve = null;
    this.readyReject = null;
  }

  private settleReadyReject(reason: unknown): void {
    if (this.readyTimer !== null) clearTimeout(this.readyTimer);
    this.readyReject?.(reason);
    this.readyResolve = null;
    this.readyReject = null;
  }

  private handleEvent(msg: Record<string, unknown>): void {
    const epoch = msg.epoch;
    if (typeof epoch !== "number" || epoch !== this.currentEpoch) return;
    const data = msg.data;
    if (typeof data !== "object" || data === null) return;
    for (const listener of [...this.listeners]) {
      listener(data as InferenceEventDto, epoch);
    }
  }

  private handleResponse(msg: Record<string, unknown>): void {
    const id = msg.id;
    if (typeof id !== "number") return;
    const entry = this.pending.get(id);
    if (entry === undefined) return;
    this.pending.delete(id);
    if (msg.ok === true) {
      entry.resolve(msg.result);
      return;
    }
    if (msg.ok === false) {
      const error = msg.error;
      if (
        typeof error === "object" &&
        error !== null &&
        typeof (error as HarnessRejection).code === "string" &&
        typeof (error as HarnessRejection).message === "string"
      ) {
        const rejection = error as HarnessRejection;
        entry.reject({ code: rejection.code, message: rejection.message });
      } else {
        entry.reject({
          code: "harnessError",
          message: "El harness rechazó la operación sin forma reconocible.",
        });
      }
      return;
    }
    entry.reject({
      code: "harnessProtocol",
      message: `Respuesta del harness sin campo ok: ${JSON.stringify(msg)}`,
    });
  }

  /** El proceso murió (o no pudo arrancar): rechaza TODO lo pendiente y el
   *  ready en curso. */
  private failAll(reason: HarnessTransportError): void {
    if (this.exited) return;
    this.exited = true;
    for (const entry of this.pending.values()) entry.reject(reason);
    this.pending.clear();
    this.settleReadyReject(reason);
  }
}

/* ─────────────── Singleton por proceso de worker ─────────────── */

let sharedClient: HarnessClient | null = null;

/** Devuelve el cliente compartido de este proceso (se lanza en el primer
 *  uso). Cada worker de vitest tiene SU propio harness (base, sesión y
 *  manager propios): los escenarios se aíslan entre sí con `harness.reset`. */
export async function getHarness(): Promise<HarnessClient> {
  if (sharedClient === null) {
    sharedClient = await HarnessClient.start();
  }
  return sharedClient;
}

/** Termina el harness compartido (idempotente). */
export function stopHarness(): void {
  if (sharedClient !== null) {
    sharedClient.stop();
    sharedClient = null;
  }
}
