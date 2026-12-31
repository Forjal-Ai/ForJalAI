/**
 * Programar (T8, fases 2 y 3; T10, fase 1). Español: la fuente. Sencillo sin jerga: ni «contexto»
 * ni «tokens» ni «herramientas» sin explicar.
 */

const files = (count: number) => (count === 1 ? "1 archivo" : `${count} archivos`);

export const coding = {
  title: "Programar",
  /* Sin proyecto abierto */
  chooseTitle: "¿En qué proyecto quieres trabajar?",
  chooseText:
    "El modelo podrá leer lo que elijas, proponerte cambios y probarlos en una copia. Nada se escribe hasta que tú lo aplicas.",
  openFolder: "Abrir una carpeta…",
  openZip: "Abrir un .zip…",
  recent: "Los últimos",
  opening: "Abriendo…",
  unlist: "Quitar de la lista. La carpeta no se toca",
  unlistOf: (name: string) => `Quitar ${name} de la lista`,
  unlisted: (name: string, conversations: number) =>
    `«${name}» ya no está en la lista. Su carpeta no se ha tocado${
      conversations === 0
        ? "."
        : conversations === 1
          ? ", y su conversación se guarda: vuelve al abrirla otra vez."
          : `, y sus ${conversations} conversaciones se guardan: vuelven al abrirla otra vez.`
    }`,
  desktopOnly: "Esta página solo funciona en la app de escritorio.",
  dialog: {
    folder: "Elige la carpeta del proyecto",
    zip: "Elige el .zip del proyecto",
    zipType: "Archivo .zip",
  },

  /* Un proyecto nuevo */
  create: {
    open: "Empezar uno nuevo…",
    name: "¿Cómo se va a llamar?",
    placeholder: "mi-web",
    create: "Crear",
    where: "Se creará aquí",
    choose: "Cambiar de sitio…",
    chooseTitle: "¿Dónde quieres crear el proyecto?",
    usual: "Volver a Documentos",
  },

  /* Cabecera del proyecto */
  projectMenu: (name: string) => `Proyecto ${name}: cambiar o cerrar`,
  close: "Cerrar el proyecto",
  waitTurn: "Espera a que termine la respuesta.",
  unreadable: "Sus conversaciones siguen aquí, pero el modelo no puede leerlo.",
  tryAgain: "Volver a intentarlo",

  /* Archivos */
  files: "Archivos",
  conversations: "Conversaciones",
  fileTree: "Archivos del proyecto",
  refresh: "Volver a leer los archivos",
  loadingFolder: "Leyendo…",
  emptyFolder: "Carpeta vacía",
  moreFiles: (count: string) => `…y ${count} más, que no se enseñan aquí. El modelo sí los ve.`,
  readMark: "Lo ha leído el modelo en esta conversación",
  hiddenCount: (count: string, more: boolean) =>
    `${more ? "Más de " : ""}${count} ${count === "1" ? "oculto" : "ocultos"}`,
  showHidden: "Enseñar uno…",
  hideHidden: "Dejar de ver los ocultos",
  hiddenHint:
    "Son claves, contraseñas y carpetas que solo ocupan. El modelo no los ve. Si enseñas uno, podrá leerlo hasta que cierres el proyecto.",
  show: "Enseñar",
  showFile: (name: string) => `Enseñar ${name} al modelo`,
  shownMark: "Estaba oculto: lo has enseñado hasta cerrar el proyecto",
  lock: {
    hidden: "Oculto: el modelo no lo ve",
    link: "Es un enlace a otro sitio: no se sigue",
    cloud: "Solo está en la nube: descárgalo para que se pueda leer",
  },

  /* Conversación nueva */
  welcomeTitle: "¿Qué hacemos con este proyecto?",
  welcomeLine:
    "Pregunta lo que quieras o pide un cambio. Verás qué lee el modelo y qué líneas quiere cambiar, y decides tú.",
  suggestionsLabel: "Ideas para empezar",
  suggestions: [
    { label: "Qué hace", text: "¿Qué hace este proyecto y cómo está organizado?" },
    { label: "Por dónde empieza", text: "¿Por qué archivo empieza a funcionar este proyecto?" },
    { label: "Arreglar un fallo", text: "Arregla esto: " },
    { label: "Añadir algo", text: "Añade " },
    { label: "Dónde está algo", text: "¿En qué archivo y línea se decide " },
  ],
  /* La misma, en una carpeta sin nada */
  empty: {
    welcomeTitle: "¿Qué creamos?",
    welcomeLine: "La carpeta está vacía. Cuenta qué quieres, y el modelo te propone los archivos.",
    suggestions: [
      { label: "Una página web", text: "Crea una página web para " },
      { label: "Un programa", text: "Escribe un programa que " },
      { label: "Un juego", text: "Crea un juego sencillo, en una página web, de " },
      { label: "Un documento", text: "Escribe un documento, en Markdown, sobre " },
    ],
  },

  /* Lo que puede hacer sin preguntar */
  powers: {
    title: "Lo que puede hacer en este proyecto",
    hint: "Lo que no enciendas, lo pregunta cada vez.",
    label: (state: string) => `Permisos en este proyecto: ${state.toLowerCase()}`,
    asks: "Pregunta siempre",
    writes: "Escribe solo",
    runs: "Ejecuta solo",
    both: "Escribe y ejecuta",
    write: {
      title: "Escribir sin preguntar",
      text: "Al acabar de contestar, sus cambios se guardan en tu carpeta. A veces arregla algo cuando solo le preguntabas: cada cambio se puede deshacer.",
      zip: "En un .zip no se escribe. Al aplicar el primer cambio eliges una carpeta, y desde ahí sí.",
    },
    run: {
      title: "Ejecutar sin preguntar",
      text: "Programas y pruebas, en una copia del proyecto con sus paquetes: no tocan tus archivos, no ven nada más del equipo y no tienen Internet. Instalar paquetes lo pregunta siempre.",
      nothing: "Falta con qué ejecutar. Se añade aquí debajo.",
    },
    with: "Con qué puede ejecutar",
    languages: { node: "JavaScript y TypeScript", python: "Python" },
    ready: "Listo",
    missing: "No está",
    add: (size: string) => `Añadir (${size})`,
    addOf: (name: string) => `Añadir ${name}`,
    remove: "Quitar",
    removeOf: (name: string) => `Quitar ${name}`,
    downloading: (percent: string) => `Bajando… ${percent} %`,
    preparing: "Preparando…",
    cancel: "Cancelar",
    failed: (reason: string) => `No se ha podido cambiar: ${reason}`,
  },

  /* Lo que ejecuta */
  run: {
    permission: {
      label: "El modelo quiere ejecutar esto",
      command: "La orden",
      lasting: "Siempre en este proyecto",
      lastingHint: "No se vuelve a preguntar en este proyecto. Se cambia en los permisos, debajo de donde escribes",
      reach:
        "En una copia del proyecto con sus cambios, y encerrado: no toca tus archivos, no ve nada más del equipo y no tiene Internet.",
    },
    wants: "Quiere ejecutar",
    waiting: "esperando tu permiso",
    running: "Ejecutando",
    ran: "Ha ejecutado",
    notDone: "No se ha ejecutado",
    good: "bien",
    exited: (code: string) => `acabó con error (código ${code})`,
    tooLong: "no acababa: se paró al minuto",
    endless: "escribía sin parar: se ha parado",
    lacking: "le falta un paquete que no está instalado",
    noTests: "no había ninguna prueba que hacer",
    said: "Lo que ha escrito el programa. No se guarda: solo se ve ahora.",
    saidNothing: "No ha escrito nada.",
    notKept: "Lo que escribió el programa no se guarda.",
    count: (times: number, fine: boolean) =>
      times === 1
        ? `Ha ejecutado 1 cosa, ${fine ? "bien" : "con error"}`
        : `Ha ejecutado ${times} cosas, la última ${fine ? "bien" : "con error"}`,
    failed: {
      shell: "pedía cosas de una consola, y aquí no hay",
      install: "quería bajar paquetes, y aquí no hay Internet",
      installFirst: "primero hay que instalar los paquetes",
      notInstalled: "no se han podido instalar",
      noPip: "los paquetes de Python los tienes que instalar tú",
      otherManager: "los paquetes de este proyecto no se instalan con npm",
      download: "quería bajar un programa y ejecutarlo",
      server: "es un servidor: no acaba nunca",
      browser: "necesita un navegador, y aquí no hay",
      noProgram: "ese programa no se puede usar aquí",
      noPackage: "es de un paquete que no está instalado",
      noScript: "eso no está en package.json",
      badPath: "esa carpeta no es del proyecto",
      noNode: "falta con qué ejecutar JavaScript: se añade en los permisos del proyecto",
      noPython: "falta Python: se añade en los permisos del proyecto",
      tooBigToRun: "el proyecto es demasiado grande para copiarlo",
      noSpace: "no queda sitio en el disco",
      notRun: "no ha podido arrancar",
    },
  },

  /* Los paquetes de npm */
  packages: {
    title: "Paquetes del proyecto",
    ready: (count: number) => (count === 1 ? "El que pide, instalado" : `Los ${count} que pide, instalados`),
    missing: (count: number, total: number) =>
      count === total
        ? count === 1
          ? "Falta el que pide package.json"
          : `Faltan los ${total} que pide package.json`
        : `${count === 1 ? "Falta 1" : `Faltan ${count}`} de los ${total} que pide package.json`,
    other: (count: number, manager: string) =>
      `${count === 1 ? "Falta 1" : `Faltan ${count}`}. Este proyecto usa ${manager}: instálalos tú en su carpeta con ${manager} install.`,
    install: "Instalar",
    installHint:
      "Se bajan de npm a tu carpeta (node_modules y package-lock.json). No se ejecuta nada de lo que traen.",
    noNode: "Para instalarlos falta JavaScript y TypeScript: se añade aquí mismo, en los permisos.",
    cancel: "Cancelar",
    preparing: "Preparando los paquetes…",
    copying: (percent: string) => `Copiando los paquetes… ${percent} %`,
    downloading: (size: string) => `Instalando… ${size}`,
    permission: {
      label: "El modelo quiere instalar paquetes",
      labelRemove: "El modelo quiere quitar paquetes",
      add: "Nuevos en el proyecto",
      missing: "Los pide package.json y no están",
      remove: "Los quita",
      declared: "Los que ya tienes, por si falta algo",
      command: "La orden:",
      check: "Mira que los nombres sean los que esperas. Un modelo puede equivocarse, y hay quien publica paquetes con nombres parecidos.",
      reach:
        "Se bajan de npm encerrados, sin ejecutar nada de lo que traen, y solo versiones con más de tres días. Llegan a tu carpeta cuando su package.json los pide.",
    },
  },

  /* Lo que hace el modelo */
  steps: {
    label: "Lo que ha hecho",
    files: (count: number, steps: number) =>
      `Ha mirado ${files(count)} en ${steps === 1 ? "1 paso" : `${steps} pasos`}`,
    only: (steps: number) => (steps === 1 ? "Ha dado 1 paso" : `Ha dado ${steps} pasos`),
    reading: (percent: number) => `Leyendo… ${percent} %`,
    root: "el proyecto",
    looking: (place: string) => `Mirando qué hay en ${place}`,
    looked: (place: string, count: string) => `Ha mirado qué hay en ${place} · ${count}`,
    fileCount: (count: number, text: string) => (count === 1 ? "1 archivo" : `${text} archivos`),
    searching: (text: string) => `Buscando «${text}»`,
    searched: (text: string, count: string) => `Ha buscado «${text}» · ${count}`,
    results: (count: number, text: string) =>
      count === 0 ? "nada" : count === 1 ? "1 resultado" : `${text} resultados`,
    inPlace: (place: string) => `en ${place}`,
    opening: (path: string) => `Leyendo ${path}`,
    opened: (path: string) => `Ha leído ${path}`,
    lines: (from: string, to: string) => (from === to ? `línea ${from}` : `líneas ${from} a ${to}`),
    changing: (path: string) => `Proponiendo un cambio en ${path}`,
    changed: (path: string) => `Ha propuesto cambiar ${path}`,
    creating: (path: string) => `Proponiendo crear ${path}`,
    created: (path: string) => `Ha propuesto crear ${path}`,
    asked: (name: string) => `Ha pedido «${name}»`,
    cut: "cortado",
    cutHint: "Había más de lo que se le puede dar de una vez",
    dropped: "ya no lo tiene delante",
    droppedHint: "No le cabía todo: de esto solo recuerda que lo miró",
    droppedCount: (count: number) =>
      count === 1 ? "1 ya no lo tiene delante" : `${count} ya no los tiene delante`,
    cancelled: "detenido",
    failed: {
      notFound: "no existe",
      outside: "lleva fuera del proyecto: no se ha leído",
      link: "es un enlace: no se sigue",
      hidden: "está oculto: no se ha leído",
      cloud: "solo está en la nube",
      wrongKind: "no es un archivo",
      tooBig: "pasa de 1 MB",
      notText: "no es texto",
      document: "es un documento: se lee, pero no se cambia",
      password: "tiene contraseña",
      tooOld: "es de un Word demasiado antiguo",
      damaged: "está dañado",
      noText: "no tiene nada escrito",
      noReader: "es una imagen, y a este Windows le falta su lector de texto",
      tooLong: "es demasiado grande",
      inUse: "lo está usando otro programa",
      denied: "Windows no deja leerlo",
      unreadable: "no se ha podido leer",
      badPath: "esa ruta no vale: no se ha leído",
      badArguments: "lo ha pedido mal",
      unknownTool: "eso no existe",
      repeated: "ya lo había pedido varias veces",
      exists: "ya existe",
      many: "ese texto está varias veces en el archivo",
      nowhere: "el texto que quería cambiar no está así en el archivo",
      same: "lo nuevo era igual que lo viejo",
      encoding: "lleva letras que ese archivo no puede guardar",
      cutShort: "no le cabía tanto de una vez",
      notSaved: "no se ha podido guardar la propuesta",
      stopped: "detenido",
      internal: "ha fallado",
    },
    failedOther: "no se ha podido",
  },
  stopped: {
    toolLimit: "Ha llegado al máximo de pasos y ha contestado con lo que sabía.",
    toolRepeat: "Pedía lo mismo una y otra vez. Se le ha parado y ha contestado con lo que sabía.",
    toolErrors:
      "Ha fallado cinco veces seguidas. Se le ha parado y ha contestado con lo que sabía.",
    toolRoom:
      "Lo que quería escribir no le cabe a este modelo. Pídeselo por partes, o dale más sitio en Motores.",
    toolDenied:
      "Has dicho que no dos veces: ya no ha podido pedir nada más y ha contestado con lo que sabía.",
  },

  /* Los cambios que propone */
  changes: {
    label: "Cambios propuestos",
    summary: (total: number, waiting: number) =>
      waiting === 0
        ? `${total} archivos, ya decididos`
        : waiting === total
          ? `Propone cambios en ${total} archivos`
          : `Propone cambios en ${total} archivos. Te ${waiting === 1 ? "queda 1" : `quedan ${waiting}`} por decidir`,
    applyAll: (count: number) => `Aplicar los ${count}`,
    undoAll: (count: number) => `Deshacer los ${count}`,
    unpackAll: "Guardar y aplicar todo…",
    untested: "Estos cambios están sin probar.",
    note: "Nada se escribe en tu carpeta hasta que pulsas «Aplicar». Después se puede deshacer. Para que los guarde sin preguntar, mira los permisos, debajo de donde escribes.",
    willWrite:
      "Al acabar se guardan en tu carpeta, porque en este proyecto puede escribir sin preguntar.",
    notWritten:
      "Estos no se han guardado solos: aún no se lo habías permitido, la respuesta no llegó al final, lo último que ejecutó falló o el archivo no lo permite. Decides tú.",
    zipNote:
      "Un .zip no se toca. Al aplicar el primer cambio, eliges una carpeta vacía: ForJalAI guarda ahí el proyecto entero y sigues con ella.",
    changeIn: (path: string) => `Cambio en ${path}`,
    linesOf: (path: string) => `Líneas que cambian en ${path}`,
    newFile: "archivo nuevo",
    show: "Ver las líneas",
    hide: "Ocultar las líneas",
    showAll: (rows: string) => `Ver las ${rows} líneas`,
    showLess: "Ver menos",
    noNewline: "(sin salto de línea al final)",
    apply: "Aplicar",
    applyIn: (path: string) => `Aplicar el cambio en ${path}`,
    reject: "No",
    rejectIn: (path: string) => `No aplicar el cambio en ${path}`,
    undo: "Deshacer",
    undoIn: (path: string) => `Deshacer el cambio en ${path}`,
    applied: "Aplicado",
    rejected: "No aplicado",
    undone: "Deshecho",
    waitAnswer: "Espera a que termine la respuesta",
    moved:
      "El archivo ha cambiado desde que lo leyó el modelo. Esto es lo que cambiaría ahora: míralo antes de aplicarlo.",
    unpack: "Guardar y aplicar…",
    unpackIn: (path: string) => `Guardar el proyecto en una carpeta y aplicar el cambio en ${path}`,
    unpackTitle: "Elige una carpeta vacía para el proyecto",
    saveCopy: "Guardar en otro sitio lo que había antes…",
    saveCopyTitle: "Guardar lo que había antes del cambio",
    copySaved: (name: string) => `Guardado como ${name}.`,
    writing: "Escribiendo un cambio…",
    writingIn: (path: string) => `Escribiendo ${path}`,
    lines: (count: number, text: string) => (count === 1 ? "1 línea" : `${text} líneas`),
    proposedMark: "El modelo propone cambiarlo",
    appliedMark: "Cambiado en esta conversación",
  },

  /* Lo que no se puede */
  noTools:
    "Este modelo no sabe pedir archivos, así que no puede leer ni cambiar el proyecto. Prueba con otro.",
  unknownTools:
    "Este motor no dice si su modelo sabe pedir archivos, y sin eso no se puede programar. Prueba a actualizar el motor, o elige otro modelo.",
  chooseModel: "Elegir otro modelo",

  /* Poco sitio */
  small: (lines: string) =>
    `A este modelo le caben unas ${lines} líneas de código a la vez, contando la conversación. Puedes preguntar igual, pero en un proyecto mediano se le olvidará lo primero que lea.`,
  smallTechnical: (tokens: string) =>
    `El contexto de este perfil es de ${tokens} tokens: poco para programar.`,
  measure: "Ver cuánto le cabe",
  measureHint: "Para el modelo unos segundos.",
  measuring: "Calculando cuánto le cabe…",
  larger: (times: string) => `Se le puede dar ${times} veces más sitio.`,
  largerTechnical: (tokens: string) => `Caben ${tokens} tokens de contexto.`,
  eightBits:
    "Para que quepa, la conversación se guardará con menos detalle (en 8 bits). No se sabe si así contesta peor.",
  apply: "Dárselo y volver a cargar",
  applyEightBits: "Dárselo con 8 bits y volver a cargar",
  leave: "Dejarlo como estaba",
  profileChanged: "Has cambiado ese perfil después de calcularlo, así que no se ha tocado.",
  noLarger: "No cabe más en este equipo con este modelo.",
  reload: "Volver a cargar el modelo",
  measureFailed: (reason: string) => `No se ha podido calcular: ${reason}`,
  fourBits:
    "Este perfil guarda la conversación en 4 bits (q4_0). La documentación de llama.cpp avisa de que así el modelo maneja peor los archivos. Se cambia en Motores.",
  engines: "Ir a Motores",
};
