import type {
  BackendFormat,
  ExpertsFit,
  RamGpuFit,
  RamOrUnified,
  backend as es,
} from "./backend.es";

const answersWord = (n: number) => (n === 1 ? "answer" : "answers");

const published = (
  p: { tokensPerSecond: number; test: string; hardware: string },
  f: BackendFormat,
  tail: string,
) => `${f.num(p.tokensPerSecond)} tok/s (${p.test}; ${p.hardware}). Not a figure for this computer: ${tail}.`;

const NOT_APPLIED = {
  otherFamily: "your card is not from the same family as the one in the measurement",
  notAllInCards: "on your computer it does not fit entirely in the cards, as it did in the measurement",
  fitIncomplete:
    "it cannot be fully checked that it fits entirely in your cards: the conversation memory is not documented for this model",
};

// ── Shared phrases of the assistants (4b-2) ──
const yourCards = (n: number, f: BackendFormat) =>
  n === 1 ? "your graphics card" : `your ${f.raw(n)} graphics cards`;

const contextLargest = (
  p: { model: string; kv: string; maxContext: number },
  f: BackendFormat,
  split: string,
) =>
  `The largest round context that fits in the plan for ${p.model}: the “${p.kv}” KV cache is calculated PER POSITION with the figure documented in the guide (converted to its correct unit: cell × attention layers + documented drafter) × context (one request at a time), with the documented reserves taken off. The family's maximum is ${f.count(p.maxContext)} tokens.${split} ESTIMATED: none of these figures is a measurement; the detail of the formula (how many GB of conversation go to cards and how many to RAM) is in the memory split.`;

const kvUnknown = (p: { kv: string; model: string; context: number }, f: BackendFormat) =>
  `The documentation gives no figure in bytes per position (token) for the “${p.kv}” KV in ${p.model}: the context stays at the documented default (${f.count(p.context)}).`;

const estimateByFile = (
  weights: string,
  p: { vramReserveMib: number; ramReserveMib: number },
  f: BackendFormat,
) =>
  `This is an estimate: the weights are taken as roughly the size of the model file (${weights}), and compared with the VRAM of the chosen cards plus the available RAM, minus a margin of reserves (${f.raw(p.vramReserveMib)} MiB of VRAM + ${f.raw(p.ramReserveMib)} MiB of RAM). The KV cache grows with the context and its size per token is not documented for every model, so it is not included in the figure (the suggested context is the documented default and you can raise it in advanced mode).`;

const DOES_NOT_FIT = "it does not fit in the normal documented fit";
const NO_UNIFIED = "(this computer has no unified memory: the documented alternative does not apply)";
const HYBRID = "(the hybrid modes the source documents are decided by Strata's setup)";

const expertsRule = (p: ExpertsFit, f: BackendFormat) =>
  `Documented rule: RAM ≥ ${f.gb(p.expertsGb)} GB of experts in shard 1 + ~${f.gb(p.headroomGb)} GB of headroom = ${f.gb(p.neededGb)} GB; this computer has ${f.gb(p.ramGb)} GB of RAM.`;

const ramGpu = (p: RamGpuFit, f: BackendFormat) =>
  `Needs ${f.gb(p.ramNeededGb)} GB of RAM and ${f.gb(p.gpuNeededGb)}+ GB of GPU (documented figures); this computer has ${f.gb(p.ramGb)} GB of RAM and ${f.gb(p.vramGb)} GB of dedicated VRAM`;

const ramOrUnified = (p: RamOrUnified, f: BackendFormat) =>
  `Needs ${f.gb(p.ramNeededGb)} GB of RAM or ${f.gb(p.unifiedNeededGb)} GB of unified memory (documented figures)`;

