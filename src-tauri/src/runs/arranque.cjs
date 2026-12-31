// Lo escribe ForJalAI. Lo carga cada Node que se abre en la copia del proyecto, antes que nada:
// le quita los tropiezos que tiene encerrado (docs/ARCHITECTURE.md, decisión 147). Lo que se
// abre desde aquí nace en el mismo encierro y muere con él.
"use strict";

const fs = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const v8 = require("node:v8");
const threads = require("node:worker_threads");
const processes = require("node:child_process");
const { Duplex } = require("node:stream");

// 1. La ruta de verdad. Windows dice la de fuera (`C:\…`), y ahí no se llega: se devuelve la de
//    la unidad en la que está la copia.
const outside = fs.realpathSync.native(__dirname).replace(/\\?$/, "\\");
const here = __dirname.replace(/\\?$/, "\\");
const back = (found) =>
  typeof found === "string" && found.toLowerCase().startsWith(outside.toLowerCase())
    ? here + found.slice(outside.length)
    : found;
const root = path.parse(__filename).root;
let fromTheTop = true;
try {
  fs.lstatSync(root);
} catch {
  fromTheTop = false;
}
{
  const now = fs.realpathSync.native;
  const later = fs.realpath.native;
  const soon = fs.promises.realpath;
  fs.realpathSync.native = (file, options) => back(now(file, options));
  fs.realpath.native = (file, options, done = options) =>
    later(file, options === done ? undefined : options, (error, found) => done(error, back(found)));
  fs.promises.realpath = async (file, options) => back(await soon(file, options));
  // Sin unidad propia no se puede ir mirando la ruta desde la raíz: se pregunta de una vez.
  if (!fromTheTop) {
    const { native } = fs.realpathSync;
    fs.realpathSync = Object.assign((file, options) => native(file, options), { native });
    const slow = fs.realpath.native;
    fs.realpath = Object.assign((...all) => slow(...all), { native: slow });
  }
}

// 2. Cuántos núcleos hay. Vitest, Jest o Next abren un programa por núcleo: con los de verdad
//    no caben en la memoria que se les deja, y se caen.
const cores = Number(process.env.FORJAL_CORES) || 2;
const all = os.cpus();
os.cpus = () => all.slice(0, cores);
os.availableParallelism = () => cores;

// 3. Los hilos que ponen sus propias opciones pierden las de aquí.
const KEEP = fromTheTop ? [] : ["--preserve-symlinks", "--preserve-symlinks-main"];
const OURS = [...KEEP, "--require", __filename];
const Thread = threads.Worker;
threads.Worker = class Worker extends Thread {
  constructor(file, options) {
    const own = options?.execArgv;
    super(file, own ? { ...options, execArgv: [...OURS, ...own] } : options);
  }
};

// 4. Abrir otros programas. Node habla con ellos por tubos con nombre, y encerrado solo se
//    pueden crear en `LOCAL`. Con los suyos, Windows contesta «acceso denegado», Node cree que
//    ese nombre está cogido y prueba otro, para siempre.
const NODE_OPTIONS = [...KEEP, `--require "${__filename.replaceAll("\\", "\\\\")}"`].join(" ");
let next = 0;
const newName = () => `\\\\.\\pipe\\LOCAL\\forjal-${process.pid}-${threads.threadId}-${next++}`;

/** Un tubo con un programa abierto: `at` es 0 para escribirle y los demás para leerlo. */
class Tube extends Duplex {
  constructor(at) {
    super({ readable: at !== 0, writable: at === 0 || at > 2 });
    const name = newName();
    this.server = net.createServer({ allowHalfOpen: true }, (socket) => {
      this.server.close();
      this.socket = socket;
      if (this.loose) socket.unref();
      socket.on("error", () => socket.destroy());
      if (at === 0) {
        socket.resume();
      } else {
        socket.on("data", (data) => {
          if (!this.push(data)) socket.pause();
        });
        socket.on("end", () => this.push(null));
      }
      socket.on("close", () => {
        if (at !== 0) this.push(null);
        this.destroy();
      });
      this.waiting?.();
      this.waiting = undefined;
    });
    this.server.on("error", (error) => this.destroy(error));
    this.server.listen(name);
    // El otro extremo, que es el que se le da al programa.
    this.fd = fs.openSync(name, "r+");
  }

  /** En cuanto haya alguien al otro lado. */
  when(then) {
    if (this.socket) then();
    else this.waiting = then;
  }

  _read() {
    this.socket?.resume();
  }

