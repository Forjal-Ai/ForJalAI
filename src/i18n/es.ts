/**
 * Textos de la interfaz en español (T3b, fase 4a). Es la FUENTE: su forma
 * define `Messages`, y `en.ts` debe tener exactamente las mismas claves y
 * funciones con los mismos parámetros (si no, falla `tsc`).
 *
 * Cada zona es un objeto; los textos con datos son funciones tipadas.
 */

import { start } from "./zones/start.es";
import { coding } from "./zones/coding.es";
import { files } from "./zones/files.es";
import { skillTexts } from "./zones/skills.es";
import { appTexts } from "./zones/apps.es";
import { guided } from "./zones/guided.es";
import { engines } from "./zones/engines.es";
import { profiles } from "./zones/profiles.es";
import { tuning } from "./zones/tuning.es";
import { supervisor } from "./zones/supervisor.es";
import { installations } from "./zones/installations.es";
import { catalog } from "./zones/catalog.es";
import { backend } from "./zones/backend.es";
import { backendEngines } from "./zones/backendEngines.es";
import { backendModels } from "./zones/backendModels.es";
import { backendApps } from "./zones/backendApps.es";
import { models } from "./zones/models.es";
import { downloads } from "./zones/downloads.es";
import { system } from "./zones/system.es";
import { notices } from "./zones/notices.es";
import { performance } from "./zones/performance.es";

/* ─────────────── Comunes ─────────────── */
const common = {
  notAvailable: "no disponible",
  cancel: "Cancelar",
  save: "Guardar",
  no: "No",
  retry: "Reintentar",
  startAnyway: "Arrancarlo igual",
  close: "Cerrar",
};

/* ─────────────── Menú y armazón ─────────────── */
const nav = {
  start: "Empezar",
  "engine-studio": "Motores",
  system: "Sistema",
  performance: "Rendimiento",
  "model-studio": "Modelos",
  benchmark: "Pruebas de velocidad",
  playground: "Chat",
  coding: "Programar",
  skills: "Habilidades",
  settings: "Ajustes",
};

const shell = {
  sections: "Secciones principales",
  collapse: "Plegar",
  collapseMenu: "Plegar menú",
  expandMenu: "Expandir menú",
  userMode: "Modo de usuario",
  simple: "Sencillo",
  advanced: "Avanzado",
  theme: "Tema",
  themeOption: (name: string) => `Tema: ${name}`,
  themeSystem: "Sistema",
  themeDark: "Noche",
  themeLight: "Día",
  checkingMode: "Comprobando el modo de trabajo…",
  opening: "Abriendo…",
  bootError: "ForJalAI no ha podido saber en qué modo tiene que trabajar.",
  tabSections: "Secciones de la pestaña",
};

/* ─────────────── Ajustes ─────────────── */
const settings = {
  description: "Cómo se ve ForJalAI, dónde busca tus modelos y qué versión tienes.",
  appearance: "Apariencia",
  theme: "Tema",
  themeHint: "«Sistema» sigue el modo claro u oscuro de tu equipo.",
  language: "Idioma",
  languageHint: "«Sistema» usa el idioma de tu equipo (español si es español; si no, inglés).",
  languageSystem: "Sistema",
  languageEs: "Español",
  languageEn: "English",
  startMode: "Modo al abrir",
  startModeHint: "Con qué modo se abre ForJalAI. El selector de arriba solo lo cambia hasta que cierres la app.",
  motion: "Animaciones",
  motionHint: "«Sistema» hace lo que diga tu equipo. Son breves y gastan muy poco.",
  motionSystem: "Sistema",
  motionFull: "Activadas",
  motionReduced: "Reducidas",
  motionSystemReduced: "Tu equipo las tiene apagadas, así que ahora mismo no se ven.",
  motionOffer: "Tu equipo tiene las animaciones apagadas",
  motionOfferText: "¿Quieres verlas en ForJalAI? Son breves y gastan muy poco. Puedes cambiarlo en Ajustes.",
  motionOfferYes: "Verlas en ForJalAI",
  motionOfferNo: "Dejarlo así",
  startup: "Al abrir ForJalAI",
  autoStart: "Arrancar el motor al abrir",
  autoStartHint:
    "Con el último modelo que usaste, para que el chat esté listo antes. A cambio, el modelo ocupa la memoria desde que abres la app, lo uses o no.",
  diskMemory: {
    title: "Memoria en disco",
    on: "Recordar las conversaciones largas",
    hint: "Al volver a una, el modelo sigue donde estaba en vez de releerla entera, aunque hayas cerrado ForJalAI o cambiado de modelo. No sale de tu equipo. Al apagarlo se borra lo guardado, no tus conversaciones.",
    used: (size: string, max: string) => `Ocupa ${size} de ${max}`,
    count: (count: number, text: string) =>
      count === 1 ? "1 conversación" : `${text} conversaciones`,
    empty: "Todavía no hay nada guardado.",
    max: "Como mucho",
    clear: "Vaciar",
    clearHint: "Vaciar no borra tus conversaciones: solo lo que el modelo recordaba de ellas.",
    strata: (size: string) => `Strata guarda aparte las suyas: ${size}. «Vaciar» también las borra.`,
    enoughToday:
      "Hoy ya ha escrito mucho en el disco. Para cuidarlo, no guarda más hasta mañana.",
    diskIsFull: "Queda poco sitio en el disco: solo guarda si hay más de 20 GB libres.",
    otherEngine: "Con el modelo que tienes en marcha, ForJalAI no las guarda: va con otro motor.",
    unreadable: "No se ha podido ver lo que ocupa.",
    failed: "No se ha podido cambiar. Inténtalo otra vez.",
  },
  about: "Acerca de",
  tagline: "Forja tu IA en casa.",
  version: (version: string) => `Versión ${version}`,
  license: (license: string) => `Licencia: ${license}`,
  repository: "Código fuente",
  repositoryPending: "Todavía no hay un enlace público.",
  donate: "Apoya el proyecto",
  donateHint: "Si ForJalAI te resulta útil, puedes ayudar con una donación.",
  donateAction: "Donar",
  openPage: "Abrir",
  opensBrowser: "Se abre en tu navegador",
  copyAddress: "Copiar dirección",
  copyAddressOf: (name: string) => `Copiar la dirección: ${name}`,
  licenses: "Licencias de terceros",
  licensesHint: "El software de otros autores que ForJalAI lleva dentro.",
  licensesShow: "Ver licencias",
  licensesHide: "Ocultar licencias",
  licensesLoading: "Cargando las licencias…",
  licensesFailed: "No se pudieron cargar las licencias.",
  licensesSummary: (npm: number, cargo: number) =>
    `${npm + cargo} componentes en la versión para Windows: ${npm} de la interfaz (npm) y ${cargo} del núcleo (Rust). El instalador lleva además las bibliotecas de Visual C++ de Microsoft. Los motores y los modelos se descargan aparte y tienen sus propias licencias.`,
  licensesSearch: "Buscar por nombre o licencia",
  licensesNoMatch: "Ningún componente coincide.",
  licensesNoText: "El paquete publicado no incluye el texto de su licencia.",
  licensesAuthors: (authors: string) => `Autores: ${authors}`,
};

