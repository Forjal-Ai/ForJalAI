/** Ajustes finos de los perfiles (`engines/tuning.rs`), por identificador. */

/** Textos de un ajuste. */
export interface KnobText {
  label: string;
  hint: string;
  /** Una por opción. */
  options?: Readonly<Record<string, string>>;
  /** Lo que conviene saber de una opción, al elegirla. */
  notes?: Readonly<Record<string, string>>;
}

export const tuning = {
  title: "Ajustes del modelo",
  intro:
    "Cambia solo lo que quieras fijar. Lo que dejes en automático lo eligen el motor o ForJalAI.",
  reset: "Volver todo a automático",
  changed: (count: number) => (count === 1 ? "1 ajuste fijado" : `${count} ajustes fijados`),
  automatic: "Automático",
  automaticNow: (value: string) => `Automático · ahora ${value}`,
  changesAnswers: "Puede cambiar un poco las respuestas, no solo la memoria.",
  noneAvailable: "ForJalAI todavía no conoce los ajustes de este modelo: arranca con la configuración de Strata.",
  chooseModelFirst: "Elige un modelo y aquí verás lo que se puede ajustar.",
  units: { s: "segundos" } as Readonly<Record<string, string>>,
  groups: {
    context: "Contexto (lo que recuerda)",
    experts: "Expertos: dónde se guardan",
    hardware: "Tarjetas y procesador",
    speed: "Velocidad",
    service: "Uso y descanso",
  },
  expertsIntro:
    "Los modelos de expertos usan solo una parte de sus piezas en cada palabra. Cuanto más cerca de la tarjeta estén, más rápido va: tarjeta, luego memoria (RAM) y, por último, disco (SSD).",
  card: (index: number, name: string | null) => (name === null ? `Tarjeta ${index}` : `Tarjeta ${index}: ${name}`),
  mainCard: "principal",
  cardsNone: "Sin marcar ninguna, decide el motor.",
  cardsOrder: "La primera que marques es la principal.",
  cardNumbers: "Números de tarjeta, la principal primero",
  sizes: "Tamaños habituales de contexto",
  /** Basalt: campos que ya existían en el perfil. */
  basalt: {
    kvUnlisted: "La documentación de este modelo no menciona este formato: puede que no arranque.",
  },
  knobs: {
    maxContext: {
      label: "Contexto",
      hint: "Cuánto texto puede tener en cuenta a la vez. Más contexto ocupa más memoria de la tarjeta.",
    },
    kv: {
      label: "Precisión de la memoria del contexto",
      hint: "Con menos bits, el mismo contexto ocupa menos memoria.",
      options: {
        fp16: "fp16: completa, la que más ocupa",
        fp8: "fp8: la mitad de memoria",
        int8: "int8: la mitad de memoria",
        k8v8: "k8v8: la mitad de memoria",
        k8v4: "k8v4: ahorra más, menos fiel",
        q8_0: "q8_0: la mitad de memoria, casi igual de fiel",
        q4_0: "q4_0: la que menos ocupa y la menos fiel",
      },
    },
    kvOffload: {
      label: "Dónde va la memoria del contexto",
      hint: "En la tarjeta es más rápido. En la RAM deja sitio en la tarjeta para más expertos.",
      options: { on: "En la tarjeta", off: "En la memoria (RAM)" },
    },
    kvResident: {
      label: "Contexto que se queda en la tarjeta",
      hint: "El resto pasa a la RAM. Sirve para contextos muy largos.",
    },
    expertStore: {
      label: "Dónde viven los expertos",
      hint: "Los más usados van siempre a la tarjeta; esto decide qué se hace con los demás.",
      options: {
        resident: "Todos en la memoria (RAM)",
        ramSsd: "RAM y, lo que no quepa, disco (SSD)",
        gpuSsd: "Solo tarjeta y disco (SSD), sin RAM",
        mapped: "Los reparte Windows (RAM y disco)",
      },
      notes: {
        resident: "Es lo más rápido, pero tienen que caber enteros.",
        ramSsd: "Permite modelos más grandes que tu memoria, más despacio. Usa un SSD rápido.",
        gpuSsd: "Deja la RAM libre para otros programas. Es lo más lento.",
        mapped: "Con poca memoria libre puede dejar el equipo sin responder.",
      },
    },
    moeStore: {
      label: "Dónde viven los expertos",
      hint: "En automático el motor pone en la tarjeta lo que quepa y el resto en la RAM.",
      options: {
        allRam: "Todos en la memoria (RAM)",
        layersRam: "En la RAM, los de algunas capas",
      },
      notes: {
        allRam: "Deja la tarjeta para el resto del modelo y el contexto. Sirve para modelos que no caben en la tarjeta.",
        layersRam: "Cuantas menos capas en la RAM, más rápido, si lo demás cabe en la tarjeta.",
      },
    },
    moeLayers: {
      label: "Capas con sus expertos en la RAM",
      hint: "Se cuentan desde la primera. Baja el número mientras te quepa en la tarjeta.",
    },
    moeCacheMib: {
      label: "Copia en la tarjeta de los expertos más usados",
      hint: "Memoria de la tarjeta para tener a mano los expertos que más se usan, aunque vivan en la RAM.",
    },
    moeCacheCpuShare: {
      label: "Expertos que calcula el procesador",
      hint: "De 0 (ninguno) a 1 (todos), de los que no están en la copia de la tarjeta.",
    },
    expertVramGb: {
      label: "Expertos en la tarjeta",
      hint: "Memoria de la tarjeta para los más usados. Si pides más de la que hay, puede que no arranque.",
    },
    expertRamGb: {
      label: "Expertos en la memoria (RAM)",
      hint: "Deja al menos 4 o 5 GB libres para Windows y tus programas.",
    },
    expertSlots: {
      label: "Número exacto de expertos en la tarjeta",
      hint: "Solo si sabes cuántos quieres. En automático se llenan los que caben.",
    },
    learnExperts: {
      label: "Recordar los expertos más usados",
      hint: "Mientras lo usas, el motor apunta cada minuto cuáles usas más, y la próxima vez arranca con ellos en la tarjeta. Va bien si siempre haces lo mismo; si cambias mucho de tema, puede ir más lento.",
    },
    adaptSwaps: {
      label: "Expertos que cambia de sitio cada vez",
      hint: "Mientras escribe, el motor sube a la tarjeta los que más usa. 0 lo apaga.",
    },
    pleIo: {
      label: "Tabla de palabras (n-gram)",
      hint: "Leerla del disco ahorra memoria; tenerla en la RAM es más rápido.",
      options: { direct: "Leerla del disco", ram: "Tenerla en la memoria (RAM)" },
    },
    cards: {
      label: "Tarjetas que usa",
      hint: "Con varias, el modelo se reparte entre ellas.",
    },
    gpuLayers: {
      label: "Capas del modelo en la tarjeta",
      hint: "En automático se ponen las que caben. 0 = todo en el procesador.",
    },
    loadMode: {
      label: "Cómo se lee el modelo del disco",
      hint: "En automático suele acertar: si el modelo cabe de sobra y el motor lo instaló ForJalAI, usa la lectura directa, que arranca antes y deja más memoria libre.",
      options: {
        none: "Entero a la memoria",
        mmap: "Según hace falta (mmap)",
        mlock: "En la memoria, sin que Windows lo saque (mlock)",
        dio: "Lectura directa del disco (DirectIO)",
      },
      notes: {
        mmap: "Permite un modelo que no quepa en la memoria, mucho más despacio. ForJalAI no comprueba entonces si cabe.",
        mlock: "Si no cabe entero, puede dejar el equipo sin responder.",
      },
    },
    vramReserveMib: {
      label: "Memoria de la tarjeta que deja libre",
      hint: "Súbela si usas la tarjeta para la pantalla, juegos o vídeo a la vez.",
    },
    cpuThreads: {
      label: "Hilos del procesador",
      hint: "Con cuántos escribe. En automático suele acertar: poner más de los que elige el motor puede ir más lento.",
    },
    readThreads: {
      label: "Hilos del procesador para leer",
      hint: "En automático lee con los mismos que escribe; si no hay tarjeta gráfica y el motor lo instaló ForJalAI, con todos, que lee antes. Con tarjeta no se nota.",
    },
    drafting: {
      label: "Acelerador (predice palabras)",
      hint: "Adelanta palabras y el modelo las comprueba. Según el modelo y el equipo, acelera o frena, y la redacción puede variar un poco. En automático puede quedarse apagado.",
      options: { dflash2: "Encendido (DFlash 2)", mtp: "Encendido (MTP)", off: "Apagado" },
      notes: {
        dflash2: "Prueba con y sin él, y quédate con el que vaya más rápido en tu equipo.",
      },
    },
    repeats: {
      label: "Adelantar lo que se repite",
      hint: "Si el modelo está copiando algo que ya ha salido, como un archivo al que le cambia tres líneas, adelanta el trozo y el modelo lo comprueba: suele ir a más del doble de velocidad. En texto normal va igual. Alguna palabra suelta puede salir distinta. En automático está encendido si el motor lo instaló ForJalAI.",
      options: { on: "Encendido", off: "Apagado" },
    },
    drafter: {
      label: "Acelerador que usa",
      hint: "Qué modelo pequeño adelanta las palabras.",
      options: { dflash2: "DFlash 2", mtp: "MTP" },
    },
    spec: {
      label: "Palabras que adelanta el acelerador",
      hint: "0 lo apaga. Más no siempre es más rápido.",
    },
    prefill: {
      label: "Lectura del texto de entrada",
      hint: "En bloques más grandes lee más deprisa los textos largos, con más memoria de la tarjeta.",
      options: {
        "auto:8192": "Bloques de hasta 8.192 tokens",
        "auto:16384": "Bloques de hasta 16.384 tokens",
        "auto:32768": "Bloques de hasta 32.768 tokens",
        "4096": "Bloques de 4.096 tokens",
        "2048": "Bloques de 2.048 tokens",
      },
    },
    promptBatch: {
      label: "Texto que lee de una vez",
      hint: "Más grande lee antes los textos largos y ocupa más memoria de la tarjeta.",
    },
    prefillCpuShare: {
      label: "Parte de la lectura que hace el procesador",
      hint: "De 0 (nada) a 1 (todo).",
    },
    parallel: {
      label: "Conversaciones a la vez",
      hint: "Cuántas atiende al mismo tiempo. Cada una más ocupa memoria.",
    },
    idleUnloadS: {
      label: "Descansar si no se usa",
      hint: "Segundos sin uso para soltar la memoria; al volver a escribir se carga de nuevo. 0 = nunca.",
    },
    conversationCacheMib: {
      label: "Conversaciones guardadas en la memoria (RAM)",
      hint: "Al volver a una conversación no hace falta releerla entera. 0 lo apaga.",
    },
    conversationDiskMib: {
      label: "Conversaciones guardadas en el disco",
      hint: "Lo mismo, en el disco: caben más y tarda un poco más. 0 lo apaga.",
    },
  } as Readonly<Record<string, KnobText>>,
};
