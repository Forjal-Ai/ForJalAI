/**
 * Sistema (T6, fase 3): Ahora, Diagnóstico y Registros. Español: la fuente.
 * Sencillo sin jerga: ni «puerto», ni «VRAM», ni «supervisor» (lo comprueba
 * la auditoría de `system.test.tsx`).
 */
import type { DiagnosticCodeDto } from "../../lib/supervisor";

export const system = {
  description: "Qué está usando el equipo, si algo va mal y cómo pedir ayuda.",
  tabs: { now: "Ahora", diagnosis: "Diagnóstico", logs: "Registros" },

  /* Ahora */
  roomTitle: "Cuánto sitio queda",
  roomDescription: "Lo que hay libre para un modelo, y quién usa lo demás.",
  workTitle: "Qué está trabajando",
  workDescription: "Ahora y en el último minuto. Se lee cada 2 segundos mientras miras esta pestaña.",
  reading: "Leyendo…",
  gpu: "Tarjeta gráfica",
  gpuNumber: (number: number) => `Tarjeta gráfica ${number}`,
  percent: (value: string) => `${value} %`,
  temperature: "Temperatura",
  power: "Consumo",
  cpu: "Procesador",
  memory: "Memoria del equipo",
  disk: (mount: string) => `Disco ${mount}`,
  /** Cómo está el motor y si va a faltar sitio. */
  standing: "Cómo está",
  lowMemory: (free: string) =>
    `Quedan ${free} de memoria libres: el equipo puede ir a tirones. Cierra algún programa.`,
  lowDisk: (mount: string, free: string) =>
    `En ${mount} quedan ${free} libres: puede que no quepa otro modelo.`,
  /** Detrás de la cifra: «4,6 GiB libres de 15,8 GiB». */
  freeOfTotal: (total: string) => `libres de ${total}`,
  roomLabel: (what: string, parts: string, free: string, total: string) =>
    `${what}: ${parts === "" ? "" : `${parts}; `}${free} libres de ${total}`,
  inUse: "En uso",
  byEngine: "El motor",
  byOthers: "Otros programas",
  diskSpeed: (read: string, written: string) => `Lee ${read} · escribe ${written}`,
  perSecond: (megabytes: string) => `${megabytes} MB/s`,
  and: " y ",
  /** `uses`: «motores y modelos» (ya unidos; vacío = nada de ForJalAI). */
  diskUses: (uses: string) => (uses === "" ? "" : `Aquí están tus ${uses}`),
  diskUse: { engines: "motores", models: "modelos", conversations: "conversaciones" },
  engine: "Motor en marcha",
  engineGpuMemory: "Memoria de la tarjeta que usa",

  /* Hacer sitio (T12) */
  makeRoom: {
    title: "Hacer sitio",
    intro: "Los programas abiertos que más memoria ocupan. Lo que dejen libre lo puede usar un modelo.",
    missing: (amount: string) =>
      `Faltan ${amount} de memoria libre. Estos son los programas abiertos que más ocupan:`,
    fits: "Ya hay sitio: vuelve a intentarlo.",
    none: "No hay ningún programa abierto que ocupe mucho.",
    /** Debajo de su memoria: «2,3 GB», «y 0,3 GB de la tarjeta». */
    andCard: (card: string) => `y ${card} de la tarjeta`,
    enough: "Con este basta.",
    noWindow: "Ciérralo desde su icono, junto al reloj",
    close: "Cerrar",
    closeWindows: (windows: number) => `Cerrar sus ${windows} ventanas`,
    closeOne: (name: string) => `Cerrar ${name}`,
    closeHint: "Se lo pide al programa, como al pulsar su X. Si hay algo sin guardar, te preguntará.",
    closing: "Cerrando…",
    /** `free` = la memoria libre después; `null` = no se ha podido leer. */
    closed: (name: string, free: string | null) =>
      `«${name}» se ha cerrado.${free === null ? "" : ` Ahora quedan ${free} de memoria libres.`}`,
    asking: (name: string) => `«${name}» sigue abierto. Puede que te esté preguntando algo: míralo.`,
    background: (name: string) =>
      `«${name}» ha cerrado su ventana, pero sigue en marcha. Para cerrarlo del todo, usa su icono, junto al reloj.`,
    refused: (name: string) =>
      `Windows no deja pedírselo a «${name}», porque se abrió como administrador. Ciérralo tú.`,
    system: "Windows y lo que necesita",
    systemStays: "No se puede quitar",
    again: "Volver a mirar",
    looking: "Mirando…",
  },

  /* Diagnóstico */
  statusTitle: "Cómo está todo",
  statusDescription: "El motor, la tarjeta gráfica y la última vez que se usó, en pocas frases.",
  verdict: {
    ok: "No hemos visto nada que haya que arreglar.",
    warning: "Hay algo que conviene mirar.",
    error: "Algo ha fallado: aquí tienes qué.",
  },
  recheck: "Volver a comprobar",
  rechecking: "Comprobando…",
  tone: { ok: "Correcto", info: "Información", warning: "Aviso", error: "Error" },
  someEngine: "El motor",
  engineStopped: "No hay ningún motor en marcha.",
  speedTest: "Prueba de velocidad",
  speedTesting: "El motor está haciendo una prueba de velocidad y se parará al acabar.",
  engineStarting: (name: string) => `${name} está arrancando.`,
  engineChecking: (name: string) => `${name} está en marcha; comprobando que responde.`,
  engineReady: (name: string) => `${name} está listo.`,
  engineReadySince: (name: string, since: string) => `${name} está listo desde hace ${since}.`,
  engineStopping: (name: string) => `${name} se está deteniendo.`,
  engineFailed: "La última vez que se arrancó un motor terminó con un fallo.",
  engineFailedWith: (why: string) => `La última vez que se arrancó un motor terminó con un fallo: ${why}`,
  driverWorks: "El controlador de la tarjeta gráfica responde.",
  noCard: "No se ha encontrado una tarjeta gráfica con memoria propia en este equipo.",
  driverSilent:
    "No se pudo comprobar el controlador de la tarjeta gráfica: puede que no esté instalado o que no responda.",
  externalEngine:
    "Hay otro motor en marcha que no abrió ForJalAI. Si arrancas uno desde aquí, el equipo puede quedarse sin memoria.",
  externalEngineAt: (url: string) =>
    `Responde un motor externo en ${url} (el puerto configurado). Si además se arranca uno gestionado, el modelo puede cargarse dos veces.`,
  logsClean: "En lo que escribió el motor la última vez no hemos encontrado ningún problema conocido.",
  logsIncomplete: "Lo que escribió el motor la última vez no está completo: no se puede sacar ninguna conclusión.",
  /** Lo que encontró el diagnóstico, en llano (Sencillo); Avanzado da el detalle técnico. */
  logFinding: {
    PORT_IN_USE: "El motor no pudo arrancar: otro programa ya está usando su conexión.",
    OUT_OF_MEMORY: "El motor se quedó sin memoria. Prueba con un modelo más pequeño o cierra otros programas.",
    CUDA_INIT_FAILED: "El motor no consiguió usar la tarjeta gráfica. Puede que falte el controlador de NVIDIA o que esté anticuado.",
    NO_CUDA_DEVICE: "El motor no encontró una tarjeta gráfica que pueda usar; sin ella va mucho más lento.",
    CARD_NOT_RESPONDING: "La tarjeta gráfica no responde. Reinicia el equipo y vuelve a intentarlo.",
    MODEL_NOT_FOUND: "El motor no encontró el archivo del modelo. Comprueba que el disco donde está sigue conectado.",
    PERMISSION_DENIED: "Windows no dejó al motor abrir algo que necesitaba, como una carpeta o un archivo.",
    MODEL_FORMAT_INCOMPATIBLE: "El archivo del modelo no sirve para esta versión del motor, o la descarga quedó a medias.",
    UNRECOGNIZED_ARGUMENT: "La configuración del motor tiene una opción que esta versión no entiende.",
    MODEL_LOAD_FAILED: "El motor no pudo cargar el modelo.",
  } as Readonly<Record<DiagnosticCodeDto, string>>,
  logFindingHelp: "En Avanzado tienes el detalle y qué hacer. Si necesitas ayuda, copia el informe para soporte.",
  technical: "Detalles técnicos",
  technicalSummary: "Proceso, contadores, servicio verificado y modelos cargados.",

  report: {
    title: "Informe para soporte",
    description:
      "Versión de la app, datos del equipo, estado del motor y lo último que escribió. Nunca incluye tus conversaciones.",
    prepare: "Copiar informe para soporte…",
    prepareAgain: "Volver a prepararlo",
    preparing: "Preparando…",
    review:
      "Revísalo antes de enviarlo. El nombre de tu carpeta personal ya va oculto, pero si el motor escribió algo personal, aparecerá aquí.",
    preview: "Informe para soporte",
    copy: "Copiar el informe",
  },
};
