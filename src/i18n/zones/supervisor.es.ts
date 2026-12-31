/**
 * Engine Studio · «Supervisor de procesos» (T3b, fase 4a-2). Español: la
 * fuente. Los mensajes de las órdenes rechazadas y de los problemas de cada
 * campo los compone Rust (fase 4b).
 */
export const supervisor = {
  title: "Supervisor de procesos",
  description:
    "Solo procesos iniciados por ForJalAI. Los motores externos arrancados por el usuario (p. ej. Basalt) no se gestionan ni aparecen aquí: se consultan aparte, de solo lectura.",
  querying: "Consultando…",
  refresh: "Actualizar",
  unavailableTitle: "Supervisor no disponible",
  unavailableDescription:
    "El estado real del supervisor solo existe dentro de la aplicación de escritorio; en el navegador de desarrollo no hay backend que consultar.",
  commandRejected: "Orden de control rechazada",
  running: (title: string) => `En marcha: ${title}`,
  stop: "Detener",
  restart: "Reiniciar",
  start: "Iniciar",
  startEllipsis: "Iniciar…",
  stopFirst: "Detén el motor en marcha para iniciar otro.",
  confirmStart: (title: string) => `¿Iniciar «${title}» ahora?`,
  confirmStartNote: "El arranque carga un modelo en memoria y deja el equipo ocupado mientras el motor esté vivo.",
  /** Por motor. */
  recheck: {
    strata:
      "El backend vuelve a comprobar la instalación, la configuración del modelo y el puerto en el momento del arranque; si algo ha cambiado, la orden se rechaza sin lanzar nada.",
    basalt:
      "El backend vuelve a comprobar rutas, Python y puerto en el momento del arranque; si algo ha cambiado desde que se guardó el perfil, la orden se rechaza sin lanzar nada.",
    "llama-cpp":
      "El backend vuelve a comprobar el motor, el modelo, los ajustes y el puerto en el momento del arranque; si algo ha cambiado, la orden se rechaza sin lanzar nada.",
  },
  externalBefore: "Está respondiendo un motor externo en",
  externalAfter:
    ". Si además se lanza el motor gestionado, el mismo modelo puede cargarse dos veces y doblar el consumo de VRAM y RAM.",
  samePort: " Además, el perfil usa ese mismo puerto: el arranque se rechazará por puerto en uso.",
  noExternal: (port: number | null) =>
    `No hay ningún motor externo respondiendo en el puerto configurado${port !== null ? ` (${port})` : ""}.`,
  confirmYes: "Sí, iniciar",
  checkedAtStart: (engine: string) => `Los perfiles de ${engine} se comprueban al arrancar.`,
  validity: {
    checking: "Comprobando el perfil seleccionado contra el backend…",
    valid: "Perfil comprobado: rutas, Python, puerto y argumentos válidos.",
    invalid: "El backend rechaza este perfil: corrígelo en el estudio de perfiles.",
    unknown: "La validez del perfil no se ha podido comprobar en esta sesión.",
  } as Readonly<Record<string, string>>,
  validateFailed: (error: string) => `No se pudo validar el perfil seleccionado: ${error}`,
  watchExhausted: (seconds: number) =>
    `La transición no se cerró tras ${seconds} s de vigilancia (el plazo máximo que el propio backend admite). El supervisor sigue trabajando; pulsa «Actualizar» para volver a consultar.`,
  state: "Estado",
  generation: "Generación",
  pid: "PID gestionado",
  runProfile: "Perfil de la ejecución",
  strataProfile: (id: string) => `${id} (perfil de Strata)`,
  queryingService: "consultando el estado del servicio…",
  profileGone: (id: string) => `${id} (perfil ya no existe)`,
  uptime: "Tiempo de servicio",
  lastExitCode: "Último código de salida",
  queried: "Consultado",
  neverChecked: "nunca",
  serviceEngine: "Motor del servicio",
  model: "Modelo",
  port: "Puerto",
  strataServiceFailed: (error: string) => `No se pudo leer el estado del servicio de Strata: ${error}`,
  startsAccepted: "Arranques aceptados",
  stops: "Paradas",
  restarts: "Reinicios",
  timesReady: "Veces disponible",
  unexpectedEnds: "Terminaciones inesperadas",
};