/* ─────────────── Estado del motor en el chat (Avanzado) ─────────────── */
const engineView = {
  checking: "Consultando el estado del motor…",
  desktopOnly: "Solo en la app de escritorio",
  desktopOnlyBlock:
    "El chat necesita el backend de escritorio: en el navegador de desarrollo no hay motor que consultar.",
  queryError: "Error al consultar el motor",
  queryErrorBlock: "No se pudo leer el estado real del motor: corrígelo en «Motores».",
  noReadingBlock: "Aún no hay una lectura terminada del supervisor.",
  error: "Error",
  errorBlock:
    "El supervisor terminó la última ejecución en error. Revisa el registro en «Motores» antes de chatear.",
  stopping: "Deteniendo…",
  stoppingBlock: "El motor gestionado se está deteniendo.",
  externalOnly: "Solo motor externo (accesible)",
  externalDetail: (url: string, time: string) => `Solo lectura · ${url} · comprobado a las ${time}`,
  externalBlock:
    "El motor externo es solo lectura: el chat usa únicamente el servicio gestionado por esta app. Lanza un perfil desde «Motores».",
  noEngine: "Sin motor",
  noEngineBlock:
    "No hay motor gestionado en ejecución. Arranca un perfil desde «Motores» para poder chatear.",
  speedTest: "Prueba de velocidad en marcha",
  speedTestBlock: "El motor está ocupado con una prueba de velocidad. Espera a que acabe o cancélala en «Pruebas de velocidad».",
  starting: "Arrancando…",
  startingBlock: "El motor gestionado está arrancando; podrás enviar en cuanto esté listo.",
  verifying: "Verificando el servicio…",
  verifyingBlock: "El servicio gestionado aún no ha sido verificado por el backend.",
  verifyingAliveBlock: "El servicio gestionado está vivo pero aún sin verificar.",
  unreachable: "Servicio no disponible",
  unreachableBlock: "El servicio del motor gestionado no respondió a la comprobación verificada del backend.",
  noChatModel: "Servicio disponible · sin modelo de chat",
  noChatModelBlock:
    "El servicio gestionado está verificado, pero ningún modelo de su lista está listo para chat de texto (descargado, dormido o incompatible). Carga un modelo en el perfil desde «Motores».",
  modelChoice: "Servicio disponible · elige el modelo",
  modelChoiceBlock: (count: number) =>
    `Hay ${count} modelos listos en el motor. Elige cuál usar antes de enviar: la aplicación no elige por ti.`,
  modelReady: "Modelo cargado",
  unlinkedBlock: "El servicio verificado no está vinculado a un perfil: no hay destino para el envío.",
  gateError: "Error al consultar la ruta protegida",
  gateErrorBlock: "No se pudo leer el estado declarado de la ruta protegida: corrígelo y pulsa «Actualizar».",
  gateChecking: "Consultando el estado de la ruta protegida…",
  gateCheckingBlock: "Aún no hay una lectura terminada del estado de la ruta protegida.",
  gateInvalidated: "Autoridad protegida invalidada",
  gateInvalidatedBlock:
    "La ventana de producción dejó de ser vigente o la adquisición falló: todas las operaciones se rechazan hasta reiniciar completamente la aplicación.",
  gateInactive: "Ruta protegida sin autoridad",
  gateInactiveBlock:
    "La autoridad de sesión no está activa: el chat permanece bloqueado hasta un estado seguro.",
  storageUnavailable: "Almacenamiento no disponible",
  storageUnavailableBlock:
    "La base SQLite de producción no está disponible: no se puede persistir ni recuperar conversaciones (no hay degradación silenciosa a un modo sin persistencia).",
  composer: {
    initError: "Error de inicialización",
    storageUnavailable: "Almacenamiento no disponible",
    cancellationRequested: "Cancelación solicitada",
    generationActive: "Generación activa…",
    conversationsRecovering: "Recuperación de conversaciones…",
    engineStarting: "Motor iniciándose…",
    modelLoading: "Modelo cargándose…",
    engineStopped: "Motor detenido",
    modelReady: "Modelo disponible",
    checking: "Comprobando el estado…",
  },
  composerInvalidated:
    "La autoridad de sesión fue invalidada: reinicia la aplicación de forma explícita para recuperarla.",
  composerStorage:
    "La base de la ruta no está accesible: no se puede persistir ni recuperar conversaciones.",
  composerCancelling:
    "La parada es local: el motor no confirma cancelaciones; el terminal llega al desmontarse el worker.",
  composerModelLoading: "La disponibilidad del chat se comprobará automáticamente.",
};

