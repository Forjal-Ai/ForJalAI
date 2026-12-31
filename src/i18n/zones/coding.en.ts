import type { Messages } from "../es";

const files = (count: number) => (count === 1 ? "1 file" : `${count} files`);

export const coding: Messages["coding"] = {
  title: "Code",
  chooseTitle: "Which project do you want to work on?",
  chooseText:
    "The model can read what you choose, suggest changes and try them in a copy. Nothing is written until you apply it.",
  openFolder: "Open a folder…",
  openZip: "Open a .zip…",
  recent: "Recent",
  opening: "Opening…",
  unlist: "Remove from the list. The folder is not touched",
  unlistOf: (name) => `Remove ${name} from the list`,
  unlisted: (name, conversations) =>
    `“${name}” is no longer in the list. Its folder has not been touched${
      conversations === 0
        ? "."
        : conversations === 1
          ? ", and its conversation is kept: it comes back when you open it again."
          : `, and its ${conversations} conversations are kept: they come back when you open it again.`
    }`,
  desktopOnly: "This page only works in the desktop app.",
  dialog: {
    folder: "Choose the project folder",
    zip: "Choose the project .zip",
    zipType: ".zip file",
  },

  create: {
    open: "Start a new one…",
    name: "What will it be called?",
    placeholder: "my-website",
    create: "Create",
    where: "It will be created here",
    choose: "Change the place…",
    chooseTitle: "Where do you want to create the project?",
    usual: "Back to Documents",
  },

  projectMenu: (name) => `Project ${name}: switch or close`,
  close: "Close the project",
  waitTurn: "Wait for the answer to finish.",
  unreadable: "Its conversations are still here, but the model cannot read it.",
  tryAgain: "Try again",

  files: "Files",
  conversations: "Conversations",
  fileTree: "Project files",
  refresh: "Read the files again",
  loadingFolder: "Reading…",
  emptyFolder: "Empty folder",
  moreFiles: (count: string) => `…and ${count} more, not shown here. The model does see them.`,
  readMark: "The model has read it in this conversation",
  hiddenCount: (count, more) => `${more ? "More than " : ""}${count} hidden`,
  showHidden: "Show one…",
  hideHidden: "Stop showing hidden files",
  hiddenHint:
    "They are keys, passwords and folders that only take up space. The model does not see them. If you show one, it can read it until you close the project.",
  show: "Show",
  showFile: (name) => `Show ${name} to the model`,
  shownMark: "It was hidden: you have shown it until the project is closed",
  lock: {
    hidden: "Hidden: the model does not see it",
    link: "It is a link to somewhere else: it is not followed",
    cloud: "It is only in the cloud: download it so that it can be read",
  },

  welcomeTitle: "What shall we do with this project?",
  welcomeLine:
    "Ask anything or request a change. You will see what the model reads and which lines it wants to change, and you decide.",
  suggestionsLabel: "Ideas to get started",
  suggestions: [
    { label: "What it does", text: "What does this project do and how is it organised?" },
    { label: "Where it starts", text: "Which file does this project start running from?" },
    { label: "Fix a bug", text: "Fix this: " },
    { label: "Add something", text: "Add " },
    { label: "Where something is", text: "In which file and line is it decided " },
  ],
  empty: {
    welcomeTitle: "What shall we create?",
    welcomeLine: "The folder is empty. Say what you want, and the model suggests the files.",
    suggestions: [
      { label: "A web page", text: "Create a web page for " },
      { label: "A program", text: "Write a program that " },
      { label: "A game", text: "Create a simple game, in a web page, of " },
      { label: "A document", text: "Write a document, in Markdown, about " },
    ],
  },

  powers: {
    title: "What it can do in this project",
    hint: "Whatever you leave off, it asks every time.",
    label: (state) => `Permissions in this project: ${state.toLowerCase()}`,
    asks: "Always asks",
    writes: "Writes on its own",
    runs: "Runs on its own",
    both: "Writes and runs",
    write: {
      title: "Write without asking",
      text: "When it finishes answering, its changes are saved in your folder. Sometimes it fixes something when you were only asking: each change can be undone.",
      zip: "A .zip is never written to. When you apply the first change you choose a folder, and from there it can.",
    },
    run: {
      title: "Run without asking",
      text: "Programs and tests, in a copy of the project with its packages: they do not touch your files, see nothing else on the PC and have no Internet. Installing packages is always asked.",
      nothing: "There is nothing to run them with. Add it below.",
    },
    with: "What it can run",
    languages: { node: "JavaScript and TypeScript", python: "Python" },
    ready: "Ready",
    missing: "Not here",
    add: (size) => `Add (${size})`,
    addOf: (name) => `Add ${name}`,
    remove: "Remove",
    removeOf: (name) => `Remove ${name}`,
    downloading: (percent) => `Downloading… ${percent}%`,
    preparing: "Getting it ready…",
    cancel: "Cancel",
    failed: (reason) => `It could not be changed: ${reason}`,
  },

  run: {
    permission: {
      label: "The model wants to run this",
      command: "The command",
      lasting: "Always in this project",
      lastingHint: "It will not ask again in this project. You can change it in the permissions, below the message box",
      reach:
        "In a copy of the project with its changes, and confined: it does not touch your files, sees nothing else on the PC and has no Internet.",
    },
    wants: "Wants to run",
    waiting: "waiting for your permission",
    running: "Running",
    ran: "Ran",
    notDone: "Not run",
    good: "fine",
    exited: (code) => `it ended with an error (code ${code})`,
    tooLong: "it did not finish: it was stopped after a minute",
    endless: "it kept writing without end: it was stopped",
    lacking: "it needs a package that is not installed",
    noTests: "there were no tests to run",
    said: "What the program wrote. It is not kept: it is only shown now.",
    saidNothing: "It wrote nothing.",
    notKept: "What the program wrote is not kept.",
    count: (times, fine) =>
      times === 1
        ? `It ran 1 thing, ${fine ? "fine" : "with an error"}`
        : `It ran ${times} things, the last one ${fine ? "fine" : "with an error"}`,
    failed: {
      shell: "it asked for things only a console has, and there is none here",
      install: "it wanted to download packages, and there is no Internet here",
      installFirst: "the packages have to be installed first",
      notInstalled: "they could not be installed",
      noPip: "Python packages have to be installed by you",
      otherManager: "the packages of this project are not installed with npm",
      download: "it wanted to download a program and run it",
      server: "it is a server: it never ends",
      browser: "it needs a browser, and there is none here",
      noProgram: "that program cannot be used here",
      noPackage: "it belongs to a package that is not installed",
      noScript: "that is not in package.json",
      badPath: "that folder is not in the project",
      noNode: "there is nothing to run JavaScript with: add it in the project's permissions",
      noPython: "Python is missing: add it in the project's permissions",
      tooBigToRun: "the project is too big to copy",
      noSpace: "there is no room left on the disk",
      notRun: "it could not start",
    },
  },

  packages: {
    title: "Project packages",
    ready: (count) => (count === 1 ? "The one it asks for, installed" : `All ${count} it asks for, installed`),
    missing: (count, total) =>
      count === total
        ? count === 1
          ? "The one package.json asks for is missing"
          : `All ${total} that package.json asks for are missing`
        : `${count} of the ${total} that package.json asks for ${count === 1 ? "is" : "are"} missing`,
    other: (count, manager) =>
      `${count} missing. This project uses ${manager}: install ${count === 1 ? "it" : "them"} yourself in its folder with ${manager} install.`,
    install: "Install",
    installHint:
      "They are downloaded from npm into your folder (node_modules and package-lock.json). Nothing they bring is run.",
    noNode: "Installing them needs JavaScript and TypeScript: add it right here, in the permissions.",
    cancel: "Cancel",
    preparing: "Getting the packages ready…",
    copying: (percent) => `Copying the packages… ${percent}%`,
    downloading: (size) => `Installing… ${size}`,
    permission: {
      label: "The model wants to install packages",
      labelRemove: "The model wants to remove packages",
      add: "New in the project",
      missing: "package.json asks for them and they are not here",
      remove: "It removes",
      declared: "The ones you already have, in case something is missing",
      command: "The command:",
      check: "Check that the names are the ones you expect. A model can get them wrong, and some people publish packages with similar names.",
      reach:
        "They are downloaded from npm in confinement, without running anything they bring, and only versions more than three days old. They reach your folder when its package.json asks for them.",
    },
  },

  steps: {
    label: "What it has done",
    files: (count, steps) =>
      `It looked at ${files(count)} in ${steps === 1 ? "1 step" : `${steps} steps`}`,
    only: (steps) => (steps === 1 ? "It took 1 step" : `It took ${steps} steps`),
    reading: (percent) => `Reading… ${percent}%`,
    root: "the project",
    looking: (place) => `Looking at what is in ${place}`,
    looked: (place, count) => `Looked at what is in ${place} · ${count}`,
    fileCount: (count, text) => (count === 1 ? "1 file" : `${text} files`),
    searching: (text) => `Searching for “${text}”`,
    searched: (text, count) => `Searched for “${text}” · ${count}`,
    results: (count, text) =>
      count === 0 ? "nothing" : count === 1 ? "1 result" : `${text} results`,
    inPlace: (place) => `in ${place}`,
    opening: (path) => `Reading ${path}`,
    opened: (path) => `Read ${path}`,
    lines: (from, to) => (from === to ? `line ${from}` : `lines ${from} to ${to}`),
    changing: (path) => `Suggesting a change in ${path}`,
    changed: (path) => `Suggested changing ${path}`,
    creating: (path) => `Suggesting creating ${path}`,
    created: (path) => `Suggested creating ${path}`,
    asked: (name) => `Asked for “${name}”`,
    cut: "cut short",
    cutHint: "There was more than it can be given at once",
    dropped: "no longer in front of it",
    droppedHint: "Not everything fitted: it only remembers that it looked at this",
    droppedCount: (count) => `${count} no longer in front of it`,
    cancelled: "stopped",
    failed: {
      notFound: "it does not exist",
      outside: "it leads outside the project: it was not read",
      link: "it is a link: it is not followed",
      hidden: "it is hidden: it was not read",
      cloud: "it is only in the cloud",
      wrongKind: "it is not a file",
      tooBig: "it is over 1 MB",
      notText: "it is not text",
      document: "it is a document: it can be read, not changed",
      password: "it has a password",
      tooOld: "it comes from a Word that is too old",
      damaged: "it is damaged",
      noText: "there is nothing written in it",
      noReader: "it is a picture, and this Windows is missing its text reader",
      tooLong: "it is too large",
      inUse: "another program is using it",
      denied: "Windows does not allow reading it",
      unreadable: "it could not be read",
      badPath: "that path is not valid: it was not read",
      badArguments: "it was asked for incorrectly",
      unknownTool: "there is no such thing",
      repeated: "it had already asked for it several times",
      exists: "it already exists",
      many: "that text is in the file several times",
      nowhere: "the text it wanted to change is not like that in the file",
      same: "the new text was the same as the old one",
      encoding: "it has letters that this file cannot store",
      cutShort: "that much did not fit at once",
      notSaved: "the suggestion could not be saved",
      stopped: "it was stopped",
      internal: "it failed",
    },
    failedOther: "it could not be done",
  },
  stopped: {
    toolLimit: "It reached the maximum number of steps and answered with what it knew.",
    toolRepeat:
      "It kept asking for the same thing. It was stopped and answered with what it knew.",
    toolErrors: "It failed five times in a row. It was stopped and answered with what it knew.",
    toolRoom:
      "What it wanted to write does not fit in this model. Ask for it in parts, or give it more room in Engines.",
    toolDenied:
      "You said no twice: it could not ask for anything else and answered with what it knew.",
  },

  changes: {
    label: "Suggested changes",
    summary: (total, waiting) =>
      waiting === 0
        ? `${total} files, already decided`
        : waiting === total
          ? `It suggests changes in ${total} files`
          : `It suggests changes in ${total} files. ${waiting} left to decide`,
    applyAll: (count) => `Apply all ${count}`,
    undoAll: (count) => `Undo all ${count}`,
    unpackAll: "Save and apply all…",
    untested: "These changes have not been tested.",
    note: "Nothing is written to your folder until you press “Apply”. It can be undone afterwards. To have them saved without asking, see the permissions, below the message box.",
    willWrite: "They are saved in your folder when it finishes, because it can write without asking here.",
    notWritten:
      "These were not saved on their own: you had not allowed it yet, the answer did not finish, the last thing it ran failed or the file does not allow it. You decide.",
    zipNote:
      "A .zip is never changed. When you apply the first change you choose an empty folder: ForJalAI saves the whole project there and you carry on with it.",
    changeIn: (path) => `Change in ${path}`,
    linesOf: (path) => `Lines that change in ${path}`,
    newFile: "new file",
    show: "Show the lines",
    hide: "Hide the lines",
    showAll: (rows) => `Show all ${rows} lines`,
    showLess: "Show less",
    noNewline: "(no line break at the end)",
    apply: "Apply",
    applyIn: (path) => `Apply the change in ${path}`,
    reject: "No",
    rejectIn: (path) => `Do not apply the change in ${path}`,
    undo: "Undo",
    undoIn: (path) => `Undo the change in ${path}`,
    applied: "Applied",
    rejected: "Not applied",
    undone: "Undone",
    waitAnswer: "Wait for the answer to finish",
    moved:
      "The file has changed since the model read it. This is what would change now: look at it before applying it.",
    unpack: "Save and apply…",
    unpackIn: (path) => `Save the project in a folder and apply the change in ${path}`,
    unpackTitle: "Choose an empty folder for the project",
    saveCopy: "Save what was there before somewhere else…",
    saveCopyTitle: "Save what was there before the change",
    copySaved: (name) => `Saved as ${name}.`,
    writing: "Writing a change…",
    writingIn: (path) => `Writing ${path}`,
    lines: (count, text) => (count === 1 ? "1 line" : `${text} lines`),
    proposedMark: "The model suggests changing it",
    appliedMark: "Changed in this conversation",
  },

  noTools:
    "This model does not know how to ask for files, so it cannot read or change the project. Try another one.",
  unknownTools:
    "This engine does not say whether its model knows how to ask for files, and coding needs that. Try updating the engine, or choose another model.",
  chooseModel: "Choose another model",

  small: (lines) =>
    `About ${lines} lines of code fit in this model at once, counting the conversation. You can still ask, but in a medium project it will forget the first things it reads.`,
  smallTechnical: (tokens) =>
    `The context of this profile is ${tokens} tokens: not much for coding.`,
  measure: "See how much fits",
  measureHint: "It stops the model for a few seconds.",
  measuring: "Working out how much fits…",
  larger: (times) => `It can be given ${times} times more room.`,
  largerTechnical: (tokens) => `${tokens} tokens of context fit.`,
  eightBits:
    "To make it fit, the conversation will be kept in less detail (in 8 bits). It is not known whether it answers worse that way.",
  apply: "Give it and load again",
  applyEightBits: "Give it with 8 bits and load again",
  leave: "Leave it as it was",
  profileChanged: "You changed that profile after this was worked out, so it was left alone.",
  noLarger: "No more fits on this PC with this model.",
  reload: "Load the model again",
  measureFailed: (reason) => `It could not be worked out: ${reason}`,
  fourBits:
    "This profile keeps the conversation in 4 bits (q4_0). The llama.cpp documentation warns that the model handles files worse that way. You can change it in Engines.",
  engines: "Go to Engines",
};
