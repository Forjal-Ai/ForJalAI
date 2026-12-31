/** Los avisos de la esquina y la pantalla de cuando algo falla (T16). */
export const notices = {
  /* Al volver a abrir, si la vez anterior se cerró por un fallo. */
  closing: {
    title: "La última vez, ForJalAI se cerró de repente",
    saved: "Tus conversaciones están guardadas.",
    report: "Ver el informe",
    reportHint: "Va con el informe para soporte, en Sistema › Diagnóstico. No se envía solo.",
    dismiss: "Entendido",
  },
  /* La ventana sigue abierta, pero no puede enseñar lo que tocaba. */
  crash: {
    title: "Algo ha fallado en esta ventana",
    text: "Tus conversaciones están guardadas. Vuelve a abrir ForJalAI para seguir; si tenías un modelo cargado, habrá que cargarlo otra vez.",
    reopen: "Volver a abrir ForJalAI",
    reopening: "Cerrando…",
    copy: "Copiar lo que ha fallado",
    byHand: "No se ha podido cerrar sola. Ciérrala con la X y vuelve a abrirla.",
    detail: "Lo que ha fallado",
  },
  /* Hay una versión nueva: el aviso de la esquina y la fila de Ajustes › Acerca de. */
  update: {
    title: "Hay una versión nueva de ForJalAI",
    text: (next: string, current: string) =>
      `Puedes pasar de la ${current} a la ${next}. ForJalAI se cerrará un momento y volverá a abrirse; tus conversaciones, ajustes y modelos se quedan como están.`,
    reload: "El modelo que tienes cargado habrá que cargarlo otra vez.",
    textByHand: (next: string, current: string) =>
      `Ya está la ${next}, y tú tienes la ${current}. Esta copia no se puede actualizar sola: descárgala desde su página.`,
    install: "Actualizar",
    later: "Ahora no",
    news: "Qué trae",
    page: "Ir a su página",
    downloading: (done: string, total: string) => `Descargando… ${done} de ${total}`,
    closing: "ForJalAI se cierra ahora para actualizarse…",
    waitAnswer: "Podrás actualizar cuando el modelo acabe de contestar.",
    waitDownload: "Podrás actualizar cuando acabe la descarga que hay en marcha.",
    row: "Versiones nuevas",
    found: (version: string) => `Hay una más nueva que la tuya: la ${version}.`,
    foundOn: (version: string, day: string) => `Hay una más nueva que la tuya: la ${version}, del ${day}.`,
    upToDate: (when: string) => `Tienes la última. Comprobado el ${when}.`,
    notAsked: "Sin comprobar todavía.",
    checking: "Preguntando a GitHub…",
    check: "Buscar ahora",
    auto: "Avisar cuando haya una versión nueva",
    autoHint:
      "Al abrirse, ForJalAI le pregunta a GitHub cuál es la última. No envía nada tuyo, y solo se instala si tú quieres.",
  },
};