  _write(chunk, _, done) {
    this.when(() => this.socket.write(chunk, () => done()));
  }

  _final(done) {
    this.when(() =>
      this.socket.end(() => {
        this.socket.destroy();
        done();
      }),
    );
  }

  _destroy(error, done) {
    this.server.close();
    this.socket?.destroy();
    done(error);
  }

  ref() {
    this.loose = false;
    this.socket?.ref();
    this.server.ref();
    return this;
  }

  unref() {
    this.loose = true;
    this.socket?.unref();
    this.server.unref();
    return this;
  }
}

/** El canal con el que se hablan dos Node (`fork`): mensajes enteros, con su tamaño delante. */
class Line {
  constructor(owner, mode) {
    this.owner = owner;
    this.mode = mode;
    this.rest = Buffer.alloc(0);
    owner.connected = true;
  }

  attach(socket) {
    this.socket = socket;
    socket.on("data", (data) => this.read(data));
    socket.on("error", () => socket.destroy());
    socket.on("close", () => this.closed());
  }

  read(data) {
    this.rest = this.rest.length > 0 ? Buffer.concat([this.rest, data]) : data;
    while (this.rest.length >= 4) {
      const end = 4 + this.rest.readUInt32LE(0);
      if (this.rest.length < end) break;
      const body = this.rest.subarray(4, end);
      this.rest = this.rest.subarray(end);
      const message = this.mode === "advanced" ? v8.deserialize(body) : JSON.parse(String(body));
      process.nextTick(() => this.owner.emit("message", message, undefined));
    }
  }

  write(message, done) {
    const body =
      this.mode === "advanced" ? v8.serialize(message) : Buffer.from(JSON.stringify(message));
    const size = Buffer.alloc(4);
    size.writeUInt32LE(body.length);
    return this.push(Buffer.concat([size, body]), done);
  }

  closed() {
    if (!this.owner.connected) return;
    this.owner.connected = false;
    this.owner.channel = null;
    process.nextTick(() => this.owner.emit("disconnect"));
  }

  /** Lo que ve el programa: `send`, `disconnect` y `channel`. */
  dress() {
    const { owner } = this;
    owner.send = (message, ...more) => {
      const done = more.findLast((one) => typeof one === "function");
      if (owner.connected) return this.write(message, done && ((error) => done(error ?? null)));
      const error = Object.assign(new Error("Channel closed"), { code: "ERR_IPC_CHANNEL_CLOSED" });
      process.nextTick(done ?? (() => owner.emit("error", error)), error);
      return false;
    };
    owner.disconnect = () => {
      if (owner.connected) this.end();
    };
    const [ref, unref] = [() => this.ref(), () => this.unref()];
    owner.channel = { ref, unref, refCounted: ref, unrefCounted: unref, hasRef: () => true };
  }
}

/** El canal del que abre. */
class Channel extends Line {
  constructor(owner, mode) {
    super(owner, mode);
    this.name = newName();
    this.waiting = [];
    this.server = net.createServer((socket) => {
      this.server.close();
      this.attach(socket);
      if (this.loose) socket.unref();
      for (const [data, done] of this.waiting) socket.write(data, done);
      this.waiting = [];
      if (this.ending) socket.end();
    });
    this.server.on("error", () => this.closed());
    this.server.listen(this.name);
    this.dress();
    owner.once("exit", () => {
      this.server.close();
      setImmediate(() => {
        if (!this.socket) this.closed();
      });
    });
  }

  push(data, done) {
    if (this.socket) return this.socket.write(data, done);
    this.waiting.push([data, done]);
    return true;
  }

  end() {
    if (this.socket) this.socket.end();
    else this.ending = true;
  }

  ref() {
    this.loose = false;
    (this.socket ?? this.server).ref();
  }

  unref() {
    this.loose = true;
    (this.socket ?? this.server).unref();
  }
}

/** Y el del abierto. Como en Node, solo le mantiene vivo mientras espera mensajes. */
if (process.env.FORJAL_CHANNEL && threads.isMainThread) {
  const line = new Line(process, process.env.FORJAL_CHANNEL_MODE);
  const socket = net.connect(process.env.FORJAL_CHANNEL);
  delete process.env.FORJAL_CHANNEL;
  delete process.env.FORJAL_CHANNEL_MODE;
  line.push = (data, done) => socket.write(data, done);
  line.end = () => socket.end();
  line.ref = () => socket.ref();
  line.unref = () => socket.unref();
  line.attach(socket);
  line.dress();
  socket.unref();
  const awaits = (event) => event === "message" || event === "disconnect";
  process.on("newListener", (event) => {
    if (awaits(event)) socket.ref();
  });
  process.on("removeListener", () => {
    const left = process.listenerCount("message") + process.listenerCount("disconnect");
    if (left === 0) socket.unref();
  });
}

