/** Engines · installed versions (T3b, phase 4a-2). English. */
import type { installations as es } from "./installations.es";

export const installations: typeof es = {
  phase: {
    preparing: "Preparing…",
    creatingEnvironment: "Creating the Python environment…",
    installingPackages: (count) => `Installing the engine's Python libraries…${count}`,
    packagesCount: (collected, total) => ` ${collected} of ${total}`,
    verifyingEnvironment: "Checking…",
    updatingEngine: "Updating the engine…",
  },
  versionUnknown: "not known",
  dependencyStatus: {
    satisfied: "present and verified",
    provisionable: "the app prepares it when installing",
    missing: "missing",
    unknown: "could not be checked",
  },
  uninstalled: (name, version) => `${name} ${version} was uninstalled.`,
  prepareStrataTitle:
    "Prepares this installation's engine: runs the package's own documented command under the app's control (keeps the engine up to date). Only installations made by the app.",
  prepareBasaltTitle:
    "Prepares this installation's Python environment: creates its environment and libraries (runs the computer's Python and pip under the app's control). Only installations made by the app.",
  uninstalling: "Uninstalling…",
  confirmUninstall: "Confirm uninstall",
  uninstall: "Uninstall",
  uninstallFailed: (message) => `Could not uninstall: ${message}`,
  checking: "Checking…",
  checkDependencies: "Check dependencies",
  recheck: "Check again",
  dependenciesFailed: (error) => `The dependencies could not be checked: ${error}`,
  searchNotes: (count) =>
    count === 1
      ? "1 note from the search for components on your computer."
      : `${count} notes from the search for components on your computer.`,
  hideDetails: "Hide details",
  showDetails: "Show details",
  partialWarnings: (count) =>
    `${count === 1 ? "1 warning" : `${count} warnings`} while reading the app's installations.`,
  dependenciesTitle: "Installation dependencies",
  dependenciesNote: "Read-only check of the folders: files and paths are read, no program is run.",
  versionNotKnown: "version not known",
  notEvaluated: "installation not evaluated",
  notEvaluatedReason:
    "Not evaluated: the executable's name does not match any built-in engine (the reason is in the warnings).",
  readyToUse: "Ready to use",
  missing: (count) => (count === 1 ? "1 component is missing" : `${count} components are missing`),
  toPrepare: (count) => (count === 1 ? "1 component needs preparing" : `${count} components need preparing`),
  where: (paths) => `Where: ${paths}`,
  evidence: (source) => `Evidence: ${source}`,
  installedTitle: "Installed",
  none: (name) => `No version of ${name} installed by the app.`,
  broken: "Its program is missing: uninstall it and install it again",
};
