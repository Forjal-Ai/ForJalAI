import type { notices as es } from "./notices.es";

export const notices: typeof es = {
  closing: {
    title: "Last time, ForJalAI closed unexpectedly",
    saved: "Your conversations are saved.",
    report: "See the report",
    reportHint: "It goes with the support report, in System › Diagnosis. It is never sent on its own.",
    dismiss: "Got it",
  },
  crash: {
    title: "Something failed in this window",
    text: "Your conversations are saved. Reopen ForJalAI to carry on; if you had a model loaded, you will have to load it again.",
    reopen: "Reopen ForJalAI",
    reopening: "Closing…",
    copy: "Copy what failed",
    byHand: "It could not close on its own. Close it with the X and open it again.",
    detail: "What failed",
  },
  update: {
    title: "There is a new version of ForJalAI",
    text: (next, current) =>
      `You can move from ${current} to ${next}. ForJalAI will close for a moment and open again; your conversations, settings and models stay as they are.`,
    reload: "You will have to load the current model again.",
    textByHand: (next, current) =>
      `${next} is out, and you have ${current}. This copy cannot update itself: download it from its page.`,
    install: "Update",
    later: "Not now",
    news: "What's new",
    page: "Go to its page",
    downloading: (done, total) => `Downloading… ${done} of ${total}`,
    closing: "ForJalAI is closing now to update…",
    waitAnswer: "You can update once the model finishes answering.",
    waitDownload: "You can update once the current download finishes.",
    row: "New versions",
    found: (version) => `There is a newer one than yours: ${version}.`,
    foundOn: (version, day) => `There is a newer one than yours: ${version}, from ${day}.`,
    upToDate: (when) => `You have the latest. Checked on ${when}.`,
    notAsked: "Not checked yet.",
    checking: "Asking GitHub…",
    check: "Check now",
    auto: "Tell me when there is a new version",
    autoHint:
      "When it opens, ForJalAI asks GitHub which one is the latest. It sends nothing of yours, and it is only installed if you want it.",
  },
};
