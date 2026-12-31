/**
 * Motores · versiones instaladas (en «Versiones») y las etiquetas de
 * `lib/engineInstallations` y de dependencias (T3b, fase 4a-2). Español: la
 * fuente. Avisos, notas, detalles y orientaciones de cada dependencia los
 * compone Rust (fase 4b).
 */
export const installations = {
  phase: {
    preparing: "Preparando…",
    creatingEnvironment: "Creando el entorno Python…",
    installingPackages: (count: string) => `Instalando las bibliotecas Python del motor…${count}`,
    packagesCount: (collected: number, total: number) => ` ${collected} de ${total}`,
    verifyingEnvironment: "Comprobando…",
    updatingEngine: "Actualizando el motor…",
  },
  versionUnknown: "no conocida",
  dependencyStatus: {
    satisfied: "presente y verificado",
    provisionable: "lo prepara la app al instalar",
    missing: "falta",
    unknown: "no se pudo comprobar",
  },
  uninstalled: (name: string, version: string) => `Se desinstaló ${name} ${version}.`,
  prepareStrataTitle:
    "Prepara el motor de esta instalación: ejecuta el comando documentado del propio paquete bajo control de la app (mantiene el motor al día). Solo instalaciones hechas por la app.",
  prepareBasaltTitle:
    "Prepara el entorno Python de esta instalación: crea su entorno y sus bibliotecas (ejecuta el Python del equipo y pip bajo control de la app). Solo instalaciones hechas por la app.",
  uninstalling: "Desinstalando…",
  confirmUninstall: "Confirmar desinstalación",
  uninstall: "Desinstalar",
  uninstallFailed: (message: string) => `No se pudo desinstalar: ${message}`,
  checking: "Comprobando…",
  checkDependencies: "Comprobar dependencias",
  recheck: "Volver a comprobar",
  dependenciesFailed: (error: string) => `No se pudieron comprobar las dependencias: ${error}`,
  searchNotes: (count: number) =>
    count === 1
      ? "1 aviso de la búsqueda de componentes en tu equipo."
      : `${count} avisos de la búsqueda de componentes en tu equipo.`,
  hideDetails: "Ocultar detalles",
  showDetails: "Ver detalles",
  partialWarnings: (count: number) =>
    `${count === 1 ? "1 aviso" : `${count} avisos`} al leer las instalaciones de la app.`,
  dependenciesTitle: "Dependencias de las instalaciones",
  dependenciesNote:
    "Comprobación de solo lectura de las carpetas: se leen archivos y rutas, no se ejecuta ningún programa.",
  versionNotKnown: "versión no conocida",
  notEvaluated: "instalación no evaluada",
  notEvaluatedReason:
    "No se evaluó: el nombre del ejecutable no corresponde a ningún motor integrado (el motivo está en los avisos).",
  readyToUse: "Lista para usarse",
  missing: (count: number) => (count === 1 ? "Le falta 1 componente" : `Le faltan ${count} componentes`),
  toPrepare: (count: number) =>
    count === 1 ? "Falta preparar 1 componente" : `Falta preparar ${count} componentes`,
  where: (paths: string) => `Dónde: ${paths}`,
  evidence: (source: string) => `Evidencia: ${source}`,
  installedTitle: "Instaladas",
  none: (name: string) => `Ninguna versión de ${name} instalada por la app.`,
  broken: "Le falta el programa: desinstálala y vuelve a instalarla",
};