/* ─────────────── Textos llanos del chat (Sencillo) ─────────────── */
const plain = {
  turnTechnical: "Inferencia activa",
  turnSimple: "Respondiendo…",
  gateErrorLabel: "Chat no disponible",
  gateErrorText: "No se pudo preparar el chat. Pulsa «Actualizar» para intentarlo otra vez.",
  gatePreparingLabel: "Preparando el chat…",
  gatePreparingText: "El chat se habilitará solo en un momento.",
  gateRestartLabel: "Hay que reiniciar",
  gateRestartText: "El chat dejó de estar disponible en esta sesión: cierra y vuelve a abrir la aplicación.",
  gateStorageLabel: "Conversaciones no disponibles",
  gateStorageText:
    "No se puede acceder a las conversaciones guardadas, así que el chat queda en pausa para no perder nada.",
  // Al pasar la base al esquema nuevo (T8 · fase 1c)
  gateUpgradeNoSpace:
    "ForJalAI tiene que actualizar el archivo de tus conversaciones y antes guarda una copia, pero no queda sitio en el disco. No se ha cambiado nada: libera espacio y vuelve a abrir ForJalAI.",
  gateUpgradeFailed:
    "ForJalAI tiene que actualizar el archivo de tus conversaciones y no ha podido. No se ha cambiado nada: siguen como estaban. Cierra ForJalAI y vuelve a abrirlo.",
  blockChecking: "Comprobando el motor: podrás enviar en cuanto responda.",
  blockStarting: "El motor está arrancando: podrás enviar en cuanto esté listo.",
  blockStopping: "El motor se está deteniendo.",
  blockNoModel: "El motor está en marcha, pero sin un modelo para chatear. Cárgalo en «Tu motor».",
  blockModelChoice: "Hay varios modelos listos: elige uno junto al botón «Enviar».",
  blockNotReady: "El motor no está listo para el chat. Revísalo en «Tu motor».",
  composer: {
    initError: "No se pudo preparar el chat",
    storageUnavailable: "No se pueden guardar las conversaciones",
    cancellationRequested: "Deteniendo…",
    generationActive: "Escribiendo…",
    conversationsRecovering: "Cargando conversaciones…",
    engineStarting: "Motor iniciándose…",
    modelLoading: "Modelo cargándose…",
    engineStopped: "Motor detenido",
    modelReady: "Modelo disponible",
    checking: "Comprobando el estado…",
  },
  phase: {
    submitting: "Enviando…",
    streaming: "Generando…",
    cancelling: "Deteniendo…",
    completed: "Completada",
    cancelled: "Detenida",
    failed: "No se completó",
    disconnected: "Se cortó",
  },
  errors: {
    engineStopped: "El motor se detuvo mientras respondía.",
    generationChanged: "El motor se reinició mientras respondía.",
    engineDisconnected: "Se perdió la conexión con el motor mientras respondía.",
    ipcRejected: "No se pudo enviar el mensaje al motor.",
    conversationNotFound: "La conversación ya no existe.",
    contextFull:
      "La conversación ya no cabe en lo que este modelo puede recordar a la vez. Reinténtalo, y la resumirá para hacer sitio. Si vuelve a pasar, empieza una nueva o dale más contexto al modelo en «Motores».",
    questionTooLong:
      "Esta pregunta no cabe en lo que este modelo puede leer a la vez. Quita el archivo adjunto, pártela en trozos o dale más contexto al modelo en «Motores».",
    compactFailed: "el modelo no ha escrito ningún resumen. Prueba otra vez.",
    nothingToCompact: "ya está todo resumido.",
    compactUnknown: "este motor no dice cuánto le cabe al modelo.",
    skillChanged:
      "Una habilidad encendida ha cambiado desde que la viste. Mírala en «Habilidades» y vuelve a encenderla.",
    skillOff:
      "La habilidad que pides está apagada o ha cambiado. Mírala en «Habilidades» y vuelve a encenderla.",
    skillTooLong:
      "La habilidad que pides no le cabe a este modelo junto con lo demás. Quítala de esta pregunta, o elige un modelo con más sitio.",
    appNotReady:
      "Esa aplicación no está lista para usarse. Mírala en «Habilidades», en la pestaña «Aplicaciones».",
    appsOff:
      "Las aplicaciones están apagadas. Enciéndelas en «Habilidades», en la pestaña «Aplicaciones».",
    appNoTools:
      "Este modelo no sabe usar aplicaciones. Quítala de la pregunta, o elige otro modelo.",
    attachmentGone: "Uno de los archivos adjuntos ya no está. Quítalo y vuelve a adjuntarlo.",
    tooManyAttachments: "Son demasiados archivos para una pregunta: caben 20. Quita alguno.",
    engineRejected: "El motor ha rechazado el mensaje.",
    httpStatus: "El motor ha respondido con un error y no ha dicho por qué.",
    noManagedService: "El motor se había parado y el mensaje no le ha llegado.",
    protectedTurnRecoveredRestart:
      "ForJalAI se cerró antes de que terminara esta respuesta. Lo que había llegado sigue aquí.",
    unreachable: "El motor no contesta. Puede que se haya parado: míralo en «Motores».",
    timeout:
      "El motor ha tardado demasiado en contestar. Puede estar arrancando o muy ocupado: vuelve a intentarlo.",
    disconnected: "Se perdió la conexión con el motor.",
    cancelled: "La respuesta se ha parado.",
    streamIncomplete:
      "El motor cortó la respuesta sin decir que había terminado. Puede que falte el final.",
    streamAborted: "El motor tuvo un problema mientras respondía.",
    // También lo da la base de conversaciones: vale para los dos.
    tooLarge: "Es más de lo que ForJalAI puede manejar de una vez.",
    invalidJson: "El motor ha contestado algo que ForJalAI no entiende.",
    badStructure: "El motor ha contestado algo que ForJalAI no entiende.",
    redirect: "El motor ha contestado algo que ForJalAI no entiende.",
    invalidRequest: "ForJalAI no ha podido preparar el mensaje para el motor.",
    invalidPort: "La configuración con la que arrancó el motor no vale.",
    invalidProfile: "La configuración con la que arrancó el motor ya no existe o no se puede leer.",
    profileNotRunning: "El motor en marcha ya no es el que iba a responder. Vuelve a intentarlo.",
    inferenceActive: "El motor todavía está respondiendo. Espera a que termine.",
    noModelAvailable: "El motor está en marcha, pero no tiene ningún modelo listo para conversar.",
    modelSelectionRequired: "El motor tiene varios modelos y no se sabe con cuál responder. Elige uno.",
    modelNotAvailable: "Ese modelo no está en el motor en marcha.",
    modelUnavailable: "El modelo no está listo todavía. Espera un momento y vuelve a intentarlo.",
    modelIncompatible: "Este modelo no sirve para conversar.",
    reconciliationActive:
      "ForJalAI está terminando de guardar la respuesta anterior. Espera un momento.",
    other: "No se ha podido hablar con el motor. Vuelve a intentarlo.",
  } as Readonly<Record<string, string>>,
  /** Un fallo sin frase propia. */
  unknownError: (code: string) => `Algo ha fallado (${code}).`,
};

