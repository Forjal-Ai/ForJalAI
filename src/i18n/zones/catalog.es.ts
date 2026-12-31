/**
 * Motores · «Versiones» (las publicadas), compatibilidad con este equipo y
 * las etiquetas de `lib/engineCatalog` y `lib/engineCompatibility` (T3b,
 * fase 4a-2). Español: la fuente. Detalles de requisitos y de cada eje,
 * errores de la consulta y avisos los compone Rust (fase 4b).
 */
export const catalog = {
  /* Fases de la instalación en curso */
  downloading: "Descargando…",
  downloadingMb: (received: number, total: number) => `Descargando… ${received} de ${total} MB`,
  extracting: "Extrayendo…",
  verifying: "Verificando…",
  bytesDownloaded: "Bytes descargados",

  /* Resultado de la preparación tras instalar */
  prepReady: " Está listo para usarse.",
  prepPending: (pending: number) =>
    ` El entorno Python está listo; ${
      pending === 1 ? "falta 1 componente" : `faltan ${pending} componentes`
    } que tu equipo debe tener.`,
  prepFailed: (phrase: string) =>
    ` La preparación falló: ${phrase} Pulsa «Preparar» en «Versiones» para reintentarla.`,
  prepCancelled: " La preparación se canceló; pulsa «Preparar» en «Versiones» para reintentarla.",
  advNoPrep:
    "El paquete se verificó con SHA-256 y aparece entre las instaladas. No se ha ejecutado ningún programa.",
  advVerified: "El paquete se verificó con SHA-256.",
  advStrataRuntime:
    "La preparación usó el runtime propio de Strata (`strata update`) bajo control de la app (Job Object, sin shell): el paquete trae su intérprete; no se ejecutó el Python del equipo.",
  advBasaltPython:
    "La preparación ejecutó el Python del equipo y el pip bajo control de la app (Job Object, sin shell): creación del entorno, instalación de las bibliotecas fijadas y verificación.",
  advPackages: (collected: number, total: number) =>
    `Bibliotecas fijadas instaladas según la salida REAL de pip: ${collected} de ${total}.`,
  advWillAppear: "Aparece entre las versiones instaladas.",
  advFailed: (code: string, message: string) =>
    `El paquete se verificó con SHA-256, pero la preparación falló (${code}): ${message}`,
  advCancelled: "El paquete se verificó con SHA-256 y la preparación se canceló; la instalación sigue existiendo.",

  /* Paquetes de una release */
  noPackages: "sin paquetes publicados",
  noRecommended: "sin paquete recomendado para este equipo",
  hideFiles: "Ocultar los archivos",
  showFiles: (count: number) => `Ver todos los archivos (${count})`,
  digest: (value: string) => ` · digest ${value}…`,
  noDigest: " · sin digest",
  blockUnparsable: "El número de esta versión no se puede interpretar: no se puede instalar.",
  blockNoRecommended: "Sin paquete recomendado para este equipo en esta versión.",
  blockIncompatible: (status: string) => `El paquete recomendado no es compatible con este equipo (${status}).`,

  /* Tabla de releases */
  colVersion: "Versión",
  colChannel: "Canal",
  colPublished: "Publicada",
  colWindows: "Paquete Windows x64",
  notPublished: "no publicado",
  colTested: "Probada con esta app",
  colInstall: "Instalación",
  colTag: "Tag",
  colPackages: "Paquetes publicados",
  alreadyInstalledTitle:
    "Esta versión ya está instalada por la app: no se instala dos veces. Para reinstalarla, desinstálala antes (en «Instaladas»).",
  installedCheck: "Instalada ✓",
  alreadyInstalled: "Ya está instalada",
  busyTitle:
    "Ya hay una operación de motor en curso (instalación, preparación o descarga de modelo): esta app hace una sola operación a la vez. Espera a que termine (o cancélala donde se lanzó) e inténtalo de nuevo.",
  installStrataTitle:
    "Instala el paquete recomendado para este equipo: descarga verificada (SHA-256) y extracción segura en la carpeta de la app. La preparación usa el runtime propio de Strata (`strata update`) bajo control de la app: el paquete trae su intérprete; no se ejecuta el Python del equipo.",
  installLlamaTitle:
    "Instala el paquete recomendado para este equipo: descarga verificada (SHA-256) y extracción segura en la carpeta de la app. Con una tarjeta NVIDIA incluye las bibliotecas CUDA que publica el propio llama.cpp. No necesita más preparación.",
  installBasaltTitle:
    "Instala el paquete recomendado para este equipo: descarga verificada (SHA-256), extracción segura en la carpeta de la app y preparación del entorno Python del motor (ejecuta el Python del equipo y pip bajo control de la app).",
  install: "Instalar",

  /* Tarjeta */
  title: (name: string) => `Versiones de ${name}`,
  descriptionSimple: "Las que publica su fuente oficial. ForJalAI comprueba cada descarga antes de instalarla.",
  installSimpleTitle: "Descarga esta versión, la comprueba y la instala.",
  blockSimple: "Esta versión no sirve para tu equipo.",
  descriptionStrata:
    "Consulta de las versiones publicadas por la fuente oficial del motor e instalación del paquete recomendado para este equipo. La instalación descarga el paquete verificado (SHA-256) y lo extrae de forma segura en la carpeta de datos local de la app; al terminar, la preparación usa el runtime propio de Strata (`strata update`) bajo control de la app: el paquete trae su intérprete; no se ejecuta el Python del equipo. El ciclo de vida de los motores es independiente.",
  descriptionLlama:
    "Última versión estable publicada por la fuente oficial de llama.cpp e instalación del paquete recomendado para este equipo (CUDA, Vulkan o procesador). La instalación descarga cada archivo, lo verifica (SHA-256) y lo extrae de forma segura en la carpeta de datos local de la app; no ejecuta nada.",
  descriptionBasalt:
    "Consulta de las versiones publicadas por la fuente oficial de cada motor e instalación del paquete recomendado para este equipo. La instalación descarga el paquete verificado (SHA-256) y lo extrae de forma segura en la carpeta de datos local de la app; al terminar, prepara el entorno Python del motor (crear su entorno y sus bibliotecas) ejecutando el Python del equipo y pip bajo control de la app. El ciclo de vida de los motores es independiente.",
  releases: (count: number, stale: boolean) =>
    `${count} ${count === 1 ? "versión" : "versiones"}${stale ? " (antiguas)" : ""}`,
  desktopOnly:
    "El catálogo remoto solo está disponible dentro de la aplicación de escritorio; en el navegador de desarrollo no hay backend que consultar.",
  querying: "Consultando…",
  refresh: "Actualizar",
  query: "Consultar catálogo",
  officialSource: (label: string) => `Fuente oficial: ${label}`,
  lastQuery: "Última consulta",
  lastAttempt: "Último intento",
  staleData: " Los datos mostrados son antiguos. ",
  neverQueried:
    "El catálogo de este motor aún no se ha consultado. Pulsa «Consultar catálogo» para consultar su fuente oficial.",
  staleNote: "Los datos mostrados son de una consulta anterior.",
  truncated: "Se alcanzó el límite de páginas de la consulta: el listado de versiones puede estar incompleto.",
  versionsNoun: "versiones",
  installed: (name: string, version: string) => `${name} ${version} está instalado.`,
  toPrepare: (count: number) =>
    ` Falta preparar ${count} ${count === 1 ? "componente" : "componentes"}; la app los preparará automáticamente.`,
  installCancelled: "Instalación cancelada: no se ha instalado nada y la preparación se limpió.",
  noReleasesTitle: "La fuente oficial no publicó versiones",
  noReleasesDescription: "La consulta fue exitosa pero la fuente no declaró ninguna versión publicada.",
  skippedReleases: (count: number) =>
    `${count} ${count === 1 ? "versión descartada" : "versiones descartadas"} por forma inválida o incompleta`,
  skippedAssets: (count: number) => `${count} ${count === 1 ? "paquete descartado" : "paquetes descartados"}`,

  /* Posibles actualizaciones */
  noLocal: "El escaneo local no detectó instalaciones de este motor: no hay nada que comparar con el catálogo.",
  updatesTitle: "Posibles actualizaciones",
  noneNewer: "Ninguna instalación detectada tiene una versión estable publicada más reciente según el catálogo.",
  newer: (count: number) =>
    `${count} ${
      count === 1 ? "instalación" : "instalaciones"
    } con una versión estable publicada más reciente según el catálogo. Una versión publicada no significa que funcione con esta app: el catálogo solo informa.`,
  installedUnknown: "versión instalada no conocida: no se puede comparar",
  installedUnrecognized: (version: string) =>
    `versión instalada «${version}» no reconocida como versión: no se puede comparar`,
  possibleUpdate: (installed: string, latest: string, windows: boolean, tested: string) =>
    `candidata ${installed} → posible actualización a ${latest} · paquete Windows x64: ${
      windows ? "publicado" : "no publicado"
    } · ${tested}`,
  noUpdate: (installed: string, latest: string | null) =>
    `candidata ${installed} → sin versiones estables más recientes en el catálogo (última: ${latest ?? "ninguna"})`,
  versionBasis: (basis: string) => ` · base de versión: ${basis}`,
  latestStable: (version: string) => ` · última estable: ${version}`,
  scanWarnings: (count: number) =>
    `${
      count === 1 ? "1 aviso del escaneo local de instalaciones" : `${count} avisos del escaneo local de instalaciones`
    }: parte de la comparación puede estar incompleta.`,
  hideDetails: "Ocultar detalles",
  showDetails: "Ver detalles",

  /* Compatibilidad con este equipo */
  compatTitle: "Compatibilidad con este equipo",
  compatFailed: (error: string) => `No se pudo evaluar la compatibilidad con este equipo: ${error}`,
  compatEvaluating: "Evaluando la compatibilidad del catálogo con este equipo…",
  compatNoReleases:
    "El catálogo de este motor aún no tiene versiones conservadas: consulta el catálogo para ver si hay alguna con paquete para tu equipo.",
  olderThan: (count: number, min: string) =>
    count === 1
      ? `1 versión anterior a ${min} no se evalúa: el manifiesto no la cubre.`
      : `${count} versiones anteriores a ${min} no se evalúan: el manifiesto no las cubre.`,
  outOfRange: (count: number) =>
    count === 1
      ? "1 versión fuera del rango del manifiesto no se evalúa: el manifiesto no la cubre."
      : `${count} versiones fuera del rango del manifiesto no se evalúan: el manifiesto no las cubre.`,
  facts: (facts: string, range: string) =>
    `Hechos de este equipo: ${facts}. El manifiesto evalúa el rango de versiones ${range}. El veredicto de cada paquete se compone de dos ejes separados (hardware y dependencias): «hardware compatible» no es «paquete compatible» mientras queden componentes sin comprobar.`,
  range: (min: string | null, max: string | null) => `[${min ?? "…"} — ${max ?? "sin límite"}]`,
  rangeOpen: "abierto",
  noReleasesKept:
    "El catálogo de este motor aún no tiene releases conservadas: no hay paquetes que evaluar. Consulta primero el catálogo.",
  versionUnrecognized: " (versión no reconocida)",
  outOfRangeRelease: ": fuera del rango del manifiesto, no se respalda ningún paquete de esta versión.",
  requirementsTitle: "Requisitos del manifiesto",
  evidence: (source: string) => `Evidencia: ${source}`,
  assumed: "Supuesto declarado (assumed)",
  searchNotes: (count: number) =>
    count === 1
      ? "1 aviso de la búsqueda de componentes en tu equipo."
      : `${count} avisos de la búsqueda de componentes en tu equipo.`,

  /* Etiquetas de lib */
  channel: { stable: "estable", prerelease: "preliminar" },
  tested: {
    supported: "probada con esta app",
    notSupported: "rechazada por el motor",
    unknown: "no probada con esta app",
  },
  requirementStatus: {
    met: "cumplido",
    notMet: "no cumplido",
    unknown: "desconocido",
    notApplicable: "no aplicable",
    preparable: "se preparará al instalar",
  },
  packageStatus: {
    compatible: "compatible",
    incompatible: "incompatible",
    unverified: "sin verificar",
    otherPlatform: "otra plataforma",
    noPackage: "sin paquete declarado",
    machineUnknown: "equipo desconocido",
    outOfManifestRange: "fuera del rango del manifiesto",
  },
  axisStatus: { compatible: "compatible", incompatible: "incompatible", unverified: "sin verificar" },
  requirementKind: {
    osVersion: "versión mínima de SO",
    cpuExtension: "extensión de CPU",
    runtimeDependency: "dependencia de runtime",
    memoryMinimum: "mínimo de RAM",
    diskMinimum: "mínimo de disco",
  },
  notAvailable: "no disponible",

  /* Frase llana de la versión recomendada */
  simple: {
    noVersion: "Todavía no hay ninguna versión publicada con paquete para este equipo.",
    theVersion: (version: string) => `la versión ${version}`,
    prepared: (count: number) =>
      count === 1 ? "Al instalarlo, la app preparará 1 componente." : `Al instalarlo, la app preparará ${count} componentes.`,
    missing: (labels: string[]) =>
      labels.length === 1 ? `Para usarlo falta ${labels[0]}.` : `Para usarlo faltan ${labels.join(", ")}.`,
    unknown: (count: number) =>
      count === 1
        ? "Hay 1 componente que aún no se ha podido comprobar."
        : `Hay ${count} componentes que aún no se han podido comprobar.`,
    willWork: (subject: string) => `${subject} funcionará en tu equipo.`,
    compatibleWith: (subject: string) => `Tu equipo es compatible con ${subject}.`,
    cannotCheckGpu: "Aún no podemos comprobar tu tarjeta gráfica, así que no sabemos si funcionará.",
    noMore: "Todavía no podemos afirmar más que eso.",
  },
};
