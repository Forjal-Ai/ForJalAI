/**
 * Prepara el instalador de Windows (T16):
 *
 *     npm run installer
 *
 * Es `tauri build` con dos cosas más. El programa no lleva dentro las rutas del equipo donde se
 * compila, que incluyen el nombre del usuario: al acabar lo comprueba. Y el instalador lleva las
 * bibliotecas de Visual C++ que necesita llama.cpp. Dice dónde lo deja y su SHA-256. Lo que se
 * añada detrás llega a Tauri tal cual.
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const target = process.env.CARGO_TARGET_DIR ?? join(root, "src-tauri", "target");
const cargo = process.env.CARGO_HOME ?? join(homedir(), ".cargo");

// Cada origen, con el nombre que llevará dentro. Gana la última que coincide.
const sources = join(cargo, "registry", "src");
const names = [
  [homedir(), "home"],
  [cargo, "cargo"],
  [root, "forjal"],
  [target, "build"],
  ...(existsSync(sources) ? readdirSync(sources).map((index) => [join(sources, index), "crates"]) : []),
];
const flags = names.map(([from, to]) => `--remap-path-prefix=${from}=${to}`);

// Las de la herramienta de Microsoft con la que se compila, tal cual: es lo que permite su licencia.
// Quién las usa, desde qué versión y por qué van en su propia carpeta: `engines/vc_runtime.rs`.
const visualCpp = (() => {
  const programs = process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)";
  const vswhere = join(programs, "Microsoft Visual Studio", "Installer", "vswhere.exe");
  const component = "Microsoft.VisualStudio.Component.VC.Tools.x86.x64";
  const ask = ["-latest", "-products", "*", "-requires", component, "-property", "installationPath"];
  const tools = spawnSync(vswhere, ask, { encoding: "utf8" }).stdout?.trim();
  if (!tools) return null;
  const chosen = join(tools, "VC", "Auxiliary", "Build", "Microsoft.VCRedistVersion.default.txt");
  const version = readFileSync(chosen, "utf8").trim();
  const [major, minor] = version.split(".").map(Number);
  if (major !== 14 || minor < 40) return null;
  const all = join(tools, "VC", "Redist", "MSVC", version, "x64");
  const folder = join(all, readdirSync(all).find((name) => /^Microsoft\.VC\d+\.CRT$/.test(name)));
  const libraries = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];
  const resources = Object.fromEntries(libraries.map((name) => [join(folder, name), `visual-cpp/${name}`]));
  return { version, config: JSON.stringify({ bundle: { resources } }) };
})();
if (visualCpp === null) {
  console.error("No encuentro las bibliotecas de Visual C++ 14.40 o posteriores: actualiza «Visual Studio Build Tools».");
  process.exit(1);
}

const tauri = join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");
const build = [tauri, "build", "--bundles", "nsis", "--config", visualCpp.config, ...process.argv.slice(2)];
const built = spawnSync(process.execPath, build, {
  cwd: root,
  stdio: "inherit",
  // Separadas así, una ruta con espacios no se parte.
  env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") },
});
if (built.status !== 0) process.exit(built.status ?? 1);

const newest = (folder, ending) =>
  readdirSync(folder)
    .filter((name) => name.endsWith(ending))
    .map((name) => join(folder, name))
    .sort((one, other) => statSync(other).mtimeMs - statSync(one).mtimeMs)[0];
const program = join(target, "release", "ForJalAI.exe");
const inside = readFileSync(program);
const own = [homedir(), root].flatMap((path) => [Buffer.from(path, "latin1"), Buffer.from(path, "utf16le")]);
if (own.some((path) => inside.includes(path))) {
  console.error("El programa lleva dentro rutas de este equipo: no lo repartas.");
  process.exit(1);
}
const installer = newest(join(target, "release", "bundle", "nsis"), "-setup.exe");
const bytes = readFileSync(installer);
console.log(`\n${installer}`);
console.log(`Con las bibliotecas de Visual C++ ${visualCpp.version}`);
console.log(`${(bytes.length / 1e6).toFixed(1)} MB · SHA-256 ${createHash("sha256").update(bytes).digest("hex")}`);
