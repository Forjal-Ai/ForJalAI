/**
 * Rendimiento (T6, fase 4). Español: la fuente. Sencillo sin jerga; «token»
 * se explica la primera vez, como en «Empezar» (lo comprueba la auditoría de
 * `performancePage.test.tsx`).
 */

const answers = (count: number) => (count === 1 ? "1 respuesta" : `${count} respuestas`);

export const performance = {
  description: "A qué velocidad responden los modelos en este equipo, según lo que ya has usado.",
  loading: "Leyendo tus respuestas…",
  desktopOnly: "Esta página solo tiene datos en la app de escritorio.",
  loadFailed: "No se han podido leer las cifras",
  retry: "Volver a intentarlo",
  refresh: "Actualizar",

  /* Sin respuestas */
  emptyTitle: "Todavía no hay nada que medir",
  emptyText: "Las cifras salen de las respuestas de tus conversaciones. Habla con un modelo y vuelve aquí.",
  goToChat: "Ir al chat",

  /* Resumen */
  summary: "Resumen",
  measured: "Respuestas medidas",
  measuredOf: (count: number) => (count === 1 ? "de 1 completa" : `de ${count} completas`),
  promptRead: "Lectura de la pregunta",
  promptReadHint:
    "Lo que suele tardar el motor en leer lo que le escribes. No es la espera hasta la primera palabra: ese dato no se guarda.",
  promptReadMissing: (min: number) => `Hacen falta ${min} respuestas que traigan este dato.`,
  failed: "Con error",
  failedHint: "Respuestas que fallaron o se cortaron.",
  cancelled: (count: number) => (count === 1 ? "Además, detuviste 1." : `Además, detuviste ${count}.`),
  noData: "sin dato",

  /* Velocidad por modelo */
  speedTitle: "Velocidad habitual por modelo",
  speedSimple:
    "Cuánto escribe cada modelo en este equipo, en tokens por segundo (un token es un trozo de palabra). Es la velocidad que usa «Empezar» para recomendarte modelos.",
  speedAdvanced: (window: number, min: number, minTokens: number) =>
    `Mediana de las últimas ${window} respuestas de cada modelo, con ${min} como mínimo y sin contar las de menos de ${minTokens} tokens. Es la misma cifra que usa el recomendador.`,
  noModels: "Todavía no hay respuestas completas.",
  elsewhere: (count: number) =>
    `No ${count === 1 ? "cuenta la respuesta" : `cuentan las ${count} respuestas`} de cuando ForJalAI estaba en otro equipo o con otra tarjeta: allí iba a otra velocidad. Aquí salen los modelos según los vas usando.`,
  speedOf: (figure: string) => `${figure} tokens por segundo`,
  answers,
  usedOf: (used: number, total: number) => `calculada con ${used} de ${total} respuestas`,
  missing: (count: number) =>
    count === 1 ? "Falta 1 respuesta más para calcularla." : `Faltan ${count} respuestas más para calcularla.`,
  notCounting: (figure: string, used: number, min: number) =>
    `${figure} tokens por segundo, sin contar todavía: ${used} de ${min} respuestas`,
  discarded: (count: number) =>
    count === 1
      ? "1 respuesta no sirve para calcularla: es muy corta o no guardó cuánto escribió el modelo."
      : `${count} respuestas no sirven para calcularla: son muy cortas o no guardaron cuánto escribió el modelo.`,
  others: "Otros modelos",
  othersHint: "No están en el catálogo de ForJalAI. Salen con el nombre que da el motor.",
  unnamed: "Modelo sin identificar",
  bySetup: "Según la configuración con la que lo arrancaste",
  byProfile: "Por perfil",
  setupGone: "Una configuración que ya no existe",
  setupUnknown: "Sin configuración guardada",
  profileGone: (id: string) => `Perfil borrado (${id})`,
  profileUnknown: "Sin perfil guardado",
  mixedSetup:
    "Si has cambiado una configuración, su velocidad mezcla las respuestas de antes y de después del cambio.",
  mixedProfile:
    "Si has editado un perfil, su cifra mezcla sus versiones: se guarda qué perfil respondió, no los ajustes que tenía ese día.",

  /* Conversaciones */
  conversationsTitle: "Conversaciones",
  conversationsHint: "Si borras una conversación, sus cifras desaparecen también de aquí.",
  colTitle: "Título",
  colModel: "Modelo",
  colDate: "Fecha",
  colAnswers: "Respuestas",
  colTokens: "Tokens escritos",
  colSpeed: "Tokens por segundo",
  colDuration: "Duración",
  withFailed: (answered: number, failures: number) => `${answered} (${failures} con error)`,
  noDataHint: "«Sin dato»: alguna de sus respuestas no lo guardó, y no se suma a medias.",
  showAll: (count: number) => `Ver las ${count}`,

  /* CSV */
  exportCsv: "Exportar CSV…",
  exportTitle: "Antes de guardar",
  exportWarning:
    "El archivo lleva los títulos de tus conversaciones, y cada título sale de tu primera pregunta. No lleva lo que escribiste después ni las respuestas. Tenlo en cuenta si vas a compartirlo.",
  chooseFile: "Elegir dónde guardarlo…",
  saving: "Guardando…",
  saved: (count: number, path: string) =>
    count === 1 ? `Guardada 1 conversación en ${path}` : `Guardadas ${count} conversaciones en ${path}`,
  csv: {
    dialogTitle: "Guardar las cifras de tus conversaciones",
    fileName: (day: string) => `forjalai-rendimiento-${day}`,
    fileType: "Hoja de cálculo CSV",
    columns: {
      title: "Conversación",
      model: "Modelo",
      date: "Fecha",
      answers: "Respuestas",
      failed: "Con error",
      tokens: "Tokens escritos",
      speed: "Tokens por segundo",
      seconds: "Duración (segundos)",
    },
  },

  /* Afinar para este equipo (T12) */
  tune: {
    title: "Afinar para este equipo",
    text: "ForJalAI prueba unos pocos ajustes con tu modelo, uno cada vez, y se queda con los que lo hacen ir más rápido aquí sin empeorar nada.",
    what: "Tarda unos 5 minutos; si el equipo va despacio, hasta 10. Mientras tanto no podrás usar el chat, y conviene cerrar lo que no necesites. No cambia nada hasta que tú lo guardes.",
    profile: "Qué configuración afinar",
    start: "Afinar",
    again: "Afinar otra vez",
    engineRunning: "Hay un motor en marcha. Para afinar hay que detenerlo antes.",
    stopAndStart: "Detener el motor y afinar",
    testRunning: "Hay una prueba de velocidad en marcha. Cuando acabe podrás afinar.",
    tuningNow: "ForJalAI está afinando una configuración. Cuando acabe podrás hacer una prueba.",

    /* En marcha */
    running: (name: string) => `Afinando «${name}».`,
    stage: {
      before: "Midiendo cómo va ahora…",
      trying: "Probando un ajuste…",
      tryingThis: (setting: string) => `Probando ${setting}…`,
      final: "Comprobando que lo mejor lo es de verdad…",
    },
    attempt: (attempt: number, attempts: number) => `Intento ${attempt} de ${attempts} como mucho.`,
    elapsed: (time: string, limit: string) => `Lleva ${time}. Como mucho, serán ${limit}.`,
    progress: "Avance",
    cancel: "Cancelar",
    cancelling: "Cancelando y parando el motor…",
    cancelled: "Cancelado. El motor está parado y no ha cambiado nada.",
    failed: (name: string, reason: string) => `No se ha podido afinar «${name}». ${reason}`,
    notSaved: (reason: string) => `Ha terminado, pero no se ha podido guardar el resultado. ${reason}`,

    /* Lo que sale */
    then: (read: string, write: string) => `Antes leía a ${read} y escribía a ${write}.`,
    thenWrite: (write: string) => `Antes escribía a ${write}.`,
    now: (read: string, write: string) => `Ahora, a ${read} y ${write}.`,
    nowWrite: (write: string) => `Ahora, a ${write}.`,
    same: (read: string, write: string) => `Lee a ${read} y escribe a ${write}, como antes.`,
    sameWrite: (write: string) => `Escribe a ${write}, como antes.`,
    rewriteTimes: (times: string) => `Al reescribir un archivo, ${times} veces más rápido.`,
    rewriteMore: (gain: string) => `Al reescribir un archivo, un ${gain} más rápido.`,
    nothing: (name: string, read: string, write: string) =>
      `«${name}» ya va bien aquí: lee a ${read} y escribe a ${write}, y ninguno de los ajustes que se han probado lo mejora.`,
    unit: "Las cifras son tokens por segundo (un token es un trozo de palabra).",
    day: (day: string) => `Afinado el ${day}.`,
    changes: (settings: string) => `Cambia: ${settings}.`,
    answers: "Para ganar sitio guarda la conversación con menos precisión: las respuestas pueden cambiar un poco.",
    skipped: (settings: string) => `No ha dado tiempo a probar: ${settings}.`,
    skippedSome: "No ha dado tiempo a probarlo todo.",
    /** Detrás de `skipped`, si se propone algo: al guardarlo, lo siguiente empieza por ahí. */
    goOn: "Si lo guardas y afinas otra vez, seguirá por ahí.",
    goOnKept: "Afina otra vez y seguirá por ahí.",
    keep: (name: string) => `Guardarlo en «${name}»`,
    kept: (name: string) => `Guardado en «${name}».`,
    undo: "Deshacer",
    undone: (name: string) => `Deshecho: «${name}» está como antes.`,
    moved: (name: string, machine: string) =>
      `«${name}» se afinó en otro equipo (${machine}). Aquí puede no ser lo mejor: afínalo otra vez.`,

    /* Avanzado */
    tableTitle: "Lo que se ha probado",
    tableNote: "Cada intento se mide dos veces y se compara con lo mejor hasta ese momento: por eso su cifra es lo que cambia. Lo del principio y lo elegido se miden cinco veces, en tokens por segundo.",
    setting: "Ajuste",
    reads: "Lee",
    writes: "Escribe",
    rewrites: "Reescribe",
    result: "Resultado",
    asItWas: "Como estaba",
    chosen: "Lo elegido, medido entero",
    outcome: {
      better: "mejor: se queda",
      same: "igual",
      worse: "empeora algo",
      slow: "tarda demasiado",
      failed: "no arranca así",
    },
  },

  /* Prueba de velocidad (T7, fase 3) */
  test: {
    pageDescription: "Comprueba qué configuración va más rápida en este equipo.",
    title: "Prueba de velocidad",
    text: "Mide un modelo leyendo, escribiendo y reescribiendo siempre lo mismo, para poder comparar configuraciones.",
    onlyLlama: "Por ahora solo se pueden probar y afinar los modelos de llama.cpp. Los de Basalt y Strata, todavía no.",
    noProfiles: "Aún no tienes ninguna configuración de llama.cpp que probar.",
    goToEngines: "Ir a Motores",
    modelUnreadable: "No se puede leer el modelo de esta configuración.",

    /* Empezar */
    profile: "Qué configuración probar",
    compare: "Con qué compararla",
    against: {
      nothing: "Con nada: medir solo esta",
      automatic: "Con el reparto que elija el motor",
      other: "Con otros ajustes…",
    },
    what: "ForJalAI arrancará el motor, repetirá la misma tarea varias veces y lo parará al acabar. Puede tardar varios minutos y usa mucha memoria: cierra antes lo que no necesites.",
    whatBoth:
      "ForJalAI medirá las dos, una detrás de otra, y parará el motor al acabar. Puede tardar bastantes minutos y usa mucha memoria: cierra antes lo que no necesites.",
    reuse: "Medir con el texto ya leído (caché caliente)",
    reuseHint: "Así se mide solo la escritura. Si no, el motor vuelve a leer el texto entero en cada vuelta (caché fría).",
    engineRunning: "Hay un motor en marcha. Para hacer la prueba hay que detenerlo antes.",
    stopEngine: "Detener el motor",
    start: "Hacer una prueba de velocidad",

    /* En marcha */
    running: (name: string) => `Probando «${name}».`,
    side: { a: "Primera medida:", b: "Segunda medida:" },
    step: {
      starting: () => "arrancando el motor y cargando el modelo…",
      warmup: () => "calentando; esta primera vez no cuenta…",
      measuring: (round: number, rounds: number) => `vuelta ${round} de ${rounds}…`,
      stopping: () => "parando el motor…",
    },
    progress: "Avance de la prueba",
    elapsed: (time: string) => `Lleva ${time}.`,
    leave: "Puedes ir a otras páginas mientras tanto, pero no usar el chat.",
    cancel: "Cancelar la prueba",
    cancelling: "Cancelando y parando el motor…",

    /* Cómo acabó */
    finished: (name: string) => `Prueba de «${name}» terminada. El motor está parado.`,
    cancelled: "Prueba cancelada. El motor está parado y no se ha guardado nada.",
    failed: (name: string, reason: string) => `La prueba de «${name}» no ha terminado. ${reason}`,
    notSaved: (reason: string) => `La prueba ha terminado, pero no se ha podido guardar. ${reason}`,

    /* Resultados */
    results: "Resultados de las pruebas",
    resultsHint:
      "Van aparte: no cambian la velocidad habitual de tus modelos ni lo que recomienda «Empezar». Las cifras son tokens por segundo (un token es un trozo de palabra), y el ± dice cuánto cambiaron de una vuelta a otra.",
    writes: (figure: string, variation: string) => `Escribe a ${figure} (± ${variation})`,
    reads: (figure: string, variation: string) => `Lee a ${figure} (± ${variation})`,
    rewrites: (figure: string, variation: string) => `Reescribe un archivo a ${figure} (± ${variation})`,
    readUnknown: "La lectura no se midió: el motor ya tenía leído el texto.",
    unsteady: "Las vueltas salieron muy distintas. Cierra otros programas y repite la prueba antes de fiarte.",
    oldMethod: "Es de cuando la prueba se hacía de otra manera: no se puede comparar con las nuevas.",
    sideA: "La configuración, tal como estaba",
    sideAutomatic: "El reparto que elige el motor",
    sideOther: "Los otros ajustes",
    tie: "No hay una diferencia clara entre las dos.",
    wins: {
      write: (side: string, gain: string) => `Gana «${side}»: escribe un ${gain} más rápido.`,
      rewrite: (side: string, gain: string) =>
        `Escriben igual de rápido. Gana «${side}»: reescribe un archivo un ${gain} más rápido.`,
      read: (side: string, gain: string) => `Escriben igual de rápido. Gana «${side}»: lee un ${gain} más rápido.`,
    },
    slower: {
      write: "A cambio, escribe más despacio.",
      rewrite: "A cambio, reescribe más despacio.",
      read: "A cambio, lee más despacio lo que le escribes.",
    },
    keepAsIs: "No hace falta cambiar nada.",
    differs:
      "No solo cambia el reparto: también lo que el modelo puede recordar u otros ajustes. Tenlo en cuenta antes de guardarlo.",
    keepIn: (name: string) => `Usar el más rápido en «${name}»`,
    keepNew: "Guardarlo como configuración nueva",
    newName: (name: string) => `${name} (más rápido)`,
    alreadyKept: (name: string) => `Ya está guardado en «${name}».`,
    profileGone: "La configuración que se probó ya no existe o usa otro modelo, así que no se puede cambiar desde aquí.",
    delete: "Borrar resultado",
    deleteAsk: "Se borrará para siempre.",
    deleteYes: "Sí, borrarlo",

    /* Avanzado */
    allAutomatic: "todo en automático",
    details: {
      title: "Detalles de la prueba",
      engine: "Motor",
      card: "Tarjeta",
      driver: (version: string) => `controlador ${version}`,
      computer: "Equipo",
      ram: (amount: string) => `${amount} de RAM`,
      model: "Modelo",
      settings: "Ajustes",
      context: "Contexto",
      cache: "Caché",
      cacheState: {
        cold: "fría: leyó el texto entero en cada vuelta",
        warm: "caliente: ya tenía leído el texto",
        mixed: "mezclada: aprovechó parte de lo leído",
      },
      free: "Memoria libre al arrancar",
      freeBefore: (card: string, ram: string) => `${card} en la tarjeta, ${ram} de RAM`,
      rounds: "Escritura, vuelta a vuelta",
      rewrites: "Reescribir, vuelta a vuelta",
      args: "Orden de arranque",
    },
  },
};
