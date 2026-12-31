import type { FilesMessages } from "./files.es";

/** Attached files ForJalAI reads: PDF, Word, Excel, PowerPoint, CSV and ZIP (T13). */
export const files: FilesMessages = {
  attach: "Attach files",
  attachTitle:
    "Attach files: PDF, Word, Excel, PowerPoint, CSV, ZIP, images, text and code. You can paste a screenshot with Ctrl+V.",
  dropHint: "Drop here to attach files",
  ask: "Ask about a PDF, a spreadsheet, an image…",
  pages: (count, text) => (count === 1 ? "1 page" : `${text} pages`),
  slides: (count, text) => (count === 1 ? "1 slide" : `${text} slides`),
  rows: (count, text) => (count === 1 ? "1 row" : `${text} rows`),
  sheets: (count, text) => (count === 1 ? "1 sheet" : `${text} sheets`),
  files: (count, text) => (count === 1 ? "1 file" : `${text} files`),
  reading: "Reading…",
  readingOf: (now, total) => `Reading ${now} of ${total}…`,
  open: (name) => `See what was read from ${name}`,
  stop: (name) => `Stop reading ${name}`,
  waiting: "It will be sent as soon as the files have been read.",
  scanned: "Read from an image: some word or figure may be wrong.",
  unread: (count, text) =>
    count === 1
      ? "On 1 page there is an image that could not be read."
      : `On ${text} pages there is an image that could not be read.`,
  cut: "It is very long and the end is missing.",
  skipped: (count, names) =>
    count === 1 ? `${names} was not read.` : `${count} files were not read: ${names}`,
  moreSkipped: (count) => `And ${count} more not read.`,
  tooBig: (name, max) => `“${name}” is over ${max}. Attach only the part you need.`,
  tooMany: (max) => `A question can take ${max} files.`,
  noTools:
    "This model cannot search inside files: it will only read the beginning of what you attached.",
  otherModel: "Choose another model",
  picture: {
    pasted: "screenshot",
    sent: "Images in the question",
    open: (name) => `See ${name} full size`,
    gone: (name) => `${name} is no longer there`,
    sees: "Sees images",
    seesLarge: "Sees images; misreads small print",
    missing: (model, size) => `To see images, ${model} is missing a file of ${size}.`,
    waitDownload: "Another download is running. When it ends, you can get what it needs to see.",
    download: "Download",
    downloading: (done, total) => `Downloading: ${done} of ${total}.`,
    thenSend: "Your question is sent by itself when it ends.",
    meanwhile: "Meanwhile, you can write the question.",
    blind: (model) => `${model} only reads text.`,
    otherSees: (model, several) => `${model} can see the ${several ? "images" : "image"}.`,
    otherWouldSee: (model, size) => `${model} can, if you download a file of ${size} for it.`,
    askOther: (model) => `Ask ${model}`,
    letters: "Read only the text",
    lettersHint: "Windows reads whatever is written in the image, and the model gets that text",
    failed: (model, several) =>
      `${model} cannot see the ${several ? "images" : "image"} right now.`,
    opening: "The model is loading so that it can see. You can send now: the message goes out by itself.",
    queued: "As soon as the model can see, the message goes out by itself.",
    unknown: (name) =>
      `“${name}” cannot be opened as an image. Open it with another program and save it as JPG or PNG.`,
    heic: (name) =>
      `“${name}” is a HEIC photo, from an iPhone, and cannot be opened. Open it with Windows Photos and save it as JPG.`,
  },
  view: {
    title: (name) => `What was read from ${name}`,
    about: "This is what the model can read. The file itself is not kept.",
    close: "Close",
    page: (number) => `Page ${number}`,
    slide: (number) => `Slide ${number}`,
    line: (number) => `From line ${number}`,
    documents: "Files inside it",
    empty: "There is nothing written on this page.",
    firstRows: (shown, total) => `The first ${shown} rows of ${total}`,
    more: "It is very long: not all of it is shown here.",
    loading: "Opening…",
    gone: "What was read from this file is no longer there.",
    failed: "What was read could not be opened.",
  },
  steps: {
    allFiles: "the files",
    searching: (what, place) => `Searching for “${what}” in ${place}`,
    searched: (what, place, count) => `Searched for “${what}” in ${place} · ${count}`,
    found: (count, text) =>
      count === 0 ? "not there" : count === 1 ? "found in 1 place" : `found in ${text} places`,
    opening: (name) => `Reading ${name}`,
    opened: {
      page: (name, from, to) =>
        from === to ? `Read page ${from} of ${name}` : `Read ${name}, pages ${from} to ${to}`,
      slide: (name, from, to) =>
        from === to ? `Read slide ${from} of ${name}` : `Read ${name}, slides ${from} to ${to}`,
      part: (name, from, to) =>
        from === to ? `Read part ${from} of ${name}` : `Read ${name}, parts ${from} to ${to}`,
    },
    counting: "Doing a sum on the table",
    counted: "Did a sum on the table",
    looked: (what, steps) => `Looked at ${what} in ${steps === 1 ? "1 step" : `${steps} steps`}`,
    counts: (count) => (count === 1 ? "Did 1 sum" : `Did ${count} sums`),
    failed: {
      notFound: "there is no file with that name",
      badQuery: "it was not written correctly",
      tooSlow: "it was too heavy",
    },
  },
};
