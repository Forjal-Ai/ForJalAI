// Lo escribe ForJalAI. Lo carga Node antes que la aplicación, que no se toca: le quita dos
// tropiezos que encerrada no sabe explicar (docs/ARCHITECTURE.md, decisión 135).
"use strict";

// 1. `realpathSync` mira la ruta desde «C:\», y ahí no llega. Los servidores oficiales lo
//    usan al arrancar y, si falla, acaban sin decir nada. La versión de Windows no lo
//    necesita.
const fs = require("node:fs");
const now = fs.realpathSync.native;
const later = fs.realpath.native;
fs.realpathSync = Object.assign((path, options) => now(path, options), { native: now });
fs.realpath = Object.assign((path, options, done) => later(path, options, done), { native: later });

// 2. Abrir otro programa: Node busca para siempre un nombre libre con el que hablarle, y
//    gasta un núcleo entero. Con esto recibe un error y sigue.
const processes = require("node:child_process");
const refuse = () => {
  const error = new Error("Esta aplicación va encerrada y no puede abrir otros programas.");
  throw Object.assign(error, { code: "EPERM", syscall: "spawn" });
};
for (const name of ["spawn", "spawnSync", "exec", "execSync", "execFile", "execFileSync", "fork"]) {
  processes[name] = refuse;
}
require("node:module").syncBuiltinESMExports();
