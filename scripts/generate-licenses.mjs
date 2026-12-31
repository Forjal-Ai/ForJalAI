/**
 * «Licencias de terceros» (T3b, fase 5): genera
 * `src/features/settings/thirdParty.generated.json` desde `package-lock.json`
 * y `src-tauri/Cargo.lock`. Sin red y sin dependencias:
 *
 *     npm run licenses
 *
 * Qué entra: lo que se distribuye con la app en Windows.
 *  - npm: los paquetes de producción del lock (no los de desarrollo).
 *  - Rust: las crates alcanzables desde la app por dependencias normales para
 *    `x86_64-pc-windows-msvc` (no las de compilación, las de pruebas ni las de
 *    otras plataformas, que también están en Cargo.lock).
 *  - Microsoft: las bibliotecas de Visual C++ que lleva el instalador.
 *
 * Los locks no llevan los textos (Cargo.lock ni siquiera la licencia): se leen
 * de los paquetes ya descargados (`node_modules` y la caché de cargo), siempre
 * en la versión exacta del lock. Lo que falte es un error, nunca un hueco
 * callado. `src/features/settings/__tests__/thirdParty.test.ts` comprueba que
 * el archivo generado sigue al día con los dos locks.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUTPUT = join(ROOT, "src", "features", "settings", "thirdParty.generated.json");
const TARGET = "x86_64-pc-windows-msvc";
const LICENSE_FILE = /^(licen[sc]e|copying|copyright|notice|unlicense)/i;

const texts = [];
const textIndex = new Map();

/** Guarda un texto una sola vez (los que solo difieren en espacios, también). */
function internText(raw) {
  const text = raw.replace(/^﻿/, "").replace(/\r\n?/g, "\n").trim();
  const key = text.replace(/\s+/g, " ");
  if (!textIndex.has(key)) {
    textIndex.set(key, texts.length);
    texts.push(text);
  }
  return textIndex.get(key);
}

/** UTF-8; los pocos archivos antiguos que no lo son, Latin-1. */
function readText(path) {
  const bytes = readFileSync(path);
  const utf8 = bytes.toString("utf8");
  return utf8.includes("�") ? bytes.toString("latin1") : utf8;
}

function licenseTexts(directory) {
  const files = [];
  for (const name of readdirSync(directory).sort()) {
    if (!LICENSE_FILE.test(name)) continue;
    const path = join(directory, name);
    if (statSync(path).isFile()) files.push(path);
    else for (const inner of readdirSync(path).sort()) files.push(join(path, inner));
  }
  const found = files.filter((path) => statSync(path).isFile()).map((path) => internText(readText(path)));
  return [...new Set(found)];
}

/** Dirección web del repositorio, o `null` si el paquete no da una. */
function webAddress(value) {
  const raw = typeof value === "string" ? value : value?.url;
  if (typeof raw !== "string" || raw.trim() === "") return null;
  const url = raw
    .trim()
    .replace(/^git\+/, "")
    .replace(/^(git|ssh):\/\/(git@)?/, "https://")
    .replace(/^git@([^:]+):/, "https://$1/")
    .replace(/^github:/, "https://github.com/")
    .replace(/^([\w.-]+\/[\w.-]+)$/, "https://github.com/$1")
    .replace(/\.git$/, "");
  return /^https?:\/\//.test(url) ? url : null;
}

