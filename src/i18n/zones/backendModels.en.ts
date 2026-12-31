/**
 * English for `backendModels.es.ts` (T5, Model Studio): same codes and data;
 * the type comes from the Spanish file.
 */
import type { backendModels as es } from "./backendModels.es";

export const backendModels: typeof es = {
  // ── engines/model_folders.rs ──
  "modelFolders.error.outOfScope": (p) => `“${p.path}” cannot be used: ${p.reason}.`,
  "modelFolders.error.driveRoot": (p) =>
    `“${p.path}” is a whole drive: choose a specific folder so the whole disk is not searched.`,
  "modelFolders.error.notAFolder": (p) => `“${p.path}” does not exist or is not a folder.`,
  "modelFolders.error.tooManyFolders": (p, f) =>
    `There are already ${f.raw(p.max)} folders, the maximum. Remove one before adding another.`,
  "modelFolders.error.tooManyHidden": (p, f) =>
    `There are already ${f.raw(p.max)} models removed from the list, the maximum. Bring one back first.`,
  "modelFolders.error.notInUserFolder": (p) =>
    `“${p.path}” is not in any of your folders: only what is in them can be removed from the list.`,
  "modelFolders.error.storeCorrupted": (p) =>
    `The folder file “${p.file}” is damaged or from another version: it has not been touched. Meanwhile the search runs without your folders.`,
  "modelFolders.error.storeUnavailable": "The folder list could not be read or saved right now.",

  // ── engines/model_inventory.rs ──
  "modelStudio.unidentified.notInTable": "It is not one of the models the app knows.",
  "modelStudio.unidentified.header": (p) =>
    `It is named like “${p.label}”, but the file does not start like a valid Basalt model.`,
  "modelStudio.unidentified.sizeUnknown": (p) =>
    `It is named like “${p.label}”, but its size could not be read to check it.`,
  "modelStudio.unidentified.sizeNotPublished": (p) =>
    `It is named like “${p.label}”, but its size does not match any published version.`,
  "modelStudio.unidentified.strataNoMatch": (p) =>
    `The Strata configuration “${p.tag}” does not match any model the app knows.`,
  "modelStudio.unidentified.strataAmbiguous": (p) =>
    `The Strata configuration “${p.tag}” could be more than one model: the app does not guess which.`,
  "modelStudio.version.current": (p) => `Current published version (${p.commit}).`,
  "modelStudio.version.earlier": (p) =>
    `Earlier version (${p.commit}, ${p.date}); the one published now is ${p.pinnedCommit}.`,
  "modelStudio.version.unknownStrata": "Strata does not say which version it downloaded: it cannot be compared.",
  "modelStudio.version.unknownUnidentified": "Without identifying it, the version cannot be known.",
  "modelStudio.fit.fits": "It fits this computer.",
  "modelStudio.fit.notEligible": "It cannot be used on this computer.",
  "modelStudio.error.inUse": (p) =>
    `The running engine is using it (profile “${p.profile}”). Stop it first.`,
  "modelStudio.error.inUseUnattributed":
    "An engine is running and it is not known which model it uses. Stop it first.",
  "modelStudio.error.notAppDownload": (p) =>
    `“${p.path}” is not a model downloaded by the app: it is not touched.`,
  "modelStudio.error.notFound": (p) => `“${p.path}” is no longer on this computer.`,
  "modelStudio.error.storage": (p) =>
    `It could not be completed on the disk (${p.error}). Nothing else was deleted.`,
  "modelStudio.error.unknownPack": (p) => `“${p.pack}” is not a model in the table.`,
  "modelStudio.error.operationInProgress": (p) => `Wait until ${p.operation} finishes.`,
  "modelStudio.error.profilesUnreadable": (p) =>
    `The profiles could not be read (${p.error}); to be safe nothing is deleted.`,
  "modelStudio.error.taskFailed": (p) => `The task was interrupted (${p.error}).`,

  // ── engines/model_catalog.rs ──
  "modelStudio.variant.undocumented":
    "Its author does not explain how it differs from the other versions of this model.",
  "modelStudio.variant.lighterFasterSpill":
    "Lighter, and faster when the model does not fully fit in memory.",
  "modelStudio.variant.closerSlowerSpill":
    "Closer to the original, but slower when the model does not fully fit in memory.",
  "modelStudio.variant.lighterFaster": "Lighter and faster.",
  "modelStudio.variant.closerSlower": "Closer to the original, but slower.",
  "modelStudio.variant.istaFastest":
    "Of the four ISTA versions, the fastest and the lowest quality.",
  "modelStudio.variant.istaFast":
    "Of the four ISTA versions, the second fastest and third in quality.",
  "modelStudio.variant.istaGood":
    "Of the four ISTA versions, second in quality and third in speed.",
  "modelStudio.variant.istaBest":
    "Of the four ISTA versions, the highest quality (it matches the full model) and the slowest.",
  "modelStudio.variant.unsloth": (p, f) =>
    `Unsloth version: with less than about ${f.num(p.gb)} GB of memory (RAM) it is much slower.`,
  "modelStudio.variant.unslothReference": (p, f) =>
    `Unsloth version with the reference quality: it needs about ${f.num(p.gb)} GB of memory (RAM).`,
  "modelStudio.variant.smallest":
    "The smallest, for computers with little memory, in exchange for lower quality.",
  "modelStudio.variant.lessCardMemory":
    "It uses less graphics card memory, in exchange for being a little slower.",
  "modelStudio.variant.nvidiaBest":
    "NVIDIA cards only: the highest quality of the three made for them.",
  "modelStudio.variant.nvidiaOwn": "NVIDIA cards only: the one NVIDIA itself publishes.",
  "modelStudio.variant.nvidiaShort":
    "NVIDIA cards only: slightly faster with short messages. After the download, your computer takes 20 to 40 minutes to prepare it.",
  "modelStudio.variant.planned": (p, f) =>
    `Meant for computers with about ${f.num(p.gb)} GB of memory (RAM).`,
  "modelStudio.variant.plannedClosest": (p, f) =>
    `The closest to the full model: meant for about ${f.num(p.gb)} GB of memory (RAM).`,
  "modelStudio.variant.lossless": "The highest quality: it loses nothing from the original.",
  "modelStudio.variant.flagship": "High quality: Strata's main version.",
  "modelStudio.variant.compactFast": "Compact and fast: the lightest version.",
  "modelStudio.variant.keepsResults":
    "Compressed with little loss: it keeps 99.2% of the original's results, according to its author.",
  "modelStudio.variant.basicSupport": "Good quality, but Strata only gives it basic support.",
  "modelStudio.delete.profileNotRemoved": (p) =>
    `The profile “${p.profile}” could not be removed: ${p.error}`,
};
