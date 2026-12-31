/** Engine Studio · "Process supervisor" (T3b, phase 4a-2). English. */
import type { supervisor as es } from "./supervisor.es";

export const supervisor: typeof es = {
  title: "Process supervisor",
  description:
    "Only processes started by ForJalAI. External engines started by the user (e.g. Basalt) are not managed and do not appear here: they are queried separately, read-only.",
  querying: "Querying…",
  refresh: "Refresh",
  unavailableTitle: "Supervisor not available",
  unavailableDescription:
    "The supervisor's real state only exists inside the desktop app; in the development browser there is no backend to query.",
  commandRejected: "Control command rejected",
  running: (title) => `Running: ${title}`,
  stop: "Stop",
  restart: "Restart",
  start: "Start",
  startEllipsis: "Start…",
  stopFirst: "Stop the running engine to start another one.",
  confirmStart: (title) => `Start “${title}” now?`,
  confirmStartNote: "Starting loads a model into memory and keeps the computer busy while the engine is alive.",
  recheck: {
    strata:
      "The backend checks the installation, the model configuration and the port again at start; if anything has changed, the command is rejected without launching anything.",
    basalt:
      "The backend checks paths, Python and the port again at start; if anything has changed since the profile was saved, the command is rejected without launching anything.",
    "llama-cpp":
      "The backend checks the engine, the model, the settings and the port again at start; if anything has changed, the order is rejected without launching anything.",
  },
  externalBefore: "An external engine is answering at",
  externalAfter:
    ". If the managed engine is launched as well, the same model may be loaded twice and double the VRAM and RAM use.",
  samePort: " The profile also uses that same port: the start will be rejected because the port is in use.",
  noExternal: (port) => `No external engine is answering on the configured port${port !== null ? ` (${port})` : ""}.`,
  confirmYes: "Yes, start",
  checkedAtStart: (engine) => `${engine} profiles are checked at start.`,
  validity: {
    checking: "Checking the selected profile against the backend…",
    valid: "Profile checked: valid paths, Python, port and arguments.",
    invalid: "The backend rejects this profile: fix it in the profile studio.",
    unknown: "The profile's validity could not be checked in this session.",
  },
  validateFailed: (error) => `The selected profile could not be validated: ${error}`,
  watchExhausted: (seconds) =>
    `The transition did not finish after ${seconds} s of watching (the longest the backend itself allows). The supervisor keeps working; press “Refresh” to query again.`,
  state: "State",
  generation: "Generation",
  pid: "Managed PID",
  runProfile: "Run profile",
  strataProfile: (id) => `${id} (Strata profile)`,
  queryingService: "checking the service state…",
  profileGone: (id) => `${id} (profile no longer exists)`,
  uptime: "Uptime",
  lastExitCode: "Last exit code",
  queried: "Queried",
  neverChecked: "never",
  serviceEngine: "Service engine",
  model: "Model",
  port: "Port",
  strataServiceFailed: (error) => `The Strata service state could not be read: ${error}`,
  startsAccepted: "Starts accepted",
  stops: "Stops",
  restarts: "Restarts",
  timesReady: "Times available",
  unexpectedEnds: "Unexpected terminations",
};
