import type { Messages } from "../es";

const files = (count: number) => (count === 1 ? "1 file" : `${count} files`);
const skills = (count: number) => (count === 1 ? "1 skill" : `${count} skills`);
const conversations = (count: number) =>
  count === 1 ? "1 conversation" : `${count} conversations`;
const projects = (count: number) => (count === 1 ? "1 project" : `${count} projects`);

const places = (inChats: number, inProjects: number) =>
  [
    ...(inChats === 0 ? [] : [conversations(inChats)]),
    ...(inProjects === 0 ? [] : [projects(inProjects)]),
  ].join(" and ");

export const skillTexts: Messages["skills"] = {
  title: "Skills",
  description: "Instructions the model loads when a task needs them. Other programs use them too.",
  desktopOnly: "This page only works in the desktop app.",
  loading: "Looking at your skills…",
  loadFailed: "Your skills could not be read",
  note: "A skill guides the model, but gives it no permissions. You turn it on in each conversation, from the message box.",
  noPermission: "A skill guides the model, but gives it no permissions.",

  emptyTitle: "Teach your models how you like things done",
  emptyText:
    "Minutes in your format, a quote with your rates, an email in your tone. You write it once, and the model reads it when it is needed.",
  emptyExample: "Start with an example",

  add: "Add",
  addFolder: "From a folder…",
  addZip: "From a .zip…",
  addKnown: "From other programs",
  addKnownHint: "Any there are in your user folder, such as those in .agents/skills",
  looking: "Searching…",
  dialog: {
    folder: "Choose the skill folder",
    zip: "Choose the skill .zip",
  },
  foundNone: "There is no skill there. It needs a file called SKILL.md.",
  knownNone:
    "There are none in the folders where other programs keep them (such as .agents/skills).",
  foundTitle: (count) => (count === 1 ? "There is 1 skill" : `There are ${count} skills`),
  foundText: "Look at each one before adding it.",
  foundKnown: "You already have it",
  look: "See it",
  lookAt: (name) => `See “${name}”`,
  back: "Back",
  addTitle: (name) => `Add “${name}”`,
  replaceTitle: (name) => `Replace “${name}” with this one`,
  replaces: "You already have one with this name. This one replaces it, and stays on wherever it was.",
  replace: "Replace mine",
  from: (place) => `From ${place}`,
  added: (name) => `“${name}” added. Turn it on from the message box.`,
  saved: (name) => `“${name}” saved.`,
  updated: (name) => `“${name}” updated.`,
  kept: (name) => `You keep your “${name}”. If it changes again, you will be told.`,
  removed: (name) => `“${name}” removed.`,

  written: "Written here",
  runsTag: "Has programs: they are not run",
  changedTag: "The original has changed",
  touchedTag: "Off: it was changed from outside",
  origin: (place, count) => `From ${place} · ${files(count)}`,
  goneOrigin: (place, count) => `From ${place}, no longer there · ${files(count)}`,
  ownFiles: (count) => files(count),
  onIn: (inChats, inProjects) => `on in ${places(inChats, inProjects)}`,
  seeChanges: "See what changes",
  seeChangesOf: (name) => `See what changes in “${name}”`,
  seeTouched: "Look at it",
  seeTouchedOf: (name) => `Look at it: “${name}”`,
  view: "See",
  viewOf: (name) => `See “${name}”`,
  more: (name) => `More actions for “${name}”`,
  edit: "Change it",
  remove: "Remove",
  removeOf: (name) => `Remove “${name}”`,
  removeAsk: (name, inChats, inProjects, written) =>
    `Remove “${name}”? ${
      inChats + inProjects === 0
        ? "It is not on anywhere."
        : `It is on in ${places(inChats, inProjects)}: it will be turned off there.`
    } ${written ? "It was written here: there is no other copy." : "The original is not touched."}`,

  whatModelReads: "What the model will read",
  filesTab: (count) => `Files (${count})`,
  needs: (what) => `It says it needs: ${what}`,
  warnings: {
    runs: "It has programs, or asks to run one. ForJalAI does not run them: the model will tell you which part cannot be done here.",
    asksTools: "It asks for permission to use tools from other programs. Here it gets nothing.",
    invisible:
      "It has characters you cannot see, which may hide orders. They are marked below: be wary if you do not know why they are there.",
    renamed: "Its name could not be used to call it, so it has been given a similar one.",
    longDescription:
      "It takes more than 1,024 letters to say when to use it: the model will only see the beginning.",
    leftOut: (count) =>
      count === 1
        ? "There was 1 hidden file (keys, passwords, git copies…): it is not copied."
        : `There were ${count} hidden files (keys, passwords, git copies…): they are not copied.`,
    long: "It is very long: it may not fit in a model with little room.",
  },
  hiddenChar: (code) => `Character you cannot see: ${code}`,
  touchedNote:
    "Someone changed its files outside ForJalAI, so it was turned off. This is what it says now. If you are happy with it, it goes back on wherever it was.",
  accept: "Accept it",
  noText: "It is not text: it is not shown here.",
  textCut: "It is longer: only the beginning is shown here.",

  changedTitle: (name) => `“${name}” has changed`,
  changedText: "ForJalAI keeps using its own copy until you decide.",
  changedSame: "Right now it is the same as yours.",
  keepMine: "Keep mine",
  update: "Update",
  fileAdded: "new file",
  fileRemoved: "no longer there",
  binaryChanged: "It has changed, and it is not text: it is not shown here.",

  write: "Write one",
  writeTitle: "Write a skill",
  editTitle: (name) => `Change “${name}”`,
  example: "Start with an example",
  name: "Name",
  nameHint: "Lowercase letters, numbers and hyphens. You call it like this: /name",
  nameFixed: "The name does not change: with another one it would be a different skill.",
  when: "When to use it",
  whenHint: (used, max) =>
    `It is all the model sees until it loads the skill: say what it does and in which cases. ${used} of ${max}.`,
  body: "Instructions",
  bodyHint: "Write it as you would explain it to someone doing it for the first time.",
  fits: (model) => `It fits easily in ${model}.`,
  fitsTight: (model, percent) =>
    `It takes ${percent}% of what fits in ${model}: there will be less room to talk.`,
  fitsNot: (model) => `It is too long for ${model}: it will not be able to load it.`,
  tokens: (count) => `About ${count} tokens.`,
  save: "Save",
  saving: "Saving…",
  discardAsk: "Discard what you have written?",
  keepWriting: "Keep writing",
  discard: "Discard it",
  missing: "The name, when to use it or the instructions are missing.",
  sample: {
    name: "meeting-minutes",
    description:
      "Writes the minutes of a meeting from loose notes. Use it when asked for minutes or a summary of a meeting.",
    body: `# Meeting minutes

1. Start with “MINUTES” and the people who attended, separated by commas.
2. One line per agreement, starting with the name of whoever is in charge, in capitals.
3. If an agreement has no date, write “no date”. Do not make one up.
4. If something important is missing, ask for it at the end in a single line.

## Example

MINUTES
Present: Ana, Luis

LUIS: send the quote, before the 14th
ANA: book the room, no date`,
  },

  picker: {
    none: "Skills",
    count: (count) => skills(count),
    label: (count) => (count === 0 ? "Skills: none on" : `Skills: ${count} on`),
    inChat: "Skills in this conversation",
    inProject: "Skills in this project",
    hint: "The model loads the one it needs. With “Use”, you load it.",
    hintManual: "This model cannot load them on its own: press “Use” on the one you want.",
    untested: "It could not be tested with this engine.",
    asksInProject:
      "In a project, ForJalAI first asks the model which one applies: each answer takes a few seconds longer.",
    many: (count) =>
      `With more than ${count} on, ForJalAI first asks the model which one applies: each answer takes a little longer.`,
    empty:
      "You do not have any yet. They are instructions for a task: minutes in your format, a quote with your rates…",
    emptyAction: "Add or write one",
    loadedTag: "loaded",
    loadedHint: "The model already has it, and it applies to the whole conversation",
    use: "Use",
    useOf: (name) => `Use “${name}” in the next question`,
    called: "in this question",
    toggle: (name) => `Turn on “${name}”`,
    manage: "Manage skills",
    touched: "It was changed from outside: it is off.",
    lookTouched: "Look at it",
    fromProject: "The ones the project brings",
    fromProjectHint: "Whoever made the project wrote them. Look at them before turning them on.",
    projectChanged: "It has changed: it was turned off.",
    lookFirst: "Look at it and turn it on",
    turnOn: "Turn it on",
    turnOnUse: "Turn it on and use it",
    failed: (reason) => `It could not be changed: ${reason}`,
    chips: "Skills for this question",
    drop: (name) => `Do not use “${name}” in this question`,
    placeholder: (name) => `Say what you want it to do with “${name}”`,
    slash: "Skills you can use",
    slashOff: "off: it will be turned on",
  },

  steps: {
    loadedCount: (count) => `Loaded ${skills(count)}`,
    usedCount: (count) => `With ${skills(count)}`,
    loading: (name) => `Loading “${name}”`,
    loaded: (name) => `Loaded “${name}”`,
    called: (name) => `You gave it “${name}”`,
    reading: (path, name) => `Reading ${path}, from “${name}”`,
    read: (path, name) => `Read ${path}, from “${name}”`,
    failed: {
      noRoom: "it does not fit in this model",
      unknownSkill: "it is not on",
      notLoaded: "it had not been loaded",
      notFound: "it is not one of its files",
      changed: "it was changed from outside: it was not read",
      notText: "it is not text",
    },
    quoted: (name) => `“${name}”`,
    and: " and ",
    nothingRuns: (names, count) =>
      `${names} ${count === 1 ? "asks" : "ask"} to run a program and ForJalAI has not done it. If the answer gives its result, it is made up.`,
  },
};