/* ─────────────── Chat ─────────────── */
const chat = {
  // Bienvenida (T3b · fase 3)
  welcomeTitle: "¿En qué te ayudo hoy?",
  privacyLine: "Tus conversaciones se quedan en tu equipo",
  answeredBy: "Responde",
  suggestionsLabel: "Sugerencias",
  suggestions: [
    { label: "Explícame algo con sencillez", text: "Explícame con palabras sencillas qué es " },
    { label: "Resume un texto", text: "Resume este texto en cinco puntos:\n\n" },
    { label: "Ayúdame a escribir un correo", text: "Ayúdame a escribir un correo para " },
    { label: "Revisa un trozo de código", text: "Revisa este código y dime qué mejorarías:\n\n" },
  ] as readonly { label: string; text: string }[],
  // Copiar
  copy: "Copiar",
  copied: "Copiado",
  copyFailed: "No se pudo copiar",
  copyMessage: "Copiar mensaje",
  copyCode: "Copiar código",
  copyLink: (url: string) => `Copiar enlace ${url}`,
  copyImageLink: (url: string) => `Copiar enlace de la imagen ${url}`,
  imageWord: "imagen",
  plainTextLanguage: "texto",
  // Barra de conversaciones
  conversations: "Conversaciones",
  hideConversations: "Ocultar conversaciones",
  showConversations: "Mostrar conversaciones",
  newConversation: "Nueva conversación",
  newConversationShortcut: "Nueva conversación (Ctrl+N)",
  searchConversations: "Buscar conversaciones",
  searchPlaceholder: "Buscar",
  loadingConversations: "Cargando conversaciones…",
  noConversations: "Aún no hay conversaciones.",
  noMatch: "Ninguna conversación se llama así.",
  conversationList: "Lista de conversaciones",
  moreActions: "Más acciones",
  moreActionsFor: (title: string) => `Más acciones para ${title}`,
  actionsOf: (title: string) => `Acciones de ${title}`,
  rename: "Renombrar",
  renameOf: (title: string) => `Renombrar ${title}`,
  remove: "Eliminar",
  removeOf: (title: string) => `Eliminar ${title}`,
  // Guardar en un archivo (T8 · fase 1b)
  saveConversation: "Guardar conversación…",
  saveConversationOf: (title: string) => `Guardar la conversación ${title}`,
  savedAs: (path: string) => `Conversación guardada en ${path}`,
  /** Lo que se le pasa a Rust para el diálogo y el archivo. */
  file: {
    dialogTitle: "Guardar conversación",
    fileType: "Texto en Markdown",
    untitled: "Conversación",
    texts: {
      started: "Empezada el",
      saved: "Guardada desde ForJalAI el",
      instructions: "Instrucciones",
      you: "Tú",
      answer: "Respuesta",
      answerFrom: "Respuesta de",
      stopped: "Respuesta a medias: se detuvo antes de terminar.",
      failed: "Respuesta a medias: algo falló antes de terminar.",
      writing: "Respuesta a medias: aún se estaba escribiendo.",
      cut: "Respuesta cortada: al modelo no le quedaba sitio para seguir.",
      cutLong: "Respuesta cortada: es lo más largo que ForJalAI puede guardar.",
      changeIn: "Cambio en",
      changeProposed: "sin decidir",
      changeApplied: "aplicado",
      changeRejected: "no aplicado",
      changeUndone: "deshecho",
      skills: "Habilidades cargadas:",
      apps: "Aplicaciones usadas:",
      files: "Archivos adjuntos:",
      pictures: "imágenes",
    },
  },
  // Instrucciones de la conversación (T8 · fase 1b)
  instructions: {
    none: "Instrucciones",
    some: "Con instrucciones",
    title: "Instrucciones de esta conversación",
    hint: "El modelo las sigue en todas sus respuestas, desde tu próxima pregunta.",
    placeholder: "Por ejemplo: contesta en dos frases y sin palabras técnicas.",
    used: (used: string, max: string) => `${used} de ${max} caracteres`,
    rereads:
      "Al cambiarlas, el modelo vuelve a leer la conversación: la próxima respuesta tardará más en empezar.",
    remove: "Quitar",
    failed: (reason: string) => `No se han podido guardar las instrucciones: ${reason}`,
  },
  newTitleOf: (title: string) => `Nuevo título de ${title}`,
  openConversation: (title: string) => `Abrir ${title}`,
  confirmDelete: (title: string) => `¿Eliminar «${title}» y sus mensajes de forma permanente?`,
  yesDelete: "Sí, eliminar",
  loadErrorTechnical: (code: string, message: string) =>
    `No se pudo cargar el listado de conversaciones almacenadas (${code}): ${message}`,
  loadError: (message: string) => `No se pudo cargar la lista de conversaciones guardadas: ${message}`,
  groups: { today: "Hoy", yesterday: "Ayer", week: "Últimos 7 días", older: "Anteriores" },
  yesterdayShort: "ayer",
  // Cabecera y menú del chip
  untitled: "Chat",
  headerLabel: "Estado del motor",
  details: "Detalles",
  cancelUncertain: "Cancelación incierta",
  engineAndModel: "Motor y modelo",
  refresh: "Actualizar",
  // Cambiar de modelo (T6 · fase 5d)
  models: {
    change: "Cambiar de modelo",
    title: "Tus modelos",
    current: "En uso",
    loading: "Buscando tus modelos…",
    none: "Todavía no tienes ningún modelo preparado.",
    add: "Añadir otro modelo",
    unmeasured: "sin medir",
    speed: {
      veryFast: "muy rápido",
      quick: "rápido",
      reading: "a tu ritmo de lectura",
      behind: "lento",
    },
    waitTurn: "Para cambiar de modelo, espera a que termine la respuesta o detenla.",
    waitTest: "Hay una prueba de velocidad en marcha. Al acabar podrás cambiar de modelo.",
    unloaded: "No hay ningún modelo cargado.",
    idle: "parado",
    start: "Arrancar",
    stop: "Parar el motor",
    stopHint: "Libera la memoria que ocupa el modelo",
    load: (model: string) => `Cargar ${model}`,
    choose: "Elegir un modelo",
    chooseOther: "Elegir otro",
    changing: "Cambiando de modelo…",
    usually: (time: string) => `suele tardar ${time}`,
    failed: (model: string, reason: string) => `No se ha podido cargar ${model}. ${reason}`,
    notYet: (model: string, reason: string) => `${model} todavía no se ha cargado. ${reason}`,
    died: (model: string, reason: string | null) =>
      `${model} se ha parado solo.${reason === null ? "" : ` ${reason}`}`,
    backTo: (model: string) => `Volver a ${model}`,
    stayed: (model: string, newest: string, own: string) =>
      `${model} no arranca con llama.cpp ${newest}, así que sigue con la ${own}. No tienes que hacer nada.`,
    sendWhenReady: "Puedes enviar ya: el mensaje saldrá en cuanto el modelo esté listo.",
    loadAndSend: (model: string) => `Al enviar se cargará ${model}.`,
    loadAndSendLabel: (model: string) => `Cargar ${model} y enviar`,
    queued: "El mensaje saldrá en cuanto el modelo esté listo.",
    cancelQueued: "No enviarlo todavía",
  },
  // Cuánto piensa (T8 · fase 1a)
  effort: {
    title: "Cuánto piensa antes de contestar",
    label: (level: string) => `Piensa: ${level}`,
    levels: {
      off: {
        name: "nada",
        hint: "Contesta enseguida. Puede fallar en lo que hay que razonar.",
      },
      normal: { name: "normal", hint: "Lo que el modelo hace por su cuenta." },
      deep: { name: "a fondo", hint: "Le da más vueltas y tarda más." },
    },
    /** Bajo una respuesta que no se pensó como siempre. */
    wrote: { off: "sin pensar", deep: "pensada a fondo" },
    rereads:
      "Al cambiarlo, el modelo vuelve a leer la conversación: la próxima respuesta tardará más en empezar.",
    ignored:
      "Este modelo ha pensado aunque se le pidió que no, así que la opción «nada» deja de salir con él.",
  },
  // Versiones de una pregunta (T8 · fase 1c)
  versions: {
    edit: "Editar y reenviar",
    editTitle: "Cambiar esta pregunta y enviarla otra vez. La de ahora se guarda.",
    again: "Contestar otra vez",
    againTitle: "Pedir otra respuesta a esta pregunta. La de ahora se guarda.",
    with: "Contestar con…",
    withTitle: "Cargar otro modelo para que conteste él. Esta respuesta se guarda.",
    label: "Versiones",
    previous: "Versión anterior",
    next: "Versión siguiente",
    position: (at: string, total: string) => `${at} de ${total}`,
    editing:
      "Estás cambiando una pregunta. Lo que hay ahora desde ella se guarda en otra versión.",
    waiting: (model: string) => `${model} contestará a esa pregunta cuando esté listo.`,
    showFailed: (reason: string) => `No se ha podido enseñar esa versión: ${reason}`,
  },
  // Mensajes
  messagesLabel: "Mensajes",
  you: "Tú",
  assistant: "Asistente",
  assistantWithModel: (model: string) => `Asistente · ${model}`,
  modelNotReported: "modelo no informado",
  attachmentsSent: "Archivos adjuntos",
  phaseTechnical: {
    submitting: "Enviando…",
    streaming: "Generando…",
    cancelling: "Cancelando (local)…",
    completed: "Completada",
    cancelled: "Cancelada (cierre local)",
    failed: "Fallida",
    disconnected: "Desconectada",
  },
  thinking: "Pensando…",
  showReasoning: "Ver razonamiento",
  waitingText: "El motor aún no ha enviado texto…",
  droppedTechnical:
    "Se descartaron eventos del flujo (memoria acotada o índices fuera de orden): el texto mostrado puede estar incompleto.",
  cutShort: "La respuesta se corta aquí: al modelo no le quedaba sitio para seguir.",
  cutLong:
    "La respuesta se corta aquí: es lo más largo que ForJalAI puede guardar. Si falta algo, pídele que siga.",
  droppedSimple: "Puede faltar parte del texto de esta respuesta.",
  retryTitle: "Vuelve a enviar la misma pregunta",
  noEngineFigures: "Sin cifras del motor",
  figuresAtEnd: "Cifras al terminar",
  more: "Más",
  speedLabel: "Velocidad",
  outputTokensLabel: "Tokens de salida",
  durationLabel: "Duración",
  writingLabel: "Escritura",
  noMetrics: "El motor no envió métricas para este turno.",
  techRequest: (id: string) => `petición ${id} · `,
  techLine: (profile: string, finish: string, deltas: string) =>
    `perfil ${profile} · motivo de cierre: ${finish} · fragmentos: ${deltas}`,
  notReported: "no informado",
  notObserved: "no observados",
  // Panel «Detalles»
  detailsRegion: "Detalles técnicos",
  engine: "Motor",
  contextMax: "Contexto máximo",
  restart: "Reiniciar",
  restarting: "Reiniciando…",
  restartConfirm: "¿Reiniciar el motor? El chat no responderá hasta que vuelva a estar listo.",
  yesRestart: "Sí, reiniciar",
  restartFailed: (message: string) => `No se pudo reiniciar: ${message}`,
  restartWaitTurn: "Espera a que termine la respuesta.",
  restartFromStudio: "Este motor se reinicia desde «Motores».",
  restartNothing: "No hay un motor en marcha que reiniciar.",
  lastResponse: "Última respuesta",
  pastResponses: "Respuestas anteriores",
  requestLabel: "Petición",
  finishLabel: "Motivo de cierre",
  deltasLabel: "Fragmentos",
  noResponsesYet:
    "Aún no hay respuestas en esta conversación. Solo se muestran cifras que informa el motor.",
  tokensLabel: "Tokens",
  conversation: "Conversación",
  contextUsed: "Contexto usado",
  contextValueText: (percent: string) => `${percent} del contexto`,
  contextUsedText: (used: string, max: string, percent: string) => `${used} de ${max} (${percent})`,
  recalling: "Recordando esta conversación…",
  onDisk: "En disco",
  notOnDisk: "Sin guardar",
  onReturn: "Al volver",
  recovered: (took: string, reread: string) => `Recuperada en ${took} (releerla, unos ${reread})`,
  technical: "Técnico",
  profileLaunched: "Perfil lanzado",
  profileTest: "Perfil de prueba",
  // «Técnico» (T10 · fase 2)
  tech: {
    answer: "La última respuesta",
    finish: "Cómo acabó",
    ends: {
      stop: "terminó",
      length: "sin sitio",
      toolLimit: "llegó al máximo de pasos",
      toolRepeat: "repetía lo mismo",
      toolErrors: "falló varias veces",
      toolRoom: "no le cabía lo que escribía",
      toolDenied: "le dijiste que no",
    },
    otherEnd: "otro motivo",
    reading: "Leyendo la pregunta",
    writing: "Escribiendo",
    pieces: "Trozos recibidos",
    request: "Petición",
    engine: "El motor",
    profile: "Perfil",
    starts: "Arranques desde que abriste",
    dropped: "Avisos descartados",
    saving: "Lo guardado",
    lastTurn: "Último turno",
    saves: { pending: "Guardando…", confirmed: "Guardado", failed: "Sin confirmar" },
    recovered: "A medias la última vez",
    copy: (what: string) => `Copiar: ${what.toLowerCase()}`,
  },
  baseGeneric: "la base",
  baseTemporary: "la base temporal",
  baseProduction: "la base de producción",
  // Avisos
  modelWatch: "Cargando modelo… La disponibilidad del chat se comprobará automáticamente.",
  modelWatchExhausted:
    "Se ha agotado el tiempo de comprobación automática. El modelo puede seguir cargándose. Pulsa «Actualizar» para comprobarlo de nuevo.",
  confirmFailedSimple:
    "No se pudo guardar el final de la última respuesta. Si quedó a medias, aparecerá en la conversación para recuperarla.",
  confirmFailedTechnical: (code: string, message: string) =>
    `La confirmación terminal falló (${code}): ${message}. El mensaje puede quedar no terminal en la base: recupéralo desde «Turnos interrumpidos».`,
  noCode: "sin código",
  noMessage: "sin mensaje declarado",
  recoveringTechnical: "Recuperando turnos interrumpidos de ejecuciones anteriores…",
  recoveringSimple: "Recuperando respuestas que quedaron a medias la última vez…",
  recoveryFailedSimple: "No se pudieron recuperar algunas respuestas que quedaron a medias la última vez.",
  recoveryFailedTechnical: (code: string, message: string) =>
    `La recuperación automática de turnos interrumpidos falló (${code}): ${message}. Los turnos no recuperados quedan declarados por la lectura de su historial.`,
  createFailed: (reason: string) => `No se pudo crear la conversación: ${reason}`,
  busyInCoding: "El modelo está contestando en Programar. Cuando acabe podrás preguntar aquí.",
  busyInChat: "El modelo está contestando en el Chat. Cuando acabe podrás preguntar aquí.",
  createBusy: "la app está terminando otra operación. Vuelve a intentarlo.",
  creating: "Creando la conversación…",
  recoverFailed: (reason: string) => `No se pudo recuperar el turno interrumpido: ${reason}`,
  deleteFailed: (title: string, reason: string) => `No se pudo eliminar «${title}»: ${reason}`,
  renameEmpty: "El nuevo título no puede estar vacío.",
  renameFailed: (reason: string) => `No se pudo renombrar la conversación: ${reason}`,
  // Sin conversación y recuperación
  noActive: "Sin conversación activa",
  noActiveExperimental:
    "Crea una conversación para enviar el primer mensaje al motor de pruebas local.",
  recoveryTechnical: (base: string) =>
    `Turnos interrumpidos detectados en ${base} (recuperación pendiente): nuevos turnos bloqueados hasta resolverlos.`,
  recoverySimple:
    "Hay respuestas que quedaron a medias. Recupéralas para seguir escribiendo en esta conversación.",
  noStatus: "sin estado",
  noPersistedContent: "(sin contenido persistido)",
  noSavedText: "(sin texto guardado)",
  recover: "Recuperar",
  // Cuadro de escritura
  dropHint: "Suelta aquí para adjuntar textos y código",
  goToEnd: "Ir al final",
  composerLabel: "Composer",
  start: "Empezar",
  yourEngine: "Tu motor",
  contextCut: (count: string, exact: boolean) =>
    `El modelo ya no lee los ${count} mensajes de arriba. Siguen guardados.${
      exact ? "" : " El corte es aproximado: este motor no dice cuánto ocupan."
    }`,
  // Resumir lo que ya no cabe (T10, fase 2)
  compact: {
    run: "Compactar",
    running: "Compactando…",
    hint: "El modelo resume lo anterior y lo lee así: hace sitio para seguir. Tus mensajes se quedan como están. Si se llena, lo hace solo.",
    reading: (percent: number) => `Releyendo la conversación para resumirla… ${percent} %`,
    writing: "Resumiendo lo anterior para hacer sitio…",
    note: (count: string) =>
      `Los ${count} mensajes de arriba están resumidos: es lo que lee el modelo. Ver el resumen`,
    explain: "Lo ha escrito el modelo. Los mensajes siguen guardados.",
    remove: "Que los vuelva a leer enteros",
    failed: (reason: string) => `No se ha podido compactar: ${reason}`,
  },
  conversationFull: (max: string) =>
    `Esta conversación ha llegado a su máximo: ${max} mensajes. Sigue en una nueva; esta se queda guardada.`,
  contextFullNotice: "Esta conversación está llena: el modelo no puede leerla entera.",
  readyNoConversation: "El motor está listo: crea o selecciona una conversación para enviar.",
  sendFailed: (reason: string) => `No se pudo enviar: ${reason}`,
  attachmentsLabel: "Adjuntos",
  removeAttachment: (name: string) => `Quitar ${name}`,
  removeTitle: "Quitar",
  attachmentsBudget: (used: string, max: string) => `Adjuntos: ${used} de ${max}`,
  tooLong: (max: string) =>
    `El mensaje es demasiado largo (${max} caracteres como máximo): acórtalo o quita algún adjunto.`,
  messageLabel: "Mensaje",
  placeholderNoConversation: "Crea una conversación para poder escribir…",
  placeholderReady: "Escribe un mensaje…",
  placeholderWaiting: "Escribe ya; podrás enviarlo cuando el motor esté listo.",
  placeholderBlocked: "El chat está bloqueado hasta que el motor esté listo.",
  attachLabel: "Adjuntar archivos de texto o código",
  attachTitle: (max: string) =>
    `Adjuntar textos y código (hasta ${max} por mensaje con este modelo)`,
  attachNoConversation: "Crea o abre una conversación para adjuntar archivos.",
  chatStatus: "Estado del chat",
  model: "Modelo",
  chooseModel: "Elegir modelo…",
  stopTechnical: "Detener (local)",
  stop: "Detener",
  send: "Enviar",
  hintExperimental:
    "Enter envía · Shift+Enter salto de línea · la parada es local y la finalización efectiva llega con el terminal del worker.",
  hintTechnical:
    "Enter envía · Shift+Enter salto de línea · la parada es local: el motor no confirma cancelaciones.",
  hintSimple: "Enter envía · Shift+Enter salto de línea",
  // Aviso sin motor y chip
  testEngine: "Motor de pruebas",
  noticeNoEngine: "No hay ningún motor en marcha. Para chatear, arranca uno.",
  noticeUnreachable: "El motor no responde ahora mismo. Revísalo en «Tu motor».",
  noticeDesktopOnly: "El chat solo funciona en la aplicación de escritorio.",
  // Adjuntos rechazados
  rejected: {
    unsupportedKind: (name: string) =>
      `«${name}» no se puede adjuntar aquí: solo textos y código.`,
    binary: (name: string) =>
      `«${name}» no es un archivo de texto: solo se pueden adjuntar textos y código.`,
    empty: (name: string) => `«${name}» está vacío.`,
    tooLargeFile: (name: string, max: string) =>
      `«${name}» es demasiado grande para adjuntarlo (máximo ${max} por archivo).`,
    overBudget: (name: string, max: string) =>
      `«${name}» no cabe: los adjuntos de un mensaje pueden ocupar hasta ${max} de texto con este modelo.`,
    unreadable: (name: string) => `No se pudo leer «${name}».`,
  },
};

