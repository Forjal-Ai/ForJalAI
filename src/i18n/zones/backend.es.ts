/**
 * Textos que antes redactaba Rust (T3b, fase 4b; D6 A). Rust devuelve un
 * código estable con sus datos (`{ code, params }`) y aquí se redacta; las
 * cifras llegan como números y se escriben con `f` en el idioma de la
 * interfaz. Una entrada sin datos es un texto; con datos, una función.
 *
 * Los códigos y sus datos los publica Rust en el golden `ui_text_codes`: la
 * prueba de i18n exige que cada código esté aquí y en inglés y que cada
 * dato aparezca en el texto. 4b-1: recomendador («Empezar»); 4b-2:
 * asistentes de Basalt y Strata. La redacción es la misma que tenía Rust,
 * palabra por palabra. Un dato que es una lista de textos llega como
 * `string[]` ya redactada: cada entrada decide cómo unirla.
 */

/** Formatos de cifras que reciben las entradas (los da `uiText`). */
export interface BackendFormat {
  /** Entero con el separador del idioma. */
  int(value: number): string;
  /** Un decimal fijo («34,4» / «34.4»): gigabytes. */
  dec1(value: number): string;
  /** Hasta dos decimales, sin ceros de relleno: velocidades y tamaños. */
  num(value: number): string;
  /** Entero con separador de miles SIEMPRE («8.192» / «8,192»): tokens,
   *  celdas y bytes (el español no agrupa cuatro cifras por defecto). */
  count(value: number): string;
  /** Entero sin separadores: valores de configuración («2048») e índices. */
  raw(value: number): string;
  /** Bytes → GiB: sin decimales desde 10; si no, uno. */
  gib(bytes: number): string;
  /** Bytes → GiB con un decimal siempre. */
  gib1(bytes: number): string;
  /** Bytes por posición: entero, o dos decimales si tiene fracción. */
  bytes(value: number): string;
  /** Gigabytes decimales de Strata: entero, o un decimal. */
  gb(value: number): string;
  /** Un decimal fijo, sin agrupar y con los empates a par (lo que escribía
   *  Rust con `{:.1}`): «71,6» / «71.6». T3b 4b-3. */
  fixed1(value: number): string;
  /** Sin decimales, sin agrupar y con los empates a par (`{:.0}` de Rust). */
  fixed0(value: number): string;
  /** Hora de este equipo: «18:35» / «06:35 PM». */
  time(epochMs: number): string;
  /** Día y hora de este equipo. */
  dateTime(epochMs: number): string;
}

const respuestas = (n: number) => (n === 1 ? "respuesta" : "respuestas");

const published = (
  p: { tokensPerSecond: number; test: string; hardware: string },
  f: BackendFormat,
  tail: string,
) => `${f.num(p.tokensPerSecond)} tok/s (${p.test}; ${p.hardware}). No es una cifra para este equipo: ${tail}.`;

const NOT_APPLIED = {
  otherFamily: "tu tarjeta no es de la misma familia que la de la medición",
  notAllInCards: "en tu equipo no cabe entero en las tarjetas, como en la medición",
  fitIncomplete:
    "no se puede comprobar del todo que quepa entero en tus tarjetas: la memoria de la conversación no está documentada para este modelo",
};

// ── Frases compartidas de los asistentes (4b-2) ──
const tusTarjetas = (n: number, f: BackendFormat) =>
  n === 1 ? "tu tarjeta gráfica" : `tus ${f.raw(n)} tarjetas gráficas`;

const contextLargest = (
  p: { model: string; kv: string; maxContext: number },
  f: BackendFormat,
  split: string,
) =>
  `El mayor contexto redondo que cabe en el plan para ${p.model}: la caché KV «${p.kv}» se calcula POR POSICIÓN con la cifra documentada de la guía (convertida a su unidad correcta: celda × capas de atención + borrador documentado) × contexto (una petición a la vez), con las reservas documentadas restadas. El máximo de la familia es ${f.count(p.maxContext)} tokens.${split} ESTIMADO: ninguna cifra es una medida; el detalle de la fórmula (cuántos GB de conversación van a tarjetas y cuántos a RAM) está en el reparto de memoria.`;

const kvUnknown = (p: { kv: string; model: string; context: number }, f: BackendFormat) =>
  `La documentación no da una cifra de bytes por posición (token) del KV «${p.kv}» para ${p.model}: el contexto se queda en el valor por defecto documentado (${f.count(p.context)}).`;

const estimateByFile = (
  weights: string,
  p: { vramReserveMib: number; ramReserveMib: number },
  f: BackendFormat,
) =>
  `Estimación declarada: los pesos se aproximan al tamaño del archivo del modelo (${weights}), y se comparan contra la VRAM de las tarjetas elegidas más la RAM disponible, menos un margen de reservas (${f.raw(p.vramReserveMib)} MiB de VRAM + ${f.raw(p.ramReserveMib)} MiB de RAM). La caché KV crece con el contexto y su tamaño por token no está documentado para todos los modelos, así que no se incluye en la cifra (el contexto propuesto es el valor por defecto documentado y podrás subirlo en el modo avanzado).`;

const NO_CABE = "no cabe en el encaje normal documentado";
const SIN_UNIFICADA = "(este equipo no tiene memoria unificada: la alternativa documentada no aplica)";
const HIBRIDOS = "(los modos híbridos que documenta la fuente son decisión del setup de Strata)";

export interface ExpertsFit {
  expertsGb: number;
  headroomGb: number;
  neededGb: number;
  ramGb: number;
}
const expertsRule = (p: ExpertsFit, f: BackendFormat) =>
  `Regla documentada: RAM ≥ ${f.gb(p.expertsGb)} GB de expertos del shard 1 + ~${f.gb(p.headroomGb)} GB de margen = ${f.gb(p.neededGb)} GB; este equipo tiene ${f.gb(p.ramGb)} GB de RAM.`;

export interface RamGpuFit {
  ramNeededGb: number;
  gpuNeededGb: number;
  ramGb: number;
  vramGb: number;
}
const ramGpu = (p: RamGpuFit, f: BackendFormat) =>
  `Requiere ${f.gb(p.ramNeededGb)} GB de RAM y ${f.gb(p.gpuNeededGb)}+ GB de GPU (cifras documentadas); este equipo tiene ${f.gb(p.ramGb)} GB de RAM y ${f.gb(p.vramGb)} GB de VRAM dedicada`;

export interface RamOrUnified {
  ramNeededGb: number;
  unifiedNeededGb: number;
}
const ramOrUnified = (p: RamOrUnified, f: BackendFormat) =>
  `Requiere ${f.gb(p.ramNeededGb)} GB de RAM o ${f.gb(p.unifiedNeededGb)} GB de memoria unificada (cifras documentadas)`;

