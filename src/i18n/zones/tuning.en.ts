import type { Messages } from "../es";

export const tuning: Messages["tuning"] = {
  title: "Model settings",
  intro: "Change only what you want to fix. The engine or ForJalAI chooses whatever you leave on automatic.",
  reset: "Set everything back to automatic",
  changed: (count) => (count === 1 ? "1 setting fixed" : `${count} settings fixed`),
  automatic: "Automatic",
  automaticNow: (value) => `Automatic · now ${value}`,
  changesAnswers: "It can change the answers slightly, not just the memory used.",
  noneAvailable: "ForJalAI does not know this model's settings yet: it starts with Strata's own configuration.",
  chooseModelFirst: "Choose a model and you will see here what can be adjusted.",
  units: { s: "seconds" },
  groups: {
    context: "Context (what it remembers)",
    experts: "Experts: where they are kept",
    hardware: "Cards and processor",
    speed: "Speed",
    service: "Use and rest",
  },
  expertsIntro:
    "Expert models use only some of their pieces for each word. The closer they are to the card, the faster it runs: card, then memory (RAM) and, last, disk (SSD).",
  card: (index, name) => (name === null ? `Card ${index}` : `Card ${index}: ${name}`),
  mainCard: "main",
  cardsNone: "With none ticked, the engine decides.",
  cardsOrder: "The first one you tick is the main one.",
  cardNumbers: "Card numbers, the main one first",
  sizes: "Common context sizes",
  basalt: {
    kvUnlisted: "This model's documentation does not mention this format: it may not start.",
  },
  knobs: {
    maxContext: {
      label: "Context",
      hint: "How much text it can take into account at once. More context takes more card memory.",
    },
    kv: {
      label: "Precision of the context memory",
      hint: "With fewer bits, the same context takes less memory.",
      options: {
        fp16: "fp16: full, takes the most",
        fp8: "fp8: half the memory",
        int8: "int8: half the memory",
        k8v8: "k8v8: half the memory",
        k8v4: "k8v4: saves more, less faithful",
        q8_0: "q8_0: half the memory, almost as faithful",
        q4_0: "q4_0: takes the least and is the least faithful",
      },
    },
    kvOffload: {
      label: "Where the context memory goes",
      hint: "On the card it is faster. In RAM it leaves room on the card for more experts.",
      options: { on: "On the card", off: "In memory (RAM)" },
    },
    kvResident: {
      label: "Context that stays on the card",
      hint: "The rest goes to RAM. Useful for very long contexts.",
    },
    expertStore: {
      label: "Where the experts live",
      hint: "The most used ones always go to the card; this decides what happens to the others.",
      options: {
        resident: "All in memory (RAM)",
        ramSsd: "RAM and, what does not fit, disk (SSD)",
        gpuSsd: "Card and disk (SSD) only, no RAM",
        mapped: "Windows shares them (RAM and disk)",
      },
      notes: {
        resident: "It is the fastest, but they must all fit.",
        ramSsd: "It allows models larger than your memory, more slowly. Use a fast SSD.",
        gpuSsd: "It leaves the RAM free for other programs. It is the slowest.",
        mapped: "With little free memory it can leave the computer unresponsive.",
      },
    },
    moeStore: {
      label: "Where the experts live",
      hint: "On automatic, the engine puts what fits on the card and the rest in RAM.",
      options: {
        allRam: "All in memory (RAM)",
        layersRam: "In RAM, those of some layers",
      },
      notes: {
        allRam: "It leaves the card for the rest of the model and the context. Useful for models that do not fit on the card.",
        layersRam: "The fewer layers in RAM, the faster, as long as the rest fits on the card.",
      },
    },
    moeLayers: {
      label: "Layers with their experts in RAM",
      hint: "Counted from the first one. Lower the number while it still fits on the card.",
    },
    moeCacheMib: {
      label: "Copy of the most used experts on the card",
      hint: "Card memory to keep the most used experts at hand, even if they live in RAM.",
    },
    moeCacheCpuShare: {
      label: "Experts computed by the processor",
      hint: "From 0 (none) to 1 (all), of those not in the copy on the card.",
    },
    expertVramGb: {
      label: "Experts on the card",
      hint: "Card memory for the most used ones. If you ask for more than there is, it may not start.",
    },
    expertRamGb: {
      label: "Experts in memory (RAM)",
      hint: "Leave at least 4 or 5 GB free for Windows and your programs.",
    },
    expertSlots: {
      label: "Exact number of experts on the card",
      hint: "Only if you know how many you want. On automatic, it fills as many as fit.",
    },
    learnExperts: {
      label: "Remember the most used experts",
      hint: "While you use it, the engine notes every minute which ones you use most, and next time it starts with them on the card. Good if you always do the same thing; if you change subject a lot, it can be slower.",
    },
    adaptSwaps: {
      label: "Experts it moves each time",
      hint: "While it writes, the engine moves the most used ones to the card. 0 turns it off.",
    },
    pleIo: {
      label: "Word table (n-gram)",
      hint: "Reading it from disk saves memory; keeping it in RAM is faster.",
      options: { direct: "Read it from disk", ram: "Keep it in memory (RAM)" },
    },
    cards: {
      label: "Cards it uses",
      hint: "With several, the model is shared between them.",
    },
    gpuLayers: {
      label: "Model layers on the card",
      hint: "On automatic, as many as fit. 0 = everything on the processor.",
    },
    loadMode: {
      label: "How the model is read from disk",
      hint: "Automatic is usually right: if the model fits with room to spare and ForJalAI installed the engine, it reads straight from disk, which starts sooner and leaves more memory free.",
      options: {
        none: "All of it into memory",
        mmap: "As needed (mmap)",
        mlock: "In memory, without Windows moving it out (mlock)",
        dio: "Direct disk reads (DirectIO)",
      },
      notes: {
        mmap: "It allows a model that does not fit in memory, much more slowly. ForJalAI then does not check whether it fits.",
        mlock: "If it does not fit whole, it can leave the computer unresponsive.",
      },
    },
    vramReserveMib: {
      label: "Card memory left free",
      hint: "Raise it if you also use the card for the screen, games or video.",
    },
    cpuThreads: {
      label: "Processor threads",
      hint: "How many it writes with. Automatic is usually right: more than the engine's choice can be slower.",
    },
    readThreads: {
      label: "Processor threads for reading",
      hint: "On automatic it reads with the same ones it writes with; if there is no graphics card and ForJalAI installed the engine, with all of them, which reads sooner. With a card it makes no difference.",
    },
    drafting: {
      label: "Accelerator (predicts words)",
      hint: "It writes words ahead and the model checks them. Depending on the model and the computer, it speeds up or slows down, and the wording may vary a little. On automatic it may stay off.",
      options: { dflash2: "On (DFlash 2)", mtp: "On (MTP)", off: "Off" },
      notes: {
        dflash2: "Try with and without it, and keep whichever is faster on your computer.",
      },
    },
    repeats: {
      label: "Write repeated text ahead",
      hint: "When the model is copying something that has already come up, such as a file where it changes three lines, it writes that piece ahead and the model checks it, which is usually more than twice as fast. Normal text goes at the same speed. The odd word may come out different. On automatic it is on if ForJalAI installed the engine.",
      options: { on: "On", off: "Off" },
    },
    drafter: {
      label: "Accelerator it uses",
      hint: "Which small model writes the words ahead.",
      options: { dflash2: "DFlash 2", mtp: "MTP" },
    },
    spec: {
      label: "Words the accelerator writes ahead",
      hint: "0 turns it off. More is not always faster.",
    },
    prefill: {
      label: "Reading the input text",
      hint: "In larger blocks it reads long texts faster, using more card memory.",
      options: {
        "auto:8192": "Blocks of up to 8,192 tokens",
        "auto:16384": "Blocks of up to 16,384 tokens",
        "auto:32768": "Blocks of up to 32,768 tokens",
        "4096": "Blocks of 4,096 tokens",
        "2048": "Blocks of 2,048 tokens",
      },
    },
    promptBatch: {
      label: "Text it reads at once",
      hint: "Larger reads long texts sooner and takes more card memory.",
    },
    prefillCpuShare: {
      label: "Share of the reading done by the processor",
      hint: "From 0 (none) to 1 (all).",
    },
    parallel: {
      label: "Conversations at once",
      hint: "How many it serves at the same time. Each extra one takes memory.",
    },
    idleUnloadS: {
      label: "Rest when not in use",
      hint: "Seconds without use before it frees the memory; it loads again when you write. 0 = never.",
    },
    conversationCacheMib: {
      label: "Conversations kept in memory (RAM)",
      hint: "Going back to a conversation does not need reading it all again. 0 turns it off.",
    },
    conversationDiskMib: {
      label: "Conversations kept on disk",
      hint: "The same, on disk: more fit and it takes a little longer. 0 turns it off.",
    },
  },
};
