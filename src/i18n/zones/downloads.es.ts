/**
 * Descargas en curso (T5, fase 4): pestaña «Descargas», aviso en las demás
 * páginas e indicador del menú. Sencillo sin jerga.
 */
export const downloads = {
  // Aviso y pestaña.
  activeTitle: (name: string) => `Descargando ${name}`,
  installingTitle: (name: string) => `Instalando ${name}`,
  configuringTitle: (name: string) => `Configurando ${name}`,
  activeHint: "Puedes cambiar de página: la descarga sigue. Al cerrar la app se detiene.",
  progressLabel: (name: string) => `Progreso de la descarga de ${name}`,
  cancel: "Cancelar la descarga",
  cancelling: "Cancelando…",
  completedTitle: (name: string) => `${name} ya está descargado`,
  completedHint: "Falta configurarlo y ponerlo en marcha.",
  /** Lo que se baja no es el modelo, sino lo que le hace ver (T13). */
  visionName: (name: string) => `${name} (para ver imágenes)`,
  visionHint: "Adjunta una imagen en el Chat y pregúntale por ella.",
  continueSetup: "Continuar con la configuración",
  continueFailed: (reason: string) => `No se pudo continuar: ${reason}`,
  notListed: "este modelo no está en la lista de la app.",
  notOffered: "con lo que hay ahora en este equipo, la app no puede ponerlo en marcha.",
  anotherRunning: "ya hay otro modelo instalándose.",
  failedTitle: (name: string) => `La descarga de ${name} no terminó`,
  failedPlain: "La descarga no terminó.",
  cancelledTitle: (name: string) => `Descarga de ${name} detenida`,
  cancelledHint: "La detuviste tú. Puedes volver a descargarlo cuando quieras.",
  dismiss: "Descartar aviso",
  busy: (name: string) =>
    `Ya se está instalando ${name}. Cuando termine podrás empezar con otro.`,
  emptyTitle: "No hay descargas en curso",
  emptyDescription: "Cuando descargues un modelo, aquí verás cómo va, aunque cambies de página.",
  // A medias y espacio libre (pestaña «Descargas»).
  pendingTitle: "A medias",
  pendingHint: "Lo descargado se conserva: puedes seguir donde lo dejaste o borrarlo para liberar espacio.",
  pendingLine: (done: string, total: string) => `${done} de ${total}`,
  pendingUseless: "Lo guardado ya no sirve para seguir: habría que empezar desde cero.",
  pendingFailed: (reason: string) => `No se pudo mirar qué descargas quedaron a medias: ${reason}`,
  continueDownload: "Continuar",
  startOver: "Descargar de nuevo",
  discard: "Descartar…",
  discardQuestion: (name: string, size: string) =>
    `¿Borrar lo que se descargó de ${name}? Se liberarán ${size} y, si lo quieres más adelante, la descarga empezará desde cero.`,
  discardAccept: "Borrar lo descargado",
  discardCancel: "Cancelar",
  discardFailed: (reason: string) => `No se pudo borrar: ${reason}`,
  strataPartial: (size: string) =>
    `Strata guarda ${size} de descargas sin terminar. Si vuelves a descargar ese modelo desde el Catálogo, seguirá donde se quedó.`,
  spaceTitle: "Espacio libre",
  spacePlace: { appModels: "Para modelos de Basalt y llama.cpp", strataData: "Para modelos de Strata" },
  spaceFree: (size: string) => `${size} libres`,
  spaceUnknown: "no disponible",
  lessThanTenth: "menos de 0,1 GB",
  // Indicador del menú.
  indicator: {
    downloading: (percent: number) => `Descargando: ${percent} %`,
    downloadingNoPercent: "Descargando…",
    installing: "Instalando…",
    configuring: "Configurando…",
    starting: "Arrancando…",
    ready: "Modelo listo",
    continue: "Continuar con la configuración",
    failed: "La descarga no terminó",
    open: (text: string, name: string) => `${text} · ${name}. Ver descargas`,
  },
};
