/**
 * Motores · cabecera, «Tu motor», el panel del motor elegido y tarjetas comunes (equipo, servicio gestionado, modelos
 * cargados, registros), con las frases de `lib/` que pintan (T3b, fase 4a-2).
 * Español: la fuente.
 *
 * Lo que compone Rust (títulos y recomendaciones de los hallazgos del
 * diagnóstico, notas del sondeo del equipo, errores del backend) llega ya
 * escrito y se traduce en la fase 4b.
 */
export const engines = {
  descriptionSimple: "Instala un motor, ponlo al día y arráncalo con un modelo.",
  descriptionAdvanced:
    "Basalt, Strata y llama.cpp: instalación, versiones, configuración guiada y perfiles de arranque.",
  pickByUse: "Elegir modelo según lo que vas a hacer",

  /* El motor instalado no es para la tarjeta de este equipo (T11) */
  cardFit: {
    badge: { unused: "No usa tu tarjeta", missing: "Falta el de tu tarjeta" },
    unusedTitle: "Tu motor no usa la tarjeta gráfica",
    slowerTitle: "Hay un motor mejor para tu tarjeta",
    someCard: "tarjeta de otro fabricante",
    madeForOther: (maker: string, card: string) =>
      `Es para tarjetas ${maker}, y la de este equipo es una ${card}. Los modelos van solo con el procesador, mucho más despacio.`,
    madeForNone: (card: string) =>
      `Es para equipos sin tarjeta, y este tiene una ${card}. Los modelos van solo con el procesador, mucho más despacio.`,
    missingTitle: "A Strata le falta el motor de tu tarjeta",
    missing: (card: string) =>
      `El que hay es para otra tarjeta, y la de este equipo es una ${card}. Sin el suyo no arranca.`,
    get: "Descargar el de tu tarjeta",
    stopAndGet: "Parar el motor y descargarlo",
    fromStrata: "Lo descarga Strata de su sitio oficial.",
    unsolved: "Strata ha terminado, pero sigue sin motor para esta tarjeta. Puede que aún no lo publique.",
    slower: (card: string) => `Hay una versión hecha para tu ${card}, más rápida que la que tienes.`,
    swap: "Cambiar al de tu tarjeta",
    stopAndSwap: "Parar el motor y cambiarlo",
    asking: "Buscando el de tu tarjeta…",
    startAnyway: "Arrancar así",
    size: (size: string) => `Se descargan ${size}.`,
    keeps: "Tus modelos y perfiles se quedan como están.",
  },

  /* Panel del motor elegido */
  tabs: { overview: "Resumen", versions: "Versiones", profiles: "Perfiles" },
  upToDate: "No hay una versión más nueva para tu equipo.",
  updateUnknown: "No se pudo consultar si hay una versión más nueva.",
  configureWith: (name: string) => `Configurar un modelo con ${name}`,
  othersLabel: "Pendiente en otros motores",
  installingNow: "se está instalando",
  preparingNow: "se está preparando",
  goTo: (name: string) => `Ver ${name}`,
  cardsLabel: "Motor elegido",
  updateTo: (version: string) => `Actualizar a ${version}`,
  notCompatible: "No compatible",
  anyway: {
    open: "Instalar de todos modos…",
    label: (name: string) => `Confirmar la instalación de ${name}`,
    title: (name: string, version: string) => `¿Instalar ${name} ${version} aunque tu equipo no sea compatible?`,
    why: (name: string, reason: string) => `${name} no es compatible con tu equipo: ${reason}.`,
    risk: "Lo más probable es que se instale, pero no arranque.",
    size: (size: string) => `La descarga ocupa ${size}, más lo que necesite para prepararse.`,
    sizeUnknown: "No sabemos cuánto ocupa la descarga.",
    undo: "ForJalAI seguirá sin recomendarlo. Puedes desinstalarlo cuando quieras desde la pestaña «Versiones».",
    confirm: "Instalar de todos modos",
  },
  version: (version: string) => `versión ${version}`,
  rowState: {
    ready: "Listo",
    needsPrepare: "Falta preparar",
    notInstalled: "No instalado",
    updateAvailable: "Hay una versión nueva",
  },
  install: (name: string, version: string) => `Instalar ${name} ${version}`,
  prepare: "Preparar",
  updateNote: (name: string, version: string) =>
    `Si instalas la nueva, tus perfiles seguirán usando ${name} ${version}: todavía no se pasan solos a la versión nueva.`,
  /* llama.cpp: cada modelo prueba la nueva al cargarlo. */
  updateNoteLlama: (version: string) =>
    `Tus modelos se pasarán solos a la nueva al cargarlos. Si alguno no arranca con ella, seguirá con la ${version}.`,
  modelVersions: {
    title: "Qué versión usa cada modelo",
    failed: (count: number, newest: string) =>
      count === 1
        ? `1 modelo no arranca con la ${newest}, así que sigue con la suya`
        : `${count} modelos no arrancan con la ${newest}, así que siguen con la suya`,
    next: (count: number, newest: string) =>
      count === 1
        ? `1 modelo probará la ${newest} cuando lo cargues`
        : `${count} modelos probarán la ${newest} cuando los cargues`,
    chosen: (count: number, newest: string) =>
      count === 1
        ? `1 modelo no pasa a la ${newest} porque lo has decidido tú`
        : `${count} modelos no pasan a la ${newest} porque lo has decidido tú`,
    current: (count: number, newest: string) =>
      count === 1 ? `1 modelo usa ya la ${newest}` : `${count} modelos usan ya la ${newest}`,
    keep: (version: string) => `Dejar la ${version}`,
    back: (version: string) => `Volver a la ${version}`,
    tryIt: (version: string) => `Probar la ${version}`,
    tryAgain: (version: string) => `Probar otra vez la ${version}`,
    unused: (version: string, size: string) =>
      `Ningún modelo usa ya la ${version}, y ocupa ${size}. Puedes quitarla.`,
    remove: "Ir a «Versiones»",
    notChanged: (error: string) => `No se pudo cambiar: ${error}`,
  },
  offerPending: "Buscando qué versión ofrecerte…",
  updatePending: "Buscando si hay una versión más nueva…",
  offerUnknown: "No se pudo consultar qué versión ofrecer ahora mismo.",
  noOffer: "Todavía no hay una versión que podamos ofrecer para este equipo.",
  installed: (name: string, version: string) => `${name} ${version} está instalado.`,
  checkingEngines: "Comprobando los motores de este equipo…",
  readFailed: (error: string) => `No se pudieron leer los motores: ${error}`,
  retryPrefix: "Nuevo intento: ",
  prepareFailed: (phrase: string) => `No se pudo preparar: ${phrase}.`,
  incompatible: (name: string, reason: string) => `${name} no es compatible con tu equipo (${reason}).`,
  unmet: {
    osVersion: "necesita una versión más reciente del sistema operativo",
    cpuExtension: "tu procesador no tiene una función que necesita",
    memoryMinimum: "necesita más memoria de la que tiene el equipo",
    diskMinimum: "necesita más espacio libre en disco",
  } as Readonly<Record<string, string>>,
  needsNvidia: "necesita una tarjeta gráfica NVIDIA",
  unsupportedGpuNamed: (names: string) => `tu tarjeta gráfica (${names}) no es de las que admite`,
  unsupportedGpu: "tu tarjeta gráfica no es de las que admite",
  prepareReady: (name: string, version: string) => `${name} ${version} está listo para usarse.`,
  preparePending: (name: string, version: string, pending: number) =>
    `El entorno Python de ${name} ${version} está listo; ${
      pending === 1 ? "falta 1 componente" : `faltan ${pending} componentes`
    } que tu equipo debe tener.`,
  prepareCancelled:
    "La preparación se canceló; la instalación sigue existiendo. Pulsa «Preparar» para reintentarla.",

  /* Campos de ruta y paginación */
  pickerFailedManual: "No se pudo abrir el selector de archivos; puedes escribir la ruta a mano.",
  opening: "Abriendo…",
  browse: "Buscar",
  pagesOf: (noun: string) => `Páginas de ${noun}`,
  previous: "Anterior",
  next: "Siguiente",
  pageStatus: (first: number, last: number, total: number, noun: string, page: number, pages: number) =>
    `${first}–${last} de ${total} ${noun} · página ${page} de ${pages}`,
  noData: "Sin datos.",

  /* «Tu motor» */
  runningState: {
    starting: "Arrancando…",
    loadingModel: "Cargando el modelo…",
    checking: "Comprobando…",
    ready: "Listo",
    stopping: "Deteniendo…",
  },
  runningNow: "En marcha",
  engine: "Motor",
  model: "Modelo",
  unidentified: "Sin identificar todavía",
  slowStart: "El arranque está tardando más de lo habitual. Puede seguir en curso: espera o pulsa «Detener».",
  openChat: "Abrir chat",
  speedTest: "Está ocupado con una prueba de velocidad. Al acabar se parará solo.",
  seeSpeedTest: "Ver la prueba",
  yourEngineFailed: "El arranque falló",
  configureOther: "Configurar otro modelo",
  stopped: "Parado",
  closeWizard: "Cerrar el asistente",
  unreadable: {
    title: (count: number) =>
      count === 1
        ? "Hay una configuración guardada que no se puede leer"
        : `Hay ${count} configuraciones guardadas que no se pueden leer`,
    rest: "Las demás siguen funcionando igual.",
    readAgain: "Volver a leerla",
  },

  /* Registros de la ejecución */
  logsTitle: "Registros de la ejecución",
  logsDescription:
    "Lo que dijo el motor gestionado (en marcha o la última ejecución), saneado y sin secretos, y el diagnóstico que se deduce de ello.",
  reading: "Leyendo…",
  rereadLogs: "Volver a leer",
  copyLogs: "Copiar registros",
  diagnosis: "Diagnóstico",
  lastLogLines: "Últimas líneas del registro",
  logs: {
    noRun: "No hubo ninguna ejecución que registrar.",
    header: (generation: number, inBuffer: number, shown: number) =>
      `Generación consultada: ${generation}. Registros conservados: ${inBuffer} (${shown} enseñados).`,
    capped: "La copia quedó cortada por el límite de la consulta: hay líneas anteriores que no se enseñan.",
    discontinuity: (dropped: number, cleared: number, truncated: number) =>
      `El buffer ha perdido registros alguna vez (descartes: ${dropped}, limpiezas: ${cleared}, truncados: ${truncated}): la ausencia de líneas no prueba que el motor no dijera nada.`,
    cut: " (cortada por un límite)",
    diagNoRun: "No hubo ninguna ejecución que diagnosticar.",
    diagIncomplete:
      "No pudimos conservar todo el registro de lo que pasó, así que no podemos decirte la causa exacta. Puedes volver a intentarlo.",
    diagUnclear:
      "El registro conservado no dice una causa clara. Puedes volver a intentarlo o mirar el detalle en el modo avanzado.",
    diagHeader: (generation: number, analyzed: number, inBuffer: number) =>
      `Generación diagnosticada: ${generation}. Registros analizados: ${analyzed} (${inBuffer} presentes en el buffer).`,
    diagCapped:
      "La copia de registros quedó cortada por un límite de la consulta: la evidencia pudo no llegar al análisis.",
    diagDiscontinuity: (dropped: number, cleared: number, truncated: number) =>
      `El buffer ha perdido registros alguna vez (descartes: ${dropped}, limpiezas: ${cleared}, truncados: ${truncated}): la ausencia de hallazgos no prueba que el motor no reportara el error.`,
    evidence: (list: string) => ` Evidencia: secuencias ${list}.`,
    evidenceIncomplete: " (evidencia incompleta)",
  },

  /* Supervisor: estados e identidad */
  supervisorState: {
    stopped: "En reposo",
    starting: "Arrancando…",
    ready: "Servicio disponible",
    stopping: "Deteniendo…",
    error: "Error",
  },
  supervisorAction: { start: "Arrancando…", stop: "Deteniendo…", restart: "Reiniciando…" },
  identity: {
    notChecked: "Identidad sin comprobar",
    verified: "Servicio verificado",
    mismatch: "El servicio no se identifica como el motor gestionado",
  },
  identityVerified: (name: string) => `${name} verificado`,
  identityNot: (name: string) => `No es ${name}`,

  /* Motor gestionado */
  managedTitle: "Motor gestionado (esta app)",
  managedDescription:
    "Conexión automática con el motor lanzado por el supervisor, en su puerto real de lanzamiento.",
  managedUi: {
    absent: "Sin motor gestionado",
    verifying: "Verificando servicio…",
    verified: "Conectado (motor propio)",
    unsupported: "Solo en escritorio",
  },
  discard: {
    portNotOwned:
      "El puerto del lanzamiento ya no pertenece al proceso propio: ningún servicio ajeno se muestra como gestionado.",
    generationChanged:
      "El supervisor cambió de generación durante la consulta: el resultado caducó y se descartó.",
    runStopped: "El motor gestionado se detuvo o reinició durante la consulta: el resultado se descartó.",
    notBasalt: "El servicio del puerto no declaró ser Basalt: los modelos se descartaron como no fiables.",
    notLlama: "El servicio del puerto no se identificó como llama.cpp: los modelos se descartaron como no fiables.",
    notStrata: "El servicio del puerto no declaró ser Strata: los modelos se descartaron como no fiables.",
  } as Readonly<Record<string, string>>,
  discardedByBackend: (code: string, error: string | null) =>
    `Resultado descartado por el backend: ${code}. ${error ?? ""}`.trim(),
  watchNote: "Cargando modelo… La disponibilidad se comprobará automáticamente.",
  watchExhausted:
    "Se ha agotado el tiempo de comprobación automática. El modelo puede seguir cargándose. Pulsa «Refrescar» para comprobarlo de nuevo.",
  refresh: "Refrescar",
  managedQueryError: (error: string) => `Error al consultar el servicio gestionado: ${error}`,
  notCheckedYet: "Sin comprobar todavía.",
  noManagedRun:
    "La app no tiene ningún motor propio en ejecución. Arráncalo desde un perfil, en Motores › Perfiles, y esta conexión se establecerá sola.",
  supervisorStateLabel: "Estado del supervisor",
  launchPort: "Puerto del lanzamiento",
  noLink: "sin enlace",
  launchedProfile: "Perfil lanzado",
  generation: "Generación",
  identityLabel: "Identidad",
  serviceNotVerified: " · servicio no verificado",
  reliableModels: "Modelos fiables",
  discardedModels: "descartados",
  checked: "Comprobado",
  checkingSuffix: " · comprobando…",

  /* Modelos cargados */
  loadedTitle: "Modelos cargados",
  loadedDescription: "Datos verificados de la última comprobación, leídos de la API del motor seleccionado.",
  colModel: "Modelo",
  colDeclaredState: "Estado declarado",
  colAsleep: "En reposo",
  colContext: "Contexto",
  colOwner: "Publicado por",
  yes: "Sí",
  notDeclared: "no declarado",
  sourceManaged: "Motor gestionado (esta app)",
  sourceExternal: "Motor externo (puerto indicado)",
  badgeManaged: "Gestionado (esta app)",
  badgeExternal: "Externo",
  modelCount: (count: number) => `${count} ${count === 1 ? "modelo" : "modelos"}`,
  sourceLabel: "Fuente de modelos",
  sourceHint: "Elegible solo entre servicios reales verificados ahora mismo.",
  emptyManagedTitle: "El motor gestionado no tiene modelos cargados",
  emptyManagedDescription:
    "El servicio propio respondió verificado, pero no devolvió ningún modelo. Arranca un perfil con un modelo para verlo aquí.",
  emptyExternalTitle: "El motor no tiene modelos cargados",
  emptyExternalDescription:
    "La API respondió correctamente, pero no devolvió ningún modelo. Carga uno desde Basalt para verlo aquí.",
  unavailableTitle: "Modelos no disponibles",
  unavailableDescription:
    "Nada de lo que se ha podido verificar indica modelos cargados: arranca un perfil en Motores › Perfiles o comprueba el puerto del motor externo.",

  /* Este equipo */
  machineTitle: "Este equipo",
  machineDescription:
    "Lo que dicen Windows y la tarjeta gráfica. Nada de esto sale de tu equipo.",
  detecting: "Detectando…",
  redetect: "Volver a detectar",
  machineDesktopOnly:
    "La detección del equipo solo está disponible dentro de la aplicación de escritorio; en el navegador de desarrollo no hay backend que consultar.",
  probeFailed: (error: string) => `No se pudo sondear el equipo: ${error}`,
  probing: "Sondeando el equipo…",
  notProbed: "El equipo todavía no se ha sondeado.",
  lastDetection: (date: string) => `Última detección: ${date}`,
  os: "Sistema operativo",
  osVersionNA: "versión no disponible",
  osCatalog: (label: string) => `catálogo: ${label}`,
  cpuModelNA: "modelo no disponible",
  ramTotal: (size: string) => `total: ${size}`,
  ramSlots: (modules: number, empty: number) =>
    `${modules === 1 ? "1 módulo" : `${modules} módulos`}, ${empty === 1 ? "1 ranura libre" : `${empty} ranuras libres`}`,
  /** Con uno solo, la mitad de los cables no se usan (T12). */
  oneRamModule:
    "La memoria de este equipo es un solo módulo, y hay otra ranura libre. Con dos iguales trabajan a la vez, y los modelos que usan la memoria del equipo escriben más deprisa. Antes de comprar otro, mira qué tipo lleva.",
  noGpuDetected: "ninguna detectada",
  conclusive: "detección concluyente",
  notConclusive: "la detección de GPUs no concluyó: puede que haya y no se pudo sondear",
  probeNotes: (count: number) =>
    count === 1 ? "1 limitación declarada por la detección:" : `${count} limitaciones declaradas por la detección:`,
  noGpuClaim:
    "Sin una detección concluyente no se afirma que el equipo carezca de GPU: solo se declara lo que se pudo leer.",
  unifiedMemory: (size: string) => `memoria unificada: ${size}`,
  vram: (size: string) => `VRAM: ${size}`,
  computeCapability: (value: string) => ` · compute capability ${value}`,
  architecture: (value: string) => ` · arquitectura ${value}`,
  driver: (value: string) => ` · driver ${value}`,
  cudaApi: (value: number) => ` · API CUDA del driver ${value}`,
  pciBus: (value: string) => ` · bus PCI ${value}`,
};