function authorNames(value) {
  const list = (Array.isArray(value) ? value : [value])
    .map((author) => (typeof author === "string" ? author : author?.name))
    .filter((author) => typeof author === "string" && author.trim() !== "")
    // Sin direcciones de correo: basta el nombre para la atribución.
    .map((author) => author.replace(/\s*[<(].*$/, "").trim())
    .filter((author) => author !== "");
  return list.length === 0 ? null : list.join(", ");
}

/** Huella de un lock: sus «nombre versión» ordenados (no su formato). */
function fingerprint(packages) {
  return createHash("sha256").update([...new Set(packages)].sort().join("\n")).digest("hex");
}

function component(source, name, version, license, repository, authors, directory) {
  if (typeof license !== "string" || license.trim() === "") {
    throw new Error(`${source} ${name} ${version}: no declara licencia; hay que revisarla a mano.`);
  }
  const found = licenseTexts(directory);
  return {
    source,
    name,
    version,
    license,
    repository: webAddress(repository),
    // Los autores solo hacen falta donde no hay un texto que ya los nombre.
    ...(found.length === 0 ? { authors: authorNames(authors) } : {}),
    texts: found,
  };
}

function npmComponents() {
  const lock = JSON.parse(readFileSync(join(ROOT, "package-lock.json"), "utf8"));
  const entries = Object.entries(lock.packages).filter(([path]) => path !== "");
  const nameOf = (path, entry) => entry.name ?? path.slice(path.lastIndexOf("node_modules/") + 13);
  const components = new Map();
  for (const [path, entry] of entries) {
    if (entry.dev === true || entry.devOptional === true) continue;
    const directory = join(ROOT, path);
    if (!existsSync(directory)) throw new Error(`Falta ${path}: ejecuta «npm ci» antes.`);
    const manifest = JSON.parse(readFileSync(join(directory, "package.json"), "utf8"));
    if (manifest.version !== entry.version) {
      throw new Error(`${path}: instalado ${manifest.version}, en el lock ${entry.version}; ejecuta «npm ci».`);
    }
    const name = nameOf(path, entry);
    components.set(
      `${name} ${entry.version}`,
      component("npm", name, entry.version, entry.license, manifest.repository, manifest.author, directory),
    );
  }
  return {
    components: [...components.values()],
    lock: fingerprint(entries.map(([path, entry]) => `${nameOf(path, entry)} ${entry.version}`)),
  };
}

function cargoComponents() {
  const manifestPath = join(ROOT, "src-tauri", "Cargo.toml");
  const metadata = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", TARGET, "--manifest-path", manifestPath],
      { encoding: "utf8", maxBuffer: 256 * 1024 * 1024, stdio: ["ignore", "pipe", "inherit"] },
    ),
  );
  const packages = new Map(metadata.packages.map((item) => [item.id, item]));
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const reached = new Set();
  const pending = [metadata.resolve.root];
  while (pending.length > 0) {
    const id = pending.pop();
    if (reached.has(id)) continue;
    reached.add(id);
    for (const dependency of nodes.get(id).deps) {
      // `kind: null` = dependencia normal (ni de compilación ni de pruebas).
      if (dependency.dep_kinds.some((item) => item.kind === null)) pending.push(dependency.pkg);
    }
  }
  reached.delete(metadata.resolve.root);

  const own = packages.get(metadata.resolve.root).name;
  const lock = readFileSync(join(ROOT, "src-tauri", "Cargo.lock"), "utf8");
  const locked = [...lock.matchAll(/\[\[package\]\]\r?\nname = "([^"]+)"\r?\nversion = "([^"]+)"/g)]
    .filter((match) => match[1] !== own)
    .map((match) => `${match[1]} ${match[2]}`);
  return {
    components: [...reached].map((id) => {
      const item = packages.get(id);
      return component(
        "cargo",
        item.name,
        item.version,
        item.license,
        item.repository ?? item.homepage,
        item.authors,
        dirname(item.manifest_path),
      );
    }),
    lock: fingerprint(locked),
  };
}

/** Lo que se reparte con permiso de Microsoft; las condiciones, resumidas de las suyas. */
const visualCpp = () => ({
  source: "microsoft",
  name: "Microsoft Visual C++ Runtime",
  version: "14",
  license: "Microsoft Visual Studio 2022",
  repository: "https://learn.microsoft.com/visualstudio/releases/2022/redistribution",
  texts: [
    internText(`msvcp140.dll, vcruntime140.dll and vcruntime140_1.dll
Copyright (c) Microsoft Corporation. All rights reserved.

These files are "Distributable Code" under the Microsoft Software License Terms for Microsoft Visual Studio 2022. ForJalAI's installer includes them unmodified, and they are not covered by ForJalAI's MIT license.

They are licensed, not sold. You may use them only as part of this program. You may not:
- work around any technical limitations in them;
- reverse engineer, decompile or disassemble them, except and only to the extent that applicable law permits it despite this limitation;
- remove, minimize, block or modify any notices of Microsoft or its suppliers;
- use them in any way that is against the law; or
- share, publish, rent, lease or provide them as a stand-alone offering.

They are provided "as is": Microsoft gives no warranty and no support for them as part of this program.`),
  ],
});

const byName = (a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1);
const npm = npmComponents();
npm.components.sort(byName);
const cargo = cargoComponents();
cargo.components.sort(byName);

const components = [...npm.components, ...cargo.components, visualCpp()];
const result = { target: TARGET, locks: { npm: npm.lock, cargo: cargo.lock }, components, texts };
writeFileSync(OUTPUT, `${JSON.stringify(result, null, 1)}\n`, "utf8");

const without = components.filter((item) => item.texts.length === 0);
console.log(`${npm.components.length} paquetes npm y ${cargo.components.length} crates; ${texts.length} textos distintos.`);
console.log(`Sin texto de licencia en el paquete publicado (${without.length}):`);
for (const item of without) console.log(`  ${item.source} ${item.name} ${item.version} · ${item.license} · ${item.authors}`);