/* ─────────────── Respuestas de Rust con forma inesperada ─────────────── */
/** Alertas de las llamadas a Rust cuya respuesta no pasa la guarda del
 *  contrato (`src/lib/contractError.ts`). */
const contract = {
  shape: {
    basaltDownload: "El backend devolvió una descarga con forma inesperada.",
    downloadStatus: "El backend devolvió un estado de descarga con forma inesperada.",
    engineCatalog: "El backend devolvió un catálogo con forma inesperada.",
    compatibility: "El backend devolvió una compatibilidad con forma inesperada.",
    dependencies: "El backend devolvió un informe de dependencias con forma inesperada.",
    discovery: "El backend devolvió un informe de descubrimiento con forma inesperada.",
    installReport: "El backend devolvió un informe de instalación con forma inesperada.",
    cardFit: "El backend devolvió con forma inesperada qué motores usan la tarjeta.",
    llamaVersions: "El backend devolvió con forma inesperada qué versión usa cada modelo.",
    installStatus: "El backend devolvió un estado de instalación con forma inesperada.",
    uninstallReport: "El backend devolvió un informe de desinstalación con forma inesperada.",
    prepareReport: "El backend devolvió un informe de preparación con forma inesperada.",
    prepareStatus: "El backend devolvió un estado de preparación con forma inesperada.",
    guidedModels: "El backend devolvió un informe de modelos con forma inesperada.",
    guidedSuggestion: "El backend devolvió una sugerencia con forma inesperada.",
    recommendation: "El backend devolvió una recomendación con forma inesperada.",
    modelInventory: "El backend devolvió un inventario de modelos con forma inesperada.",
    modelFolders: "El backend devolvió una lista de carpetas de modelos con forma inesperada.",
    modelDelete: "El backend devolvió un informe de borrado con forma inesperada.",
    modelCatalog: "El backend devolvió un catálogo de modelos con forma inesperada.",
    modelDownloads: "El backend devolvió unas descargas con forma inesperada.",
    strataScan: "El backend devolvió un escaneo de Strata con forma inesperada.",
    strataCatalog: "El backend devolvió un catálogo de Strata con forma inesperada.",
    strataDownload: "El backend devolvió una descarga de Strata con forma inesperada.",
    strataRewrite: "El backend devolvió una reescritura de tarjetas de Strata con forma inesperada.",
    supervisorStatus: "El backend devolvió un estado del supervisor con forma inesperada.",
    strataService: "El backend devolvió un estado del servicio de Strata con forma inesperada.",
    llamaProfile: "El backend devolvió un perfil de llama.cpp con forma inesperada.",
    strataProfile: "El backend devolvió un perfil de Strata con forma inesperada.",
    strataProfiles: "El backend devolvió una lista de perfiles de Strata con forma inesperada.",
    strataProfileDeleted: "El backend devolvió un perfil de Strata borrado con forma inesperada.",
    diagnostics: "El backend devolvió un informe de diagnóstico con forma inesperada.",
    runLogs: "El backend devolvió un registro de ejecución con forma inesperada.",
    systemFacts: "El backend devolvió unos hechos del sistema con forma inesperada.",
    systemLive: "El backend devolvió unos datos en vivo del equipo con forma inesperada.",
    supportReport: "El backend devolvió un informe para soporte con forma inesperada.",
    appUpdate: "El backend devolvió lo de las versiones nuevas con forma inesperada.",
    performanceReport: "El backend devolvió un informe de rendimiento con forma inesperada.",
    speedTest: "El backend devolvió una prueba de velocidad con forma inesperada.",
    room: "El backend devolvió una lista de programas con forma inesperada.",
    diskMemory: "El backend devolvió la memoria en disco con forma inesperada.",
    performanceCsv: "El backend devolvió el resultado de guardar el CSV con forma inesperada.",
    project: "El backend devolvió un proyecto con forma inesperada.",
    change: "El backend devolvió un cambio con forma inesperada.",
    summary: "El backend devolvió un resumen con forma inesperada.",
    skill: "El backend devolvió una habilidad con forma inesperada.",
    app: "El backend devolvió una aplicación con forma inesperada.",
    conversationFile:
      "El backend devolvió el resultado de guardar la conversación con forma inesperada.",
    managedStatus: "El backend devolvió un estado gestionado inválido.",
    supervisorReply: "El backend devolvió una respuesta de supervisor inesperada.",
    attachment: "El backend devolvió lo leído de un archivo con forma inesperada.",
    vision: "El backend devolvió con forma inesperada qué modelos ven imágenes.",
  },
  noResponse: "El backend no respondió correctamente.",
  rejected: "El backend rechazó la operación con una forma no reconocida.",
  rejectedStrata: "El backend rechazó la operación de Strata con una forma no reconocida.",
};

/** Textos de Rust (4b-1 y 4b-2: recomendador y asistentes; 4b-3 y 4b-4: el
 *  resto de la app), en una sola zona. */
const backendAll = { ...backend, ...backendEngines, ...backendModels, ...backendApps };

export const es = { common, nav, shell, settings, engineView, plain, chat, start, guided, engines, notices, profiles, tuning, supervisor, installations, catalog, models, downloads, system, performance, coding, files, skills: skillTexts, apps: appTexts, backend: backendAll, contract };

export type Messages = typeof es;
