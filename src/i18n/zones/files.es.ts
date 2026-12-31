/** Archivos adjuntos que lee ForJalAI: PDF, Word, Excel, PowerPoint, CSV y ZIP (T13). */
export const files = {
  attach: "Adjuntar archivos",
  attachTitle:
    "Adjuntar archivos: PDF, Word, Excel, PowerPoint, CSV, ZIP, imágenes, textos y código. Una captura se puede pegar con Ctrl+V.",
  dropHint: "Suelta aquí para adjuntar archivos",
  /** Al empezar una conversación. */
  ask: "Pregunta por un PDF, un Excel, una imagen…",
  pages: (count: number, text: string) => (count === 1 ? "1 página" : `${text} páginas`),
  slides: (count: number, text: string) => (count === 1 ? "1 diapositiva" : `${text} diapositivas`),
  rows: (count: number, text: string) => (count === 1 ? "1 fila" : `${text} filas`),
  sheets: (count: number, text: string) => (count === 1 ? "1 hoja" : `${text} hojas`),
  files: (count: number, text: string) => (count === 1 ? "1 archivo" : `${text} archivos`),
  reading: "Leyendo…",
  readingOf: (now: string, total: string) => `Leyendo ${now} de ${total}…`,
  /** Al pulsar la ficha. */
  open: (name: string) => `Ver lo que se ha leído de ${name}`,
  stop: (name: string) => `Dejar de leer ${name}`,
  waiting: "Se enviará en cuanto acabe de leer los archivos.",
  // Lo que hay que saber antes de fiarse
  scanned: "Leído de una imagen: puede haber alguna palabra o alguna cifra mal leída.",
  unread: (count: number, text: string) =>
    count === 1
      ? "En 1 página hay una imagen que no se ha podido leer."
      : `En ${text} páginas hay una imagen que no se ha podido leer.`,
  cut: "Es muy largo y falta el final.",
  skipped: (count: number, names: string) =>
    count === 1 ? `No se ha leído ${names}.` : `No se han leído ${count} archivos: ${names}`,
  moreSkipped: (count: string) => `Y otros ${count} sin leer.`,
  // Lo que no se llega a leer
  tooBig: (name: string, max: string) =>
    `«${name}» pasa de ${max}. Adjunta solo la parte que necesites.`,
  tooMany: (max: string) => `Caben ${max} archivos en una pregunta.`,
  noTools:
    "Este modelo no sabe buscar en los archivos: de lo que has adjuntado solo leerá el principio.",
  otherModel: "Elegir otro modelo",
  // Imágenes
  picture: {
    /** Cómo se llama una que se pega. */
    pasted: "captura",
    sent: "Imágenes de la pregunta",
    open: (name: string) => `Ver ${name} en grande`,
    gone: (name: string) => `${name} ya no está`,
    /** Junto a un modelo, en la lista. */
    sees: "Ve imágenes",
    seesLarge: "Ve imágenes; falla con la letra pequeña",
    // Si el modelo no puede verla
    missing: (model: string, size: string) =>
      `Para ver imágenes, a ${model} le falta un archivo de ${size}.`,
    waitDownload: "Hay otra descarga en marcha. Cuando acabe, podrás bajar lo que le falta para ver.",
    download: "Descargar",
    downloading: (done: string, total: string) => `Descargando: ${done} de ${total}.`,
    thenSend: "Tu pregunta sale sola al acabar.",
    meanwhile: "Mientras, puedes escribir la pregunta.",
    blind: (model: string) => `${model} solo lee texto.`,
    otherSees: (model: string, several: boolean) =>
      `${model} sí puede ver ${several ? "las imágenes" : "la imagen"}.`,
    otherWouldSee: (model: string, size: string) =>
      `${model} sí puede, si le bajas un archivo de ${size}.`,
    askOther: (model: string) => `Preguntar a ${model}`,
    letters: "Leer solo el texto",
    lettersHint: "Windows lee lo que haya escrito en la imagen, y el modelo recibe ese texto",
    failed: (model: string, several: boolean) =>
      `${model} no puede ver ${several ? "las imágenes" : "la imagen"} ahora mismo.`,
    /** Debajo del cuadro, mientras se carga. */
    opening: "El modelo se está cargando para poder ver. Puedes enviar ya: el mensaje saldrá solo.",
    queued: "En cuanto el modelo pueda ver, el mensaje saldrá solo.",
    unknown: (name: string) =>
      `«${name}» no se puede abrir como imagen. Ábrela con otro programa y guárdala como JPG o PNG.`,
    heic: (name: string) =>
      `«${name}» es una foto HEIC, de un iPhone, y no se puede abrir. Ábrela con Fotos de Windows y guárdala como JPG.`,
  },
  // La ventana con lo leído
  view: {
    title: (name: string) => `Lo leído de ${name}`,
    about: "Esto es lo que puede leer el modelo. El archivo no se guarda.",
    close: "Cerrar",
    page: (number: string) => `Página ${number}`,
    slide: (number: string) => `Diapositiva ${number}`,
    line: (number: string) => `Desde la línea ${number}`,
    documents: "Archivos que lleva dentro",
    empty: "En esta página no hay nada escrito.",
    firstRows: (shown: string, total: string) => `Las primeras ${shown} filas de ${total}`,
    more: "Es muy largo: aquí no se enseña entero.",
    loading: "Abriendo…",
    gone: "Lo que se leyó de este archivo ya no está.",
    failed: "No se ha podido abrir lo leído.",
  },
  // Lo que hace el modelo con ellos
  steps: {
    allFiles: "los archivos",
    searching: (what: string, place: string) => `Buscando «${what}» en ${place}`,
    searched: (what: string, place: string, count: string) =>
      `Ha buscado «${what}» en ${place} · ${count}`,
    found: (count: number, text: string) =>
      count === 0 ? "no sale" : count === 1 ? "sale en 1 sitio" : `sale en ${text} sitios`,
    opening: (name: string) => `Leyendo ${name}`,
    opened: {
      page: (name: string, from: string, to: string) =>
        from === to
          ? `Ha leído la página ${from} de ${name}`
          : `Ha leído ${name}, páginas ${from} a ${to}`,
      slide: (name: string, from: string, to: string) =>
        from === to
          ? `Ha leído la diapositiva ${from} de ${name}`
          : `Ha leído ${name}, diapositivas ${from} a ${to}`,
      part: (name: string, from: string, to: string) =>
        from === to
          ? `Ha leído la parte ${from} de ${name}`
          : `Ha leído ${name}, partes ${from} a ${to}`,
    },
    counting: "Haciendo una cuenta en la tabla",
    counted: "Ha hecho una cuenta en la tabla",
    looked: (what: string, steps: number) =>
      `Ha mirado ${what} en ${steps === 1 ? "1 paso" : `${steps} pasos`}`,
    counts: (count: number) => (count === 1 ? "Ha hecho 1 cuenta" : `Ha hecho ${count} cuentas`),
    failed: {
      notFound: "no hay ningún archivo con ese nombre",
      badQuery: "no estaba bien escrita",
      tooSlow: "era demasiado pesada",
    },
  },
};

export type FilesMessages = typeof files;
