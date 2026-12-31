/**
 * English for `backendEngines.es.ts` (T3b, phases 4b-3 and 4b-4): same codes
 * and data; the type comes from the Spanish file.
 */
import type { BackendFormat } from "./backend.es";
import type { backendEngines as es } from "./backendEngines.es";

/** “a”, “a and b”, “a, b and c”. */
const and = (items: readonly string[]): string =>
  items.length <= 1
    ? (items[0] ?? "")
    : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;

export const backendEngines: typeof es = {
  // ── engines/adapter.rs ──
  "profile.issue.engineNotConfigurable":
    "This profile belongs to another engine: those of Strata and llama.cpp are edited separately, in their panel in Engines.",

  // ── engines/basalt_model_download.rs ──
  "modelDownload.detail.unknownPack":
    (p: { pack: string }) =>
      `package “${p.pack}” not in the table`,
  "modelDownload.detail.licenseRequired":
    (p: { url: string }) =>
      `restricted access at the source: ${p.url}`,
  "modelDownload.detail.space":
    (p: { needed: number; margin: number; free: number }, f: BackendFormat) =>
      `${f.raw(p.needed)} bytes needed (including a margin of ${f.raw(p.margin)}); ${f.raw(p.free)} free`,
  "modelDownload.detail.occupied":
    (p: { occupant: string }) =>
      `slot taken by ${p.occupant}`,
  "modelDownload.detail.existingFile":
    (p: { path: string }) =>
      `existing file: ${p.path}`,
  "modelDownload.detail.received":
    (p: { received: number; expected: number }, f: BackendFormat) =>
      `received ${f.raw(p.received)} of ${f.raw(p.expected)} bytes`,
  "modelDownload.detail.announced":
    (p: { announced: number; expected: number }, f: BackendFormat) =>
      `the source announces ${f.raw(p.announced)} bytes; ${f.raw(p.expected)} were expected`,
  "modelDownload.error.unknownPack": "That model is not in the list of models with an official download.",
  "modelDownload.error.licenseRequired":
    "The model's page asks you to accept its licence or sign up before downloading it. The app does not do that for you: open it from “View page”.",
  "modelDownload.error.insufficientSpace":
    (p: { needed: number; free: number }, f: BackendFormat) =>
      `There is not enough space on the disk: about ${f.fixed1(p.needed)} GB are needed and ${f.fixed1(p.free)} GB are free.`,
  "modelDownload.error.inProgress":
    (p: { occupant: string }) =>
      `Another task is running right now (${p.occupant}). Wait for it to finish.`,
  "modelDownload.error.dataFolder": "The app's data folder cannot be used to save the model.",
  "modelDownload.error.existingFile":
    "There is already a file with this model's name that does not match the published one. The app does not touch it: move it or delete it yourself if you want to download the model.",
  "modelDownload.error.incomplete":
    "The connection was cut before it finished. What was downloaded is kept: try again and it will continue where it left off.",
  "modelDownload.error.unexpectedSize":
    "The download site offers a file of a different size than expected. Nothing was downloaded.",
  "modelDownload.error.headerInvalid": "The downloaded file is not a model that its engine can open. It was discarded.",
  "modelDownload.error.cancelled":
    "Download stopped. What was downloaded is kept: you can continue later where it left off.",
  "modelDownload.error.unreachable":
    "The download site could not be reached. Check your Internet connection; what was downloaded is kept.",
  "modelDownload.error.timeout":
    "The download site stopped responding. Try again; it will continue where it left off.",
  "modelDownload.error.rateLimited":
    "The download site asks you to wait a while before continuing. What was downloaded is kept.",
  "modelDownload.error.digestMismatch":
    "The downloaded file does not match the one published by its author. It was discarded; trying again will download it anew.",
  "modelDownload.error.io":
    "The model could not be written to the disk. Check the space and the permissions of the folder.",
  "modelDownload.error.redirectRejected":
    "The download site sent you to a destination that the app has not authorised. For safety it was not followed.",
  "modelDownload.error.other": "The download site answered with an error. Try again later.",
  "modelDownload.error.internal": "The download could not be completed.",
  "modelDownload.detail.partialShrank": "what was already downloaded got shorter while it was being re-read",
  "modelDownload.detail.header":
    (p: { result: string }) =>
      `header check: ${p.result}`,
  "source.policy.notModelHost":
    (p: { host: string }) =>
      `the host “${p.host}” is not the official source of the Basalt models`,
  "source.policy.urlExtras": "the URL carries credentials, a query or a fragment",
  "source.policy.notPinnedFile":
    (p: { path: string }) =>
      `the path “${p.path}” is not the download of a file pinned to a commit`,
  "source.policy.pathSegments":
    (p: { path: string }) =>
      `the path “${p.path}” does not meet the segment policy`,
  "source.policy.repositoryNotListed":
    (p: { owner: string; repo: string }) =>
      `the repository “${p.owner}/${p.repo}” is not in the table of documented models`,
  "source.policy.currentUrlNotParsable": "current URL cannot be parsed",
  "source.policy.notModelCdn":
    (p: { host: string }) =>
      `the host “${p.host}” is not an authorised download CDN`,

  // ── engines/catalog.rs ──
  "catalog.error.unreachable":
    "The official catalog source could not be reached. Check your Internet connection and try again.",
  "catalog.error.timeout":
    "The official catalog source did not answer in time. It may be overloaded; try again.",
  "catalog.error.httpStatus":
    (p: { code: number }, f: BackendFormat) =>
      `The official catalog source answered with an HTTP ${f.raw(p.code)} error.`,
  "catalog.error.rateLimited":
    "GitHub is not taking any more queries for now. Try again in a while.",
  "catalog.error.limitedUntil": (p: { untilMs: number }, f: BackendFormat) =>
    `GitHub limits how many queries each Internet connection can make per hour, and this hour's are used up. Try again from ${f.time(p.untilMs)}.`,
  "catalog.error.tooLarge":
    "The catalog response is too large to process safely. It was discarded to protect the application.",
  "catalog.error.redirect":
    "The catalog source returned a redirect. This layer does not follow redirects, so the response was rejected.",
  "catalog.error.invalidResponse":
    "The catalog source returned data that is not the expected response (invalid JSON or structure). It was discarded.",
  "catalog.error.sourceRejected":
    (p: { reason: string }) =>
      `The catalog source is not an authorised destination: ${p.reason}.`,
  "catalog.error.cooldown":
    (p: { interval: number; remaining: number }, f: BackendFormat) =>
      `It was checked less than ${f.raw(p.interval)} seconds ago: what you see is up to date. You can repeat it in ${f.raw(p.remaining)} seconds.`,
  "catalog.error.other": "The catalog check could not be completed. Try again.",
  "catalog.error.noSource":
    (p: { engine: string }) =>
      `The “${p.engine}” engine has no verified official catalog source.`,
  "catalog.error.noRemoteSource":
    (p: { engine: string }) =>
      `The “${p.engine}” engine has no verified official remote catalog source.`,
  "source.policy.segments": "the segments of the GitHub source do not meet the identifier policy",
  "source.policy.notHttps":
    (p: { scheme: string }) =>
      `the “${p.scheme}” scheme is not HTTPS`,
  "source.policy.notGithubApi":
    (p: { host: string }) =>
      `the host “${p.host}” is not the authorised GitHub API`,
  "source.policy.notRepositoryQuery":
    (p: { path: string }) =>
      `the path “${p.path}” is not a repository query`,

  // ── engines/config.rs ──
  "profile.error.invalidProfile": "invalid profile",
  "profile.issue.nameEmpty": "The profile name is empty.",
  "profile.issue.idEmpty": "The profile has no identifier.",
  "profile.issue.exePathInvalid": "The path to the engine executable does not point to a file.",
  "profile.issue.modelPathInvalid": "The path to the model does not point to a file.",
  "profile.issue.modelExtension": "The model file does not end in .basalt; check that it is a Basalt model.",
  "profile.issue.pythonPathInvalid": "The path to Python does not point to a file.",
  "profile.issue.portTooLow":
    (p: { port: number }, f: BackendFormat) =>
      `Port ${f.raw(p.port)} cannot be used as a server. Use one between 1024 and 65535.`,
  "profile.issue.contextTooLow":
    (p: { tokens: number }, f: BackendFormat) =>
      `The context of ${f.raw(p.tokens)} tokens is too small (minimum 1024).`,
  "profile.issue.contextBelowDefault":
    (p: { tokens: number }, f: BackendFormat) =>
      `The context of ${f.raw(p.tokens)} tokens is below the engine's default (8192).`,
  "profile.issue.residentKvTooLow":
    (p: { minimum: number; value: number }, f: BackendFormat) =>
      `The resident KV must be 0 or at least ${f.raw(p.minimum)} cells; you entered ${f.raw(p.value)}.`,
  "profile.issue.residentKvIncompatible":
    (p: { kv: string }) =>
      `The ${p.kv} quantization is not compatible with the resident KV; use 0 in “kvResident”.`,
  "profile.issue.vramReserveBelowFloor":
    (p: { value: number; floor: number }, f: BackendFormat) =>
      `The VRAM reserve of ${f.raw(p.value)} MiB is below the engine's floor (${f.raw(p.floor)} MiB on Windows and WSL2, 128 on Linux): the engine will raise it to the floor at startup and say so in its log.`,
  "profile.issue.parallelOutOfRange":
    (p: { maximum: number; value: number }, f: BackendFormat) =>
      `The concurrency must be between 1 and ${f.raw(p.maximum)}; you entered ${f.raw(p.value)}.`,
  "profile.issue.slotFullContextRemoved":
    "“Full context per slot” no longer exists in the engine (it was removed in version 0.6.0: the slots take their context from the shared KV pool); the value is ignored.",
  "profile.issue.residentExpertsModel":
    "Resident experts are only supported on certain models; the engine will check it at startup.",
  "profile.issue.gpuModeWithoutGpu": "The multi-GPU mode requires choosing cards explicitly.",
  "profile.issue.gpuShareWithoutGpu": "The split across cards requires choosing cards explicitly.",
  "profile.issue.gpuModeRequiredAll": "With all the cards the engine requires a multi-GPU mode (peer or split).",
  "profile.issue.gpuShareCountUnknown":
    "With “all the cards” a split cannot be set: the app does not know how many there are.",
  "profile.issue.gpuCardsEmpty": "No card has been selected.",
  "profile.issue.gpuCardsDuplicated": "There are repeated cards in the selection.",
  "profile.issue.gpuModeWithOneCard":
    "The engine rejects the multi-GPU mode with a single card; remove it or choose more cards.",
  "profile.issue.gpuModeRequired": "With several cards the engine requires a multi-GPU mode (peer or split).",
  "profile.issue.gpuShareWithoutMode": "The split across cards requires choosing a multi-GPU mode.",
  "profile.issue.gpuShareCountMismatch":
    (p: { values: number; cards: number }, f: BackendFormat) =>
      `The split gives ${f.raw(p.values)} values for ${f.raw(p.cards)} cards; they must match.`,
  "profile.issue.gpuShareZero": "The split per card must be a positive number.",
  "profile.issue.peerReserveTooLow":
    (p: { minimum: number; value: number }, f: BackendFormat) =>
      `The peer card's reserve must be at least ${f.raw(p.minimum)} MiB; you entered ${f.raw(p.value)}.`,
  "profile.issue.pythonNotDetected":
    "Python could not be detected automatically next to the engine installation; enter the path by hand.",

  // ── engines/dependencies.rs ──
  "dependency.item.literal":
    (p: { text: string }) =>
      `${p.text}`,
  "dependency.item.all":
    (p: { items: readonly string[] }) =>
      `${p.items.join(", ")}`,
  "dependency.item.capped":
    (p: { items: readonly string[]; more: number }, f: BackendFormat) =>
      `${p.items.join(", ")} and ${f.raw(p.more)} more`,
  "dependency.item.interpreter":
    (p: { path: string; version: string }) =>
      `${p.path} (version ${p.version})`,
  "dependency.guidance.cudaVersion":
    (p: { major: string }) =>
      `Make the CUDA ${p.major} libraries available on your system (the engine's documentation requires them to be on the library path; on Windows, the PATH). The app does not install them: it only tells you what is missing.`,
  "dependency.guidance.cuda":
    "Make the CUDA libraries available on your system (the engine's documentation requires them to be on the library path; on Windows, the PATH). The app does not install them: it only tells you what is missing.",
  "dependency.guidance.visualCpp":
    "They are missing or too old. Install ForJalAI again, which includes them, or install “Microsoft Visual C++ Redistributable” (x64) from Microsoft's official page; then open ForJalAI again.",
  "dependency.detail.scopeUnknown":
    "The scope of the requirement depends on a fact about this computer that is unknown: it cannot be evaluated.",
  "dependency.detail.pinnedMissing":
    (p: { file: string; items: string }) =>
      `Pinned requirements of ${p.file} are missing: ${p.items}.`,
  "dependency.detail.pinnedMissingManaged":
    (p: { file: string; items: string }) =>
      `Pinned requirements of ${p.file} are missing: ${p.items}. The app will install or repair them when preparing the installation.`,
  "dependency.detail.librariesMissing":
    (p: { patterns: string; searched: string }) =>
      `The libraries with pattern(s) ${p.patterns} were not found: they were searched for in: ${p.searched}.`,
  "dependency.detail.librariesNowhere":
    (p: { patterns: string }) =>
      `The libraries with pattern(s) ${p.patterns} were not found: they were searched for in: no search directory available.`,
  "dependency.detail.noProvision":
    (p: { detail: string }) =>
      `${p.detail} The requirement does not declare who resolves it: unknown.`,
  "dependency.label.pythonBase":
    (p: { minimum: string }) =>
      `Python ${p.minimum} or later`,
  "dependency.label.pythonVenv": "the engine's Python environment",
  "dependency.label.pythonRequirements": "the engine's Python libraries",
  "dependency.label.cudaVersion":
    (p: { major: string }) =>
      `the CUDA ${p.major} libraries`,
  "dependency.label.cuda": "the CUDA libraries",
  "dependency.label.visualCpp": "the Microsoft Visual C++ libraries",
  "dependency.label.components": "engine components",
  "dependency.guidance.python":
    (p: { minimum: string }) =>
      `Install Python ${p.minimum} or later from its official page. The app neither downloads nor installs it: it only tells you what is missing.`,
  "dependency.guidance.component":
    "A component is missing that the app cannot install for you: check the engine's documentation to set it up.",
  "dependency.detail.noCheck":
    "The dependency does not declare how to check it (no check declared in the manifest): it cannot be verified (unknown, not rejected).",
  "dependency.detail.pythonFoundOne":
    (p: { minimum: string; versions: string; paths: string }) =>
      `Python ${p.minimum} or later was found on this computer (version ${p.versions}) at: ${p.paths}.`,
  "dependency.detail.pythonFoundSeveral":
    (p: { minimum: string; versions: string; paths: string }) =>
      `Python ${p.minimum} or later was found on this computer (versions ${p.versions}) at: ${p.paths}.`,
  "dependency.detail.pythonMissing":
    (p: { minimum: string }) =>
      `Python ${p.minimum} or later was not found on this computer: the system PATH and the known installation directories were searched (no candidates).`,
  "dependency.detail.pythonUnknown":
    (p: { count: number; minimum: string }, f: BackendFormat) =>
      `${f.raw(p.count)} interpreter(s) were found on this computer, but at least one has no file evidence of its version: it cannot be ruled out that it meets ${p.minimum} (unknown, not rejected).`,
  "dependency.detail.pythonTooOld":
    (p: { found: readonly string[]; minimum: string }) =>
      `The interpreters found on this computer (${p.found.join("; ")}) do not reach the minimum ${p.minimum}.`,
  "dependency.detail.venvNotYet": "The installation has no .venv prepared yet.",
  "dependency.detail.venvWillBePrepared": "The app will prepare the installation's .venv when installing.",
  "dependency.detail.venvMissing":
    (p: { expected: string }) =>
      `No .venv was found in the installation (expected at ${p.expected}): it is missing.`,
  "dependency.detail.venvMissingPreparable":
    (p: { expected: string }) =>
      `The installation has no .venv (expected at ${p.expected}): the app will prepare it when installing.`,
  "dependency.detail.venvIncomplete":
    (p: { venv: string }) =>
      `The installation's .venv is incomplete (no valid preparation marker in ${p.venv}): the app deletes it and rebuilds it when preparing.`,
  "dependency.detail.venvVersionUnreadable":
    (p: { venv: string }) =>
      `The .venv exists (${p.venv}) but its version could not be read (no readable pyvenv.cfg): unknown, not rejected.`,
  "dependency.detail.venvNotComparable":
    (p: { version: string; minimum: string }) =>
      `The .venv's version (${p.version}) cannot be parsed: it cannot be compared with the minimum ${p.minimum}.`,
  "dependency.detail.venvTooOld":
    (p: { version: string; minimum: string }) =>
      `The installation's .venv uses Python ${p.version}, but ${p.minimum} or later is required.`,
  "dependency.detail.venvBroken":
    (p: { version: string; expected: string }) =>
      `The .venv exists (Python ${p.version} according to pyvenv.cfg) but its interpreter was not found (${p.expected}): the venv is broken.`,
  "dependency.detail.venvReady":
    (p: { version: string; minimum: string; venv: string; python: string }) =>
      `The installation's .venv uses Python ${p.version} (meets ${p.minimum} or later) at ${p.venv}; interpreter: ${p.python}.`,
  "dependency.detail.pinnedNotYet": "The installation's pinned requirements are not installed yet.",
  "dependency.detail.pinnedWillBeInstalled": "The app will install the installation's pinned requirements when installing.",
  "dependency.detail.requirementsUnreadable":
    "requirements.txt was not found or could not be read in the installation: it cannot be verified (unknown, not rejected).",
  "dependency.detail.pinnedNotPrepared":
    (p: { file: string }) =>
      `The installation's pinned requirements have not been prepared yet (${p.file}): the app will install them when preparing the installation.`,
  "dependency.item.mismatch":
    (p: { name: string; pinned: string; installed: string }) =>
      `${p.name} is pinned to ${p.pinned} but version ${p.installed} is installed`,
  "dependency.item.notComparable":
    (p: { name: string; installed: string; pinned: string }) =>
      `${p.name} is at version ${p.installed} (cannot be parsed to compare with ${p.pinned})`,
  "dependency.item.unpinned":
    (p: { name: string }) =>
      `${p.name} (no pinned version)`,
  "dependency.item.unpinnedPresent":
    (p: { name: string; installed: string }) =>
      `${p.name} is present at version ${p.installed} (the line pins no exact version: version not checked)`,
  "dependency.detail.partPresentUnverified":
    (p: { items: string }) =>
      `present with an unchecked version: ${p.items}`,
  "dependency.detail.partNotVerifiable":
    (p: { items: string }) =>
      `lines that cannot be checked: ${p.items}`,
  "dependency.detail.notVerifiable":
    (p: { parts: readonly string[]; file: string }) =>
      `${p.parts.join("; ")} in ${p.file}: “met” cannot be claimed about what cannot be checked.`,
  "dependency.detail.noPackages":
    (p: { file: string }) =>
      `${p.file} has no package lines to check: nothing to verify.`,
  "dependency.detail.pinnedPresent":
    (p: { count: number; file: string }, f: BackendFormat) =>
      `The ${f.raw(p.count)} pinned dependencies of ${p.file} are present in the venv at their pinned version.`,
  "dependency.detail.osUnknown": "The OS of this computer is unknown: the library check cannot be evaluated.",
  "dependency.detail.otherOs":
    (p: { os: string; machine: string }) =>
      `The check is declared for ${p.os} and this computer is ${p.machine}: it cannot be evaluated.`,
  "dependency.item.library":
    (p: { file: string; directory: string }) =>
      `${p.file} in ${p.directory}`,
  "dependency.detail.librariesFound":
    (p: { items: readonly string[] }) =>
      `Libraries found: ${p.items.join("; ")}.`,
  "dependency.note.skipped":
    (p: { path: string; reason: string }) =>
      `“${p.path}” was skipped: ${p.reason}.`,
  "dependency.note.notChecked":
    (p: { path: string; error: string }) =>
      `“${p.path}” could not be checked: ${p.error}.`,
  "dependency.note.notAFile":
    (p: { path: string }) =>
      `“${p.path}” is not a file.`,
  "dependency.note.tooLarge":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `“${p.path}” exceeds the limit of ${f.raw(p.limit)} bytes: it is not read (declared bound).`,
  "dependency.note.notRead":
    (p: { path: string; error: string }) =>
      `“${p.path}” could not be read: ${p.error}.`,
  "dependency.note.directorySkipped":
    (p: { path: string; reason: string }) =>
      `The search directory “${p.path}” was skipped: ${p.reason}.`,
  "dependency.note.directoryMissing":
    (p: { path: string }) =>
      `The search directory “${p.path}” does not exist (common in the PATH): for information, not a failure.`,
  "dependency.note.directoryNotRead":
    (p: { path: string; error: string }) =>
      `The search directory “${p.path}” could not be read: ${p.error}.`,
  "dependency.note.directoryCapped":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `The search directory “${p.path}” exceeded ${f.raw(p.limit)} entries: only the first ones were reviewed (alphabetical order).`,
  "dependency.note.reparsePoint":
    (p: { path: string }) =>
      `“${p.path}” was skipped: it is a reparse point (link or junction).`,
  "dependency.note.tooOld":
    (p: { path: string; version: string; minimum: string }) =>
      `“${p.path}” is version ${p.version}, and the engine needs ${p.minimum} or later.`,
  "dependency.note.pyvenvNotRead":
    (p: { venv: string }) =>
      `pyvenv.cfg of the .venv (${p.venv}) could not be read: its version is unknown.`,
  "dependency.note.sitePackagesMissing":
    (p: { venv: string }) =>
      `The site-packages of the .venv (${p.venv}) was not found: the installed packages cannot be listed.`,
  "dependency.note.sitePackagesSkipped":
    (p: { path: string; reason: string }) =>
      `The site-packages “${p.path}” was skipped: ${p.reason}.`,
  "dependency.note.sitePackagesNotRead":
    (p: { path: string; error: string }) =>
      `The site-packages “${p.path}” could not be read: ${p.error}.`,
  "dependency.note.sitePackagesCapped":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `The site-packages “${p.path}” exceeded ${f.raw(p.limit)} entries: the package list may be incomplete.`,
  "dependency.error.tooMany":
    (p: { limit: number }, f: BackendFormat) =>
      `The check accepts up to ${f.raw(p.limit)} installations per call.`,
  "dependency.error.failed":
    (p: { error: string }) =>
      `The dependency check could not be completed: ${p.error}`,
  "dependency.note.emptyPath": "The requested path is empty: it could not be evaluated.",
  "dependency.note.outsideScope":
    (p: { path: string; reason: string }) =>
      `The path “${p.path}” is outside the authorised scope: ${p.reason}.`,
  "dependency.note.unknownExecutable":
    (p: { name: string }) =>
      `The executable name “${p.name}” does not match any engine built into the registry: it is not evaluated.`,
  "dependency.note.noManifest":
    (p: { engine: string }) =>
      `The “${p.engine}” engine has no manifest: its dependencies cannot be checked.`,
  "dependency.note.invalidManifest":
    (p: { engine: string; error: string }) =>
      `The manifest of the “${p.engine}” engine is invalid: ${p.error}.`,

  // ── engines/discovery.rs ──
  "discovery.warning.receiptInvalidEngine":
    (p: { path: string }) =>
      `The receipt “${p.path}” refers to an engine that is not a valid registry identifier: it is not reported as an installation.`,
  "discovery.warning.receiptNotInstallable":
    (p: { path: string }) =>
      `The receipt “${p.path}” refers to an engine that the registry does not announce as installable: it is not reported as an installation.`,
  "discovery.warning.installationOutsideScope":
    (p: { path: string; reason: string }) =>
      `The executable “${p.path}” of an app installation is outside the authorised scope (${p.reason}): it is not reported.`,
  "discovery.warning.profileOutsideScope":
    (p: { path: string; reason: string }) =>
      `The path “${p.path}” of a saved profile is outside the authorised scope of the discovery (${p.reason}): it was not queried (it is not checked).`,
  "discovery.warning.profileNotAnEngine":
    (p: { path: string }) =>
      `The path “${p.path}” of a saved profile does not match an executable of any built-in engine; it is not reported as an installation.`,
  "discovery.warning.folderOutsideScope":
    (p: { path: string; reason: string }) =>
      `The folder “${p.path}” is outside the authorised scope of the discovery (${p.reason}): it was not scanned.`,
  "discovery.warning.directoryNotRead":
    (p: { path: string; error: string }) =>
      `The directory “${p.path}” could not be read: ${p.error}. The rest of the search continues.`,
  "discovery.warning.executableLink":
    (p: { path: string }) =>
      `The executable “${p.path}” is a reparse point (link or junction) and would fall outside the authorised scope; it was skipped.`,
  "discovery.warning.scanLimit":
    (p: { path: string }) =>
      `The search in “${p.path}” reached its limits (depth, directories or entries); some content may remain unexamined.`,
  "discovery.warning.notSimpleFile":
    (p: { path: string }) =>
      `“${p.path}” is not a plain local file and is outside the authorised scope; it was skipped.`,
  "discovery.warning.fileNotChecked":
    (p: { path: string; error: string }) =>
      `“${p.path}” could not be checked: ${p.error}. The rest of the search continues.`,
  "discovery.warning.userFolderEmpty": "A custom folder with no path was ignored.",
  "discovery.warning.userFolderRelative":
    (p: { path: string }) =>
      `The custom folder “${p.path}” is not an absolute path; it was ignored.`,
  "discovery.warning.userFolderNetwork":
    (p: { path: string }) =>
      `The custom folder “${p.path}” is a network resource; the discovery does not scan network resources.`,
  "discovery.warning.userFolderCapped":
    (p: { limit: number }, f: BackendFormat) =>
      `Only the first ${f.raw(p.limit)} custom folders of this search were accepted.`,
  "discovery.warning.profilesUnavailable":
    (p: { error: string }) =>
      `The saved profiles could not be read (${p.error}); only the other sources were consulted.`,
  "discovery.warning.pathCapped":
    (p: { limit: number }, f: BackendFormat) =>
      `The PATH has more than ${f.raw(p.limit)} entries; only the first ones were processed.`,
  "discovery.error.failed":
    (p: { error: string }) =>
      `The discovery of installations could not be completed: ${p.error}`,

  // ── engines/download.rs ──
  "download.error.unreachable":
    "The official download source could not be reached. Check your Internet connection and try again.",
  "download.error.timeout":
    "The download exceeded the maximum connection or read time. It may be the connection or the package size; try again.",
  "download.error.httpStatus":
    (p: { code: number }, f: BackendFormat) =>
      `The official download source answered with an HTTP ${f.raw(p.code)} error.`,
  "download.error.rateLimited":
    "The official source has reached its request limit. Wait a while before trying again.",
  "download.error.redirect":
    "The download was redirected more times than allowed or without a destination. This layer does not follow redirects freely, so it was rejected.",
  "download.error.redirectRejected":
    (p: { reason: string }) =>
      `The redirect destination is not authorised: ${p.reason}.`,
  "download.error.tooLarge":
    "The downloaded package exceeds the maximum size allowed (the size published by the official source, or the absolute cap of 2 GiB). It was discarded to protect the application.",
  "download.error.cancelled":
    "The download was cancelled. Nothing was installed and the preparation was cleaned up.",
  "download.error.sourceRejected":
    (p: { reason: string }) =>
      `The download URL is not an authorised destination: ${p.reason}.`,
  "download.error.digestMismatch":
    (p: { expected: string; computed: string }) =>
      `The downloaded package does NOT match the SHA-256 digest published by the official source (expected ${p.expected}, computed ${p.computed}). It was discarded entirely: nothing was installed.`,
  "download.error.io":
    (p: { reason: string }) =>
      `The downloaded package could not be written to disk: ${p.reason}.`,
  "download.error.other": "The package download could not be completed. Try again.",
  "source.policy.tagSegment":
    (p: { tag: string }) =>
      `the tag “${p.tag}” does not meet the URL segment policy`,
  "source.policy.packageSegment":
    (p: { name: string }) =>
      `the package name “${p.name}” does not meet the URL segment policy`,
  "source.policy.urlNotParsable": "the URL cannot be parsed",
  "source.policy.notDownloadHost":
    (p: { host: string }) =>
      `the host “${p.host}” is not the authorised official download source`,
  "source.policy.notReleaseDownload":
    (p: { path: string }) =>
      `the path “${p.path}” is not a releases download`,
  "source.policy.invalidDestination":
    (p: { location: string }) =>
      `the destination “${p.location}” is not a valid URL`,
  "source.policy.notCdn":
    (p: { host: string }) =>
      `the host “${p.host}” is not an authorised download CDN`,

  // ── engines/error.rs ──
  "engine.error.invalidPort":
    (p: { port: string }) =>
      `Port “${p.port}” is not valid. Use a number between 1024 and 65535.`,
  "engine.error.unreachable":
    "No engine was found on that port. Check that the engine is running and that the port is the right one.",
  "engine.error.timeout": "The engine did not answer in time. It may be starting or very busy; try again.",
  "engine.error.redirect":
    "The server returned a redirect. A local API should not redirect, so the answer was rejected.",
  "engine.error.tooLarge":
    "The server's answer is too large to be processed safely. It was discarded to protect the application.",
  "engine.error.httpStatus":
    (p: { code: number }, f: BackendFormat) =>
      `The engine's API answered with an HTTP ${f.raw(p.code)} error.`,
  "engine.error.invalidJson":
    "The engine's API returned data that is not valid JSON. The server could be faulty or not be the expected API.",
  "engine.error.badStructure":
    "The API answered, but with an unexpected structure: it does not look like a list of models. That service may not be Basalt.",
  "engine.error.other": "The communication with the engine could not be completed. Try again.",

  // ── engines/extract.rs ──
  "extract.error.unsafePath":
    (p: { entry: string }) =>
      `The package contains an entry with an unsafe path (“${p.entry}”): the paths of an installed archive must be relative and safe. It was rejected.`,
  "extract.error.notRegular":
    (p: { entry: string }) =>
      `The package contains an entry that is neither a regular file nor a directory (“${p.entry}”): links and devices are not allowed in an installation. It was rejected.`,
  "extract.error.encrypted":
    (p: { entry: string }) =>
      `The package contains an encrypted entry (“${p.entry}”): encrypted entries are not allowed. It was rejected.`,
  "extract.error.tooLarge":
    (p: { reason: string }) =>
      `The package exceeds an extraction limit (${p.reason}). It was discarded to protect the application.`,
  "extract.error.cancelled":
    "The extraction was cancelled. Nothing was installed and the preparation was cleaned up.",
  "extract.error.invalidArchive":
    (p: { reason: string }) =>
      `The package is not a valid or readable archive: ${p.reason}.`,
  "extract.error.io":
    (p: { reason: string }) =>
      `The extracted package could not be written: ${p.reason}.`,
  "extract.reason.emptyComponent": "empty or reserved component (“.”/“..”)",
  "extract.reason.componentLength":
    (p: { limit: number }, f: BackendFormat) =>
      `a path component exceeds ${f.raw(p.limit)} characters`,
  "extract.reason.reservedCharacters":
    (p: { component: string }) =>
      `the component “${p.component}” contains reserved characters`,
  "extract.reason.depth":
    (p: { limit: number }, f: BackendFormat) =>
      `the depth of a path exceeds ${f.raw(p.limit)} components`,
  "extract.reason.noComponents": "the entry has no path components",
  "extract.reason.missing": (p: { path: string }) => `it does not bring “${p.path}”, which is needed`,
  "extract.reason.repeated": (p: { path: string }) =>
    `two things with the same name: ${p.path}`,
  "project.error.wholeDrive": "A whole drive cannot be opened: choose the project folder.",
  "project.error.windows": "The Windows folder cannot be opened.",
  "project.error.wholeUser": "A whole user folder cannot be opened: saved passwords live there. Choose the project folder.",
  "project.error.appData": "AppData cannot be opened: programs keep your passwords and sessions there.",
  "project.error.credentials": "A folder of keys or of version control cannot be opened. Choose the project folder.",
  "project.error.network": "Network folders cannot be opened: copy the project to this PC.",
  "project.error.missing": "The folder is no longer where it was.",
  "project.error.missingZip": "The .zip is no longer where it was.",
  "project.error.notFolder": "That is not a folder.",
  "project.error.unreadable": "Windows does not allow reading that folder.",
  "project.error.badZip": (p: { reason: string }) =>
    `This .zip cannot be opened: ${p.reason}`,
  "project.zip.unsafePath": "This .zip has files whose paths leave its folder. That is what a malicious one would do: it was not opened.",
  "project.zip.link": "This .zip has links to other places: it was not opened.",
  "project.zip.encrypted": "This .zip has a password: open it yourself and choose the folder.",
  "project.zip.tooMany": (p: { limit: number }, f: BackendFormat) =>
    `This .zip has more than ${f.count(p.limit)} files: open it yourself and choose the folder.`,
  "project.zip.tooBig": (p: { mb: number }, f: BackendFormat) =>
    `What is inside this .zip is over ${f.raw(p.mb)} MB: it was not opened. If it is yours, open it yourself and choose the folder.`,
  "project.zip.broken": "This file is damaged or is not a .zip.",
  "project.zip.network": "A .zip on the network cannot be opened: copy it to this PC.",
  "project.zip.cloud": "This .zip is only in the cloud: download it first.",
  "project.zip.unreadable": "Windows does not allow this .zip to be read.",
  "project.error.notOpen": "That project is not open.",
  // Attached files (T13)
  "attachment.problem.unknown": (p: { name: string }) =>
    `“${p.name}” is not a type of file ForJalAI can read.`,
  "attachment.problem.password": (p: { name: string }) =>
    `“${p.name}” has a password. Open it, save it without one and attach that copy.`,
  "attachment.problem.tooOld": (p: { name: string }) =>
    `“${p.name}” comes from Word 95 or earlier. Open it, save it as .docx and attach that one.`,
  "attachment.problem.damaged": (p: { name: string }) =>
    `“${p.name}” is damaged or incomplete and could not be read.`,
  "attachment.problem.empty": (p: { name: string }) =>
    `There is nothing written in “${p.name}” that can be read.`,
  "attachment.problem.noReader": (p: { name: string }) =>
    `“${p.name}” is a picture, and this Windows is missing its text reader. It is added with your language, in Settings › Time & language › Language & region.`,
  "attachment.problem.tooBig": (p: { name: string }) =>
    `“${p.name}” is too large. Attach only the part you need.`,
  "attachment.problem.nested": (p: { name: string }) =>
    `“${p.name}” is a .zip inside another one. Take it out and attach it separately.`,
  "attachment.problem.picture": (p: { name: string }) =>
    `“${p.name}” is an image. Take it out and attach it on its own.`,
  "attachment.problem.tooSlow": (p: { name: string }) =>
    `Reading “${p.name}” was taking too long and was abandoned.`,
  "attachment.problem.stopped": (p: { name: string }) =>
    `Stopped reading “${p.name}”.`,
  "attachment.problem.notStarted": (p: { name: string }) =>
    `“${p.name}” could not be read: the file reader does not start. Close ForJalAI, open it again and try once more.`,
  "attachment.problem.notSaved": (p: { name: string }) =>
    `What was read from “${p.name}” could not be saved. Check whether there is room left on the disk.`,
  "project.error.badName": "That name is not valid for a Windows folder. Try another one.",
  "project.error.unavailable": (p: { code: string }) =>
    `Projects cannot be used right now (${p.code}).`,
  "project.error.failed": (p: { error: string }) =>
    `It could not be opened: ${p.error}`,
  "project.refusal.notFound": "It is no longer there.",
  "project.refusal.link": "It is a link to somewhere else: it is not followed.",
  "project.refusal.cloud": "It is only in the cloud.",
  "project.refusal.denied": "Windows does not allow reading it.",
  "project.refusal.inUse": "Another program is using it.",
  "project.refusal.unreadable": "It could not be read.",
  "change.refused.missing": "The file is no longer there.",
  "change.refused.link": "It is now a link to somewhere else: nothing was written.",
  "change.refused.hidden": "It is hidden. Show it in “Files” to be able to change it.",
  "change.refused.cloud": "It is only in the cloud: download it first.",
  "change.refused.inUse": "Another program is using it. Close it and try again.",
  "change.refused.denied": "Windows does not allow writing there.",
  "change.refused.tooBig": "The file would be over 1 MB.",
  "change.refused.unreadable": "The file could not be read, so it was left alone.",
  "change.refused.changed": "The file changed after this was applied, so it is not undone: what is new would be lost.",
  "change.refused.exists": "There is already a file with that name: it was left alone.",
  "change.refused.readOnly": "The file is read-only.",
  "change.refused.linked": "The file has more than one name on the disk (hard links): change it yourself.",
  "change.refused.noSpace": "There is no room left on the disk. Nothing was changed.",
  "change.refused.badName": "Windows does not allow that name, or the path is too long.",
  "change.refused.unfit": "The file has changed and this change no longer fits. Ask the model again.",
  "change.refused.encoding": "The file is saved with an old encoding that does not allow one of those letters.",
  "change.refused.noCopy": "The copy of what was there is gone: they are kept for 30 days. It cannot be undone.",
  "change.refused.zip": "A .zip is not changed: save the project in a folder first.",
  "change.error.gone": "That change is no longer saved.",
  "change.error.copy": (p: { error: string }) =>
    `A copy of the file could not be saved first, so it was left alone: ${p.error}`,
  "skill.error.file": (p: { path: string }) => `One of its files cannot be read: ${p.path}`,
  "skill.error.unreadable": "It could not be read.",
  "skill.error.tooMuch": (p: { files: number; mb: number; each: number }, f: BackendFormat) =>
    `It is too big for a skill: up to ${f.count(p.files)} files, ${f.raw(p.each)} MB each and ${f.raw(p.mb)} MB in total.`,
  "skill.error.noMain": "It has no SKILL.md file.",
  "skill.error.noHeader":
    "Its SKILL.md has no header: it has to start with a line “---”, its name, when to use it and another line “---”.",
  "skill.error.noDescription": "It does not say when to use it, and without that the model would not know when to load it.",
  "skill.error.noName": "No usable name comes out of its own: it needs letters or numbers.",
  "skill.error.gone": "It is no longer there. Look again.",
  "skill.error.noSpace": "There is no room left on the disk. Nothing has been saved.",
  "skill.error.save": (p: { error: string }) => `It could not be saved: ${p.error}`,
  "skill.error.badName": "That name cannot be used: only lowercase letters without accents, numbers and hyphens.",
  "skill.error.longDescription": "“When to use it” cannot be longer than 1,024 letters.",
  "skill.error.noBody": "The instructions are missing.",
  "skill.error.taken": "You already have one with that name. Give it another, or change the one you have.",
  "skill.error.notYours": "It comes from outside: change it there and ForJalAI will show you what has changed.",
  "skill.error.changed": "It changed while you were looking at it. Open it again.",
  "project.unpack.taken": "That folder already belongs to another project in the list. Choose another one.",
  "project.unpack.notEmpty": "That folder is not empty. Choose an empty one, or create a new one in the same window.",
  "project.unpack.folder": "That folder cannot be used for a project.",
  "project.unpack.failed": (p: { reason: string }) =>
    `The project could not be saved and the folder was left empty. ${p.reason}`,
  "extract.reason.forbiddenComponent":
    (p: { path: string; component: string }) =>
      `the path “${p.path}” contains a component that is not allowed (${p.component})`,
  "extract.reason.fileSize":
    (p: { limit: number }, f: BackendFormat) =>
      `a file of the package exceeds ${f.raw(p.limit)} bytes`,
  "extract.reason.totalSize":
    (p: { limit: number }, f: BackendFormat) =>
      `the total uncompressed size of the package exceeds ${f.raw(p.limit)} bytes`,
  "extract.reason.entryCount":
    (p: { count: number; limit: number }, f: BackendFormat) =>
      `the archive has ${f.raw(p.count)} entries (maximum ${f.raw(p.limit)})`,
  "extract.reason.declaredSize":
    (p: { entry: string; declared: number; limit: number }, f: BackendFormat) =>
      `the entry “${p.entry}” declares ${f.raw(p.declared)} bytes (maximum ${f.raw(p.limit)})`,
  "extract.reason.entryLimit":
    (p: { limit: number }, f: BackendFormat) =>
      `the archive has more than ${f.raw(p.limit)} entries`,
  "extract.kind.hardLink": "hard link",
  "extract.kind.symlink": "symbolic link",
  "extract.kind.charDevice": "character device",
  "extract.kind.blockDevice": "block device",
  "extract.kind.fifo": "named pipe (fifo)",
  "extract.kind.continuous": "continuous entry",
  "extract.kind.gnuSparse": "GNU sparse file",
  "extract.kind.special": "special type",
  "extract.reason.specialEntry":
    (p: { kind: string; path: string }) =>
      `${p.kind} (“${p.path}”)`,

  // ── engines/guided.rs ──
  "guided.evidence.ramExperts":
    (p: { model: string; source: string }) =>
      `RAM expert tier documented by the guide of ${p.model}: ${p.source}.`,
  "guided.evidence.ramNoExperts": "Family with no documented RAM expert tier.",
  "guided.evidence.ramResident":
    (p: { cells: number }, f: BackendFormat) =>
      `Documented KV split (§kv-resident): “Keep N cells of KV in VRAM and the rest in pinned RAM” (minimum ${f.count(p.cells)} cells for this family).`,
  "guided.evidence.ramResidentNoMinimum":
    "Documented KV split (§kv-resident): “Keep N cells of KV in VRAM and the rest in pinned RAM” (no documented minimum for this family).",
  "guided.evidence.ramNgram":
    "The n-gram table is pinned in RAM because the disk is mechanical (the documentation requires it: “A rotational disk needs ram”); its size read from the header is a fact of the computer.",
  "guided.evidence.ram":
    (p: { notes: readonly string[] }) =>
      `docs/configuration/index.md §Expert cache and memory (\`ram-reserve-mib\` 2048), §Conversation cache (\`checkpoint-pool-mib\` 4096) and docs/running.md §Memory floors. ${p.notes.join(" ")}`,
  "guided.evidence.disk":
    (p: { source: string }) =>
      `Documented disk reads: ${p.source}. Free space of the volume: fact of the computer (sysinfo). Certainty of the level: FACT OF THE COMPUTER (the figure is the free space of the volume).`,
  "guided.evidence.diskNgram":
    (p: { source: string; bytes: number }, f: BackendFormat) =>
      `Documented disk reads: ${p.source}. Free space of the volume: fact of the computer (sysinfo). Size of the n-gram table: fact of the computer (${f.count(p.bytes)} bytes read from the header). Certainty of the level: FACT OF THE COMPUTER (the figure is the free space of the volume).`,
  "guided.evidence.vramSections":
    (p: { source: string }) =>
      `Section sizes: FACT of the computer (section table of the \`.basalt\` file header, documented format read read-only; the SHA is never calculated). Roles by section: documentation of the family (${p.source}). Reserves: docs/configuration/index.md §Expert cache and memory (\`expert-cache auto\`, \`vram-reserve-mib\` 700 on Flash-Next) and docs/configuration/gpus.md §Two 16 GB cards (\`peer-reserve-mib\` 600). The split is a declared ESTIMATE.`,
  "guided.evidence.vramByFile":
    "docs/configuration/index.md §Expert cache and memory (`expert-cache auto`, `vram-reserve-mib` 700 on Flash-Next) and docs/configuration/gpus.md §Two 16 GB cards (`peer-reserve-mib` 600). Weights ≈ size of the file (estimate).",
  "guided.evidence.diskNotRead":
    "The documentation of this family documents no disk reads during the service. Free space of the volume: fact of the computer (sysinfo). Certainty of the level: FACT OF THE COMPUTER (the figure is the free space of the volume).",
  "guided.evidence.name": "Decision of the app about the profile store (unique names on creation).",
  "guided.evidence.exePath":
    "Installation chosen by the user; existence and type of the file: fact of the computer (read-only metadata read). Package structure verified by the discovery (T1.2) and the dependency check (T1.4C).",
  "guided.evidence.pythonPath":
    "Autodetection next to the installation (config.rs) and existence of the interpreter: fact of the computer (read-only metadata read). Design of the preparation (T1.5B); docs/platforms.md of the package: “Python 3.12+ with the requirements in a .venv at the archive's top directory, which bin/basalt serve uses when it is there”.",
  "guided.evidence.modelPath":
    "File chosen by the user (safe dialog or read-only discovery); existence, size and header: facts of the computer (bounded read-only read).",
  "guided.evidence.gpu":
    "docs/configuration/gpus.md: gpu accepts “0”, “0,1” or “all”, numbered as in nvidia-smi, the first one is the main one. Selection by facts of the computer (T1.4B) and accelerator requirements of the manifest (T1.4A/B).",
  "guided.evidence.gpuMode":
    "docs/configuration/gpus.md §Modes and §Two 16 GB cards; docs/models/qwen4-35b-a3b.md §Memory and cards (peer up to 4 cards, split up to 8, neither measured on this model).",
  "guided.evidence.port":
    "TCP table of the kernel (GetTcpTable2, read-only); docs/configuration/index.md §Server (port default 8080).",
  "guided.evidence.contextFamily":
    (p: { source: string; contextSource: string; version: string }) =>
      `${p.source}; ${p.contextSource}. Table embedded in engines/model_families.rs (version ${p.version}).`,
  "guided.evidence.contextDefault":
    "docs/configuration/index.md §Context and KV cache (“8,192 context”, default); docs/models/index.md (§Context: “default 8,192” for every model).",
  "guided.evidence.kvFamily":
    (p: { source: string }) =>
      `${p.source}; docs/configuration/index.md §Context and KV cache (default and values per model).`,
  "guided.evidence.kvDefault":
    "docs/configuration/index.md §Context and KV cache (values and defaults per model); docs/models/index.md (§--kv).",
  "guided.evidence.kvResidentFamily":
    "docs/configuration/index.md §Context and KV cache (§kv-resident: “min 20,480” or 0; default 0); docs/models/qwen38-flash-next.md §Memory (elastic KV: “not with --kv-resident or --vram-elastic”).",
  "guided.evidence.kvResident":
    "docs/configuration/index.md §Context and KV cache (§kv-resident: “min 20,480” or 0; default 0).",
  "guided.evidence.expertCache":
    "docs/configuration/index.md §Expert cache and memory (§expert-cache: “auto takes what fits after weights, session and reserve”).",
  "guided.evidence.vramReserve":
    "docs/configuration/index.md §Expert cache and memory (§vram-reserve-mib: “700 on Flash-Next”); docs/running.md §Memory floors (the floor is raised, not rejected).",
  "guided.evidence.ramReserve":
    "docs/configuration/index.md §Expert cache and memory (§ram-reserve-mib: default 2048) and docs/running.md §Memory floors.",
  "guided.evidence.peerReserve":
    "docs/configuration/gpus.md §Two 16 GB cards (“peer-reserve-mib (default 600 MiB, at least 128)”).",
  "guided.evidence.residentExperts":
    "docs/configuration/index.md §Automatic settings (“When left out, the engine picks ... resident (resident-budget-gib)”).",
  "guided.evidence.parallel":
    "docs/changelog/0.7.2.md (“--max-running defaults to 1 on every model”) and docs/running.md §Concurrent requests.",
  "guided.evidence.slotFullContext":
    "docs/changelog/0.6.0.md (“--slot-full-context and the per-slot split are gone”).",
  "guided.evidence.fit":
    "Size of the model file (metadata read) + VRAM/RAM of the system facts (T1.4B) + proposed reserves. Declared estimate: no figure is a measurement.",
  "guided.evidence.familyTable":
    (p: { source: string; version: string }) =>
      `${p.source}; table embedded and versioned in engines/model_families.rs (version ${p.version}).`,
  "guided.evidence.pleIo":
    "docs/configuration/index.md §Expert cache and memory (§ple-io: Qwen4-35B-A3B, DeepSeek and Hy4-flash; “A rotational disk needs ram”); disk type: fact of the computer (sysinfo).",
  "guided.error.exeMissing":
    (p: { path: string }) =>
      `The path to the executable “${p.path}” does not exist on this computer.`,
  "guided.error.notFile":
    (p: { path: string }) =>
      `The path “${p.path}” is not a file.`,
  "guided.error.modelMissing":
    (p: { path: string }) =>
      `The path to the model “${p.path}” does not exist on this computer.`,
  "guided.error.noReport": "The check of the installation returned no report.",
  "guided.error.exeNotRecognized":
    (p: { path: string }) =>
      `The executable “${p.path}” does not correspond to any engine integrated in the registry: no configuration can be proposed.`,
  "guided.error.noFreePort":
    "No free port was found in the range checked (8080-8180): close other processes that are listening or try again.",
  "guided.error.modelsScanFailed":
    (p: { error: string }) =>
      `The discovery of models could not be completed: ${p.error}`,
  "guided.error.suggestFailed":
    (p: { error: string }) =>
      `The guided suggestion could not be completed: ${p.error}`,

  // ── engines/install.rs ──
  "common.bytes.gib":
    (p: { gib: number; bytes: number }, f: BackendFormat) =>
      `${f.fixed1(p.gib)} GiB (${f.raw(p.bytes)} bytes)`,
  "common.bytes.mib":
    (p: { mib: number; bytes: number }, f: BackendFormat) =>
      `${f.fixed0(p.mib)} MiB (${f.raw(p.bytes)} bytes)`,
  "install.contents.empty": "The extracted payload was empty.",
  "install.item.name":
    (p: { name: string }) =>
      `“${p.name}”`,
  "install.contents.found":
    (p: { names: readonly string[]; hidden: number }, f: BackendFormat) =>
      `Top-level contents found: ${and(p.names)}${p.hidden > 0 ? ` (+${f.raw(p.hidden)} more)` : ""}.`,
  "install.contents.extracted":
    (p: { names: readonly string[]; hidden: number }, f: BackendFormat) =>
      `Top-level contents extracted before the failure: ${and(p.names)}${p.hidden > 0 ? ` (+${f.raw(p.hidden)} more)` : ""}.`,
  "install.blocker.list":
    (p: { items: readonly string[] }) =>
      `${p.items.join("; ")}.`,
  "install.error.invalidVersion":
    "The requested version is not valid as an installation folder: use only letters, numbers, “.” and “-”, starting and ending with a letter or number.",
  "install.error.unknownEngine":
    (p: { id: string }) =>
      `The engine registry knows no engine with the identifier “${p.id}”.`,
  "install.error.releaseNotFound":
    (p: { version: string }) =>
      `The stored catalog has no version “${p.version}” of this engine: check the catalog first (the installation uses what is stored, never a blind download).`,
  "install.error.notCompatible":
    (p: { detail: string }) =>
      `The installation cannot go ahead: the package recommended for this computer is not compatible. ${p.detail}`,
  "install.error.digestMissing":
    "The official source publishes no sha256 digest for this package: without a verifiable digest it is not installed (there is no “install without verifying” at this stage).",
  "install.error.digestInvalid":
    (p: { digest: string }) =>
      `The digest published for this package does not have the recognised form (sha256: + 64 hex characters): “${p.digest}”.`,
  "install.error.sizeMissing":
    "The official source does not publish the size of this package: without a published size the download cannot be bounded nor the disk space checked, so it is not installed (there is no “blind install”).",
  "install.error.insufficientSpace":
    (p: { detail: string }) =>
      `There is not enough space to install this package: ${p.detail}`,
  "install.error.packageMismatch":
    (p: { reason: string }) =>
      `The recommended package does not match the engine's manifest: ${p.reason}`,
  "install.error.sourceRejected":
    (p: { reason: string }) =>
      `The package's download URL could not be validated: ${p.reason}`,
  "install.error.cardNotSeen":
    "The new engine does not see your graphics card, so nothing has been changed. Restart the computer and try again. If it is still the same, update the AMD driver (AMD Software: Adrenalin Edition).",
  "install.error.alreadyInstalled":
    "There is already an installation of this version in the app's folder: it is not overwritten. Uninstall it first if you want to reinstall.",
  "install.error.inProgress":
    (p: { occupant: string }) =>
      `Another engine operation is already in progress (${p.occupant}): this app installs or prepares one engine at a time. Wait for it to finish (or cancel it where it was started) and try again.`,
  "install.error.cancelled":
    "The installation was cancelled. Nothing was installed and the preparation was cleaned up.",
  "install.error.entrypointMissing":
    (p: { entrypoint: string; contents: string }) =>
      `The extracted package does not contain the entrypoint declared by the manifest (“${p.entrypoint}”): the payload was discarded (the package does not contain what the manifest declares). ${p.contents}`,
  "install.error.entrypointCheckFailed":
    (p: { entrypoint: string; reason: string; contents: string }) =>
      `The entrypoint declared by the manifest (“${p.entrypoint}”) could not be checked: the file system answered “${p.reason}” and the bounded retries were not enough. Without a possible check it cannot be claimed that the package contains it: the payload was discarded for safety. ${p.contents}`,
  "install.error.outsideScope":
    (p: { reason: string }) =>
      `The installation folder is outside the authorised scope: ${p.reason}`,
  "install.error.storage":
    (p: { reason: string }) =>
      `The storage operation could not be completed: ${p.reason}`,
  "install.error.notFound":
    (p: { id: string }) =>
      `There is no installation made by the app with the identifier “${p.id}”.`,
  "install.error.inUse":
    (p: { detail: string }) =>
      `It cannot be uninstalled: the installation is in use. ${p.detail}`,
  "install.error.internal":
    (p: { reason: string }) =>
      `The installation could not be completed because of an internal failure: ${p.reason}`,
  "install.error.extractDiagnosed":
    (p: { error: string; contents: string }) =>
      `${p.error} ${p.contents}`,
  "install.error.feedCheckFailed":
    (p: { phrase: string; detail: string }) =>
      `The release could not be verified: ${p.phrase} Detail: ${p.detail}`,
  "install.error.feedCheckIncomplete":
    (p: { reason: string }) =>
      `The release check could not be completed: ${p.reason}. Nothing was installed.`,
  "install.reason.urlMismatch":
    (p: { published: string; expected: string }) =>
      `the published URL “${p.published}” does not match the form expected from the official source “${p.expected}”`,
  "install.reason.taskFailed":
    (p: { error: string }) =>
      `the installation could not be completed: ${p.error}`,
  "install.reason.noParent": "installation path with no parent directory",
  "install.reason.feedUrl":
    (p: { tag: string }) =>
      `the address of the update channel of the release “${p.tag}” could not be built from the official source (invalid data): the check cannot proceed and nothing was installed`,
  "install.reason.noBundledRuntime":
    "the extracted package does not bring the Terminal's declared bundled runtime (python/python.exe + strata.py): it does not have the documented form",
  "install.reason.feedNotRun":
    (p: { error: string }) =>
      `the check could not be run: ${p.error}`,
  "install.reason.feedTimeout": "the check ran out of time and was stopped",
  "install.reason.feedNoExitCode":
    (p: { detail: string }) =>
      `the check ended without a recognisable exit code: ${p.detail}`,
  "install.reason.topLevelNotChecked":
    (p: { error: string }) =>
      `the shape of the payload's top level could not be checked: ${p.error}`,
  "install.reason.wrapperNotChecked":
    (p: { error: string }) =>
      `it could not be checked whether the wrapper contains the entrypoint: ${p.error}`,
  "install.reason.stagingFolder": "a unique preparation folder could not be created",
  "install.reason.receiptNotSerialized":
    (p: { error: string }) =>
      `the receipt could not be serialised: ${p.error}`,
  "install.reason.receiptTooLarge": "the installation receipt exceeds the maximum size",
  "install.receipt.rootNotRead":
    (p: { path: string; error: string }) =>
      `The installations root “${p.path}” could not be read: ${p.error}. No installation made by the app is reported.`,
  "install.receipt.engineLimit":
    (p: { limit: number }, f: BackendFormat) =>
      `The limit of ${f.raw(p.limit)} engines of the installation scan was reached: some installations may not be listed.`,
  "install.receipt.engineNotRead":
    (p: { path: string; error: string }) =>
      `The engine directory “${p.path}” could not be read: ${p.error}. The other installations continue.`,
  "install.receipt.versionLimit":
    (p: { limit: number; path: string }, f: BackendFormat) =>
      `The limit of ${f.raw(p.limit)} versions of the installation scan was reached for “${p.path}”: some installations may not be listed.`,
  "install.receipt.receiptLimit":
    (p: { limit: number }, f: BackendFormat) =>
      `The limit of ${f.raw(p.limit)} receipts of the installation scan was reached: some installations may not be listed.`,
  "install.receipt.notQueried":
    (p: { path: string; error: string }) =>
      `The receipt “${p.path}” could not be queried: ${p.error}. The other installations continue.`,
  "install.receipt.tooLarge":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `The receipt “${p.path}” exceeds the maximum size (${f.raw(p.limit)} bytes): it is skipped.`,
  "install.receipt.notRead":
    (p: { path: string; error: string }) =>
      `The receipt “${p.path}” could not be read: ${p.error}. The other installations continue.`,
  "install.receipt.invalid":
    (p: { path: string; reason: string }) =>
      `The receipt “${p.path}” is invalid: ${p.reason} It is skipped (no action is taken on a corrupted receipt).`,
  "install.receipt.schemaMismatch":
    (p: { error: string }) =>
      `it does not follow the expected schema (${p.error})`,
  "install.receipt.schemaVersion":
    (p: { found: number; supported: number }, f: BackendFormat) =>
      `its schema is “${f.raw(p.found)}” and this app only understands “${f.raw(p.supported)}”`,
  "install.receipt.versionInvalid":
    (p: { version: string }) =>
      `its version “${p.version}” is not valid as an installation folder`,
  "install.receipt.engineInvalid":
    (p: { engine: string }) =>
      `its engine “${p.engine}” is not a valid registry identifier`,
  "install.receipt.idInvalid": "its installation identifier does not meet the identifier policy",
  "install.receipt.locationMismatch":
    (p: { path: string; expected: string }) =>
      `its path “${p.path}” does not match its location “${p.expected}”`,
  "install.receipt.entrypointInvalid": "its entrypoint is not a safe relative path",
  "install.blocker.supervisorExecutable": "the engine manager is running an executable from this folder",
  "install.blocker.profile":
    (p: { name: string; id: string }) =>
      `the saved profile “${p.name}” (id: ${p.id}) points to this folder`,
  "install.reason.receiptPathMismatch":
    (p: { path: string; expected: string }) =>
      `the receipt path “${p.path}” does not match its structural location “${p.expected}”: nothing is touched`,
  "install.reason.notMovedToTrash":
    (p: { path: string; error: string }) =>
      `the installation could not be moved to the trash “${p.path}”: ${p.error}`,
  "install.reason.notDeletedFromTrash":
    (p: { path: string; error: string }) =>
      `the installation was moved to the trash “${p.path}” but could not be deleted: ${p.error}`,
  "install.reason.spaceEstimate":
    (p: { needed: string; factor: number; size: string; free: string }, f: BackendFormat) =>
      `an estimated ${p.needed} free is needed (${f.raw(p.factor)}× the published size of ${p.size}) and there is only ${p.free} on the destination volume`,
  "install.reason.noPackageForMachine":
    "no published package of this release matches the engine's manifest for this computer",
  "install.reason.companionCollision": (p: { name: string }) =>
    `both packages contain “${p.name}” and neither is overwritten`,
  "install.reason.assetGone":
    (p: { name: string }) =>
      `the recommended asset “${p.name}” is no longer in the stored release`,
  "install.reason.packageNotDeclared":
    (p: { index: number }, f: BackendFormat) =>
      `the manifest does not declare package ${f.raw(p.index)}, which the evaluator recommended`,
  "install.reason.globMismatch":
    (p: { name: string; pattern: string }) =>
      `the asset “${p.name}” does not match the glob “${p.pattern}” of the declared package`,
  "install.reason.dataFolder":
    (p: { error: string }) =>
      `the app's local data folder could not be resolved: ${p.error}`,
  "install.reason.enginePlanned":
    (p: { engine: string }) =>
      `the “${p.engine}” engine has a planned integration: it cannot be installed yet`,
  "install.reason.engineNoSource":
    (p: { engine: string }) =>
      `the “${p.engine}” engine has no verified official source: it cannot be installed`,
  "install.reason.engineNoManifest":
    (p: { engine: string }) =>
      `the “${p.engine}” engine has no package manifest: it cannot be installed`,
  "install.reason.engineInvalidManifest":
    (p: { engine: string; error: string }) =>
      `the manifest of the “${p.engine}” engine is invalid: ${p.error}`,
  "install.blocker.supervisorProfileGone":
    "the engine manager is running an engine whose profile can no longer be resolved",
  "install.blocker.supervisorUnattributed": "the engine manager is running an engine that cannot be attributed to a profile",
  "install.reason.usageNotChecked":
    (p: { error: string }) =>
      `it could not be checked whether the installation is in use: the profile store could not be read (${p.error})`,
  "install.reason.uninstallFailed":
    (p: { error: string }) =>
      `the uninstallation could not be completed: ${p.error}`,
  "operation.label.otherInstall": "another engine installation",
  "prepare.reason.noExecutable":
    "the installation declares no verifiable executable: the preparation cannot be verified",
  "prepare.reason.taskFailed":
    (p: { error: string }) =>
      `the preparation could not be completed: ${p.error}`,
  "prepare.error.taskFailed":
    (p: { error: string }) =>
      `The preparation could not be completed: ${p.error}`,
  "strata.feed.unexpected": "the check ended unexpectedly",

  // ── engines/manifest.rs ──
  "manifest.basaltSource.cudaWindowsX64":
    "README.md of the official package basalt-v0.7.0-windows-x64 (Requirements section): “with an NVIDIA Blackwell GPU (compute capability 12.0)” and “CUDA 13.”; docs/platforms.md of the same package (Release archives section): “An NVIDIA driver of the R580 branch or newer. The archives are built with CUDA 13.0.2” (the R580 branch is the one that serves CUDA 13.0, that is, the driver's CUDA API 13); corroborated in the package basalt-v0.6.2-windows-x64. The documented maximum is the documented figure itself (12.0): the source documents no other compute capability for this package",
  "manifest.basaltSource.cudaLinuxX64":
    "README.md of the official package basalt-v0.7.0-windows-x64 (Requirements section): “Linux x86-64 with AVX2 ... with an NVIDIA Blackwell GPU (compute capability 12.0)” and “CUDA 13.”; docs/platforms.md of the same package (Release archives section); corroborated in the package basalt-v0.6.2-windows-x64. The documented maximum is the documented figure itself (12.0): the source documents no other compute capability for this package",
  "manifest.basaltSource.cudaLinuxArm64":
    "README.md of the official package basalt-v0.7.0-windows-x64 (Requirements section): “Or a DGX Spark or another GB10 machine: Linux Arm64 with its integrated Blackwell GPU (12.1)”; docs/platforms.md of the same package: “Arm64 with an integrated Blackwell GPU (sm_121)” and “basalt-vX.Y.Z-linux-arm64.tar.gz (the DGX Spark's, built for 12.1)”. The documented maximum is the documented figure itself (12.1): the source documents no other compute capability for this package",
  "manifest.basaltNote.windowsOs":
    "The documented requirement is “Windows 10 1903+ x64”; 1903 corresponds to build 18362 (public Microsoft data, not an invented figure: the build number is used so that the future comparison with the real OS version is numerically correct). The computer DOES report its OS version (real probe): on Windows it is reported as “10.0.{build}” because the NT kernel version is 10.0 on all of Windows 10/11 and the build is the segment that tells versions apart.",
  "manifest.basaltSource.windowsOs":
    "README.md of the official package basalt-v0.7.0-windows-x64 (Requirements section): “or Windows 10 1903+ x64”; docs/platforms.md of the same package (platform table); corroborated in the package basalt-v0.6.2-windows-x64",
  "manifest.basaltNote.linuxAvx2":
    "AVX-512 is used when present but is NOT a requirement: docs/platforms.md says “AVX2 (AVX-512 used when present)”.",
  "manifest.basaltSource.linuxAvx2":
    "README.md of the official package basalt-v0.7.0-windows-x64 (Requirements section): “Linux x86-64 with AVX2”; docs/platforms.md of the same package (platform table)",
  "manifest.basaltName.cudaLibrariesWindows":
    "CUDA 13: runtime libraries (cudart, cuBLAS) on the library path (PATH on Windows)",
  "manifest.basaltNote.cudaLibrariesWindows":
    "The official documents do NOT clarify who provides the libraries: the archives do NOT include CUDA libraries (“They hold no CUDA libraries”) and document no installer for the runtime ones. userAction provision with a note: the app only gives guidance (the user must have them on the library path, PATH on Windows).",
  "manifest.basaltSource.cudaLibrariesWindows":
    "docs/platforms.md of the official package basalt-v0.7.0-windows-x64 (Release archives section): “The CUDA 13 runtime libraries (cudart, cuBLAS) on the library path (PATH on Windows)” and “They hold no CUDA libraries and no Python environment”; README.md (Requirements section): “CUDA 13.”; corroborated in the package basalt-v0.6.2-windows-x64 (same text)",
  "manifest.basaltName.cudaLibrariesLinux": "CUDA 13: runtime libraries (cudart, cuBLAS) on the library path",
  "manifest.basaltNote.cudaLibrariesLinux":
    "The official documents do NOT clarify who provides the libraries (the archives do NOT include them): userAction provision with a note, the app only gives guidance.",
  "manifest.basaltSource.cudaLibrariesLinux":
    "docs/platforms.md of the official package basalt-v0.7.0-windows-x64 (Release archives section): “The CUDA 13 runtime libraries (cudart, cuBLAS) on the library path (PATH on Windows)” (the library path on Linux is the equivalent of LD_LIBRARY_PATH, which the checker searches); README.md (Requirements section): “CUDA 13.”; corroborated in the package basalt-v0.6.2-windows-x64",
  "manifest.basaltName.pythonBase": "Base Python 3.12+ of the computer (needed to create the installation's venv)",
  "manifest.basaltNote.pythonBase":
    "The user installs the base Python; the app only gives guidance. It is a prerequisite for the app to be able to create the venv when installing. The version is stated ONLY with file evidence (the python3XY.dll DLL next to the executable on Windows; the name python3.X on Unix): the interpreter is never run.",
  "manifest.basaltSource.pythonBase":
    "README.md of the official package basalt-v0.7.0-windows-x64 (Requirements section): “Python 3.12+”; docs/platforms.md of the same package (platform table): “CUDA, Python | 13, 3.12+” and the creation of the venv with the base Python (“python3.12 -m venv .venv” / “py -3.12 -m venv .venv”); corroborated in the package basalt-v0.6.2-windows-x64",
  "manifest.basaltName.pythonVenv":
    "Python 3.12+ in the installation's .venv (bin/basalt serve uses it when it is there)",
  "manifest.basaltNote.pythonVenv":
    "The app will be able to prepare it when installing: create the venv with the computer's base Python and install the pinned requirements. The version of the venv is read from pyvenv.cfg (file evidence); the interpreter is NEVER run.",
  "manifest.basaltSource.pythonVenv":
    "docs/platforms.md of the official package basalt-v0.7.0-windows-x64 (Release archives section): “Python 3.12+ with the requirements in a .venv at the archive's top directory, which bin/basalt serve uses when it is there”; corroborated in the package basalt-v0.6.2-windows-x64 (same text, Python 3.10+ in that version)",
  "manifest.basaltName.pythonRequirements": "Pinned dependencies of requirements.txt installed in the installation's .venv",
  "manifest.basaltNote.pythonRequirements":
    "The app will be able to prepare it when installing: install the pinned packages of requirements.txt in the venv. The lines with a pinned name (==version) are checked against the dist-info present (names normalised according to PEP 503); any other kind of line is declared “cannot be checked”, never “met”.",
  "manifest.basaltSource.pythonRequirements":
    "requirements.txt of the official package basalt-v0.7.0-windows-x64 (9 dependencies pinned with ==version); docs/platforms.md of the same package (Release archives section): “with the requirements in a .venv”; README.md (Quick start): “pip install -r requirements.txt”",
  "manifest.basaltName.glibc":
    "glibc ≥ 2.38 and libstdc++ with GLIBCXX_3.4.32 (GCC 13) in the prebuilt Linux archives",
  "manifest.basaltNote.glibc":
    "No declared check: checking glibc/GLIBCXX would require reading the symbol catalog of the system libraries, outside the scope of this phase. The requirement is declared unknown on Linux (never met nor rejected).",
  "manifest.basaltSource.glibc":
    "README.md of the official package basalt-v0.7.0-windows-x64 (Requirements section): “The prebuilt Linux archives need glibc 2.38 and a libstdc++ with GLIBCXX_3.4.32 (GCC 13's)”; docs/platforms.md of the same package (Release archives section)",
  "manifest.llamaSource.cuda13":
    ".github/workflows/release.yml of ggml-org/llama.cpp at tag b13368 (windows-cuda job, 13.5): the package only holds the GPU code and the CUDA libraries come in cudart-llama-bin-win-cuda-13.5-x64.zip (“extract next to the binaries”). ggml/src/ggml-cuda/CMakeLists.txt at the same tag: it builds native (“real”) code for 8.6, 8.9, 10.3, 12.0 and 12.1. For 7.5 and 8.0 it only carries intermediate code, which needs a driver as new as CUDA 13.5 itself: those cards get the CUDA 12 package. Driver CUDA API 13: the library series the package ships",
  "manifest.llamaSource.cuda12":
    ".github/workflows/release.yml of ggml-org/llama.cpp at tag b13368 (windows-cuda job, 12.4), with the CUDA libraries in cudart-llama-bin-win-cuda-12.4-x64.zip. ggml/src/ggml-cuda/CMakeLists.txt at the same tag: with CUDA older than 13 it builds from Maxwell (5.0) to Hopper (9.0); Blackwell (12.0) only appears from CUDA 12.8. Driver CUDA API 12: the library series the package ships",
  "manifest.llamaSource.rocm":
    ".github/workflows/release.yml of ggml-org/llama.cpp at tag b13368 (windows-rocm job, 10.0.0): it builds the CUDA code for AMD with HIP, for gfx1010 to gfx1201, and does not include hipBLAS or rocBLAS (“resolve fine via PATH and are not copied”). Without them the engine does not see the card and works with the processor: checked on an RX 6650 XT. They are AMD's own for ROCm 10.0.0 (stable.repo.amd.com), which does not publish their signature: the one pinned here is that of the files downloaded that day. Only the architectures of cards with their own memory are listed; tested, gfx1032",
  "manifest.llamaNote.windowsOs":
    "llama.cpp does not publish a table of Windows versions: the minimum comes from how it is built. It does not publish a minimum processor either; its packages carry several versions of the code and use the one the computer supports.",
  "manifest.llamaSource.windowsOs":
    "docs/build.md of ggml-org/llama.cpp at tag b13368: the program is built with “_WIN32_WINNT=0x0A00”, which is Windows 10",
  "manifest.llamaName.visualCpp": "Microsoft Visual C++ libraries (x64)",
  "manifest.llamaNote.visualCpp":
    "Checked in the CUDA 13.5 and AMD (ROCm 10.0) packages of b13368: neither includes those libraries, and the llama.cpp documentation does not mention it. Measured: with 14.30 and earlier the engine closes as it starts; with 14.40 and later it works. ForJalAI's installer brings Microsoft's own and places them next to the engine if the ones in Windows are missing or older.",
  "manifest.llamaSource.visualCpp":
    "llama-server.exe, llama.dll, ggml-base.dll and ggml-cuda.dll from llama-b13368-bin-win-cuda-13.5-x64.zip: they name MSVCP140.dll, VCRUNTIME140.dll and VCRUNTIME140_1.dll",
  "manifest.strataNote.windowsOs":
    "The documentation states “Windows 10/11” (64-bit) WITHOUT a specific build: the NT kernel version is 10.0 on all of Windows 10/11 and the computer reports it as “10.0.{build}” (same policy as the Basalt manifest, whose source did document “1903+”). No undocumented minimum build is invented: any Windows 10/11 x64 meets the documented requirement. The release's install.ps1 rejects Windows on ARM (“Strata needs an NVIDIA or AMD graphics card and has no engine for ARM processors”)",
  "manifest.strataSource.windowsOs":
    "README.md of Niko1221/Strata (Hardware table): “one-click install for Windows / Linux / Mac”; docs/INSTALL.md (What you need table): “Windows 10/11 or Linux x86-64 with an NVIDIA RTX GPU”; docs/AMD_HIP.md: “You need Windows 10 or 11 (64-bit), a supported card and a current AMD driver”; install.ps1 of release v0.2.29: rejects Windows on ARM",
  "manifest.strataNote.macOs":
    "Figure documented as is (“macOS 15 or newer”). macOS is not really validated in this task (declared in docs/ARCHITECTURE.md).",
  "manifest.strataSource.macOs":
    "docs/INSTALL.md (What you need table): “Apple Silicon Mac, macOS 15 or newer”; README.md (Hardware table): “Apple Silicon · M1 or newer”",
  "manifest.strataNote.cpuAvx2":
    "The engine dies with an illegal instruction if the CPU cannot execute them, and the documented diagnosis lists the missing flags. x64 scope: the documented diagnosis lists x86 CPU flags (AVX, AVX2, FMA, F16C) and applies to x86-64 machines (Windows and Linux x64); on ARM (macOS, Linux aarch64) the concept of x86 extension does not apply. DECLARED LIMIT: the diagnosis also documents FMA and F16C, but the catalog of CPU extensions of this phase only has “avx2” and “avx512f”: FMA/F16C are DECLARED as not checked (what is not checked is never claimed).",
  "manifest.strataSource.cpuAvx2":
    "docs/TROUBLESHOOTING.md (While installing or starting section): “exit code 0xC000001D: illegal instruction on Windows … An illegal instruction means the engine ran an instruction the CPU cannot execute; the error lists the AVX, AVX2, FMA and F16C flags the CPU lacks” (the engine requires those x86 CPU flags; without AVX2 the process dies with 0xC000001D/SIGILL)",
  "manifest.strataNote.diskWindows":
    "Documented figure = INSTALLED size of the Terminal in the signed feed of the release (control/packages platform windows-x86_64: installed_bytes). The documentation sets no other disk figure for the Terminal itself (the memory/disk minimums of docs/MODELS.md are PER MODEL, not of the Terminal; the engine and the updated Control are downloaded to Strata's data folders, outside this installation). The app also checks the space before installing (3× the published size of the archive, T1.5A). Linux x86-64 has its own documented installed figure (requirement terminal-disk-linux-x64); macOS and Linux aarch64 have NO installed figure in the feed (only the compressed size of the archive in install-manifest.txt: 43839840 / 80234932 bytes): no undocumented requirement is declared.",
  "manifest.strataSource.diskWindows":
    "signed feed strata-feed.json of release v0.2.29 (control member, platform windows-x86_64): installed_bytes 208509610, archive strata-control-0.1.78-windows-x86_64.zip of 63667055 bytes; install-manifest.txt of the same release",
  "manifest.strataNote.diskLinux":
    "Documented figure = INSTALLED size of the Terminal in the signed feed (control/packages platform linux-x86_64: installed_bytes). Linux is not really validated in this task (declared in docs/ARCHITECTURE.md).",
  "manifest.strataSource.diskLinux":
    "signed feed strata-feed.json of release v0.2.29 (control member, platform linux-x86_64): installed_bytes 340573075, archive strata-control-0.1.78-linux-x86_64.tar.gz of 96682154 bytes",
  "manifest.strataSource.cudaWindowsX64":
    "README.md of Niko1221/Strata (Hardware table): “NVIDIA GeForce RTX 20 / 30 / 40 / 50 series”; docs/OLDER_GPUS.md (Support matrix): “RTX 20 (Turing) | 7.5 | supported, the ready-made engine” and “RTX 50 / RTX PRO Blackwell card (compute capability 12.0)”; docs/INSTALL.md (What you need): “CUDA 13 packages require NVIDIA driver 580 or newer; older NVIDIA cards use CUDA 12”; signed feed strata-feed.json of release v0.2.29 (engine packages windows-x86_64 cuda-cuda12/cuda-cuda13: min_driver nvidia 576.02/580.65). The minimum (7.5) is the oldest series SUPPORTED with a ready-made engine; older cards (Maxwell/Pascal/Volta) are experimental opt-in paths (docs/OLDER_GPUS.md: “source build”, “Opt-in”), not the supported path, and are not claimed as compatible. The documented maximum (12.0) is RTX 50/Blackwell: a newer architecture stays unverified. minCudaDriverApi 12: the documented minimum driver (575.51 Linux / 576.02 Windows, CUDA 12 engine) serves CUDA API 12 and 580+ (CUDA 13) serve 13; the granularity of the schema (MAJOR version of the driver's CUDA API) does not tell 576.02 apart from a 52x driver that also serves CUDA 12: the exact minimum per card is applied by Strata's own updater (min_driver of the signed feed, verified on every engine selection). Driver figures are quoted AS the source documents them (they are NVIDIA driver numbers, not the driver's CUDA API). The figures of this accelerator are those of the NVIDIA path; AMD cards are listed apart (alsoFor, T11). Intel (SYCL): the documentation declares it, but the app does not check it and NEVER announces it as compatible",
  "manifest.strataSource.hipWindowsX64":
    "signed feed strata-feed.json of release v0.2.34 (the main engine and the one of each model shape, windows-x86_64): hip-rdna2 for gfx1030, gfx1031 and gfx1032; hip-rdna3 for gfx1100, gfx1101 and gfx1102; hip-rx9070 for gfx1200 and gfx1201. docs/AMD_HIP.md: “The engine package carries the HIP runtime, so only the AMD graphics driver must be installed”. The program is the same as with NVIDIA: `strata update` downloads the engine for the card there is separately. Checked with Inkling 2 Mini on an RX 6650 XT (gfx1032); the others, according to the documentation. The Radeons built into the processor are not offered: they have not been tested",
  "manifest.strataSource.cudaLinuxX64":
    "README.md of Niko1221/Strata (Hardware table): “NVIDIA GeForce RTX 20 / 30 / 40 / 50 series”; docs/INSTALL.md (What you need): “Windows 10/11 or Linux x86-64 with an NVIDIA RTX GPU” and “CUDA 13 packages require NVIDIA driver 580 or newer; older NVIDIA cards use CUDA 12”; signed feed strata-feed.json of release v0.2.29 (engine package linux-x86_64 cuda-cuda12: min_driver nvidia 575.51; cuda-cuda13: 580.65). SAME policy as the Windows package (same supported path: minimum 7.5 = RTX 20, maximum 12.0 = documented RTX 50/Blackwell; AMD (HIP) and Intel (SYCL) DECLARED but not verified by the app —same declaration as in the Windows package—). Linux is not really validated in this task (declared in docs/ARCHITECTURE.md)",
  "manifest.strataSource.macOsArm64":
    "README.md of Niko1221/Strata (Hardware table): “Apple Silicon · M1 or newer”; docs/INSTALL.md (What you need): “Apple Silicon Mac, macOS 15 or newer”. No accelerator figures: the documentation sets no compute capability for macOS (that concept does not exist in Metal) and none is invented; macOS is not really validated in this task (declared in docs/ARCHITECTURE.md)",

  // ── engines/model_families.rs ──
  "cite.basalt.contextNoMaximum": "docs/models/models.json (maxContext 262144; the guide sets no maximum)",
  "cite.basalt.diskQwen38":
    "docs/models/qwen38-flash-next.md §Memory and docs/running.md §Memory floors (experts that stay on the SSD)",
  "cite.basalt.diskDeepseek":
    "docs/models/deepseek41.md §Memory (Engram table read from the pack with ple-io direct; experts read from the pack)",
  "cite.basalt.diskQwen4":
    "docs/models/qwen4-35b-a3b.md §Pack (the n-gram table is most of the file and is read from the SSD with ple-io direct)",
  "cite.basalt.diskHy4":
    "docs/models/hy4-flash.md §Memory (experts read from the SSD when the RAM does not take them all; Engram table with ple-io direct)",

  // ── engines/model_knowledge.rs ──
  "cite.basalt.at":
    (p: { ref: string }) =>
      `Basalt 0.7.2, packaged documentation (read-only) ${p.ref}`,
  "cite.strata.at":
    (p: { ref: string }) =>
      `Strata docs/MODELS.md of release v0.2.29 (Niko1221/Strata, read on 2026-12-13) ${p.ref}`,
  "cite.setup.at":
    (p: { ref: string }) =>
      `Strata 0.2.29 installed, read-only code ${p.ref}`,
  "cite.hf.api":
    (p: { repo: string }) =>
      `Public Hugging Face API api/models/${p.repo} (read on 2026-12-13, without credentials)`,
  "cite.hf.apiOn":
    (p: { repo: string; date: string }) =>
      `Public Hugging Face API api/models/${p.repo} (read on ${p.date}, without credentials)`,
  "cite.gguf.contextLength":
    (p: { file: string }) =>
      `The model card does not say; it is the “context_length” in the header of the published file ${p.file}`,
  "cite.card.line":
    (p: { repo: string; commit: string; line: string; quote: string }) =>
      `Official model card huggingface.co/${p.repo} README.md @${p.commit} line ${p.line}: “${p.quote}”`,
  "cite.card.onlyTestRows":
    (p: { repo: string; commit: string; rows: string; lines: string }) =>
      `Official model card huggingface.co/${p.repo} README.md @${p.commit} only publishes test rows ${p.rows} (lines ${p.lines}), without stating it in text`,
  "cite.card.onlyTestRow":
    (p: { repo: string; commit: string; rows: string; lines: string }) =>
      `Official model card huggingface.co/${p.repo} README.md @${p.commit} only publishes test rows ${p.rows} (line ${p.lines}), without stating it in text`,
  "cite.card.toolsOnlyInTests":
    (p: { repo: string; commit: string }) =>
      `Official model card huggingface.co/${p.repo} README.md @${p.commit} only mentions tools in test rows and notes, without stating it in text`,
  "cite.card.thinkingMode":
    (p: { repo: string; commit: string }) =>
      `Official model card huggingface.co/${p.repo} README.md @${p.commit} line 210: models “evaluated in thinking mode” (the model has a thinking mode)`,
  "cite.size.officialName":
    (p: { model: string; size: string }) =>
      `official name of the model (${p.model}: “${p.size}”)`,
  "cite.basalt.toolsRow":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/index.md, row “Chat, tools, thinking”: “yes” with the model's tool syntax",
  "cite.basalt.reasoningRow":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/index.md, row “Reasoning effort”: documented reasoning levels",
  "cite.noData.noSpecialist": "No source presents it as a version specialised in code",
  "cite.app.noImagesBasalt":
    "The app does not allow it today: Basalt profiles do not pass `--vision` (default `off`: docs/configuration/index.md row “vision”; images need `--vision dynamic`, docs/running.md §Vision). The chat only sends images to llama.cpp",
  "cite.app.noImagesStrata":
    "The app does not allow it today: it downloads the Strata models with `--vision no` (decision 73 of docs/ARCHITECTURE.md, T1.7B). The chat only sends images to llama.cpp",
  "cite.app.noImagesLlama":
    "The app does not offer it with this model: its vision file (“mmproj”) has not been published, or it did not pass the test with images whose answer is known",
  "cite.app.imagesLlama":
    "Tested with this app on 2026-12-27, with images whose answer is known: llama.cpp b13368 with the vision file its author publishes (“mmproj”). It is downloaded separately, the first time it is used",
  "cite.noData.llamaImages":
    "Not checked: with llama.cpp, images need another file (“mmproj”), and the app does not offer it for this model",
  "cite.noData.codingNotStated": "No data: the model card does not state that it is good for coding",
  "cite.strata.images":
    "Strata: every family of the catalog brings a documented picture reader — docs/MODELS.md v0.2.29 §Pictures (Qwen3.8-Flash-Next and its versions), §NVFP4 (“read pictures”), §Qwen3.6-35B-A3B and §Tencent Hy4-Flash (“reads pictures”), §Ornith (“the same flags, pictures”), §Inkling-2-Mini (“Pictures follow the same rule”); setup.py 0.2.29 FAMILIES[…][\"mmproj\"] / hy4_family.VISION_FILE",
  "cite.noData.contextOnlyInTests": "No data: the model card only mentions the window used in its tests",
  "cite.setup.licenceOrnith":
    "Strata 0.2.29 installed, read-only code setup.py FAMILIES[\"ornith\"].license (“MIT”) + public HF API (mit)",
  "cite.noData.coder": "No data in MODELS.md nor in the Coder's model card",
  "cite.noData.coderOwn": "No data of the Coder's own",
  "cite.noData.swiftTools": "No data: the model card speaks of “agentic” tasks without stating tool calls",
  "cite.noData.swiftOwn": "No data of Swift's own",
  "cite.setup.licenceSwift":
    "Strata 0.2.29 installed, read-only code setup.py FAMILIES[\"swift\"].license + public HF API (swift-open-license-1.0)",
  "cite.basalt.images":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/models.json (input includes “image”) + docs/models/index.md row “Images” (`--vision dynamic`)",
  "cite.hf.earlierPacks":
    "Public Hugging Face API: commits of jesdga/Qwen4-35B-A3B-Basalt and paths-info of the file in that commit (read on 2026-12-13)",
  "cite.hf.packLicence":
    "Public Hugging Face API of the pack's repository (cardData.license “apache-2.0”, read on 2026-12-13)",
  "cite.basalt.defaultPack":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/index.md §Packs (default pack) + docs/models/models.json (pack)",
  "cite.basalt.defaultPackDeepseek":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/index.md §Packs (default pack) + docs/models/deepseek41.md §Pack (“about 260 GB”)",
  "cite.basalt.packInkling":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/inkling2.md §Pack (“Inkling-2-Mini-NVFP4-MX8.basalt (19.6 GB, SHA-256 28ec7072…)”: the documented SHA-256 matches the published one)",
  "cite.basalt.imagesErnie":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/index.md row “Images”: “no (text-only preview)”; models.json input “text”",
  "cite.basalt.packErnie":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/ernie55.md §Pack (“166.72 GB with DSpark attached, SHA-256 7af8cd7a…”: the documented SHA-256 matches the published one)",
  "cite.basalt.imagesGemma12":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/index.md row “Images”: “the 12B pack reads text only”; models.json input “text”",
  "cite.setup.licenceHy4":
    "Strata 0.2.29 installed, read-only code setup.py FAMILIES[\"hy4-flash\"].license (“Tencent's base model license”) + public HF API (tencent-hy-license)",
  "cite.setup.licenceInkling":
    "Strata 0.2.29 installed, read-only code setup.py FAMILIES[\"inkling-2-mini\"].license (licence of Thinking Machines Inkling-2-Mini) + public HF API of strata-engine/Inkling-2-Mini-Strata (apache-2.0)",
  "cite.basalt.speedQwen4":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/qwen4-35b-a3b.md §Speed (Decode table: “Conversation | 313 | 392 | 445”, column “DFlash 2 (the default on one card)”; RTX 5090 at 400 W, --kv int8, --ple-io ram; pack of §Pack: NVFP4)",
  "cite.basalt.speedGemma26":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/gemma4.md §Speed (“26B A4B | 262,144 | 438 tok/s”, column Explanation; RTX 5090 at 400 W, --kv fp8, drafting on)",
  "cite.basalt.speedGemma12":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/gemma4.md §Speed (“12B | 262,144 | 259 tok/s”, column Explanation; RTX 5090 at 400 W, --kv fp8, drafting on)",
  "cite.basalt.speedGemma31":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/gemma4.md §Speed (“31B | 229,376 | 165 tok/s”, column Explanation; RTX 5090 at 400 W, --kv fp8, drafting on)",
  "cite.size.qwen36":
    "official name (Qwen/Qwen3.6-35B-A3B) and Strata docs/MODELS.md v0.2.29 §Qwen3.6-35B-A3B (“35 billion”)",
  "cite.size.ornith":
    "official name (ornith-ai/Ornith-1.5-35B-A3B) and Strata docs/MODELS.md v0.2.29 §Ornith-1.5-35B-A3B (“35 billion parameters”)",
  "cite.basalt.packsQwen38":
    "Basalt 0.7.2, packaged documentation (read-only) docs/models/qwen38-flash-next.md §Pack + public HF API of jesdga/Qwen3.8-Flash-Next-Basalt",
  "cite.strata.orcaRouter":
    "Strata docs/MODELS.md of release v0.2.29 (Niko1221/Strata, read on 2026-12-13) §OrcaRouter Uncensored IQ3_XXS + header of strata_models.rs",

  // ── engines/operation.rs ──
  "operation.label.install": "an engine installation",
  "operation.label.prepare": "an engine preparation",
  "operation.label.strataModel": "the download of a Strata model",
  "operation.label.basaltModel": "the download of a model",
  "operation.label.appUpdate": "the download of the new version of ForJalAI",

  // ── engines/paths.rs ──
  "profile.path.missing":
    (p: { path: string }) =>
      `The path “${p.path}” does not exist on this computer.`,
  "profile.path.notFile":
    (p: { path: string }) =>
      `The path “${p.path}” is not a file.`,
  "profile.path.modelExtension":
    (p: { path: string; extension: string }) =>
      `The file “${p.path}” does not end in .${p.extension}; check that it is a Basalt model.`,
  "profile.path.pythonExtension":
    (p: { extension: string; path: string }) =>
      `An executable .${p.extension} was expected; “${p.path}” may not be a Python interpreter.`,
  "profile.path.engineExtension":
    (p: { extension: string; path: string }) =>
      `An executable .${p.extension} was expected; “${p.path}” may not be the engine binary.`,

  // ── engines/prepare.rs ──
  "operation.label.otherPrepare": "another engine preparation",
  "prepare.venv.incomplete": "incomplete (without the app's marker)",
  "prepare.venv.invalid": "not valid",
  "prepare.error.notAppManaged":
    (p: { id: string }) =>
      `“${p.id}” is not an installation made by the app (it has no receipt from the app): the preparation only reaches the app's own installations. The user's installations are not touched.`,
  "prepare.error.inUse":
    (p: { detail: string }) =>
      `It cannot be prepared: the installation is in use. ${p.detail}`,
  "prepare.error.outsideScope":
    (p: { reason: string }) =>
      `The installation folder is outside the authorised scope: ${p.reason}`,
  "prepare.error.cancelled":
    "The preparation was cancelled. The installation still exists; press “Prepare” to retry it whenever you want.",
  "prepare.error.inProgress":
    (p: { occupant: string }) =>
      `Another engine operation is already in progress (${p.occupant}): this app installs or prepares one engine at a time. Wait for it to finish (or cancel it where it was started) and try again.`,
  "prepare.error.venvCreation":
    (p: { detail: string }) =>
      `The installation's Python environment could not be created: ${p.detail}`,
  "prepare.error.packageInstall":
    (p: { detail: string }) =>
      `The installation's Python dependencies could not be installed: ${p.detail}`,
  "prepare.error.noBinaryWheel":
    (p: { detail: string }) =>
      `There are no prebuilt wheels published for this engine's pinned dependencies in the official package index: ${p.detail}. The app does not compile packages from source code.`,
  "prepare.error.network":
    (p: { detail: string }) =>
      `No connection is available to download the engine's dependencies from the official index: ${p.detail}. Check your Internet connection and try again.`,
  "prepare.error.inactivity":
    (p: { phase: string }) =>
      `The “${p.phase}” phase of the preparation produced no output within its inactivity limit and was stopped: the installation still exists.`,
  "prepare.error.timeout":
    (p: { phase: string }) =>
      `The “${p.phase}” phase of the preparation ran out of time and was stopped: the installation still exists.`,
  "prepare.error.insufficientSpace":
    (p: { detail: string }) =>
      `There is not enough space to prepare the Python environment: ${p.detail}`,
  "prepare.error.unsupportedPlatform":
    (p: { reason: string }) =>
      `The preparation of the Python environment is not available on this platform: ${p.reason}`,
  "prepare.error.pipCheck":
    (p: { detail: string }) =>
      `The check of the Python environment failed: ${p.detail}`,
  "prepare.error.spawn":
    (p: { reason: string }) =>
      `The preparation process could not be launched: ${p.reason}`,
  "prepare.error.storage":
    (p: { reason: string }) =>
      `The preparation could not be completed because of a storage failure: ${p.reason}`,
  "prepare.error.manifestIncomplete":
    (p: { reason: string }) =>
      `The engine's manifest does not declare the preparation of the Python environment: ${p.reason}`,
  "prepare.error.strataUpdate":
    (p: { phrase: string; detail: string }) =>
      `${p.phrase} ${p.detail}`,
  "prepare.error.internal":
    (p: { reason: string }) =>
      `The preparation could not be completed because of an internal failure: ${p.reason}`,
  "prepare.phase.creatingEnvironment": "creation of the Python environment",
  "prepare.phase.installingPackages": "installation of the packages",
  "prepare.phase.verifyingEnvironment": "verification",
  "prepare.phase.updatingEngine": "engine update",
  "prepare.reason.checkMissing":
    "the pythonBase (minimum version), pythonVenv (directory) or pythonRequirements (file) check that the preparation needs is missing.",
  "prepare.reason.markerNotSerialized":
    (p: { error: string }) =>
      `the marker could not be serialised: ${p.error}`,
  "prepare.reason.markerNotWritten":
    (p: { error: string }) =>
      `the preparation marker could not be written: ${p.error}`,
  "prepare.reason.hashNotRead":
    (p: { path: string; error: string }) =>
      `“${p.path}” could not be read for its hash: ${p.error}`,
  "prepare.reason.windowsOnly": "the app's process layer is only implemented on Windows",
  "prepare.reason.cleanupFailed":
    (p: { error: string; cleanup: string }) =>
      `${p.error} · in addition, the incomplete .venv could not be removed: ${p.cleanup}`,
  "prepare.error.noBundledRuntime":
    "It cannot be prepared: the installation does not bring Strata's bundled runtime (python\\python.exe or strata.py is missing). Install the package again from the catalog: the app does not download it.",
  "prepare.reason.updateNoExitCode":
    (p: { detail: string }) =>
      `the engine update ended without a recognisable exit code: ${p.detail}`,
  "prepare.reason.noDependencyReport": "repeating the dependency check returned no report",
  "prepare.reason.incompleteVenvNotRemoved":
    (p: { path: string; error: string }) =>
      `the incomplete .venv (“${p.path}”) could not be removed: ${p.error}`,
  "prepare.reason.spaceEstimate":
    (p: { needed: string; free: string }) =>
      `an estimated ${p.needed} free is needed for the preparation (provisional declared estimate for the .venv and its packages) and there is only ${p.free} on the destination volume`,
  "prepare.space.checked":
    (p: { needed: string; free: string }) =>
      `checked before running: the provisional declared estimate is ${p.needed} and the destination volume declares ${p.free} free`,
  "prepare.reason.venvNotChecked":
    (p: { path: string; error: string }) =>
      `the state of the .venv (“${p.path}”) could not be checked: ${p.error}`,
  "prepare.reason.venvNotDirectory":
    (p: { path: string }) =>
      `the .venv path (“${p.path}”) exists but is not a directory: abnormal state, nothing is touched`,
  "prepare.reason.pythonNotFile":
    (p: { path: string }) =>
      `the creation finished but “${p.path}” is not a file: the venv does not have the expected form`,
  "prepare.reason.pythonNotFound":
    (p: { path: string }) =>
      `the creation finished but the interpreter was not found (“${p.path}”)`,
  "prepare.reason.pythonNotChecked":
    (p: { path: string; error: string }) =>
      `the venv's interpreter (“${p.path}”) could not be checked: ${p.error}`,
  "prepare.reason.previousVenvNotRemoved":
    (p: { reason: string; path: string; error: string }) =>
      `the previous .venv, ${p.reason} (“${p.path}”), could not be removed: ${p.error}`,
  "prepare.reason.requirementsNotRead":
    (p: { path: string }) =>
      `“${p.path}” exists but could not be read: the installation does not have the expected form`,
  "prepare.reason.requirementsNotFile":
    (p: { path: string }) =>
      `“${p.path}” exists but is not a file: the installation does not have the expected form`,
  "prepare.reason.requirementsNotFound":
    (p: { path: string }) =>
      `“${p.path}” was not found: this engine's official package should contain it`,
  "prepare.reason.requirementsNotChecked":
    (p: { path: string; error: string }) =>
      `“${p.path}” could not be checked: ${p.error}`,
  "prepare.reason.pipTooOld":
    (p: { detail: string }) =>
      `${p.detail} · The installation's pip seems too old for this operation: the app does NOT update pip (reproducibility). Update this computer's base Python and try again.`,
  "prepare.reason.phaseEnded":
    (p: { phase: string; detail: string }) =>
      `the “${p.phase}” phase ended unexpectedly: ${p.detail}`,
  "prepare.reason.engineNoManifest":
    (p: { engine: string }) =>
      `the “${p.engine}” engine has no manifest: its Python environment cannot be prepared`,
  "prepare.reason.receiptEntrypoint":
    "the receipt declares no entrypoint with a safe relative path: the installation cannot be verified",
  "prepare.reason.nothingToPrepare":
    "the engine declares no appManaged Python dependencies: there is nothing to prepare",
  "strata.update.unexpected": "The engine update ended unexpectedly.",
  "task.output.detail":
    (p: { parts: readonly string[] }) =>
      `${p.parts.join(" · ")}`,
  "task.output.exitCode":
    (p: { code: number }, f: BackendFormat) =>
      `exit code ${f.raw(p.code)}`,
  "task.output.noExitCode": "no exit code",
  "task.output.stream":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text}`,
  "task.output.streamTruncated":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text} (truncated: it exceeded the amount kept)`,
  "task.output.streamCut":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text} (only the last lines are shown)`,
  "task.output.streamCutTruncated":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text} (only the last lines are shown) (truncated: it exceeded the amount kept)`,

  // ── engines/recommender.rs ──
  "recommender.source.requirement":
    (p: { id: string; detail: string }) =>
      `${p.id}: ${p.detail}`,
  "recommender.source.requirements":
    (p: { items: readonly string[] }) =>
      `${p.items.join(" · ")}`,
  "recommender.source.engineForCard":
    (p: { capability: string; source: string }) =>
      `the package of this platform only declares the compute capability ${p.capability}, your card's (source: ${p.source})`,
  "recommender.source.manifest": "engine manifest",
  "recommender.source.noManifest": "manifest not available",
  "recommender.source.card":
    (p: { detail: string }) =>
      `graphics card: ${p.detail}`,
  "recommender.source.requirementsMet": "computer requirements met (OS, CPU, minimum disk and graphics card)",
  "recommender.source.basaltFit":
    "Basalt memory evaluator (T1.6B) with the size and sections published in table A (or, if it is already downloaded, those of its file)",
  "recommender.source.strataFit": "Strata fit evaluator (T1.7B) with the documented row of the catalog",
  "recommender.source.llamaFit":
    "Exact size of the file; upper limit of the conversation worked out from the header of the published file (as if every layer kept all of it, in 16 bits); and the 1 GiB margin per card that llama.cpp leaves (“--fit-target”). It does not count the engine's working memory, which llama.cpp does not document",
  "recommender.source.measuredSpeed":
    "AI Workspace: writing speed returned by the engine in each saved answer (complete messages of at least 16 tokens; profile → variant, or the name of the model if the profile no longer exists)",
  "recommender.source.usage": "AI Workspace (the app's conversation database)",

  // ── engines/registry.rs ──
  "registry.error.invalidId":
    (p: { id: string }) =>
      `The identifier “${p.id}” is not valid: use letters, numbers, “-” or “_”, start and end with a letter or number, and stay within 64 characters.`,
  "registry.error.duplicateId":
    (p: { id: string }) =>
      `The registry already contains an engine with the identifier “${p.id}”.`,
  "registry.error.unknownEngine":
    (p: { id: string }) =>
      `The engine registry knows no engine with the identifier “${p.id}”.`,
  "registry.error.notImplemented":
    (p: { id: string }) =>
      `The “${p.id}” engine is registered as a future integration, but it has no implementation available in this version of the application: it cannot be run or installed from here.`,
  "registry.error.missingAdapter":
    (p: { id: string }) =>
      `A functional engine must be registered with its adapter: the “${p.id}” definition declares real, verified behaviour, but there is no implementation behind it.`,
  "registry.error.unexpectedAdapter":
    (p: { id: string }) =>
      `A planned integration does not accept an adapter: the “${p.id}” engine has no implementation available and cannot be run or installed.`,
  "registry.error.adapterMismatch":
    (p: { engine: string; adapter: string }) =>
      `The adapter of the “${p.engine}” engine identifies itself as “${p.adapter}”: it does not match the registered definition, so it cannot be attached to it.`,
  "registry.verified.startupFlags": "Startup flags and limits verified (docs/BASALT_CAPABILITIES.md)",
  "registry.verified.realInference": "Real inference verified (T0: AI Workspace, streaming, persistence)",
  "registry.verified.strataRelease":
    "Release structure verified read-only (GitHub API assets, install-manifest.txt, signed feed strata-feed.json and install.ps1, on 2026-12-12); the app does NOT run Strata (T1.7A installs and prepares; launching arrives in T1.7B)",

  // ── engines/requirements.rs ──
  "compat.scope.all": "all packages",
  "compat.scope.platform":
    (p: { platform: string }) =>
      `${p.platform}`,
  "compat.resource.totalRam": "total RAM",
  "compat.resource.freeDisk": "free disk space",
  "compat.machine.known":
    (p: { os: string; arch: string }) =>
      `${p.os} ${p.arch}`,
  "compat.machine.unknownArch":
    (p: { os: string }) =>
      `${p.os} of unknown architecture`,
  "compat.machine.unknownOs":
    (p: { arch: string }) =>
      `an unknown OS on ${p.arch}`,
  "compat.machine.unknown": "an unknown OS of unknown architecture",
  "compat.gpu.named":
    (p: { name: string; clauses: readonly string[] }) =>
      `${p.name}: ${p.clauses.join("; ")}`,
  "compat.gpu.unnamed":
    (p: { clauses: readonly string[] }) =>
      `${p.clauses.join("; ")}`,
  "compat.axis.requirement":
    (p: { id: string }) =>
      `${p.id}`,
  "compat.axis.accelerator":
    (p: { detail: string }) =>
      `accelerator: ${p.detail}`,
  "compat.requirement.notApplicable":
    (p: { scope: string; machine: string }) =>
      `The requirement applies to ${p.scope}, and this computer is ${p.machine}.`,
  "compat.requirement.scopeUnknown":
    (p: { scope: string }) =>
      `The scope of the requirement (${p.scope}) depends on a fact about this computer that is unknown: it cannot be evaluated.`,
  "compat.requirement.osMet":
    (p: { version: string; minimum: string }) =>
      `The OS version of this computer (${p.version}) meets the minimum “${p.minimum}”.`,
  "compat.requirement.osNotMet":
    (p: { version: string; minimum: string }) =>
      `The OS version of this computer (${p.version}) does not meet the minimum “${p.minimum}”.`,
  "compat.requirement.osNotComparable":
    (p: { version: string; minimum: string }) =>
      `The OS version of this computer (${p.version}) or the minimum “${p.minimum}” cannot be parsed: they cannot be compared.`,
  "compat.requirement.osUnknown":
    "The OS version of this computer could not be determined: the minimum cannot be checked (unknown, not rejected).",
  "compat.requirement.cpuMet":
    (p: { extension: string }) =>
      `The ${p.extension} extension is detected in this computer's CPU.`,
  "compat.requirement.cpuNotMet":
    (p: { extension: string }) =>
      `The ${p.extension} extension is not detected in this computer's CPU.`,
  "compat.requirement.cpuUndeclared":
    "The requirement does not declare the extension it needs: it cannot be evaluated.",
  "compat.requirement.resourceMet":
    (p: { resource: string; actual: number; required: number }, f: BackendFormat) =>
      `The ${p.resource} of this computer (${f.raw(p.actual)} bytes) meets the required minimum (${f.raw(p.required)} bytes).`,
  "compat.requirement.resourceNotMet":
    (p: { resource: string; actual: number; required: number }, f: BackendFormat) =>
      `The ${p.resource} of this computer (${f.raw(p.actual)} bytes) does not meet the required minimum (${f.raw(p.required)} bytes).`,
  "compat.requirement.resourceUnknown":
    (p: { required: number; resource: string }, f: BackendFormat) =>
      `No probed system fact makes it possible to check the minimum of ${f.raw(p.required)} bytes of ${p.resource} (unknown, not rejected).`,
  "compat.requirement.resourceUndeclared":
    (p: { resource: string }) =>
      `The ${p.resource} requirement does not declare the figure it needs: it cannot be evaluated.`,
  "compat.requirement.dependencyUnchecked":
    "The dependency has no check result for this computer: it cannot be verified (unknown, not rejected).",
  "compat.accelerator.notNvidia":
    "the package's accelerator is not NVIDIA and its numeric requirements are not evaluated at this stage",
  "compat.accelerator.noNvidiaGpu": "this computer has no NVIDIA GPUs",
  "compat.accelerator.noRadeon": "this computer has no AMD card with its own memory",
  "compat.gpu.architectureNotCovered": (p: { architecture: string }) =>
    `its architecture (${p.architecture}) is not among those the package carries`,
  "compat.gpu.architectureUnknown": "its architecture is unknown",
  "compat.accelerator.gpusNotProbed":
    "the graphics cards of this computer could not be probed (detection not conclusive); the accelerator requirement stays unverified, not rejected",
  "compat.accelerator.someMeet":
    (p: { clauses: readonly string[] }) =>
      `at least one GPU of this computer meets the accelerator requirements (${p.clauses.join("; ")})`,
  "compat.accelerator.noneConfirmed":
    (p: { clauses: readonly string[] }) =>
      `no GPU of this computer can be confirmed to meet the accelerator requirements (${p.clauses.join("; ")}); it stays unverified, not rejected`,
  "compat.accelerator.noneMeet":
    (p: { clauses: readonly string[] }) =>
      `no GPU of this computer meets the accelerator requirements (${p.clauses.join("; ")})`,
  "compat.gpu.capabilityBelow":
    (p: { capability: string; minimum: string }) =>
      `its compute capability (${p.capability}) is below the documented minimum (${p.minimum})`,
  "compat.gpu.capabilityNewer":
    (p: { capability: string; maximum: string }) =>
      `its compute capability (${p.capability}) is newer than the maximum documented for the package (${p.maximum}): an architecture newer than the documented one, unverified`,
  "compat.gpu.capabilityNotComparable":
    (p: { capability: string; minimum: string }) =>
      `its compute capability (${p.capability}) cannot be compared with the documented minimum (${p.minimum})`,
  "compat.gpu.capabilityUnreported": "it does not report its compute capability",
  "compat.gpu.driverBelow":
    (p: { api: number; minimum: number }, f: BackendFormat) =>
      `the driver that serves it supports CUDA API ${f.raw(p.api)}, below the ${f.raw(p.minimum)} the package requires: update the NVIDIA driver to a version that serves CUDA ${f.raw(p.minimum)}`,
  "compat.gpu.driverUnreported": "it does not report its driver's CUDA API",
  "compat.gpu.meets": "it meets the accelerator requirements",
  "compat.asset.outOfRange":
    "The release version is not within the manifest's version range (or cannot be parsed): the manifest backs no package of this release.",
  "compat.asset.noPackage": "No package declared by the manifest matches this asset name.",
  "compat.asset.companion": (p: { name: string }) =>
    `Goes with “${p.name}”: ForJalAI downloads both.`,
  "compat.asset.companionMissing": (p: { pattern: string }) =>
    `This version is missing the other package it needs (${p.pattern}).`,
  "compat.asset.machineUnknown":
    (p: { os: string; arch: string }) =>
      `The package is for ${p.os} ${p.arch}; the OS or the architecture of this computer is unknown: it cannot be determined.`,
  "compat.asset.otherPlatform":
    (p: { os: string; arch: string; machine: string }) =>
      `The package is for ${p.os} ${p.arch}; this computer is ${p.machine}.`,
  "compat.asset.matches":
    (p: { os: string; arch: string; hardware: string; dependencies: string }) =>
      `It matches this computer (${p.os} ${p.arch}). ${p.hardware} ${p.dependencies}`,
  "compat.hardware.incompatible":
    (p: { items: readonly string[] }) =>
      `Hardware: this computer does not meet: ${p.items.join("; ")}.`,
  "compat.hardware.unverified":
    (p: { items: readonly string[] }) =>
      `Hardware: no verifiable fact for: ${p.items.join("; ")}.`,
  "compat.hardware.compatible":
    "Hardware: this computer's platform and hardware requirements are verified and met.",
  "compat.dependencies.missing":
    (p: { items: readonly string[] }) =>
      `Dependencies: components the package needs are missing: ${p.items.join("; ")}.`,
  "compat.dependencies.unverified":
    (p: { items: readonly string[] }) =>
      `Dependencies: these could not be checked: ${p.items.join("; ")}.`,
  "compat.dependencies.compatible":
    "Dependencies: every component is satisfied or the app will prepare it when installing.",
  "compat.error.invalidEngineId":
    (p: { engine: string }) =>
      `The engine identifier “${p.engine}” is not valid.`,
  "compat.error.unknownEngine":
    (p: { engine: string }) =>
      `The engine registry knows no engine with the identifier “${p.engine}”.`,
  "compat.error.noManifest":
    (p: { engine: string }) =>
      `The “${p.engine}” engine has no manifest of packages and requirements: the compatibility of its packages cannot be evaluated.`,
  "compat.error.invalidManifest":
    (p: { engine: string; error: string }) =>
      `The manifest of the “${p.engine}” engine is invalid: ${p.error}`,
  "compat.error.librarySearchFailed":
    (p: { error: string }) =>
      `The search for dependency libraries could not be completed: ${p.error}`,

  // ── engines/store.rs ──
  "profile.error.invalid": "the profile is not valid",
  "profile.error.invalidId":
    (p: { id: string; limit: number }, f: BackendFormat) =>
      `The identifier “${p.id}” is not valid: use letters, numbers, “-” or “_”, start with a letter or number, and stay within ${f.raw(p.limit)} characters.`,
  "profile.error.notFound":
    (p: { id: string }) =>
      `There is no profile with the identifier “${p.id}”.`,
  "profile.error.idExists":
    (p: { id: string }) =>
      `A profile with the identifier “${p.id}” already exists. Use another one.`,
  "profile.error.cannotSave":
    (p: { first: string }) =>
      `The profile cannot be saved: ${p.first}`,
  "profile.error.corrupted":
    (p: { id: string }) =>
      `The file of the profile “${p.id}” is damaged and has not been changed. Delete it from the application if you want to replace it.`,
  "profile.error.schemaVersion":
    (p: { found: number }, f: BackendFormat) =>
      `The profile is saved with schema version ${f.raw(p.found)}, which this version of the application cannot read. Update the application.`,
  "profile.error.tooLarge":
    "The profile file exceeds the maximum size allowed, so it was not read for safety. Delete it from the application if you want to replace it.",
  "profile.error.storageUnavailable":
    "The profile storage is not available right now (file in use or disk not accessible). Try again; whatever was saved remains intact.",

  // ── engines/strata.rs ──
  "strata.update.rejected":
    "Strata rejected the update: the downloaded files did not pass the signature or integrity check, or the update channel is not trusted. Nothing was changed.",
  "strata.update.failed":
    "The engine update failed (Internet connection, disk or test start). The previous version of the engine stays in use.",
  "strata.update.modelRunning":
    "A Strata model is running on this computer: the update cannot proceed while it is serving. Stop the model and try again.",
  "strata.update.interrupted": "The update was interrupted.",
  "strata.feed.rejected":
    "the release check failed: the update channel did not pass the signature check, or its data is not trusted. Nothing was installed.",
  "strata.feed.unavailable":
    "the release's update channel could not be checked (Internet connection or read error). Nothing was installed.",
  "strata.feed.modelRunning":
    "a Strata model is running on this computer: the check cannot proceed while it is serving. Nothing was installed.",
  "strata.feed.interrupted": "the check was interrupted. Nothing was installed.",

  // ── engines/strata_download.rs ──
  "operation.label.otherStrataModel": "another Strata model download",
  "strataDownload.setup.noSpace": "There is not enough space on Strata's disk for the download.",
  "strataDownload.setup.noSpaceMessage":
    (p: { message: string }) =>
      `There is not enough space on Strata's disk for the download. The installer states: ${p.message}.`,
  "strataDownload.setup.noSpaceFigures":
    (p: { free: number; needed: number; path: string }, f: BackendFormat) =>
      `There is not enough space on Strata's disk for the download: ${f.fixed1(p.free)} GB are free and ${f.fixed1(p.needed)} GB are needed for “${p.path}”.`,
  "strataDownload.setup.interrupted":
    "The download of the Strata model was interrupted before it finished. Nothing already downloaded is deleted: Strata's installer keeps what was completed and it can be retried.",
  "strataDownload.setup.failed":
    "The download of the Strata model failed: the installer stopped. What was already downloaded is kept; it can be retried.",
  "strataDownload.setup.failedMessage":
    (p: { message: string }) =>
      `The download of the Strata model failed: the installer stopped. What was already downloaded is kept. The installer states: ${p.message}.`,
  "strataDownload.setup.badArguments":
    "Strata's installer did not recognise the download arguments. The app builds those arguments and this should not happen: check the Strata installation.",
  "strataDownload.setup.refusedMessage":
    (p: { message: string }) =>
      `Strata refused the download: ${p.message}`,
  "strataDownload.setup.refused":
    "Strata refused the download: the Strata folder does not bring the installer (setup.py) or the acquisition was refused. The download cannot proceed from this folder.",
  "strataDownload.error.inProgress":
    (p: { occupant: string }) =>
      `Another engine operation is in progress (${p.occupant}): wait for it to finish before downloading the model.`,
  "strataDownload.error.notAppManaged":
    (p: { reason: string }) =>
      `The requested installation is not a Strata installation made by the app: ${p.reason}`,
  "strataDownload.error.notStrata":
    (p: { reason: string }) =>
      `The requested installation is not Strata's: ${p.reason}`,
  "strataDownload.error.spawn":
    (p: { reason: string }) =>
      `The download could not be launched: ${p.reason}`,
  "strataDownload.error.internal":
    (p: { reason: string }) =>
      `Internal download error: ${p.reason}`,
  "strataDownload.error.windowsOnly": "The app's process layer is only implemented on Windows.",
  "strataDownload.error.noBundledRuntime":
    "It cannot be downloaded: the Strata installation does not bring the bundled runtime (python\\python.exe or strata.py is missing). Install the engine again from the catalog.",
  "strataDownload.reason.unexpectedTimeout":
    "the download ran out of a time limit that it should not have (inconsistency in the task layer: declared).",
  "strataDownload.error.inactivity":
    (p: { seconds: number }, f: BackendFormat) =>
      `The download of the Strata model reported no activity for ${f.raw(p.seconds)} seconds and was stopped. Nothing already downloaded is deleted; it can be retried.`,
  "strataDownload.error.cancelled":
    "The download of the Strata model was cancelled. Nothing already downloaded is deleted; it can be retried.",
  "strataDownload.reason.noExitCode":
    (p: { detail: string }) =>
      `the download ended without a recognisable exit code: ${p.detail}`,
  "strataDownload.reason.doneMismatch":
    (p: { declared: number; exitCode: number }, f: BackendFormat) =>
      `the installer's done event declares code ${f.raw(p.declared)} but the process ended with ${f.raw(p.exitCode)}: declared.`,
  "strataDownload.setup.unknownExitCode":
    (p: { code: number }, f: BackendFormat) =>
      `The download of the Strata model ended with exit code ${f.raw(p.code)}: the installer documents no specific phrase for that code.`,
  "strataDownload.error.cancelledBeforeLaunch": "The download of the Strata model was cancelled before it was launched.",
  "strataDownload.error.unconfirmed":
    "The download requires an explicit confirmation: confirm in the interface which model to download and how much it takes up before launching it.",
  "strataDownload.error.unknownModel":
    (p: { family: string; model: string }) =>
      `The model “${p.family}/${p.model}” is not in Strata's documented catalog: only the documented models are downloaded (check the catalog).`,
  "strataDownload.error.invalidContext":
    (p: { tokens: number; minimum: number; maximum: number }, f: BackendFormat) =>
      `The requested context (${f.raw(p.tokens)} tokens) is outside the documented range of Strata's installer (${f.raw(p.minimum)}–${f.raw(p.maximum)} tokens).`,
  "strataDownload.error.insufficientSpace":
    (p: { needed: number; free: number }, f: BackendFormat) =>
      `The documented download needs ~${f.fixed1(p.needed)} GB and the destination has only ~${f.fixed1(p.free)} GB free: nothing was launched. Free up space on Strata's disk or choose a smaller model.`,
  "strataDownload.error.invalidGpu":
    (p: { index: number }, f: BackendFormat) =>
      `There is no NVIDIA card with number ${f.raw(p.index)} on this computer: choose a detected card (or let Strata choose the cards).`,
  "strataDownload.reason.taskFailed":
    (p: { error: string }) =>
      `the download could not be completed: ${p.error}`,
  "strataDownload.reason.otherEngine":
    (p: { installation: string; engine: string }) =>
      `the installation “${p.installation}” belongs to “${p.engine}” and not to Strata`,
  "strataDownload.reason.rewriteFailed":
    (p: { error: string }) =>
      `the rewrite could not be completed: ${p.error}`,
  "strataDownload.error.modelNotPresent":
    (p: { family: string; model: string }) =>
      `The model “${p.family}/${p.model}” is not on your computer (its run config was not found): download it first. This step only rewrites the card configuration of a model that is already downloaded.`,
  "strataDownload.error.rewriteInactivity":
    (p: { seconds: number }, f: BackendFormat) =>
      `The rewrite of the model's cards reported no activity for ${f.raw(p.seconds)} seconds and was stopped. Nothing already downloaded is deleted; it can be retried (the model is already there: it will not be downloaded again).`,
  "task.output.jsonlTruncated": "the jsonl stream ended with a partial line (truncated: declared)",
  "task.output.humanLines":
    (p: { lines: number }, f: BackendFormat) =>
      `${f.raw(p.lines)} line(s) of human text from the installer (not jsonl)`,

  // ── engines/strata_models.rs ──
  "cite.strataModel.qwenQ2":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 37.6; experts of shard 1: 34; download 66–76 GB for the three smallest; rule “RAM ≥ experts + ~10 GB”) + setup.py of the 0.2.29 installation (MODELS download_gb 66.4; MTP layer “~5 GB”/“the layer is optional”; discovery.py MTP_FETCH_GB 5.2; MODELS.md “about 6 GB” on the first start)",
  "cite.strataModel.qwenIq2":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 39.2; experts 35.5) + setup.py of the 0.2.29 installation (MODELS download_gb 68.0; MTP layer ~5 GB)",
  "cite.strataModel.qwenIq3Xxs":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 47.0; experts 43) + setup.py of the 0.2.29 installation (MODELS download_gb 75.8; MTP layer ~5 GB)",
  "cite.strataModel.qwenIq3S":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 54.8; experts 50; “With 64 GB of RAM every size fits (IQ3_S with little else open)”) + setup.py of the 0.2.29 installation (MODELS download_gb 83.6; about “needs a 64 GB PC with little else running”; MTP layer ~5 GB)",
  "cite.strataModel.coder":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Coder (IQ1_M; “runs around 32 GB of RAM with a suitable GPU”; shard 1: 29.6 GB; experts of shard 1: 23 in the fit table) + §Big graphics card, little RAM (“a 32 GB PC with a 12 to 16 GB GPU runs the Coder”) + setup.py of the 0.2.29 installation (MODELS download_gb 58.4; ram_gb 32)",
  "cite.strataModel.swift":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Swift 1.5 (“Speed per token and RAM match the same size of the original”; documented example --family swift --model IQ2_XS; the section sets no download of its own) + setup.py of the 0.2.29 installation (MODELS IQ2_XS download_gb 68.0: key shared with qwen)",
  "cite.strataModel.unslothIq4":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Unsloth's files (table: download 94 GB; “RAM for all experts” ~72 GB) + setup.py of the 0.2.29 installation (MODELS download_gb 93.7: the source documents 94)",
  "cite.strataModel.unslothQ4":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Unsloth's files (table: 111 GB; ~88 GB) + setup.py of the 0.2.29 installation (MODELS download_gb 111.3)",
  "cite.strataModel.unslothQ5":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Unsloth's files (table: 158 GB; ~108 GB) + setup.py of the 0.2.29 installation (MODELS download_gb 158.3)",
  "cite.strataModel.unslothQ6":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Unsloth's files (table: 169 GB; ~118 GB) + setup.py of the 0.2.29 installation (MODELS download_gb 169.2)",
  "cite.strataModel.unslothQ8":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Unsloth's files (table: 188 GB; ~136 GB; “the reference”) + setup.py of the 0.2.29 installation (MODELS download_gb 188.2; about “for a 192 GB PC”)",
  "cite.strataModel.gyroS":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Gyro-S and Gyro-M (download 58.5 GB; VRAM+RAM memory 27.6 GB; “The download includes the 28 GB n-gram table”; the fit compares the model files WITHOUT the n-gram table) + setup.py of the 0.2.29 installation (MODELS Gyro-S download_gb 58.5; mem_total; GYRO_FILES 58487015808 B)",
  "cite.strataModel.gyroM":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Gyro-S and Gyro-M (download 92.0 GB; VRAM+RAM memory 35 GB) + setup.py of the 0.2.29 installation (MODELS Gyro-M; GYRO_FILES 91965774272 B)",
  "cite.strataModel.nvfp4":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §NVFP4 (download 128 GB; “about 80 GB of RAM to keep every expert in RAM”; “run on NVIDIA cards only”) + setup.py of the 0.2.29 installation (MODELS NVFP4 download_gb 128.0; nvidia_only)",
  "cite.strataModel.nvfp4Nvidia":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §NVFP4 (table: 128 GB; “Same size and speed as the first”) + setup.py of the 0.2.29 installation (MODELS NVFP4-NVIDIA download_gb 128.0; nvidia_only)",
  "cite.strataModel.nvfp4Qad":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §NVFP4 (table: 102 GB + 110 GB of preparation disk; “about 110 GB more disk while it runs; the 102 GB can be deleted afterwards”) + setup.py of the 0.2.29 installation (MODELS NVFP4-QAD; nvidia_only)",
  "cite.strataModel.qwen36Q4":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Qwen3.6-35B-A3B (table: file 22.9 GB; “RAM setup plans for” 32 GB; picture reader +0.9 GB; honesty note on the planned figures) + setup.py of the 0.2.29 installation (QWEN36_FILES 22853663008 B; models UD-Q4_K_XL ram_gb 32)",
  "cite.strataModel.qwen36Q6":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Qwen3.6-35B-A3B (table: 32.6 GB; planned RAM 44 GB; reader +0.9 GB) + setup.py of the 0.2.29 installation (QWEN36_FILES 32611711264 B; ram_gb 44)",
  "cite.strataModel.qwen36Q8":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Qwen3.6-35B-A3B (table: 37.8 GB; planned RAM 52 GB; reader +0.9 GB) + setup.py of the 0.2.29 installation (QWEN36_FILES 37801097504 B; ram_gb 52)",
  "cite.strataModel.ornithQ4":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Ornith-1.5-35B-A3B (table: file 21.7 GB; planned RAM 21.7 GB; “The picture reader (mmproj-Ornith-1.5-35B-BF16.gguf, 0.9 GB) is downloaded with the model”) + setup.py of the 0.2.29 installation (ORNITH_FILES 21713463040 B + mmproj 902822240 B; ram_gb 21.7)",
  "cite.strataModel.ornithQ5":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Ornith-1.5-35B-A3B (table: 25.3 GB; planned RAM 25.3 GB; 0.9 GB reader with the model) + setup.py of the 0.2.29 installation (ORNITH_FILES 25347532544 B + mmproj 902822240 B; ram_gb 25.3)",
  "cite.strataModel.ornithQ6":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Ornith-1.5-35B-A3B (table: 29.2 GB; planned RAM 29.2 GB; 0.9 GB reader with the model) + setup.py of the 0.2.29 installation (ORNITH_FILES 29208731392 B + mmproj 902822240 B; ram_gb 29.2)",
  "cite.strataModel.ornithQ8":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Ornith-1.5-35B-A3B (table: 37.8 GB; planned RAM 37.8 GB; 0.9 GB reader with the model) + setup.py of the 0.2.29 installation (ORNITH_FILES 37802149280 B + mmproj 902822240 B; ram_gb 37.8)",
  "cite.strataModel.hy4Sq64":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Tencent Hy4-Flash (table: model 62.0 GB + Engram shard 67.6 GB on SSD; planning 64 GB RAM + 8+ GB GPU; vision 0.93 GB) + setup.py of the 0.2.29 installation (hy4_family.FILES 62030467072 B + ENGRAM_FILE 67584905216 B; BUILD_ABOUT “for 64 GB of RAM and a card of 8 GB or more”)",
  "cite.strataModel.hy4Sq96":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Tencent Hy4-Flash (table: 89.6 GB; “96 GB RAM or 128 GB unified”; Engram 67.6 GB; vision 0.93 GB) + setup.py of the 0.2.29 installation (hy4_family.FILES 89577742336 B; BUILD_ABOUT “for 96 GB of RAM, or a 128 GB shared-memory PC”)",
  "cite.strataModel.hy4Sq128":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Tencent Hy4-Flash (table: 113.7 GB; “128 GB RAM or 128 GB unified”; Engram 67.6 GB; vision 0.93 GB) + setup.py of the 0.2.29 installation (hy4_family.FILES 113654603776 B; BUILD_ABOUT “for 128 GB of RAM, or a 128 GB shared-memory PC”)",
  "cite.strataModel.inklingSq20":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Inkling-2-Mini (native table: SQ-20 19.4 GB; “24 GB GPU or 32+ GB unified”; “Download size for any build: the model file, the Vision shard (0.64 GB) and the DFlash 2 file (0.55 GB)”) + setup.py of the 0.2.29 installation (inkling_family.FILES SQ20 19374768128 B; VISION_FILE 636551168 B; DFLASH2 551600700 B)",
  "cite.strataModel.inklingSq15":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Inkling-2-Mini (native table: SQ-15 14.3 GB; “16 GB GPU, 24 GB Mac, or 12 GB hybrid”; download = model + Vision 0.64 + DFlash2 0.55) + setup.py of the 0.2.29 installation (inkling_family.FILES “Inkling-2-Mini-SQ-15.strata” 14348316672 B)",
  "cite.strataModel.inklingSq10":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Inkling-2-Mini (native table: SQ-10 10.5 GB; “12 GB GPU, 16 GB Mac, or 4–8 GB hybrid”; download = model + Vision 0.64 + DFlash2 0.55) + setup.py of the 0.2.29 installation (inkling_family.FILES “Inkling-2-Mini-SQ-10.strata” 10471526400 B)",
  "cite.strataModel.inklingGsq":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Inkling-2-Mini (GSQ-RCO table: IQ3_S 11.4 GB; “12–16 GB GPU or hybrid RAM”; “keeps 99.2% of the base model's task average”; download = model + Vision 0.64 + DFlash2 0.55) + setup.py of the 0.2.29 installation (inkling_family GSQ_IQ3S_FILE; BUILD_ABOUT “for 12–16 GiB GPUs or hybrid RAM”)",
  "cite.strataModel.inklingUnsloth":
    "docs/MODELS.md of release v0.2.29 (Niko1221/Strata, verified on 2026-12-12) §Inkling-2-Mini (Unsloth table: UD-Q4_K_XL 17.6 GB; “16–24 GB GPUs or hybrid RAM”; “Basic support”; download = model + Vision 0.64 + DFlash2 0.55) + setup.py of the 0.2.29 installation (inkling_family UNSLOTH_OFFERED_FILE “Inkling-2-Mini-UD-Q4_K_XL.gguf” 17629760736 B)",
  "strataModels.error.scanFailed":
    (p: { error: string }) =>
      `The scan of Strata models could not be completed: ${p.error}`,

  // ── engines/strata_serve.rs ──
  "strataServe.reason.noRuntime":
    "the Strata installation does not bring the bundled runtime (python\\python.exe or strata.py is missing)",
  "strataServe.reason.noRunConfig": "the profile's run config no longer exists",
  "strataServe.error.cannotStart":
    (p: { id: string; reasons: readonly string[] }) =>
      `The profile “${p.id}” cannot be started: ${p.reasons.join("; ")}. Install the engine again or download the model from the application.`,
  "strataServe.error.insufficientMemory":
    (p: { neededGb: number; freeGb: number }, f: BackendFormat) =>
      `It was not started, so that your computer does not freeze: this model needs ${f.gb(p.neededGb)} GB of free memory, between the computer's and the graphics card's, and there are ${f.gb(p.freeGb)} GB now. Close other programs and try again; if it still does not fit, choose a smaller model.`,
  "strataServe.error.ramShort":
    (p: { neededGb: number; freeGb: number }, f: BackendFormat) =>
      `It was not started, so that your computer does not freeze: besides the graphics card, this model needs at least ${f.gb(p.neededGb)} GB of free memory and there are ${f.gb(p.freeGb)} GB now. Close other programs or choose a smaller model.`,
  "strataServe.slow.someOnDisk":
    "It does not fit entirely in this computer's graphics card and memory: part of it will be read from the disk while it writes, and it can be very slow.",
  "strataServe.slow.allOnDisk":
    "It does not fit in this computer's memory: almost all of it will be read from the disk while it writes. Each word can take about a second.",
  "strataServe.slow.tightRam": (p: { neededGb: number; freeGb: number }, f: BackendFormat) =>
    `It barely fits: the whole computer may stutter while it is loaded. To run well it needs about ${f.gb(p.neededGb)} GB of free memory, and there are ${f.gb(p.freeGb)} GB now.`,
  "strataServe.error.expertRam":
    (p: { wantedGb: number; freeGb: number }, f: BackendFormat) =>
      `It was not started, so that your computer does not freeze: the profile asks for ${f.gb(p.wantedGb)} GB of memory for the experts and there are ${f.gb(p.freeGb)} GB free now. Lower “Experts in memory (RAM)” in the profile or close other programs.`,
  "strataServe.error.tunedConfig":
    "The configuration with your settings could not be saved to disk, so nothing was started. Check that there is free space and try again.",
  "strataServe.error.wrongCard":
    "Strata is missing the engine for this computer's card: the one there is for another. In Engines, choose Strata and press “Download the one for your card”.",
  "strataServe.issue.runtimeMissing":
    "the bundled runtime of the Strata installation must exist (python\\python.exe and strata.py).",
  "strataServe.issue.runConfigMissing": "the run config written by the model download must exist.",
  "strataServe.exit.declared":
    (p: { phrase: string; message: string }) =>
      `${p.phrase} The service states: ${p.message}.`,
  "strataServe.exit.refused":
    "Strata refused to start the service: the profile's run config is not valid or something is missing from it (or the arguments received are not recognised). Check the profile's model and context.",
  "strataServe.exit.startFailed":
    "The Strata service could not start: the engine or the run config failed during the start. The specific reason is in the run's diagnosis.",
  "strataServe.exit.drainTimeout":
    "The Strata service stopped after using up the drain time: some requests were still pending and were cancelled.",
  "strataServe.exit.interrupted": "The Strata service was interrupted before it finished. You can start it again.",
  "strataServe.exit.endedAlone":
    "The Strata service ended on its own (without the app having stopped it) and was not left serving.",
  "strataServe.failure.finding":
    (p: { title: string; observation: string }) =>
      `${p.title}. ${p.observation}`,
  "strataServe.failure.exitCode":
    (p: { code: number }, f: BackendFormat) =>
      `The Strata service failed with exit code ${f.raw(p.code)}: the detail is in the run's diagnosis.`,
  "strataServe.failure.noExitCode":
    "The Strata service failed and left no recognisable exit code: the detail is in the run's diagnosis.",

  // ── engines/llama.rs ──
  "llamaProfile.field.exe": "the engine path",
  "llamaProfile.field.model": "the model path",
  "llamaProfile.issue.notLlamaServer": "The engine has to be the “llama-server.exe” file of llama.cpp.",
  "llamaProfile.issue.exeMissing": "This file does not exist.",
  "llamaProfile.issue.modelUnreadable": "This file cannot be read: it may be gone, or another program may have it open.",
  "llamaProfile.issue.notGguf": "This file is not a GGUF model or it is damaged.",
  "llamaProfile.issue.notAModel": "This file is an add-on for another model (vision, adapter…), not one you can talk to.",
  "llamaProfile.issue.notFirstShard": "This model is split into parts: choose the first one, the one with “-00001-of-”.",
  "llamaProfile.issue.missingShard":
    (p: { name: string }) =>
      `This model is missing a part: “${p.name}” is not in the same folder.`,
  "llamaProfile.issue.port":
    (p: { minimum: number }, f: BackendFormat) =>
      `The port cannot be lower than ${f.raw(p.minimum)}.`,
  "llamaProfile.notice.idleCard":
    (p: { cardGb: number; cardTotalGb: number; ramGb: number; ramTotalGb: number }, f: BackendFormat) =>
      `With these settings the card stays almost empty (about ${f.fixed1(p.cardGb)} of its ${f.fixed1(p.cardTotalGb)} GB) and the computer's memory almost full (about ${f.fixed1(p.ramGb)} of ${f.fixed1(p.ramTotalGb)} GB, plus what Windows already uses). It will be slower and the computer may run out of memory. Try putting more layers on the card or leaving them on automatic.`,

  // ── engines/split_proposal.rs ──
  "splitProposal.error.engineRunning": "An engine is running. Stop it first: the free memory is now what it leaves.",
  "splitProposal.error.invalid":
    (p: { reason: string }) =>
      `Fix the profile first. ${p.reason}`,
  "splitProposal.error.toolMissing":
    "This llama.cpp does not come with its calculation tool (llama-fit-params.exe). Nothing is suggested without it: the figures would not be reliable.",
  "splitProposal.error.toolTimeout": "The llama.cpp calculation tool did not answer in time.",
  "splitProposal.error.toolUnreadable": "The llama.cpp calculation tool answered something ForJalAI does not understand. It may be from a different version.",
  "splitProposal.error.cardNotResponding": "The graphics card does not respond. Restart the computer and try again.",
  "splitProposal.error.toolFailed":
    (p: { detail: string }) =>
      `The llama.cpp calculation tool failed: ${p.detail}`,
  "llamaProfile.error.wrongCard":
    "This llama.cpp is not for the graphics card of this computer: it would run on the processor alone.",
  "splitProposal.error.noCard": "This engine does not use the graphics card of this computer: the whole model goes into RAM and there is nothing to split.",
  "splitProposal.error.memoryUnknown": "The free memory could not be read, so nothing is suggested.",

  // ── engines/speed_test.rs y engines/speed_test_store.rs ──
  "speedTest.error.internal": "Something failed inside ForJalAI. Try again.",
  "speedTest.error.engineFailed": "The engine failed during the test.",
  "speedTest.error.engineFailedBecause":
    (p: { reason: string }) =>
      `The engine failed during the test. ${p.reason}`,
  "speedTest.error.engineStopped": "The engine was stopped from another screen before the end.",
  "speedTest.error.contextSmall":
    (p: { tokens: number; limit: number }, f: BackendFormat) =>
      `The test text (${f.count(p.tokens)} tokens) does not fit in this setup's context (${f.count(p.limit)}). Raise it and test again.`,
  "speedTest.error.request":
    (p: { reason: string }) =>
      `The engine did not complete the task. ${p.reason}`,
  "speedTest.error.noTimings": "The engine did not say how long it took: this version of llama.cpp cannot be used for the test.",
  "speedTest.error.shortAnswer":
    (p: { tokens: number; minimum: number }, f: BackendFormat) =>
      `The model wrote too little (${f.count(p.tokens)} tokens); at least ${f.count(p.minimum)} are needed to measure it.`,
  "speedTest.error.alreadyRunning": "A speed test is already running.",
  "speedTest.error.busy":
    (p: { operation: string }) =>
      `Wait for ${p.operation} to finish: it would distort the test.`,
  "speedTest.error.engineRunning": "An engine is running. Stop it before starting the test.",
  "speedTest.error.sameSettings": "Both setups are the same: there is nothing to compare.",
  "speedTest.error.storeUnusable":
    "The results file is damaged or comes from a newer version of ForJalAI. It has not been touched.",
  "speedTest.error.storeUnavailable": "The test results cannot be read or saved on this computer.",

  // ── engines/speed_test/tune_up.rs ──
  "tuneUp.error.gone": "That suggestion is no longer there. Tune again.",
  "tuneUp.error.tooSlow": (p: { minutes: number }, f: BackendFormat) =>
    `This model runs too slowly on your computer: tuning it does not fit in ${f.count(p.minutes)} minutes.`,
  "tuneUp.error.profileChanged":
    (p: { profile: string }) =>
      `The profile “${p.profile}” has changed since then, so it has not been touched. Tune it again.`,

  // ── engines/strata_service.rs ──
  "strataProfile.error.invalidId":
    (p: { id: string }) =>
      `The identifier “${p.id}” is not valid: use letters, numbers, “-” or “_”, start with a letter or number and do not go over 64 characters.`,
  "strataProfile.error.notFound":
    (p: { id: string }) =>
      `There is no profile with the identifier “${p.id}”.`,
  "strataProfile.error.idExists":
    (p: { id: string }) =>
      `There is already a profile with the identifier “${p.id}”. Use another one.`,
  "strataProfile.issue.notValid": "the profile is not valid",
  "strataProfile.error.cannotSave":
    (p: { first: string }) =>
      `The profile cannot be saved: ${p.first}`,
  "strataProfile.error.corrupted":
    (p: { id: string }) =>
      `The file of the profile “${p.id}” is damaged and has not been modified. Delete it from the application if you want to replace it.`,
  "strataProfile.error.schemaVersion":
    (p: { found: number }, f: BackendFormat) =>
      `The profile is saved with schema version ${f.raw(p.found)}, which this version of the application cannot read. Update the application.`,
  "strataProfile.error.tooLarge":
    "The profile file exceeds the maximum size allowed, so it was not read for safety. Delete it from the application if you want to replace it.",
  "strataProfile.error.storage":
    "The storage of profiles is not available right now (file in use or disk not accessible). Try again; whatever was saved is still intact.",
  "strataProfile.issue.invalidId":
    (p: { id: string }) =>
      `the identifier “${p.id}” does not meet the identifier policy`,
  "strataProfile.issue.nameEmpty": "the name cannot be empty",
  "strataProfile.issue.nameTooLong":
    (p: { limit: number }, f: BackendFormat) =>
      `the name cannot go over ${f.raw(p.limit)} characters`,
  "strataProfile.field.installRoot": "the installation root",
  "strataProfile.field.runConfig": "the run config",
  "strataProfile.field.family": "the family",
  "strataProfile.field.model": "the model",
  "strataProfile.issue.notAbsolute":
    (p: { field: string }) =>
      `${p.field} must be an absolute path`,
  "strataProfile.issue.traversal":
    (p: { field: string }) =>
      `${p.field} cannot contain traversal segments (“..”)`,
  "strataProfile.issue.selectorEmpty":
    (p: { field: string }) =>
      `${p.field} cannot be empty`,
  "strataProfile.issue.selectorTooLong":
    (p: { field: string; limit: number }, f: BackendFormat) =>
      `${p.field} cannot go over ${f.raw(p.limit)} characters`,
  "strataProfile.issue.selectorCharacters":
    (p: { field: string; selector: string }) =>
      `${p.field} “${p.selector}” contains characters outside the documented catalog`,
  "strataProfile.issue.contextOutOfRange":
    (p: { tokens: number; minimum: number; maximum: number }, f: BackendFormat) =>
      `the context (${f.raw(p.tokens)} tokens) is outside the documented range ${f.raw(p.minimum)}..${f.raw(p.maximum)}`,
  "strataProfile.issue.port":
    (p: { minimum: number }, f: BackendFormat) =>
      `the port cannot be lower than ${f.raw(p.minimum)}`,
  "strataProfile.issue.notAnInstallation":
    "this folder is not a complete Strata installation (its Python or “strata.py” is missing).",
  "strataProfile.issue.configUnreadable": "this file cannot be read as a Strata model configuration.",
  "strataProfile.issue.configNoContext":
    "this file does not say how much context the model starts with: it does not look like a configuration created by Strata.",

  "strataProfile.issue.unknownTuning": "there is a setting that this version of the app does not know",

  // ── engines/tuning.rs ──
  "tuning.issue.notOffered":
    (p: { id: string }) =>
      `This model does not accept the “${p.id}” setting with what you have chosen. Leave it on automatic.`,
  "tuning.issue.wrongValue": "This value is not valid.",
  "tuning.issue.outOfRange":
    (p: { minimum: number; maximum: number }, f: BackendFormat) =>
      `It must be between ${f.num(p.minimum)} and ${f.num(p.maximum)}.`,
  "tuning.issue.tooManyCards":
    (p: { maximum: number }, f: BackendFormat) =>
      `This model accepts at most ${f.raw(p.maximum)} ${p.maximum === 1 ? "card" : "cards"}.`,
  "tuning.issue.required": "This figure is missing: without it there is no telling how much memory to use.",

  // ── processes/diagnostics.rs ──
  "diagnosis.title.portInUse": "The port is already taken",
  "diagnosis.observation.portInUse": "the engine could not listen because the port it asked for was already in use",
  "diagnosis.possibleCause.portInUse":
    "possible cause (the logs do not identify the process that has it): another instance of the engine or another program has that port assigned.",
  "diagnosis.recommendation.portInUse":
    "if the app shows another engine or another instance running, stop that service from the app itself; if not, find the process that has the port (for example, run `netstat -ano | findstr :PORT` in a terminal and look for the PID in Task Manager) or change the port in the engine's profile. If the port was left blocked after an abrupt close, waiting a few seconds is usually enough.",
  "diagnosis.title.outOfMemory": "Not enough memory",
  "diagnosis.observation.outOfMemory": "the memory allocation that the engine was attempting failed",
  "diagnosis.possibleCause.outOfMemory":
    "possible cause (the logs do not distinguish between RAM and video memory, and it can be both): physical memory used up, a KV cache that is too large, an excessive context or the process's own memory limit.",
  "diagnosis.recommendation.outOfMemory":
    "close other heavy applications; reduce the context size or the number of GPU-accelerated layers in the engine's profile; and try a smaller or less quantised model. If the computer has a GPU, check in Task Manager whether the video memory reaches its maximum before blaming only the RAM: it can be either of them.",
  "diagnosis.title.cudaInitFailed": "Error initialising CUDA",
  "diagnosis.observation.cudaInitFailed": "the CUDA initialisation failed",
  "diagnosis.possibleCause.cudaInitFailed":
    "possible cause (the logs do not specify the CUDA error): NVIDIA driver missing, broken or incompatible with the CUDA version the engine was compiled for.",
  "diagnosis.recommendation.cudaInitFailed":
    "run `nvidia-smi` in a terminal: if it does not answer, install or reinstall the NVIDIA driver from the manufacturer's site; if it answers, check that the driver and the engine use compatible CUDA versions (the engine's documentation states its own) and try the CPU build if you cannot get it to work.",
  "diagnosis.title.noCudaDevice": "No CUDA devices are detected",
  "diagnosis.observation.noCudaDevice": "the engine found no CUDA-compatible GPU device",
  "diagnosis.possibleCause.noCudaDevice":
    "possible cause (the logs do not say what the system saw): the computer has no NVIDIA GPU, the engine is a build compiled without CUDA support, or the GPU is not visible to the driver.",
  "diagnosis.recommendation.noCudaDevice":
    "run `nvidia-smi` in a terminal to confirm that the system sees the GPU; if it does, check that the installed engine is the variant with CUDA support (there are CPU-only builds with the same name). The engine can keep working on the CPU, much more slowly.",
  "diagnosis.title.cardNotResponding": "The graphics card does not respond",
  "diagnosis.observation.cardNotResponding": "the graphics card driver rejected the work the engine sent it",
  "diagnosis.possibleCause.cardNotResponding":
    "possible cause (the logs do not say what triggered it): the driver hung because of a failure in this or another program that was using the card, and it has not recovered.",
  "diagnosis.recommendation.cardNotResponding":
    "restart the computer and start the engine again. If it happens again, update the driver from the card maker's site and remove any overclock you may have set.",
  "diagnosis.title.modelNotFound": "Model not found",
  "diagnosis.observation.modelNotFound": "the engine did not find the model it was asked for (file or identifier)",
  "diagnosis.possibleCause.modelNotFound":
    "possible cause (the logs do not always quote the full path): the model file is in another path, was moved or deleted, the drive where it lives is not connected, or the request asked for an identifier that the engine has not loaded.",
  "diagnosis.recommendation.modelNotFound":
    "check the path of the model file in the profile (open the file explorer and check that the file exists exactly as written) and that the drive or disk where it lives is connected. If the failure comes from a specific request, compare the requested identifier with the list of models that the engine itself shows.",
  "diagnosis.title.permissionDenied": "Access to a resource denied",
  "diagnosis.observation.permissionDenied":
    "the operating system denied access to a resource that the engine was trying to use",
  "diagnosis.possibleCause.permissionDenied":
    "possible cause (the logs do not always name the resource): the file or directory has no read permission for the user that runs the app, belongs to another user, lives in a protected location, or the antivirus protection prevents it from being opened.",
  "diagnosis.recommendation.permissionDenied":
    "check the permissions of the model's folder (right click → Properties → Security) and try copying the model to a folder of your own user; if the resource is the port or an executable, check the antivirus and the firewall. If the problem persists in several folders, the app should run without administrator rights: ask before raising privileges.",
  "diagnosis.title.modelFormatIncompatible": "Incompatible model format",
  "diagnosis.observation.modelFormatIncompatible":
    "the engine rejected the model file as incompatible (format, version or content)",
  "diagnosis.possibleCause.modelFormatIncompatible":
    "possible cause (the logs do not say what the engine expected): the file uses a newer format version than the installed engine, is corrupted or incomplete (interrupted download), or is not a model file.",
  "diagnosis.recommendation.modelFormatIncompatible":
    "check the size of the file against the one announced by its source (an incomplete download is usually the cause) and download it again if it does not match; if the file is correct, the engine build is too old for its format: update the engine or look for a model of an earlier compatible version.",
  "diagnosis.title.unrecognizedArgument": "Parameter not recognised by the engine",
  "diagnosis.observation.unrecognizedArgument": "the engine rejected an argument it received on its command line",
  "diagnosis.possibleCause.unrecognizedArgument":
    "possible cause (the argument's text is usually quoted in the record itself, but the pattern does not reproduce it here): the profile passed a parameter that this version of the engine does not know —renamed or added in another version— or contains a typo.",
  "diagnosis.recommendation.unrecognizedArgument":
    "find in the log the argument quoted next to the error and check it against the help of the installed version of the engine (run its executable with `--help` in a terminal); remove or correct that parameter in the profile. If you copied a profile from another version of the engine, some of its parameters may not exist.",
  "diagnosis.title.modelLoadFailed": "The engine could not load the model",
  "diagnosis.observation.modelLoadFailed": "the model load failed",
  "diagnosis.possibleCause.modelLoadFailed":
    "the logs do not specify the reason: it can be an incompatible format, not enough memory or a damaged file. The message immediately before or after, which this finding does not reproduce, usually makes it clear.",
  "diagnosis.recommendation.modelLoadFailed":
    "look in the log viewer for the line just before this error: the specific reason (format, memory, file) is usually there. With format: download the model again; with memory: reduce the context or use a smaller model. This diagnosis does not state which of the causes applies.",
  "diagnosis.observation.records":
    (p: { fact: string; matches: number; sequences: string; notes: readonly string[] }, f: BackendFormat) =>
      `The logs state that ${p.fact} (${f.raw(p.matches)} record(s): ${p.sequences}).${p.notes.map((note) => ` ${note}`).join("")}`,
  "diagnosis.note.capped":
    (p: { cited: number; matches: number }, f: BackendFormat) =>
      `Only the first ${f.raw(p.cited)} of ${f.raw(p.matches)} matches are cited.`,
  "diagnosis.note.truncated": "Some related record is truncated: the evidence may be incomplete.",

  // ── processes/error.rs ──
  "process.error.invalidExePath":
    (p: { path: string }) =>
      `The executable path “${p.path}” is not valid: it must be absolute and cannot contain null characters.`,
  "process.error.invalidWorkingDir":
    (p: { path: string }) =>
      `The working folder “${p.path}” is not valid: it must be absolute and cannot contain null characters.`,
  "process.error.invalidUnicode":
    "A text of the launch (path, argument or folder) contains a null character or cannot be represented safely for Windows. It was rejected.",
  "process.error.invalidEnvironment":
    (p: { name: string }) =>
      `The child's ENVIRONMENT cannot be represented safely for Windows: the variable “${p.name}” has an invalid name (empty, with a null character or with an inner “=”) or a value with null characters. The launch was rejected: no process was run.`,
  "process.error.executableNotFound":
    "The given executable does not exist or could not be opened. Check the engine's path in the settings.",
  "process.error.pipeSetup":
    "The pipes that capture the process output could not be created. No process was launched.",
  "process.error.processGone":
    "This process is no longer active: it ended or the object that controlled it was released.",
  "process.error.native":
    (p: { api: string; code: string }) =>
      `The Windows operation “${p.api}” failed (code ${p.code}).`,
  "process.error.injected":
    (p: { api: string }) =>
      `Failure injected on purpose in “${p.api}” (tests only).`,

  // ── processes/ipc.rs ──
  "supervisor.work.start": "start",
  "supervisor.work.stop": "stop",
  "supervisor.work.restart": "restart",
  "supervisor.work.startStrata": "start of Strata",
  "supervisor.work.startLlama": "start of llama.cpp",
  "supervisor.work.llamaVersions": "versions of llama.cpp",
  "llamaVersions.error.versionGone": (p: { version: string }) =>
    `Version ${p.version} of llama.cpp is no longer installed.`,
  "supervisor.work.checkLlama": "check of llama.cpp",
  "supervisor.error.invalidProfile": "The profile is not valid.",
  "supervisor.error.invalidProfileBecause":
    (p: { id: string; message: string }) =>
      `The profile “${p.id}” is not valid: ${p.message}`,
  "supervisor.error.pathsGone":
    (p: { id: string }) =>
      `The profile “${p.id}” points to paths that no longer exist on this computer.`,
  "supervisor.error.portInUse":
    (p: { port: number }, f: BackendFormat) =>
      `Port ${f.raw(p.port)} is already in use by another process, so nothing was started. Change the profile's port or close that process.`,
  "supervisor.error.portNotChecked":
    (p: { port: number }, f: BackendFormat) =>
      `The availability of port ${f.raw(p.port)} could not be checked. Nothing was started; try again.`,
  "supervisor.error.workInterrupted":
    (p: { what: string }) =>
      `The control work (${p.what}) was interrupted unexpectedly. No process was left managed without control.`,
  "supervisor.error.portTakenOnRestart":
    (p: { port: number }, f: BackendFormat) =>
      `Port ${f.raw(p.port)} was taken by another process when the previous run was stopped, so the new profile was not launched. Close that process or change the port.`,
  "supervisor.error.portNotCheckedOnRestart":
    (p: { port: number }, f: BackendFormat) =>
      `The availability of port ${f.raw(p.port)} could not be checked after stopping the previous run; the new profile was not launched. Try again.`,
  "supervisor.service.portNotOwnedYet":
    (p: { port: number }, f: BackendFormat) =>
      `Port ${f.raw(p.port)} is not yet demonstrably owned by the managed engine (it is not listening yet or another process has it). Its API was not queried.`,
  "supervisor.service.portLost":
    (p: { port: number }, f: BackendFormat) =>
      `Port ${f.raw(p.port)} stopped being owned by the managed engine during the query; the data received was discarded.`,
  "supervisor.service.generationChanged":
    "The managed engine changed generation during the query; the data received was discarded.",
  "supervisor.service.runStopped": "The managed run stopped during the query; the data received was discarded.",
  "supervisor.service.notLlama":
    "The service answered on the managed port but did not identify itself as llama.cpp; the models were discarded.",
  "supervisor.service.notStrata":
    "The service answered on the managed port but did not identify itself as Strata; the models were discarded.",
  "supervisor.service.notBasalt":
    "The service answered on the managed port but did not identify itself as Basalt; the models were discarded.",

  // ── processes/supervisor.rs ──
  "supervisor.error.alreadyActive":
    "There is already a managed process alive or in transition. Stop it or restart it before starting it again.",
  "supervisor.error.spawnFailed":
    (p: { detail: string }) =>
      `The managed process could not be created: ${p.detail}`,
  "supervisor.error.stoppedDuringStart":
    "The process was created just as its stop was requested; it was ended at once and nothing is left running.",
  "supervisor.last.logReaders":
    (p: { error: string }) =>
      `The log readers could not be launched: ${p.error}`,
  "supervisor.last.watcher":
    (p: { error: string }) =>
      `The thread that watches the start could not be launched: ${p.error}`,
  "supervisor.last.endedStarting":
    (p: { pid: number; code: number }, f: BackendFormat) =>
      `The process (PID ${f.raw(p.pid)}) ended unexpectedly during the start (code ${f.raw(p.code)}).`,
  "supervisor.last.jobNotQueried":
    (p: { pid: number; error: string }, f: BackendFormat) =>
      `The Job Object membership could not be queried (PID ${f.raw(p.pid)}): ${p.error}. Availability cannot be claimed.`,
  "supervisor.last.notOwned":
    (p: { pid: number }, f: BackendFormat) =>
      `The supervisor does not own the process (PID ${f.raw(p.pid)}) during the start; availability cannot be claimed.`,
  "supervisor.last.notReady":
    (p: { timeout: string }) =>
      `The service did not become available in ${p.timeout}`,
  "supervisor.last.endedReady":
    (p: { pid: number; code: number }, f: BackendFormat) =>
      `The process (PID ${f.raw(p.pid)}) ended unexpectedly while it was available (code ${f.raw(p.code)}).`,

  // ── system/dependencies.rs ──
  "probe.python.unixName":
    (p: { minor: number }, f: BackendFormat) =>
      `name python3.${f.raw(p.minor)} of the executable in the PATH`,
  "probe.python.dll":
    (p: { minor: number }, f: BackendFormat) =>
      `python3${f.raw(p.minor)}.dll next to the executable`,
  "probe.python.storeAlias": "Microsoft Store alias (WindowsApps component in the path)",
  "probe.python.stateUnknown":
    (p: { error: string }) =>
      `its state could not be checked: ${p.error}`,
  "probe.python.reparsePoint": "reparse point (link or junction) of the hardened scope",
  "probe.python.emptyFile": "0-byte file (Microsoft Store alias or another resumer)",
  "probe.python.notAFile": "it is not a file",

  // ── system/ipc.rs ──
  "probe.error.failed":
    (p: { error: string }) =>
      `The system probe task could not be completed: ${p.error}`,

  // ── system/nvml.rs ──
  "probe.gpu.reasons":
    (p: { items: readonly string[] }) =>
      `${p.items.join("; ")}`,
  "probe.gpu.nameUnreported": "the GPU name was not reported",
  "probe.gpu.nameUnreadable":
    (p: { error: string }) =>
      `the GPU name cannot be read: ${p.error}`,
  "probe.gpu.vramUnreported": "the total VRAM was not reported (0)",
  "probe.gpu.vramUnreadable":
    (p: { error: string }) =>
      `the total VRAM cannot be read: ${p.error}`,
  "probe.gpu.freeVramUnreadable":
    (p: { error: string }) =>
      `the free VRAM cannot be read: ${p.error}`,
  "probe.gpu.capabilityImplausible":
    (p: { major: number; minor: number }, f: BackendFormat) =>
      `implausible compute capability (${f.raw(p.major)}.${f.raw(p.minor)}): declared unknown`,
  "probe.gpu.capabilityUnreadable":
    (p: { error: string }) =>
      `the compute capability cannot be read: ${p.error}`,
  "probe.gpu.driverUnreported": "the driver version was not reported",
  "probe.gpu.driverUnreadable":
    (p: { error: string }) =>
      `the driver version cannot be read: ${p.error}`,
  "probe.gpu.cudaApiUnreadable":
    (p: { error: string }) =>
      `the driver's CUDA API cannot be read: ${p.error}`,
  "probe.gpu.pciUnreported": "the GPU's PCI bus was not reported",
  "probe.gpu.pciUnreadable":
    (p: { error: string }) =>
      `the GPU's PCI bus cannot be read: ${p.error}`,
  "probe.note.nvmlUnavailable":
    (p: { error: string }) =>
      `NVML not available (is the NVIDIA driver missing or not installed?): ${p.error}`,
  "probe.note.nvmlEnumeration":
    (p: { error: string }) =>
      `NVML was initialised but the GPU enumeration failed: ${p.error}`,

  // ── system/real.rs ──
  "probe.note.pathCapped":
    (p: { limit: number }, f: BackendFormat) =>
      `The PATH has more than ${f.raw(p.limit)} entries; the dependency probe only processed the first ones.`,
  "probe.note.macLibraries":
    "macOS has no known library search paths declared: the shared library checks report that there was nowhere to search",
  "probe.note.osName": "the system does not report its name",
  "probe.note.windowsBuild":
    (p: { build: string }) =>
      `the reported Windows build (${p.build}) is not a number: the comparable OS version is declared unknown`,
  "probe.note.osVersion": "the system does not report its version",
  "probe.note.cpuModel": "the CPU model cannot be read",
  "probe.note.logicalCores": "the number of logical cores cannot be read",
  "probe.note.physicalCores": "the number of physical cores cannot be determined",
  "probe.note.ramTotal": "the total RAM cannot be read",
  "probe.note.ramAvailable": "the available RAM cannot be read",
  "probe.note.dataFolder":
    "the app's data folder is not determined: the free disk space cannot be tied to a volume",
  "probe.volume.kindUnknown":
    "the system does not report the volume type (SSD or mechanical): it is declared unknown",
  "probe.volume.notMounted":
    (p: { path: string }) =>
      `no mounted volume contains the path (${p.path}): the type and the free space cannot be determined`,
  "probe.note.windowsCards":
    (p: { status: string }) => `Windows did not give the list of graphics cards (${p.status})`,
  "probe.gpu.windowsNvidia":
    "Windows sees this card, but its driver does not answer: which engines it supports is unknown",
  "probe.gpu.windowsPartial": "Windows does not give all the details of this card",
  "probe.note.macIntelGpu":
    "GPU detection on Intel Macs is pending (IOKit is not implemented at this stage)",
  "probe.gpu.appleIntegrated":
    "Apple Silicon integrated GPU: the commercial name cannot be read without IOKit and NVIDIA driver concepts do not apply; the reported memory is the unified memory (= system RAM), not dedicated VRAM",
  "probe.note.noDrm":
    "sysfs does not expose /sys/class/drm: the detection of non-NVIDIA GPUs could not be carried out",
  "probe.note.drmNvidia":
    (p: { number: number }, f: BackendFormat) =>
      `DRM card card${f.raw(p.number)} with an NVIDIA vendor detected through sysfs without an NVML reading: details unknown`,
  "probe.gpu.sysfs":
    "detected through sysfs: the commercial name and the free VRAM are not exposed in sysfs",
  "probe.gpu.sysfsNvidia":
    "NVIDIA GPU detected through sysfs (PCI vendor) without NVML available: name, VRAM, compute capability and driver versions are unknown",

  // ── ui_text.rs ──
  "common.data.literal":
    (p: { text: string }) =>
      `${p.text}`,

  // ── system/live.rs (T6) ──
  "live.error.failed":
    (p: { error: string }) =>
      `The state of this computer could not be read: ${p.error}`,
  "live.reason.firstReading": "Measuring… this takes two readings.",
  "live.reason.memoryUnknown": "Windows does not report this.",
  "live.reason.processGone": "The engine has just ended.",
  "live.reason.engineNotListed": "Windows does not say how much this engine uses.",
  "live.reason.notMounted": "This folder is not on any connected drive right now.",
  "live.reason.diskNotListed": "Windows does not measure the activity of this drive.",
  "live.reason.notSupported": "The card does not report this.",
  "live.reason.notReported":
    (p: { error: string }) =>
      `This could not be read from the card: ${p.error}`,
  "live.reason.gpuDriver":
    (p: { error: string }) =>
      `There is no graphics card that can be read: ${p.error}`,
  "live.reason.noGpu": "There is no graphics card that can be read.",
  "live.reason.counterFailed":
    (p: { status: string }) =>
      `The Windows counter is not responding (${p.status}).`,
  "live.reason.windowsOnly": "This can only be read on Windows.",
  "live.reason.jobFailed":
    (p: { error: string }) =>
      `The engine's processes could not be checked: ${p.error}`,

  // ── performance.rs (T6) ──
  "performance.error.storage":
    (p: { code: string }) =>
      `The saved conversations could not be read (${p.code}).`,
  "performance.error.write":
    (p: { error: string }) =>
      `The file could not be saved: ${p.error}`,
  "performance.error.failed":
    (p: { error: string }) =>
      `The operation could not be completed: ${p.error}`,

  // ── project_links.rs (T16) ──
  "projectPage.error.none": "This page does not have an address yet.",
  "projectPage.error.open": (p: { address: string }) =>
    `Your browser could not be opened. The address is ${p.address}`,

  // ── conversation_export.rs (T8) ──
  "conversation.export.storage":
    (p: { code: string }) =>
      `The conversation could not be read (${p.code}).`,
  "conversation.export.write":
    (p: { error: string }) =>
      `The file could not be saved: ${p.error}`,
  "conversation.export.failed":
    (p: { error: string }) =>
      `The operation could not be completed: ${p.error}`,

  // ── app_update.rs (T16) ──
  "update.problem.noConnection": "There is no connection to GitHub. Check the Internet and try again.",
  "update.problem.limitedUntil": (p, f) =>
    `GitHub limits the queries of each Internet connection, and they are used up. Try again from ${f.time(p.untilMs)}.`,
  "update.problem.noAnswer": (p) =>
    `GitHub did not answer as expected (${p.code}). Try again in a while.`,
  "update.problem.gone": "That version can no longer be installed from here. Download it from its page.",
  "update.problem.busy": (p) => `Wait for ${p.what} to finish.`,
  "update.problem.disk": (p) => `It could not be saved to the disk: ${p.error}`,
  "update.problem.cancelled": "You stopped the download halfway.",
  "update.problem.changed":
    "What was downloaded is not what its author published, so it was not installed. Try again and, if it keeps happening, do not install it.",
  "update.problem.notDownloaded": (p) => `It could not be downloaded. ${p.reason}`,
  "update.problem.blocked": (p) => `Windows did not let the installer open: ${p.error}`,

  // ── closing.rs (T16) ──
  "closing.reason.own": "It was a ForJalAI bug.",
  "closing.reason.native": "Something that is not part of ForJalAI failed: in Windows or in the graphics card's software.",
  "closing.reason.memory": "The window stopped working because the computer ran out of memory.",
  "closing.reason.window": "The window stopped working.",
  "closing.reason.unknown":
    "It closed abruptly, with no time to note why. That happens when the computer runs out of memory or when it is closed from the Task Manager.",
  "closing.detail.own": (p) =>
    [p.message, p.place === "" ? "" : `(${p.place})`].filter((part) => part !== "").join(" "),
  "closing.detail.native": (p) => `${p.code} in ${p.module}`,
  "report.title.closings": "Closed by a failure",
  "report.closing.none": "None.",
  "report.closing.plain": (p, f) => `${f.dateTime(p.atMs)} · ForJalAI ${p.version} · ${p.reason}`,
  "report.closing.detailed": (p, f) =>
    `${f.dateTime(p.atMs)} · ForJalAI ${p.version} · ${p.reason} ${p.detail}`,

  // ── system/report.rs (T6) ──
  "report.error.failed":
    (p: { error: string }) =>
      `The report could not be prepared: ${p.error}`,
  "report.data.unknown": "not available",
  "report.data.size": (p: { bytes: number }, f: BackendFormat) => `${f.gib1(p.bytes)} GB`,
  "report.title.app": "Application",
  "report.title.machine": "Computer",
  "report.title.engines": "Engines installed by ForJalAI",
  "report.title.run": "Last engine run",
  "report.title.checks": "Checks",
  "report.title.logs": "Recent logs (no conversations)",
  "report.app.version": (p: { version: string }) => `ForJalAI ${p.version}`,
  "report.app.system":
    (p: { name: string; version: string }) =>
      `System: ${p.name} (${p.version})`,
  "report.machine.cpu":
    (p: { name: string; physical: string; logical: string }) =>
      `Processor: ${p.name} · cores: ${p.physical} · threads: ${p.logical}`,
  "report.machine.ram":
    (p: { total: string; available: string }) =>
      `Memory: ${p.total} · available: ${p.available}`,
  "report.machine.disk": (p: { free: string }) => `ForJalAI's drive, free: ${p.free}`,
  "report.machine.gpu":
    (p: { name: string; memory: string; driver: string; cuda: string; capability: string }) =>
      `Card: ${p.name} · memory: ${p.memory} · driver: ${p.driver} · CUDA: ${p.cuda} · compute capability: ${p.capability}`,
  "report.machine.gpuOther":
    (p: { name: string; memory: string; driver: string; architecture: string }) =>
      `Card: ${p.name} · memory: ${p.memory} · driver: ${p.driver} · architecture: ${p.architecture}`,
  "report.machine.noGpu": "Card: none from NVIDIA",
  "report.machine.gpuUnknown": "Card: could not be checked",
  "report.engine.installed":
    (p: { engine: string; version: string }) =>
      `${p.engine} ${p.version}`,
  "report.engine.none": "None",
  "report.run.state": (p: { state: string }) => `State: ${p.state}`,
  "report.run.counters":
    (p: { starts: number; ready: number; stops: number; restarts: number; unexpected: number }, f: BackendFormat) =>
      `Starts: ${f.raw(p.starts)} · ready: ${f.raw(p.ready)} · stops: ${f.raw(p.stops)} · restarts: ${f.raw(p.restarts)} · unexpected ends: ${f.raw(p.unexpected)}`,
  "report.run.uptime":
    (p: { seconds: number }, f: BackendFormat) =>
      `Running time: ${f.raw(p.seconds)} s`,
  "report.run.exitCode":
    (p: { code: number }, f: BackendFormat) =>
      `Exit code: ${f.raw(p.code)}`,
  "report.run.lastError": (p: { error: string }) => `Last failure: ${p.error}`,
  "report.checks.none": "The logs do not point to any known problem.",
  "report.checks.incomplete": "Some logs are missing: there may be a problem that does not show here.",
  "report.logs.withheld":
    (p: { count: number }, f: BackendFormat) =>
      `Lines left out: ${f.raw(p.count)}. They were written when the engine could already chat.`,
  "report.logs.older":
    (p: { count: number }, f: BackendFormat) =>
      `Older lines not included: ${f.raw(p.count)}.`,
  "report.logs.none": "There are no logs to include.",
  "report.logs.line":
    (p: { source: string; message: string }) =>
      `[${p.source}] ${p.message}`,
};
