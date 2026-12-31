/** Engine Studio · "Set up and start" wizard (T3b, phase 4a-2). English. */
import type { guided as es } from "./guided.es";

export const guided: typeof es = {
  title: "Set up and start",
  descriptionSimple:
    "From the installed engine to the chat: the wizard proposes a configuration based on your computer and starts it.",
  descriptionAdvanced:
    "From the installed engine to the chat: the wizard proposes a configuration based on your computer and launches it through the process supervisor.",
  stepOf: (step) => `Step ${step} of 3`,
  progressLabel: "Setup progress",
  stepEngine: "1. Engine",
  stepModel: "2. Model",
  stepReview: "3. Review and start",
  back: "Back",
  continue: "Continue",
  source: (text) => `Source: ${text}`,
  withCode: (message, code) => `${message} (code: ${code})`,
  pickerFailedExe: "The file picker could not be opened; choose a detected installation.",
  pickerFailedModel: "The file picker could not be opened; choose a discovered model.",
  pickerFailedFolders: "The folder picker could not be opened.",

  presentModels: "Models you already have",
  noPresentModels: (engine) => `We found no models for ${engine}. Download one from the list below.`,
  notIdentifiable: "we do not recognize it",
  architecture: (arch) => `architecture ${arch}`,
  setup: "With which setup",
  setupProposed: "The one ForJalAI suggests",
  savedAsIs: "It will start with the setup you already have saved, without changing it.",
  conversations: (tokens) => `You will be able to hold conversations of up to ${tokens}.`,
  contextAuto: "The engine will decide how much text it can remember.",

  llama: {
    notIdentifiable: "We do not recognize this model, so we cannot suggest a setup for it.",
    auto: "Automatic",
    nameEvidence: "The app's decision about the llama.cpp profile store.",
    modelEvidence: "File found on this computer.",
    contextExplanation: "Worked out so that the model and the conversation fit on this computer.",
    contextEvidence: "ForJalAI's estimate, the same one it uses to recommend the model.",
    accessEvidence: "The app starts the llama.cpp server only on 127.0.0.1.",
  },
  searchingInstallations: "Looking for engine installations on this computer…",
  noEngineTitle: "No engine is installed yet",
  noEngineDescription: "Install one above, in the engine panel; when it finishes, you can choose it in this step.",
  noInstallationsTitle: "We found no engine installations",
  noInstallationsDescription:
    "Install one above, in the engine panel, or choose its executable with “Choose executable…”.",
  chooseEngine: "Choose the engine",
  chooseVersion: (engine) => `${engine} version`,
  engineMissingTitle: (engine) => `${engine} is not installed yet`,
  engineMissingDescription: "Install it above and continue here, or choose another engine in the drop-down.",
  detectedInstallations: "Detected installations (read-only)",
  chosenPath: (path) => `Chosen path: ${path}`,
  chosenByYouFem: "· chosen by you",
  pickExe: "Choose executable…",
  searchAgain: "Search again",
  rescan: "Rescan",

  searchingModels: "Looking for models in the known folders…",
  noModels:
    "We found no model. Download one from the list below, choose a `.basalt` file you already have or scan the folder where it is.",
  chosenFile: (path) => `Chosen file: ${path}`,
  chosenByYouMasc: "· chosen by you",
  pickModel: "Choose model file…",
  scanFolders: "Scan folders…",
  downloadAnother: "Download another model…",
  downloadableModels: "Models to download that fit this computer",
  noDownloadableModels: (engine) => `There are no more ${engine} models that fit this computer.`,
  seeAllModels: "See all your models",

  download: (size) => `Download: ${size}`,
  chosen: "Chosen",
  noDownloadOffered: "No download offered:",
  downloadEllipsis: "Download…",
  downloadOnlyAppInstalls:
    "Downloading is only available for Strata installations made by the app. This installation was detected on your computer: the models already on it can still be configured.",
  notFittingFolded: (count) => `The ones that do not fit your computer (${count})`,
  rowNotIdentifiable:
    "This model cannot be identified in Strata's documented catalog: we cannot propose its configuration. Choose another model already on your computer or download one from the catalog.",
  noInstallRoot:
    "The folder of the chosen Strata installation cannot be determined (its launcher is not the one the app declares). Choose a Strata installation with a “bin” launcher —the one the app makes from its catalog—.",

  downloadConfirmLabel: "Download confirmation",
  downloadQuestion: (label) => `Download “${label}”?`,
  downloadExplanation: "The Strata installer downloads and prepares the model in Strata's data folder.",
  downloadSize: (size) => `Download size: ${size}`,
  downloadExtras: (size) => `(includes ${size} of documented add-ons)`,
  downloadFolder: (path) => `Destination folder: ${path}`,
  notReadable: "not readable",
  downloadContext: (tokens) => `Context: ${tokens} (a prudent value within the documented range).`,
  cards: "Cards:",
  oneCard: "One card",
  mainCard: "· the main one Strata recommends",
  allCards: "All cards",
  installerSplits: "· the Strata installer splits them",
  downloadButton: "Download",
  cancel: "Cancel",
  recovered: "Download recovered — ",
  progressLabel2: (heading) => `Download progress — ${heading}`,
  noBytesYet: "The installer has not reported any bytes yet.",
  readEstimated: "(reading, estimated)",
  estimated: "(estimated)",
  remaining: (time) => ` · about ${time} left (estimated)`,
  silenceMeasured:
    "The system meter has not measured any writing or reading since then either: the download may be waiting for the server (Strata keeps trying). You can keep waiting or cancel the download.",
  silenceEvents:
    "Strata's downloader can take a while to report bytes while it works (for example, while checking the model file). You can keep waiting or cancel the download.",
  provenance: "Where the progress comes from",
  cancelling: "Cancelling…",
  cancelDownload: "Cancel download",
  installerReport: "What the Strata installer reported (last real lines)",
  finishedListed:
    "The download that was in progress has finished: the model appears in the list of models already on your computer.",
  finishedChosen: "The download has finished: the model is chosen.",
  finishedNoFile:
    "The download has finished, but the Strata installer did not report the model file: choose it in the list of models already on your computer.",
  downloadCancelled: "The download was cancelled: it did not complete.",
  recovering: "Recovering the download",
  preparing: "Preparing",
  noDocumentedFigures: "no documented figures",
  headingFinishing: "Finishing the download (last pieces, it goes slower)",
  headingWaiting: "Waiting for the server",
  waitingDetail: (seconds) => `no measured activity for ${seconds} s`,
  silenceNotice: (minutes) => `No news from the downloader for ${minutes} min…`,
  provLastEvent: (progress) => `Last Strata event: ${progress}.`,
  provNoEvents: "There are no real events from the Strata installer yet.",
  provMeasured: (written, read) =>
    `Measured by the system (process job): ${written} written · ${read} read since launch.`,
  provNotMeasured:
    "The system is not measuring the download's I/O (declared; without a measurement no figure is made up).",
  provShownMeasured: (shown) =>
    `Shown progress: ${shown} — the system measurement leads (bytes already present at launch + writes measured since launch); the maximum of event and measurement, capped at the total; the bar never goes back.`,
  provShownEvent: (shown) =>
    `Shown progress: ${shown} — the Strata event leads (the highest done_bytes received); the maximum of event and measurement, capped at the total; the bar never goes back.`,
  fit: { fits: "Fits your computer", doesNotFit: "Does not fit", unverified: "Not verified" },
  downloadErrors: {
    operationInProgress:
      "Another engine operation is in progress (installing, preparing or downloading). Wait for it to finish and try again.",
    notAppManaged:
      "Downloading is only available for Strata installations made by the app. Install Strata from the app's catalog and try again.",
    notStrataInstallation: "The chosen installation is not Strata. Choose a Strata installation.",
    bundledRuntimeMissing:
      "The Strata installation does not include its runtime, so the download cannot run. Reinstall Strata from the app's catalog.",
    unknownModel: "That model is no longer in the documented catalog. Check the catalog again.",
    invalidContext: "The requested context is outside the Strata installer's documented range.",
    invalidGpuIndex:
      "The chosen card does not exist on this computer: choose a detected card or let Strata choose.",
    modelNotPresent:
      "The model is not on your computer: download it first. This step only rewrites the card configuration of a model that is already downloaded.",
    unconfirmed:
      "The download needs an explicit confirmation: confirm in the app which model to download and how much space it takes before starting it.",
    insufficientSpace:
      "There is not enough space on Strata's disk for this download: nothing was started. Free up space or choose a smaller model.",
    cancelled: "The download was cancelled: it did not complete.",
    inactivityTimedOut:
      "The download stopped because of inactivity (the Strata installer stopped reporting progress). Try again.",
    spawnFailed: "The download could not be started. Try again.",
    strataInstallFailed:
      "The Strata installer failed during the download. The detail is in Advanced mode.",
  },

  profileName: "Profile name",
  port: "Port",
  contextTokens: "Context (tokens)",
  kvCache: "KV cache (quantization)",
  pleIo: "N-gram table reading",
  kvResident: "Cache cells in VRAM",
  kvResidentHint: (min) => `0 (no fixed cells) or at least ${min}; the backend validates it`,
  parallel: "Simultaneous requests",
  parallelHint: "1 to 64 (the engine calls it --max-running)",
  vramReserve: "VRAM reserve (MiB)",
  ramReserve: "RAM reserve (MiB)",
  peerReserve: "Peer reserve (MiB)",
  residentExperts: "Resident experts",
  gpuMode: "Multi-GPU mode",
  gpus: "Graphics cards",
  cardIndexes: "Card indexes",
  slotRetired:
    "“Each slot with the full context” was removed from the engine in 0.6.0: the value is kept in the saved profile but is not applied at start.",
  expertCacheAuto: "Automatic: the engine decides.",
  consulting: "Checking your computer and the chosen installation…",
  estimateDeclaration: (text) => `How the estimate was made: ${text}`,
  memoryPlan: "Memory split",
  estimate: "Estimate",
  colLevel: "Level",
  colFigure: "Estimated figure",
  colCertainty: "Certainty",
  colDetail: "What lives here and source",
  missingComponents: (list) =>
    `This installation is missing: ${list}. Completing it from “Versions” (in “Engines”) before starting is recommended; the start may fail if something is missing.`,
  excludedSimple: (names, reasons) => `We will not use ${names}: ${reasons}.`,
  theCard: (index) => `card ${index}`,
  excludedAdvanced: (index, name, reason) =>
    `Card ${index}${name !== null ? ` (${name})` : ""}: ${reason}`,
  createFailed: (error) => `The profile could not be created: ${error}`,
  doesNotFitBasalt:
    "This model clearly does not fit this computer: we do not offer it. Try a smaller model or free up memory (the verdict can change).",
  doesNotFitStrata:
    "This model clearly does not fit this computer: we do not offer it. Try a smaller model (the verdict can change).",
  overrideConfirm:
    "I understand this model clearly does not fit this computer and I want to try anyway (explicit confirmation; the start may fail).",
  applyingCards: "Adjusting the model's cards…",
  creatingStarting: "Creating and starting…",
  starting: "Starting…",
  createStart: "Create and start",
  start: "Start",
  createdBasalt: (name) =>
    `The profile “${name}” is already created: “Start” launches it again without creating duplicates. To change its values, use the profile editor below.`,
  createdStrata: (name) =>
    `The profile “${name}” is already created: “Start” launches it again without creating duplicates.`,
  noReadableVram:
    "There are no cards with readable VRAM on this computer: choosing the cards is left to the Strata installer.",
  contextHint: (min, max) => `${min}–${max} tokens (documented range); the backend validates it`,
  portHint: "1024–65535; the backend checks that it is free when starting",
  choiceUnusable: "The model choice can no longer be used: go back to the previous step and choose a model.",
  fitUnverifiedSimple: "We could not verify whether this model fits your computer: it may or may not work.",
  fitUnverifiedAdvanced:
    "Whether this model fits was not verified (a fact about the computer or a documented figure is missing): neither fit nor rejection is claimed.",
  cardsOnlyRewrite:
    "The model is already downloaded: only the card configuration is rewritten with Strata's documented command (it is not downloaded again).",

  strata: {
    present: (model) => `The model “${model}” is already on your computer.`,
    conversations: (tokens, range) =>
      `You will be able to hold conversations of up to ${tokens} (a prudent value within the range Strata documents: ${range}).`,
    localOnly: "The service will only be available on this computer.",
    allCardsValue: "All cards (the Strata installer splits them)",
    oneCardValue: (name, card) => (name !== null ? `One card (${name}, card ${card})` : `One card (card ${card})`),
    nameExplanation: "Readable name proposed by the app.",
    nameEvidence: "The app's decision about Strata's profile store.",
    model: "Model",
    modelExplanation:
      "The model comes from Strata's documented catalog; the file that describes it was written by the Strata installer when it downloaded it.",
    cards: "Cards",
    cardsEvidence:
      "strata_control/gpu_roles.py of the installed Control 0.1.78 (main card: identical cards → the highest number; otherwise → the one with most memory); GPU requirement of the documented catalog (MODELS.md of release v0.2.29); card VRAM: the app's GPU probe (read-only).",
    contextExplanation:
      "A prudent default within the documented range. The context the model serves is set by the file the Strata installer wrote when downloading the model; the profile's value is recorded here.",
    contextEvidence:
      "TERMINAL_LAUNCH.md of release v0.2.29 (Context screen: 8K–512K); the app's prudent default.",
    portExplanation:
      "The app proposes 8080, the first port of its 8080–8180 range. The real check that the port is free is done by the backend at start (the system's connection table): if it is taken, the start is rejected with a clear message.",
    portEvidence:
      "The app's policy (same range as the Basalt engine); real check at start (the system's TCP table).",
    access: "Access",
    accessValue: "This computer only (127.0.0.1)",
    accessExplanation: "The service will only listen on this machine; Strata does not require a key for local access.",
    accessEvidence:
      "INSTALL.md and AI_REFERENCE.md of release v0.2.29 (local default http://127.0.0.1:8080; no key locally).",
  },

  failureTitle: "Guided setup · the start failed",
  failureChange: "Change installation or model",
  failureDescription: "What the kept log allows us to state about the failed run.",
  failureBadge: "Failed",
  slowTitle: "Before you start it",
  codeSuffix: (code) => ` (code: ${code})`,
  strataEnded: (phase, exitCode) =>
    `The Strata service ended in the “${phase ?? "undeclared"}” phase${
      exitCode !== null ? ` with exit code ${exitCode}` : ""
    }.`,
  diagnosticsUnreadable: (error) => `The run's diagnosis could not be read: ${error}`,
  logsUnreadable: (error) => `The run's log lines could not be read: ${error}`,
  diagnosticsDetail: "Technical detail of the diagnosis",
  lastLogLines: "Last lines of the run's log",
  retry: "Try again",
  stop: "Stop",
  stopFailed: (error) => `Could not stop: ${error}`,
  engineEndedWithError: "The engine ended with an error.",

  kvOptions: {
    fp16: "fp16 (default, all models)",
    int8: "int8 (cheaper; the model's guide says so)",
  },
  gpuModeNone: "None (0-1 cards)",
  gpuModePeer: "peer (recommended for identical cards)",
  gpuModeSplit: "split (splits layers across cards)",
  gpuKindAuto: "Automatic (the engine uses the main card)",
  gpuKindAll: "All detected",
  gpuKindCards: "Specific cards",
  pleIoNone: "No value (the engine uses its documented default)",
  pleIoDirect: "direct (the table is read from disk)",
  pleIoRam: "ram (the table is pinned in RAM; required on a hard disk)",
  planLevel: {
    vram: "Graphics cards (VRAM)",
    ram: "Computer memory (RAM)",
    ssd: "Model disk (SSD)",
  },
  fitVerdict: {
    cards: "Fits entirely on the cards",
    cardsRam: "Cards + computer memory",
    cardsRamDisk: "Cards + memory + disk reads",
    doesNotFit: "Clearly does not fit",
    unknown: "Could not be estimated",
  },
  installationSource: {
    appInstallation: "app installation",
    profile: "saved profile",
    knownDirectory: "known folder",
    systemPath: "system PATH",
    userDirectory: "chosen folder",
  },
  versionNoCandidate: "no version candidate",
  versionKnown: (version) => `version ${version}`,
  versionInferred: (version) => `version ${version} (candidate)`,
  versionUnknown: "unknown version",
  certainty: {
    documented: "Documented by the engine",
    estimated: "Estimate",
    prudentDefault: "Prudent default",
    machineFact: "Computer fact",
  },
  suggestErrors: {
    exeMissing: "We could not find the engine you chose. Check that the installation is still in its folder.",
    exeNotFile: "The engine path is not a file. Choose the installation again.",
    exeNotRecognized: "That path is not an engine the app knows. Choose a detected installation.",
    modelMissing: "We could not find the model you chose. Choose it again.",
    modelNotFile: "The model path is not a file. Choose it again.",
    noFreePort: "There is no free port right now. Close other programs listening on the network or try again.",
    factsUnavailable: "We could not read your computer's details. Try again.",
  },

  picker: {
    engineExeTitle: "Select the Basalt executable (basalt.exe)",
    engineExeName: "Basalt executable",
    basaltModelTitle: "Select the model file (.basalt)",
    basaltModelName: "Basalt model",
    pythonTitle: "Select the Python interpreter (python.exe)",
    pythonName: "Python interpreter",
    strataFolderTitle: "Select the Strata folder (the one with strata.py)",
    strataConfigTitle: "Select the model configuration (strata-….json)",
    strataConfigName: "Strata configuration",
    llamaExeTitle: "Select the llama.cpp server (llama-server.exe)",
    llamaExeName: "llama.cpp server",
    ggufModelTitle: "Select the model (.gguf)",
    ggufModelName: "GGUF model",
    allFiles: "All files",
    modelDirsTitle: "Select folders to search for models (.basalt)",
  },
};
