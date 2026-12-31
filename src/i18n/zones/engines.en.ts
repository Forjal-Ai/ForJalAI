/** Engines · header, "Your engine", engine panel and shared cards (T3b, phase 4a-2). English. */
import type { engines as es } from "./engines.es";

export const engines: typeof es = {
  descriptionSimple: "Install an engine, keep it up to date and start it with a model.",
  descriptionAdvanced:
    "Basalt, Strata and llama.cpp: installation, versions, guided setup and launch profiles.",
  pickByUse: "Choose a model for what you will do",

  /* El motor instalado no es para la tarjeta de este equipo (T11) */
  cardFit: {
    badge: { unused: "Does not use your card", missing: "Missing the one for your card" },
    unusedTitle: "Your engine does not use the graphics card",
    slowerTitle: "There is a better engine for your card",
    someCard: "one from another maker",
    madeForOther: (maker, card) =>
      `It is for ${maker} cards, and this computer's card is ${card}. Models run on the processor alone, much slower.`,
    madeForNone: (card) =>
      `It is for computers without a card, and this one does have one (${card}). Models run on the processor alone, much slower.`,
    missingTitle: "Strata is missing the engine for your card",
    missing: (card) =>
      `The one there is for another card, and this computer's card is ${card}. Without its own it does not start.`,
    get: "Download the one for your card",
    stopAndGet: "Stop the engine and download it",
    fromStrata: "Strata downloads it from its official site.",
    unsolved: "Strata has finished, but it still has no engine for this card. It may not have published one yet.",
    slower: (card) => `There is a version made for your card (${card}), faster than the one you have.`,
    swap: "Switch to the one for your card",
    stopAndSwap: "Stop the engine and switch",
    asking: "Looking for the one for your card…",
    startAnyway: "Start it as it is",
    size: (size) => `It downloads ${size}.`,
    keeps: "Your models and profiles stay as they are.",
  },

  tabs: { overview: "Overview", versions: "Versions", profiles: "Profiles" },
  upToDate: "There is no newer version for your computer.",
  updateUnknown: "We could not check whether there is a newer version.",
  configureWith: (name) => `Set up a model with ${name}`,
  othersLabel: "Pending in other engines",
  installingNow: "installing now",
  preparingNow: "preparing now",
  goTo: (name) => `See ${name}`,
  cardsLabel: "Chosen engine",
  updateTo: (version) => `Update to ${version}`,
  notCompatible: "Not compatible",
  anyway: {
    open: "Install anyway…",
    label: (name) => `Confirm installing ${name}`,
    title: (name, version) => `Install ${name} ${version} even though your computer is not compatible?`,
    why: (name, reason) => `${name} is not compatible with your computer: ${reason}.`,
    risk: "Most likely it will install but not start.",
    size: (size) => `The download takes ${size}, plus whatever it needs to prepare itself.`,
    sizeUnknown: "We do not know how big the download is.",
    undo: "ForJalAI will still not recommend it. You can uninstall it whenever you want from the “Versions” tab.",
    confirm: "Install anyway",
  },
  version: (version) => `version ${version}`,
  rowState: {
    ready: "Ready",
    needsPrepare: "Needs preparing",
    notInstalled: "Not installed",
    updateAvailable: "New version available",
  },
  install: (name, version) => `Install ${name} ${version}`,
  prepare: "Prepare",
  updateNote: (name, version) =>
    `If you install the new one, your profiles will keep using ${name} ${version}: they do not move to the new version on their own yet.`,
  updateNoteLlama: (version) =>
    `Your models move to the new one on their own when you load them. If one does not start with it, it stays on ${version}.`,
  modelVersions: {
    title: "Which version each model uses",
    failed: (count, newest) =>
      count === 1
        ? `1 model does not start with ${newest}, so it keeps the version it had`
        : `${count} models do not start with ${newest}, so they keep the version they had`,
    next: (count, newest) =>
      count === 1
        ? `1 model will try ${newest} when you load it`
        : `${count} models will try ${newest} when you load them`,
    chosen: (count, newest) =>
      count === 1
        ? `1 model does not move to ${newest} because you decided so`
        : `${count} models do not move to ${newest} because you decided so`,
    current: (count, newest) =>
      count === 1 ? `1 model already uses ${newest}` : `${count} models already use ${newest}`,
    keep: (version) => `Stay on ${version}`,
    back: (version) => `Go back to ${version}`,
    tryIt: (version) => `Try ${version}`,
    tryAgain: (version) => `Try ${version} again`,
    unused: (version, size) =>
      `No model uses ${version} any more, and it takes up ${size}. You can remove it.`,
    remove: "Go to “Versions”",
    notChanged: (error) => `It could not be changed: ${error}`,
  },
  offerPending: "Looking for a version to offer you…",
  updatePending: "Checking whether there is a newer version…",
  offerUnknown: "We could not check which version to offer right now.",
  noOffer: "There is no version we can offer for this computer yet.",
  installed: (name, version) => `${name} ${version} is installed.`,
  checkingEngines: "Checking the engines on this computer…",
  readFailed: (error) => `The engines could not be read: ${error}`,
  retryPrefix: "New attempt: ",
  prepareFailed: (phrase) => `Could not prepare: ${phrase}.`,
  incompatible: (name, reason) => `${name} is not compatible with your computer (${reason}).`,
  unmet: {
    osVersion: "it needs a more recent version of the operating system",
    cpuExtension: "your processor lacks a feature it needs",
    memoryMinimum: "it needs more memory than the computer has",
    diskMinimum: "it needs more free disk space",
  },
  needsNvidia: "it needs an NVIDIA graphics card",
  unsupportedGpuNamed: (names) => `your graphics card (${names}) is not one it supports`,
  unsupportedGpu: "your graphics card is not one it supports",
  prepareReady: (name, version) => `${name} ${version} is ready to use.`,
  preparePending: (name, version, pending) =>
    `The Python environment of ${name} ${version} is ready; ${
      pending === 1 ? "1 component is missing" : `${pending} components are missing`
    } that your computer needs to have.`,
  prepareCancelled:
    "The preparation was cancelled; the installation still exists. Press “Prepare” to try again.",

  pickerFailedManual: "The file picker could not be opened; you can type the path by hand.",
  opening: "Opening…",
  browse: "Browse",
  pagesOf: (noun) => `Pages of ${noun}`,
  previous: "Previous",
  next: "Next",
  pageStatus: (first, last, total, noun, page, pages) =>
    `${first}–${last} of ${total} ${noun} · page ${page} of ${pages}`,
  noData: "No data.",

  runningState: {
    starting: "Starting…",
    loadingModel: "Loading the model…",
    checking: "Checking…",
    ready: "Ready",
    stopping: "Stopping…",
  },
  runningNow: "Running",
  engine: "Engine",
  model: "Model",
  unidentified: "Not identified yet",
  slowStart: "Starting is taking longer than usual. It may still be in progress: wait or press “Stop”.",
  openChat: "Open chat",
  speedTest: "It is busy with a speed test. It will stop by itself at the end.",
  seeSpeedTest: "See the test",
  yourEngineFailed: "The start failed",
  configureOther: "Set up another model",
  stopped: "Stopped",
  closeWizard: "Close the wizard",
  unreadable: {
    title: (count) =>
      count === 1 ? "One saved setup can’t be read" : `${count} saved setups can’t be read`,
    rest: "The others keep working as before.",
    readAgain: "Read it again",
  },

  logsTitle: "Run logs",
  logsDescription:
    "What the managed engine said (running or its last run), cleaned and without secrets, and the diagnosis drawn from it.",
  reading: "Reading…",
  rereadLogs: "Read again",
  copyLogs: "Copy logs",
  diagnosis: "Diagnosis",
  lastLogLines: "Last log lines",
  logs: {
    noRun: "There was no run to log.",
    header: (generation, inBuffer, shown) =>
      `Generation queried: ${generation}. Records kept: ${inBuffer} (${shown} shown).`,
    capped: "The copy was cut by the query limit: there are earlier lines that are not shown.",
    discontinuity: (dropped, cleared, truncated) =>
      `The buffer has lost records at some point (dropped: ${dropped}, cleared: ${cleared}, truncated: ${truncated}): the absence of lines does not prove the engine said nothing.`,
    cut: " (cut by a limit)",
    diagNoRun: "There was no run to diagnose.",
    diagIncomplete:
      "We could not keep the whole log of what happened, so we cannot tell you the exact cause. You can try again.",
    diagUnclear: "The kept log does not show a clear cause. You can try again or look at the detail in Advanced mode.",
    diagHeader: (generation, analyzed, inBuffer) =>
      `Generation diagnosed: ${generation}. Records analyzed: ${analyzed} (${inBuffer} present in the buffer).`,
    diagCapped: "The log copy was cut by a query limit: the evidence may not have reached the analysis.",
    diagDiscontinuity: (dropped, cleared, truncated) =>
      `The buffer has lost records at some point (dropped: ${dropped}, cleared: ${cleared}, truncated: ${truncated}): the absence of findings does not prove the engine did not report the error.`,
    evidence: (list) => ` Evidence: sequences ${list}.`,
    evidenceIncomplete: " (incomplete evidence)",
  },

  supervisorState: {
    stopped: "Idle",
    starting: "Starting…",
    ready: "Service available",
    stopping: "Stopping…",
    error: "Failed",
  },
  supervisorAction: { start: "Starting…", stop: "Stopping…", restart: "Restarting…" },
  identity: {
    notChecked: "Identity not checked",
    verified: "Service verified",
    mismatch: "The service does not identify itself as the managed engine",
  },
  identityVerified: (name) => `${name} verified`,
  identityNot: (name) => `Not ${name}`,

  managedTitle: "Managed engine (this app)",
  managedDescription: "Automatic connection to the engine launched by the supervisor, on its real launch port.",
  managedUi: {
    absent: "No managed engine",
    verifying: "Verifying service…",
    verified: "Connected (own engine)",
    unsupported: "Desktop only",
  },
  discard: {
    portNotOwned:
      "The launch port no longer belongs to the app's own process: no foreign service is shown as managed.",
    generationChanged: "The supervisor changed generation during the query: the result expired and was discarded.",
    runStopped: "The managed engine stopped or restarted during the query: the result was discarded.",
    notBasalt: "The service on the port did not declare itself as Basalt: the models were discarded as unreliable.",
    notLlama: "The service on the port did not identify itself as llama.cpp: the models were discarded as unreliable.",
    notStrata: "The service on the port did not declare itself as Strata: the models were discarded as unreliable.",
  },
  discardedByBackend: (code, error) => `Result discarded by the backend: ${code}. ${error ?? ""}`.trim(),
  watchNote: "Loading model… Availability will be checked automatically.",
  watchExhausted:
    "The automatic check timed out. The model may still be loading. Press “Refresh” to check again.",
  refresh: "Refresh",
  managedQueryError: (error) => `Error querying the managed service: ${error}`,
  notCheckedYet: "Not checked yet.",
  noManagedRun:
    "The app has no engine of its own running. Start it from a profile, in Engines › Profiles, and this connection will set itself up.",
  supervisorStateLabel: "Supervisor state",
  launchPort: "Launch port",
  noLink: "not bound",
  launchedProfile: "Launched profile",
  generation: "Generation",
  identityLabel: "Identity",
  serviceNotVerified: " · service not verified",
  reliableModels: "Reliable models",
  discardedModels: "discarded",
  checked: "Checked",
  checkingSuffix: " · checking…",

  loadedTitle: "Loaded models",
  loadedDescription: "Verified data from the last check, read from the selected engine's API.",
  colModel: "Model",
  colDeclaredState: "Declared state",
  colAsleep: "Asleep",
  colContext: "Context",
  colOwner: "Published by",
  yes: "Yes",
  notDeclared: "not declared",
  sourceManaged: "Managed engine (this app)",
  sourceExternal: "External engine (given port)",
  badgeManaged: "Managed (this app)",
  badgeExternal: "External",
  modelCount: (count) => `${count} ${count === 1 ? "model" : "models"}`,
  sourceLabel: "Model source",
  sourceHint: "Only real services verified right now can be chosen.",
  emptyManagedTitle: "The managed engine has no models loaded",
  emptyManagedDescription:
    "The app's own service answered verified, but returned no model. Start a profile with a model to see it here.",
  emptyExternalTitle: "The engine has no models loaded",
  emptyExternalDescription: "The API answered correctly, but returned no model. Load one from Basalt to see it here.",
  unavailableTitle: "Models not available",
  unavailableDescription:
    "Nothing that could be verified shows loaded models: start a profile in Engines › Profiles or check the external engine's port.",

  machineTitle: "This computer",
  machineDescription:
    "What Windows and the graphics card say. None of this leaves your computer.",
  detecting: "Detecting…",
  redetect: "Detect again",
  machineDesktopOnly:
    "Detecting the computer is only available inside the desktop app; in the development browser there is no backend to query.",
  probeFailed: (error) => `The computer could not be probed: ${error}`,
  probing: "Probing the computer…",
  notProbed: "The computer has not been probed yet.",
  lastDetection: (date) => `Last detection: ${date}`,
  os: "Operating system",
  osVersionNA: "version not available",
  osCatalog: (label) => `catalog: ${label}`,
  cpuModelNA: "model not available",
  ramTotal: (size) => `total: ${size}`,
  ramSlots: (modules, empty) =>
    `${modules === 1 ? "1 module" : `${modules} modules`}, ${empty === 1 ? "1 free slot" : `${empty} free slots`}`,
  oneRamModule:
    "This computer's memory is a single module, and there is another free slot. Two equal ones work at the same time, and models that use the computer's memory write faster. Before buying another one, check which type it uses.",
  noGpuDetected: "none detected",
  conclusive: "conclusive detection",
  notConclusive: "GPU detection was not conclusive: there may be one that could not be probed",
  probeNotes: (count) =>
    count === 1 ? "1 limitation declared by the detection:" : `${count} limitations declared by the detection:`,
  noGpuClaim:
    "Without a conclusive detection we do not claim the computer has no GPU: only what could be read is declared.",
  unifiedMemory: (size) => `unified memory: ${size}`,
  vram: (size) => `VRAM: ${size}`,
  computeCapability: (value) => ` · compute capability ${value}`,
  architecture: (value) => ` · architecture ${value}`,
  driver: (value) => ` · driver ${value}`,
  cudaApi: (value) => ` · driver CUDA API ${value}`,
  pciBus: (value) => ` · PCI bus ${value}`,
};