export const backend: typeof es = {
  // Reasons (Simple).
  "recommender.reason.coding": "Its author says it is good for coding.",
  "recommender.reason.codingProven": (p, f) =>
    `It can code: it completed ${f.count(p.done)} of ${f.count(p.of)} of ForJalAI's test tasks.`,
  "recommender.reason.codeSpecialist": "It specialises in coding.",
  "recommender.reason.longDocuments": (p, f) =>
    `It can read long documents (up to about ${f.int(p.pages)} pages).`,
  "recommender.reason.tools": "It can use tools and carry out multi-step tasks.",
  "recommender.reason.reasoning": "It is designed to reason step by step.",
  "recommender.reason.images": "It understands images: photos, screenshots and scanned papers.",
  "recommender.reason.tableFromDisk":
    "Part of the file (a lookup table) is read from the disk as needed: according to its documentation that is how it normally works, and it uses no memory on the cards or the computer.",
  "recommender.reason.downloaded": "It is already downloaded on this computer.",
  "recommender.reason.downloadSize": (p, f) => `About ${f.dec1(p.gb)} GB has to be downloaded.`,
  "recommender.reason.engineInstalled": (p) => `${p.engine} is already installed.`,
  "recommender.reason.engineForCard": (p) =>
    `${p.engine} is built only for the type of graphics card you have.`,
  "recommender.reason.topPublished": "According to its author, it is among the fastest on cards like yours.",

  // Speed in plain words.
  "recommender.speed.measured": (p, f) =>
    `On your computer it has answered at about ${f.int(p.tokensPerSecond)} tokens per second (a token is a piece of a word), based on your last ${f.int(p.answers)} ${answersWord(p.answers)}.`,
  "recommender.speed.allInCards": "It fits entirely in your graphics cards: the fastest.",
  "recommender.speed.cardsAndRam": "It uses your graphics cards and the computer's memory.",
  "recommender.speed.mostlyRam": "It runs mostly on the computer's memory: slower.",
  "recommender.speed.withDiskReads": "It needs to read part of the model from the disk: the slowest.",

  // Memory it will use.
  "recommender.memory.cards": (p, f) =>
    `about ${f.dec1(p.cardsGb)} GB of your graphics cards (estimate)`,
  "recommender.memory.cardsAndRam": (p, f) =>
    `about ${f.dec1(p.cardsGb)} GB of your graphics cards and ${f.dec1(p.ramGb)} GB of the computer's memory (estimate)`,
  "recommender.memory.ram": (p, f) =>
    `about ${f.dec1(p.ramGb)} GB of the computer's memory (estimate)`,
  "recommender.memory.authorTotal": (p, f) =>
    `${f.gb(p.totalGb)} GB between graphics cards and computer memory, according to its author`,
  "recommender.memory.authorRam": (p, f) =>
    `${f.gb(p.ramGb)} GB of the computer's memory, according to its author`,
  "recommender.memory.authorCards": (p, f) =>
    `${f.gb(p.cardsGb)} GB of your graphics cards, according to its author`,
  "recommender.memory.authorCardsAndRam": (p, f) =>
    `${f.gb(p.cardsGb)} GB of your graphics cards and ${f.gb(p.ramGb)} GB of the computer's memory, according to its author`,

  // Cautions.
  "recommender.caution.codingNoData": "Its model card does not say explicitly that it is good for coding.",
  "recommender.caution.codingProven": (p, f) =>
    `For coding, ${p.better.replace(" / ", " or ")} is better: this one completed ${f.count(p.done)} of ${f.count(p.of)} of ForJalAI's test tasks.`,
  "recommender.caution.spanishProven": (p, f) =>
    `It makes more mistakes in Spanish than others: it got ${f.count(p.done)} of ${f.count(p.of)} test questions right.`,
  "recommender.caution.slowHere": (p, f) =>
    `It will be very slow here: to write each word it has to read ${f.gb(p.ramGb)} GB from the computer's memory.`,
  "recommender.caution.tightRam": (p, f) =>
    `It will be a tight fit: once loaded, ${f.gb(p.leftGb)} GB of memory would be left for everything else.`,
  "recommender.caution.noImages": "It cannot see images in ForJalAI.",
  "recommender.caution.noRoomForImages":
    "It sees images, but this computer has no room for what it needs to see them.",
  "recommender.caution.smallPrint": "It may misread the small print in a screenshot.",
  "recommender.caution.imagesWithoutCard":
    "Without a graphics card, looking at each image will take it a while: how long has not been measured.",
  "recommender.caution.visionMissing": (p, f) =>
    `To see images it is missing ${f.dec1(p.gb)} GB, which are downloaded when you start.`,
  "recommender.criterion.codingProven": "Coding tasks, tested by ForJalAI",
  "recommender.criterion.spanishProven": "Questions in Spanish, tested by ForJalAI",
  "recommender.value.proven": (p, f) => `${f.count(p.done)} right out of ${f.count(p.of)}`,
  "recommender.criterion.triedSpeed": "Speed on ForJalAI's test computer",
  "recommender.value.triedSpeed": (p, f) =>
    `${f.gb(p.tokensPerSecond)} tokens per second ${p.place}. On yours it will be different`,
  "recommender.tried.inCard": "with the whole model on the card",
  "recommender.tried.shared": "shared between the card and the computer's memory",
  "recommender.tried.processor": "with no card, on the processor alone",
  "recommender.source.triedSpeed":
    "Measured by ForJalAI: Ryzen 5 5600X with DDR4-3200 memory and an 8 GB Radeon RX 6650 XT, with llama.cpp 1.2.0 (2026-12-26). It only orders the models that have this figure among themselves.",
  "recommender.source.proven": "ForJalAI's tests with the same file that is downloaded. They do not depend on the computer.",
  "recommender.caution.mediumDocuments": "It handles medium-sized documents, not very long ones.",
  "recommender.caution.contextNoData": "Its model card does not say how much text it can read at once.",
  "recommender.caution.toolsNoData": "Its model card does not say whether it can use tools.",
  "recommender.caution.reasoningNoData":
    "Its model card does not say whether it is designed to reason step by step.",
  "recommender.caution.codeSpecialistOtherUses":
    "It is designed for coding: it does less well at other uses.",
  "recommender.caution.earlierVersion":
    "What you have is an earlier version of this file published by its author; the app uses it as it is.",
  "recommender.caution.ownLicence": (p) =>
    `It has its own licence (${p.licence}): read it before using it.`,
  "recommender.caution.conversationMemoryUndocumented":
    "The memory the conversation takes is not documented for this model: the check only covers the model.",

  "recommender.caution.partlyInRam":
    "It does not fit entirely on your graphics card: part of it will go in the computer's memory and it will answer more slowly.",
  "recommender.caution.noCardMemory":
    "No graphics card with its own memory was found: it will answer with the processor and the computer's memory, more slowly.",
  "recommender.caution.lowRamCopy": (p, f) =>
    `On this computer, getting it ready also writes a ${f.gb(p.gb)} GB copy to the disk.`,

  // Why it is not recommended.
  "recommender.exclusion.engineIncompatible": (p) => `${p.engine} does not work on this computer.`,
  "recommender.exclusion.engineUnverified": (p) =>
    `It could not be checked whether ${p.engine} works on this computer.`,
  "recommender.exclusion.noCard": "None of this computer's graphics cards can be used by this engine.",
  "recommender.exclusion.cannotEstimate":
    "It could not be estimated whether it fits in this computer's memory.",
  "recommender.exclusion.doesNotFit": "It does not fit in this computer's memory.",
  "recommender.exclusion.needsRoom": (p, f) =>
    `It does not fit right now: ${f.gb(p.missingGb)} GB of free memory are missing. It would fit after closing programs you are not using.`,
  "recommender.exclusion.diskFull": "Its download does not fit on the disk.",

  // Advanced: file already downloaded.
  "recommender.presentNote.pinned": (p) =>
    `File at ${p.path}: name, header and size match the version pinned in the table (commit ${p.commit}). Its fingerprint is not recalculated.`,
  "recommender.presentNote.earlier": (p) =>
    `File at ${p.path}: name, header and size match an EARLIER version published in the same repository (commit ${p.commit}, ${p.date}; published SHA-256 ${p.sha256}). The one pinned in the table is commit ${p.pinnedCommit}. Its fingerprint is not recalculated. Source: ${p.source}.`,

  // Difference of an alternative (parts; see `differenceText`).
  "recommender.difference.fitIncomplete":
    "It cannot be fully checked that it fits: the conversation memory figure is missing.",
  "recommender.difference.otherEngine": (p) => `Uses the ${p.engine} engine.`,
  "recommender.difference.engineNotForCard": "Its engine is not built specifically for your card.",
  "recommender.difference.fasterByAuthor": "According to its author, faster on cards like yours.",
  "recommender.difference.slowerByAuthor": "According to its author, slower on cards like yours.",
  "recommender.difference.faster": "Faster on this computer.",
  "recommender.difference.slower": "Slower on this computer.",
  "recommender.difference.lessQuality": "Somewhat lower quality according to its documentation.",
  "recommender.difference.moreQuality": "Somewhat higher quality according to its documentation.",
  "recommender.difference.betterUses": "A better match for what you are going to do.",
  "recommender.difference.worseUses": "A weaker match for what you are going to do.",
  "recommender.difference.alreadyDownloaded": "You already have it downloaded: you can start now.",
  "recommender.difference.smallerDownload": (p, f) =>
    `Smaller download (${f.dec1(p.gb)} GB against ${f.dec1(p.recommendedGb)} GB).`,
  "recommender.difference.largerDownload": (p, f) =>
    `Larger download (${f.dec1(p.gb)} GB against ${f.dec1(p.recommendedGb)} GB).`,
  "recommender.difference.similar": "Another model with a similar fit.",

  // No recommendation.
  "recommender.none.noEngine": "None of the engines works on this computer, or it could not be checked.",
  "recommender.none.nothingFits":
    "No model with an official download fits on this computer (memory or disk).",
  "recommender.none.noImages":
    "None of the models that understand images fits on this computer. Untick “Understand images” and we will recommend one for everything else.",

  // Declared rules (Advanced).
  "recommender.rule.filters":
    "Filters: an engine compatible with the computer (manifest requirements and graphics card), the engine's memory evaluator says it fits, and the download fits on the disk (unless it is already downloaded). Anything that cannot be checked is not recommended.",
  "recommender.rule.uses":
    "Uses: coding +2 if it completes at least half of ForJalAI's test tasks (below seven out of ten, it is said that others do it better) or, if it has not been tested, if the model card states it (+1 more if it is a code specialist); long documents +2 if the documented maximum context is ≥ 131,072; tools +2; reasoning +2; chatting 0. “No data” adds 0. Code specialist with a documented caveat: −1 if other uses are chosen. No uses = all of them except images. Understanding images does not add points: it is required. Only a model that sees them in ForJalAI, and that fits together with what it needs to see them, is suggested; the rest go behind. Among those that see, +1 for the one that read small print correctly in ForJalAI's tests.",
  "recommender.rule.speed":
    "Speed: measured here > published by the author > relative rule. The speed published in the engine's documentation (one comparable figure per model: a chat test on an RTX 5090 with the whole model on the card) is never a figure for this computer: it only orders the models that have it among themselves when your card is of the same family (Blackwell) and it is fully checked (model and conversation memory) that the model fits entirely in your cards, and it puts them ahead of those that only have the relative rule. What is measured on this computer rules (median of the last 20 complete answers of at least 16 tokens from that variant in ForJalAI; with fewer than 3 answers it does not count and is only shown): options with a measured speed go first, from fastest to slowest. The rest follow the declared relative rule, based on where the core, the experts and the conversation cache live: all in the cards > cards + computer memory > mostly computer memory > with disk reads. For llama.cpp models it is also known how much they read from the computer's memory to write each word: above 8 GB they will be slower than you can read, and that is said. The n-gram table or Engram shard that the engine reads from the disk by design is neutral (Basalt `ple-io direct`; Strata does not count it in the fit); “with disk reads” is kept only for a Basalt family that reads from the disk and whose placement is unknown.",
  "recommender.rule.quality":
    "Quality: only between variants of the same model and engine with a documented order in the same table of the source; never between different models.",
  "recommender.rule.variant":
    "Variant within each model: fast = speed, then documented speed; balanced = speed, then documented quality; quality = the highest documented quality within the best speed level the model reaches (never a version that drops a level). Ties: already downloaded, more answers on this computer, size by preference (quality: the larger file; fast and balanced: the smaller download), identifier.",
  "recommender.rule.order":
    "Order between models: fast = speed, then uses, with the ones that will be slower than reading speed last; balanced = the sum of the uses score and the speed level (0 = with disk reads, 1 = mostly computer memory, 2 = cards and computer memory, 3 = all in the cards; for those tried on ForJalAI's computer, by how they run there when shared the same way: 1, 2 from 15 tokens per second and 3 from 30; 0 if it will be slower than reading speed; and one less if, once loaded, it leaves less than 4 GB of memory free) and, for an equal sum, speed (measured > published > relative rule); quality = uses, then only the speed level (exact figures, measured or published, do not decide; among the tried ones above 8 tokens per second the level does not decide either: you read them as they write). Ties: for quality, at an equal declared size, the one already downloaded (downloading another model of the same size is not proposed); fit fully checked (Basalt: model and conversation memory; Strata: memory requirement documented by its author) before “model only”; engine built only for your card's architecture (engine manifest: a single compute capability, your card's), already downloaded, more answers on this computer, engine already installed, size by preference (fast: the one that runs fastest on ForJalAI's test computer; balanced and quality: more parameters declared by the author —general rule “more parameters usually means more quality”, not measured; with no data, last— and then the smaller download or the larger file), identifier. The full Advanced list follows this order: the chosen version of each model with its position and, with no position, the other versions.",
  "recommender.rule.alternatives":
    "Alternatives: the next two options, each with its difference in plain words. If the recommended one requires a download and you already have a downloaded option that also works (even another version of the same model), it always appears among the alternatives: “You already have it downloaded: you can start now”, with what it loses against the recommended one.",

  // Why the published figure does not order (fragment after "Not used:").
  "recommender.notApplied.otherFamily": NOT_APPLIED.otherFamily,
  "recommender.notApplied.notAllInCards": NOT_APPLIED.notAllInCards,
  "recommender.notApplied.fitIncomplete": NOT_APPLIED.fitIncomplete,

  // Test and hardware of the published speed.
  "recommender.publishedTest.conversationMtpDefault": "conversation, default MTP draft",
  "recommender.publishedTest.conversationDflash2Default": "conversation, DFlash 2 (the default on one card)",
  "recommender.publishedTest.explanationDrafting": "explanation (first chat request), drafting on",
  "recommender.publishedTest.conversationDrafting": "conversation, drafting on",
  "recommender.publishedTest.conversationDrafted": "conversation, with drafting",
  "recommender.publishedHardware.rtx5090At400W":
    "an RTX 5090 at 400 W (Blackwell, compute capability 12.0), the whole model on the card",

  // Models the app does not offer.
  "recommender.excluded.glmFlash":
    "No official download source: the documentation says “no published pack” (you convert it yourself from Unsloth's GGUF files).",
  "recommender.excluded.inklingNvfp4":
    "Documented (“Either loads”) but NOT published: the jesdga/Inkling-2-Mini-Basalt repository only contains the MX8 pack.",
  "recommender.excluded.qwen38Variants":
    "Published and documented in the guide, but outside the T1.6B family table (DOCUMENTED_PACKS only recognises the default pack): extending it is a separate decision. They all take 70–192 GB.",
  "recommender.excluded.deepseekFlash":
    "Published (428 GB) but outside the T1.6B family table; the guide targets machines with about 320 GB of memory or more.",
  "recommender.excluded.basaltCommunity":
    "Basalt community packs and EXL3 conversions: third-party repositories not recognised by the T1.6B family table, or unpublished local conversions.",
  "recommender.excluded.splitGguf":
    "Its author publishes it split into several files and the app only downloads single-file models. If you download it yourself, you can use it by creating a llama.cpp profile.",
  "recommender.excluded.strataUndocumented":
    "Strata families not documented in MODELS.md and OrcaRouter Uncensored: they are not in MODELS.md v0.2.29 (or need a manual conversion outside the installer), so they are not in the T1.7B catalogue.",

  // Advanced: criterion names.
  "recommender.criterion.engineCompatible": "Compatible engine",
  "recommender.criterion.memoryFit": "Memory fit",
  "recommender.criterion.coding": "Coding",
  "recommender.criterion.codeSpecialist": "Code specialist",
  "recommender.criterion.maxContext": "Maximum context",
  "recommender.criterion.tools": "Tools and multi-step tasks",
  "recommender.criterion.reasoning": "Reasoning",
  "recommender.criterion.measuredSpeed": "Speed measured on your computer",
  "recommender.criterion.licence": "Licence",
  "recommender.criterion.documentedQuality": "Documented quality",
  "recommender.criterion.documentedSpeed": "Documented speed",
  "recommender.criterion.imagesInApp": "Images in the app",
  "recommender.criterion.fitChecked": "Fit checked",
  "recommender.criterion.engineForCard": "Engine built for your card",
  "recommender.criterion.publishedSpeed": "Speed published by its author",
  "recommender.criterion.declaredSize": "Declared size",
  "recommender.criterion.usageHere": "Use on your computer",

  // Advanced: criterion values. The memory evaluators' estimates
  // (estimate, fit, space) are coded texts of the assistants (below).
  "recommender.value.compatible": "Compatible",
  "recommender.value.incompatible": "Incompatible",
  "recommender.value.unverified": "Not checked",
  "recommender.value.yes": "yes",
  "recommender.value.no": "no",
  "recommender.value.noData": "no data",
  "recommender.value.tokens": (p, f) => `${f.int(p.tokens)} tokens`,
  "recommender.value.basaltFit": (p) => `${p.verdict}: ${p.estimate}`,
  "recommender.value.basaltFitWeightsOnly": (p) =>
    `${p.verdict} (weights only: no documented figure for the conversation cache): ${p.estimate}`,
  "recommender.value.noEligibleCards": "no eligible cards for the package",
  "recommender.value.noMemoryPlan": (p) => `no memory plan (family not recognised): ${p.estimate}`,
  "recommender.value.strataFit": (p) => `${p.fit} · ${p.space}`,
  "recommender.value.measuredCounts": (p, f) =>
    `${f.num(p.tokensPerSecond)} tok/s (median of ${f.int(p.answers)} ${answersWord(p.answers)})`,
  "recommender.value.measuredNotCounted": (p, f) =>
    `${f.num(p.tokensPerSecond)} tok/s (${f.int(p.answers)} ${answersWord(p.answers)}; does not count: ${f.int(p.minAnswers)} needed)`,
  "recommender.value.text": (p) => p.text,
  "recommender.value.documentedOrder": (p, f) => `${p.scale}: ${f.int(p.rank)}`,
  "recommender.value.fitBasaltComplete": "fully: the model and the conversation memory",
  "recommender.value.fitStrataComplete":
    "fully: against the memory requirement its author documents for running it",
  "recommender.value.fitLlamaComplete":
    "worked out: the model, the upper limit of the conversation and the margin the engine leaves",
  "recommender.value.ramUnknown": "could not read how much free memory the computer has",
  "recommender.value.llamaFit": (p, f) =>
    `model ${f.dec1(p.modelGb)} GB + a conversation of ${f.int(p.tokens)} tokens (at most ${f.dec1(p.conversationGb)} GB); there are ${f.dec1(p.cardsGb)} GB on the cards and ${f.dec1(p.ramGb)} GB on the computer, margins already taken off`,
  "recommender.value.fitModelOnly":
    "model only: the conversation memory is not documented for this family",
  "recommender.value.publishedApplies": (p, f) => published(p, f, "it only orders between models"),
  "recommender.value.publishedOtherFamily": (p, f) =>
    published(p, f, `not used because ${NOT_APPLIED.otherFamily}`),
  "recommender.value.publishedNotAllInCards": (p, f) =>
    published(p, f, `not used because ${NOT_APPLIED.notAllInCards}`),
  "recommender.value.publishedFitIncomplete": (p, f) =>
    published(p, f, `not used because ${NOT_APPLIED.fitIncomplete}`),
  "recommender.value.declaredSize": (p, f) =>
    `${f.num(p.billions)} billion parameters (only for the “more quality” tie-break: more parameters usually means more quality; not measured)`,
  "recommender.value.usageHere": (p, f) =>
    p.answers === 1
      ? `${f.int(p.answers)} complete answer saved`
      : `${f.int(p.answers)} complete answers saved`,

  // ── Basalt Assistant (4b-2) ─────────────────────────────────────────
  "guided.label.name": "Profile name",
  "guided.label.exePath": "Engine executable",
  "guided.label.pythonPath": "Engine Python",
  "guided.label.modelPath": "Model",
  "guided.label.gpu": "Graphics cards",
  "guided.label.gpuMode": "Multi-GPU mode",
  "guided.label.port": "Port",
  "guided.label.maxContext": "Context",
  "guided.label.kv": "KV cache (quantization)",
  "guided.label.kvResident": "Cache cells in VRAM",
  "guided.label.expertCache": "Experts in VRAM",
  "guided.label.vramReserveMib": "VRAM reserve",
  "guided.label.ramReserveMib": "RAM reserve",
  "guided.label.peerReserveMib": "Peer card reserve",
  "guided.label.residentExperts": "Experts resident in RAM",
  "guided.label.parallel": "Simultaneous requests",
  "guided.label.slotFullContext": "Full context per slot",
  "guided.label.fit": "Does the model fit?",
  "guided.label.family": "Model family",
  "guided.label.pleIo": "Reading the n-gram table",

  "guided.value.text": (p) => p.text,
  "guided.value.tokens": (p, f) => `${f.count(p.tokens)} tokens`,
  "guided.value.count": (p, f) => f.count(p.count),
  "guided.value.mib": (p, f) => `${f.raw(p.mib)} MiB`,
  "guided.value.family": (p) => `${p.model} (${p.architecture} architecture)`,
  "guided.value.gpuAuto": "automatic (the engine uses the main card)",
  "guided.value.noMode": "none",
  "guided.value.notDerivable": "cannot be worked out",
  "guided.value.expertsAuto": "auto (the engine decides)",
  "guided.value.noFlag": "without the flag (the engine decides)",
  "guided.value.retired": "false (removed from the engine)",
  "guided.value.fits": "Yes (estimate)",
  "guided.value.doesNotFit": "No (estimate)",
  "guided.value.pleIoRam": "ram (pinned in RAM: the disk is mechanical and the documentation requires it)",
  "guided.value.pleIoDirect": "direct (read from the disk; documented default)",
  "guided.value.pleIoDefault": "direct (documented default; the type of disk does not change it)",
  "guided.card.named": (p) => `“${p.name}”`,
  "guided.card.index": (p, f) => `index ${f.raw(p.index)}`,

  "guided.explain.name":
    "Readable name suggested by the app (engine, version and model). If another profile already has the same name, confirming numbers it so that it is unique; no existing profile is changed.",
  "guided.explain.exePath":
    "The executable of the chosen installation. Starting checks it again on disk (existing preflight): a saved profile can go out of date.",
  "guided.explain.pythonPath":
    "The Python interpreter from the preparation the app did for this installation (its .venv). The engine uses it with --python; if it does not exist, starting will ask for the path.",
  "guided.explain.modelPath":
    "The chosen model file (.basalt). Its size and the documented header (section sizes) are read without changing anything; it is never run or opened to be interpreted.",
  "guided.explain.gpuAuto":
    "No specific cards were chosen: the engine will use the main card (its documented default).",
  "guided.explain.gpuOne":
    "The only compatible card detected will be used (no multi-GPU mode: the engine rejects it with a single card).",
  "guided.explain.gpuSeveral": (p, f) =>
    `The ${f.raw(p.count)} compatible cards detected will be used. With 2+ cards the engine requires a multi-GPU mode.`,
  "guided.explain.gpuExcluded": (p) =>
    `${p.choice} Left out: ${p.cards.join(", ")} (${p.reasons.join("; ")}).`,
  "guided.explain.modePeer":
    "With several cards the engine requires a mode; the documentation gives this one for equal 16 GB cards (“gpu \"0,1\" with gpu-mode \"peer\" on two cards of 16 GB”). With this model, peer allows up to 4 cards and split up to 8 (neither measured on this model: the engine checks it when it starts).",
  "guided.explain.modeSplit":
    "With several cards the engine requires a mode; split divides the layers between cards (up to 8 with this model).",
  "guided.explain.modeNone":
    "With 0-1 cards there is no multi-GPU mode: the engine REJECTS it with a single card (documented error).",
  "guided.explain.port":
    "Free port chosen by the app by checking the system's TCP table (the same check as the start preflight). The engine listens on the port it is given; its documented default is 8080, which is avoided if it is in use.",
  "guided.explain.contextLargest": (p, f) => contextLargest(p, f, ""),
  "guided.explain.contextLargestSplit": (p, f) =>
    contextLargest(
      p,
      f,
      ` The conversation cache does not fit entirely in the cards: ${f.count(p.cells)} cells resident in VRAM are suggested, with the rest in pinned RAM (kv-resident).`,
    ),
  "guided.explain.contextKvUnknown": (p, f) =>
    `The documented default for ${p.model} (${f.count(p.context)}). The documentation gives no figure in bytes per position (token) for the “${p.kv}” KV in this family, so no larger context is calculated; you can raise it by hand in advanced mode.`,
  "guided.explain.contextNoStep": (p, f) =>
    `The documented default for ${p.model} (${f.count(p.context)}). No context step fits in this machine's plan for the “${p.kv}” KV cache: it stays at the default and you can raise it by hand in advanced mode (or set the machine up with more memory).`,
  "guided.explain.contextDefault":
    "The engine's documented default for all models. The KV cache grows with the context and its size per token is not documented for every model (it varies by family), so it is not calculated: the default is suggested and you can raise it in advanced mode. Figures about the model's architecture are never made up.",
  "guided.explain.kvRecommended": (p) =>
    `The ${p.model} guide recommends “${p.kv}” for this model (it reduces the cache's memory): it is the suggested value. Each model rejects the values it does not accept when it starts.`,
  "guided.explain.kvDefault": (p) =>
    `Documented default for ${p.model} (“${p.kv}”). The guide documents cheaper alternatives (e.g. int8 reduces the cache's memory); it can be changed in advanced mode. Each model rejects the values it does not accept when it starts.`,
  "guided.explain.kvAllModels":
    "The engine's default and the only one that ALL the documented models accept. Some families document cheaper alternatives (e.g. int8 halves the cache's memory on Qwen4-35B-A3B and Flash-Next): your model's guide says so and it can be changed in advanced mode. Each model rejects the values it does not accept when it starts.",
  "guided.explain.residentDefault":
    "The documented default (no fixed resident cells). The documented alternative minimum is 20,480 cells for this family.",
  "guided.explain.residentSplit": (p, f) =>
    `${f.count(p.cells)} cells (positions) of the conversation cache resident in VRAM are suggested, with the rest in pinned RAM (documented mechanism: “Keep N cells of KV in VRAM and the rest in pinned RAM”). Incompatibilities respected: k8v4/q4_0 are not compatible with kv-resident (the suggested KV is fp16/int8), and with kv-resident > 0 the elastic KV and vram-elastic do not apply.`,
  "guided.explain.residentZeroMin": (p, f) =>
    `The documented default (no fixed resident cells; with 0 ALL the KV lives in the cards). The documented alternative minimum is ${f.count(p.minCells)} cells for this family.`,
  "guided.explain.residentZeroNoMin":
    "The documented default (0). This family supports kv-resident but the documentation does not set a minimum.",
  "guided.explain.residentUndocumented":
    "The documented default (0). This family does not document kv-resident; it is left at 0 and the engine decides.",
  "guided.explain.expertCache":
    "The engine takes the experts that fit after the weights, the session and the reserve (its documented default). An exact figure is rejected if it does not fit: it is left to the engine.",
  "guided.explain.vramReserve":
    "VRAM the engine leaves free on the main card for graphics, scratch and the queue. 700 MiB is the per-model reserve the documentation gives for the Flash-Next family (which this engine is part of); the profile needs an explicit value, so that cautious value is suggested. Below the Windows floor (256 MiB) the engine raises it to the floor when it starts and says so in its log.",
  "guided.explain.ramReserve":
    "Free RAM the engine leaves for the rest of the system (its documented default). The memory guard keeps it while the service runs; 0 turns it off.",
  "guided.explain.peerReserve":
    "VRAM the peer card leaves free after its experts and buffers (only applies in multi-GPU mode). Documented default; its minimum is 128 MiB. If starting says the peer buffers do not fit, it is raised.",
  "guided.explain.residentExperts":
    "Without the flag, the engine automatically chooses how much to keep in RAM (its documented automatic behaviour). It can be turned on by hand in advanced mode.",
  "guided.explain.parallel":
    "One request at a time: the default of --max-running on every model since 0.7.2 (“--max-running 1 is the same as leaving it out”). You can ask for more in advanced mode (up to 64; each model rejects values above its limit when it starts).",
  "guided.explain.slotFullContext":
    "The --slot-full-context flag was removed from the engine in 0.6.0: slots take their context from the shared KV pool. The profile field is historical and is not sent.",
  "guided.explain.pleIo":
    "This family reads an n-gram table (a large part of the file) from the disk with `ple-io direct` (it uses no RAM of its own) or pins it in RAM with `ple-io ram` (it reads its rows faster, it uses RAM). The documentation requires `ram` on mechanical disks (“A rotational disk needs ram”).",
  "guided.explain.family": (p) =>
    `The file name matches a documented ${p.model} package EXACTLY. The values in this suggestion (KV, context, memory split) come from that family's guide and from the configuration reference; without an exact match no family would be recognised (never by resemblance).`,

  "guided.excluded.vendor": "it is not an NVIDIA GPU from the vendor of the package's accelerator",
  "guided.excluded.capabilityUnknown": (p) =>
    `it does not report its compute capability (≥ ${p.minimum} is required)`,
  "guided.excluded.capabilityLow": (p) =>
    `its compute capability (${p.capability}) is below the documented minimum (${p.minimum})`,
  "guided.excluded.capabilityHigh": (p) =>
    `its compute capability (${p.capability}) is newer than the maximum documented for the package (${p.maximum}): not verified`,
  "guided.excluded.driverUnknown": (p, f) =>
    `it does not report its driver's CUDA API (≥ ${f.raw(p.minimum)} is required)`,
  "guided.excluded.driverLow": (p, f) =>
    `its driver supports CUDA API ${f.raw(p.api)}, below the ${f.raw(p.minimum)} the package requires`,
  "guided.excludedPlain.vendor": "it is not an NVIDIA graphics card compatible with this engine",
  "guided.excludedPlain.capabilityUnknown": "we could not check its architecture",
  "guided.excludedPlain.capabilityLow": "its architecture is too old for this engine",
  "guided.excludedPlain.capabilityHigh": "its architecture is newer than this engine documents",
  "guided.excludedPlain.driverUnknown": "we could not check that card's driver",
  "guided.excludedPlain.driverLow": "that card's driver does not support this engine well enough",

  "guided.fit.cardsRam": (p, f) =>
    `The model takes up about ${f.gib(p.bytes)} GB and does not fit entirely in the cards: the engine will keep what is left over in the computer's memory, which is how it is designed.`,
  "guided.fit.cards": (p, f) =>
    `The model takes up about ${f.gib(p.bytes)} GB and fits in your graphics cards.`,
  "guided.fit.ram": (p, f) =>
    `The model takes up about ${f.gib(p.bytes)} GB and fits in the computer's memory.`,
  "guided.fit.tooBig": (p, f) =>
    `The model takes up about ${f.gib(p.bytes)} GB and is larger than the computer's free memory (about ${f.gib(p.freeBytes)} GB): it clearly does not fit. Try a smaller model or free up memory.`,
  "guided.fit.unknown":
    "We could not estimate the size of the model: we cannot say whether it fits or not.",

  "guided.verdict.unknown":
    "We could not estimate how the memory is split: we cannot say whether it fits or not.",
  "guided.verdict.coreTooBig":
    "It clearly does not fit: either the model's core (which always lives in the cards) does not fit in your graphics cards, or everything it needs adds up to more than the computer's free memory. Try a smaller model or free up memory.",
  "guided.verdict.tooBig": (p, f) =>
    `The model takes up about ${f.gib(p.bytes)} GB and is larger than the computer's free memory: it clearly does not fit. Try a smaller model or free up memory.`,
  "guided.verdict.noRoomForCache":
    "It clearly does not fit: there is no room for the conversation cache in the cards or in pinned RAM where the family documents it. Try a smaller context or free up memory.",
  "guided.verdict.cards": (p, f) =>
    `The model fits entirely in ${yourCards(p.cards, f)} (about ${f.gib(p.bytes)} GB).`,
  "guided.verdict.cardsRam": (p, f) =>
    `The model will be split between ${yourCards(p.cards, f)} and about ${f.gib(p.ramBytes)} GB of the computer's memory; that is how it is designed.`,
  "guided.verdict.cardsRamNgram": (p, f) =>
    `The model will be split between ${yourCards(p.cards, f)} and about ${f.gib(p.ramBytes)} GB of the computer's memory (the n-gram table is pinned in RAM because the disk is mechanical, as documented); that is how it is designed.`,
  "guided.verdict.cardsRamDisk": (p, f) =>
    `The model will be split between ${yourCards(p.cards, f)} and about ${f.gib(p.ramBytes)} GB of memory; some data will be read ${p.disk}.`,
  "guided.verdict.cardsDisk": (p, f) =>
    `The model will go in ${yourCards(p.cards, f)}; some data will be read ${p.disk}.`,
  "guided.verdict.diskHdd": "from the computer's disk (pinned in RAM because it is mechanical)",
  "guided.verdict.diskSsd": "from the fast disk",
  "guided.verdict.diskUnknown": "from the disk (unknown type, documented default)",

  "guided.level.vram": (p, f) =>
    `${p.weights} (about ${f.gib(p.vramBytes)} GB of VRAM in total; as much as fits, the engine decides with \`expert-cache auto\`), ${p.cache}. ${f.raw(p.vramReserveMib)} MiB of VRAM are reserved per card (plus ${f.raw(p.peerReserveMib)} MiB per peer card in multi-GPU mode) for the system and the engine's buffers.`,
  "guided.level.weights": "Weights and experts in your cards",
  "guided.level.weightsBySection": (p, f) =>
    `The core (${f.gib(p.coreBytes)} GB), the drafter (${f.gib(p.drafterBytes)} GB), the unclassified part (${f.gib(p.unclassifiedBytes)} GB, with no documented role: cautiously counted in the cards) and ${f.gib(p.expertsOnCardsBytes)} GB of the ${f.gib(p.expertsBytes)} GB of experts fit in your cards`,
  "guided.level.cacheFits": "plus as much of the conversation cache as fits",
  "guided.level.cacheSplit": (p, f) =>
    `plus ${f.count(p.cells)} cells of the conversation cache resident in VRAM (about ${f.gib1(p.bytes)} GB; the rest of the cache lives in pinned RAM, in the RAM level)`,
  "guided.level.vramUnknown":
    "Graphics cards: weights and experts (the VRAM of the chosen cards cannot be read).",
  "guided.level.ram": (p, f) =>
    `${p.parts.join(", ")}, plus ${f.raw(p.poolMib)} MiB of checkpoint-pool and ${f.raw(p.ramReserveMib)} MiB reserved for the rest of the system. The suggestion never uses more than what is available minus the reserve.`,
  "guided.level.ramExpertsSized": (p, f) =>
    `Experts that do not fit in the cards (${f.gib(p.ramBytes)} GB of the ${f.gib(p.expertsBytes)} GB: this family keeps them in RAM, as documented)`,
  "guided.level.ramExperts":
    "Experts that do not fit in the cards (this family keeps them in RAM, as documented)",
  "guided.level.ramCache": (p, f) =>
    `the part of the conversation cache pinned in RAM (kv-resident: about ${f.gib(p.bytes)} GB)`,
  "guided.level.ramNgram": (p, f) =>
    `the n-gram table pinned in RAM because the disk is mechanical (\`ple-io ram\`, about ${f.gib(p.bytes)} GB, read from the file's header)`,
  "guided.level.ramOnlyReserves": "nothing from the model itself (reserves only)",
  "guided.level.ramUnknown": "The computer's memory: the available RAM cannot be read.",
  "guided.level.hddNeedsRam":
    "The model lives on a mechanical disk: the documentation requires the n-gram table to be pinned in RAM (`--ple-io ram`) for this model; the rest of the file is read from the disk.",
  "guided.level.hdd":
    "The model lives on a mechanical (not fast) disk; this family's documentation does not require anything to be pinned in RAM because of it.",
  "guided.level.ssdNgramSized": (p, f) =>
    `The n-gram table (about ${f.gib(p.bytes)} GB, read from the header of the file on this computer) is read from the fast disk as needed (\`ple-io direct\`, documented default); it uses no VRAM or RAM of its own.`,
  "guided.level.ssdNgram":
    "Part of the file (the n-gram table, most of its size) is read from the fast disk as needed (`ple-io direct`, documented default); it uses no RAM of its own.",
  "guided.level.ssd":
    "The model lives on an SSD; this family's documentation does not describe reads from the disk while the service runs.",
  "guided.level.diskUnknown":
    "Unknown type of disk: the documented default is used (`ple-io direct` where it applies).",

  "guided.estimate.byFile": (p, f) => estimateByFile(`${f.gib(p.weightsBytes)} GB`, p, f),
  "guided.estimate.byFileUnknown": (p, f) => estimateByFile("cannot be read", p, f),
  "guided.estimate.plan": (p, f) =>
    `This is an estimate: the weights are taken as roughly the size of the model file (${f.gib(p.weightsBytes)} GB). VRAM room = VRAM of the chosen cards (${f.gib(p.vramBytes)} GB) − reserves (${f.raw(p.vramReserveMib)} MiB per card + ${f.raw(p.peerReserveMib)} MiB per peer). RAM room = available RAM (${f.gib(p.ramBytes)} GB) − ${f.raw(p.ramReserveMib)} MiB of reserve − ${f.raw(p.poolMib)} MiB of checkpoint-pool. The conversation cache is ${p.cache.join(" + ")} = ${f.bytes(p.positionBytes)} bytes per position × context (${f.count(p.context)} tokens, one request at a time): about ${f.gib(p.cacheBytes)} GB. ${p.notes.join(" ")} The context suggested is the largest round step that fits. Certainty: ESTIMATED. None of these figures is a measurement; the engine decides the actual placement when it starts.`,
  "guided.estimate.perCell": (p, f) =>
    `${f.bytes(p.cellBytes)} bytes per cell × ${f.raw(p.layers)} documented attention layers = ${f.bytes(p.positionBytes)} bytes per position`,
  "guided.estimate.perPosition": (p, f) =>
    `${f.bytes(p.bytes)} bytes per position (the documented figure already covers all the attention layers)`,
  "guided.estimate.draft": (p, f) =>
    `${f.bytes(p.bytes)} bytes for the drafter's KV documented by the guide`,
  "guided.estimate.cacheSplit": (p, f) =>
    `With kv-resident 0 all the KV would live in the cards; as it does not fit entirely in VRAM and this family documents kv-resident (minimum ${f.count(p.minCells)} cells), ${f.count(p.cells)} cells resident in VRAM are suggested: the part of the conversation that goes to the cards is ${f.count(p.cardBytes)} bytes (about ${f.gib1(p.cardBytes)} GB) and the part that goes to pinned RAM is ${f.count(p.ramBytes)} bytes (about ${f.gib1(p.ramBytes)} GB), counted in the RAM level and respecting ram-reserve.`,
  "guided.estimate.cacheOnCards": (p, f) =>
    `With kv-resident 0 all the KV lives in the cards: about ${f.gib(p.bytes)} GB of conversation go to VRAM (nothing to RAM).`,
  "guided.estimate.sections": (p, f) =>
    `Placement by ACTUAL section sizes (read from the header of the model file, a FACT about this computer, and classified by the family's documented roles): core ${f.gib(p.coreBytes)} GB, drafter ${f.gib(p.drafterBytes)} GB, unclassified ${f.gib(p.unclassifiedBytes)} GB (cautiously counted in the cards), experts ${f.gib(p.expertsBytes)} GB, n-gram table ${f.gib(p.ngramBytes)} GB, vision tower ${f.gib(p.visionBytes)} GB (off by default: not placed).`,
  "guided.estimate.policyAllOnCards":
    "SPEED policy applied: the whole core and all the experts in the cards, with the largest context step whose KV fits next to them (kv-resident 0).",
  "guided.estimate.policyCacheSpilled": (p, f) =>
    `The fastest configuration did not leave at least ${f.count(p.minContext)} of context: the cache overflowed into pinned RAM (kv-resident ${f.count(p.cells)}).`,
  "guided.estimate.policyExpertsSpilled": (p, f) =>
    `Neither the fast configuration nor overflowing the cache reached ${f.count(p.minContext)}: experts were moved to RAM (${f.gib(p.bytes)} GB), a last resort at the cost of speed.`,
  "guided.estimate.policyBestEffort": (p, f) =>
    `No combination reached ${f.count(p.minContext)}: documented default context (${f.count(p.context)}).`,
  "guided.estimate.ngramInRam": (p, f) =>
    `The n-gram table (${f.gib(p.bytes)} GB read from the header) is pinned in RAM because the disk is mechanical (\`ple-io ram\`).`,
  "guided.estimate.ngramOnDisk": (p, f) =>
    `The n-gram table (${f.gib(p.bytes)} GB read from the header) is read from the disk with \`ple-io direct\`: it uses no VRAM or RAM of its own.`,
  "guided.estimate.alternative": (p, f) =>
    `“More context in exchange for speed” alternative (NOT applied; the simple mode policy puts speed first): moving about ${f.gib(p.expertsBytes)} GB of experts to RAM frees VRAM for the cache and the context could reach ${f.count(p.context)} tokens, at the cost of speed (the engine reads and reorders the experts from RAM).`,
  "guided.estimate.noSections":
    "No usable section sizes for this family (no documented roles or not readable): the weights are taken as roughly the size of the file (an estimate) and the verdict does NOT claim that it fits or that it does not.",
  "guided.estimate.incomplete":
    "Incomplete estimate: some fact about the computer cannot be read (weights, VRAM or RAM); the figures of the split that cannot be calculated are shown as missing and no verdict on whether it fits is given.",

  "guided.summary.cardsUnknown":
    "We could not check your graphics cards: the engine will use the main card.",
  "guided.summary.cards": (p, f) =>
    p.cards === 1
      ? "We will use your NVIDIA graphics card."
      : `We will use your ${f.raw(p.cards)} NVIDIA graphics cards.`,
  "guided.summary.cardsNamed": (p, f) =>
    p.cards === 1
      ? `We will use your NVIDIA graphics card (${p.names}).`
      : `We will use your ${f.raw(p.cards)} NVIDIA graphics cards (${p.names}).`,
  "guided.summary.excluded": (p) => `We will not use one of the cards: ${p.reason}.`,
  "guided.summary.excludedNamed": (p) => `We will not use the “${p.name}” card: ${p.reason}.`,
  "guided.summary.context": (p, f) =>
    `You will be able to have conversations of up to ${f.count(p.tokens)} tokens (about ${f.count(p.pages)} pages).`,
  "guided.summary.estimates":
    "The figures are estimates: working memory grows with each conversation. You can adjust it in advanced mode.",

  "guided.warning.pythonNotDerived":
    "The Python interpreter next to the installation could not be worked out: the profile will leave it without a path and starting will ask for it by hand.",
  "guided.warning.pythonMissing": (p) =>
    `The installation's Python interpreter was not found (${p.path}): the preparation may be unfinished; prepare it from “Versions” (in “Engines”) before starting.`,
  "guided.warning.headerTruncated":
    "The model file is smaller than the documented header of a Basalt package (64 KiB): it looks truncated. The family is recognised by name, but the engine will check the file when it starts.",
  "guided.warning.headerUnrecognized":
    "The header of the model file is not the documented one for a Basalt v2 package (`BASALTMF` magic). The family is recognised by name, but the file may be corrupt or renamed; the engine will check it when it starts.",
  "guided.warning.headerNotChecked":
    "The header of the model file could not be checked (we cannot say that it is a valid Basalt package); the family is recognised by name.",
  "guided.warning.sectionSizes": (p) =>
    `The section sizes of the model file could not be read: ${p.note} The suggestion will use the estimate by file size.`,
  "guided.warning.diskKind":
    "The type of the disk the model lives on (SSD or mechanical) could not be determined: it is treated as unknown and the documented default is used.",
  "guided.warning.diskFree":
    "The free space on the disk the model lives on could not be read: the SSD level of the split is left without a figure.",
  "guided.warning.hddNeedsRam":
    "The model lives on a mechanical disk and the documentation requires the n-gram table to be pinned in RAM (`--ple-io ram`) for this model: that value is suggested; it will use RAM while the service runs.",
  "guided.warning.kvUnknown": (p, f) => kvUnknown(p, f),
  "guided.warning.kvUnknownRaise": (p, f) =>
    `${kvUnknown(p, f)} You can raise it by hand in advanced mode.`,
  "guided.warning.kvRoomUnknown": (p, f) =>
    `The plan's room for the KV could not be calculated (incomplete facts about the computer): the context stays at the documented default (${f.count(p.context)}).`,
  "guided.warning.noContextStep": (p, f) =>
    `No context step fits in the plan for ${p.model}: it stays at the documented default (${f.count(p.context)}).`,
  "guided.warning.noManifest":
    "The engine's manifest could not be loaded: whether the cards are compatible with the package could not be checked (all the NVIDIA cards detected are included; the engine will check it when it starts).",
  "guided.warning.cardsNotProbed":
    "This computer's graphics cards could not be probed: that does not mean there are none; the engine will use the main card (documented default).",
  "guided.warning.modelSize":
    "The size of the model file could not be read: the memory estimate was not made (we cannot say whether it fits or not).",
  "guided.warning.cardMemory":
    "One of the chosen cards does not report its memory: the memory estimate does not include its VRAM.",
  "guided.warning.ram":
    "The computer's available memory (RAM) could not be read: the memory estimate is incomplete.",
  "guided.warning.manifestInvalid": (p) =>
    `The “basalt” engine's manifest is not valid (${p.error}): whether the cards are compatible with the package is not checked.`,
  "guided.warning.manifestMissing":
    "The “basalt” engine has no manifest: whether the cards are compatible with the package is not checked.",

  "guided.header.tooManySections": (p, f) =>
    `the header declares ${f.raw(p.sections)} sections and the documented format allows ${f.raw(p.max)} at most: invalid table, section sizes are not read.`,
  "guided.header.incomplete": (p, f) =>
    `the file is smaller than the documented header of a Basalt package (${f.count(p.headerBytes)} bytes): incomplete header, section sizes are not read.`,
  "guided.header.truncated": (p, f) =>
    `the file is smaller than its header declares (${f.count(p.realBytes)} of ${f.count(p.declaredBytes)} bytes): truncated with respect to the header, section sizes are not read.`,
  "guided.header.namePadding": (p, f) =>
    `entry ${f.count(p.entry)} of the section table does not have a valid NUL-padded name: section sizes are not read.`,
  "guided.header.nameUnreadable": (p, f) =>
    `entry ${f.count(p.entry)} of the section table has an empty or unreadable UTF-8 name: section sizes are not read.`,
  "guided.header.nameRepeated": (p) =>
    `the section table repeats the name “${p.name}”: invalid table, section sizes are not read.`,
  "guided.header.outOfFile": (p, f) =>
    `section “${p.name}” points outside the file (offset ${f.count(p.offset)} + size ${f.count(p.sizeBytes)} bytes, declared file of ${f.count(p.fileBytes)} bytes): section sizes are not read.`,
  "guided.header.notPublished": "table A has no published section sizes for this package.",

  "guided.scan.profileOutOfScope": (p) =>
    `A profile's model path “${p.path}” is outside the authorised scope: ${p.reason}.`,
  "guided.scan.profileModelMissing": (p) =>
    `A profile's model path “${p.path}” no longer exists on this computer; it was skipped.`,
  "guided.scan.tooManyFolders": (p, f) =>
    `More than ${f.raw(p.max)} folders were requested: only the first ${f.raw(p.max)} were processed.`,
  "guided.scan.modelLimit": (p, f) =>
    `The limit of ${f.raw(p.max)} models per report was reached; some content may not be listed.`,
  "guided.scan.folderOutOfScope": (p) =>
    `The folder “${p.path}” is outside the authorised scope: ${p.reason}.`,
  "guided.scan.folderUnreadable": (p) => `The folder “${p.path}” could not be read.`,
  "guided.scan.subfolderUnreadable": (p) => `Could not read the folder “${p.path}”.`,
  "guided.scan.linkSkipped": (p) =>
    `“${p.path}” is a reparse point (link or junction) and would be outside the authorised scope; it was skipped.`,
  "guided.scan.limitReached": (p) =>
    `The search in “${p.path}” reached its limits (depth, folders or entries); some content may not have been examined.`,
  "guided.scan.timeLimit": (p, f) =>
    `The search in “${p.path}” stopped after ${f.raw(p.seconds)} seconds (per-folder limit); what was found until then is kept and some content may not have been examined.`,
  "guided.scan.totalTimeLimit": (p, f) =>
    `The folder “${p.path}” was not examined: the search had already used its ${f.raw(p.seconds)} seconds in total.`,
  "guided.scan.profilesUnreadable": (p) =>
    `The saved profiles could not be read (${p.error}); their model paths are not included.`,

  "scope.reason.relative": "it is a relative path (no local scope can be shown)",
  "scope.reason.network": "it is a network resource",
  "scope.reason.remoteDrive": "it is on a remote drive",
  "scope.reason.unknownDrive": "it is on a drive that cannot be shown to be local",
  "scope.reason.link": (p) =>
    `it goes through “${p.path}”, a link or junction that would lead outside the authorised scope`,
  "scope.reason.unverifiable": (p) =>
    `it goes through “${p.path}”, whose state could not be checked safely`,

  // ── Strata Assistant (4b-2) ─────────────────────────────────────────
  "strata.fit.nvidiaMissing":
    "This model only runs on NVIDIA cards and this computer has none verified.",
  "strata.fit.nvidiaUnverified":
    "This model only runs on NVIDIA cards; GPU detection on this computer did not finish: not verified.",
  "strata.fit.ramVramUnknown": (p, f) =>
    `Needs ${f.gb(p.neededGb)} GB between RAM and VRAM; facts about the computer are missing (RAM or VRAM cannot be read): not verified.`,
  "strata.fit.ramVramFits": (p, f) =>
    `Needs ${f.gb(p.neededGb)} GB between RAM and VRAM (documented figure), plus ${p.reserve}; this computer has ${f.gb(p.totalGb)} GB (RAM + dedicated VRAM).`,
  "strata.fit.ramVramLacks": (p, f) =>
    `Needs ${f.gb(p.neededGb)} GB between RAM and VRAM (documented figure), plus ${p.reserve}; this computer has ${f.gb(p.totalGb)} GB: ${DOES_NOT_FIT}.`,
  // ── system/room.rs ──
  "room.error.unavailable": "The open programs could not be read.",
  "room.error.busy": "Wait until the other program has finished closing.",
  "room.error.gone": "That program is no longer open, or it cannot be closed from here.",
  // What Windows keeps, and where the figure comes from.
  "strata.reserve.measured": (p, f) =>
    `the ${f.gb(p.gb)} GB that Windows, its services and the drivers are using now (measured on this computer)`,
  "strata.reserve.least": (p, f) =>
    `${f.gb(p.gb)} GB for Windows (it is using ${f.gb(p.measuredGb)} now, but may need more)`,
  "strata.reserve.assumed": (p, f) =>
    `${f.gb(p.gb)} GB for Windows and your other programs (assumed: it could not be measured)`,
  "strata.fit.ramUnknown": (p, f) =>
    `Needs ${f.gb(p.neededGb)} GB of RAM (documented figure); this computer's RAM cannot be read: not verified.`,
  "strata.fit.ramFits": (p, f) =>
    `Needs ${f.gb(p.neededGb)} GB of RAM (documented figure); this computer has ${f.gb(p.ramGb)} GB.`,
  "strata.fit.ramLacks": (p, f) =>
    `Needs ${f.gb(p.neededGb)} GB of RAM (documented figure); this computer has ${f.gb(p.ramGb)} GB: ${DOES_NOT_FIT}.`,
  "strata.fit.expertsUnknown": (p, f) =>
    `Documented rule: RAM ≥ ${f.gb(p.expertsGb)} GB of experts + ${f.gb(p.headroomGb)} GB of headroom; this computer's RAM cannot be read: not verified.`,
  "strata.fit.expertsFits": (p, f) => expertsRule(p, f),
  "strata.fit.expertsLacks": (p, f) =>
    `${expertsRule(p, f)} With little RAM, setup can read experts from the SSD (much slower); that is decided by Strata's setup, not by this app.`,
  "strata.fit.ramGpuUnknown": (p, f) =>
    `Needs ${f.gb(p.ramNeededGb)} GB of RAM and ${f.gb(p.gpuNeededGb)}+ GB of GPU (documented figures); facts about the computer are missing: not verified.`,
  "strata.fit.ramGpuFits": (p, f) => `${ramGpu(p, f)}.`,
  "strata.fit.ramGpuLacks": (p, f) => `${ramGpu(p, f)}: ${DOES_NOT_FIT}.`,
  "strata.fit.ramOrUnifiedRamFits": (p, f) =>
    `${ramOrUnified(p, f)}; this computer has ${f.gb(p.ramGb)} GB of RAM.`,
  "strata.fit.ramOrUnifiedFits": (p, f) =>
    `${ramOrUnified(p, f)}; this computer has ${f.gb(p.unifiedGb)} GB of unified memory.`,
  "strata.fit.ramOrUnifiedLacks": (p, f) =>
    `${ramOrUnified(p, f)}; this computer has ${f.gb(p.ramGb)} GB of RAM and its unified memory cannot be read or is not enough: ${DOES_NOT_FIT}.`,
  "strata.fit.ramOrUnifiedLacksNoUnified": (p, f) =>
    `${ramOrUnified(p, f)}; this computer has ${f.gb(p.ramGb)} GB of RAM ${NO_UNIFIED}: ${DOES_NOT_FIT}.`,
  "strata.fit.ramOrUnifiedUnknown": (p, f) =>
    `${ramOrUnified(p, f)}; this computer's RAM cannot be read: not verified.`,
  "strata.fit.gpuFits": (p, f) =>
    `Needs ${p.requirement} (documented figures); this computer has ${f.gb(p.vramGb)} GB of dedicated VRAM.`,
  "strata.fit.gpuUnifiedFits": (p, f) =>
    `Needs ${p.requirement} (documented figures); this computer has ${f.gb(p.unifiedGb)} GB of unified memory.`,
  "strata.fit.gpuShared": (p, f) =>
    `Whole, it asks for ${f.gb(p.neededGb)} GB of GPU and this computer has ${f.gb(p.vramGb)} GB of VRAM: the rest will go in RAM (it has ${f.gb(p.ramGb)} GB).`,
  "strata.fit.gpuLacks": (p, f) =>
    `Needs ${p.requirement} (documented figures); this computer has ${f.gb(p.vramGb)} GB of dedicated VRAM: ${DOES_NOT_FIT} ${HYBRID}.`,
  "strata.fit.gpuLacksNoUnified": (p, f) =>
    `Needs ${p.requirement} (documented figures); this computer has ${f.gb(p.vramGb)} GB of dedicated VRAM ${NO_UNIFIED}: ${DOES_NOT_FIT} ${HYBRID}.`,
  "strata.fit.gpuUnknown": (p) =>
    `Needs ${p.requirement} (documented figures); this computer's VRAM cannot be read: not verified.`,
  "strata.requirement.gpu": (p, f) => `${f.gb(p.gpuGb)} GB of GPU`,
  "strata.requirement.gpuOrUnified": (p, f) =>
    `${f.gb(p.gpuGb)} GB of GPU or ${f.gb(p.unifiedGb)} GB of unified memory`,

  "strata.space.undocumented":
    "The source does not document this model's download size: the space cannot be checked.",
  "strata.space.unknown": (p, f) =>
    `Documented download: ~${f.gb(p.totalGb)} GB. The free space at the destination cannot be determined: not verified.`,
  "strata.space.fits": (p, f) =>
    `Documented download: ~${f.gb(p.totalGb)} GB; the destination has ~${f.gb(p.freeGb)} GB free.`,
  "strata.space.lacks": (p, f) =>
    `Documented download: ~${f.gb(p.totalGb)} GB; the destination has only ~${f.gb(p.freeGb)} GB free: the download does not fit.`,
  "strata.space.fitsWithCopy": (p, f) =>
    `Documented download: ~${f.gb(p.totalGb)} GB, plus a ~${f.gb(p.copyGb)} GB copy written while getting it ready on computers with little RAM; the destination has ~${f.gb(p.freeGb)} GB free.`,
  "strata.space.lacksWithCopy": (p, f) =>
    `Documented download: ~${f.gb(p.totalGb)} GB, plus a ~${f.gb(p.copyGb)} GB copy written while getting it ready on computers with little RAM; the destination has only ~${f.gb(p.freeGb)} GB free: it does not fit.`,

  "strata.scan.noLocalAppData":
    "LOCALAPPDATA is not set in the environment: Strata's shared installation folder cannot be determined.",
  "strata.scan.truncated":
    "there are more run configs than the listing limit: the list was cut short (the count per place is real).",
  "strata.scan.unreadable": (p) =>
    `the run config ${p.path} could not be read as a JSON object and is left out of the list.`,

  "strata.card.named": (p, f) => `${p.name}, card ${f.raw(p.number)}`,
  "strata.card.unnamed": (p, f) => `name cannot be read, card ${f.raw(p.number)}`,
  "strata.cards.none":
    "No NVIDIA or AMD card with readable VRAM was found on this computer: the choice of cards is left to Strata's installer (its documented policy).",
  "strata.cards.onlyOne": (p, f) =>
    `We will use one card: that way the model answers faster. It is the only card in this computer (${p.card}), with ${f.gb(p.vramGb)} GB of VRAM; the documented requirement is ~${f.gb(p.requirementGb)} GB of GPU.`,
  "strata.cards.onlyOneNoRequirement": (p, f) =>
    `We will use one card: that way the model answers faster. It is the only card in this computer (${p.card}), with ${f.gb(p.vramGb)} GB of VRAM; this model does not document a specific GPU requirement.`,
  "strata.cards.noRequirement":
    "This model does not document a specific GPU requirement: the choice of cards is left to Strata's installer (its documented policy: it splits across cards when they can share the model).",
  "strata.cards.tooBig": (p, f) =>
    `The model does not fit in a single card: the documented requirement is ~${f.gb(p.requirementGb)} GB of GPU and the largest card in this computer has ${f.gb(p.maxVramGb)} GB. We will use the cards the way Strata chooses them (split across cards).`,
  "strata.cards.primary": (p, f) =>
    `We will use one card: that way the model answers faster. The documented requirement is ~${f.gb(p.requirementGb)} GB of GPU and the main card Strata recommends (${p.card}) has ${f.gb(p.vramGb)} GB. The other cards are left unused for this model.`,

  "strata.note.qwenQ20":
    "Model RAM+VRAM: 37.6 GB. With little RAM, setup can read experts from the SSD (much slower); a 32 GB PC with a 24 GB GPU runs it in low-RAM mode.",
  "strata.note.qwenIQ2XS":
    "Model RAM+VRAM: 39.2 GB. With little RAM, setup can read experts from the SSD (much slower); a 32 GB PC with a 24 GB GPU runs it in low-RAM mode.",
  "strata.note.qwenIQ3XXS":
    "Model RAM+VRAM: 47.0 GB. With little RAM, setup can read experts from the SSD (much slower).",
  "strata.note.qwenIQ3S":
    "Model RAM+VRAM: 54.8 GB; the best quality (it matches the full model). It needs a 64 GB PC with little else open.",
  "strata.note.coderIQ1M":
    "Half of the experts (code, tools and images): around 32 GB of RAM with a suitable GPU; weaker outside code. A 32 GB PC with a 12–16 GB GPU runs it in low-RAM mode.",
  "strata.note.swiftIQ2XS":
    "It thinks much less before answering, with similar quality: speed per token and RAM match the same size of the original (qwen IQ2_XS: RAM+VRAM 39.2 GB).",
  "strata.note.unslothUDIQ4XS":
    "RAM for all the experts: ~72 GB. With less RAM, setup keeps the experts that fit and reads the rest from the SSD (much slower).",
  "strata.note.unslothUDQ4KXL":
    "RAM for all the experts: ~88 GB. With less RAM, it reads the rest from the SSD (much slower).",
  "strata.note.unslothUDQ5KXL":
    "RAM for all the experts: ~108 GB. With less RAM, it reads the rest from the SSD (much slower).",
  "strata.note.unslothUDQ6KXL":
    "RAM for all the experts: ~118 GB. With less RAM, it reads the rest from the SSD (much slower).",
  "strata.note.unslothQ80":
    "RAM for all the experts: ~136 GB (the reference quality). For ~192 GB PCs.",
  "strata.note.gyroGyroS":
    "The download includes the 28 GB n-gram table (it is read from the SSD and is NOT counted in the fit). The smallest option, for PCs with little memory; lower quality than the 2–3 bit sizes.",
  "strata.note.gyroGyroM":
    "The download includes the 28 GB n-gram table (not counted in the fit). Quality ~IQ3_XXS with ~20% less VRAM; it decodes ~16–21% slower than Q2_0 on 12 GB cards.",
  "strata.note.nvfp4NVFP4":
    "NVIDIA cards only (~80 GB of RAM to keep all the experts in RAM). RTX 50: FP4 cores; other NVIDIA cards: 8-bit precision. It reads images with the original model's reader.",
  "strata.note.nvfp4NVFP4NVIDIA":
    "NVIDIA's own checkpoint (simple rounding): same size and speed as NVFP4. NVIDIA cards only.",
  "strata.note.nvfp4NVFP4QAD":
    "Slightly faster on short prompts. The download (102 GB) is converted once into a Strata pack on the PC (~20–40 min): ~110 GB more disk while it runs (the 102 GB can be deleted afterwards). NVIDIA cards only.",
  "strata.note.qwen36UDQ4KXL":
    "RAM setup plans for: 32 GB (a planning figure, NOT a promise that every machine with that RAM runs it comfortably). The image reader adds 0.9 GB (the app downloads with vision off). On cards that cannot hold most of the experts (e.g. 12–16 GB), the host expert arena lives in system RAM.",
  "strata.note.qwen36UDQ6KXL":
    "RAM setup plans for: 44 GB (a planning figure, not a promise). The image reader adds 0.9 GB (the app downloads with vision off).",
  "strata.note.qwen36Q80":
    "RAM setup plans for: 52 GB (the closest to the full model). The image reader adds 0.9 GB (the app downloads with vision off).",
  "strata.note.ornithQ4KM":
    "RAM setup plans for: 21.7 GB (same hybrid rule as qwen36). The image reader (0.9 GB) IS DOWNLOADED with the model.",
  "strata.note.ornithQ5KM":
    "RAM setup plans for: 25.3 GB. The image reader (0.9 GB) is downloaded with the model.",
  "strata.note.ornithQ6K":
    "RAM setup plans for: 29.2 GB. The image reader (0.9 GB) is downloaded with the model.",
  "strata.note.ornithQ80":
    "RAM setup plans for: 37.8 GB (the closest to the full model). The image reader (0.9 GB) is downloaded with the model.",
  "strata.note.hy4FlashSQ64":
    "Planned memory: 64 GB of RAM + a card of 8 GB or more. The Engram shard (67.6 GB) is downloaded and read from the SSD (it is never loaded into memory). With less memory it runs slower, reading part of it from the SSD. Optional vision: 0.93 GB shard (the app downloads with vision off).",
  "strata.note.hy4FlashSQ96":
    "Planned memory: 96 GB of RAM or a PC with 128 GB of unified memory. The Engram shard (67.6 GB) is downloaded and read from the SSD. Optional vision: 0.93 GB shard.",
  "strata.note.hy4FlashSQ128":
    "Planned memory: 128 GB of RAM or a PC with 128 GB of unified memory (the closest to the full model). The Engram shard (67.6 GB) is downloaded and read from the SSD. Optional vision: 0.93 GB shard.",
  "strata.note.inkling2MiniSQ20":
    "Documented typical hardware: a 24 GB card or 32+ GB unified. The download of EVERY build includes the Vision shard (0.64 GB) and the DFlash 2 file (0.55 GB). The “how much it thinks” levels are chat settings.",
  "strata.note.inkling2MiniSQ15":
    "Documented typical hardware: a 16 GB card, a 24 GB Mac or a 12 GB hybrid (the main quality). The download of EVERY build includes Vision (0.64 GB) + DFlash 2 (0.55 GB).",
  "strata.note.inkling2MiniSQ10":
    "Documented typical hardware: a 12 GB card, a 16 GB Mac or a 4–8 GB hybrid (compact high-speed build). The download of EVERY build includes Vision (0.64 GB) + DFlash 2 (0.55 GB).",
  "strata.note.inkling2MiniGSQRCOIQ3S":
    "Documented typical hardware: a 12–16 GB GPU or hybrid RAM (a range: the lower documented end is used, to be conservative). It keeps 99.2% of the base model's task average. The download includes Vision (0.64 GB) + DFlash 2 (0.55 GB).",
  "strata.note.inkling2MiniUDQ4KXL":
    "Documented typical hardware: a 16–24 GB GPU or hybrid RAM (a range: the lower documented end is used, to be conservative). Basic support. The download includes Vision (0.64 GB) + DFlash 2 (0.55 GB).",
};
