/**
 * Declaraciones AMBIENTALES mínimas de la stdlib de Node para la
 * infraestructura de pruebas (`src/testing/`), T0.I3.2-D.
 *
 * El proyecto no incluye `@types/node` (y la restricción de T0.I3.2-D prohíbe
 * añadir dependencias): en vez de eso, este archivo declara SOLO la forma de
 * los API de Node que usa el cliente del harness (`child_process`, `fs`,
 * `path`, `url`, `process`). Nada más: una declaración ausente es un error de
 * compilación, no un `any` silencioso. El código de producción no usa estos
 * API (el bundler de la app nunca alcanza `src/testing/`).
 */

/* ─────────────── node:child_process ─────────────── */

declare module "node:child_process" {
  export interface ChildProcessStdin {
    write(data: string): boolean;
    end(): void;
  }

  export interface ChildProcessStdout {
    setEncoding(encoding: string): void;
    on(event: "data", listener: (chunk: string) => void): void;
  }

  export interface ChildProcess {
    readonly stdin: ChildProcessStdin | null;
    readonly stdout: ChildProcessStdout | null;
    readonly stderr: ChildProcessStdout | null;
    on(event: "error", listener: (err: Error) => void): void;
    on(
      event: "exit",
      listener: (code: number | null, signal: string | null) => void,
    ): void;
    kill(): void;
  }

  export interface SpawnOptions {
    stdio?: Array<"pipe" | "ignore" | "inherit">;
  }

  export interface ExecFileSyncOptions {
    timeout?: number;
    stdio?: Array<"pipe" | "ignore" | "inherit">;
    encoding?: string;
    maxBuffer?: number;
  }

  export function spawn(
    command: string,
    args?: readonly string[],
    options?: SpawnOptions,
  ): ChildProcess;

  export function execFileSync(
    command: string,
    args?: readonly string[],
    options?: ExecFileSyncOptions,
  ): string;
}

/* ─────────────── node:fs ─────────────── */

declare module "node:fs" {
  export function existsSync(path: string): boolean;
  /** T3 · fase 4: las pruebas de las viñetas leen el CSS real (Vitest vacía `?raw` de CSS). */
  export function readFileSync(path: string, encoding: "utf8"): string;
  /** T3b: la prueba «sin colores fijos» recorre `src/`. */
  export interface Dirent {
    readonly name: string;
    isDirectory(): boolean;
    isFile(): boolean;
  }
  export function readdirSync(path: string, options: { withFileTypes: true }): Dirent[];
}

/* ─────────────── node:path ─────────────── */

declare module "node:path" {
  export function dirname(path: string): string;
  export function join(...parts: string[]): string;
  export function resolve(...parts: string[]): string;
}

/* ─────────────── node:url ─────────────── */

declare module "node:url" {
  export function fileURLToPath(url: string | URL): string;
}

/* ─────────────── process (global) ─────────────── */

declare const process: {
  readonly platform: string;
  readonly cwd(): string;
};
