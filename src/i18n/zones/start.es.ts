/**
 * «Empezar» y las frases de instalación, descarga, equipo y recomendador que
 * comparte con Engine Studio (T3b, fase 4a-2). Español: la fuente.
 *
 * Lo que redacta Rust (motivos, avisos y reglas del recomendador, notas de
 * dependencias…) llega ya escrito y se traduce en la fase 4b.
 */
export const start = {
  descriptionSimple: "Te ayudamos a elegir un modelo para tu equipo y lo dejamos listo para conversar.",
  descriptionAdvanced:
    "Recomendación de un motor y un modelo a partir de tu equipo y de lo que vas a hacer, con criterios y fuentes; instalación, descarga, configuración y arranque en un solo paso.",
  desktopOnly: "Esta página necesita la aplicación de escritorio.",
  yourMachine: "Tu equipo",
  readingMachine: "Leyendo cómo es tu equipo…",
  machineError: "No se ha podido leer cómo es tu equipo.",
  intro:
    "Te haremos dos preguntas sobre lo que vas a hacer y te recomendaremos un modelo que funcione bien en este equipo.",
  begin: "Empezar",
  recommendFailed: (reason: string) => `No se pudo preparar la recomendación: ${reason}`,
  engineRunning:
    "Ya hay un motor en marcha. Detenlo en «Motores» antes de empezar con otro.",
  installTitle: (name: string) => `Instalar y empezar: ${name}`,

  /* Cuestionario */
  questionTitle: "¿Para qué lo vas a usar?",
  questionDescription:
    "Marca todo lo que quieras. Si no marcas nada, te recomendamos uno que sirva para todo.",
  usesLegend: "Lo que vas a hacer",
  preferenceLegend: "¿Qué prefieres?",
  back: "Atrás",
  searching: "Buscando…",
  seeRecommendation: "Ver mi recomendación",
  dontKnow: "No sé, recomiéndame uno para todo",
  uses: {
    chat: "Conversar y escribir",
    coding: "Programar",
    documents: "Leer documentos largos",
    agents: "Usar herramientas y hacer tareas por pasos",
    reasoning: "Razonar problemas difíciles",
    images: "Entender imágenes",
  },
  preferences: {
    fast: "Que responda rápido",
    balanced: "Equilibrado",
    quality: "La mejor calidad posible",
  },
  preferenceHints: {
    fast: "Elige la opción que más rápido responde en tu equipo.",
    balanced: "Lo que mejor encaja con lo que vas a hacer, sin sacrificar rapidez.",
    quality:
      "Dentro de cada modelo, la versión de más calidad según su autor, aunque sea más lenta.",
  },

  /* Lo elegido, en una línea (también ordena el Catálogo). */
  forEverything: "Para todo",
  /** Tras «Ordenado para:». */
  everything: "Todo",
  /** Para la columna del Catálogo. */
  usesShort: {
    chat: "Conversar",
    coding: "Programar",
    documents: "Documentos largos",
    agents: "Herramientas",
    reasoning: "Razonar",
    images: "Imágenes",
  },
  preferencesShort: {
    fast: "Respuestas rápidas",
    balanced: "Equilibrado",
    quality: "Más calidad",
  },
  change: "Cambiar",

  /* Las cuatro cifras de la recomendación */
  figures: {
    speed: "Rapidez",
    download: "Descarga",
    memory: "Memoria que usará",
    text: "Cuánto texto recuerda",
  },
  notAvailable: "no disponible",
  notMeasured: "sin medir todavía",
  measuredHere: (tps: string) => `unos ${tps} tokens por segundo`,
  measuredHereNote: (answers: string) => `medido en tu equipo, en ${answers}`,
  speedPlain: {
    allInCards: "la más alta",
    cardsAndRam: "intermedia",
    mostlyRam: "baja",
    withDiskReads: "la más baja",
  },
  speedPlainNote: {
    allInCards: "cabe entero en tus tarjetas gráficas; sin medir todavía",
    cardsAndRam: "usa las tarjetas y la memoria del equipo; sin medir todavía",
    mostlyRam: "usa sobre todo la memoria del equipo; sin medir todavía",
    withDiskReads: "lee parte del modelo del disco; sin medir todavía",
  },
  pages: (n: string) => `unas ${n} páginas`,
  contextTokens: (n: string) => `${n} tokens de contexto`,

  /* Recomendador */
  speedTiers: {
    allInCards: "Todo en las tarjetas gráficas",
    cardsAndRam: "Tarjetas gráficas y memoria del equipo",
    mostlyRam: "Sobre todo en la memoria del equipo",
    withDiskReads: "Con lecturas del disco",
  },
  engineStatus: {
    compatible: "Compatible",
    incompatible: "No compatible",
    unverified: "Sin comprobar",
  },
  sizeUnknown: "tamaño sin dato",
  publishedFigure: (tps: string, test: string, hardware: string) =>
    `${tps} tok/s publicados por su autor (${test}; ${hardware})`,
  publishedApplies: (figure: string) =>
    `${figure}. No es una cifra para este equipo: solo ordena entre modelos.`,
  publishedNotApplied: (figure: string, reason: string) => `${figure}. No se usa: ${reason}.`,
  measuredFigure: (tps: string) => `${tps} tok/s medidos`,
  measuredAnswers: (count: number) => (count === 1 ? "1 respuesta" : `${count} respuestas`),
  measuredOn: (date: string) => `el ${date}`,
  measuredBetween: (first: string, last: string) => `del ${first} al ${last}`,
  measuredNotCounting: (figure: string, answers: string, when: string, min: number) =>
    `${figure} (${answers}, ${when}; no cuenta: hacen falta ${min})`,
  measuredMedian: (figure: string, answers: number, when: string) =>
    `${figure} (mediana de ${answers} respuestas, ${when})`,

  /* Recomendación */
  candidateTitle: (model: string, engine: string) => `${model} con ${engine}`,
  license: (name: string) => `Licencia: ${name}`,
  licenseOpen: " (licencia abierta habitual)",
  licenseRead: " (lee sus condiciones)",
  speedHere: (line: string) => `Velocidad en tu equipo: ${line}.`,
  speedPublished: (line: string, source: string) => `Velocidad publicada: ${line} Fuente: ${source}`,
  alsoInstall: (engine: string) =>
    `También se instalará ${engine}, el programa que lo pone en marcha.`,
  usesCounted: (uses: string) => `Usos tenidos en cuenta: ${uses}.`,
  rules: "Reglas del recomendador",
  relativeRule: (tier: string) => `${tier} (regla relativa)`,
  alreadyDownloaded: "Ya descargado",
  alreadyDownloadedAt: (path: string) => `Ya descargado (${path})`,
  eligible: "Elegible",
  otherVersion: (model: string, engine: string) =>
    `Otra versión de ${model} con ${engine}: no compite (se elige una por modelo)`,
  noneTitle: "No hay una opción que podamos recomendarte",
  goEngineStudio: "Ir a Motores",
  bestForYou: "Lo mejor para ti",
  startChat: "Empezar a conversar",
  otherOptions: "Otras opciones",
  startWithThis: "Empezar con esta",
  moreOptions: "¿Buscas otra cosa?",
  seeAll: "Ver todas las opciones",
  seeAllHint: "El catálogo completo, ordenado para lo que has elegido.",

  /* Progreso de «Instalar y empezar» */
  stepsLabel: "Pasos de «Instalar y empezar»",
  stepStatus: {
    pending: "Pendiente",
    running: "En curso",
    done: "Hecho",
    skipped: "Ya estaba hecho",
    failed: "Detenido",
  },
  detail: (detail: string) => `Detalle: ${detail}`,
  openChat: "Abrir chat",
  tuneOffer:
    "Si quieres que vaya lo más rápido posible en este equipo, ForJalAI puede probar unos ajustes. Tarda unos 5 minutos, y puedes hacerlo cuando quieras en Pruebas de velocidad.",
  tuneOfferButton: "Afinar para este equipo",
  stop: "Detener",
  continue: "Continuar",
  stepCheck: (engine: string) => `Comprobar ${engine}`,
  stepInstall: (engine: string) => `Instalar ${engine}`,
  stepUse: (model: string) => `Usar ${model} (ya está descargado)`,
  stepDownload: (model: string, size: string) => `Descargar ${model} (${size})`,
  downloadSizes: (model: string, extra: string) => `modelo ${model} + archivos adicionales ${extra}`,
  stepConfigure: "Preparar la configuración para tu equipo",
  stepStart: "Ponerlo en marcha",
  blockedVersion: (engine: string) =>
    `No se ha podido saber qué versión de ${engine} instalar (sin conexión con su página oficial o sin versión para tu equipo). Inténtalo de nuevo más tarde.`,
  blockedBecause: (engine: string, why: string) => `No se ha podido saber qué versión de ${engine} instalar. ${why}`,

  /* Líneas de progreso (también en Engine Studio) */
  progressStarting: "Empezando…",
  downloadingEngine: (done: string, total: string) => `Descargando el motor: ${done} de ${total}`,
  downloadingEngineNoSize: "Descargando el motor…",
  verifyingDownload: "Comprobando que la descarga es la oficial…",
  extracting: "Colocando los archivos…",
  components: (done: number, total: number) => `Preparando los componentes: ${done} de ${total}`,
  componentsNoCount: "Preparando los componentes…",
  remaining: (time: string) => ` · quedan unos ${time} (estimación)`,
  downloadStarting: "Empezando la descarga…",
  progressOf: (done: string, total: string) => `${done} de ${total}`,
  gbOf: (done: string, total: string) => `${done} de ${total} GB`,
  basaltPhase: {
    preparing: "Preparando la descarga",
    verifyingPartial: "Comprobando lo ya descargado",
    downloading: "Descargando",
    finalStretch: "Comprobando el archivo y colocándolo en su carpeta",
    done: "Descargado",
  },
  strataPhase: {
    downloading: "Descargando el modelo",
    verifying: "Comprobando el archivo",
    draft: "Bajando el acelerador",
    preparing: "Preparando",
    installing: "Instalando lo que el modelo necesita",
    configuring: "Guardando la configuración",
  },
  diskActivity: (speed: string) => `escribiendo en el disco a ${speed}`,
  filePart: (phase: string, part: number, total: number) => `${phase} (parte ${part} de ${total})`,

  /* Resultados y fallos del recorrido */
  engineReadyInstalled: (engine: string) => `${engine} ya está instalado y listo.`,
  missingComponents: (engine: string) =>
    `A ${engine} le faltan componentes que tu equipo debe tener; complétalos desde «Motores» y vuelve a intentarlo.`,
  stoppedKept: "Detenido. La instalación sigue en tu equipo.",
  prepareFailed: (engine: string, phrase: string) => `No se pudo preparar ${engine}: ${phrase}`,
  engineReady: (engine: string) => `${engine} está listo.`,
  installedNotPrepared: (engine: string, phrase: string) =>
    `${engine} se instaló, pero no se pudo preparar: ${phrase}`,
  missingComponentsAfterInstall: (engine: string) =>
    `A ${engine} le faltan componentes que tu equipo debe tener; complétalos desde «Motores».`,
  stoppedNothing: "Detenido: no se ha instalado nada.",
  exeMissing: (engine: string) =>
    `${engine} se instaló, pero no se encuentra su programa. Vuelve a intentarlo.`,
  installed: (engine: string) => `${engine} instalado.`,
  alreadyPresent: "Ya estaba descargado: no se descarga otra vez.",
  downloadedChecked: "Descargado y comprobado.",
  stoppedKeepDownload:
    "Detenido. Lo descargado se conserva: pulsa «Continuar» para seguir donde lo dejaste.",
  missingEngine: "Falta el motor.",
  engineUnfinished: (engine: string) =>
    `La instalación de ${engine} no llegó a terminar. Pulsa «Reintentar» para volver a intentarlo.`,
  strataModelGone: "Ese modelo ya no está en la lista de Strata de esta versión.",
  stoppedRetry: "Detenido. Pulsa «Continuar» para volver a intentarlo.",
  strataModelMissing:
    "Strata terminó la descarga, pero no se encuentra el modelo. Vuelve a intentarlo.",
  downloaded: "Descargado.",
  missingModel: "Falta el modelo.",
  doesNotFit:
    "Con el modelo ya en tu equipo, la comprobación dice que no cabe en su memoria: no se pone en marcha. Prueba con otra de las opciones.",
  sameConfig: "Ya tenías esta misma configuración guardada: se usa esa.",
  configSaved: "Configuración guardada.",
  strataConfigFailed: "No se ha podido preparar la configuración de Strata.",
  missingConfig: "Falta la configuración.",
  startingEngine: "Arrancando… (cargar el modelo puede tardar unos minutos)",
  running: "En marcha.",
  startFailed: "No se pudo poner en marcha.",
  startStopped: "Se detuvo antes de estar listo. Pulsa «Continuar» para ponerlo en marcha.",

  /* Fallos de instalación y preparación (código estable del backend → frase
   * llana; espejo de los `code()` de install.rs, download.rs, extract.rs y
   * prepare.rs). Un código desconocido recibe `unexpectedFailure`. */
  unexpectedFailure: "se ha producido un fallo inesperado",
  installFailureSentence: (target: string, phrase: string) =>
    `No se pudo instalar ${target}: ${phrase}. No se ha cambiado nada en tu equipo.`,
  installFailure: {
    invalidVersion: "la versión pedida no se puede usar como carpeta de instalación",
    unknownEngine: "el registro de motores no conoce ese motor",
    engineNotInstallable: "ese motor no se puede instalar desde la app",
    releaseNotFound: "el catálogo conservado no tiene esa versión del motor",
    notCompatible: "el paquete recomendado para este equipo no es compatible",
    digestMissing:
      "la fuente oficial no publica el código de verificación (SHA-256) del paquete",
    digestInvalid: "el código de verificación publicado no tiene una forma válida",
    sizeMissing: "la fuente oficial no publica el tamaño del paquete",
    insufficientSpace: "no hay espacio libre suficiente en el disco de destino",
    packageMismatch: "el paquete recomendado no coincide con el manifiesto del motor",
    sourceRejected: "no se ha podido validar la dirección de descarga del paquete",
    alreadyInstalled: "ya existe una instalación de esta versión",
    cardNotSeen: "el motor nuevo no ve tu tarjeta gráfica (reinicia el equipo o actualiza el controlador de AMD)",
    installInProgress: "ya hay otra instalación o preparación de motor en curso",
    cancelled: "la instalación ha sido cancelada y no se ha instalado nada",
    entrypointMissing: "el paquete publicado no tiene la forma esperada",
    entrypointCheckFailed: "no se ha podido comprobar el paquete publicado en este equipo",
    strataFeedCheckFailed: "la verificación previa a la instalación falló",
    strataFeedCheckIncomplete: "no se pudo completar la verificación previa a la instalación",
    outsideScope: "la carpeta de instalación queda fuera del ámbito permitido",
    storageError: "no se ha podido completar la operación de almacenamiento",
    installationNotFound:
      "no se ha encontrado ninguna instalación hecha por la app con ese identificador",
    inUse: "la instalación está en uso",
    internalError: "un fallo interno impidió completar la operación",
    unreachable: "no se ha podido contactar con la fuente oficial",
    timeout: "la conexión con la fuente oficial ha caducado (tiempo de espera agotado)",
    httpStatus: "la fuente oficial ha respondido de forma inesperada",
    rateLimited: "la fuente oficial ha limitado las consultas (demasiadas peticiones)",
    redirect: "la descarga ha sido redirigida a una dirección no permitida",
    redirectRejected: "la descarga ha sido redirigida a una dirección no permitida",
    sizeExceeded: "la descarga ha superado el tamaño publicado del paquete",
    digestMismatch:
      "el paquete descargado no coincide con el código de verificación (SHA-256) publicado",
    io: "se ha producido un fallo de lectura o escritura en el equipo",
    other: "se ha producido un fallo inesperado",
    unsafeEntryPath: "el paquete contiene un fichero con una ruta no segura",
    symlinkEntry: "el paquete contiene enlaces que no se admiten",
    encryptedEntry: "el paquete contiene un fichero cifrado",
    tooLarge: "el paquete supera los límites de extracción permitidos",
    invalidArchive: "el paquete no es un archive válido",
    ipcRejected: "la respuesta de la app no se ha podido procesar",
  } as Readonly<Record<string, string>>,
  prepareFailure: {
    notAppManaged:
      "esa instalación no fue hecha por la app (las instalaciones del usuario no se tocan)",
    pythonBaseMissing: "falta el Python que la app necesita para preparar el motor",
    inUse: "la instalación está en uso",
    outsideScope: "la carpeta de instalación queda fuera del ámbito permitido",
    cancelled: "la preparación ha sido cancelada",
    operationInProgress: "ya hay otra instalación o preparación de motor en curso",
    venvCreationFailed: "no se ha podido crear el entorno Python de la instalación",
    packageInstallFailed: "no se han podido instalar las dependencias del motor",
    noBinaryWheel:
      "las dependencias del motor no tienen una versión lista para instalarse en tu equipo",
    networkUnavailable:
      "no hay conexión disponible para descargar las dependencias del motor",
    inactivityTimeout:
      "la preparación se ha detenido por falta de actividad durante demasiado tiempo",
    timeout: "la preparación ha tardado demasiado y se ha detenido",
    insufficientSpace: "no hay espacio libre suficiente en el disco de destino",
    unsupportedPlatform:
      "la preparación del entorno Python no está disponible en este sistema operativo",
    pipCheckFailed: "la verificación del entorno Python ha fallado",
    spawnFailed: "no se ha podido ejecutar la preparación en este equipo",
    storageError: "no se ha podido completar la preparación por un fallo de almacenamiento",
    manifestIncomplete: "el motor no declara cómo preparar su entorno Python",
    updateFailed: "la actualización del motor no se ha podido completar",
    bundledRuntimeMissing:
      "la instalación del motor no trae una pieza interna necesaria para actualizarlo",
    internalError: "un fallo interno impidió completar la preparación",
    ipcRejected: "la respuesta de la app no se ha podido procesar",
  } as Readonly<Record<string, string>>,

  /* Equipo: frase de Sencillo y etiquetas */
  machine: {
    sentenceStart: (os: string) => `Tu equipo: ${os}`,
    cpuUnknown: "modelo de CPU no disponible",
    memoryUnknown: "memoria no disponible",
    memory: (gb: string) => `${gb} GB de memoria`,
    diskUnknown: "espacio de disco no disponible",
    disk: (gb: string) => `${gb} GB libres en disco`,
    noGpu: "no se ha encontrado tarjeta gráfica compatible",
    gpuUnchecked: "no hemos podido comprobar tu tarjeta gráfica",
    /** «2 tarjetas gráficas NVIDIA RTX 5090 de 32 GB». */
    gpuGroup: (count: number, descriptor: string, gb: string | null) =>
      `${count} ${count === 1 ? "tarjeta gráfica" : "tarjetas gráficas"} ${descriptor}${
        gb === null ? "" : ` de ${gb} GB`
      }`,
    gpuIntegrated: "integrada",
    gpuOtherVendor: "de otro vendor",
    and: " y ",
    osUnknown: "SO desconocido",
    archUnknown: "arquitectura desconocida",
    otherVendor: "otro vendor",
    physicalCores: (n: number) => `${n} físicos`,
    logicalCores: (n: number) => `${n} lógicos`,
    gpuNoName: (vendor: string) => `GPU ${vendor} (nombre no disponible)`,
  },
};
