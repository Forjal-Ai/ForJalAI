/** Engine Studio · "Version catalog" and compatibility (T3b, phase 4a-2). English. */
import type { catalog as es } from "./catalog.es";

export const catalog: typeof es = {
  downloading: "Downloading…",
  downloadingMb: (received, total) => `Downloading… ${received} of ${total} MB`,
  extracting: "Extracting…",
  verifying: "Verifying…",
  bytesDownloaded: "Bytes downloaded",

  prepReady: " It is ready to use.",
  prepPending: (pending) =>
    ` The Python environment is ready; ${
      pending === 1 ? "1 component is missing" : `${pending} components are missing`
    } that your computer needs to have.`,
  prepFailed: (phrase) => ` The preparation failed: ${phrase} Press “Prepare” in “Versions” to try again.`,
  prepCancelled: " The preparation was cancelled; press “Prepare” in “Versions” to try again.",
  advNoPrep: "The package was verified with SHA-256 and appears among the installed ones. No program was run.",
  advVerified: "The package was verified with SHA-256.",
  advStrataRuntime:
    "The preparation used Strata's own runtime (`strata update`) under the app's control (Job Object, no shell): the package brings its interpreter; the computer's Python was not run.",
  advBasaltPython:
    "The preparation ran the computer's Python and pip under the app's control (Job Object, no shell): environment creation, installation of the pinned libraries and verification.",
  advPackages: (collected, total) => `Pinned libraries installed according to pip's REAL output: ${collected} of ${total}.`,
  advWillAppear: "It appears among the installed versions.",
  advFailed: (code, message) => `The package was verified with SHA-256, but the preparation failed (${code}): ${message}`,
  advCancelled: "The package was verified with SHA-256 and the preparation was cancelled; the installation still exists.",

  noPackages: "no published packages",
  noRecommended: "no recommended package for this computer",
  hideFiles: "Hide the files",
  showFiles: (count) => `Show all files (${count})`,
  digest: (value) => ` · digest ${value}…`,
  noDigest: " · no digest",
  blockUnparsable: "This version's number cannot be parsed: it cannot be installed.",
  blockNoRecommended: "No recommended package for this computer in this version.",
  blockIncompatible: (status) => `The recommended package is not compatible with this computer (${status}).`,

  colVersion: "Version",
  colChannel: "Channel",
  colPublished: "Published",
  colWindows: "Windows x64 package",
  notPublished: "not published",
  colTested: "Tested with this app",
  colInstall: "Installation",
  colTag: "Tag",
  colPackages: "Published packages",
  alreadyInstalledTitle:
    "This version is already installed by the app: it is not installed twice. To reinstall it, uninstall it first (in “Installed”).",
  installedCheck: "Installed ✓",
  alreadyInstalled: "Already installed",
  busyTitle:
    "An engine operation is already in progress (installation, preparation or model download): this app does one operation at a time. Wait for it to finish (or cancel it where it was started) and try again.",
  installStrataTitle:
    "Installs the recommended package for this computer: verified download (SHA-256) and safe extraction into the app's folder. The preparation uses Strata's own runtime (`strata update`) under the app's control: the package brings its interpreter; the computer's Python is not run.",
  installLlamaTitle:
    "Installs the recommended package for this computer: verified download (SHA-256) and safe extraction into the app's folder. With an NVIDIA card it includes the CUDA libraries published by llama.cpp itself. It needs no further preparation.",
  installBasaltTitle:
    "Installs the recommended package for this computer: verified download (SHA-256), safe extraction into the app's folder and preparation of the engine's Python environment (runs the computer's Python and pip under the app's control).",
  install: "Install",

  title: (name) => `${name} versions`,
  descriptionSimple: "The ones its official source publishes. ForJalAI checks every download before installing it.",
  installSimpleTitle: "Downloads this version, checks it and installs it.",
  blockSimple: "This version does not work on your computer.",
  descriptionStrata:
    "Checks the versions published by the engine's official source and installs the recommended package for this computer. The installation downloads the verified package (SHA-256) and safely extracts it into the app's local data folder; when finished, the preparation uses Strata's own runtime (`strata update`) under the app's control: the package brings its interpreter; the computer's Python is not run. The engines' lifecycle is independent.",
  descriptionLlama:
    "Latest stable version published by the official llama.cpp source and installation of the recommended package for this computer (CUDA, Vulkan or processor). The installation downloads each file, verifies it (SHA-256) and safely extracts it into the app's local data folder; it does not run anything.",
  descriptionBasalt:
    "Checks the versions published by each engine's official source and installs the recommended package for this computer. The installation downloads the verified package (SHA-256) and safely extracts it into the app's local data folder; when finished, it prepares the engine's Python environment (creating its environment and libraries) by running the computer's Python and pip under the app's control. The engines' lifecycle is independent.",
  releases: (count, stale) => `${count} ${count === 1 ? "version" : "versions"}${stale ? " (old)" : ""}`,
  desktopOnly:
    "The remote catalog is only available inside the desktop app; in the development browser there is no backend to query.",
  querying: "Querying…",
  refresh: "Refresh",
  query: "Query catalog",
  officialSource: (label) => `Official source: ${label}`,
  lastQuery: "Last query",
  lastAttempt: "Last attempt",
  staleData: " The data shown is old. ",
  neverQueried: "This engine's catalog has not been queried yet. Press “Query catalog” to check its official source.",
  staleNote: "The data shown comes from an earlier query.",
  truncated: "The query's page limit was reached: the list of versions may be incomplete.",
  versionsNoun: "versions",
  installed: (name, version) => `${name} ${version} is installed.`,
  toPrepare: (count) =>
    ` ${count} ${count === 1 ? "component needs" : "components need"} preparing; the app will prepare them automatically.`,
  installCancelled: "Installation cancelled: nothing was installed and the preparation was cleaned up.",
  noReleasesTitle: "The official source published no versions",
  noReleasesDescription: "The query succeeded but the source declared no published version.",
  skippedReleases: (count) => `${count} ${count === 1 ? "version" : "versions"} discarded for an invalid or incomplete shape`,
  skippedAssets: (count) => `${count} ${count === 1 ? "package" : "packages"} discarded`,

  noLocal: "The local scan found no installations of this engine: there is nothing to compare with the catalog.",
  updatesTitle: "Possible updates",
  noneNewer: "No detected installation has a more recent published stable version according to the catalog.",
  newer: (count) =>
    `${count} ${
      count === 1 ? "installation has" : "installations have"
    } a more recent published stable version according to the catalog. A published version does not mean it works with this app: the catalog only informs.`,
  installedUnknown: "installed version not known: cannot compare",
  installedUnrecognized: (version) => `installed version “${version}” not recognized as a version: cannot compare`,
  possibleUpdate: (installed, latest, windows, tested) =>
    `candidate ${installed} → possible update to ${latest} · Windows x64 package: ${
      windows ? "published" : "not published"
    } · ${tested}`,
  noUpdate: (installed, latest) =>
    `candidate ${installed} → no more recent stable versions in the catalog (latest: ${latest ?? "none"})`,
  versionBasis: (basis) => ` · version basis: ${basis}`,
  latestStable: (version) => ` · latest stable: ${version}`,
  scanWarnings: (count) =>
    `${
      count === 1 ? "1 warning from the local installation scan" : `${count} warnings from the local installation scan`
    }: part of the comparison may be incomplete.`,
  hideDetails: "Hide details",
  showDetails: "Show details",

  compatTitle: "Compatibility with this computer",
  compatFailed: (error) => `Compatibility with this computer could not be evaluated: ${error}`,
  compatEvaluating: "Evaluating the catalog's compatibility with this computer…",
  compatNoReleases:
    "This engine's catalog has no kept versions yet: query the catalog to see whether there is one with a package for your computer.",
  olderThan: (count, min) =>
    count === 1
      ? `1 version older than ${min} is not evaluated: the manifest does not cover it.`
      : `${count} versions older than ${min} are not evaluated: the manifest does not cover them.`,
  outOfRange: (count) =>
    count === 1
      ? "1 version outside the manifest's range is not evaluated: the manifest does not cover it."
      : `${count} versions outside the manifest's range are not evaluated: the manifest does not cover them.`,
  facts: (facts, range) =>
    `Facts about this computer: ${facts}. The manifest evaluates the version range ${range}. Each package's verdict is made of two separate axes (hardware and dependencies): “hardware compatible” is not “package compatible” while components remain unchecked.`,
  range: (min, max) => `[${min ?? "…"} — ${max ?? "no limit"}]`,
  rangeOpen: "open",
  noReleasesKept:
    "This engine's catalog has no kept releases yet: there are no packages to evaluate. Query the catalog first.",
  versionUnrecognized: " (version not recognized)",
  outOfRangeRelease: ": outside the manifest's range, no package of this version is backed.",
  requirementsTitle: "Manifest requirements",
  evidence: (source) => `Evidence: ${source}`,
  assumed: "Declared assumption (assumed)",
  searchNotes: (count) =>
    count === 1
      ? "1 note from the search for components on your computer."
      : `${count} notes from the search for components on your computer.`,

  channel: { stable: "stable", prerelease: "pre-release" },
  tested: {
    supported: "tested with this app",
    notSupported: "rejected by the engine",
    unknown: "not tested with this app",
  },
  requirementStatus: {
    met: "met",
    notMet: "not met",
    unknown: "unknown",
    notApplicable: "not applicable",
    preparable: "will be prepared at install",
  },
  packageStatus: {
    compatible: "compatible",
    incompatible: "incompatible",
    unverified: "not verified",
    otherPlatform: "other platform",
    noPackage: "no declared package",
    machineUnknown: "unknown computer",
    outOfManifestRange: "outside the manifest's range",
  },
  axisStatus: { compatible: "compatible", incompatible: "incompatible", unverified: "not verified" },
  requirementKind: {
    osVersion: "minimum OS version",
    cpuExtension: "CPU extension",
    runtimeDependency: "runtime dependency",
    memoryMinimum: "minimum RAM",
    diskMinimum: "minimum disk",
  },
  notAvailable: "not available",

  simple: {
    noVersion: "There is no published version with a package for this computer yet.",
    theVersion: (version) => `version ${version}`,
    prepared: (count) =>
      count === 1 ? "When installing it, the app will prepare 1 component." : `When installing it, the app will prepare ${count} components.`,
    missing: (labels) =>
      labels.length === 1 ? `To use it, ${labels[0]} is missing.` : `To use it, these are missing: ${labels.join(", ")}.`,
    unknown: (count) =>
      count === 1 ? "There is 1 component that could not be checked yet." : `There are ${count} components that could not be checked yet.`,
    willWork: (subject) => `${subject} will work on your computer.`,
    compatibleWith: (subject) => `Your computer is compatible with ${subject}.`,
    cannotCheckGpu: "We cannot check your graphics card yet, so we do not know whether it will work.",
    noMore: "We cannot state more than that yet.",
  },
};
