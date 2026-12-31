/**
 * Engine Studio · asistente «Configurar y arrancar» (T3b, fase 4a-2) y las
 * frases de `lib/` que pinta (strataGuided, guidedSetup, filePicker).
 * Español: la fuente.
 *
 * Lo que componía Rust (resúmenes, explicaciones, motivos de tarjetas,
 * veredictos llanos…) llega como código + datos y se redacta en la zona
 * `backend` (4b-2). Las evidencias son citas: se muestran tal cual.
 */
export const guided = {
  title: "Configurar y arrancar",
  descriptionSimple:
    "Del motor instalado al chat: el asistente propone una configuración a partir de tu equipo y la pone en marcha.",
  descriptionAdvanced:
    "Del motor instalado al chat: el asistente propone una configuración a partir de tu equipo y la lanza por el supervisor de procesos.",
  stepOf: (step: number) => `Paso ${step} de 3`,
  progressLabel: "Progreso de la configuración",
  stepEngine: "1. Motor",
  stepModel: "2. Modelo",
  stepReview: "3. Revisar y arrancar",
  back: "Atrás",
  continue: "Continuar",
  source: (text: string) => `Fuente: ${text}`,
  withCode: (message: string, code: string) => `${message} (código: ${code})`,
  pickerFailedExe: "No se pudo abrir el selector de archivos; elige una instalación detectada.",
  pickerFailedModel: "No se pudo abrir el selector de archivos; elige un modelo descubierto.",
  pickerFailedFolders: "No se pudo abrir el selector de carpetas.",

  /* Pasos 2 y 3: lo que comparten los tres motores */
  presentModels: "Modelos que ya tienes",
  noPresentModels: (engine: string) => `No encontramos ningún modelo para ${engine}. Descarga uno de la lista de abajo.`,
  notIdentifiable: "no lo reconocemos",
  architecture: (arch: string) => `arquitectura ${arch}`,
  setup: "Con qué configuración",
  setupProposed: "La que propone ForJalAI",
  savedAsIs: "Arrancará con la configuración que ya tienes guardada, sin cambiarla.",
  conversations: (tokens: string) => `Podrás mantener conversaciones de hasta ${tokens}.`,
  contextAuto: "El motor decidirá cuánto texto puede recordar.",

  /* Propuesta de llama.cpp */
  llama: {
    notIdentifiable: "No reconocemos este modelo, así que no podemos proponer su configuración.",
    auto: "Automático",
    nameEvidence: "Decisión de la app sobre el almacén de perfiles de llama.cpp.",
    modelEvidence: "Archivo encontrado en este equipo.",
    contextExplanation: "Calculado para que el modelo y la conversación quepan en este equipo.",
    contextEvidence: "Estimación de ForJalAI, la misma con la que recomienda el modelo.",
    accessEvidence: "La app arranca el servidor de llama.cpp solo en 127.0.0.1.",
  },

  /* Paso 1: motor */
  searchingInstallations: "Buscando instalaciones de motor en este equipo…",
  noEngineTitle: "Todavía no hay ningún motor instalado",
  noEngineDescription: "Instala uno arriba, en el panel del motor; cuando termine, podrás elegirlo en este paso.",
  noInstallationsTitle: "No encontramos instalaciones del motor",
  noInstallationsDescription:
    "Instala uno arriba, en el panel del motor, o elige su ejecutable con «Elegir ejecutable…».",
  chooseEngine: "Elige el motor",
  chooseVersion: (engine: string) => `Versión de ${engine}`,
  engineMissingTitle: (engine: string) => `${engine} todavía no está instalado`,
  engineMissingDescription: "Instálalo arriba y sigue aquí, o elige otro motor en el desplegable.",
  detectedInstallations: "Instalaciones detectadas (solo lectura)",
  chosenPath: (path: string) => `Ruta elegida: ${path}`,
  chosenByYouFem: "· seleccionada por ti",
  pickExe: "Elegir ejecutable…",
  searchAgain: "Buscar de nuevo",
  rescan: "Reescanear",

  /* Paso 2: modelo (Basalt) */
  searchingModels: "Buscando modelos en las carpetas conocidas…",
  noModels:
    "No encontramos ningún modelo. Descarga uno de la lista de abajo, elige un archivo `.basalt` que ya tengas o escanea la carpeta donde esté.",
  chosenFile: (path: string) => `Archivo elegido: ${path}`,
  chosenByYouMasc: "· seleccionado por ti",
  pickModel: "Elegir archivo de modelo…",
  scanFolders: "Escanear carpetas…",
  downloadAnother: "Descargar otro modelo…",
  downloadableModels: "Modelos para descargar que caben en este equipo",
  noDownloadableModels: (engine: string) => `No hay más modelos de ${engine} que quepan en este equipo.`,
  seeAllModels: "Ver todos tus modelos",

  /* Paso 2: modelo (Strata) */
  download: (size: string) => `Descarga: ${size}`,
  chosen: "Elegido",
  noDownloadOffered: "No se ofrece descarga:",
  downloadEllipsis: "Descargar…",
  downloadOnlyAppInstalls:
    "La descarga solo está disponible para instalaciones de Strata creadas por la app. Esta instalación fue detectada en tu equipo: los modelos ya presentes sí se pueden configurar.",
  notFittingFolded: (count: number) => `Los que no caben en tu equipo (${count})`,
  rowNotIdentifiable:
    "Este modelo no se puede identificar en el catálogo documentado de Strata: no podemos proponer su configuración. Elige otro modelo ya presente o descarga uno del catálogo.",
  noInstallRoot:
    "No se puede determinar la carpeta de la instalación de Strata elegida (su lanzador no es el declarado por la app). Elige una instalación de Strata con lanzador «bin» —la que hace la app desde su catálogo—.",

  /* Descarga de Strata */
  downloadConfirmLabel: "Confirmación de descarga",
  downloadQuestion: (label: string) => `¿Descargar «${label}»?`,
  downloadExplanation: "El instalador de Strata descarga y prepara el modelo en la carpeta de datos de Strata.",
  downloadSize: (size: string) => `Tamaño de descarga: ${size}`,
  downloadExtras: (size: string) => `(incluye ${size} de complementos documentados)`,
  downloadFolder: (path: string) => `Carpeta destino: ${path}`,
  notReadable: "no legible",
  downloadContext: (tokens: string) =>
    `Contexto: ${tokens} (valor prudente dentro del rango documentado).`,
  cards: "Tarjetas:",
  oneCard: "Una tarjeta",
  mainCard: "· la principal que recomienda Strata",
  allCards: "Todas las tarjetas",
  installerSplits: "· las reparte el instalador de Strata",
  downloadButton: "Descargar",
  cancel: "Cancelar",
  recovered: "Descarga recuperada — ",
  progressLabel2: (heading: string) => `Progreso de la descarga — ${heading}`,
  noBytesYet: "El instalador todavía no ha reportado bytes.",
  readEstimated: "(lectura, estimado)",
  estimated: "(estimado)",
  remaining: (time: string) => ` · quedan ~${time} (estimado)`,
  silenceMeasured:
    "El medidor del sistema tampoco mide escritura ni lectura desde entonces: la descarga puede estar esperando al servidor (Strata sigue intentando). Puedes seguir esperando o cancelar la descarga.",
  silenceEvents:
    "El descargador de Strata puede tardar en reportar bytes mientras trabaja (por ejemplo, comprobando el archivo del modelo). Puedes seguir esperando o cancelar la descarga.",
  provenance: "Procedencia del progreso",
  cancelling: "Cancelando…",
  cancelDownload: "Cancelar descarga",
  installerReport: "Lo que informó el instalador de Strata (últimas líneas reales)",
  finishedListed:
    "La descarga que estaba en curso ha terminado: el modelo aparece en la lista de los que ya tienes.",
  finishedChosen: "La descarga ha terminado: el modelo queda elegido.",
  finishedNoFile:
    "La descarga ha terminado, pero el instalador de Strata no informó el archivo del modelo: elígelo en la lista de los que ya tienes.",
  downloadCancelled: "La descarga se ha cancelado: no se ha completado.",
  recovering: "Recuperando la descarga",
  preparing: "Preparando",
  noDocumentedFigures: "sin cifras documentadas",
  headingFinishing: "Terminando la descarga (últimos trozos, va más lento)",
  headingWaiting: "Esperando al servidor",
  waitingDetail: (seconds: number) => `sin actividad medida desde hace ${seconds} s`,
  silenceNotice: (minutes: number) => `Sin noticias del descargador desde hace ${minutes} min…`,
  provLastEvent: (progress: string) => `Último evento de Strata: ${progress}.`,
  provNoEvents: "Todavía no hay eventos reales del instalador de Strata.",
  provMeasured: (written: string, read: string) =>
    `Medido por el sistema (job del proceso): ${written} escritos · ${read} leídos desde el lanzamiento.`,
  provNotMeasured:
    "El sistema no está midiendo la E/S de la descarga (declarado; sin medición no se inventa cifra).",
  provShownMeasured: (shown: string) =>
    `Progreso mostrado: ${shown} — manda la medida del sistema (bytes ya presentes al lanzar + escritos medidos desde el lanzamiento); máximo entre evento y medida, acotado al total; la barra nunca retrocede.`,
  provShownEvent: (shown: string) =>
    `Progreso mostrado: ${shown} — manda el evento de Strata (el mayor done_bytes recibido); máximo entre evento y medida, acotado al total; la barra nunca retrocede.`,
  fit: { fits: "Cabe en tu equipo", doesNotFit: "No cabe", unverified: "Sin verificar" },
  downloadErrors: {
    operationInProgress:
      "Hay otra operación de motor en curso (instalar, preparar o descargar). Espera a que termine e inténtalo de nuevo.",
    notAppManaged:
      "La descarga solo está disponible para instalaciones de Strata creadas por la app. Instala Strata desde el catálogo de la app e inténtalo de nuevo.",
    notStrataInstallation: "La instalación elegida no es de Strata. Elige una instalación de Strata.",
    bundledRuntimeMissing:
      "La instalación de Strata no trae el runtime incluido y la descarga no puede ejecutarse. Reinstala Strata desde el catálogo de la app.",
    unknownModel: "Ese modelo ya no está en el catálogo documentado. Vuelve a consultar el catálogo.",
    invalidContext: "El contexto pedido queda fuera del rango documentado del instalador de Strata.",
    invalidGpuIndex:
      "La tarjeta elegida no existe en este equipo: elige una tarjeta detectada o deja que Strata elija.",
    modelNotPresent:
      "El modelo no está en tu equipo: descárgalo primero. Este paso solo reescribe la configuración de tarjetas de un modelo ya descargado.",
    unconfirmed:
      "La descarga requiere una confirmación explícita: confirma en la interfaz qué modelo descargar y cuánto ocupa antes de lanzarla.",
    insufficientSpace:
      "No hay espacio suficiente en el disco de Strata para esta descarga: no se lanzó nada. Libera espacio o elige un modelo más pequeño.",
    cancelled: "La descarga se ha cancelado: no se ha completado.",
    inactivityTimedOut:
      "La descarga se ha detenido por inactividad (el instalador de Strata dejó de reportar progreso). Inténtalo de nuevo.",
    spawnFailed: "No se pudo iniciar la descarga. Inténtalo de nuevo.",
    strataInstallFailed:
      "El instalador de Strata falló durante la descarga. El detalle está en el modo avanzado.",
  } as Readonly<Record<string, string>>,

  /* Paso 3: propuesta */
  profileName: "Nombre del perfil",
  port: "Puerto",
  contextTokens: "Contexto (tokens)",
  kvCache: "Caché KV (cuantización)",
  pleIo: "Lectura de la tabla de n-gramas",
  kvResident: "Celdas de caché en VRAM",
  kvResidentHint: (min: string) => `0 (sin celdas fijas) o al menos ${min}; lo valida el backend`,
  parallel: "Solicitudes simultáneas",
  parallelHint: "1 a 64 (el motor lo denomina --max-running)",
  vramReserve: "Reserva de VRAM (MiB)",
  ramReserve: "Reserva de RAM (MiB)",
  peerReserve: "Reserva peer (MiB)",
  residentExperts: "Expertos residentes",
  gpuMode: "Modo multi-GPU",
  gpus: "Tarjetas gráficas",
  cardIndexes: "Índices de tarjetas",
  slotRetired:
    "«Cada slot con el contexto completo» se retiró del motor en 0.6.0: el valor se conserva en el perfil guardado pero no se aplica al arrancar.",
  expertCacheAuto: "Automático: el motor decide.",
  consulting: "Consultando tu equipo y la instalación elegida…",
  estimateDeclaration: (text: string) => `Declaración de la estimación: ${text}`,
  memoryPlan: "Reparto de memoria",
  estimate: "Estimación",
  colLevel: "Nivel",
  colFigure: "Cifra estimada",
  colCertainty: "Certeza",
  colDetail: "Qué vive aquí y fuente",
  missingComponents: (list: string) =>
    `A esta instalación le falta: ${list}. Se recomienda completarlo desde «Versiones» (en «Motores») antes de arrancar; el arranque puede fallar si falta algo.`,
  excludedSimple: (names: string, reasons: string) => `No usaremos ${names}: ${reasons}.`,
  theCard: (index: number) => `la tarjeta ${index}`,
  excludedAdvanced: (index: number, name: string | null, reason: string) =>
    `Tarjeta ${index}${name !== null ? ` (${name})` : ""}: ${reason}`,
  createFailed: (error: string) => `No se pudo crear el perfil: ${error}`,
  doesNotFitBasalt:
    "Este modelo claramente no cabe en este equipo: no te lo ofrecemos. Prueba con un modelo más pequeño o libera memoria (el veredicto puede cambiar).",
  doesNotFitStrata:
    "Este modelo claramente no cabe en este equipo: no te lo ofrecemos. Prueba con un modelo más pequeño (el veredicto puede cambiar).",
  overrideConfirm:
    "Entiendo que este modelo claramente no cabe en este equipo y quiero intentarlo de todos modos (confirmación explícita; el arranque puede fallar).",
  applyingCards: "Ajustando las tarjetas del modelo…",
  creatingStarting: "Creando y arrancando…",
  starting: "Arrancando…",
  createStart: "Crear y arrancar",
  start: "Arrancar",
  createdBasalt: (name: string) =>
    `El perfil «${name}» ya está creado: «Arrancar» lo lanza de nuevo sin crear duplicados. Para modificar sus valores, usa el editor de perfiles de abajo.`,
  createdStrata: (name: string) =>
    `El perfil «${name}» ya está creado: «Arrancar» lo lanza de nuevo sin crear duplicados.`,
  noReadableVram:
    "No hay tarjetas con VRAM legible en este equipo: la elección de tarjetas queda para el instalador de Strata.",
  contextHint: (min: string, max: string) =>
    `${min}–${max} tokens (rango documentado); lo valida el backend`,
  portHint: "1024–65535; el backend comprueba que esté libre al arrancar",
  choiceUnusable:
    "La elección de modelo ya no es utilizable: vuelve al paso anterior y elige un modelo.",
  fitUnverifiedSimple: "No pudimos verificar si este modelo cabe en tu equipo: podría funcionar o no.",
  fitUnverifiedAdvanced:
    "El encaje de este modelo quedó sin verificar (falta un hecho del equipo o una cifra documentada): no se afirma encaje ni rechazo.",
  cardsOnlyRewrite:
    "El modelo ya está descargado: solo se reescribe la configuración de tarjetas con el comando documentado de Strata (no se vuelve a descargar).",

  /* Propuesta de Strata (la compone la app) */
  strata: {
    present: (model: string) => `El modelo «${model}» ya está en tu equipo.`,
    conversations: (tokens: string, range: string) =>
      `Podrás mantener conversaciones de hasta ${tokens} (valor prudente dentro del rango que documenta Strata: ${range}).`,
    localOnly: "El servicio estará disponible solo en este equipo.",
    allCardsValue: "Todas las tarjetas (las reparte el instalador de Strata)",
    oneCardValue: (name: string | null, card: number) =>
      name !== null ? `Una tarjeta (${name}, tarjeta ${card})` : `Una tarjeta (tarjeta ${card})`,
    nameExplanation: "Nombre legible propuesto por la app.",
    nameEvidence: "Decisión de la app sobre el almacén de perfiles de Strata.",
    model: "Modelo",
    modelExplanation:
      "El modelo procede del catálogo documentado de Strata; el archivo que lo describe lo escribió el instalador de Strata al descargarlo.",
    cards: "Tarjetas",
    cardsEvidence:
      "strata_control/gpu_roles.py del Control instalado 0.1.78 (tarjeta principal: tarjetas idénticas → la de número más alto; resto → la de más memoria); requisito de GPU del catálogo documentado (MODELS.md de la release v0.2.29); VRAM de las tarjetas: sondeo de GPUs de la app (lectura de solo lectura).",
    contextExplanation:
      "Valor por defecto prudente dentro del rango documentado. El contexto con el que el modelo atiende lo fija el archivo que escribió el instalador de Strata al descargar el modelo; el valor del perfil queda registrado aquí.",
    contextEvidence:
      "TERMINAL_LAUNCH.md de la release v0.2.29 (pantalla Context: 8K–512K); defecto prudente de la app.",
    portExplanation:
      "La app propone el 8080, primer puerto de su rango 8080–8180. La comprobación real de que el puerto esté libre la hace el backend al arrancar (tabla de conexiones del sistema): si está ocupado, el arranque se rechaza con un mensaje claro.",
    portEvidence:
      "Política de la app (mismo rango que el motor Basalt); comprobación real en el arranque (tabla TCP del sistema).",
    access: "Acceso",
    accessValue: "Solo este equipo (127.0.0.1)",
    accessExplanation:
      "El servicio escuchará solo en esta máquina; Strata no exige clave en el acceso local.",
    accessEvidence:
      "INSTALL.md y AI_REFERENCE.md de la release v0.2.29 (defecto local http://127.0.0.1:8080; sin clave en local).",
  },

  /* Fallo del arranque */
  failureTitle: "Configuración guiada · el arranque falló",
  failureChange: "Cambiar instalación o modelo",
  failureDescription: "Lo que el registro conservado permite afirmar sobre la ejecución fallida.",
  failureBadge: "Error",
  slowTitle: "Antes de arrancarlo",
  codeSuffix: (code: string) => ` (código: ${code})`,
  strataEnded: (phase: string | null, exitCode: number | null) =>
    `El servicio de Strata terminó en la fase «${phase ?? "sin declarar"}»${
      exitCode !== null ? ` con código de salida ${exitCode}` : ""
    }.`,
  diagnosticsUnreadable: (error: string) => `No se pudo leer el diagnóstico de la ejecución: ${error}`,
  logsUnreadable: (error: string) =>
    `No se pudieron leer las líneas del registro de la ejecución: ${error}`,
  diagnosticsDetail: "Detalle técnico del diagnóstico",
  lastLogLines: "Últimas líneas del registro de la ejecución",
  retry: "Reintentar",
  stop: "Detener",
  stopFailed: (error: string) => `No se pudo detener: ${error}`,
  engineEndedWithError: "El motor terminó con error.",

  /* Opciones y etiquetas (labels.ts) */
  kvOptions: {
    fp16: "fp16 (por defecto, todos los modelos)",
    int8: "int8 (más económico; lo indica la guía del modelo)",
  } as Readonly<Record<string, string>>,
  gpuModeNone: "Ninguno (0-1 tarjetas)",
  gpuModePeer: "peer (recomendado para tarjetas iguales)",
  gpuModeSplit: "split (reparte capas entre tarjetas)",
  gpuKindAuto: "Automática (el motor usa la tarjeta principal)",
  gpuKindAll: "Todas las detectadas",
  gpuKindCards: "Tarjetas concretas",
  pleIoNone: "Sin valor (el motor usa su defecto documentado)",
  pleIoDirect: "direct (la tabla se lee del disco)",
  pleIoRam: "ram (la tabla se fija en RAM; exigido en disco mecánico)",
  planLevel: {
    vram: "Tarjetas gráficas (VRAM)",
    ram: "Memoria del equipo (RAM)",
    ssd: "Disco del modelo (SSD)",
  },
  fitVerdict: {
    cards: "Cabe entero en las tarjetas",
    cardsRam: "Tarjetas + memoria del equipo",
    cardsRamDisk: "Tarjetas + memoria + lectura del disco",
    doesNotFit: "Claramente no cabe",
    unknown: "No se pudo estimar",
  },
  installationSource: {
    appInstallation: "instalación de la app",
    profile: "perfil guardado",
    knownDirectory: "directorio conocido",
    systemPath: "PATH del sistema",
    userDirectory: "carpeta elegida",
  },
  versionNoCandidate: "versión sin candidato",
  versionKnown: (version: string) => `versión ${version}`,
  versionInferred: (version: string) => `versión ${version} (candidata)`,
  versionUnknown: "versión desconocida",
  certainty: {
    documented: "Documentado por el motor",
    estimated: "Estimación",
    prudentDefault: "Valor por defecto prudente",
    machineFact: "Hecho del equipo",
  },
  suggestErrors: {
    exeMissing: "No encontramos el motor que elegiste. Revisa que la instalación siga en su carpeta.",
    exeNotFile: "La ruta al motor no es un archivo. Vuelve a elegir la instalación.",
    exeNotRecognized:
      "Esa ruta no corresponde a un motor que la app conozca. Elige una instalación detectada.",
    modelMissing: "No encontramos el modelo que elegiste. Vuelve a elegirlo.",
    modelNotFile: "La ruta al modelo no es un archivo. Vuelve a elegirlo.",
    noFreePort:
      "No hay un puerto libre ahora mismo. Cierra otros programas que escuchen en la red o vuelve a intentarlo.",
    factsUnavailable: "No pudimos leer los datos de tu equipo. Vuelve a intentarlo.",
  } as Readonly<Record<string, string>>,

  /* Selectores de archivos (diálogo nativo) */
  picker: {
    engineExeTitle: "Selecciona el ejecutable de Basalt (basalt.exe)",
    engineExeName: "Ejecutable de Basalt",
    basaltModelTitle: "Selecciona el archivo del modelo (.basalt)",
    basaltModelName: "Modelo Basalt",
    pythonTitle: "Selecciona el intérprete Python (python.exe)",
    pythonName: "Intérprete Python",
    strataFolderTitle: "Selecciona la carpeta de Strata (la que contiene strata.py)",
    strataConfigTitle: "Selecciona la configuración del modelo (strata-….json)",
    strataConfigName: "Configuración de Strata",
    llamaExeTitle: "Selecciona el servidor de llama.cpp (llama-server.exe)",
    llamaExeName: "Servidor de llama.cpp",
    ggufModelTitle: "Selecciona el modelo (.gguf)",
    ggufModelName: "Modelo GGUF",
    allFiles: "Todos los archivos",
    modelDirsTitle: "Selecciona carpetas donde buscar modelos (.basalt)",
  },
};
