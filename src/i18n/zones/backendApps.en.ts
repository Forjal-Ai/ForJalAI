/**
 * English for `backendApps.es.ts` (T9, phase 2): same codes and data; the type comes from
 * the Spanish file.
 */
import type { backendApps as es } from "./backendApps.es";

export const backendApps: typeof es = {
  // ── apps/config.rs ──
  "app.config.empty": "Nothing has been pasted.",
  "app.config.tooLong": "It is too long to be an app's settings.",
  "app.config.badJson":
    "It cannot be understood: a brace, a comma or a quote may be missing. Copy the whole of it again.",
  "app.config.noServers":
    "There is no app there. Copy the part that starts with “mcpServers”, or the command that starts with npx or uvx.",
  "app.config.remote": "It lives on the Internet, not on your PC, and ForJalAI only uses the ones that run here.",
  "app.config.noCommand": "It does not say which command starts it.",
  "app.config.badArgs": "The details of its command cannot be understood.",
  "app.config.loadsCode": (p) =>
    `The variable “${p.name}” would make something else run, and the window that confirms the command would not show it. Remove it and paste it again.`,
  "app.error.elsewhere":
    "It brings parts that do not come from npm but from another place nobody checks. It has not been installed.",
  "app.error.changesCode": (p) =>
    `The program of one of the two is in “${p.folder}”, and the other can change that folder: it would decide what it does. Make it read only, here or in “${p.name}”.`,
  "app.config.badVariables": "Its variables cannot be understood: each one is a name and a text.",
  "app.config.shell":
    "It starts through a Windows console or a script, and that way it could run anything. Look in its instructions for a command with npx or uvx.",
  "app.config.docker":
    "It needs Docker, and ForJalAI does not use it. Look in its instructions for a command with npx or uvx.",
  "app.config.installs": (p) =>
    `With “${p.command}” something different could be installed each time, and there would be no telling what you accepted. Look in its instructions for a command with npx or uvx.`,
  "app.config.runtime": (p) =>
    `It needs “${p.command}”, and ForJalAI only knows how to use Node and Python. Look in its instructions for a command with npx or uvx.`,
  "app.config.option": (p) =>
    `Its command has “${p.option}”, and ForJalAI does not accept that option.`,
  "app.config.notPackage": (p) =>
    `“${p.package}” is not a package published on npm or PyPI, and ForJalAI installs nothing from anywhere else.`,
  "app.config.badVersion": (p) =>
    `It asks for version “${p.version}”, which can change on its own. Give an exact one, or remove it.`,

  // ── apps/cards.rs, fetch.rs, install.rs, plan.rs, secrets.rs, confirm.rs ──
  "app.error.noName": "No usable name comes out of that one: it needs letters or numbers.",
  "app.error.notSaved": (p) => `It could not be saved: ${p.error}`,
  "app.error.noInternet": "The Internet could not be reached. Check your connection and try again.",
  "app.error.noPackage": "That package does not exist, or that version does not.",
  "app.error.noSpace": "There is no room left on the disk.",
  "packages.error.notOfficial":
    "One of the packages does not come from the npm registry, and ForJalAI only installs from there. Nothing was changed.",
  "packages.error.stopped": "It was cancelled.",
  "packages.error.tooLong": "It did not finish in 10 minutes and was stopped. Try again.",
  "packages.error.tooBig": "The project is too big for ForJalAI to install its packages. Do it in its folder with npm install.",
  "packages.error.changed": "The packages in the folder changed in the meantime, and they were not touched. Try again.",
  "packages.error.inUse":
    "Something is using them. Close whatever you have running from this project (its server, for example) and try again.",
  "packages.error.offline": "There is no Internet connection. Try again when there is.",
  "packages.error.failed": (p) => `They could not be installed: ${p.error}`,
  "app.error.stopped": "Stopped: nothing has been installed.",
  "app.error.installFailed": (p) => `It could not be installed: ${p.error}`,
  "app.error.noProgram": "It was downloaded, but there is no program to start inside it.",
  "app.error.inUse": (p) => `Its files are in use: ${p.error}`,
  "app.error.programGone": (p) => `Its program is no longer where it was: ${p.path}`,
  "app.error.programFolder": (p) =>
    `Confined, it cannot start from its program's folder. ${p.reason}`,
  "app.error.notInstalled": "It is not installed yet.",
  "app.error.noNode": "It is missing Node, which is what makes it work. Install it again.",
  "app.error.keysUnreadable":
    "The saved keys cannot be read: Windows only opens them with the account that saved them. Type them again.",
  "app.error.keysNotSaved": "The key could not be saved.",
  "app.error.orderTooLong":
    "Its command is so long that it cannot be shown whole, and ForJalAI does not start what it cannot show you.",

  // ── protected/apps.rs ──
  "app.error.already": "You already have it.",
  "app.error.blank": "Some detail of its command still has to be filled in.",
  "app.error.changedMeanwhile": "It changed while you were looking at it. Look at it again.",
  "app.error.folderInside": (p) =>
    `It already has “${p.folder}”, and one folder cannot go inside another. Remove that one first.`,
  "app.error.gone": "It is no longer in the list.",
  "app.error.manyFolders": (p, f) => `It can be given ${f.raw(p.limit)} folders at most.`,
  "app.error.needsFolder": "Give it a folder first: without one it has nothing to read.",
  "app.error.notReady": "It is not ready to be used: look at it in “Apps”.",
  "app.error.programMissing": (p) =>
    `The program “${p.program}” cannot be found. Install it, or type its full path.`,
  "app.error.tooLate": "It is no longer waiting for your permission.",
  "app.error.unconfirmed": "The way it starts has changed: you have to confirm it again.",
  "app.trouble.cancelled": "It was stopped.",
  "app.trouble.changed": "One of its tools has changed since you looked at it.",
  "app.trouble.died": "It closed on its own. Its log usually says why.",
  "app.trouble.nonsense": "Its answers cannot be understood: it may not be an app for models.",
  "app.trouble.notStarted": (p) => `It could not start: ${p.reason}`,
  "app.trouble.off": "Apps are turned off.",
  "app.trouble.refused": (p) => `It says it cannot: ${p.reason}`,
  "app.trouble.silent": "It did not answer in time. Try again: some take longer the first time.",
  "app.trouble.tooLong": "It answered with something too long.",
  "app.trouble.version": "It speaks a version ForJalAI does not know yet.",

  // ── apps/cage.rs ──
  "app.cage.container": (p) => `Windows could not set up its confinement (${p.code}).`,
  "app.cage.gone": (p) => `The folder is no longer there: ${p.folder}`,
  "app.cage.notYours": (p) =>
    `That folder is not yours, and Windows does not let you give permission on it: ${p.folder}`,
  "app.cage.noPermissions": (p) =>
    `The disk that folder is on does not keep permissions, so a confined app could not get in: ${p.folder}`,
  "app.cage.failed": (p, f) =>
    `Windows did not allow giving it permission on ${p.folder} (error ${f.raw(p.code)}).`,
};
