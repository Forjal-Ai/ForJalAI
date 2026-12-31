/**
 * Aplicaciones (T9, fase 2). Español: la fuente. Sencillo sin jerga: son programas de este
 * equipo que el modelo puede usar; «servidores MCP» se dice una vez, que es como los
 * llaman fuera.
 */

const tools = (count: number) => (count === 1 ? "1 herramienta" : `${count} herramientas`);
const conversations = (count: number) =>
  count === 1 ? "1 conversación" : `${count} conversaciones`;

export const appTexts = {
  tab: "Aplicaciones",
  description:
    "Programas de este equipo que el modelo puede usar, siempre con tu permiso. En otros sitios se llaman servidores MCP.",
  loading: "Mirando tus aplicaciones…",
  loadFailed: "No se han podido leer tus aplicaciones",
  note: "Una aplicación no hace nada hasta que la enciendes en una conversación, y cada vez que el modelo quiere usarla te lo pregunta.",
  switchAll: "Dejar usar aplicaciones",
  switchAllHint: "Si lo apagas, se cierran todas y ninguna arranca, en ninguna conversación.",
  allOff: "Están apagadas: ninguna arranca, en ninguna conversación.",

  /* Las que ForJalAI ofrece ya preparadas */
  ready: {
    documents: { name: "Documentos", what: "Lee PDF, Word, Excel y PowerPoint." },
    internet: { name: "Internet", what: "Busca y lee páginas web." },
    context7: {
      name: "Context7",
      what: "Trae la documentación al día de lenguajes y bibliotecas de programación.",
    },
  },

  /* Sin ninguna */
  emptyTitle: "Da a tus modelos con qué trabajar",
  emptyText:
    "Leer un contrato en PDF, buscar en Internet, consultar la documentación al día. Cada aplicación va encerrada: solo llega a lo que tú le des.",
  emptyList: "Preparadas y probadas",

  /* Añadir */
  add: "Añadir",
  addOf: (name: string) => `Añadir «${name}»`,
  paste: "Pegar la de otro programa…",
  pasteHint: "El texto de sus instrucciones, o la orden que empieza por npx o uvx",
  write: "Escribirla a mano…",
  writeHint: "Un programa que ya tienes, y con qué datos arranca",
  later: "Seguir luego",
  added: (name: string) => `«${name}» lista. Enciéndela desde el cuadro de escribir.`,
  saved: (name: string) => `«${name}» guardada.`,
  removed: (name: string) => `«${name}» quitada.`,
  refused: "No se ha arrancado: has dicho que no.",

  /* Antes de bajar nada */
  from: {
    npm: (what: string) => `${what} en npm`,
    pyPi: (what: string) => `${what} en PyPI`,
    here: "Ya estaba en este equipo",
  },
  publishedBy: (name: string) => `lo publica ${name}`,
  licence: (name: string) => `licencia ${name}`,
  noLicence: "sin licencia declarada",
  size: (amount: string) => `${amount} en el disco`,
  missing: {
    node: (amount: string) =>
      `Además se baja Node, que es lo que la hace funcionar: ${amount}, de nodejs.org. Solo la primera vez.`,
    python: (amount: string) =>
      `Además se baja Python, que es lo que la hace funcionar: ${amount}, de github.com. Solo la primera vez.`,
  },
  whereTo: "Se guarda en la carpeta de ForJalAI y se borra al quitarla.",
  download: "Descargarla",
  unknown:
    "ForJalAI no la conoce. Comprueba que el nombre del paquete es exactamente el de sus instrucciones: hay imitaciones.",
  retired: "Su autor pide que no se use más.",
  looking: "Mirando su página…",

  /* Pegar */
  pasteTitle: "Pegar la de otro programa",
  pasteText:
    "Pega lo que digan sus instrucciones: el trozo que empieza por «mcpServers», o la orden que empieza por npx o uvx. Aquí no se ejecuta nada.",
  pasteLabel: "Su configuración",
  pasteKeys: "Una clave que vaya en «env» se guarda cifrada y no vuelve a enseñarse. En los argumentos se queda a la vista.",
  read: "Leerlo",
  reading: "Leyendo…",
  foundTitle: (count: number) =>
    count === 1 ? "Hay 1 aplicación" : `Hay ${count} aplicaciones`,
  foundText: "Se añaden de una en una.",
  back: "Volver",

  /* A mano, y los datos que faltan */
  writeTitle: "Escribirla a mano",
  name: "Nombre",
  nameHint: "Así la verás en el chat.",
  program: "Programa",
  programHint: "Su nombre, o la ruta entera del .exe.",
  args: "Con qué datos arranca",
  argsHint: "Uno por línea, sin comillas.",
  argsNone: "Sin ninguno.",
  blanks: "Falta por rellenar",
  blankOf: (text: string) => `Dato por rellenar: ${text}`,
  blankHint: "Su autor dejó estos huecos para que los pongas tú.",
  variables: "Claves y ajustes que necesita",
  variablesHint: "Solo los nombres, uno por línea. Los valores se piden después.",
  next: "Seguir",
  missingData: "Faltan el nombre o el programa.",

  /* Qué puede tocar */
  addTitle: (name: string) => `Añadir «${name}»`,
  adjustTitle: (name: string) => `Ajustar «${name}»`,
  stepAccess: "Paso 1 de 2: qué puede tocar",
  stepTools: "Paso 2 de 2: qué puede pedirle el modelo",
  accessLabel: "Qué puede tocar",
  toolsLabel: "Qué puede pedirle el modelo",
  caged: "Encerrada",
  recommended: "Recomendado",
  cagedText:
    "Windows solo le deja ver lo que elijas aquí: ni tus otros archivos, ni tu pantalla, ni lo que copias. Lo que ella abra va igual de encerrado.",
  loose: "Sin encerrar",
  looseText:
    "Puede leer y cambiar todo lo tuyo y usar Internet. Solo para las que no funcionan de otra forma.",
  folders: "Carpetas",
  noFolders: "No ve ninguna.",
  addFolder: "Añadir carpeta…",
  folderDialog: "Elige una carpeta para la aplicación",
  folderAccess: (path: string) => `Qué puede hacer en ${path}`,
  access: { read: "Solo leer", change: "Leer y cambiar" },
  dropFolder: (path: string) => `Quitarle ${path}`,
  internet: "Internet",
  internetOn: "Sí. Llega también a los aparatos de tu red de casa.",
  internetOff: "No. Windows se lo impide.",
  keys: "Claves",
  noKeys: "No pide ninguna.",
  keyLabel: (name: string) => `Valor de ${name}`,
  keySaved: "Guardada, cifrada",
  keyMissing: "Sin poner",
  keyChange: "Cambiarla",
  keySave: "Guardar",
  keyDrop: "Borrarla",
  keyHint: "Se guarda cifrada con Windows y no se vuelve a enseñar.",
  startLabel: "Cómo arranca",
  startSave: "Guardar",
  changed: "Ha cambiado cómo arranca: hay que confirmarlo otra vez para poder usarla.",
  notYet: "Arráncala una vez para ver qué sabe hacer. Windows te enseñará antes la orden entera.",
  start: "Arrancarla y ver qué sabe hacer…",
  lookAgain: "Volver a mirar qué sabe hacer",
  starting: "Arrancándola… La primera vez puede tardar un poco.",

  /* Qué puede pedirle el modelo */
  toolsNote: "Lo que dice de cada herramienta lo ha escrito la aplicación, no ForJalAI.",
  noTools: "No tiene ninguna herramienta que un modelo pueda usar.",
  all: "Todas",
  none: "Ninguna",
  saysReadOnly: "dice que solo lee",
  readMore: "Leer entero",
  inputs: "Ver los datos que pide",
  inputsHide: "Ocultar los datos que pide",
  readLess: "Leer menos",
  toolGone: "Ya no la tiene.",
  toolChanged: "Ha cambiado: esto es lo que dice ahora",
  tokens: (count: string) => `${count} tokens`,
  about: (count: string) => `unos ${count} tokens`,
  picked: (chosen: number, total: number) => `Elegidas ${chosen} de ${total}`,
  pickedTokens: (used: string, room: string, model: string) =>
    `ocupan ${used} de los ${room} tokens que le caben a ${model}`,
  pickedAbout: (used: string) => `ocupan unos ${used} tokens`,
  pickedShare: (percent: string, model: string) =>
    `ocupan el ${percent} % de lo que le cabe a ${model}`,
  tooMuch: (model: string) =>
    `Es mucho para ${model}: le quedará menos sitio para la conversación y elegirá peor. Deja solo las que vayas a usar.`,
  pickOne: "Elige al menos una: sin ninguna, el modelo no la puede usar.",
  save: "Guardar",
  accept: "Dar por bueno el cambio",

  /* La lista */
  running: (amount: string) => `en marcha · ${amount}`,
  seesNothing: "No ve tus archivos",
  seesOne: (name: string, access: string) => `${name}, ${access}`,
  seesMany: (count: number) => `${count} carpetas`,
  lower: { read: "solo leer", change: "leer y cambiar" },
  usesInternet: "Usa Internet",
  noInternet: "Sin Internet",
  seesAll: "Puede ver y cambiar todo lo tuyo",
  canInternet: "Puede usar Internet",
  toolsOf: (chosen: number, total: number) => `${chosen} de ${tools(total)}`,
  onIn: (count: number) => `encendida en ${conversations(count)}`,
  tags: {
    installing: "Instalándose",
    unfinished: "No se acabó de instalar",
    unconfirmed: "Falta confirmarla",
    noTools: "Falta elegir qué puede hacer",
    changed: "Una herramienta ha cambiado: apagada",
  },
  stages: {
    runtime: (done: string, total: string) => `Bajando lo que necesita: ${done} de ${total}`,
    package: (done: string, total: string) => `Bajándola: ${done} de ${total}`,
    preparing: "Preparándola…",
    installing: "Instalándola…",
  },
  stop: "Detener",
  adjust: "Ajustar",
  adjustOf: (name: string) => `Ajustar «${name}»`,
  goOn: "Seguir",
  goOnOf: (name: string) => `Seguir con «${name}»`,
  seeChanges: "Ver qué cambia",
  seeChangesOf: (name: string) => `Ver qué cambia en «${name}»`,
  retry: "Volver a intentarlo",
  retryOf: (name: string) => `Volver a instalar «${name}»`,
  stopOf: (name: string) => `Detener la instalación de «${name}»`,
  more: (name: string) => `Más acciones para «${name}»`,
  close: "Cerrarla",
  closeHint: "Se abre sola cuando haga falta",
  log: "Ver su registro",
  logTitle: (name: string) => `Lo último que ha escrito «${name}» en su registro`,
  logEmpty: "No ha escrito nada desde que arrancó.",
  remove: "Quitar",
  removeOf: (name: string) => `Quitar «${name}»`,
  removeAsk: (name: string, count: number, here: boolean) =>
    `¿Quitar «${name}»? ${
      count === 0
        ? "No está encendida en ninguna conversación."
        : `Está encendida en ${conversations(count)}: ahí se apagará.`
    } ${
      here
        ? "Se borran sus ajustes y sus claves; el programa sigue en tu equipo."
        : "Se borran sus archivos y sus claves."
    }`,

  /* En el cuadro de escribir */
  picker: {
    none: "Aplicaciones",
    count: (count: number) => (count === 1 ? "1 aplicación" : `${count} aplicaciones`),
    label: (count: number) =>
      count === 0 ? "Aplicaciones: ninguna encendida" : `Aplicaciones: ${count} encendidas`,
    inChat: "Aplicaciones de esta conversación",
    inProject: "Usar una aplicación",
    hint: "El modelo las usa si hacen falta, y te pide permiso. Con «Usar», empieza por esa.",
    hintProject:
      "Aquí van de una en una: pulsa «Usar» y el modelo empezará por ella en tu próxima pregunta. Con ellas siempre a mano miraba menos el código y encontraba menos fallos.",
    noTools: "Este modelo no sabe usar aplicaciones. Para usarlas, elige otro.",
    unknownTools: "Este motor no dice si su modelo sabe usar aplicaciones. Prueba a actualizarlo, o elige otro modelo.",
    off: "Las aplicaciones están apagadas.",
    turnOn: "Encenderlas",
    empty:
      "Todavía no tienes ninguna. Son programas que el modelo puede usar: leer un PDF, buscar en Internet…",
    emptyAction: "Añadir una",
    toggle: (name: string) => `Encender «${name}»`,
    use: "Usar",
    useOf: (name: string) => `Usar «${name}» en la próxima pregunta`,
    called: "en esta pregunta",
    look: "Mirarla",
    lookOf: (name: string) => `Mirar «${name}»`,
    states: {
      installing: "Se está instalando.",
      unfinished: "No se acabó de instalar.",
      unconfirmed: "Falta confirmarla.",
      noTools: "Falta elegir qué puede hacer.",
      changed: "Una herramienta ha cambiado: mírala.",
    },
    tokens: (count: string) => `ocupan unos ${count} tokens`,
    share: (percent: string) => `ocupan el ${percent} % de su sitio`,
    tooMuch: "Ocupan mucho sitio para este modelo: apaga las que no vayas a usar.",
    manage: "Gestionar aplicaciones",
    failed: (reason: string) => `No se ha podido cambiar: ${reason}`,
    chips: "Aplicación para esta pregunta",
    drop: (name: string) => `No usar «${name}» en esta pregunta`,
    placeholder: (name: string) => `Di qué quieres que haga con «${name}»`,
    slashTag: "aplicación",
  },

  /* Cuando el modelo quiere usar una */
  permission: {
    label: (name: string, tool: string) => `${name} quiere usar ${tool}`,
    wants: "quiere usar",
    once: "Permitir una vez",
    lasting: "En esta conversación",
    lastingHint: "No se vuelve a preguntar por esta herramienta en esta conversación, hasta que apagues la aplicación",
    no: "No",
    noData: "No se le envía ningún dato.",
    sent: "Lo que se le va a enviar",
    cagedReads: (what: string) => `Encerrada: ${what}`,
    onlyReads: (names: string) => `solo lee ${names}`,
    reads: (names: string) => `lee ${names}`,
    changes: (names: string) => `lee y cambia ${names}`,
    seesNothing: "no ve tus archivos",
    quoted: (name: string) => `«${name}»`,
    and: " y ",
    noInternet: "no tiene Internet",
    hasInternet: "usa Internet",
    loose: "Sin encerrar: puede ver y cambiar todo lo tuyo, y usar Internet.",
    waits: "No caduca: espera a que contestes.",
    leaves: "Esto puede salir del equipo. Mira lo que envía: por eso se pregunta cada vez.",
    leavesRead:
      "Esta conversación ya ha leído archivos o páginas, y esto puede salir del equipo. Mira lo que envía: por eso se pregunta cada vez.",
    failed: (reason: string) => `No se ha podido contestar: ${reason}`,
  },
  waiting: "Esperando tu permiso",
  waitingIn: (section: string) => `${section}: esperando tu permiso`,
  waitsInCoding: "El modelo espera tu permiso en Programar.",
  waitsInChat: "El modelo espera tu permiso en el Chat.",
  waitsInOther: "El modelo espera tu permiso en otra conversación.",
  goAnswer: "Ir a contestar",

  /* Lo que se ve en la respuesta */
  emptyValue: "(vacío)",
  steps: {
    used: (app: string, tool: string) => `${app} · ${tool}`,
    using: (app: string, tool: string) => `Usando ${app} · ${tool}`,
    waiting: (app: string, tool: string) => `${app} · ${tool}: esperando tu permiso`,
    notDone: (app: string, tool: string) => `No se ha hecho: ${app} · ${tool}`,
    quoted: (text: string) => `«${text}»`,
    decisions: {
      once: "permitido una vez",
      conversation: "permitido en esta conversación",
      before: "ya permitido en esta conversación",
    },
    sent: "Lo que se le envió",
    nothingSent: "No se le envió ningún dato.",
    read: "Lo que ha leído el modelo. No se guarda: solo se ve ahora.",
    readNothing: "No contestó nada.",
    notKept: "Lo que contestó no se guarda.",
    failed: {
      appOff: "las aplicaciones estaban apagadas",
      appNotReady: "no estaba lista: mírala en «Aplicaciones»",
      appChanged: "había cambiado desde que la miraste",
      appNotStarted: "no pudo arrancar",
      appSilent: "no contestó a tiempo",
      appDied: "se cerró a mitad",
      appTooLong: "contestó algo demasiado largo",
      appNonsense: "contestó algo que no se entiende",
      appAsks: "pedía más datos a mitad, y aquí no se le pueden dar",
      appFailed: "ha dicho que no puede",
    },
    usedNames: (names: string) => `Ha usado ${names}`,
    and: " y ",
    count: (count: number) => (count === 1 ? "1 paso" : `${count} pasos`),
    nothingDone: "No se ha hecho nada",
    saidNo: (count: number) =>
      count === 1 ? "dijiste que no a 1 llamada" : `dijiste que no a ${count} llamadas`,
  },
};