/** `stdio`, siempre con un sitio por tubo. */
const places = (asked) => {
  const list = Array.isArray(asked) ? [...asked] : [asked, asked, asked];
  while (list.length < 3) list.push(undefined);
  return list.map((what, at) => what ?? (at < 3 ? "pipe" : "ignore"));
};
const isPipe = (what) => what === "pipe" || what === "overlapped";

const { ChildProcess } = processes;
const born = ChildProcess.prototype.spawn;
ChildProcess.prototype.spawn = function spawn(options) {
  const asked = places(options.stdio);
  options.envPairs ??= [];
  if (!options.envPairs.some((pair) => /^NODE_OPTIONS=/i.test(pair))) {
    options.envPairs.push(`NODE_OPTIONS=${NODE_OPTIONS}`);
  }
  const talks = asked.indexOf("ipc");
  if (talks >= 0) {
    const channel = new Channel(this, options.serialization ?? "json");
    asked[talks] = "ignore";
    options.envPairs.push(
      `FORJAL_CHANNEL=${channel.name}`,
      `FORJAL_CHANNEL_MODE=${channel.mode}`,
    );
  }
  const tubes = asked.map((what, at) => (isPipe(what) ? new Tube(at) : null));
  const stdio = asked.map((what, at) => tubes[at]?.fd ?? what);
  let result;
  try {
    result = born.call(this, { ...options, stdio });
  } finally {
    for (const tube of tubes) if (tube) fs.closeSync(tube.fd);
  }
  tubes.forEach((tube, at) => {
    if (!tube) return;
    this.stdio[at] = tube;
    // «close» llega cuando se han cerrado todos.
    this._closesNeeded += 1;
    tube.once("close", () => {
      this._closesGot += 1;
      if (this._closesGot === this._closesNeeded) {
        this.emit("close", this.exitCode, this.signalCode);
      }
    });
    if (!this.pid) tube.destroy();
  });
  [this.stdin, this.stdout, this.stderr] = [0, 1, 2].map((at) => this.stdio[at] ?? null);
  return result;
};

// 5. Los que esperan a que acabe: en vez de tubos, archivos.
const wait = processes.spawnSync;
function spawnSync(file, args, options) {
  if (!Array.isArray(args)) [args, options] = [[], args];
  const { encoding, input, ...rest } = options ?? {};
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "h-"));
  const open = [];
  const give = (at) => {
    const name = path.join(folder, String(at));
    if (at === 0) fs.writeFileSync(name, input ?? "");
    const fd = fs.openSync(name, at === 0 ? "r" : "w+");
    open.push({ at, fd, name });
    return fd;
  };
  const stdio = places(rest.stdio).map((what, at) =>
    isPipe(what) || (at === 0 && input != null) ? give(at) : what,
  );
  rest.env = { NODE_OPTIONS, ...(rest.env ?? process.env) };
  let result;
  try {
    result = wait(file, args, { ...rest, stdio });
  } finally {
    for (const { fd } of open) fs.closeSync(fd);
  }
  result.output ??= stdio.map(() => null);
  for (const { at, name } of open) {
    if (at === 0) continue;
    const bytes = fs.readFileSync(name);
    result.output[at] = encoding && encoding !== "buffer" ? bytes.toString(encoding) : bytes;
  }
  [, result.stdout, result.stderr] = result.output;
  fs.rmSync(folder, { recursive: true, force: true });
  return result;
}
const orThrow = (result, what, quiet) => {
  if (!quiet && result.stderr?.length > 0) process.stderr.write(result.stderr);
  if (result.error) throw Object.assign(result.error, result);
  if (result.status !== 0) {
    const said = `Command failed: ${what}\n${result.stderr ?? ""}`;
    throw Object.assign(new Error(said), result);
  }
  return result.stdout;
};
processes.spawnSync = spawnSync;
processes.execFileSync = (file, args, options) => {
  if (!Array.isArray(args)) [args, options] = [[], args];
  return orThrow(spawnSync(file, args, options), [file, ...args].join(" "), options?.stdio);
};
processes.execSync = (command, options) => {
  const shell = options?.shell ?? true;
  return orThrow(spawnSync(command, [], { ...options, shell }), command, options?.stdio);
};

require("node:module").syncBuiltinESMExports();