export const backend = {
  // Porqués (Sencillo).
  "recommender.reason.coding": "Su autor indica que sirve para programar.",
  "recommender.reason.codingProven": (p: { done: number; of: number }, f: BackendFormat) =>
    `Sabe programar: acabó bien ${f.count(p.done)} de ${f.count(p.of)} encargos de prueba de ForJalAI.`,
  "recommender.reason.codeSpecialist": "Está especializado en programar.",
  "recommender.reason.longDocuments": (p: { pages: number }, f: BackendFormat) =>
    `Puede leer documentos largos (hasta unas ${f.int(p.pages)} páginas).`,
  "recommender.reason.tools": "Puede usar herramientas y hacer tareas por pasos.",
  "recommender.reason.reasoning": "Está pensado para razonar paso a paso.",
  "recommender.reason.images": "Entiende imágenes: fotos, capturas de pantalla y papeles escaneados.",
  "recommender.reason.tableFromDisk":
    "Una parte del archivo (una tabla de consulta) se lee del disco a medida que hace falta: es su forma normal de funcionar, según su documentación, y no ocupa memoria de las tarjetas ni del equipo.",
  "recommender.reason.downloaded": "Ya está descargado en este equipo.",
  "recommender.reason.downloadSize": (p: { gb: number }, f: BackendFormat) =>
    `Hay que descargar unos ${f.dec1(p.gb)} GB.`,
  "recommender.reason.engineInstalled": (p: { engine: string }) => `${p.engine} ya está instalado.`,
  "recommender.reason.engineForCard": (p: { engine: string }) =>
    `${p.engine} está hecho solo para el tipo de tarjeta gráfica que tienes.`,
  "recommender.reason.topPublished": "Según su autor, es de los más rápidos en tarjetas como la tuya.",

  // Rapidez en llano.
  "recommender.speed.measured": (p: { tokensPerSecond: number; answers: number }, f: BackendFormat) =>
    `En tu equipo ha respondido a unos ${f.int(p.tokensPerSecond)} tokens por segundo (un token es un trozo de palabra), según tus últimas ${f.int(p.answers)} ${respuestas(p.answers)}.`,
  "recommender.speed.allInCards": "Cabe entero en tus tarjetas gráficas: lo más rápido.",
  "recommender.speed.cardsAndRam": "Usa tus tarjetas gráficas y la memoria del equipo.",
  "recommender.speed.mostlyRam": "Funciona sobre todo con la memoria del equipo: más lento.",
  "recommender.speed.withDiskReads": "Necesita leer parte del modelo del disco: lo más lento.",

  // Memoria que usará (Basalt: estimación de la app; Strata: lo que pide su autor).
  "recommender.memory.cards": (p: { cardsGb: number }, f: BackendFormat) =>
    `unos ${f.dec1(p.cardsGb)} GB de tus tarjetas gráficas (estimación)`,
  "recommender.memory.cardsAndRam": (p: { cardsGb: number; ramGb: number }, f: BackendFormat) =>
    `unos ${f.dec1(p.cardsGb)} GB de tus tarjetas gráficas y ${f.dec1(p.ramGb)} GB de la memoria del equipo (estimación)`,
  "recommender.memory.ram": (p: { ramGb: number }, f: BackendFormat) =>
    `unos ${f.dec1(p.ramGb)} GB de la memoria del equipo (estimación)`,
  "recommender.memory.authorTotal": (p: { totalGb: number }, f: BackendFormat) =>
    `${f.gb(p.totalGb)} GB entre tarjetas gráficas y memoria del equipo, según su autor`,
  "recommender.memory.authorRam": (p: { ramGb: number }, f: BackendFormat) =>
    `${f.gb(p.ramGb)} GB de la memoria del equipo, según su autor`,
  "recommender.memory.authorCards": (p: { cardsGb: number }, f: BackendFormat) =>
    `${f.gb(p.cardsGb)} GB de tus tarjetas gráficas, según su autor`,
  "recommender.memory.authorCardsAndRam": (p: { cardsGb: number; ramGb: number }, f: BackendFormat) =>
    `${f.gb(p.cardsGb)} GB de tus tarjetas gráficas y ${f.gb(p.ramGb)} GB de la memoria del equipo, según su autor`,

  // Avisos.
  "recommender.caution.codingNoData": "Su ficha no dice expresamente que sirva para programar.",
  /** `better`: los que mejor lo hacen, separados por « / ». */
  "recommender.caution.codingProven": (p: { done: number; of: number; better: string }, f: BackendFormat) =>
    `Para programar, mejor ${p.better.replace(" / ", " o ")}: este acabó bien ${f.count(p.done)} de ${f.count(p.of)} encargos de prueba de ForJalAI.`,
  "recommender.caution.spanishProven": (p: { done: number; of: number }, f: BackendFormat) =>
    `En español se equivoca más que otros: acertó ${f.count(p.done)} de ${f.count(p.of)} preguntas de prueba.`,
  "recommender.caution.slowHere": (p: { ramGb: number }, f: BackendFormat) =>
    `Aquí irá muy despacio: para escribir cada palabra tiene que leer ${f.gb(p.ramGb)} GB de la memoria del equipo.`,
  "recommender.caution.tightRam": (p: { leftGb: number }, f: BackendFormat) =>
    `Va a ir justo: cargado, quedarían libres ${f.gb(p.leftGb)} GB de memoria para todo lo demás.`,
  "recommender.caution.noImages": "En ForJalAI no puede ver imágenes.",
  "recommender.caution.noRoomForImages":
    "Ve imágenes, pero en este equipo no hay sitio para lo que necesita para verlas.",
  "recommender.caution.smallPrint": "La letra pequeña de una captura puede leerla mal.",
  "recommender.caution.imagesWithoutCard":
    "Sin una tarjeta gráfica, mirar cada imagen le llevará un rato: no se ha medido cuánto.",
  "recommender.caution.visionMissing": (p: { gb: number }, f: BackendFormat) =>
    `Para ver imágenes le faltan ${f.dec1(p.gb)} GB, que se descargan al empezar.`,
  "recommender.criterion.codingProven": "Encargos de Programar, probados por ForJalAI",
  "recommender.criterion.spanishProven": "Preguntas en español, probadas por ForJalAI",
  "recommender.value.proven": (p: { done: number; of: number }, f: BackendFormat) => `${f.count(p.done)} bien de ${f.count(p.of)}`,
  "recommender.criterion.triedSpeed": "Velocidad en el equipo de pruebas de ForJalAI",
  "recommender.value.triedSpeed": (p: { tokensPerSecond: number; place: string }, f: BackendFormat) =>
    `${f.gb(p.tokensPerSecond)} tokens por segundo ${p.place}. En el tuyo será otra`,
  "recommender.tried.inCard": "con el modelo entero en la tarjeta",
  "recommender.tried.shared": "repartido entre la tarjeta y la memoria del equipo",
  "recommender.tried.processor": "sin tarjeta, solo con el procesador",
  "recommender.source.triedSpeed":
    "Medido por ForJalAI: Ryzen 5 5600X con memoria DDR4-3200 y Radeon RX 6650 XT de 8 GB, con llama.cpp 1.2.0 (2026-12-26). Solo ordena entre sí los modelos que tienen esta cifra.",
  "recommender.source.proven":
    "Pruebas de ForJalAI con el mismo archivo que se descarga. No dependen del equipo.",
  "recommender.caution.mediumDocuments": "Admite documentos de tamaño medio, no muy largos.",
  "recommender.caution.contextNoData": "Su ficha no dice cuánto texto puede leer de una vez.",
  "recommender.caution.toolsNoData": "Su ficha no dice si puede usar herramientas.",
  "recommender.caution.reasoningNoData": "Su ficha no dice si está pensado para razonar paso a paso.",
  "recommender.caution.codeSpecialistOtherUses":
    "Está pensado para programar: en otros usos rinde menos.",
  "recommender.caution.earlierVersion":
    "Lo que tienes es una versión anterior de este archivo publicada por su autor; la app la usa tal cual.",
  "recommender.caution.ownLicence": (p: { licence: string }) =>
    `Tiene una licencia propia (${p.licence}): revísala antes de usarlo.`,
  "recommender.caution.conversationMemoryUndocumented":
    "La memoria que ocupa la conversación no está documentada para este modelo: la comprobación cubre solo el modelo.",

  "recommender.caution.partlyInRam":
    "No cabe entero en tu tarjeta gráfica: una parte irá en la memoria del equipo y contestará más despacio.",
  "recommender.caution.noCardMemory":
    "No se ha visto una tarjeta gráfica con memoria propia: contestará con el procesador y la memoria del equipo, más despacio.",
  "recommender.caution.lowRamCopy": (p: { gb: number }, f: BackendFormat) =>
    `En este equipo, al prepararlo se escribe además una copia de ${f.gb(p.gb)} GB en el disco.`,

  // Por qué no se recomienda.
  "recommender.exclusion.engineIncompatible": (p: { engine: string }) =>
    `${p.engine} no funciona en este equipo.`,
  "recommender.exclusion.engineUnverified": (p: { engine: string }) =>
    `No se ha podido comprobar si ${p.engine} funciona en este equipo.`,
  "recommender.exclusion.noCard": "Ninguna tarjeta gráfica de este equipo sirve para este motor.",
  "recommender.exclusion.cannotEstimate": "No se ha podido estimar si cabe en la memoria de este equipo.",
  "recommender.exclusion.doesNotFit": "No cabe en la memoria de este equipo.",
  "recommender.exclusion.needsRoom": (p: { missingGb: number }, f: BackendFormat) =>
    `Ahora mismo no cabe: faltan ${f.gb(p.missingGb)} GB de memoria libre. Cerrando programas que no uses, cabría.`,
  "recommender.exclusion.diskFull": "Su descarga no cabe en el disco.",

  // Avanzado: archivo ya descargado.
  "recommender.presentNote.pinned": (p: { path: string; commit: string }) =>
    `Archivo en ${p.path}: nombre, cabecera y tamaño coinciden con la versión fijada en la tabla (commit ${p.commit}). No se recalcula su huella.`,
  "recommender.presentNote.earlier": (p: {
    path: string;
    commit: string;
    date: string;
    sha256: string;
    pinnedCommit: string;
    source: string;
  }) =>
    `Archivo en ${p.path}: nombre, cabecera y tamaño coinciden con una versión ANTERIOR publicada en el mismo repositorio (commit ${p.commit}, ${p.date}; SHA-256 publicado ${p.sha256}). La fijada en la tabla es la del commit ${p.pinnedCommit}. No se recalcula su huella. Fuente: ${p.source}.`,

  // Diferencia de una alternativa (partes; ver `differenceText`).
  "recommender.difference.fitIncomplete":
    "No se puede comprobar del todo que quepa: falta el dato de la memoria de la conversación.",
  "recommender.difference.otherEngine": (p: { engine: string }) => `Usa el motor ${p.engine}.`,
  "recommender.difference.engineNotForCard": "Su motor no está hecho específicamente para tu tarjeta.",
  "recommender.difference.fasterByAuthor": "Según su autor, más rápido en tarjetas como la tuya.",
  "recommender.difference.slowerByAuthor": "Según su autor, más lento en tarjetas como la tuya.",
  "recommender.difference.faster": "Más rápido en este equipo.",
  "recommender.difference.slower": "Más lento en este equipo.",
  "recommender.difference.lessQuality": "Algo menos de calidad según su documentación.",
  "recommender.difference.moreQuality": "Algo más de calidad según su documentación.",
  "recommender.difference.betterUses": "Encaja mejor con lo que vas a hacer.",
  "recommender.difference.worseUses": "Encaja menos con lo que vas a hacer.",
  "recommender.difference.alreadyDownloaded": "Ya lo tienes descargado: puedes empezar ahora.",
  "recommender.difference.smallerDownload": (p: { gb: number; recommendedGb: number }, f: BackendFormat) =>
    `Descarga más pequeña (${f.dec1(p.gb)} GB frente a ${f.dec1(p.recommendedGb)} GB).`,
  "recommender.difference.largerDownload": (p: { gb: number; recommendedGb: number }, f: BackendFormat) =>
    `Descarga más grande (${f.dec1(p.gb)} GB frente a ${f.dec1(p.recommendedGb)} GB).`,
  "recommender.difference.similar": "Otro modelo con un encaje parecido.",

  // Sin recomendación.
  "recommender.none.noEngine":
    "Ninguno de los motores funciona en este equipo, o no se ha podido comprobar.",
  "recommender.none.nothingFits":
    "Ningún modelo con descarga oficial cabe en este equipo (memoria o disco).",
  "recommender.none.noImages":
    "Ninguno de los que entienden imágenes cabe en este equipo. Quita «Entender imágenes» y te recomendaremos uno para lo demás.",

  // Reglas declaradas (Avanzado).
  "recommender.rule.filters":
    "Filtros: motor compatible con el equipo (requisitos del manifiesto y tarjeta gráfica), el evaluador de memoria del motor dice que cabe, y la descarga cabe en el disco (salvo si ya está descargado). Lo que no se puede comprobar no se recomienda.",
  "recommender.rule.uses":
    "Usos: programar +2 si acaba bien al menos la mitad de los encargos de prueba de ForJalAI (con menos de siete de cada diez se dice que otros lo hacen mejor) o, si no se ha probado, si la ficha lo afirma (+1 más si es especialista en código); documentos largos +2 si el contexto máximo documentado es ≥ 131.072; herramientas +2; razonar +2; conversar 0. «Sin dato» suma 0. Especialista en código con advertencia documentada: −1 si se eligen otros usos. Sin usos = todos menos las imágenes. Entender imágenes no suma: se exige. Solo se propone un modelo que las vea en ForJalAI y que quepa con lo que necesita para verlas; los demás van detrás. De los que ven, +1 al que leyó bien la letra pequeña en las pruebas de ForJalAI.",
  "recommender.rule.speed":
    "Rapidez: medido aquí > publicado por el autor > regla relativa. La velocidad publicada en la ficha del motor (una cifra comparable por modelo: prueba de conversación en una RTX 5090 con todo el modelo en la tarjeta) nunca es una cifra para este equipo: solo ordena entre sí los modelos que la tienen cuando tu tarjeta es de la misma familia (Blackwell) y está comprobado del todo (modelo y memoria de la conversación) que el modelo cabe entero en tus tarjetas, y los pone por delante de los que solo tienen la regla relativa. Lo medido en este equipo manda (mediana de las últimas 20 respuestas completas de al menos 16 tokens de esa variante en ForJalAI; con menos de 3 respuestas no cuenta y solo se muestra): las opciones con velocidad medida van delante, de más a menos rápida. Las demás, por la regla relativa declarada según dónde viven núcleo, expertos y caché de conversación: todo en las tarjetas > tarjetas + memoria del equipo > sobre todo memoria del equipo > con lecturas de disco. De los de llama.cpp se sabe además cuánto leen de la memoria del equipo para escribir cada palabra: con más de 8 GB irán más despacio de lo que se tarda en leerlos, y se avisa. La tabla n-gram o el shard Engram que el motor lee del disco por diseño es neutra (Basalt `ple-io direct`; Strata no la cuenta en el encaje); «con lecturas de disco» queda solo para una familia de Basalt que lee del disco y cuya colocación no se conoce.",
  "recommender.rule.quality":
    "Calidad: solo entre variantes del mismo modelo y motor con un orden documentado en la misma tabla de la fuente; nunca entre modelos distintos.",
  "recommender.rule.variant":
    "Variante dentro de cada modelo: rápido = rapidez y después velocidad documentada; equilibrado = rapidez y después calidad documentada; calidad = la mayor calidad documentada dentro del mejor nivel de rapidez que alcanza el modelo (nunca una versión que baje de nivel). Empates: ya descargada, más respuestas en este equipo, tamaño según la preferencia (calidad: el archivo mayor; rápido y equilibrado: la descarga menor), identificador.",
  "recommender.rule.order":
    "Orden entre modelos: rápido = rapidez y después usos, con los que irán más despacio de lo que se lee al final; equilibrado = la suma de la puntuación de usos y el nivel de rapidez (0 = con lecturas de disco, 1 = sobre todo memoria del equipo, 2 = tarjetas y memoria del equipo, 3 = todo en las tarjetas; de los probados en el equipo de ForJalAI, según corran allí repartidos igual: 1, 2 desde 15 tokens por segundo y 3 desde 30; 0 si va a ir más despacio de lo que se lee; y uno menos si, cargado, deja libres menos de 4 GB de memoria) y, a igual suma, la rapidez (medido > publicado > regla relativa); calidad = usos y después solo el nivel de rapidez (las cifras exactas, medidas o publicadas, no deciden; entre los probados que pasan de 8 tokens por segundo, tampoco el nivel: se leen según escriben). Empates: en calidad, a igual tamaño declarado, el ya descargado (no se propone descargar otro modelo del mismo tamaño); encaje comprobado del todo (Basalt: modelo y memoria de la conversación; Strata: requisito de memoria que documenta su autor) antes que «solo el modelo»; motor hecho solo para la arquitectura de tu tarjeta (manifiesto del motor: una sola capacidad de cómputo, la de tu tarjeta), ya descargado, más respuestas en este equipo, motor ya instalado, tamaño según la preferencia (rápido: el que más corre en el equipo de pruebas de ForJalAI; equilibrado y calidad: más parámetros declarados por el autor —regla general «más parámetros suele dar más calidad», no medida; sin dato, detrás— y después la descarga menor o el archivo mayor), identificador. La lista completa de Avanzado sigue este orden: la versión elegida de cada modelo con su puesto y, sin puesto, las demás versiones.",
  "recommender.rule.alternatives":
    "Alternativas: las dos opciones siguientes, cada una con su diferencia en llano. Si la recomendada exige descargar y tienes ya descargada una opción que también vale (aunque sea otra versión del mismo modelo), esa aparece siempre entre las alternativas: «Ya lo tienes descargado: puedes empezar ahora», con lo que pierde frente a la recomendada.",

  // Por qué la cifra publicada no ordena (fragmento tras «No se usa:»).
  "recommender.notApplied.otherFamily": NOT_APPLIED.otherFamily,
  "recommender.notApplied.notAllInCards": NOT_APPLIED.notAllInCards,
  "recommender.notApplied.fitIncomplete": NOT_APPLIED.fitIncomplete,

  // Prueba y equipo de la velocidad publicada (antes, datos de texto de la
  // tabla de Rust; la redacción es la misma).
  "recommender.publishedTest.conversationMtpDefault": "conversación, borrador MTP por defecto",
  "recommender.publishedTest.conversationDflash2Default":
    "conversación, DFlash 2 (el valor por defecto en una tarjeta)",
  "recommender.publishedTest.explanationDrafting": "explicación (primera petición de chat), borrador activo",
  "recommender.publishedTest.conversationDrafting": "conversación, borrador activo",
  "recommender.publishedTest.conversationDrafted": "conversación, con borrador",
  "recommender.publishedHardware.rtx5090At400W":
    "una RTX 5090 a 400 W (Blackwell, capacidad de cómputo 12.0), todo el modelo en la tarjeta",

  // Modelos que la app no ofrece.
  "recommender.excluded.glmFlash":
    "Sin fuente oficial de descarga: la documentación declara «no published pack» (se convierte uno mismo desde los GGUF de Unsloth).",
  "recommender.excluded.inklingNvfp4":
    "Documentado («Either loads») pero NO publicado: el repositorio jesdga/Inkling-2-Mini-Basalt solo contiene el paquete MX8.",
  "recommender.excluded.qwen38Variants":
    "Publicados y documentados en la guía, pero fuera de la tabla de familias de T1.6B (DOCUMENTED_PACKS solo reconoce el paquete por defecto): ampliarla es una decisión aparte. Todos ocupan 70–192 GB.",
  "recommender.excluded.deepseekFlash":
    "Publicado (428 GB) pero fuera de la tabla de familias de T1.6B; la guía lo destina a equipos con unos 320 GB o más de memoria.",
  "recommender.excluded.basaltCommunity":
    "Paquetes de comunidad de Basalt y conversiones EXL3: repositorios de terceros no reconocidos por la tabla de familias de T1.6B, o conversiones locales sin publicar.",
  "recommender.excluded.splitGguf":
    "Su autor lo publica dividido en varios archivos y la app solo descarga modelos de un archivo. Si lo descargas por tu cuenta, puedes usarlo creando un perfil de llama.cpp.",
  "recommender.excluded.strataUndocumented":
    "Familias de Strata sin documentar en MODELS.md y OrcaRouter Uncensored: no están en MODELS.md v0.2.29 (o exigen una conversión manual fuera del instalador): no entran en el catálogo de T1.7B.",

  // Avanzado: nombres de los criterios.
  "recommender.criterion.engineCompatible": "Motor compatible",
  "recommender.criterion.memoryFit": "Encaje en memoria",
  "recommender.criterion.coding": "Programar",
  "recommender.criterion.codeSpecialist": "Especialista en código",
  "recommender.criterion.maxContext": "Contexto máximo",
  "recommender.criterion.tools": "Herramientas y tareas por pasos",
  "recommender.criterion.reasoning": "Razonar",
  "recommender.criterion.measuredSpeed": "Velocidad medida en tu equipo",
  "recommender.criterion.licence": "Licencia",
  "recommender.criterion.documentedQuality": "Calidad documentada",
  "recommender.criterion.documentedSpeed": "Velocidad documentada",
  "recommender.criterion.imagesInApp": "Imágenes en la app",
  "recommender.criterion.fitChecked": "Encaje comprobado",
  "recommender.criterion.engineForCard": "Motor hecho para tu tarjeta",
  "recommender.criterion.publishedSpeed": "Velocidad publicada por su autor",
  "recommender.criterion.declaredSize": "Tamaño declarado",
  "recommender.criterion.usageHere": "Uso en tu equipo",

  // Avanzado: valores de los criterios. Las estimaciones de los
  // evaluadores de memoria (`estimate`, `fit`, `space`) son textos con
  // código de los asistentes (más abajo) y llegan ya redactadas.
  "recommender.value.compatible": "Compatible",
  "recommender.value.incompatible": "Incompatible",
  "recommender.value.unverified": "Sin comprobar",
  "recommender.value.yes": "sí",
  "recommender.value.no": "no",
  "recommender.value.noData": "sin dato",
  "recommender.value.tokens": (p: { tokens: number }, f: BackendFormat) => `${f.int(p.tokens)} tokens`,
  "recommender.value.basaltFit": (p: { verdict: string; estimate: string }) =>
    `${p.verdict}: ${p.estimate}`,
  "recommender.value.basaltFitWeightsOnly": (p: { verdict: string; estimate: string }) =>
    `${p.verdict} (solo pesos: caché de conversación sin cifra documentada): ${p.estimate}`,
  "recommender.value.noEligibleCards": "sin tarjetas elegibles para el paquete",
  "recommender.value.noMemoryPlan": (p: { estimate: string }) =>
    `sin plan de memoria (familia no reconocida): ${p.estimate}`,
  "recommender.value.strataFit": (p: { fit: string; space: string }) => `${p.fit} · ${p.space}`,
  "recommender.value.measuredCounts": (p: { tokensPerSecond: number; answers: number }, f: BackendFormat) =>
    `${f.num(p.tokensPerSecond)} tok/s (mediana de ${f.int(p.answers)} ${respuestas(p.answers)})`,
  "recommender.value.measuredNotCounted": (
    p: { tokensPerSecond: number; answers: number; minAnswers: number },
    f: BackendFormat,
  ) =>
    `${f.num(p.tokensPerSecond)} tok/s (${f.int(p.answers)} ${respuestas(p.answers)}; no cuenta: hacen falta ${f.int(p.minAnswers)})`,
  "recommender.value.text": (p: { text: string }) => p.text,
  "recommender.value.documentedOrder": (p: { scale: string; rank: number }, f: BackendFormat) =>
    `${p.scale}: ${f.int(p.rank)}`,
  "recommender.value.fitBasaltComplete": "del todo: el modelo y la memoria de la conversación",
  "recommender.value.fitStrataComplete":
    "del todo: contra el requisito de memoria que documenta su autor para ejecutarlo",
  "recommender.value.fitLlamaComplete":
    "calculado: el modelo, el tope de la conversación y el margen que deja el motor",
  "recommender.value.ramUnknown": "no se pudo leer cuánta memoria libre tiene el equipo",
  "recommender.value.llamaFit": (
    p: { modelGb: number; tokens: number; conversationGb: number; cardsGb: number; ramGb: number },
    f: BackendFormat,
  ) =>
    `modelo ${f.dec1(p.modelGb)} GB + conversación de ${f.int(p.tokens)} tokens (como mucho ${f.dec1(p.conversationGb)} GB); hay ${f.dec1(p.cardsGb)} GB en las tarjetas y ${f.dec1(p.ramGb)} GB en el equipo, descontados los márgenes`,
  "recommender.value.fitModelOnly":
    "solo el modelo: la memoria de la conversación no está documentada para esta familia",
  "recommender.value.publishedApplies": (
    p: { tokensPerSecond: number; test: string; hardware: string },
    f: BackendFormat,
  ) => published(p, f, "solo ordena entre modelos"),
  "recommender.value.publishedOtherFamily": (
    p: { tokensPerSecond: number; test: string; hardware: string },
    f: BackendFormat,
  ) => published(p, f, `no se usa porque ${NOT_APPLIED.otherFamily}`),
  "recommender.value.publishedNotAllInCards": (
    p: { tokensPerSecond: number; test: string; hardware: string },
    f: BackendFormat,
  ) => published(p, f, `no se usa porque ${NOT_APPLIED.notAllInCards}`),
  "recommender.value.publishedFitIncomplete": (
    p: { tokensPerSecond: number; test: string; hardware: string },
    f: BackendFormat,
  ) => published(p, f, `no se usa porque ${NOT_APPLIED.fitIncomplete}`),
  "recommender.value.declaredSize": (p: { billions: number }, f: BackendFormat) =>
    `${f.num(p.billions)} mil millones de parámetros (solo para el desempate «más calidad»: más parámetros suele dar más calidad; no medido)`,
  "recommender.value.usageHere": (p: { answers: number }, f: BackendFormat) =>
    p.answers === 1
      ? `${f.int(p.answers)} respuesta completa guardada`
      : `${f.int(p.answers)} respuestas completas guardadas`,

  // ── Asistente de Basalt (4b-2) ──────────────────────────────────────
  // Nombre de cada valor propuesto.
  "guided.label.name": "Nombre del perfil",
  "guided.label.exePath": "Ejecutable del motor",
  "guided.label.pythonPath": "Python del motor",
  "guided.label.modelPath": "Modelo",
  "guided.label.gpu": "Tarjetas gráficas",
  "guided.label.gpuMode": "Modo multi-GPU",
  "guided.label.port": "Puerto",
  "guided.label.maxContext": "Contexto",
  "guided.label.kv": "Caché KV (cuantización)",
  "guided.label.kvResident": "Celdas de caché en VRAM",
  "guided.label.expertCache": "Expertos en VRAM",
  "guided.label.vramReserveMib": "Reserva de VRAM",
  "guided.label.ramReserveMib": "Reserva de RAM",
  "guided.label.peerReserveMib": "Reserva de la tarjeta peer",
  "guided.label.residentExperts": "Expertos residentes en RAM",
  "guided.label.parallel": "Solicitudes simultáneas",
  "guided.label.slotFullContext": "Contexto completo por slot",
  "guided.label.fit": "¿Cabe el modelo?",
  "guided.label.family": "Familia del modelo",
  "guided.label.pleIo": "Lectura de la tabla de n-gramas",

  // Valor propuesto. Los valores de configuración en MiB se escriben tal
  // cual («2048 MiB»), como en el archivo del perfil.
  "guided.value.text": (p: { text: string }) => p.text,
  "guided.value.tokens": (p: { tokens: number }, f: BackendFormat) => `${f.count(p.tokens)} tokens`,
  "guided.value.count": (p: { count: number }, f: BackendFormat) => f.count(p.count),
  "guided.value.mib": (p: { mib: number }, f: BackendFormat) => `${f.raw(p.mib)} MiB`,
  "guided.value.family": (p: { model: string; architecture: string }) =>
    `${p.model} (arquitectura ${p.architecture})`,
  "guided.value.gpuAuto": "automático (el motor usa la tarjeta principal)",
  "guided.value.noMode": "ninguno",
  "guided.value.notDerivable": "no derivable",
  "guided.value.expertsAuto": "auto (el motor decide)",
  "guided.value.noFlag": "sin el flag (el motor decide)",
  "guided.value.retired": "falso (retirado del motor)",
  "guided.value.fits": "Sí (estimación)",
  "guided.value.doesNotFit": "No (estimación)",
  "guided.value.pleIoRam": "ram (fijada en RAM: el disco es mecánico y la documentación lo exige)",
  "guided.value.pleIoDirect": "direct (lectura del disco; defecto documentado)",
  "guided.value.pleIoDefault": "direct (defecto documentado; el tipo de disco no lo cambia)",
  "guided.card.named": (p: { name: string }) => `«${p.name}»`,
  "guided.card.index": (p: { index: number }, f: BackendFormat) => `índice ${f.raw(p.index)}`,

  // Explicación de cada valor (Avanzado).
  "guided.explain.name":
    "Nombre legible propuesto por la app (motor, versión y modelo). Si ya existe otro perfil con el mismo nombre, la confirmación lo numera para que sea único; ningún perfil existente se modifica.",
  "guided.explain.exePath":
    "El ejecutable de la instalación elegida. El arranque lo revalida en disco (preflight existente): un perfil guardado puede envejecer.",
  "guided.explain.pythonPath":
    "El intérprete Python de la preparación que la app hizo de esta instalación (su .venv). El motor lo usa con --python; si no existe, el arranque pedirá la ruta.",
  "guided.explain.modelPath":
    "El archivo del modelo (.basalt) elegido. Se leen de solo lectura su tamaño y la cabecera documentada (tamaños de sección); nunca se ejecuta ni se abre para interpretar.",
  "guided.explain.gpuAuto":
    "No se eligieron tarjetas concretas: el motor usará la tarjeta principal (su valor por defecto documentado).",
  "guided.explain.gpuOne":
    "Se usará la única tarjeta compatible detectada (sin modo multi-GPU: el motor lo rechaza con una sola tarjeta).",
  "guided.explain.gpuSeveral": (p: { count: number }, f: BackendFormat) =>
    `Se usarán las ${f.raw(p.count)} tarjetas compatibles detectadas. Con 2+ tarjetas el motor exige un modo multi-GPU.`,
  "guided.explain.gpuExcluded": (p: {
    choice: string;
    cards: readonly string[];
    reasons: readonly string[];
  }) => `${p.choice} Se excluyeron ${p.cards.join(", ")}: ${p.reasons.join("; ")}.`,
  "guided.explain.modePeer":
    "Con varias tarjetas el motor exige un modo; la documentación lo documenta para tarjetas iguales de 16 GB («gpu \"0,1\" with gpu-mode \"peer\" on two cards of 16 GB»). Con este modelo, peer admite hasta 4 tarjetas y split hasta 8 (ninguno medido en este modelo: el motor lo verifica al arrancar).",
  "guided.explain.modeSplit":
    "Con varias tarjetas el motor exige un modo; split divide las capas entre tarjetas (hasta 8 con este modelo).",
  "guided.explain.modeNone":
    "Con 0-1 tarjetas no hay modo multi-GPU: el motor lo RECHAZA con una sola tarjeta (error documentado).",
  "guided.explain.port":
    "Puerto libre elegido por la app comprobando la tabla TCP del sistema (la misma comprobación que el preflight de arranque). El motor escucha en el puerto que se le indique; su valor por defecto documentado es 8080, que se evita si está ocupado.",
  "guided.explain.contextLargest": (
    p: { model: string; kv: string; maxContext: number },
    f: BackendFormat,
  ) => contextLargest(p, f, ""),
  "guided.explain.contextLargestSplit": (
    p: { model: string; kv: string; maxContext: number; cells: number },
    f: BackendFormat,
  ) =>
    contextLargest(
      p,
      f,
      ` La caché de conversación no cabe entera en las tarjetas: se proponen ${f.count(p.cells)} celdas residentes en VRAM y el resto en RAM fijada (kv-resident).`,
    ),
  "guided.explain.contextKvUnknown": (p: { model: string; context: number; kv: string }, f: BackendFormat) =>
    `El valor por defecto documentado para ${p.model} (${f.count(p.context)}). La documentación no da una cifra de bytes por posición (token) del KV «${p.kv}» para esta familia, así que no se calcula un contexto mayor; podrás subirlo a mano en el modo avanzado.`,
  "guided.explain.contextNoStep": (p: { model: string; context: number; kv: string }, f: BackendFormat) =>
    `El valor por defecto documentado para ${p.model} (${f.count(p.context)}). Ningún escalón de contexto cabe en el plan de esta máquina para la caché KV «${p.kv}»: se queda en el defecto y podrás subirlo a mano en el modo avanzado (o configurar la máquina con más memoria).`,
  "guided.explain.contextDefault":
    "El valor por defecto documentado del motor para todos los modelos. La caché KV crece con el contexto y su tamaño por token no está documentado para todos los modelos (varía por familia), así que no se calcula: se propone el defecto y podrás subirlo en el modo avanzado. Nunca se inventan cifras de arquitectura del modelo.",
  "guided.explain.kvRecommended": (p: { model: string; kv: string }) =>
    `La guía de ${p.model} recomienda «${p.kv}» para este modelo (reduce la memoria de la caché): es el valor propuesto. Cada modelo rechaza los valores que no acepta al arrancar.`,
  "guided.explain.kvDefault": (p: { model: string; kv: string }) =>
    `Valor por defecto documentado para ${p.model} («${p.kv}»). La guía documenta alternativas más económicas (p. ej. int8 reduce la memoria de la caché); se puede cambiar en el modo avanzado. Cada modelo rechaza los valores que no acepta al arrancar.`,
  "guided.explain.kvAllModels":
    "Valor por defecto del motor y el único que aceptan TODOS los modelos documentados. Algunas familias documentan alternativas más económicas (p. ej. int8 reduce a la mitad la memoria de la caché en Qwen4-35B-A3B y Flash-Next): la guía de tu modelo lo indica y se puede cambiar en el modo avanzado. Cada modelo rechaza los valores que no acepta al arrancar.",
  "guided.explain.residentDefault":
    "El valor por defecto documentado (sin celdas residentes fijas). El mínimo alternativo documentado es 20.480 celdas para esta familia.",
  "guided.explain.residentSplit": (p: { cells: number }, f: BackendFormat) =>
    `Se proponen ${f.count(p.cells)} celdas (posiciones) de la caché de conversación residentes en VRAM y el resto en RAM fijada (mecanismo documentado: «Keep N cells of KV in VRAM and the rest in pinned RAM»). Incompatibilidades respetadas: k8v4/q4_0 no son compatibles con kv-resident (el KV propuesto es fp16/int8) y con kv-resident > 0 el KV elástico y vram-elastic no aplican.`,
  "guided.explain.residentZeroMin": (p: { minCells: number }, f: BackendFormat) =>
    `El valor por defecto documentado (sin celdas residentes fijas; con 0 TODO el KV vive en las tarjetas). El mínimo alternativo documentado es ${f.count(p.minCells)} celdas para esta familia.`,
  "guided.explain.residentZeroNoMin":
    "El valor por defecto documentado (0). Esta familia admite kv-resident pero la documentación no fija un mínimo.",
  "guided.explain.residentUndocumented":
    "El valor por defecto documentado (0). Esta familia no documenta kv-resident; se deja a 0 y el motor decide.",
  "guided.explain.expertCache":
    "El motor toma los expertos que caben tras los pesos, la sesión y la reserva (su valor por defecto documentado). Una cifra exacta se rechaza si no cabe: se deja al motor.",
  "guided.explain.vramReserve":
    "VRAM que el motor deja libre en la tarjeta principal para gráficos, scratch y la cola. 700 MiB es la reserva por modelo que la documentación da a la familia Flash-Next (de la que es parte este motor); el perfil necesita un valor explícito, así que se propone ese valor prudente. Por debajo del suelo de Windows (256 MiB) el motor lo eleva al suelo al arrancar y lo dice en su registro.",
  "guided.explain.ramReserve":
    "RAM libre que el motor deja al resto del sistema (su valor por defecto documentado). El guard de la memoria la mantiene durante el servicio; 0 la apaga.",
  "guided.explain.peerReserve":
    "VRAM que la tarjeta peer deja libre tras sus expertos y búferes (solo aplica en modo multi-GPU). Valor por defecto documentado; su mínimo es 128 MiB. Si el arranque dijera que los búferes peer no caben, se sube.",
  "guided.explain.residentExperts":
    "Sin el flag, el motor elige automáticamente cuánto mantener en RAM (su comportamiento automático documentado). Se puede activar a mano en el modo avanzado.",
  "guided.explain.parallel":
    "Una solicitud a la vez: el valor por defecto de --max-running en todos los modelos desde la 0.7.2 («--max-running 1 is the same as leaving it out»). Podrás pedir más en el modo avanzado (hasta 64; cada modelo rechaza por encima de su límite al arrancar).",
  "guided.explain.slotFullContext":
    "El flag --slot-full-context se retiró del motor en 0.6.0: los slots toman su contexto del pool KV compartido. El campo del perfil es histórico y no se emite.",
  "guided.explain.pleIo":
    "Esta familia lee una tabla de n-gramas (gran parte del archivo) del disco con `ple-io direct` (no ocupa RAM propia) o la fija en RAM con `ple-io ram` (lee sus filas más rápido, ocupa RAM). La documentación exige `ram` en discos mecánicos («A rotational disk needs ram»).",
  "guided.explain.family": (p: { model: string }) =>
    `El nombre del archivo coincide EXACTAMENTE con un paquete documentado de ${p.model}. Los valores de esta propuesta (KV, contexto, reparto de memoria) salen de la guía de esa familia y de la referencia de configuración; sin coincidencia exacta no se reconocería familia alguna (nunca por parecido).`,

  // Por qué no se usa una tarjeta: motivo técnico y motivo llano.
  "guided.excluded.vendor": "no es una GPU NVIDIA del vendor del acelerador del paquete",
  "guided.excluded.capabilityUnknown": (p: { minimum: string }) =>
    `no reporta su compute capability (se exige ≥ ${p.minimum})`,
  "guided.excluded.capabilityLow": (p: { capability: string; minimum: string }) =>
    `su compute capability (${p.capability}) queda por debajo del mínimo documentado (${p.minimum})`,
  "guided.excluded.capabilityHigh": (p: { capability: string; maximum: string }) =>
    `su compute capability (${p.capability}) es más nueva que la máxima documentada para el paquete (${p.maximum}): sin verificar`,
  "guided.excluded.driverUnknown": (p: { minimum: number }, f: BackendFormat) =>
    `no reporta la API CUDA de su driver (se exige ≥ ${f.raw(p.minimum)})`,
  "guided.excluded.driverLow": (p: { api: number; minimum: number }, f: BackendFormat) =>
    `el driver que la sirve soporta la API CUDA ${f.raw(p.api)}, por debajo de la ${f.raw(p.minimum)} que exige el paquete`,
  "guided.excludedPlain.vendor": "no es una tarjeta gráfica NVIDIA compatible con este motor",
  "guided.excludedPlain.capabilityUnknown": "no pudimos comprobar su arquitectura",
  "guided.excludedPlain.capabilityLow": "su arquitectura es demasiado antigua para este motor",
  "guided.excludedPlain.capabilityHigh": "su arquitectura es más nueva de lo que este motor documenta",
  "guided.excludedPlain.driverUnknown": "no pudimos comprobar el controlador de esa tarjeta",
  "guided.excludedPlain.driverLow":
    "el controlador de esa tarjeta no da soporte suficiente a este motor",

  // Encaje por tamaño de archivo (modelo sin familia reconocida).
  "guided.fit.cardsRam": (p: { bytes: number }, f: BackendFormat) =>
    `El modelo ocupa unos ${f.gib(p.bytes)} GB y no cabe entero en las tarjetas: el motor guardará en la memoria del equipo lo que sobre, así está diseñado.`,
  "guided.fit.cards": (p: { bytes: number }, f: BackendFormat) =>
    `El modelo ocupa unos ${f.gib(p.bytes)} GB y cabe en tus tarjetas gráficas.`,
  "guided.fit.ram": (p: { bytes: number }, f: BackendFormat) =>
    `El modelo ocupa unos ${f.gib(p.bytes)} GB y cabe en la memoria del equipo.`,
  "guided.fit.tooBig": (p: { bytes: number; freeBytes: number }, f: BackendFormat) =>
    `El modelo ocupa unos ${f.gib(p.bytes)} GB y es más grande que la memoria libre del equipo (unos ${f.gib(p.freeBytes)} GB): claramente no cabe. Prueba con un modelo más pequeño o libera memoria.`,
  "guided.fit.unknown":
    "No pudimos estimar el tamaño del modelo: no se afirma que quepa ni que no quepa.",

  // Veredicto del reparto de memoria (familia reconocida).
  "guided.verdict.unknown":
    "No pudimos estimar el reparto de memoria: no se afirma que quepa ni que no quepa.",
  "guided.verdict.coreTooBig":
    "Claramente no cabe: ni el núcleo del modelo (lo que siempre vive en tarjetas) cabe en tus tarjetas gráficas, o la suma de lo que necesita supera la memoria libre del equipo. Prueba con un modelo más pequeño o libera memoria.",
  "guided.verdict.tooBig": (p: { bytes: number }, f: BackendFormat) =>
    `El modelo ocupa unos ${f.gib(p.bytes)} GB y es más grande que la memoria libre del equipo: claramente no cabe. Prueba con un modelo más pequeño o libera memoria.`,
  "guided.verdict.noRoomForCache":
    "Claramente no cabe: la caché de conversación no encuentra sitio en las tarjetas ni en la RAM fijada donde la familia lo documenta. Prueba con un contexto menor o libera memoria.",
  "guided.verdict.cards": (p: { cards: number; bytes: number }, f: BackendFormat) =>
    `El modelo cabe entero en ${tusTarjetas(p.cards, f)} (unos ${f.gib(p.bytes)} GB).`,
  "guided.verdict.cardsRam": (p: { cards: number; ramBytes: number }, f: BackendFormat) =>
    `El modelo se repartirá entre ${tusTarjetas(p.cards, f)} y unos ${f.gib(p.ramBytes)} GB de memoria del equipo; así está diseñado.`,
  "guided.verdict.cardsRamNgram": (p: { cards: number; ramBytes: number }, f: BackendFormat) =>
    `El modelo se repartirá entre ${tusTarjetas(p.cards, f)} y unos ${f.gib(p.ramBytes)} GB de memoria del equipo (la tabla de n-gramas se fija en RAM por ser el disco mecánico, documentado); así está diseñado.`,
  "guided.verdict.cardsRamDisk": (
    p: { cards: number; ramBytes: number; disk: string },
    f: BackendFormat,
  ) =>
    `El modelo se repartirá entre ${tusTarjetas(p.cards, f)} y unos ${f.gib(p.ramBytes)} GB de memoria; algunos datos se leerán ${p.disk}.`,
  "guided.verdict.cardsDisk": (p: { cards: number; disk: string }, f: BackendFormat) =>
    `El modelo se repartirá entre ${tusTarjetas(p.cards, f)}; algunos datos se leerán ${p.disk}.`,
  "guided.verdict.diskHdd": "del disco del equipo (fijado en RAM por ser mecánico)",
  "guided.verdict.diskSsd": "del disco rápido",
  "guided.verdict.diskUnknown": "del disco (tipo desconocido, defecto documentado)",

  // Qué vive en cada nivel del reparto (VRAM, RAM, SSD).
  "guided.level.vram": (
    p: { weights: string; vramBytes: number; cache: string; vramReserveMib: number; peerReserveMib: number },
    f: BackendFormat,
  ) =>
    `${p.weights} (unos ${f.gib(p.vramBytes)} GB de VRAM en total; lo que cabe, el motor decide con \`expert-cache auto\`), ${p.cache}. Se reservan ${f.raw(p.vramReserveMib)} MiB de VRAM por tarjeta (más ${f.raw(p.peerReserveMib)} MiB por tarjeta peer en modo multi-GPU) para el sistema y los búferes del motor.`,
  "guided.level.weights": "Pesos y expertos en tus tarjetas",
  "guided.level.weightsBySection": (
    p: {
      coreBytes: number;
      drafterBytes: number;
      unclassifiedBytes: number;
      expertsOnCardsBytes: number;
      expertsBytes: number;
    },
    f: BackendFormat,
  ) =>
    `El núcleo (${f.gib(p.coreBytes)} GB), el borrador (${f.gib(p.drafterBytes)} GB), lo sin clasificar (${f.gib(p.unclassifiedBytes)} GB —sin papel documentado: se cuenta prudentemente en tarjetas, declarado—) y ${f.gib(p.expertsOnCardsBytes)} GB de los ${f.gib(p.expertsBytes)} GB de expertos caben en tus tarjetas`,
  "guided.level.cacheFits": "más la caché de conversación que quepa",
  "guided.level.cacheSplit": (p: { cells: number; bytes: number }, f: BackendFormat) =>
    `más ${f.count(p.cells)} celdas de la caché de conversación residentes en VRAM (unos ${f.gib1(p.bytes)} GB; el resto de la caché vive en RAM fijada, en el nivel RAM)`,
  "guided.level.vramUnknown":
    "Tarjetas gráficas: pesos y expertos (la VRAM de la selección no es legible; se declara).",
  "guided.level.ram": (
    p: { parts: readonly string[]; poolMib: number; ramReserveMib: number },
    f: BackendFormat,
  ) =>
    `${p.parts.join(", ")}, más ${f.raw(p.poolMib)} MiB de checkpoint-pool y ${f.raw(p.ramReserveMib)} MiB de reserva para el resto del sistema. Nunca se propone usar más del disponible menos la reserva.`,
  "guided.level.ramExpertsSized": (p: { ramBytes: number; expertsBytes: number }, f: BackendFormat) =>
    `Expertos que no caben en las tarjetas (${f.gib(p.ramBytes)} GB de los ${f.gib(p.expertsBytes)} GB: esta familia los mantiene en RAM, documentado)`,
  "guided.level.ramExperts":
    "Expertos que no caben en las tarjetas (esta familia los mantiene en RAM, documentado)",
  "guided.level.ramCache": (p: { bytes: number }, f: BackendFormat) =>
    `la parte de la caché de conversación fijada en RAM (kv-resident: unos ${f.gib(p.bytes)} GB)`,
  "guided.level.ramNgram": (p: { bytes: number }, f: BackendFormat) =>
    `la tabla de n-gramas fijada en RAM por ser el disco mecánico (\`ple-io ram\`, unos ${f.gib(p.bytes)} GB, leído de la cabecera del archivo)`,
  "guided.level.ramOnlyReserves": "nada propio del modelo (solo reservas)",
  "guided.level.ramUnknown": "Memoria del equipo: la RAM disponible no es legible (se declara).",
  "guided.level.hddNeedsRam":
    "El modelo vive en un disco mecánico: la documentación exige fijar la tabla de n-gramas en RAM (`--ple-io ram`) para este modelo; el resto del archivo se lee del disco.",
  "guided.level.hdd":
    "El modelo vive en un disco mecánico (no rápido); la documentación de esta familia no exige fijar nada en RAM por ello.",
  "guided.level.ssdNgramSized": (p: { bytes: number }, f: BackendFormat) =>
    `La tabla de n-gramas (unos ${f.gib(p.bytes)} GB, leído de la cabecera del archivo del equipo) se lee del disco rápido a medida que se necesita (\`ple-io direct\`, valor por defecto documentado); no ocupa VRAM ni RAM propias.`,
  "guided.level.ssdNgram":
    "Parte del archivo (la tabla de n-gramas, la mayor parte de su tamaño) se lee del disco rápido a medida que se necesita (`ple-io direct`, valor por defecto documentado); no ocupa RAM propia.",
  "guided.level.ssd":
    "El modelo vive en un disco SSD; la documentación de esta familia no describe lecturas del disco durante el servicio.",
  "guided.level.diskUnknown":
    "Tipo de disco desconocido: se usa el valor por defecto documentado (`ple-io direct` donde aplica) y se declara.",

  // Cómo se ha estimado (Avanzado; también «Encaje en memoria» de Empezar).
  "guided.estimate.byFile": (
    p: { weightsBytes: number; vramReserveMib: number; ramReserveMib: number },
    f: BackendFormat,
  ) => estimateByFile(`${f.gib(p.weightsBytes)} GB`, p, f),
  "guided.estimate.byFileUnknown": (
    p: { vramReserveMib: number; ramReserveMib: number },
    f: BackendFormat,
  ) => estimateByFile("no legible", p, f),
  "guided.estimate.plan": (
    p: {
      weightsBytes: number;
      vramBytes: number;
      vramReserveMib: number;
      peerReserveMib: number;
      ramBytes: number;
      ramReserveMib: number;
      poolMib: number;
      cache: readonly string[];
      positionBytes: number;
      context: number;
      cacheBytes: number;
      notes: readonly string[];
    },
    f: BackendFormat,
  ) =>
    `Estimación declarada: los pesos se aproximan al tamaño del archivo del modelo (${f.gib(p.weightsBytes)} GB). Habitación de VRAM = VRAM de las tarjetas elegidas (${f.gib(p.vramBytes)} GB) − reservas (${f.raw(p.vramReserveMib)} MiB por tarjeta + ${f.raw(p.peerReserveMib)} MiB por peer). Habitación de RAM = RAM disponible (${f.gib(p.ramBytes)} GB) − ${f.raw(p.ramReserveMib)} MiB de reserva − ${f.raw(p.poolMib)} MiB de checkpoint-pool. La caché de conversación es ${p.cache.join(" + ")} = ${f.bytes(p.positionBytes)} bytes por posición × contexto (${f.count(p.context)} tokens, una petición a la vez): unos ${f.gib(p.cacheBytes)} GB. ${p.notes.join(" ")} El contexto se propone como el mayor escalón redondo que cabe. Certeza: ESTIMADO —ninguna cifra es una medida; el motor decide la colocación real al arrancar.`,
  "guided.estimate.perCell": (
    p: { cellBytes: number; layers: number; positionBytes: number },
    f: BackendFormat,
  ) =>
    `${f.bytes(p.cellBytes)} bytes por celda × ${f.raw(p.layers)} capas de atención documentadas = ${f.bytes(p.positionBytes)} bytes por posición`,
  "guided.estimate.perPosition": (p: { bytes: number }, f: BackendFormat) =>
    `${f.bytes(p.bytes)} bytes por posición (la cifra documentada ya cubre todas las capas de atención)`,
  "guided.estimate.draft": (p: { bytes: number }, f: BackendFormat) =>
    `${f.bytes(p.bytes)} bytes del KV del borrador documentado por la guía`,
  "guided.estimate.cacheSplit": (
    p: { minCells: number; cells: number; cardBytes: number; ramBytes: number },
    f: BackendFormat,
  ) =>
    `Con kv-resident 0 todo el KV viviría en las tarjetas; como no cabe entero en VRAM y esta familia documenta kv-resident (mínimo ${f.count(p.minCells)} celdas), se proponen ${f.count(p.cells)} celdas residentes en VRAM: la conversación que va a las tarjetas son ${f.count(p.cardBytes)} bytes (unos ${f.gib1(p.cardBytes)} GB) y la que va a RAM fijada son ${f.count(p.ramBytes)} bytes (unos ${f.gib1(p.ramBytes)} GB) —se cuentan en el nivel RAM, respetando ram-reserve.`,
  "guided.estimate.cacheOnCards": (p: { bytes: number }, f: BackendFormat) =>
    `Con kv-resident 0 todo el KV vive en las tarjetas: unos ${f.gib(p.bytes)} GB de conversación van a VRAM (nada a RAM).`,
  "guided.estimate.sections": (
    p: {
      coreBytes: number;
      drafterBytes: number;
      unclassifiedBytes: number;
      expertsBytes: number;
      ngramBytes: number;
      visionBytes: number;
    },
    f: BackendFormat,
  ) =>
    `Colocación por tamaños de sección REALES (leídos de la cabecera del archivo del modelo —HECHO del equipo— y clasificados por los roles documentados de la familia): núcleo ${f.gib(p.coreBytes)} GB, borrador ${f.gib(p.drafterBytes)} GB, sin clasificar ${f.gib(p.unclassifiedBytes)} GB (declarado: se cuenta prudentemente en tarjetas), expertos ${f.gib(p.expertsBytes)} GB, tabla n-gram ${f.gib(p.ngramBytes)} GB, torre de visión ${f.gib(p.visionBytes)} GB (apagada por defecto: no se coloca).`,
  "guided.estimate.policyAllOnCards":
    "Política de VELOCIDAD aplicada: todo el núcleo y todos los expertos en tarjetas, con el mayor escalón de contexto cuyo KV quepa a su lado (kv-resident 0).",
  "guided.estimate.policyCacheSpilled": (p: { minContext: number; cells: number }, f: BackendFormat) =>
    `La configuración más rápida no dejaba al menos ${f.count(p.minContext)} de contexto: la caché se desbordó a RAM fijada (kv-resident ${f.count(p.cells)}).`,
  "guided.estimate.policyExpertsSpilled": (p: { minContext: number; bytes: number }, f: BackendFormat) =>
    `Ni la configuración rápida ni el desborde de la caché alcanzaban ${f.count(p.minContext)}: se movieron expertos a RAM (${f.gib(p.bytes)} GB), último recurso a costa de velocidad.`,
  "guided.estimate.policyBestEffort": (p: { minContext: number; context: number }, f: BackendFormat) =>
    `Ninguna combinación alcanzaba ${f.count(p.minContext)}: contexto por defecto documentado (${f.count(p.context)}).`,
  "guided.estimate.ngramInRam": (p: { bytes: number }, f: BackendFormat) =>
    `La tabla n-gram (${f.gib(p.bytes)} GB de ${f.gib(p.bytes)} GB leídos de la cabecera) se fija en RAM por ser el disco mecánico (\`ple-io ram\`).`,
  "guided.estimate.ngramOnDisk": (p: { bytes: number }, f: BackendFormat) =>
    `La tabla n-gram (${f.gib(p.bytes)} GB leídos de la cabecera) se lee del disco con \`ple-io direct\`: no ocupa VRAM ni RAM propias.`,
  "guided.estimate.alternative": (p: { expertsBytes: number; context: number }, f: BackendFormat) =>
    `Alternativa «más contexto a cambio de velocidad» (NO aplicada; la política del modo sencillo prioriza la velocidad): moviendo unos ${f.gib(p.expertsBytes)} GB de expertos a RAM se libera VRAM para la caché y el contexto podría llegar a ${f.count(p.context)} tokens, a costa de velocidad (el motor lee y reordena los expertos desde la RAM).`,
  "guided.estimate.noSections":
    "Sin tamaños de sección utilizables para esta familia (sin roles documentados o no legibles): los pesos se aproximan al tamaño del archivo (estimación declarada) y el veredicto NO afirma encaje ni desencaje.",
  "guided.estimate.incomplete":
    "Estimación incompleta: algún hecho del equipo no es legible (pesos, VRAM o RAM); las cifras del reparto que no se puedan calcular se declaran ausentes y no se afirma un veredicto de encaje.",

  // Resumen llano (Sencillo).
  "guided.summary.cardsUnknown":
    "No pudimos comprobar tus tarjetas gráficas: el motor usará la tarjeta principal.",
  "guided.summary.cards": (p: { cards: number }, f: BackendFormat) =>
    p.cards === 1
      ? "Usaremos tu tarjeta gráfica NVIDIA."
      : `Usaremos tus ${f.raw(p.cards)} tarjetas gráficas NVIDIA.`,
  "guided.summary.cardsNamed": (p: { cards: number; names: string }, f: BackendFormat) =>
    p.cards === 1
      ? `Usaremos tu tarjeta gráfica NVIDIA (${p.names}).`
      : `Usaremos tus ${f.raw(p.cards)} tarjetas gráficas NVIDIA (${p.names}).`,
  "guided.summary.excluded": (p: { reason: string }) => `No usaremos la tarjeta: ${p.reason}.`,
  "guided.summary.excludedNamed": (p: { name: string; reason: string }) =>
    `No usaremos «${p.name}» la tarjeta: ${p.reason}.`,
  "guided.summary.context": (p: { tokens: number; pages: number }, f: BackendFormat) =>
    `Podrás mantener conversaciones de hasta ${f.count(p.tokens)} tokens (unas ${f.count(p.pages)} páginas).`,
  "guided.summary.estimates":
    "Las cifras son estimaciones: la memoria de trabajo crece con cada conversación. Podrás ajustarlo en el modo avanzado.",

  // Avisos de la propuesta.
  "guided.warning.pythonNotDerived":
    "No se pudo derivar el intérprete Python junto a la instalación: el perfil lo dejará sin ruta y el arranque pedirá que se indique a mano.",
  "guided.warning.pythonMissing": (p: { path: string }) =>
    `No se encontró el intérprete Python de la instalación (${p.path}): la preparación puede estar a medias; Prepáralo desde «Versiones» (en «Motores») antes de arrancar.`,
  "guided.warning.headerTruncated":
    "El archivo del modelo es más pequeño que la cabecera documentada de un paquete Basalt (64 KiB): parece truncado. La familia se reconoce por el nombre, pero el motor verificará el archivo al arrancar.",
  "guided.warning.headerUnrecognized":
    "La cabecera del archivo del modelo no es la de un paquete Basalt v2 documentada (magia `BASALTMF`). La familia se reconoce por el nombre, pero el archivo puede estar corrupto o renombrado; el motor lo verificará al arrancar.",
  "guided.warning.headerNotChecked":
    "No se pudo comprobar la cabecera del archivo del modelo (no se afirma que sea un paquete Basalt válido); la familia se reconoce por el nombre.",
  "guided.warning.sectionSizes": (p: { note: string }) =>
    `No se pudieron leer los tamaños por sección del archivo del modelo: ${p.note} La propuesta usará la estimación por tamaño de archivo (declarada).`,
  "guided.warning.diskKind":
    "No se pudo determinar el tipo del disco donde vive el modelo (SSD o mecánico): se declara desconocido y se usa el valor por defecto documentado.",
  "guided.warning.diskFree":
    "No se pudo leer el espacio libre del disco donde vive el modelo: el nivel SSD del reparto queda sin cifra (declarado).",
  "guided.warning.hddNeedsRam":
    "El modelo vive en un disco mecánico y la documentación exige que la tabla de n-gramas se fije en RAM (`--ple-io ram`) para este modelo: se propone ese valor; ocupará RAM durante el servicio.",
  "guided.warning.kvUnknown": (p: { kv: string; model: string; context: number }, f: BackendFormat) =>
    kvUnknown(p, f),
  "guided.warning.kvUnknownRaise": (p: { kv: string; model: string; context: number }, f: BackendFormat) =>
    `${kvUnknown(p, f)} Podrás subirlo a mano en el modo avanzado.`,
  "guided.warning.kvRoomUnknown": (p: { context: number }, f: BackendFormat) =>
    `No se pudo calcular la habitación de KV del plan (hechos del equipo incompletos): el contexto se queda en el valor por defecto documentado (${f.count(p.context)}).`,
  "guided.warning.noContextStep": (p: { model: string; context: number }, f: BackendFormat) =>
    `Ningún escalón de contexto cabe en el plan para ${p.model}: se queda en el valor por defecto documentado (${f.count(p.context)}).`,
  "guided.warning.noManifest":
    "No se pudo cargar el manifiesto del motor: la compatibilidad de las tarjetas con el paquete no se pudo comprobar (se incluyen todas las NVIDIA detectadas; el motor lo verificará al arrancar).",
  "guided.warning.cardsNotProbed":
    "No se pudieron sondear las tarjetas gráficas de este equipo: no se afirma que no haya; el motor usará la tarjeta principal (valor por defecto documentado).",
  "guided.warning.modelSize":
    "No se pudo leer el tamaño del archivo del modelo: la estimación de memoria no se realizó (no se afirma que quepa ni que no quepa).",
  "guided.warning.cardMemory":
    "Alguna de las tarjetas elegidas no reporta su memoria: la estimación de memoria no incluye su VRAM (declarado).",
  "guided.warning.ram":
    "No se pudo leer la memoria (RAM) disponible del equipo: la estimación de memoria es incompleta (declarado).",
  "guided.warning.manifestInvalid": (p: { error: string }) =>
    `El manifiesto del motor «basalt» es inválido (${p.error}): la compatibilidad de las tarjetas con el paquete no se comprueba.`,
  "guided.warning.manifestMissing":
    "El motor «basalt» no tiene manifiesto: la compatibilidad de las tarjetas con el paquete no se comprueba.",

  // Por qué no hay tamaños por sección.
  "guided.header.tooManySections": (p: { sections: number; max: number }, f: BackendFormat) =>
    `la cabecera declara ${f.raw(p.sections)} secciones y el formato documentado admite como máximo ${f.raw(p.max)}: tabla no válida, no se leen tamaños por sección.`,
  "guided.header.incomplete": (p: { headerBytes: number }, f: BackendFormat) =>
    `el archivo es más pequeño que la cabecera documentada de un paquete Basalt (${f.count(p.headerBytes)} bytes): cabecera incompleta, no se leen tamaños por sección.`,
  "guided.header.truncated": (p: { realBytes: number; declaredBytes: number }, f: BackendFormat) =>
    `el archivo es más pequeño que lo que su cabecera declara (${f.count(p.realBytes)} de ${f.count(p.declaredBytes)} bytes): truncado respecto a la cabecera, no se leen tamaños por sección.`,
  "guided.header.namePadding": (p: { entry: number }, f: BackendFormat) =>
    `la entrada ${f.count(p.entry)} de la tabla de secciones no tiene un nombre NUL-relleno válido: no se leen tamaños por sección.`,
  "guided.header.nameUnreadable": (p: { entry: number }, f: BackendFormat) =>
    `la entrada ${f.count(p.entry)} de la tabla de secciones tiene un nombre UTF-8 vacío o ilegible: no se leen tamaños por sección.`,
  "guided.header.nameRepeated": (p: { name: string }) =>
    `la tabla de secciones repite el nombre «${p.name}»: tabla no válida, no se leen tamaños por sección.`,
  "guided.header.outOfFile": (
    p: { name: string; offset: number; sizeBytes: number; fileBytes: number },
    f: BackendFormat,
  ) =>
    `la sección «${p.name}» apunta fuera del archivo (offset ${f.count(p.offset)} + tamaño ${f.count(p.sizeBytes)} bytes, archivo declarado de ${f.count(p.fileBytes)} bytes): no se leen tamaños por sección.`,
  "guided.header.notPublished":
    "la tabla A no trae tamaños de sección publicados para este paquete",

  // Avisos de la búsqueda de modelos.
  "guided.scan.profileOutOfScope": (p: { path: string; reason: string }) =>
    `La ruta de modelo de un perfil «${p.path}» queda fuera del ámbito autorizado: ${p.reason}.`,
  "guided.scan.profileModelMissing": (p: { path: string }) =>
    `La ruta de modelo de un perfil «${p.path}» ya no existe en este equipo; se omitió.`,
  "guided.scan.tooManyFolders": (p: { max: number }, f: BackendFormat) =>
    `Se pidieron más de ${f.raw(p.max)} carpetas: solo se procesaron las primeras ${f.raw(p.max)}.`,
  "guided.scan.modelLimit": (p: { max: number }, f: BackendFormat) =>
    `Se alcanzó el límite de ${f.raw(p.max)} modelos por informe; puede quedar contenido sin listar.`,
  "guided.scan.folderOutOfScope": (p: { path: string; reason: string }) =>
    `La carpeta «${p.path}» queda fuera del ámbito autorizado: ${p.reason}.`,
  "guided.scan.folderUnreadable": (p: { path: string }) => `La carpeta «${p.path}» no se pudo leer.`,
  "guided.scan.subfolderUnreadable": (p: { path: string }) => `No se pudo leer la carpeta «${p.path}».`,
  "guided.scan.linkSkipped": (p: { path: string }) =>
    `«${p.path}» es un punto de reanálisis (enlace o junction) y quedaría fuera del ámbito autorizado; se omitió.`,
  "guided.scan.limitReached": (p: { path: string }) =>
    `La búsqueda en «${p.path}» alcanzó sus límites (profundidad, directorios o entradas); puede quedar contenido sin examinar.`,
  "guided.scan.timeLimit": (p: { path: string; seconds: number }, f: BackendFormat) =>
    `La búsqueda en «${p.path}» se detuvo a los ${f.raw(p.seconds)} segundos (límite por carpeta); lo encontrado hasta entonces se conserva y puede quedar contenido sin examinar.`,
  "guided.scan.totalTimeLimit": (p: { path: string; seconds: number }, f: BackendFormat) =>
    `La carpeta «${p.path}» no se examinó: la búsqueda ya había usado sus ${f.raw(p.seconds)} segundos en total.`,
  "guided.scan.profilesUnreadable": (p: { error: string }) =>
    `No se pudieron leer los perfiles guardados (${p.error}); sus rutas de modelo no se incluyen.`,

  // Por qué una ruta queda fuera del ámbito autorizado.
  "scope.reason.relative": "es una ruta relativa (no hay ámbito local demostrable)",
  "scope.reason.network": "es un recurso de red",
  "scope.reason.remoteDrive": "reside en una unidad remota",
  "scope.reason.unknownDrive": "reside en una unidad cuyo tipo no es demostrablemente local",
  "scope.reason.link": (p: { path: string }) =>
    `atraviesa «${p.path}», un enlace o junction que permitiría salir del ámbito autorizado`,
  "scope.reason.unverifiable": (p: { path: string }) =>
    `atraviesa «${p.path}», cuyo estado no pudo comprobarse de forma segura`,

  // ── Asistente de Strata (4b-2) ──────────────────────────────────────
  // Encaje en memoria de cada modelo del catálogo.
  "strata.fit.nvidiaMissing":
    "Este modelo solo se ejecuta en tarjetas NVIDIA y este equipo no tiene ninguna verificada.",
  "strata.fit.nvidiaUnverified":
    "Este modelo solo se ejecuta en tarjetas NVIDIA; la detección de GPUs de este equipo no concluyó: sin verificar.",
  "strata.fit.ramVramUnknown": (p: { neededGb: number }, f: BackendFormat) =>
    `Requiere ${f.gb(p.neededGb)} GB entre RAM y VRAM; faltan hechos del equipo (RAM o VRAM no legibles): sin verificar.`,
  "strata.fit.ramVramFits": (
    p: { neededGb: number; reserve: string; totalGb: number },
    f: BackendFormat,
  ) =>
    `Requiere ${f.gb(p.neededGb)} GB entre RAM y VRAM (cifra documentada), más ${p.reserve}; este equipo tiene ${f.gb(p.totalGb)} GB (RAM + VRAM dedicada).`,
  "strata.fit.ramVramLacks": (
    p: { neededGb: number; reserve: string; totalGb: number },
    f: BackendFormat,
  ) =>
    `Requiere ${f.gb(p.neededGb)} GB entre RAM y VRAM (cifra documentada), más ${p.reserve}; este equipo tiene ${f.gb(p.totalGb)} GB: ${NO_CABE}.`,
  // ── system/room.rs ──
  "room.error.unavailable": "No se ha podido mirar qué programas hay abiertos.",
  "room.error.busy": "Espera a que termine de cerrarse el otro programa.",
  "room.error.gone": "Ese programa ya no está abierto, o no se puede cerrar desde aquí.",
  // Lo que se queda Windows, y de dónde sale la cifra.
  "strata.reserve.measured": (p: { gb: number }, f: BackendFormat) =>
    `los ${f.gb(p.gb)} GB que usan ahora Windows, sus servicios y los controladores (medido en este equipo)`,
  "strata.reserve.least": (p: { gb: number; measuredGb: number }, f: BackendFormat) =>
    `${f.gb(p.gb)} GB para Windows (ahora usa ${f.gb(p.measuredGb)}, pero puede necesitar más)`,
  "strata.reserve.assumed": (p: { gb: number }, f: BackendFormat) =>
    `${f.gb(p.gb)} GB para Windows y los demás programas (supuesto: no se ha podido medir)`,
  "strata.fit.ramUnknown": (p: { neededGb: number }, f: BackendFormat) =>
    `Requiere ${f.gb(p.neededGb)} GB de RAM (cifra documentada); la RAM de este equipo no es legible: sin verificar.`,
  "strata.fit.ramFits": (p: { neededGb: number; ramGb: number }, f: BackendFormat) =>
    `Requiere ${f.gb(p.neededGb)} GB de RAM (cifra documentada); este equipo tiene ${f.gb(p.ramGb)} GB.`,
  "strata.fit.ramLacks": (p: { neededGb: number; ramGb: number }, f: BackendFormat) =>
    `Requiere ${f.gb(p.neededGb)} GB de RAM (cifra documentada); este equipo tiene ${f.gb(p.ramGb)} GB: ${NO_CABE}.`,
  "strata.fit.expertsUnknown": (p: { expertsGb: number; headroomGb: number }, f: BackendFormat) =>
    `Regla documentada: RAM ≥ ${f.gb(p.expertsGb)} GB de expertos + ${f.gb(p.headroomGb)} GB de margen; la RAM de este equipo no es legible: sin verificar.`,
  "strata.fit.expertsFits": (p: ExpertsFit, f: BackendFormat) => expertsRule(p, f),
  "strata.fit.expertsLacks": (p: ExpertsFit, f: BackendFormat) =>
    `${expertsRule(p, f)} Con poca RAM, setup puede leer expertos desde el SSD (mucho más lento) —decisión del setup de Strata, no de esta app.`,
  "strata.fit.ramGpuUnknown": (p: { ramNeededGb: number; gpuNeededGb: number }, f: BackendFormat) =>
    `Requiere ${f.gb(p.ramNeededGb)} GB de RAM y ${f.gb(p.gpuNeededGb)}+ GB de GPU (cifras documentadas); faltan hechos del equipo: sin verificar.`,
  "strata.fit.ramGpuFits": (p: RamGpuFit, f: BackendFormat) => `${ramGpu(p, f)}.`,
  "strata.fit.ramGpuLacks": (p: RamGpuFit, f: BackendFormat) => `${ramGpu(p, f)}: ${NO_CABE}.`,
  "strata.fit.ramOrUnifiedRamFits": (p: RamOrUnified & { ramGb: number }, f: BackendFormat) =>
    `${ramOrUnified(p, f)}; este equipo tiene ${f.gb(p.ramGb)} GB de RAM.`,
  "strata.fit.ramOrUnifiedFits": (p: RamOrUnified & { unifiedGb: number }, f: BackendFormat) =>
    `${ramOrUnified(p, f)}; este equipo tiene ${f.gb(p.unifiedGb)} GB de memoria unificada.`,
  "strata.fit.ramOrUnifiedLacks": (p: RamOrUnified & { ramGb: number }, f: BackendFormat) =>
    `${ramOrUnified(p, f)}; este equipo tiene ${f.gb(p.ramGb)} GB de RAM y la memoria unificada no es legible o no alcanza: ${NO_CABE}.`,
  "strata.fit.ramOrUnifiedLacksNoUnified": (p: RamOrUnified & { ramGb: number }, f: BackendFormat) =>
    `${ramOrUnified(p, f)}; este equipo tiene ${f.gb(p.ramGb)} GB de RAM ${SIN_UNIFICADA}: ${NO_CABE}.`,
  "strata.fit.ramOrUnifiedUnknown": (p: RamOrUnified, f: BackendFormat) =>
    `${ramOrUnified(p, f)}; la RAM de este equipo no es legible: sin verificar.`,
  "strata.fit.gpuFits": (p: { requirement: string; vramGb: number }, f: BackendFormat) =>
    `Requiere ${p.requirement} (cifras documentadas); este equipo tiene ${f.gb(p.vramGb)} GB de VRAM dedicada.`,
  "strata.fit.gpuUnifiedFits": (p: { requirement: string; unifiedGb: number }, f: BackendFormat) =>
    `Requiere ${p.requirement} (cifras documentadas); este equipo tiene ${f.gb(p.unifiedGb)} GB de memoria unificada.`,
  "strata.fit.gpuShared": (p: { neededGb: number; vramGb: number; ramGb: number }, f: BackendFormat) =>
    `Entero pide ${f.gb(p.neededGb)} GB de GPU y este equipo tiene ${f.gb(p.vramGb)} GB de VRAM: el resto irá en la RAM (tiene ${f.gb(p.ramGb)} GB).`,
  "strata.fit.gpuLacks": (p: { requirement: string; vramGb: number }, f: BackendFormat) =>
    `Requiere ${p.requirement} (cifras documentadas); este equipo tiene ${f.gb(p.vramGb)} GB de VRAM dedicada: ${NO_CABE} ${HIBRIDOS}.`,
  "strata.fit.gpuLacksNoUnified": (p: { requirement: string; vramGb: number }, f: BackendFormat) =>
    `Requiere ${p.requirement} (cifras documentadas); este equipo tiene ${f.gb(p.vramGb)} GB de VRAM dedicada ${SIN_UNIFICADA}: ${NO_CABE} ${HIBRIDOS}.`,
  "strata.fit.gpuUnknown": (p: { requirement: string }) =>
    `Requiere ${p.requirement} (cifras documentadas); la VRAM de este equipo no es legible: sin verificar.`,
  "strata.requirement.gpu": (p: { gpuGb: number }, f: BackendFormat) => `${f.gb(p.gpuGb)} GB de GPU`,
  "strata.requirement.gpuOrUnified": (p: { gpuGb: number; unifiedGb: number }, f: BackendFormat) =>
    `${f.gb(p.gpuGb)} GB de GPU o ${f.gb(p.unifiedGb)} GB de memoria unificada`,

  // Espacio para la descarga.
  "strata.space.undocumented":
    "La fuente no documenta el tamaño de descarga de este modelo: el espacio no se puede comprobar.",
  "strata.space.unknown": (p: { totalGb: number }, f: BackendFormat) =>
    `Descarga documentada: ~${f.gb(p.totalGb)} GB. El espacio libre del destino no es determinable: sin verificar.`,
  "strata.space.fits": (p: { totalGb: number; freeGb: number }, f: BackendFormat) =>
    `Descarga documentada: ~${f.gb(p.totalGb)} GB; el destino tiene ~${f.gb(p.freeGb)} GB libres.`,
  "strata.space.lacks": (p: { totalGb: number; freeGb: number }, f: BackendFormat) =>
    `Descarga documentada: ~${f.gb(p.totalGb)} GB; el destino tiene solo ~${f.gb(p.freeGb)} GB libres: la descarga no cabe.`,
  "strata.space.fitsWithCopy": (
    p: { totalGb: number; copyGb: number; freeGb: number },
    f: BackendFormat,
  ) =>
    `Descarga documentada: ~${f.gb(p.totalGb)} GB, más una copia de ~${f.gb(p.copyGb)} GB que se escribe al prepararlo en equipos con poca RAM; el destino tiene ~${f.gb(p.freeGb)} GB libres.`,
  "strata.space.lacksWithCopy": (
    p: { totalGb: number; copyGb: number; freeGb: number },
    f: BackendFormat,
  ) =>
    `Descarga documentada: ~${f.gb(p.totalGb)} GB, más una copia de ~${f.gb(p.copyGb)} GB que se escribe al prepararlo en equipos con poca RAM; el destino tiene solo ~${f.gb(p.freeGb)} GB libres: no cabe.`,

  // Avisos de la búsqueda de modelos ya presentes.
  "strata.scan.noLocalAppData":
    "LOCALAPPDATA no está declarado en el entorno: no se puede determinar la carpeta de instalación compartida de Strata.",
  "strata.scan.truncated":
    "hay más run configs que el tope listado: la lista se truncó (el conteo por lugar es real).",
  "strata.scan.unreadable": (p: { path: string }) =>
    `la run config ${p.path} no se pudo leer como objeto JSON y se omite de la lista.`,

  // Plan de tarjetas.
  "strata.card.named": (p: { name: string; number: number }, f: BackendFormat) =>
    `${p.name}, tarjeta ${f.raw(p.number)}`,
  "strata.card.unnamed": (p: { number: number }, f: BackendFormat) =>
    `nombre no legible, tarjeta ${f.raw(p.number)}`,
  "strata.cards.none":
    "No se ha visto en este equipo una tarjeta NVIDIA o AMD con VRAM legible: la elección de tarjetas queda para el instalador de Strata (su política documentada).",
  "strata.cards.onlyOne": (p: { card: string; vramGb: number; requirementGb: number }, f: BackendFormat) =>
    `Usaremos una tarjeta: así el modelo responde más rápido. Es la única tarjeta de este equipo (${p.card}), con ${f.gb(p.vramGb)} GB de VRAM; el requisito documentado es ~${f.gb(p.requirementGb)} GB de GPU.`,
  "strata.cards.onlyOneNoRequirement": (p: { card: string; vramGb: number }, f: BackendFormat) =>
    `Usaremos una tarjeta: así el modelo responde más rápido. Es la única tarjeta de este equipo (${p.card}), con ${f.gb(p.vramGb)} GB de VRAM; este modelo no documenta un requisito de GPU concreto.`,
  "strata.cards.noRequirement":
    "Este modelo no documenta un requisito de GPU concreto: la elección de tarjetas queda para el instalador de Strata (su política documentada: reparte entre tarjetas cuando pueden compartir el modelo).",
  "strata.cards.tooBig": (p: { requirementGb: number; maxVramGb: number }, f: BackendFormat) =>
    `El modelo no cabe en una sola tarjeta: el requisito documentado es ~${f.gb(p.requirementGb)} GB de GPU y la mayor tarjeta de este equipo tiene ${f.gb(p.maxVramGb)} GB. Usaremos las tarjetas como las elige Strata (reparto entre tarjetas).`,
  "strata.cards.primary": (p: { requirementGb: number; card: string; vramGb: number }, f: BackendFormat) =>
    `Usaremos una tarjeta: así el modelo responde más rápido. El requisito documentado es ~${f.gb(p.requirementGb)} GB de GPU y la tarjeta principal que recomienda Strata (${p.card}) tiene ${f.gb(p.vramGb)} GB. Las demás tarjetas se quedan sin usar para este modelo.`,

  // Nota de cada modelo del catálogo (cifras de su documentación).
  "strata.note.qwenQ20":
    "RAM+VRAM del modelo: 37,6 GB. Con poca RAM, setup puede leer expertos desde el SSD (mucho más lento); un PC de 32 GB con GPU de 24 GB lo ejecuta en modo de poca RAM.",
  "strata.note.qwenIQ2XS":
    "RAM+VRAM del modelo: 39,2 GB. Con poca RAM, setup puede leer expertos desde el SSD (mucho más lento); un PC de 32 GB con GPU de 24 GB lo ejecuta en modo de poca RAM.",
  "strata.note.qwenIQ3XXS":
    "RAM+VRAM del modelo: 47,0 GB. Con poca RAM, setup puede leer expertos desde el SSD (mucho más lento).",
  "strata.note.qwenIQ3S":
    "RAM+VRAM del modelo: 54,8 GB; la mejor calidad (iguala al modelo completo). Necesita un PC de 64 GB con poco más abierto.",
  "strata.note.coderIQ1M":
    "Mitad de los expertos (código, herramientas e imágenes): alrededor de 32 GB de RAM con una GPU adecuada; más débil fuera del código. Un PC de 32 GB con GPU de 12–16 GB lo ejecuta en modo de poca RAM.",
  "strata.note.swiftIQ2XS":
    "Piensa mucho menos antes de responder, con calidad similar: velocidad por token y RAM igualan al mismo tamaño del original (IQ2_XS de qwen: RAM+VRAM 39,2 GB).",
  "strata.note.unslothUDIQ4XS":
    "RAM para todos los expertos: ~72 GB. Con menos RAM, setup mantiene los expertos que caben y lee el resto desde el SSD (mucho más lento).",
  "strata.note.unslothUDQ4KXL":
    "RAM para todos los expertos: ~88 GB. Con menos RAM, lee el resto desde el SSD (mucho más lento).",
  "strata.note.unslothUDQ5KXL":
    "RAM para todos los expertos: ~108 GB. Con menos RAM, lee el resto desde el SSD (mucho más lento).",
  "strata.note.unslothUDQ6KXL":
    "RAM para todos los expertos: ~118 GB. Con menos RAM, lee el resto desde el SSD (mucho más lento).",
  "strata.note.unslothQ80":
    "RAM para todos los expertos: ~136 GB (la calidad de referencia). Para PCs de ~192 GB.",
  "strata.note.gyroGyroS":
    "La descarga incluye la tabla n-gram de 28 GB (se lee desde el SSD y NO se cuenta en el encaje). La opción más pequeña, para PCs con poca memoria; calidad menor que los tamaños de 2–3 bit.",
  "strata.note.gyroGyroM":
    "La descarga incluye la tabla n-gram de 28 GB (no se cuenta en el encaje). Calidad ~IQ3_XXS con ~20% menos de VRAM; decodifica ~16–21% más lento que Q2_0 en tarjetas de 12 GB.",
  "strata.note.nvfp4NVFP4":
    "Solo tarjetas NVIDIA (~80 GB de RAM para mantener todos los expertos en RAM). RTX 50: núcleos FP4; otras NVIDIA: precisión de 8 bit. Lee imágenes con el lector del modelo original.",
  "strata.note.nvfp4NVFP4NVIDIA":
    "Checkpoint propio de NVIDIA (redondeo simple): mismo tamaño y velocidad que NVFP4. Solo tarjetas NVIDIA.",
  "strata.note.nvfp4NVFP4QAD":
    "Ligeramente más rápido en prompts cortos. La descarga (102 GB) se convierte una vez en un pack de Strata en el PC (~20–40 min): ~110 GB más de disco mientras corre (los 102 GB pueden borrarse después). Solo tarjetas NVIDIA.",
  "strata.note.qwen36UDQ4KXL":
    "RAM planificada por setup: 32 GB (cifra de planificación, NO promesa de que toda máquina con esa RAM lo ejecuta cómodo). El lector de imágenes añade 0,9 GB (la app descarga con visión apagada). En tarjetas que no sostienen la mayoría de expertos (p. ej. 12–16 GB), la arena de expertos host vive en la RAM del sistema.",
  "strata.note.qwen36UDQ6KXL":
    "RAM planificada por setup: 44 GB (cifra de planificación, no promesa). El lector de imágenes añade 0,9 GB (la app descarga con visión apagada).",
  "strata.note.qwen36Q80":
    "RAM planificada por setup: 52 GB (la más cercana al modelo completo). El lector de imágenes añade 0,9 GB (la app descarga con visión apagada).",
  "strata.note.ornithQ4KM":
    "RAM planificada por setup: 21,7 GB (misma regla híbrida que qwen36). El lector de imágenes (0,9 GB) SE DESCARGA con el modelo.",
  "strata.note.ornithQ5KM":
    "RAM planificada por setup: 25,3 GB. El lector de imágenes (0,9 GB) se descarga con el modelo.",
  "strata.note.ornithQ6K":
    "RAM planificada por setup: 29,2 GB. El lector de imágenes (0,9 GB) se descarga con el modelo.",
  "strata.note.ornithQ80":
    "RAM planificada por setup: 37,8 GB (la más cercana al modelo completo). El lector de imágenes (0,9 GB) se descarga con el modelo.",
  "strata.note.hy4FlashSQ64":
    "Memoria planificada: 64 GB de RAM + tarjeta de 8 GB o más. El shard Engram (67,6 GB) se descarga y se lee desde el SSD (nunca se carga en memoria). Con menos memoria corre más lento leyendo parte desde el SSD. Visión opcional: shard de 0,93 GB (la app descarga con visión apagada).",
  "strata.note.hy4FlashSQ96":
    "Memoria planificada: 96 GB de RAM o un PC de 128 GB de memoria unificada. El shard Engram (67,6 GB) se descarga y se lee desde el SSD. Visión opcional: shard de 0,93 GB.",
  "strata.note.hy4FlashSQ128":
    "Memoria planificada: 128 GB de RAM o un PC de 128 GB de memoria unificada (la más cercana al modelo completo). El shard Engram (67,6 GB) se descarga y se lee desde el SSD. Visión opcional: shard de 0,93 GB.",
  "strata.note.inkling2MiniSQ20":
    "Hardware típico documentado: tarjeta de 24 GB o 32+ GB unificada. La descarga de TODA construcción incluye el shard Vision (0,64 GB) y el archivo DFlash 2 (0,55 GB). Los niveles de «cuánto piensa» son ajustes de chat.",
  "strata.note.inkling2MiniSQ15":
    "Hardware típico documentado: tarjeta de 16 GB, Mac de 24 GB o híbrida de 12 GB (la calidad principal). La descarga de TODA construcción incluye Vision (0,64 GB) + DFlash 2 (0,55 GB).",
  "strata.note.inkling2MiniSQ10":
    "Hardware típico documentado: tarjeta de 12 GB, Mac de 16 GB o híbrida de 4–8 GB (construcción compacta de alta velocidad). La descarga de TODA construcción incluye Vision (0,64 GB) + DFlash 2 (0,55 GB).",
  "strata.note.inkling2MiniGSQRCOIQ3S":
    "Hardware típico documentado: GPU de 12–16 GB o RAM híbrida (rango: se toma el extremo inferior documentado, conservador). Conserva el 99,2% del promedio de tareas del modelo base. La descarga incluye Vision (0,64 GB) + DFlash 2 (0,55 GB).",
  "strata.note.inkling2MiniUDQ4KXL":
    "Hardware típico documentado: GPU de 16–24 GB o RAM híbrida (rango: se toma el extremo inferior documentado, conservador). Soporte básico. La descarga incluye Vision (0,64 GB) + DFlash 2 (0,55 GB).",
};
