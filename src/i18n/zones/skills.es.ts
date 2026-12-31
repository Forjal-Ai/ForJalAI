/**
 * Habilidades (T9, fase 1). Español: la fuente. Sencillo sin jerga: una habilidad son
 * instrucciones para una tarea; «Skills» se dice una vez, que es como las llaman fuera.
 */

const files = (count: number) => (count === 1 ? "1 archivo" : `${count} archivos`);
const skills = (count: number) => (count === 1 ? "1 habilidad" : `${count} habilidades`);
const conversations = (count: number) =>
  count === 1 ? "1 conversación" : `${count} conversaciones`;
const projects = (count: number) => (count === 1 ? "1 proyecto" : `${count} proyectos`);

/** «2 conversaciones y 1 proyecto»; vacío si en ninguno. */
const places = (inChats: number, inProjects: number) =>
  [
    ...(inChats === 0 ? [] : [conversations(inChats)]),
    ...(inProjects === 0 ? [] : [projects(inProjects)]),
  ].join(" y ");

export const skillTexts = {
  title: "Habilidades",
  description:
    "Instrucciones que el modelo carga cuando una tarea las necesita. En otros programas se llaman Skills.",
  desktopOnly: "Esta página solo funciona en la app de escritorio.",
  loading: "Mirando tus habilidades…",
  loadFailed: "No se han podido leer tus habilidades",
  note: "Una habilidad guía al modelo, pero no le da ningún permiso. Se enciende en cada conversación, desde el cuadro de escribir.",
  noPermission: "Una habilidad guía al modelo, pero no le da ningún permiso.",

  /* Sin ninguna */
  emptyTitle: "Enseña a tus modelos cómo te gusta que se hagan las cosas",
  emptyText:
    "Un acta con tu formato, un presupuesto con tus tarifas, un correo con tu tono. Lo escribes una vez, y el modelo lo lee cuando toca.",
  emptyExample: "Empezar con un ejemplo",

  /* Añadir */
  add: "Añadir",
  addFolder: "Desde una carpeta…",
  addZip: "Desde un .zip…",
  addKnown: "Las de otros programas",
  addKnownHint: "Las que haya en tu carpeta de usuario, como las de .agents/skills",
  looking: "Buscando…",
  dialog: {
    folder: "Elige la carpeta de la habilidad",
    zip: "Elige el .zip de la habilidad",
  },
  foundNone:
    "Ahí no hay ninguna habilidad. Tiene que haber un archivo que se llame SKILL.md.",
  knownNone:
    "No hay ninguna en las carpetas donde las guardan otros programas (como .agents/skills).",
  foundTitle: (count: number) => `Hay ${skills(count)}`,
  foundText: "Mira cada una antes de añadirla.",
  foundKnown: "Ya la tienes",
  look: "Verla",
  lookAt: (name: string) => `Ver «${name}»`,
  back: "Volver",
  addTitle: (name: string) => `Añadir «${name}»`,
  replaceTitle: (name: string) => `Cambiar «${name}» por esta`,
  replaces:
    "Ya tienes una con este nombre. Esta la sustituye, y sigue encendida donde lo estuviera.",
  replace: "Sustituir la mía",
  from: (place: string) => `De ${place}`,
  added: (name: string) => `«${name}» añadida. Enciéndela desde el cuadro de escribir.`,
  saved: (name: string) => `«${name}» guardada.`,
  updated: (name: string) => `«${name}» actualizada.`,
  kept: (name: string) => `Te quedas con tu «${name}». Si vuelve a cambiar, se dirá.`,
  removed: (name: string) => `«${name}» quitada.`,

  /* La lista */
  written: "Escrita aquí",
  runsTag: "Trae programas: no se ejecutan",
  changedTag: "El original ha cambiado",
  touchedTag: "Apagada: la han cambiado desde fuera",
  origin: (place: string, count: number) => `De ${place} · ${files(count)}`,
  goneOrigin: (place: string, count: number) =>
    `De ${place}, que ya no está ahí · ${files(count)}`,
  ownFiles: (count: number) => files(count),
  onIn: (inChats: number, inProjects: number) => `encendida en ${places(inChats, inProjects)}`,
  seeChanges: "Ver qué cambia",
  seeChangesOf: (name: string) => `Ver qué cambia en «${name}»`,
  seeTouched: "Mirarla",
  seeTouchedOf: (name: string) => `Mirarla: «${name}»`,
  view: "Ver",
  viewOf: (name: string) => `Ver «${name}»`,
  more: (name: string) => `Más acciones para «${name}»`,
  edit: "Cambiarla",
  remove: "Quitar",
  removeOf: (name: string) => `Quitar «${name}»`,
  removeAsk: (name: string, inChats: number, inProjects: number, written: boolean) =>
    `¿Quitar «${name}»? ${
      inChats + inProjects === 0
        ? "No está encendida en ningún sitio."
        : `Está encendida en ${places(inChats, inProjects)}: ahí se apagará.`
    } ${
      written ? "Se escribió aquí: no queda otra copia." : "La original no se toca."
    }`,

  /* Mirar una */
  whatModelReads: "Lo que leerá el modelo",
  filesTab: (count: number) => `Archivos (${count})`,
  needs: (what: string) => `Dice que necesita: ${what}`,
  warnings: {
    runs: "Trae programas, o pide ejecutar alguno. ForJalAI no los ejecuta: el modelo te dirá qué parte no se puede hacer aquí.",
    asksTools: "Pide permiso para usar herramientas de otros programas. Aquí no le sirve de nada.",
    invisible:
      "Lleva caracteres que no se ven y que pueden esconder órdenes. Abajo están marcados: desconfía si no sabes por qué están.",
    renamed: "Su nombre no valía para llamarla y se le ha puesto otro parecido.",
    longDescription: "Dice en más de 1.024 letras cuándo usarla: el modelo verá solo el principio.",
    leftOut: (count: number) =>
      count === 1
        ? "Había 1 archivo oculto (claves, contraseñas, copias de git…): no se copia."
        : `Había ${count} archivos ocultos (claves, contraseñas, copias de git…): no se copian.`,
    long: "Es muy larga: a un modelo con poco sitio puede no caberle.",
  },
  hiddenChar: (code: string) => `Carácter que no se ve: ${code}`,
  touchedNote:
    "Alguien ha cambiado sus archivos por fuera de ForJalAI y se ha apagado. Esto es lo que dice ahora. Si te parece bien, vuelve a encenderse donde estaba.",
  accept: "Darla por buena",
  noText: "No es texto: aquí no se enseña.",
  textCut: "Es más largo: aquí solo se ve el principio.",

  /* Lo que ha cambiado */
  changedTitle: (name: string) => `«${name}» ha cambiado`,
  changedText: "ForJalAI sigue usando su copia hasta que decidas.",
  changedSame: "Ahora mismo es igual que la tuya.",
  keepMine: "Dejar la mía",
  update: "Actualizar",
  fileAdded: "archivo nuevo",
  fileRemoved: "ya no está",
  binaryChanged: "Ha cambiado, y no es texto: aquí no se enseña.",

  /* Escribir una */
  write: "Escribir una",
  writeTitle: "Escribir una habilidad",
  editTitle: (name: string) => `Cambiar «${name}»`,
  example: "Empezar con un ejemplo",
  name: "Nombre",
  nameHint: "Minúsculas, números y guiones. Así la llamas: /nombre",
  nameFixed: "El nombre no se cambia: con otro sería otra habilidad.",
  when: "Cuándo usarla",
  whenHint: (used: string, max: string) =>
    `Es lo único que el modelo ve hasta que la carga: di qué hace y en qué casos. ${used} de ${max}.`,
  body: "Instrucciones",
  bodyHint: "Escríbelo como se lo explicarías a alguien que lo hace por primera vez.",
  fits: (model: string) => `Cabe de sobra en ${model}.`,
  fitsTight: (model: string, percent: string) =>
    `Ocupa el ${percent} % de lo que le cabe a ${model}: quedará menos sitio para hablar.`,
  fitsNot: (model: string) => `Es demasiado larga para ${model}: no podrá cargarla.`,
  tokens: (count: string) => `Unos ${count} tokens.`,
  save: "Guardar",
  saving: "Guardando…",
  discardAsk: "¿Tirar lo que has escrito?",
  keepWriting: "Seguir escribiendo",
  discard: "Tirarlo",
  missing: "Faltan el nombre, cuándo usarla o las instrucciones.",
  sample: {
    name: "acta-reunion",
    description:
      "Redacta el acta de una reunión a partir de notas sueltas. Úsala cuando pidan un acta o un resumen de una reunión.",
    body: `# Acta de reunión

1. Empieza con «ACTA» y los asistentes, separados por comas.
2. Una línea por acuerdo, que empiece por el nombre de quien se encarga, en mayúsculas.
3. Si un acuerdo no tiene fecha, escribe «sin fecha». No la inventes.
4. Si falta algo importante, pregúntalo al final en una sola línea.

## Ejemplo

ACTA
Asistentes: Ana, Luis

LUIS: enviar el presupuesto, antes del 14
ANA: reservar la sala, sin fecha`,
  },

  /* En el cuadro de escribir */
  picker: {
    none: "Habilidades",
    count: (count: number) => skills(count),
    label: (count: number) =>
      count === 0 ? "Habilidades: ninguna encendida" : `Habilidades: ${count} encendidas`,
    inChat: "Habilidades de esta conversación",
    inProject: "Habilidades de este proyecto",
    hint: "El modelo carga la que haga falta. Con «Usar», la cargas tú.",
    hintManual: "Este modelo no sabe cargarlas por su cuenta: pulsa «Usar» en la que quieras.",
    untested: "Con este motor no se ha podido probar.",
    asksInProject:
      "En un proyecto, ForJalAI pregunta antes al modelo cuál toca: cada respuesta tarda unos segundos más.",
    many: (count: number) =>
      `Con más de ${count} encendidas, ForJalAI pregunta antes al modelo cuál toca: cada respuesta tarda algo más.`,
    empty:
      "Todavía no tienes ninguna. Son instrucciones para una tarea: un acta con tu formato, un presupuesto con tus tarifas…",
    emptyAction: "Añadir o escribir una",
    loadedTag: "cargada",
    loadedHint: "Ya la tiene delante, y sigue valiendo en toda la conversación",
    use: "Usar",
    useOf: (name: string) => `Usar «${name}» en la próxima pregunta`,
    called: "en esta pregunta",
    toggle: (name: string) => `Encender «${name}»`,
    manage: "Gestionar habilidades",
    touched: "La han cambiado desde fuera: está apagada.",
    lookTouched: "Mirarla",
    fromProject: "Las que trae el proyecto",
    fromProjectHint: "Las ha escrito quien hizo el proyecto. Míralas antes de encenderlas.",
    projectChanged: "Ha cambiado: se ha apagado.",
    lookFirst: "Mirarla y encenderla",
    turnOn: "Encenderla",
    turnOnUse: "Encenderla y usarla",
    failed: (reason: string) => `No se ha podido cambiar: ${reason}`,
    chips: "Habilidades para esta pregunta",
    drop: (name: string) => `No usar «${name}» en esta pregunta`,
    placeholder: (name: string) => `Di qué quieres que haga con «${name}»`,
    slash: "Habilidades que puedes usar",
    slashOff: "apagada: se encenderá",
  },

  /* Lo que se ve en la respuesta */
  steps: {
    loadedCount: (count: number) => `Ha cargado ${skills(count)}`,
    usedCount: (count: number) => `Con ${skills(count)}`,
    loading: (name: string) => `Cargando «${name}»`,
    loaded: (name: string) => `Ha cargado «${name}»`,
    called: (name: string) => `Le has dado «${name}»`,
    reading: (path: string, name: string) => `Leyendo ${path}, de «${name}»`,
    read: (path: string, name: string) => `Ha leído ${path}, de «${name}»`,
    failed: {
      noRoom: "no le cabe a este modelo",
      unknownSkill: "no está encendida",
      notLoaded: "no la había cargado",
      notFound: "no es un archivo suyo",
      changed: "ha cambiado por fuera: no se ha leído",
      notText: "no es texto",
    },
    quoted: (name: string) => `«${name}»`,
    and: " y ",
    nothingRuns: (names: string, count: number) =>
      `${names} ${count === 1 ? "pide" : "piden"} ejecutar un programa y ForJalAI no lo ha hecho. Si la respuesta da su resultado, es inventado.`,
  },
};
