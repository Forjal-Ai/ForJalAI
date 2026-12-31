/**
 * Textos de Rust de Model Studio (T5): carpetas recordadas
 * (`engines/model_folders.rs`) e inventario de modelos
 * (`engines/model_inventory.rs`). Mismo contrato que `backend.es.ts` (se
 * fusionan en la zona `backend`): códigos estables publicados en el golden
 * `ui_text_codes`; un dato que es otro texto llega ya redactado.
 */
import type { BackendFormat } from "./backend.es";

export const backendModels = {
  // ── engines/model_folders.rs ──
  "modelFolders.error.outOfScope": (p: { path: string; reason: string }) =>
    `No se puede usar «${p.path}»: ${p.reason}.`,
  "modelFolders.error.driveRoot": (p: { path: string }) =>
    `«${p.path}» es una unidad entera: elige una carpeta concreta para no buscar en todo el disco.`,
  "modelFolders.error.notAFolder": (p: { path: string }) =>
    `«${p.path}» no existe o no es una carpeta.`,
  "modelFolders.error.tooManyFolders": (p: { max: number }, f: BackendFormat) =>
    `Ya hay ${f.raw(p.max)} carpetas, el máximo. Quita alguna antes de añadir otra.`,
  "modelFolders.error.tooManyHidden": (p: { max: number }, f: BackendFormat) =>
    `Ya hay ${f.raw(p.max)} modelos quitados de la lista, el máximo. Devuelve alguno antes.`,
  "modelFolders.error.notInUserFolder": (p: { path: string }) =>
    `«${p.path}» no está en ninguna de tus carpetas: solo se puede quitar de la lista lo que está en ellas.`,
  "modelFolders.error.storeCorrupted": (p: { file: string }) =>
    `El archivo de carpetas «${p.file}» está dañado o es de otra versión: no se ha tocado. Mientras tanto se busca sin tus carpetas.`,
  "modelFolders.error.storeUnavailable":
    "No se pudo leer ni guardar la lista de carpetas en este momento.",

  // ── engines/model_inventory.rs ──
  "modelStudio.unidentified.notInTable":
    "No es ninguno de los modelos que la app conoce.",
  "modelStudio.unidentified.header": (p: { label: string }) =>
    `Se llama como «${p.label}», pero el archivo no empieza como un modelo de Basalt válido.`,
  "modelStudio.unidentified.sizeUnknown": (p: { label: string }) =>
    `Se llama como «${p.label}», pero no se pudo leer su tamaño para comprobarlo.`,
  "modelStudio.unidentified.sizeNotPublished": (p: { label: string }) =>
    `Se llama como «${p.label}», pero su tamaño no coincide con ninguna versión publicada.`,
  "modelStudio.unidentified.strataNoMatch": (p: { tag: string }) =>
    `La configuración «${p.tag}» de Strata no coincide con ningún modelo que la app conozca.`,
  "modelStudio.unidentified.strataAmbiguous": (p: { tag: string }) =>
    `La configuración «${p.tag}» de Strata podría ser más de un modelo: no se adivina cuál.`,
  "modelStudio.version.current": (p: { commit: string }) =>
    `Versión publicada actual (${p.commit}).`,
  "modelStudio.version.earlier": (p: { commit: string; date: string; pinnedCommit: string }) =>
    `Versión anterior (${p.commit}, ${p.date}); la publicada ahora es ${p.pinnedCommit}.`,
  "modelStudio.version.unknownStrata":
    "Strata no dice qué versión descargó: no se puede comparar.",
  "modelStudio.version.unknownUnidentified":
    "Sin identificar, no se puede saber la versión.",
  "modelStudio.fit.fits": "Cabe en este equipo.",
  "modelStudio.fit.notEligible": "No se puede usar en este equipo.",
  "modelStudio.error.inUse": (p: { profile: string }) =>
    `Lo está usando el motor en marcha (perfil «${p.profile}»). Detenlo primero.`,
  "modelStudio.error.inUseUnattributed":
    "Hay un motor en marcha y no se sabe qué modelo usa. Detenlo primero.",
  "modelStudio.error.notAppDownload": (p: { path: string }) =>
    `«${p.path}» no es un modelo descargado por la app: no se toca.`,
  "modelStudio.error.notFound": (p: { path: string }) =>
    `«${p.path}» ya no está en el equipo.`,
  "modelStudio.error.storage": (p: { error: string }) =>
    `No se pudo completar en el disco (${p.error}). No se ha borrado nada más.`,
  "modelStudio.error.unknownPack": (p: { pack: string }) =>
    `«${p.pack}» no es ningún modelo de la tabla.`,
  "modelStudio.error.operationInProgress": (p: { operation: string }) =>
    `Espera a que termine ${p.operation}.`,
  "modelStudio.error.profilesUnreadable": (p: { error: string }) =>
    `No se pudieron leer los perfiles (${p.error}); por seguridad no se borra nada.`,
  "modelStudio.error.taskFailed": (p: { error: string }) =>
    `La tarea se interrumpió (${p.error}).`,

  // ── engines/model_catalog.rs (qué distingue a cada variante) ──
  "modelStudio.variant.undocumented":
    "Su autor no explica en qué se diferencia de las otras versiones de este modelo.",
  "modelStudio.variant.lighterFasterSpill":
    "Más ligera, y más rápida cuando el modelo no cabe entero en la memoria.",
  "modelStudio.variant.closerSlowerSpill":
    "Más parecida al original, pero más lenta cuando el modelo no cabe entero en la memoria.",
  "modelStudio.variant.lighterFaster": "Más ligera y más rápida.",
  "modelStudio.variant.closerSlower": "Más parecida al original, pero más lenta.",
  "modelStudio.variant.istaFastest":
    "De las cuatro versiones de ISTA, la más rápida y la de menos calidad.",
  "modelStudio.variant.istaFast":
    "De las cuatro versiones de ISTA, la segunda más rápida y la tercera en calidad.",
  "modelStudio.variant.istaGood":
    "De las cuatro versiones de ISTA, la segunda en calidad y la tercera en rapidez.",
  "modelStudio.variant.istaBest":
    "De las cuatro versiones de ISTA, la de más calidad (iguala al modelo completo) y la más lenta.",
  "modelStudio.variant.unsloth": (p: { gb: number }, f: BackendFormat) =>
    `Versión de Unsloth: con menos de unos ${f.num(p.gb)} GB de memoria (RAM) va mucho más lenta.`,
  "modelStudio.variant.unslothReference": (p: { gb: number }, f: BackendFormat) =>
    `Versión de Unsloth con la calidad de referencia: necesita unos ${f.num(p.gb)} GB de memoria (RAM).`,
  "modelStudio.variant.smallest":
    "La más pequeña, para equipos con poca memoria, a cambio de menos calidad.",
  "modelStudio.variant.lessCardMemory":
    "Usa menos memoria de la tarjeta gráfica, a cambio de ser algo más lenta.",
  "modelStudio.variant.nvidiaBest":
    "Solo para tarjetas NVIDIA: la de más calidad de las tres que hay para ellas.",
  "modelStudio.variant.nvidiaOwn":
    "Solo para tarjetas NVIDIA: la que publica la propia NVIDIA.",
  "modelStudio.variant.nvidiaShort":
    "Solo para tarjetas NVIDIA: algo más rápida con mensajes cortos. Tras descargarla, tu equipo tarda de 20 a 40 minutos en prepararla.",
  "modelStudio.variant.planned": (p: { gb: number }, f: BackendFormat) =>
    `Pensada para equipos con unos ${f.num(p.gb)} GB de memoria (RAM).`,
  "modelStudio.variant.plannedClosest": (p: { gb: number }, f: BackendFormat) =>
    `La más parecida al modelo completo: pensada para unos ${f.num(p.gb)} GB de memoria (RAM).`,
  "modelStudio.variant.lossless": "La de más calidad: no pierde nada respecto al original.",
  "modelStudio.variant.flagship": "Calidad alta: la versión principal de Strata.",
  "modelStudio.variant.compactFast": "Versión compacta y rápida: la más ligera.",
  "modelStudio.variant.keepsResults":
    "Comprimida con poca pérdida: conserva el 99,2 % de los resultados del original, según su autor.",
  "modelStudio.variant.basicSupport":
    "Buena calidad, pero Strata solo le da un soporte básico.",
  "modelStudio.delete.profileNotRemoved": (p: { profile: string; error: string }) =>
    `El perfil «${p.profile}» no se pudo quitar: ${p.error}`,
};
