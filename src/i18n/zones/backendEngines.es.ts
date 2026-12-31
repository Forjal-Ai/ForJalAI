/**
 * Textos que antes redactaba Rust en el resto de la app (T3b, fases 4b-3 y
 * 4b-4; D6 A): compatibilidad, dependencias, catálogo, instalación,
 * preparación, descargas, servicio de Strata, supervisor, diagnóstico,
 * sondeo del equipo, perfiles, fuentes de las tablas de conocimiento y textos
 * de los manifiestos. Mismo contrato que `backend.es.ts` (se fusionan en la
 * zona `backend`): el español es, palabra por palabra, el que escribía Rust;
 * los textos de los manifiestos son los del JSON (golden `manifest_texts`).
 *
 * Archivo generado desde la tabla de conversión de la 4b-3/4b-4; se edita a
 * mano a partir de ahora.
 */
import type { BackendFormat } from "./backend.es";

/** «a», «a y b», «a, b y c» (lista de nombres ya redactados). */
const y = (items: readonly string[]): string =>
  items.length <= 1
    ? (items[0] ?? "")
    : `${items.slice(0, -1).join(", ")} y ${items[items.length - 1]}`;

export const backendEngines = {
  // ── engines/adapter.rs ──
  "profile.issue.engineNotConfigurable":
    "Este perfil es de otro motor: los de Strata y llama.cpp se editan aparte, en su panel de Motores.",

  // ── engines/basalt_model_download.rs ──
  "modelDownload.detail.unknownPack":
    (p: { pack: string }) =>
      `paquete «${p.pack}» fuera de la tabla`,
  "modelDownload.detail.licenseRequired":
    (p: { url: string }) =>
      `acceso restringido en la fuente: ${p.url}`,
  "modelDownload.detail.space":
    (p: { needed: number; margin: number; free: number }, f: BackendFormat) =>
      `necesarios ${f.raw(p.needed)} bytes (incluye un margen de ${f.raw(p.margin)}); libres ${f.raw(p.free)}`,
  "modelDownload.detail.occupied":
    (p: { occupant: string }) =>
      `plaza ocupada por ${p.occupant}`,
  "modelDownload.detail.existingFile":
    (p: { path: string }) =>
      `archivo existente: ${p.path}`,
  "modelDownload.detail.received":
    (p: { received: number; expected: number }, f: BackendFormat) =>
      `recibidos ${f.raw(p.received)} de ${f.raw(p.expected)} bytes`,
  "modelDownload.detail.announced":
    (p: { announced: number; expected: number }, f: BackendFormat) =>
      `la fuente anuncia ${f.raw(p.announced)} bytes; se esperaban ${f.raw(p.expected)}`,
  "modelDownload.error.unknownPack": "Ese modelo no está en la lista de modelos con descarga oficial.",
  "modelDownload.error.licenseRequired":
    "La página del modelo pide aceptar su licencia o registrarse antes de descargarlo. La app no lo hace por ti: ábrela desde «Ver ficha».",
  "modelDownload.error.insufficientSpace":
    (p: { needed: number; free: number }, f: BackendFormat) =>
      `No hay espacio suficiente en el disco: hacen falta unos ${f.fixed1(p.needed)} GB y quedan ${f.fixed1(p.free)} GB libres.`,
  "modelDownload.error.inProgress":
    (p: { occupant: string }) =>
      `Ahora mismo hay otra tarea en marcha (${p.occupant}). Espera a que termine.`,
  "modelDownload.error.dataFolder": "No se puede usar la carpeta de datos de la app para guardar el modelo.",
  "modelDownload.error.existingFile":
    "Ya hay un archivo con el nombre de este modelo que no coincide con el publicado. La app no lo toca: muévelo o bórralo tú si quieres descargarlo.",
  "modelDownload.error.incomplete":
    "La conexión se cortó antes de terminar. Lo descargado se conserva: vuelve a intentarlo y continuará donde se quedó.",
  "modelDownload.error.unexpectedSize":
    "El sitio de descarga ofrece un archivo de otro tamaño que el esperado. No se ha descargado nada.",
  "modelDownload.error.headerInvalid":
    "El archivo descargado no es un modelo que su motor pueda abrir. Se ha descartado.",
  "modelDownload.error.cancelled":
    "Descarga detenida. Lo descargado se conserva: puedes continuar más tarde donde se quedó.",
  "modelDownload.error.unreachable":
    "No se ha podido conectar con el sitio de descarga. Comprueba la conexión a Internet; lo descargado se conserva.",
  "modelDownload.error.timeout":
    "El sitio de descarga ha dejado de responder. Vuelve a intentarlo; continuará donde se quedó.",
  "modelDownload.error.rateLimited":
    "El sitio de descarga pide esperar un rato antes de seguir. Lo descargado se conserva.",
  "modelDownload.error.digestMismatch":
    "El archivo descargado no coincide con el publicado por su autor. Se ha descartado; al reintentar se descargará de nuevo.",
  "modelDownload.error.io":
    "No se ha podido escribir el modelo en el disco. Comprueba el espacio y los permisos de la carpeta.",
  "modelDownload.error.redirectRejected":
    "El sitio de descarga ha enviado a un destino que la app no tiene autorizado. Por seguridad no se ha seguido.",
  "modelDownload.error.other":
    "El sitio de descarga ha respondido con un error. Vuelve a intentarlo más tarde.",
  "modelDownload.error.internal": "No se ha podido completar la descarga.",
  "modelDownload.detail.partialShrank": "lo ya descargado se acortó mientras se releía",
  "modelDownload.detail.header":
    (p: { result: string }) =>
      `comprobación de la cabecera: ${p.result}`,
  "source.policy.notModelHost":
    (p: { host: string }) =>
      `el host «${p.host}» no es la fuente oficial de los modelos de Basalt`,
  "source.policy.urlExtras": "la URL lleva credenciales, consulta o fragmento",
  "source.policy.notPinnedFile":
    (p: { path: string }) =>
      `la ruta «${p.path}» no es la descarga de un archivo fijado a un commit`,
  "source.policy.pathSegments":
    (p: { path: string }) =>
      `la ruta «${p.path}» no cumple la política de segmentos`,
  "source.policy.repositoryNotListed":
    (p: { owner: string; repo: string }) =>
      `el repositorio «${p.owner}/${p.repo}» no está en la tabla de modelos documentados`,
  "source.policy.currentUrlNotParsable": "URL actual no analizable",
  "source.policy.notModelCdn":
    (p: { host: string }) =>
      `el host «${p.host}» no es una CDN de descarga autorizada`,

  // ── engines/catalog.rs ──
  "catalog.error.unreachable":
    "No se ha podido contactar con la fuente oficial del catálogo. Comprueba la conexión a Internet e inténtalo de nuevo.",
  "catalog.error.timeout":
    "La fuente oficial del catálogo no ha respondido a tiempo. Puede estar saturada; inténtalo de nuevo.",
  "catalog.error.httpStatus":
    (p: { code: number }, f: BackendFormat) =>
      `La fuente oficial del catálogo ha respondido con un error HTTP ${f.raw(p.code)}.`,
  "catalog.error.rateLimited":
    "GitHub no admite más consultas por ahora. Vuelve a probar dentro de un rato.",
  "catalog.error.limitedUntil": (p: { untilMs: number }, f: BackendFormat) =>
    `GitHub limita las consultas por hora de cada conexión a Internet, y las de esta hora ya se han gastado. Vuelve a probar a partir de las ${f.time(p.untilMs)}.`,
  "catalog.error.tooLarge":
    "La respuesta del catálogo es demasiado grande para procesarse con seguridad. Se ha descartado para proteger la aplicación.",
  "catalog.error.redirect":
    "La fuente del catálogo ha devuelto una redirección. Esta capa no sigue redirecciones, así que la respuesta se ha rechazado.",
  "catalog.error.invalidResponse":
    "La fuente del catálogo ha devuelto datos que no son la respuesta esperada (JSON o estructura inválidos). Se ha descartado.",
  "catalog.error.sourceRejected":
    (p: { reason: string }) =>
      `La fuente del catálogo no es un destino autorizado: ${p.reason}.`,
  "catalog.error.cooldown":
    (p: { interval: number; remaining: number }, f: BackendFormat) =>
      `Se ha consultado hace menos de ${f.raw(p.interval)} segundos: lo que ves está al día. Podrás repetirlo dentro de ${f.raw(p.remaining)} segundos.`,
  "catalog.error.other": "No ha sido posible completar la consulta del catálogo. Vuelve a intentarlo.",
  "catalog.error.noSource":
    (p: { engine: string }) =>
      `El motor «${p.engine}» no tiene fuente oficial de catálogo verificada.`,
  "catalog.error.noRemoteSource":
    (p: { engine: string }) =>
      `El motor «${p.engine}» no tiene fuente oficial de catálogo remoto verificada.`,
  "source.policy.segments": "los segmentos de la fuente GitHub no cumplen la política de identificadores",
  "source.policy.notHttps":
    (p: { scheme: string }) =>
      `el esquema «${p.scheme}» no es HTTPS`,
  "source.policy.notGithubApi":
    (p: { host: string }) =>
      `el host «${p.host}» no es la GitHub API autorizada`,
  "source.policy.notRepositoryQuery":
    (p: { path: string }) =>
      `la ruta «${p.path}» no es una consulta de repositorio`,

  // ── engines/config.rs ──
  "profile.error.invalidProfile": "perfil no válido",
  "profile.issue.nameEmpty": "El nombre del perfil está vacío.",
  "profile.issue.idEmpty": "El perfil no tiene identificador.",
  "profile.issue.exePathInvalid": "La ruta al ejecutable del motor no apunta a un archivo.",
  "profile.issue.modelPathInvalid": "La ruta al modelo no apunta a un archivo.",
  "profile.issue.modelExtension":
    "El archivo del modelo no termina en .basalt; comprueba que es un modelo Basalt.",
  "profile.issue.pythonPathInvalid": "La ruta a Python no apunta a un archivo.",
  "profile.issue.portTooLow":
    (p: { port: number }, f: BackendFormat) =>
      `El puerto ${f.raw(p.port)} no puede usarse como servidor. Usa uno entre 1024 y 65535.`,
  "profile.issue.contextTooLow":
    (p: { tokens: number }, f: BackendFormat) =>
      `El contexto de ${f.raw(p.tokens)} tokens es demasiado pequeño (mínimo 1024).`,
  "profile.issue.contextBelowDefault":
    (p: { tokens: number }, f: BackendFormat) =>
      `El contexto de ${f.raw(p.tokens)} tokens es inferior al valor por defecto del motor (8192).`,
  "profile.issue.residentKvTooLow":
    (p: { minimum: number; value: number }, f: BackendFormat) =>
      `El KV residente debe ser 0 o al menos ${f.raw(p.minimum)} celdas; has puesto ${f.raw(p.value)}.`,
  "profile.issue.residentKvIncompatible":
    (p: { kv: string }) =>
      `La cuantización ${p.kv} no es compatible con el KV residente; usa 0 en «kvResident».`,
  "profile.issue.vramReserveBelowFloor":
    (p: { value: number; floor: number }, f: BackendFormat) =>
      `La reserva de VRAM de ${f.raw(p.value)} MiB está por debajo del suelo del motor (${f.raw(p.floor)} MiB en Windows y WSL2, 128 en Linux): el motor la elevará al suelo al arrancar y lo indicará en su registro.`,
  "profile.issue.parallelOutOfRange":
    (p: { maximum: number; value: number }, f: BackendFormat) =>
      `La concurrencia debe estar entre 1 y ${f.raw(p.maximum)}; has puesto ${f.raw(p.value)}.`,
  "profile.issue.slotFullContextRemoved":
    "«Contexto completo por slot» ya no existe en el motor (se retiró en la versión 0.6.0: los slots toman su contexto del pool KV compartido); el valor se ignora.",
  "profile.issue.residentExpertsModel":
    "Los expertos residentes solo están soportados en ciertos modelos; el motor lo comprobará al arrancar.",
  "profile.issue.gpuModeWithoutGpu": "El modo multi-GPU requiere elegir tarjetas explícitamente.",
  "profile.issue.gpuShareWithoutGpu": "El reparto por tarjetas requiere elegir tarjetas explícitamente.",
  "profile.issue.gpuModeRequiredAll": "Con todas las tarjetas el motor exige un modo multi-GPU (peer o split).",
  "profile.issue.gpuShareCountUnknown":
    "Con «todas las tarjetas» no puede fijarse un reparto: la app no sabe cuántas hay.",
  "profile.issue.gpuCardsEmpty": "No se ha seleccionado ninguna tarjeta.",
  "profile.issue.gpuCardsDuplicated": "Hay tarjetas repetidas en la selección.",
  "profile.issue.gpuModeWithOneCard":
    "El modo multi-GPU con una sola tarjeta es rechazado por el motor; quítalo o elige más tarjetas.",
  "profile.issue.gpuModeRequired": "Con varias tarjetas el motor exige un modo multi-GPU (peer o split).",
  "profile.issue.gpuShareWithoutMode": "El reparto por tarjetas requiere elegir un modo multi-GPU.",
  "profile.issue.gpuShareCountMismatch":
    (p: { values: number; cards: number }, f: BackendFormat) =>
      `El reparto indica ${f.raw(p.values)} valores para ${f.raw(p.cards)} tarjetas; deben coincidir.`,
  "profile.issue.gpuShareZero": "El reparto por tarjeta debe ser un número positivo.",
  "profile.issue.peerReserveTooLow":
    (p: { minimum: number; value: number }, f: BackendFormat) =>
      `La reserva de la tarjeta peer debe ser de al menos ${f.raw(p.minimum)} MiB; has puesto ${f.raw(p.value)}.`,
  "profile.issue.pythonNotDetected":
    "No se ha podido autodetectar Python junto a la instalación del motor; indica la ruta manualmente.",

  // ── engines/dependencies.rs ──
  "dependency.item.literal":
    (p: { text: string }) =>
      `${p.text}`,
  "dependency.item.all":
    (p: { items: readonly string[] }) =>
      `${p.items.join(", ")}`,
  "dependency.item.capped":
    (p: { items: readonly string[]; more: number }, f: BackendFormat) =>
      `${p.items.join(", ")} y ${f.raw(p.more)} más`,
  "dependency.item.interpreter":
    (p: { path: string; version: string }) =>
      `${p.path} (versión ${p.version})`,
  "dependency.guidance.cudaVersion":
    (p: { major: string }) =>
      `Deja disponibles en tu sistema las bibliotecas CUDA ${p.major} (la documentación del motor exige que estén en la ruta de bibliotecas; en Windows, el PATH). La app no las instala: solo te indica qué falta.`,
  "dependency.guidance.cuda":
    "Deja disponibles en tu sistema las bibliotecas de CUDA (la documentación del motor exige que estén en la ruta de bibliotecas; en Windows, el PATH). La app no las instala: solo te indica qué falta.",
  "dependency.guidance.visualCpp":
    "Faltan o son demasiado antiguas. Vuelve a instalar ForJalAI, que las trae, o instala «Microsoft Visual C++ Redistributable» (x64) desde la página oficial de Microsoft; después, abre ForJalAI otra vez.",
  "dependency.detail.scopeUnknown":
    "El alcance del requisito depende de un hecho de este equipo que se desconoce: no puede evaluarse.",
  "dependency.detail.pinnedMissing":
    (p: { file: string; items: string }) =>
      `Faltan requisitos fijados de ${p.file}: ${p.items}.`,
  "dependency.detail.pinnedMissingManaged":
    (p: { file: string; items: string }) =>
      `Faltan requisitos fijados de ${p.file}: ${p.items}. La app los instalará o reparará al preparar la instalación.`,
  "dependency.detail.librariesMissing":
    (p: { patterns: string; searched: string }) =>
      `No se encontró(ron) las bibliotecas con patrón(es) ${p.patterns}: se buscaron en: ${p.searched}.`,
  "dependency.detail.librariesNowhere":
    (p: { patterns: string }) =>
      `No se encontró(ron) las bibliotecas con patrón(es) ${p.patterns}: se buscaron en: ningún directorio de búsqueda disponible.`,
  "dependency.detail.noProvision":
    (p: { detail: string }) =>
      `${p.detail} El requisito no declara quién lo resuelve: desconocido.`,
  "dependency.label.pythonBase":
    (p: { minimum: string }) =>
      `Python ${p.minimum} o posterior`,
  "dependency.label.pythonVenv": "el entorno Python del motor",
  "dependency.label.pythonRequirements": "las bibliotecas Python del motor",
  "dependency.label.cudaVersion":
    (p: { major: string }) =>
      `las bibliotecas CUDA ${p.major}`,
  "dependency.label.cuda": "las bibliotecas CUDA",
  "dependency.label.visualCpp": "las bibliotecas de Microsoft Visual C++",
  "dependency.label.components": "componentes del motor",
  "dependency.guidance.python":
    (p: { minimum: string }) =>
      `Instala Python ${p.minimum} o posterior desde su página oficial. La app no lo descarga ni lo instala: solo te indica qué falta.`,
  "dependency.guidance.component":
    "Falta un componente que la app no puede instalar por ti: consulta la documentación del motor para prepararlo.",
  "dependency.detail.noCheck":
    "La dependencia no declara cómo comprobarse (sin comprobación declarada en el manifiesto): no puede verificarse (desconocido, no rechazado).",
  "dependency.detail.pythonFoundOne":
    (p: { minimum: string; versions: string; paths: string }) =>
      `Se encontró Python ${p.minimum} o posterior en este equipo (con versión ${p.versions}) en: ${p.paths}.`,
  "dependency.detail.pythonFoundSeveral":
    (p: { minimum: string; versions: string; paths: string }) =>
      `Se encontró Python ${p.minimum} o posterior en este equipo (con versiones ${p.versions}) en: ${p.paths}.`,
  "dependency.detail.pythonMissing":
    (p: { minimum: string }) =>
      `No se encontró Python ${p.minimum} o posterior en este equipo: se buscaron el PATH del sistema y los directorios de instalación conocidos (ningún candidato).`,
  "dependency.detail.pythonUnknown":
    (p: { count: number; minimum: string }, f: BackendFormat) =>
      `Se encontró(ron) ${f.raw(p.count)} intérprete(s) en este equipo pero al menos uno no tiene evidencia de archivo de su versión: no puede descartarse que cumpla ${p.minimum} (desconocido, no rechazado).`,
  "dependency.detail.pythonTooOld":
    (p: { found: readonly string[]; minimum: string }) =>
      `Los intérpretes encontrados en este equipo (${p.found.join("; ")}) no alcanzan el mínimo ${p.minimum}.`,
  "dependency.detail.venvNotYet": "La instalación todavía no tiene .venv preparada.",
  "dependency.detail.venvWillBePrepared": "La app preparará la .venv de la instalación al instalar.",
  "dependency.detail.venvMissing":
    (p: { expected: string }) =>
      `No se encontró .venv en la instalación (se esperaba en ${p.expected}): falta.`,
  "dependency.detail.venvMissingPreparable":
    (p: { expected: string }) =>
      `La instalación no tiene .venv (se esperaba en ${p.expected}): la app la preparará al instalar.`,
  "dependency.detail.venvIncomplete":
    (p: { venv: string }) =>
      `La .venv de la instalación está incompleta (sin marcador de preparación válido en ${p.venv}): la app la borra y la rehace al preparar.`,
  "dependency.detail.venvVersionUnreadable":
    (p: { venv: string }) =>
      `La .venv existe (${p.venv}) pero no se pudo leer su versión (sin pyvenv.cfg legible): desconocido, no rechazado.`,
  "dependency.detail.venvNotComparable":
    (p: { version: string; minimum: string }) =>
      `La versión de la .venv (${p.version}) no es analizable: no puede compararse con el mínimo ${p.minimum}.`,
  "dependency.detail.venvTooOld":
    (p: { version: string; minimum: string }) =>
      `La .venv de la instalación usa Python ${p.version} pero se requiere ${p.minimum} o posterior.`,
  "dependency.detail.venvBroken":
    (p: { version: string; expected: string }) =>
      `La .venv existe (Python ${p.version} según pyvenv.cfg) pero no se encontró su intérprete (${p.expected}): la venv está rota.`,
  "dependency.detail.venvReady":
    (p: { version: string; minimum: string; venv: string; python: string }) =>
      `La .venv de la instalación usa Python ${p.version} (cumple ${p.minimum} o posterior) en ${p.venv}; intérprete: ${p.python}.`,
  "dependency.detail.pinnedNotYet": "Los requisitos fijados de la instalación todavía no están instalados.",
  "dependency.detail.pinnedWillBeInstalled": "La app instalará los requisitos fijados de la instalación al instalar.",
  "dependency.detail.requirementsUnreadable":
    "No se encontró o no se pudo leer requirements.txt en la instalación: no puede verificarse (desconocido, no rechazado).",
  "dependency.detail.pinnedNotPrepared":
    (p: { file: string }) =>
      `Los requisitos fijados de la instalación todavía no se han preparado (${p.file}): la app los instalará al preparar la instalación.`,
  "dependency.item.mismatch":
    (p: { name: string; pinned: string; installed: string }) =>
      `${p.name} fijado a ${p.pinned} pero está instalada la versión ${p.installed}`,
  "dependency.item.notComparable":
    (p: { name: string; installed: string; pinned: string }) =>
      `${p.name} está en versión ${p.installed} (no analizable para comparar con ${p.pinned})`,
  "dependency.item.unpinned":
    (p: { name: string }) =>
      `${p.name} (sin versión fijada)`,
  "dependency.item.unpinnedPresent":
    (p: { name: string; installed: string }) =>
      `${p.name} está presente en versión ${p.installed} (la línea no fija versión exacta: versión no comprobada)`,
  "dependency.detail.partPresentUnverified":
    (p: { items: string }) =>
      `presentes con versión no comprobada: ${p.items}`,
  "dependency.detail.partNotVerifiable":
    (p: { items: string }) =>
      `líneas no comprobables: ${p.items}`,
  "dependency.detail.notVerifiable":
    (p: { parts: readonly string[]; file: string }) =>
      `${p.parts.join("; ")} de ${p.file}: No puede afirmarse «cumplido» sobre lo no comprobable.`,
  "dependency.detail.noPackages":
    (p: { file: string }) =>
      `${p.file} no tiene líneas de paquetes que comprobar: nada que verificar.`,
  "dependency.detail.pinnedPresent":
    (p: { count: number; file: string }, f: BackendFormat) =>
      `Las ${f.raw(p.count)} dependencias fijadas de ${p.file} están presentes en la venv con su versión fijada.`,
  "dependency.detail.osUnknown":
    "El SO de este equipo se desconoce: la comprobación de bibliotecas no puede evaluarse.",
  "dependency.detail.otherOs":
    (p: { os: string; machine: string }) =>
      `La comprobación está declarada para ${p.os} y este equipo es ${p.machine}: no puede evaluarse.`,
  "dependency.item.library":
    (p: { file: string; directory: string }) =>
      `${p.file} en ${p.directory}`,
  "dependency.detail.librariesFound":
    (p: { items: readonly string[] }) =>
      `Bibliotecas encontradas: ${p.items.join("; ")}.`,
  "dependency.note.skipped":
    (p: { path: string; reason: string }) =>
      `Se omitió «${p.path}»: ${p.reason}.`,
  "dependency.note.notChecked":
    (p: { path: string; error: string }) =>
      `No se pudo comprobar «${p.path}»: ${p.error}.`,
  "dependency.note.notAFile":
    (p: { path: string }) =>
      `«${p.path}» no es un archivo.`,
  "dependency.note.tooLarge":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `«${p.path}» supera el límite de ${f.raw(p.limit)} bytes: no se lee (acotamiento declarado).`,
  "dependency.note.notRead":
    (p: { path: string; error: string }) =>
      `No se pudo leer «${p.path}»: ${p.error}.`,
  "dependency.note.directorySkipped":
    (p: { path: string; reason: string }) =>
      `Se omitió el directorio de búsqueda «${p.path}»: ${p.reason}.`,
  "dependency.note.directoryMissing":
    (p: { path: string }) =>
      `El directorio de búsqueda «${p.path}» no existe (habitual en el PATH): informativo, no es un fallo.`,
  "dependency.note.directoryNotRead":
    (p: { path: string; error: string }) =>
      `No se pudo leer el directorio de búsqueda «${p.path}»: ${p.error}.`,
  "dependency.note.directoryCapped":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `El directorio de búsqueda «${p.path}» superó las ${f.raw(p.limit)} entradas: solo se revisaron las primeras (orden alfabético).`,
  "dependency.note.reparsePoint":
    (p: { path: string }) =>
      `Se omitió «${p.path}»: es un punto de reanálisis (enlace o junction).`,
  "dependency.note.tooOld":
    (p: { path: string; version: string; minimum: string }) =>
      `«${p.path}» es de la versión ${p.version}, y el motor necesita la ${p.minimum} o una posterior.`,
  "dependency.note.pyvenvNotRead":
    (p: { venv: string }) =>
      `No se pudo leer pyvenv.cfg de la .venv (${p.venv}): su versión se desconoce.`,
  "dependency.note.sitePackagesMissing":
    (p: { venv: string }) =>
      `No se encontró el site-packages de la .venv (${p.venv}): los paquetes instalados no pueden listarse.`,
  "dependency.note.sitePackagesSkipped":
    (p: { path: string; reason: string }) =>
      `Se omitió el site-packages «${p.path}»: ${p.reason}.`,
  "dependency.note.sitePackagesNotRead":
    (p: { path: string; error: string }) =>
      `No se pudo leer el site-packages «${p.path}»: ${p.error}.`,
  "dependency.note.sitePackagesCapped":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `El site-packages «${p.path}» superó las ${f.raw(p.limit)} entradas: el listado de paquetes puede estar incompleto.`,
  "dependency.error.tooMany":
    (p: { limit: number }, f: BackendFormat) =>
      `La comprobación admite hasta ${f.raw(p.limit)} instalaciones por invocación.`,
  "dependency.error.failed":
    (p: { error: string }) =>
      `La comprobación de dependencias no pudo completarse: ${p.error}`,
  "dependency.note.emptyPath": "La ruta solicitada está vacía: no se pudo evaluar.",
  "dependency.note.outsideScope":
    (p: { path: string; reason: string }) =>
      `La ruta «${p.path}» queda fuera del ámbito autorizado: ${p.reason}.`,
  "dependency.note.unknownExecutable":
    (p: { name: string }) =>
      `El nombre del ejecutable «${p.name}» no corresponde a ningún motor integrado del registro: no se evalúa.`,
  "dependency.note.noManifest":
    (p: { engine: string }) =>
      `El motor «${p.engine}» no tiene manifiesto: sus dependencias no pueden comprobarse.`,
  "dependency.note.invalidManifest":
    (p: { engine: string; error: string }) =>
      `El manifiesto del motor «${p.engine}» es inválido: ${p.error}.`,

  // ── engines/discovery.rs ──
  "discovery.warning.receiptInvalidEngine":
    (p: { path: string }) =>
      `El recibo «${p.path}» referencia un motor que no es un identificador válido del registro: no se reporta como instalación.`,
  "discovery.warning.receiptNotInstallable":
    (p: { path: string }) =>
      `El recibo «${p.path}» referencia un motor que el registro no anuncia como instalable: no se reporta como instalación.`,
  "discovery.warning.installationOutsideScope":
    (p: { path: string; reason: string }) =>
      `El ejecutable «${p.path}» de una instalación de la app ${p.reason} y queda fuera del ámbito autorizado: no se reporta.`,
  "discovery.warning.profileOutsideScope":
    (p: { path: string; reason: string }) =>
      `La ruta «${p.path}» de un perfil guardado ${p.reason} y queda fuera del ámbito autorizado del descubrimiento: no se ha consultado (no se comprueba).`,
  "discovery.warning.profileNotAnEngine":
    (p: { path: string }) =>
      `La ruta «${p.path}» de un perfil guardado no corresponde a un ejecutable de ningún motor integrado; no se reporta como instalación.`,
  "discovery.warning.folderOutsideScope":
    (p: { path: string; reason: string }) =>
      `La carpeta «${p.path}» ${p.reason} y queda fuera del ámbito autorizado del descubrimiento: no se ha escaneado.`,
  "discovery.warning.directoryNotRead":
    (p: { path: string; error: string }) =>
      `No se pudo leer el directorio «${p.path}»: ${p.error}. El resto de la búsqueda continúa.`,
  "discovery.warning.executableLink":
    (p: { path: string }) =>
      `El ejecutable «${p.path}» es un punto de reanálisis (enlace o junction) y quedaría fuera del ámbito autorizado; se omitió.`,
  "discovery.warning.scanLimit":
    (p: { path: string }) =>
      `La búsqueda en «${p.path}» alcanzó sus límites (profundidad, directorios o entradas); puede quedar contenido sin examinar.`,
  "discovery.warning.notSimpleFile":
    (p: { path: string }) =>
      `«${p.path}» no es un archivo local sencillo y queda fuera del ámbito autorizado; se omitió.`,
  "discovery.warning.fileNotChecked":
    (p: { path: string; error: string }) =>
      `No se pudo comprobar «${p.path}»: ${p.error}. El resto de la búsqueda continúa.`,
  "discovery.warning.userFolderEmpty": "Se ignoró una carpeta personalizada sin ruta.",
  "discovery.warning.userFolderRelative":
    (p: { path: string }) =>
      `La carpeta personalizada «${p.path}» no es una ruta absoluta; se ignoró.`,
  "discovery.warning.userFolderNetwork":
    (p: { path: string }) =>
      `La carpeta personalizada «${p.path}» es un recurso de red; el descubrimiento no escanea recursos de red.`,
  "discovery.warning.userFolderCapped":
    (p: { limit: number }, f: BackendFormat) =>
      `Se aceptaron solo las primeras ${f.raw(p.limit)} carpetas personalizadas de esta búsqueda.`,
  "discovery.warning.profilesUnavailable":
    (p: { error: string }) =>
      `No se pudieron leer los perfiles guardados (${p.error}); solo se consultaron las demás fuentes.`,
  "discovery.warning.pathCapped":
    (p: { limit: number }, f: BackendFormat) =>
      `El PATH tiene más de ${f.raw(p.limit)} entradas; solo se procesaron las primeras.`,
  "discovery.error.failed":
    (p: { error: string }) =>
      `El descubrimiento de instalaciones no pudo completarse: ${p.error}`,

  // ── engines/download.rs ──
  "download.error.unreachable":
    "No se ha podido contactar con la fuente oficial de descarga. Comprueba la conexión a Internet e inténtalo de nuevo.",
  "download.error.timeout":
    "La descarga ha superado el tiempo máximo de conexión o de lectura. Puede ser la conexión o el tamaño del paquete; inténtalo de nuevo.",
  "download.error.httpStatus":
    (p: { code: number }, f: BackendFormat) =>
      `La fuente oficial de descarga ha respondido con un error HTTP ${f.raw(p.code)}.`,
  "download.error.rateLimited":
    "La fuente oficial ha alcanzado su límite de peticiones. Espera un rato antes de volver a intentarlo.",
  "download.error.redirect":
    "La descarga ha sido redirigida más veces de las admitidas o sin destino. Esta capa no sigue redirecciones libremente, así que se ha rechazado.",
  "download.error.redirectRejected":
    (p: { reason: string }) =>
      `El destino de la redirección no está autorizado: ${p.reason}.`,
  "download.error.tooLarge":
    "El paquete descargado supera el tamaño máximo permitido (el tamaño publicado por la fuente oficial, o el tope absoluto de 2 GiB). Se ha descartado para proteger la aplicación.",
  "download.error.cancelled":
    "La descarga ha sido cancelada. No se ha instalado nada y la preparación se ha limpiado.",
  "download.error.sourceRejected":
    (p: { reason: string }) =>
      `La URL de descarga no es un destino autorizado: ${p.reason}.`,
  "download.error.digestMismatch":
    (p: { expected: string; computed: string }) =>
      `El paquete descargado NO coincide con el digest SHA-256 publicado por la fuente oficial (esperado ${p.expected}, calculado ${p.computed}). Se ha descartado por completo: no se ha instalado nada.`,
  "download.error.io":
    (p: { reason: string }) =>
      `No se ha podido escribir el paquete descargado en el disco: ${p.reason}.`,
  "download.error.other": "No ha sido posible completar la descarga del paquete. Vuelve a intentarlo.",
  "source.policy.tagSegment":
    (p: { tag: string }) =>
      `el tag «${p.tag}» no cumple la política de segmentos de URL`,
  "source.policy.packageSegment":
    (p: { name: string }) =>
      `el nombre de paquete «${p.name}» no cumple la política de segmentos de URL`,
  "source.policy.urlNotParsable": "la URL no es analizable",
  "source.policy.notDownloadHost":
    (p: { host: string }) =>
      `el host «${p.host}» no es la fuente oficial de descarga autorizada`,
  "source.policy.notReleaseDownload":
    (p: { path: string }) =>
      `la ruta «${p.path}» no es una descarga de releases`,
  "source.policy.invalidDestination":
    (p: { location: string }) =>
      `el destino «${p.location}» no es una URL válida`,
  "source.policy.notCdn":
    (p: { host: string }) =>
      `el host «${p.host}» no es un CDN de descarga autorizado`,

  // ── engines/error.rs ──
  "engine.error.invalidPort":
    (p: { port: string }) =>
      `El puerto «${p.port}» no es válido. Utiliza un número entre 1024 y 65535.`,
  "engine.error.unreachable":
    "No se ha encontrado ningún motor en ese puerto. Comprueba que el motor está en ejecución y que el puerto es el correcto.",
  "engine.error.timeout":
    "El motor no ha respondido a tiempo. Puede estar iniciándose o muy saturado; inténtalo de nuevo.",
  "engine.error.redirect":
    "El servidor ha devuelto una redirección. Una API local no debería redirigir, así que la respuesta se ha rechazado.",
  "engine.error.tooLarge":
    "La respuesta del servidor es demasiado grande para procesarse con seguridad. Se ha descartado para proteger la aplicación.",
  "engine.error.httpStatus":
    (p: { code: number }, f: BackendFormat) =>
      `La API del motor ha respondido con un error HTTP ${f.raw(p.code)}.`,
  "engine.error.invalidJson":
    "La API del motor ha devuelto datos que no son un JSON válido. El servidor podría estar averiado o no ser la API esperada.",
  "engine.error.badStructure":
    "La API ha respondido, pero con una estructura inesperada: no parece una lista de modelos. Puede que ese servicio no sea Basalt.",
  "engine.error.other":
    "No ha sido posible completar la comunicación con el motor. Vuelve a intentarlo.",

  // ── engines/extract.rs ──
  "extract.error.unsafePath":
    (p: { entry: string }) =>
      `El paquete contiene una entrada con una ruta insegura («${p.entry}»): las rutas de un archive instalado deben ser relativas y segura. Se ha rechazado.`,
  "extract.error.notRegular":
    (p: { entry: string }) =>
      `El paquete contiene una entrada que no es un fichero regular ni un directorio («${p.entry}»): los enlaces y dispositivos no se admiten en una instalación. Se ha rechazado.`,
  "extract.error.encrypted":
    (p: { entry: string }) =>
      `El paquete contiene una entrada cifrada («${p.entry}»): no se admiten entradas cifradas. Se ha rechazado.`,
  "extract.error.tooLarge":
    (p: { reason: string }) =>
      `El paquete supera un límite de extracción (${p.reason}). Se ha descartado para proteger la aplicación.`,
  "extract.error.cancelled":
    "La extracción ha sido cancelada. No se ha instalado nada y la preparación se ha limpiado.",
  "extract.error.invalidArchive":
    (p: { reason: string }) =>
      `El paquete no es un archive válido o legible: ${p.reason}.`,
  "extract.error.io":
    (p: { reason: string }) =>
      `No se ha podido escribir el paquete extraído: ${p.reason}.`,
  "extract.reason.emptyComponent": "componente vacío o reservado («.»/«..»)",
  "extract.reason.componentLength":
    (p: { limit: number }, f: BackendFormat) =>
      `un componente de ruta supera ${f.raw(p.limit)} caracteres`,
  "extract.reason.reservedCharacters":
    (p: { component: string }) =>
      `el componente «${p.component}» contiene caracteres reservados`,
  "extract.reason.depth":
    (p: { limit: number }, f: BackendFormat) =>
      `la profundidad de una ruta supera ${f.raw(p.limit)} componentes`,
  "extract.reason.noComponents": "la entrada no tiene componentes de ruta",
  "extract.reason.missing": (p: { path: string }) => `no trae «${p.path}», que hace falta`,
  "extract.reason.repeated": (p: { path: string }) =>
    `dos cosas con el mismo nombre: ${p.path}`,
  "project.error.wholeDrive": "No se abre una unidad entera: elige la carpeta del proyecto.",
  "project.error.windows": "No se abre la carpeta de Windows.",
  "project.error.wholeUser": "No se abre la carpeta entera de un usuario: ahí están sus contraseñas guardadas. Elige la del proyecto.",
  "project.error.appData": "No se abre AppData: ahí guardan los programas tus contraseñas y sesiones.",
  "project.error.credentials": "No se abre una carpeta de claves o de control de versiones. Elige la del proyecto.",
  "project.error.network": "No se abren carpetas de red: copia el proyecto a este equipo.",
  "project.error.missing": "La carpeta ya no está donde estaba.",
  "project.error.missingZip": "El .zip ya no está donde estaba.",
  "project.error.notFolder": "Eso no es una carpeta.",
  "project.error.unreadable": "Windows no deja leer esa carpeta.",
  "project.error.badZip": (p: { reason: string }) =>
    `No se abre este .zip: ${p.reason}`,
  "project.zip.unsafePath": "Este .zip trae archivos con rutas que se salen de su carpeta. Es lo que haría uno malicioso: no se abre.",
  "project.zip.link": "Este .zip trae enlaces a otros sitios: no se abre.",
  "project.zip.encrypted": "Este .zip tiene contraseña: ábrelo tú y elige la carpeta.",
  "project.zip.tooMany": (p: { limit: number }, f: BackendFormat) =>
    `Este .zip tiene más de ${f.count(p.limit)} archivos: ábrelo tú y elige la carpeta.`,
  "project.zip.tooBig": (p: { mb: number }, f: BackendFormat) =>
    `Lo que hay dentro de este .zip pasa de ${f.raw(p.mb)} MB: no se abre. Si es tuyo, ábrelo tú y elige la carpeta.`,
  "project.zip.broken": "Este archivo está dañado o no es un .zip.",
  "project.zip.network": "No se abre un .zip que está en la red: cópialo a este equipo.",
  "project.zip.cloud": "Este .zip solo está en la nube: descárgalo antes.",
  "project.zip.unreadable": "Windows no deja leer este .zip.",
  "project.error.notOpen": "Ese proyecto no está abierto.",
  // Archivos adjuntos (T13)
  "attachment.problem.unknown": (p: { name: string }) =>
    `«${p.name}» no es un tipo de archivo que ForJalAI sepa leer.`,
  "attachment.problem.password": (p: { name: string }) =>
    `«${p.name}» tiene contraseña. Ábrelo, guárdalo sin ella y adjunta esa copia.`,
  "attachment.problem.tooOld": (p: { name: string }) =>
    `«${p.name}» es de un Word de 1995 o anterior. Ábrelo, guárdalo como .docx y adjunta ese.`,
  "attachment.problem.damaged": (p: { name: string }) =>
    `«${p.name}» está dañado o incompleto y no se ha podido leer.`,
  "attachment.problem.empty": (p: { name: string }) =>
    `En «${p.name}» no hay nada escrito que se pueda leer.`,
  "attachment.problem.noReader": (p: { name: string }) =>
    `«${p.name}» es una imagen, y a este Windows le falta su lector de texto. Se añade con tu idioma, en Configuración › Hora e idioma › Idioma y región.`,
  "attachment.problem.tooBig": (p: { name: string }) =>
    `«${p.name}» es demasiado grande. Adjunta solo la parte que necesites.`,
  "attachment.problem.nested": (p: { name: string }) =>
    `«${p.name}» es un .zip dentro de otro. Sácalo y adjúntalo aparte.`,
  "attachment.problem.picture": (p: { name: string }) =>
    `«${p.name}» es una imagen. Sácala y adjúntala aparte.`,
  "attachment.problem.tooSlow": (p: { name: string }) =>
    `Leer «${p.name}» llevaba demasiado tiempo y se ha dejado.`,
  "attachment.problem.stopped": (p: { name: string }) =>
    `Se ha dejado de leer «${p.name}».`,
  "attachment.problem.notStarted": (p: { name: string }) =>
    `No se ha podido leer «${p.name}»: el lector de archivos no arranca. Cierra ForJalAI, ábrelo otra vez y prueba de nuevo.`,
  "attachment.problem.notSaved": (p: { name: string }) =>
    `No se ha podido guardar lo leído de «${p.name}». Mira si queda sitio en el disco.`,
  "project.error.badName": "Ese nombre no vale para una carpeta de Windows. Prueba con otro.",
  "project.error.unavailable": (p: { code: string }) =>
    `Ahora no se pueden usar los proyectos (${p.code}).`,
  "project.error.failed": (p: { error: string }) =>
    `No se ha podido abrir: ${p.error}`,
  "project.refusal.notFound": "Ya no está ahí.",
  "project.refusal.link": "Es un enlace a otro sitio: no se sigue.",
  "project.refusal.cloud": "Solo está en la nube.",
  "project.refusal.denied": "Windows no deja leerlo.",
  "project.refusal.inUse": "Lo está usando otro programa.",
  "project.refusal.unreadable": "No se ha podido leer.",
  "change.refused.missing": "El archivo ya no está ahí.",
  "change.refused.link": "Ahora es un enlace a otro sitio: no se ha escrito nada.",
  "change.refused.hidden": "Está oculto. Enséñalo en «Archivos» para poder cambiarlo.",
  "change.refused.cloud": "Solo está en la nube: descárgalo antes.",
  "change.refused.inUse": "Lo está usando otro programa. Ciérralo y vuelve a intentarlo.",
  "change.refused.denied": "Windows no deja escribir ahí.",
  "change.refused.tooBig": "El archivo pasaría de 1 MB.",
  "change.refused.unreadable": "No se ha podido leer el archivo, así que no se ha tocado.",
  "change.refused.changed": "El archivo ha cambiado después de aplicarlo, así que no se deshace: se perdería lo nuevo.",
  "change.refused.exists": "Ya hay un archivo con ese nombre: no se ha tocado.",
  "change.refused.readOnly": "El archivo es de solo lectura.",
  "change.refused.linked": "El archivo tiene más de un nombre en el disco (enlaces físicos): cámbialo tú.",
  "change.refused.noSpace": "No queda sitio en el disco. No se ha cambiado nada.",
  "change.refused.badName": "Windows no admite ese nombre, o la ruta es demasiado larga.",
  "change.refused.unfit": "El archivo ha cambiado y este cambio ya no encaja. Pídeselo otra vez al modelo.",
  "change.refused.encoding": "El archivo está guardado con una codificación antigua que no admite alguna de esas letras.",
  "change.refused.noCopy": "La copia de lo que había ya no está: se guardan 30 días. No se puede deshacer.",
  "change.refused.zip": "Un .zip no se cambia: guarda antes el proyecto en una carpeta.",
  "change.error.gone": "Ese cambio ya no está guardado.",
  "change.error.copy": (p: { error: string }) =>
    `No se ha podido guardar antes una copia del archivo, así que no se ha tocado: ${p.error}`,
  "skill.error.file": (p: { path: string }) =>
    `Uno de sus archivos no se puede leer: ${p.path}`,
  "skill.error.unreadable": "No se ha podido leer.",
  "skill.error.tooMuch": (p: { files: number; mb: number; each: number }, f: BackendFormat) =>
    `Es demasiado grande para una habilidad: caben ${f.count(p.files)} archivos, ${f.raw(p.each)} MB cada uno y ${f.raw(p.mb)} MB en total.`,
  "skill.error.noMain": "Le falta el archivo SKILL.md.",
  "skill.error.noHeader":
    "A su SKILL.md le falta la cabecera: tiene que empezar con una línea «---», su nombre, cuándo usarla y otra línea «---».",
  "skill.error.noDescription": "No dice cuándo usarla, y sin eso el modelo no sabría cuándo cargarla.",
  "skill.error.noName": "De su nombre no sale ninguno que valga: hacen falta letras o números.",
  "skill.error.gone": "Ya no está ahí. Vuelve a mirar.",
  "skill.error.noSpace": "No queda sitio en el disco. No se ha guardado nada.",
  "skill.error.save": (p: { error: string }) => `No se ha podido guardar: ${p.error}`,
  "skill.error.badName": "Ese nombre no vale: solo minúsculas sin tildes, números y guiones.",
  "skill.error.longDescription": "«Cuándo usarla» no puede pasar de 1.024 letras.",
  "skill.error.noBody": "Faltan las instrucciones.",
  "skill.error.taken": "Ya tienes una con ese nombre. Ponle otro, o cambia la que hay.",
  "skill.error.notYours":
    "Viene de fuera: cámbiala en su sitio y ForJalAI te enseñará qué ha cambiado.",
  "skill.error.changed": "Ha cambiado mientras la mirabas. Vuelve a abrirla.",
  "project.unpack.taken": "Esa carpeta ya es de otro proyecto de la lista. Elige otra.",
  "project.unpack.notEmpty": "Esa carpeta no está vacía. Elige una vacía, o crea una nueva en la misma ventana.",
  "project.unpack.folder": "Esa carpeta no se puede usar para un proyecto.",
  "project.unpack.failed": (p: { reason: string }) =>
    `No se ha podido guardar el proyecto y la carpeta se ha quedado vacía. ${p.reason}`,
  "extract.reason.forbiddenComponent":
    (p: { path: string; component: string }) =>
      `la ruta «${p.path}» contiene un componente no admisible (${p.component})`,
  "extract.reason.fileSize":
    (p: { limit: number }, f: BackendFormat) =>
      `un archivo del paquete supera ${f.raw(p.limit)} bytes`,
  "extract.reason.totalSize":
    (p: { limit: number }, f: BackendFormat) =>
      `el total descomprimido del paquete supera ${f.raw(p.limit)} bytes`,
  "extract.reason.entryCount":
    (p: { count: number; limit: number }, f: BackendFormat) =>
      `el archive tiene ${f.raw(p.count)} entradas (máximo ${f.raw(p.limit)})`,
  "extract.reason.declaredSize":
    (p: { entry: string; declared: number; limit: number }, f: BackendFormat) =>
      `la entrada «${p.entry}» declara ${f.raw(p.declared)} bytes (máximo ${f.raw(p.limit)})`,
  "extract.reason.entryLimit":
    (p: { limit: number }, f: BackendFormat) =>
      `el archive tiene más de ${f.raw(p.limit)} entradas`,
  "extract.kind.hardLink": "enlace físico",
  "extract.kind.symlink": "enlace simbólico",
  "extract.kind.charDevice": "dispositivo de caracteres",
  "extract.kind.blockDevice": "dispositivo de bloques",
  "extract.kind.fifo": "tubería con nombre (fifo)",
  "extract.kind.continuous": "entrada continua",
  "extract.kind.gnuSparse": "fichero sparse GNU",
  "extract.kind.special": "tipo especial",
  "extract.reason.specialEntry":
    (p: { kind: string; path: string }) =>
      `${p.kind} («${p.path}»)`,

  // ── engines/guided.rs ──
  "guided.evidence.ramExperts":
    (p: { model: string; source: string }) =>
      `Nivel de expertos en RAM documentado por la guía de ${p.model}: ${p.source}.`,
  "guided.evidence.ramNoExperts": "Familia sin nivel de expertos en RAM documentado.",
  "guided.evidence.ramResident":
    (p: { cells: number }, f: BackendFormat) =>
      `Reparto del KV documentado (§kv-resident): «Keep N cells of KV in VRAM and the rest in pinned RAM» (mínimo ${f.count(p.cells)} celdas para esta familia).`,
  "guided.evidence.ramResidentNoMinimum":
    "Reparto del KV documentado (§kv-resident): «Keep N cells of KV in VRAM and the rest in pinned RAM» (mínimo sin mínimo documentado celdas para esta familia).",
  "guided.evidence.ramNgram":
    "La tabla de n-gramas se fija en RAM porque el disco es mecánico (la documentación lo exige: «A rotational disk needs ram»); su tamaño leído de la cabecera es hecho del equipo.",
  "guided.evidence.ram":
    (p: { notes: readonly string[] }) =>
      `docs/configuration/index.md §Expert cache and memory (\`ram-reserve-mib\` 2048), §Conversation cache (\`checkpoint-pool-mib\` 4096) y docs/running.md §Memory floors. ${p.notes.join(" ")}`,
  "guided.evidence.disk":
    (p: { source: string }) =>
      `Lectura desde disco documentada: ${p.source}. Espacio libre del volumen: hecho del equipo (sysinfo). Certeza del nivel: HECHO DEL EQUIPO (la cifra es el espacio libre del volumen).`,
  "guided.evidence.diskNgram":
    (p: { source: string; bytes: number }, f: BackendFormat) =>
      `Lectura desde disco documentada: ${p.source}. Espacio libre del volumen: hecho del equipo (sysinfo). Tamaño de la tabla de n-gramas: hecho del equipo (${f.count(p.bytes)} bytes leídos de la cabecera). Certeza del nivel: HECHO DEL EQUIPO (la cifra es el espacio libre del volumen).`,
  "guided.evidence.vramSections":
    (p: { source: string }) =>
      `Tamaños de sección: HECHO del equipo (tabla de secciones de la cabecera del archivo \`.basalt\`, formato documentado leído de solo lectura; nunca se calcula el SHA). Roles por sección: documentación de la familia (${p.source}). Reservas: docs/configuration/index.md §Expert cache and memory (\`expert-cache auto\`, \`vram-reserve-mib\` 700 en Flash-Next) y docs/configuration/gpus.md §Two 16 GB cards (\`peer-reserve-mib\` 600). El reparto es una ESTIMACIÓN declarada.`,
  "guided.evidence.vramByFile":
    "docs/configuration/index.md §Expert cache and memory (`expert-cache auto`, `vram-reserve-mib` 700 en Flash-Next) y docs/configuration/gpus.md §Two 16 GB cards (`peer-reserve-mib` 600). Pesos ≈ tamaño del archivo (estimación).",
  "guided.evidence.diskNotRead":
    "La documentación de esta familia no documenta lecturas del disco durante el servicio. Espacio libre del volumen: hecho del equipo (sysinfo). Certeza del nivel: HECHO DEL EQUIPO (la cifra es el espacio libre del volumen).",
  "guided.evidence.name": "Decisión de la app sobre el store de perfiles (nombres únicos al crear).",
  "guided.evidence.exePath":
    "Instalación elegida por el usuario; existencia y tipo del archivo: hecho del equipo (lectura de metadatos de solo lectura). Estructura del paquete verificada por el descubrimiento (T1.2) y la comprobación de dependencias (T1.4C).",
  "guided.evidence.pythonPath":
    "Autodetección junto a la instalación (config.rs) y existencia del intérprete: hecho del equipo (lectura de metadatos de solo lectura). Diseño de la preparación (T1.5B); docs/platforms.md del paquete: «Python 3.12+ with the requirements in a .venv at the archive's top directory, which bin/basalt serve uses when it is there».",
  "guided.evidence.modelPath":
    "Archivo elegido por el usuario (diálogo seguro o descubrimiento de solo lectura); existencia, tamaño y cabecera: hechos del equipo (lectura de solo lectura acotada).",
  "guided.evidence.gpu":
    "docs/configuration/gpus.md: gpu admite «0», «0,1» o «all», numeradas como nvidia-smi, la primera es la principal. Selección por hechos del equipo (T1.4B) y requisitos del acelerador del manifiesto (T1.4A/B).",
  "guided.evidence.gpuMode":
    "docs/configuration/gpus.md §Modes y §Two 16 GB cards; docs/models/qwen4-35b-a3b.md §Memory and cards (peer hasta 4 tarjetas, split hasta 8, ninguno medido en este modelo).",
  "guided.evidence.port":
    "Tabla TCP del kernel (GetTcpTable2, solo lectura); docs/configuration/index.md §Server (port por defecto 8080).",
  "guided.evidence.contextFamily":
    (p: { source: string; contextSource: string; version: string }) =>
      `${p.source}; ${p.contextSource}. Tabla embebida en engines/model_families.rs (versión ${p.version}).`,
  "guided.evidence.contextDefault":
    "docs/configuration/index.md §Context and KV cache («8,192 context», por defecto); docs/models/index.md (§Context: «default 8,192» para todos los modelos).",
  "guided.evidence.kvFamily":
    (p: { source: string }) =>
      `${p.source}; docs/configuration/index.md §Context and KV cache (defecto y valores por modelo).`,
  "guided.evidence.kvDefault":
    "docs/configuration/index.md §Context and KV cache (valores y por defecto por modelo); docs/models/index.md (§--kv).",
  "guided.evidence.kvResidentFamily":
    "docs/configuration/index.md §Context and KV cache (§kv-resident: «min 20,480» o 0; por defecto 0); docs/models/qwen38-flash-next.md §Memory (KV elástico: «not with --kv-resident or --vram-elastic»).",
  "guided.evidence.kvResident":
    "docs/configuration/index.md §Context and KV cache (§kv-resident: «min 20,480» o 0; por defecto 0).",
  "guided.evidence.expertCache":
    "docs/configuration/index.md §Expert cache and memory (§expert-cache: «auto takes what fits after weights, session and reserve»).",
  "guided.evidence.vramReserve":
    "docs/configuration/index.md §Expert cache and memory (§vram-reserve-mib: «700 on Flash-Next»); docs/running.md §Memory floors (el suelo se eleva, no se rechaza).",
  "guided.evidence.ramReserve":
    "docs/configuration/index.md §Expert cache and memory (§ram-reserve-mib: default 2048) y docs/running.md §Memory floors.",
  "guided.evidence.peerReserve":
    "docs/configuration/gpus.md §Two 16 GB cards («peer-reserve-mib (default 600 MiB, at least 128)»).",
  "guided.evidence.residentExperts":
    "docs/configuration/index.md §Automatic settings («When left out, the engine picks ... resident (resident-budget-gib)»).",
  "guided.evidence.parallel":
    "docs/changelog/0.7.2.md («--max-running defaults to 1 on every model») y docs/running.md §Concurrent requests.",
  "guided.evidence.slotFullContext":
    "docs/changelog/0.6.0.md («--slot-full-context and the per-slot split are gone»).",
  "guided.evidence.fit":
    "Tamaño del archivo del modelo (lectura de metadatos) + VRAM/RAM de los hechos del sistema (T1.4B) + reservas propuestas. Estimación declarada: ninguna cifra es una medida.",
  "guided.evidence.familyTable":
    (p: { source: string; version: string }) =>
      `${p.source}; tabla embebida y versionada en engines/model_families.rs (versión ${p.version}).`,
  "guided.evidence.pleIo":
    "docs/configuration/index.md §Expert cache and memory (§ple-io: Qwen4-35B-A3B, DeepSeek y Hy4-flash; «A rotational disk needs ram»); tipo de disco: hecho del equipo (sysinfo).",
  "guided.error.exeMissing":
    (p: { path: string }) =>
      `La ruta al ejecutable «${p.path}» no existe en este equipo.`,
  "guided.error.notFile":
    (p: { path: string }) =>
      `La ruta «${p.path}» no es un archivo.`,
  "guided.error.modelMissing":
    (p: { path: string }) =>
      `La ruta al modelo «${p.path}» no existe en este equipo.`,
  "guided.error.noReport": "La comprobación de la instalación no devolvió informe.",
  "guided.error.exeNotRecognized":
    (p: { path: string }) =>
      `El ejecutable «${p.path}» no corresponde a ningún motor integrado del registro: no se puede proponer una configuración.`,
  "guided.error.noFreePort":
    "No se encontró un puerto libre en el rango comprobado (8080-8180): cierra otros procesos que escuchen o vuelve a intentarlo.",
  "guided.error.modelsScanFailed":
    (p: { error: string }) =>
      `El descubrimiento de modelos no pudo completarse: ${p.error}`,
  "guided.error.suggestFailed":
    (p: { error: string }) =>
      `La sugerencia guiada no pudo completarse: ${p.error}`,

  // ── engines/install.rs ──
  "common.bytes.gib":
    (p: { gib: number; bytes: number }, f: BackendFormat) =>
      `${f.fixed1(p.gib)} GiB (${f.raw(p.bytes)} bytes)`,
  "common.bytes.mib":
    (p: { mib: number; bytes: number }, f: BackendFormat) =>
      `${f.fixed0(p.mib)} MiB (${f.raw(p.bytes)} bytes)`,
  "install.contents.empty": "La carga extraída quedó vacía.",
  "install.item.name":
    (p: { name: string }) =>
      `«${p.name}»`,
  "install.contents.found":
    (p: { names: readonly string[]; hidden: number }, f: BackendFormat) =>
      `Contenido de primer nivel encontrado: ${y(p.names)}${p.hidden > 0 ? ` (+${f.raw(p.hidden)} más)` : ""}.`,
  "install.contents.extracted":
    (p: { names: readonly string[]; hidden: number }, f: BackendFormat) =>
      `Contenido de primer nivel extraído antes del fallo: ${y(p.names)}${p.hidden > 0 ? ` (+${f.raw(p.hidden)} más)` : ""}.`,
  "install.blocker.list":
    (p: { items: readonly string[] }) =>
      `${p.items.join("; ")}.`,
  "install.error.invalidVersion":
    "La versión pedida no es válida como carpeta de instalación: usa solo letras, números, «.» y «-», empezando y terminando por letra o número.",
  "install.error.unknownEngine":
    (p: { id: string }) =>
      `El registro de motores no conoce ningún motor con el identificador «${p.id}».`,
  "install.error.releaseNotFound":
    (p: { version: string }) =>
      `El catálogo conservado no tiene ninguna versión «${p.version}» de este motor: consulta primero el catálogo (la instalación usa lo conservado, nunca una descarga a ciegas).`,
  "install.error.notCompatible":
    (p: { detail: string }) =>
      `La instalación no procede: el paquete recomendado para este equipo no es compatible. ${p.detail}`,
  "install.error.digestMissing":
    "La fuente oficial no publica digest sha256 para este paquete: sin digest verifiable no se instala (no existe «instalar sin verificar» en esta fase).",
  "install.error.digestInvalid":
    (p: { digest: string }) =>
      `El digest publicado para este paquete no tiene la forma reconocida (sha256: + 64 caracteres hex): «${p.digest}».`,
  "install.error.sizeMissing":
    "La fuente oficial no publica el tamaño de este paquete: sin tamaño publicado no se puede acotar la descarga ni comprobar el espacio en disco, así que no se instala (no existe «instalar a ciegas»).",
  "install.error.insufficientSpace":
    (p: { detail: string }) =>
      `No hay espacio suficiente para instalar este paquete: ${p.detail}`,
  "install.error.packageMismatch":
    (p: { reason: string }) =>
      `El paquete recomendado no cruza con el manifiesto del motor: ${p.reason}`,
  "install.error.sourceRejected":
    (p: { reason: string }) =>
      `No se ha podido validar la URL de descarga del paquete: ${p.reason}`,
  "install.error.cardNotSeen":
    "El motor nuevo no ve tu tarjeta gráfica, así que no se ha cambiado nada. Reinicia el equipo y vuelve a intentarlo. Si sigue igual, actualiza el controlador de AMD (AMD Software: Adrenalin Edition).",
  "install.error.alreadyInstalled":
    "Ya existe una instalación de esta versión en la carpeta de la app: no se sobrescribe. Desinstálala primero si quieres reinstalar.",
  "install.error.inProgress":
    (p: { occupant: string }) =>
      `Ya hay otra operación de motor en curso (${p.occupant}): esta app instala o prepara un motor a la vez. Espera a que termine (o cancélala donde se lanzó) e inténtalo de nuevo.`,
  "install.error.cancelled":
    "La instalación ha sido cancelada. No se ha instalado nada y la preparación se ha limpiado.",
  "install.error.entrypointMissing":
    (p: { entrypoint: string; contents: string }) =>
      `El paquete extraído no contiene el entrypoint declarado por el manifiesto («${p.entrypoint}»): se ha descartado la carga (el paquete no contiene lo que el manifiesto declara). ${p.contents}`,
  "install.error.entrypointCheckFailed":
    (p: { entrypoint: string; reason: string; contents: string }) =>
      `No se ha podido comprobar el entrypoint declarado por el manifiesto («${p.entrypoint}»): el sistema de archivos respondió «${p.reason}» y los reintentos acotados no fueron suficientes. Sin comprobación posible no se puede afirmar que el paquete lo contenga: se ha descartado la carga por seguridad. ${p.contents}`,
  "install.error.outsideScope":
    (p: { reason: string }) =>
      `La carpeta de instalación queda fuera del ámbito autorizado: ${p.reason}`,
  "install.error.storage":
    (p: { reason: string }) =>
      `No se ha podido completar la operación de almacenamiento: ${p.reason}`,
  "install.error.notFound":
    (p: { id: string }) =>
      `No existe ninguna instalación hecha por la app con el identificador «${p.id}».`,
  "install.error.inUse":
    (p: { detail: string }) =>
      `No se puede desinstalar: la instalación está en uso. ${p.detail}`,
  "install.error.internal":
    (p: { reason: string }) =>
      `La instalación no pudo completarse por un fallo interno: ${p.reason}`,
  "install.error.extractDiagnosed":
    (p: { error: string; contents: string }) =>
      `${p.error} ${p.contents}`,
  "install.error.feedCheckFailed":
    (p: { phrase: string; detail: string }) =>
      `No se pudo verificar la release: ${p.phrase} Detalle: ${p.detail}`,
  "install.error.feedCheckIncomplete":
    (p: { reason: string }) =>
      `No se pudo completar la verificación de la release: ${p.reason}. No se instaló nada.`,
  "install.reason.urlMismatch":
    (p: { published: string; expected: string }) =>
      `la URL publicada «${p.published}» no coincide con la forma esperada a partir de la fuente oficial «${p.expected}»`,
  "install.reason.taskFailed":
    (p: { error: string }) =>
      `la instalación no pudo completarse: ${p.error}`,
  "install.reason.noParent": "ruta de instalación sin directorio padre",
  "install.reason.feedUrl":
    (p: { tag: string }) =>
      `no se pudo construir la dirección del canal de actualizaciones de la release «${p.tag}» desde la fuente oficial (datos no válidos): la verificación no procede y no se instaló nada`,
  "install.reason.noBundledRuntime":
    "el paquete extraído no trae el runtime incluido declarado del Terminal (python/python.exe + strata.py): no tiene la forma documentada",
  "install.reason.feedNotRun":
    (p: { error: string }) =>
      `no se pudo ejecutar la verificación: ${p.error}`,
  "install.reason.feedTimeout": "la verificación agotó su plazo y se detuvo",
  "install.reason.feedNoExitCode":
    (p: { detail: string }) =>
      `la verificación terminó sin código de salida reconocible: ${p.detail}`,
  "install.reason.topLevelNotChecked":
    (p: { error: string }) =>
      `no se pudo comprobar la forma del primer nivel de la carga: ${p.error}`,
  "install.reason.wrapperNotChecked":
    (p: { error: string }) =>
      `no se pudo comprobar si el envoltorio contiene el entrypoint: ${p.error}`,
  "install.reason.stagingFolder": "no se pudo crear una carpeta de preparación única",
  "install.reason.receiptNotSerialized":
    (p: { error: string }) =>
      `el recibo no se pudo serializar: ${p.error}`,
  "install.reason.receiptTooLarge": "el recibo de instalación supera el tamaño máximo",
  "install.receipt.rootNotRead":
    (p: { path: string; error: string }) =>
      `No se pudo leer la raíz de instalaciones «${p.path}»: ${p.error}. No se reporta ninguna instalación de la app.`,
  "install.receipt.engineLimit":
    (p: { limit: number }, f: BackendFormat) =>
      `Se alcanzó el límite de ${f.raw(p.limit)} motores del escaneo de instalaciones: puede haber instalaciones sin listar.`,
  "install.receipt.engineNotRead":
    (p: { path: string; error: string }) =>
      `No se pudo leer el directorio del motor «${p.path}»: ${p.error}. Las demás instalaciones continúan.`,
  "install.receipt.versionLimit":
    (p: { limit: number; path: string }, f: BackendFormat) =>
      `Se alcanzó el límite de ${f.raw(p.limit)} versiones del escaneo de instalaciones para «${p.path}»: puede haber instalaciones sin listar.`,
  "install.receipt.receiptLimit":
    (p: { limit: number }, f: BackendFormat) =>
      `Se alcanzó el límite de ${f.raw(p.limit)} recibos del escaneo de instalaciones: puede haber instalaciones sin listar.`,
  "install.receipt.notQueried":
    (p: { path: string; error: string }) =>
      `No se pudo consultar el recibo «${p.path}»: ${p.error}. Las demás instalaciones continúan.`,
  "install.receipt.tooLarge":
    (p: { path: string; limit: number }, f: BackendFormat) =>
      `El recibo «${p.path}» supera el tamaño máximo (${f.raw(p.limit)} bytes): se omite.`,
  "install.receipt.notRead":
    (p: { path: string; error: string }) =>
      `No se pudo leer el recibo «${p.path}»: ${p.error}. Las demás instalaciones continúan.`,
  "install.receipt.invalid":
    (p: { path: string; reason: string }) =>
      `El recibo «${p.path}» es inválido: ${p.reason} Se omite (no se actúa sobre un recibo corrupto).`,
  "install.receipt.schemaMismatch":
    (p: { error: string }) =>
      `no sigue el esquema esperado (${p.error})`,
  "install.receipt.schemaVersion":
    (p: { found: number; supported: number }, f: BackendFormat) =>
      `su esquema es «${f.raw(p.found)}» y esta app solo entiende el «${f.raw(p.supported)}»`,
  "install.receipt.versionInvalid":
    (p: { version: string }) =>
      `su versión «${p.version}» no es válida como carpeta de instalación`,
  "install.receipt.engineInvalid":
    (p: { engine: string }) =>
      `su motor «${p.engine}» no es un identificador válido del registro`,
  "install.receipt.idInvalid": "su identificador de instalación no cumple la política de identificadores",
  "install.receipt.locationMismatch":
    (p: { path: string; expected: string }) =>
      `su ruta «${p.path}» no corresponde a su ubicación «${p.expected}»`,
  "install.receipt.entrypointInvalid": "su entrypoint no es una ruta relativa segura",
  "install.blocker.supervisorExecutable": "el gestor de motores está ejecutando un ejecutable de esta carpeta",
  "install.blocker.profile":
    (p: { name: string; id: string }) =>
      `el perfil guardado «${p.name}» (id: ${p.id}) apunta a esta carpeta`,
  "install.reason.receiptPathMismatch":
    (p: { path: string; expected: string }) =>
      `la ruta del recibo «${p.path}» no corresponde a su ubicación estructural «${p.expected}»: no se toca nada`,
  "install.reason.notMovedToTrash":
    (p: { path: string; error: string }) =>
      `no se pudo mover la instalación a la papelera «${p.path}»: ${p.error}`,
  "install.reason.notDeletedFromTrash":
    (p: { path: string; error: string }) =>
      `la instalación se movió a la papelera «${p.path}» pero no se pudo borrar: ${p.error}`,
  "install.reason.spaceEstimate":
    (p: { needed: string; factor: number; size: string; free: string }, f: BackendFormat) =>
      `se estiman ${p.needed} libres necesarios (${f.raw(p.factor)}× el tamaño publicado de ${p.size}) y solo hay ${p.free} en el volumen de destino`,
  "install.reason.noPackageForMachine":
    "ningún paquete publicado de esta release casa con el manifiesto del motor para este equipo",
  "install.reason.companionCollision": (p: { name: string }) =>
    `los dos paquetes traen «${p.name}» y no se sobrescribe ninguno`,
  "install.reason.assetGone":
    (p: { name: string }) =>
      `el asset recomendado «${p.name}» ya no está en la release conservada`,
  "install.reason.packageNotDeclared":
    (p: { index: number }, f: BackendFormat) =>
      `el manifiesto no declara el paquete ${f.raw(p.index)} que el evaluador recomendó`,
  "install.reason.globMismatch":
    (p: { name: string; pattern: string }) =>
      `el asset «${p.name}» no cruza con el glob «${p.pattern}» del paquete declarado`,
  "install.reason.dataFolder":
    (p: { error: string }) =>
      `no se pudo resolver la carpeta de datos local de la app: ${p.error}`,
  "install.reason.enginePlanned":
    (p: { engine: string }) =>
      `el motor «${p.engine}» tiene integración planificada: todavía no se puede instalar`,
  "install.reason.engineNoSource":
    (p: { engine: string }) =>
      `el motor «${p.engine}» no tiene fuente oficial verificada: no se puede instalar`,
  "install.reason.engineNoManifest":
    (p: { engine: string }) =>
      `el motor «${p.engine}» no tiene manifiesto de paquetes: no se puede instalar`,
  "install.reason.engineInvalidManifest":
    (p: { engine: string; error: string }) =>
      `el manifiesto del motor «${p.engine}» es inválido: ${p.error}`,
  "install.blocker.supervisorProfileGone":
    "el gestor de motores está ejecutando un motor cuyo perfil ya no se puede resolver",
  "install.blocker.supervisorUnattributed":
    "el gestor de motores está ejecutando un motor que no puede atribuirse a un perfil",
  "install.reason.usageNotChecked":
    (p: { error: string }) =>
      `no se pudo comprobar si la instalación está en uso: el almacén de perfiles no se pudo leer (${p.error})`,
  "install.reason.uninstallFailed":
    (p: { error: string }) =>
      `la desinstalación no pudo completarse: ${p.error}`,
  "operation.label.otherInstall": "otra instalación de motor",
  "prepare.reason.noExecutable":
    "la instalación no declara un ejecutable verificable: no se puede verificar la preparación",
  "prepare.reason.taskFailed":
    (p: { error: string }) =>
      `la preparación no pudo completarse: ${p.error}`,
  "prepare.error.taskFailed":
    (p: { error: string }) =>
      `La preparación no pudo completarse: ${p.error}`,
  "strata.feed.unexpected": "la verificación terminó de forma inesperada",

  // ── engines/manifest.rs ──
  "manifest.basaltSource.cudaWindowsX64":
    "README.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Requirements): «with an NVIDIA Blackwell GPU (compute capability 12.0)» y «CUDA 13.»; docs/platforms.md del mismo paquete (sección Release archives): «An NVIDIA driver of the R580 branch or newer. The archives are built with CUDA 13.0.2» (la rama R580 es la que sirve CUDA 13.0, es decir, API CUDA del driver 13); corroborado en el paquete basalt-v0.6.2-windows-x64. El máximo documentado es la propia cifra documentada (12.0): la fuente no documenta ninguna otra compute capability para este paquete",
  "manifest.basaltSource.cudaLinuxX64":
    "README.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Requirements): «Linux x86-64 with AVX2 ... with an NVIDIA Blackwell GPU (compute capability 12.0)» y «CUDA 13.»; docs/platforms.md del mismo paquete (sección Release archives); corroborado en el paquete basalt-v0.6.2-windows-x64. El máximo documentado es la propia cifra documentada (12.0): la fuente no documenta ninguna otra compute capability para este paquete",
  "manifest.basaltSource.cudaLinuxArm64":
    "README.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Requirements): «Or a DGX Spark or another GB10 machine: Linux Arm64 with its integrated Blackwell GPU (12.1)»; docs/platforms.md del mismo paquete: «Arm64 with an integrated Blackwell GPU (sm_121)» y «basalt-vX.Y.Z-linux-arm64.tar.gz (the DGX Spark's, built for 12.1)». El máximo documentado es la propia cifra documentada (12.1): la fuente no documenta ninguna otra compute capability para este paquete",
  "manifest.basaltNote.windowsOs":
    "El requisito documentado es «Windows 10 1903+ x64»; 1903 corresponde al build 18362 (dato público de Microsoft, no una cifra inventada: se usa el número de build para que la comparación futura con la versión real del SO sea numéricamente correcta). El equipo SÍ reporta su versión de SO (sondeo real): en Windows se reporta como «10.0.{build}» porque la versión NT del kernel es 10.0 en todo Windows 10/11 y el build es el segmento que distingue versiones.",
  "manifest.basaltSource.windowsOs":
    "README.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Requirements): «or Windows 10 1903+ x64»; docs/platforms.md del mismo paquete (tabla de plataformas); corroborado en el paquete basalt-v0.6.2-windows-x64",
  "manifest.basaltNote.linuxAvx2":
    "AVX-512 se usa cuando está presente pero NO es requisito: docs/platforms.md indica «AVX2 (AVX-512 used when present)».",
  "manifest.basaltSource.linuxAvx2":
    "README.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Requirements): «Linux x86-64 with AVX2»; docs/platforms.md del mismo paquete (tabla de plataformas)",
  "manifest.basaltName.cudaLibrariesWindows":
    "CUDA 13: bibliotecas de runtime (cudart, cuBLAS) en la ruta de bibliotecas (PATH en Windows)",
  "manifest.basaltNote.cudaLibrariesWindows":
    "Los documentos oficiales NO aclaran quién provee las bibliotecas: los archives NO incluyen bibliotecas CUDA («They hold no CUDA libraries») y no documentan ningún instalador de las runtime. Provision userAction con nota: la app solo orienta (el usuario debe tenerlas en la ruta de bibliotecas, PATH en Windows).",
  "manifest.basaltSource.cudaLibrariesWindows":
    "docs/platforms.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Release archives): «The CUDA 13 runtime libraries (cudart, cuBLAS) on the library path (PATH on Windows)» y «They hold no CUDA libraries and no Python environment»; README.md (sección Requirements): «CUDA 13.»; corroborado en el paquete basalt-v0.6.2-windows-x64 (mismo texto)",
  "manifest.basaltName.cudaLibrariesLinux": "CUDA 13: bibliotecas de runtime (cudart, cuBLAS) en la ruta de bibliotecas",
  "manifest.basaltNote.cudaLibrariesLinux":
    "Los documentos oficiales NO aclaran quién provee las bibliotecas (los archives NO las incluyen): provision userAction con nota, la app solo orienta.",
  "manifest.basaltSource.cudaLibrariesLinux":
    "docs/platforms.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Release archives): «The CUDA 13 runtime libraries (cudart, cuBLAS) on the library path (PATH on Windows)» (la ruta de bibliotecas de Linux es el equivalente de LD_LIBRARY_PATH que busca el comprobador); README.md (sección Requirements): «CUDA 13.»; corroborado en el paquete basalt-v0.6.2-windows-x64",
  "manifest.basaltName.pythonBase": "Python 3.12+ base del equipo (necesario para crear la venv de la instalación)",
  "manifest.basaltNote.pythonBase":
    "El usuario instala Python base; la app solo orienta. Es requisito previo para que la app pueda crear la venv al instalar. La versión se afirma SOLO con evidencia de archivo (la DLL python3XY.dll junto al ejecutable en Windows; el nombre python3.X en Unix): nunca se ejecuta el intérprete.",
  "manifest.basaltSource.pythonBase":
    "README.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Requirements): «Python 3.12+»; docs/platforms.md del mismo paquete (tabla de plataformas): «CUDA, Python | 13, 3.12+» y la creación de la venv con el Python base («python3.12 -m venv .venv» / «py -3.12 -m venv .venv»); corroborado en el paquete basalt-v0.6.2-windows-x64",
  "manifest.basaltName.pythonVenv":
    "Python 3.12+ en la .venv de la instalación (bin/basalt serve la usa cuando está)",
  "manifest.basaltNote.pythonVenv":
    "La app podrá prepararlo al instalar: crear la venv con el Python base del equipo e instalar los requisitos fijados. La versión de la venv se lee de pyvenv.cfg (evidencia de archivo); el intérprete NUNCA se ejecuta.",
  "manifest.basaltSource.pythonVenv":
    "docs/platforms.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Release archives): «Python 3.12+ with the requirements in a .venv at the archive's top directory, which bin/basalt serve uses when it is there»; corroborado en el paquete basalt-v0.6.2-windows-x64 (mismo texto, Python 3.10+ en esa versión)",
  "manifest.basaltName.pythonRequirements":
    "Dependencias fijadas de requirements.txt instaladas en la .venv de la instalación",
  "manifest.basaltNote.pythonRequirements":
    "La app podrá prepararlo al instalar: instalar los paquetes fijados de requirements.txt en la venv. Las líneas con nombre fijado (==versión) se contrastan con los dist-info presentes (nombres normalizados según PEP 503); cualquier otro tipo de línea se declara «no comprobable», nunca «cumplido».",
  "manifest.basaltSource.pythonRequirements":
    "requirements.txt del paquete oficial basalt-v0.7.0-windows-x64 (9 dependencias fijadas con ==versión); docs/platforms.md del mismo paquete (sección Release archives): «with the requirements in a .venv»; README.md (Quick start): «pip install -r requirements.txt»",
  "manifest.basaltName.glibc":
    "glibc ≥ 2.38 y libstdc++ con GLIBCXX_3.4.32 (GCC 13) en los archives Linux precompilados",
  "manifest.basaltNote.glibc":
    "Sin comprobación declarada: comprobar glibc/GLIBCXX exigiría leer el catálogo de símbolos de las bibliotecas del sistema, fuera del alcance de esta fase. El requisito queda declarado desconocido en Linux (nunca cumplido ni rechazado).",
  "manifest.basaltSource.glibc":
    "README.md del paquete oficial basalt-v0.7.0-windows-x64 (sección Requirements): «The prebuilt Linux archives need glibc 2.38 and a libstdc++ with GLIBCXX_3.4.32 (GCC 13's)»; docs/platforms.md del mismo paquete (sección Release archives)",
  "manifest.llamaSource.cuda13":
    ".github/workflows/release.yml de ggml-org/llama.cpp en la etiqueta b13368 (trabajo windows-cuda, 13.5): el paquete lleva solo el código para GPU y las bibliotecas CUDA van en cudart-llama-bin-win-cuda-13.5-x64.zip («extract next to the binaries»). ggml/src/ggml-cuda/CMakeLists.txt en la misma etiqueta: compila código nativo («real») para 8.6, 8.9, 10.3, 12.0 y 12.1. Para 7.5 y 8.0 solo lleva código intermedio, que exige un driver tan nuevo como el propio CUDA 13.5: esas tarjetas van al paquete de CUDA 12. API CUDA 13 del driver: la serie de bibliotecas que trae el paquete",
  "manifest.llamaSource.cuda12":
    ".github/workflows/release.yml de ggml-org/llama.cpp en la etiqueta b13368 (trabajo windows-cuda, 12.4), con las bibliotecas CUDA en cudart-llama-bin-win-cuda-12.4-x64.zip. ggml/src/ggml-cuda/CMakeLists.txt en la misma etiqueta: con CUDA anterior a la 13 compila desde Maxwell (5.0) hasta Hopper (9.0); Blackwell (12.0) no aparece hasta CUDA 12.8. API CUDA 12 del driver: la serie de bibliotecas que trae el paquete",
  "manifest.llamaSource.rocm":
    ".github/workflows/release.yml de ggml-org/llama.cpp en la etiqueta b13368 (trabajo windows-rocm, 10.0.0): compila el código de CUDA para AMD con HIP, para gfx1010 a gfx1201, y no incluye hipBLAS ni rocBLAS («resolve fine via PATH and are not copied»). Sin ellas el motor no ve la tarjeta y trabaja con el procesador: comprobado en una RX 6650 XT. Son las de AMD para ROCm 10.0.0 (stable.repo.amd.com), que no publica su firma: la fijada aquí es la de los archivos bajados ese día. Aquí solo están las arquitecturas de tarjetas con memoria propia; probada, gfx1032",
  "manifest.llamaNote.windowsOs":
    "llama.cpp no publica una tabla de versiones de Windows: el mínimo sale de cómo se compila. Tampoco publica un mínimo de procesador; sus paquetes llevan varias versiones del código y usan la que admite el equipo.",
  "manifest.llamaSource.windowsOs":
    "docs/build.md de ggml-org/llama.cpp en la etiqueta b13368: el programa se compila con «_WIN32_WINNT=0x0A00», que es Windows 10",
  "manifest.llamaName.visualCpp": "Bibliotecas de Microsoft Visual C++ (x64)",
  "manifest.llamaNote.visualCpp":
    "Comprobado en los paquetes de CUDA 13.5 y de AMD (ROCm 10.0) de b13368: ninguno lleva esas bibliotecas, y la documentación de llama.cpp no lo menciona. Medido: con las 14.30 y anteriores el motor se cierra al arrancar; con las 14.40 y posteriores funciona. El instalador de ForJalAI trae las de Microsoft y las deja junto al motor si las de Windows faltan o son más viejas.",
  "manifest.llamaSource.visualCpp":
    "llama-server.exe, llama.dll, ggml-base.dll y ggml-cuda.dll de llama-b13368-bin-win-cuda-13.5-x64.zip: nombran MSVCP140.dll, VCRUNTIME140.dll y VCRUNTIME140_1.dll",
  "manifest.strataNote.windowsOs":
    "La documentación fija «Windows 10/11» (64-bit) SIN build concreto: la versión NT del kernel es 10.0 en todo Windows 10/11 y el equipo la reporta como «10.0.{build}» (misma política que el manifiesto de Basalt, cuya fuente sí documentaba «1903+»). No se inventa un build mínimo no documentado: cualquier Windows 10/11 x64 cumple el requisito documentado. install.ps1 de la release rechaza Windows on ARM («Strata needs an NVIDIA or AMD graphics card and has no engine for ARM processors»)",
  "manifest.strataSource.windowsOs":
    "README.md de Niko1221/Strata (tabla Hardware): «one-click install for Windows / Linux / Mac»; docs/INSTALL.md (tabla What you need): «Windows 10/11 or Linux x86-64 with an NVIDIA RTX GPU»; docs/AMD_HIP.md: «You need Windows 10 or 11 (64-bit), a supported card and a current AMD driver»; install.ps1 de la release v0.2.29: rechaza Windows on ARM",
  "manifest.strataNote.macOs":
    "Cifra documentada tal cual («macOS 15 or newer»). macOS no se valida de verdad en esta tarea (declarado en docs/ARCHITECTURE.md).",
  "manifest.strataSource.macOs":
    "docs/INSTALL.md (tabla What you need): «Apple Silicon Mac, macOS 15 or newer»; README.md (tabla Hardware): «Apple Silicon · M1 or newer»",
  "manifest.strataNote.cpuAvx2":
    "El motor muere con instrucción ilegal si la CPU no puede ejecutarlas y el diagnóstico documentado enumera las banderas que faltan. Alcance x64: el diagnóstico documentado lista banderas de CPU x86 (AVX, AVX2, FMA, F16C) y aplica a las máquinas x86-64 (Windows y Linux x64); en ARM (macOS, Linux aarch64) el concepto de extensión x86 no aplica. LÍMITE DECLARADO: el diagnóstico documenta también FMA y F16C, pero el catálogo de extensiones de CPU de esta fase solo tiene «avx2» y «avx512f»: FMA/F16C quedan DECLARADAS como no comprobadas (nunca se afirma lo no comprobado).",
  "manifest.strataSource.cpuAvx2":
    "docs/TROUBLESHOOTING.md (sección While installing or starting): «exit code 0xC000001D: illegal instruction on Windows … An illegal instruction means the engine ran an instruction the CPU cannot execute; the error lists the AVX, AVX2, FMA and F16C flags the CPU lacks» (el motor exige esas banderas de CPU x86; sin AVX2 el proceso muere con 0xC000001D/SIGILL)",
  "manifest.strataNote.diskWindows":
    "Cifra documentada = tamaño INSTALADO del Terminal en el feed firmado de la release (control/packages platform windows-x86_64: installed_bytes). La documentación no fija ninguna otra cifra de disco para el Terminal en sí (los mínimos de memoria/disco de docs/MODELS.md son POR MODELO, no del Terminal; el motor y el Control actualizado se descargan a las carpetas de datos de Strata, fuera de esta instalación). La app además comprueba espacio antes de instalar (3× el tamaño publicado del archive, T1.5A). Linux x86-64 tiene su propia cifra instalada documentada (requisito terminal-disk-linux-x64); macOS y Linux aarch64 NO tienen cifra instalada en el feed (solo el tamaño comprimido del archive en install-manifest.txt: 43839840 / 80234932 bytes): no se declara requisito no documentado.",
  "manifest.strataSource.diskWindows":
    "feed firmado strata-feed.json de la release v0.2.29 (miembro control, platform windows-x86_64): installed_bytes 208509610, archive strata-control-0.1.78-windows-x86_64.zip de 63667055 bytes; install-manifest.txt de la misma release",
  "manifest.strataNote.diskLinux":
    "Cifra documentada = tamaño INSTALADO del Terminal en el feed firmado (control/packages platform linux-x86_64: installed_bytes). Linux no se valida de verdad en esta tarea (declarado en docs/ARCHITECTURE.md).",
  "manifest.strataSource.diskLinux":
    "feed firmado strata-feed.json de la release v0.2.29 (miembro control, platform linux-x86_64): installed_bytes 340573075, archive strata-control-0.1.78-linux-x86_64.tar.gz de 96682154 bytes",
  "manifest.strataSource.cudaWindowsX64":
    "README.md de Niko1221/Strata (tabla Hardware): «NVIDIA GeForce RTX 20 / 30 / 40 / 50 series»; docs/OLDER_GPUS.md (Support matrix): «RTX 20 (Turing) | 7.5 | supported, the ready-made engine» y «RTX 50 / RTX PRO Blackwell card (compute capability 12.0)»; docs/INSTALL.md (What you need): «CUDA 13 packages require NVIDIA driver 580 or newer; older NVIDIA cards use CUDA 12»; feed firmado strata-feed.json de la release v0.2.29 (paquetes engine windows-x86_64 cuda-cuda12/cuda-cuda13: min_driver nvidia 576.02/580.65). El mínimo (7.5) es la serie más antigua SOPORTADA con motor preparado; las tarjetas anteriores (Maxwell/Pascal/Volta) son rutas experimentales opt-in (docs/OLDER_GPUS.md: «source build», «Opt-in»), no el camino soportado, y no se afirman como compatibilidad. El máximo documentado (12.0) es RTX 50/Blackwell: una arquitectura más nueva queda sin verificar. minCudaDriverApi 12: el driver mínimo documentado (575.51 Linux / 576.02 Windows, motor CUDA 12) sirve la API CUDA 12 y los 580+ (CUDA 13) sirven la 13; la granularidad del esquema (versión MAYOR de la API CUDA del driver) no distingue 576.02 de un driver 52x que también sirva CUDA 12: el mínimo exacto por tarjeta lo aplica el propio actualizador de Strata (min_driver del feed firmado, verificado en cada selección de motor). Las cifras de driver se citan TAL CUAL las documenta la fuente (son números de driver NVIDIA, no la API CUDA del driver). Las cifras de este acelerador son las del camino NVIDIA; las AMD van aparte (alsoFor, T11). Intel (SYCL): la documentación lo declara, pero la app no lo comprueba y NUNCA lo anuncia como compatible",
  "manifest.strataSource.hipWindowsX64":
    "feed firmado strata-feed.json de la release v0.2.34 (el motor principal y el de cada forma de modelo, windows-x86_64): hip-rdna2 para gfx1030, gfx1031 y gfx1032; hip-rdna3 para gfx1100, gfx1101 y gfx1102; hip-rx9070 para gfx1200 y gfx1201. docs/AMD_HIP.md: «The engine package carries the HIP runtime, so only the AMD graphics driver must be installed». El programa es el mismo que con NVIDIA: `strata update` baja aparte el motor de la tarjeta que haya. Comprobado con Inkling 2 Mini en una RX 6650 XT (gfx1032); las demás, según la documentación. Las Radeon que van en el procesador no se ofrecen: no se han probado",
  "manifest.strataSource.cudaLinuxX64":
    "README.md de Niko1221/Strata (tabla Hardware): «NVIDIA GeForce RTX 20 / 30 / 40 / 50 series»; docs/INSTALL.md (What you need): «Windows 10/11 or Linux x86-64 with an NVIDIA RTX GPU» y «CUDA 13 packages require NVIDIA driver 580 or newer; older NVIDIA cards use CUDA 12»; feed firmado strata-feed.json de la release v0.2.29 (paquete engine linux-x86_64 cuda-cuda12: min_driver nvidia 575.51; cuda-cuda13: 580.65). MISMA política que el paquete Windows (mismo camino soportado: mínimo 7.5 = RTX 20, máximo 12.0 = RTX 50/Blackwell documentada; AMD (HIP) e Intel (SYCL) DECLARADOS pero sin verificar por la app —misma declaración que en el paquete Windows—). Linux no se valida de verdad en esta tarea (declarado en docs/ARCHITECTURE.md)",
  "manifest.strataSource.macOsArm64":
    "README.md de Niko1221/Strata (tabla Hardware): «Apple Silicon · M1 or newer»; docs/INSTALL.md (What you need): «Apple Silicon Mac, macOS 15 or newer». Sin cifras de acelerador: la documentación no fija ninguna compute capability para macOS (ese concepto no existe en Metal) y no se inventa ninguna; macOS no se valida de verdad en esta tarea (declarado en docs/ARCHITECTURE.md)",

  // ── engines/model_families.rs ──
  "cite.basalt.contextNoMaximum": "docs/models/models.json (maxContext 262144; la guía no fija máximo)",
  "cite.basalt.diskQwen38":
    "docs/models/qwen38-flash-next.md §Memory y docs/running.md §Memory floors (expertos que se quedan en el SSD)",
  "cite.basalt.diskDeepseek":
    "docs/models/deepseek41.md §Memory (tabla Engram leída del pack con ple-io direct; expertos que se leen del pack)",
  "cite.basalt.diskQwen4":
    "docs/models/qwen4-35b-a3b.md §Pack (la tabla n-gram es la mayor parte del archivo y se lee del SSD con ple-io direct)",
  "cite.basalt.diskHy4":
    "docs/models/hy4-flash.md §Memory (expertos que se leen del SSD cuando la RAM no los toma todos; tabla Engram con ple-io direct)",

  // ── engines/model_knowledge.rs ──
  "cite.basalt.at":
    (p: { ref: string }) =>
      `Basalt 0.7.2, documentación empaquetada (solo lectura) ${p.ref}`,
  "cite.strata.at":
    (p: { ref: string }) =>
      `Strata docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, leída el 2026-12-13) ${p.ref}`,
  "cite.setup.at":
    (p: { ref: string }) =>
      `Strata 0.2.29 instalado, código de solo lectura ${p.ref}`,
  "cite.hf.api":
    (p: { repo: string }) =>
      `API pública de Hugging Face api/models/${p.repo} (leída el 2026-12-13, sin credenciales)`,
  "cite.hf.apiOn":
    (p: { repo: string; date: string }) =>
      `API pública de Hugging Face api/models/${p.repo} (leída el ${p.date}, sin credenciales)`,
  "cite.gguf.contextLength":
    (p: { file: string }) =>
      `La ficha no lo dice; es el «context_length» de la cabecera del archivo publicado ${p.file}`,
  "cite.card.line":
    (p: { repo: string; commit: string; line: string; quote: string }) =>
      `Ficha oficial huggingface.co/${p.repo} README.md @${p.commit} línea ${p.line}: «${p.quote}»`,
  "cite.card.onlyTestRows":
    (p: { repo: string; commit: string; rows: string; lines: string }) =>
      `Ficha oficial huggingface.co/${p.repo} README.md @${p.commit} solo publica filas de pruebas ${p.rows} (líneas ${p.lines}), sin afirmarlo en texto`,
  "cite.card.onlyTestRow":
    (p: { repo: string; commit: string; rows: string; lines: string }) =>
      `Ficha oficial huggingface.co/${p.repo} README.md @${p.commit} solo publica filas de pruebas ${p.rows} (línea ${p.lines}), sin afirmarlo en texto`,
  "cite.card.toolsOnlyInTests":
    (p: { repo: string; commit: string }) =>
      `Ficha oficial huggingface.co/${p.repo} README.md @${p.commit} solo menciona herramientas en filas y notas de pruebas, sin afirmarlo en texto`,
  "cite.card.thinkingMode":
    (p: { repo: string; commit: string }) =>
      `Ficha oficial huggingface.co/${p.repo} README.md @${p.commit} línea 210: modelos «evaluated in thinking mode» (el modelo tiene modo de pensar)`,
  "cite.size.officialName":
    (p: { model: string; size: string }) =>
      `nombre oficial del modelo (${p.model}: «${p.size}»)`,
  "cite.basalt.toolsRow":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/index.md, fila «Chat, tools, thinking»: «yes» con la sintaxis de herramientas del modelo",
  "cite.basalt.reasoningRow":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/index.md, fila «Reasoning effort»: niveles de razonamiento documentados",
  "cite.noData.noSpecialist": "Ninguna fuente lo presenta como versión especializada en código",
  "cite.app.noImagesBasalt":
    "La app no lo permite hoy: los perfiles de Basalt no pasan `--vision` (por defecto `off`: docs/configuration/index.md fila «vision»; las imágenes necesitan `--vision dynamic`, docs/running.md §Vision). El chat solo manda imágenes a llama.cpp",
  "cite.app.noImagesStrata":
    "La app no lo permite hoy: descarga los modelos de Strata con `--vision no` (decisión 73 de docs/ARCHITECTURE.md, T1.7B). El chat solo manda imágenes a llama.cpp",
  "cite.app.noImagesLlama":
    "La app no lo ofrece con este modelo: no se ha publicado su archivo de visión («mmproj»), o no pasó la prueba con imágenes de respuesta conocida",
  "cite.app.imagesLlama":
    "Probado con esta app el 2026-12-27, con imágenes de respuesta conocida: llama.cpp b13368 con el archivo de visión que publica su autor («mmproj»). Se descarga aparte, la primera vez que se usa",
  "cite.noData.llamaImages":
    "Sin comprobar: con llama.cpp las imágenes necesitan otro archivo («mmproj»), y la app no lo ofrece para este modelo",
  "cite.noData.codingNotStated": "Sin dato: la ficha no afirma que sirva para programar",
  "cite.strata.images":
    "Strata: cada familia del catálogo trae lector de imágenes documentado — docs/MODELS.md v0.2.29 §Pictures (Qwen3.8-Flash-Next y sus versiones), §NVFP4 («read pictures»), §Qwen3.6-35B-A3B y §Tencent Hy4-Flash («reads pictures»), §Ornith («the same flags, pictures»), §Inkling-2-Mini («Pictures follow the same rule»); setup.py 0.2.29 FAMILIES[…][\"mmproj\"] / hy4_family.VISION_FILE",
  "cite.noData.contextOnlyInTests": "Sin dato: la ficha solo cita la ventana usada en sus pruebas",
  "cite.setup.licenceOrnith":
    "Strata 0.2.29 instalado, código de solo lectura setup.py FAMILIES[\"ornith\"].license («MIT») + API pública de HF (mit)",
  "cite.noData.coder": "Sin dato en MODELS.md ni en la ficha del Coder",
  "cite.noData.coderOwn": "Sin dato propio del Coder",
  "cite.noData.swiftTools":
    "Sin dato: la ficha habla de tareas «agentic» sin afirmar llamadas a herramientas",
  "cite.noData.swiftOwn": "Sin dato propio de Swift",
  "cite.setup.licenceSwift":
    "Strata 0.2.29 instalado, código de solo lectura setup.py FAMILIES[\"swift\"].license + API pública de HF (swift-open-license-1.0)",
  "cite.basalt.images":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/models.json (input incluye «image») + docs/models/index.md fila «Images» (`--vision dynamic`)",
  "cite.hf.earlierPacks":
    "API pública de Hugging Face: commits de jesdga/Qwen4-35B-A3B-Basalt y paths-info del archivo en ese commit (leídos el 2026-12-13)",
  "cite.hf.packLicence":
    "API pública de Hugging Face del repositorio del paquete (cardData.license «apache-2.0», leída el 2026-12-13)",
  "cite.basalt.defaultPack":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/index.md §Packs (paquete por defecto) + docs/models/models.json (pack)",
  "cite.basalt.defaultPackDeepseek":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/index.md §Packs (paquete por defecto) + docs/models/deepseek41.md §Pack («about 260 GB»)",
  "cite.basalt.packInkling":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/inkling2.md §Pack («Inkling-2-Mini-NVFP4-MX8.basalt (19.6 GB, SHA-256 28ec7072…)»: el SHA-256 documentado coincide con el publicado)",
  "cite.basalt.imagesErnie":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/index.md fila «Images»: «no (text-only preview)»; models.json input «text»",
  "cite.basalt.packErnie":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/ernie55.md §Pack («166.72 GB with DSpark attached, SHA-256 7af8cd7a…»: el SHA-256 documentado coincide con el publicado)",
  "cite.basalt.imagesGemma12":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/index.md fila «Images»: «the 12B pack reads text only»; models.json input «text»",
  "cite.setup.licenceHy4":
    "Strata 0.2.29 instalado, código de solo lectura setup.py FAMILIES[\"hy4-flash\"].license («Tencent's base model license») + API pública de HF (tencent-hy-license)",
  "cite.setup.licenceInkling":
    "Strata 0.2.29 instalado, código de solo lectura setup.py FAMILIES[\"inkling-2-mini\"].license (licencia de Thinking Machines Inkling-2-Mini) + API pública de HF de strata-engine/Inkling-2-Mini-Strata (apache-2.0)",
  "cite.basalt.speedQwen4":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/qwen4-35b-a3b.md §Speed (tabla Decode: «Conversation | 313 | 392 | 445», columna «DFlash 2 (the default on one card)»; RTX 5090 at 400 W, --kv int8, --ple-io ram; paquete de §Pack: NVFP4)",
  "cite.basalt.speedGemma26":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/gemma4.md §Speed («26B A4B | 262,144 | 438 tok/s», columna Explanation; RTX 5090 at 400 W, --kv fp8, drafting on)",
  "cite.basalt.speedGemma12":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/gemma4.md §Speed («12B | 262,144 | 259 tok/s», columna Explanation; RTX 5090 at 400 W, --kv fp8, drafting on)",
  "cite.basalt.speedGemma31":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/gemma4.md §Speed («31B | 229,376 | 165 tok/s», columna Explanation; RTX 5090 at 400 W, --kv fp8, drafting on)",
  "cite.size.qwen36":
    "nombre oficial (Qwen/Qwen3.6-35B-A3B) y Strata docs/MODELS.md v0.2.29 §Qwen3.6-35B-A3B («35 billion»)",
  "cite.size.ornith":
    "nombre oficial (ornith-ai/Ornith-1.5-35B-A3B) y Strata docs/MODELS.md v0.2.29 §Ornith-1.5-35B-A3B («35 billion parameters»)",
  "cite.basalt.packsQwen38":
    "Basalt 0.7.2, documentación empaquetada (solo lectura) docs/models/qwen38-flash-next.md §Pack + API pública de HF de jesdga/Qwen3.8-Flash-Next-Basalt",
  "cite.strata.orcaRouter":
    "Strata docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, leída el 2026-12-13) §OrcaRouter Uncensored IQ3_XXS + cabecera de strata_models.rs",

  // ── engines/operation.rs ──
  "operation.label.install": "una instalación de motor",
  "operation.label.prepare": "una preparación de motor",
  "operation.label.strataModel": "la descarga de un modelo de Strata",
  "operation.label.basaltModel": "la descarga de un modelo",
  "operation.label.appUpdate": "la descarga de la versión nueva de ForJalAI",

  // ── engines/paths.rs ──
  "profile.path.missing":
    (p: { path: string }) =>
      `La ruta «${p.path}» no existe en este equipo.`,
  "profile.path.notFile":
    (p: { path: string }) =>
      `La ruta «${p.path}» no es un archivo.`,
  "profile.path.modelExtension":
    (p: { path: string; extension: string }) =>
      `El archivo «${p.path}» no termina en .${p.extension}; comprueba que es un modelo Basalt.`,
  "profile.path.pythonExtension":
    (p: { extension: string; path: string }) =>
      `Se esperaba un ejecutable .${p.extension}; «${p.path}» puede no ser un intérprete Python.`,
  "profile.path.engineExtension":
    (p: { extension: string; path: string }) =>
      `Se esperaba un ejecutable .${p.extension}; «${p.path}» puede no ser el binario del motor.`,

  // ── engines/prepare.rs ──
  "operation.label.otherPrepare": "otra preparación de motor",
  "prepare.venv.incomplete": "incompleta (sin el marcador de la app)",
  "prepare.venv.invalid": "no válida",
  "prepare.error.notAppManaged":
    (p: { id: string }) =>
      `«${p.id}» no es una instalación hecha por la app (no tiene recibo de la app): la preparación solo alcanza instalaciones de la app. Las instalaciones del usuario no se tocan.`,
  "prepare.error.inUse":
    (p: { detail: string }) =>
      `No se puede preparar: la instalación está en uso. ${p.detail}`,
  "prepare.error.outsideScope":
    (p: { reason: string }) =>
      `La carpeta de instalación queda fuera del ámbito autorizado: ${p.reason}`,
  "prepare.error.cancelled":
    "La preparación ha sido cancelada. La instalación sigue existiendo; pulsa «Preparar» para reintentarla cuando quieras.",
  "prepare.error.inProgress":
    (p: { occupant: string }) =>
      `Ya hay otra operación de motor en curso (${p.occupant}): esta app instala o prepara un motor a la vez. Espera a que termine (o cancélala donde se lanzó) e inténtalo de nuevo.`,
  "prepare.error.venvCreation":
    (p: { detail: string }) =>
      `No se pudo crear el entorno Python de la instalación: ${p.detail}`,
  "prepare.error.packageInstall":
    (p: { detail: string }) =>
      `No se pudieron instalar las dependencias Python de la instalación: ${p.detail}`,
  "prepare.error.noBinaryWheel":
    (p: { detail: string }) =>
      `No hay wheels precompiladas publicadas para las dependencias fijadas de este motor en el índice oficial de paquetes: ${p.detail}. La app no compila paquetes desde código fuente.`,
  "prepare.error.network":
    (p: { detail: string }) =>
      `No hay conexión disponible para descargar las dependencias del motor desde el índice oficial: ${p.detail}. Comprueba tu conexión a Internet e inténtalo de nuevo.`,
  "prepare.error.inactivity":
    (p: { phase: string }) =>
      `La fase «${p.phase}» de la preparación se quedó sin salida durante su plazo de inactividad y se detuvo: la instalación sigue existiendo.`,
  "prepare.error.timeout":
    (p: { phase: string }) =>
      `La fase «${p.phase}» de la preparación agotó su plazo y se detuvo: la instalación sigue existiendo.`,
  "prepare.error.insufficientSpace":
    (p: { detail: string }) =>
      `No hay espacio suficiente para preparar el entorno Python: ${p.detail}`,
  "prepare.error.unsupportedPlatform":
    (p: { reason: string }) =>
      `La preparación del entorno Python no está disponible en esta plataforma: ${p.reason}`,
  "prepare.error.pipCheck":
    (p: { detail: string }) =>
      `La verificación del entorno Python falló: ${p.detail}`,
  "prepare.error.spawn":
    (p: { reason: string }) =>
      `No se pudo lanzar el proceso de la preparación: ${p.reason}`,
  "prepare.error.storage":
    (p: { reason: string }) =>
      `No se pudo completar la preparación por un fallo de almacenamiento: ${p.reason}`,
  "prepare.error.manifestIncomplete":
    (p: { reason: string }) =>
      `El manifiesto del motor no declara la preparación del entorno Python: ${p.reason}`,
  "prepare.error.strataUpdate":
    (p: { phrase: string; detail: string }) =>
      `${p.phrase} ${p.detail}`,
  "prepare.error.internal":
    (p: { reason: string }) =>
      `La preparación no pudo completarse por un fallo interno: ${p.reason}`,
  "prepare.phase.creatingEnvironment": "creación del entorno Python",
  "prepare.phase.installingPackages": "instalación de los paquetes",
  "prepare.phase.verifyingEnvironment": "verificación",
  "prepare.phase.updatingEngine": "actualización del motor",
  "prepare.reason.checkMissing":
    "falta la comprobación pythonBase (versión mínima), pythonVenv (directorio) o pythonRequirements (archivo) que la preparación necesita.",
  "prepare.reason.markerNotSerialized":
    (p: { error: string }) =>
      `el marcador no se pudo serializar: ${p.error}`,
  "prepare.reason.markerNotWritten":
    (p: { error: string }) =>
      `no se pudo escribir el marcador de la preparación: ${p.error}`,
  "prepare.reason.hashNotRead":
    (p: { path: string; error: string }) =>
      `no se pudo leer «${p.path}» para su hash: ${p.error}`,
  "prepare.reason.windowsOnly": "la capa de procesos de la app solo tiene implementación en Windows",
  "prepare.reason.cleanupFailed":
    (p: { error: string; cleanup: string }) =>
      `${p.error} · además no se pudo retirar la .venv incompleta: ${p.cleanup}`,
  "prepare.error.noBundledRuntime":
    "No se puede preparar: la instalación no trae el runtime incluido de Strata (falta python\\python.exe o strata.py). Vuelve a instalar el paquete desde el catálogo: la app no lo descarga.",
  "prepare.reason.updateNoExitCode":
    (p: { detail: string }) =>
      `la actualización del motor terminó sin código de salida reconocible: ${p.detail}`,
  "prepare.reason.noDependencyReport": "la repetición de la comprobación de dependencias no devolvió informe",
  "prepare.reason.incompleteVenvNotRemoved":
    (p: { path: string; error: string }) =>
      `no se pudo retirar la .venv incompleta («${p.path}»): ${p.error}`,
  "prepare.reason.spaceEstimate":
    (p: { needed: string; free: string }) =>
      `se estima ${p.needed} libres necesarios para la preparación (estimación declarada provisional para la .venv y sus paquetes) y solo hay ${p.free} en el volumen de destino`,
  "prepare.space.checked":
    (p: { needed: string; free: string }) =>
      `comprobado antes de ejecutar: la estimación declarada provisional es ${p.needed} y el volumen de destino declara ${p.free} libres`,
  "prepare.reason.venvNotChecked":
    (p: { path: string; error: string }) =>
      `no se pudo comprobar el estado de la .venv («${p.path}»): ${p.error}`,
  "prepare.reason.venvNotDirectory":
    (p: { path: string }) =>
      `la ruta de la .venv («${p.path}») existe pero no es un directorio: estado anómalo, no se toca nada`,
  "prepare.reason.pythonNotFile":
    (p: { path: string }) =>
      `la creación terminó pero «${p.path}» no es un archivo: la venv no tiene la forma esperada`,
  "prepare.reason.pythonNotFound":
    (p: { path: string }) =>
      `la creación terminó pero no se encontró el intérprete («${p.path}»)`,
  "prepare.reason.pythonNotChecked":
    (p: { path: string; error: string }) =>
      `no se pudo comprobar el intérprete de la venv («${p.path}»): ${p.error}`,
  "prepare.reason.previousVenvNotRemoved":
    (p: { reason: string; path: string; error: string }) =>
      `no se pudo retirar la .venv anterior ${p.reason} («${p.path}»): ${p.error}`,
  "prepare.reason.requirementsNotRead":
    (p: { path: string }) =>
      `«${p.path}» existe pero no se pudo leer: la instalación no tiene la forma esperada`,
  "prepare.reason.requirementsNotFile":
    (p: { path: string }) =>
      `«${p.path}» existe pero no es un archivo: la instalación no tiene la forma esperada`,
  "prepare.reason.requirementsNotFound":
    (p: { path: string }) =>
      `no se encontró «${p.path}»: el paquete oficial de este motor debería contenerlo`,
  "prepare.reason.requirementsNotChecked":
    (p: { path: string; error: string }) =>
      `no se pudo comprobar «${p.path}»: ${p.error}`,
  "prepare.reason.pipTooOld":
    (p: { detail: string }) =>
      `${p.detail} · El pip de la instalación parece demasiado antiguo para esta operación: la app NO actualiza pip (reproducibilidad). Actualiza el Python base de este equipo e inténtalo de nuevo.`,
  "prepare.reason.phaseEnded":
    (p: { phase: string; detail: string }) =>
      `la fase «${p.phase}» terminó de forma inesperada: ${p.detail}`,
  "prepare.reason.engineNoManifest":
    (p: { engine: string }) =>
      `el motor «${p.engine}» no tiene manifiesto: no se puede preparar su entorno Python`,
  "prepare.reason.receiptEntrypoint":
    "el recibo no declara un entrypoint de ruta relativa segura: no se puede verificar la instalación",
  "prepare.reason.nothingToPrepare":
    "el motor no declara dependencias appManaged de Python: no hay nada que preparar",
  "strata.update.unexpected": "La actualización del motor terminó de forma inesperada.",
  "task.output.detail":
    (p: { parts: readonly string[] }) =>
      `${p.parts.join(" · ")}`,
  "task.output.exitCode":
    (p: { code: number }, f: BackendFormat) =>
      `código de salida ${f.raw(p.code)}`,
  "task.output.noExitCode": "sin código de salida",
  "task.output.stream":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text}`,
  "task.output.streamTruncated":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text} (truncada: superó el tope conservado)`,
  "task.output.streamCut":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text} (se muestran solo las últimas líneas)`,
  "task.output.streamCutTruncated":
    (p: { label: string; text: string }) =>
      `${p.label}: ${p.text} (se muestran solo las últimas líneas) (truncada: superó el tope conservado)`,

  // ── engines/recommender.rs ──
  "recommender.source.requirement":
    (p: { id: string; detail: string }) =>
      `${p.id}: ${p.detail}`,
  "recommender.source.requirements":
    (p: { items: readonly string[] }) =>
      `${p.items.join(" · ")}`,
  "recommender.source.engineForCard":
    (p: { capability: string; source: string }) =>
      `el paquete de esta plataforma solo declara la capacidad de cómputo ${p.capability}, la de tu tarjeta (fuente: ${p.source})`,
  "recommender.source.manifest": "manifiesto del motor",
  "recommender.source.noManifest": "manifiesto no disponible",
  "recommender.source.card":
    (p: { detail: string }) =>
      `tarjeta gráfica: ${p.detail}`,
  "recommender.source.requirementsMet": "requisitos del equipo cumplidos (SO, CPU, disco mínimo y tarjeta gráfica)",
  "recommender.source.basaltFit":
    "evaluador de memoria de Basalt (T1.6B) con el tamaño y las secciones publicados en la tabla A (o, si ya está descargado, los de su archivo)",
  "recommender.source.strataFit": "evaluador de encaje de Strata (T1.7B) con la fila documentada del catálogo",
  "recommender.source.llamaFit":
    "Tamaño exacto del archivo; tope de la conversación calculado con la cabecera del archivo publicado (como si todas las capas la guardaran entera, en 16 bits); y el margen de 1 GiB por tarjeta que deja llama.cpp («--fit-target»). No cuenta la memoria de trabajo del motor, que llama.cpp no documenta",
  "recommender.source.measuredSpeed":
    "AI Workspace: velocidad de escritura que devolvió el motor en cada respuesta guardada (mensajes completos de al menos 16 tokens; perfil → variante, o el nombre del modelo si el perfil ya no existe)",
  "recommender.source.usage": "AI Workspace (base de conversaciones de la app)",

  // ── engines/registry.rs ──
  "registry.error.invalidId":
    (p: { id: string }) =>
      `El identificador «${p.id}» no es válido: usa letras, números, «-» o «_», empieza y termina por letra o número, y no pases de 64 caracteres.`,
  "registry.error.duplicateId":
    (p: { id: string }) =>
      `El registro ya contiene un motor con el identificador «${p.id}".`,
  "registry.error.unknownEngine":
    (p: { id: string }) =>
      `El registro de motores no conoce ningún motor con el identificador «${p.id}".`,
  "registry.error.notImplemented":
    (p: { id: string }) =>
      `El motor «${p.id}" está registrado como integración futura, pero no tiene implementación disponible en esta versión de la aplicación: no puede ejecutarse ni instalarse desde aquí.`,
  "registry.error.missingAdapter":
    (p: { id: string }) =>
      `Un motor funcional debe registrarse con su adaptador: la definición «${p.id}" declara comportamiento real verificado, pero no hay ninguna implementación que la respalde.`,
  "registry.error.unexpectedAdapter":
    (p: { id: string }) =>
      `Una integración planificada no admite adaptador: el motor «${p.id}" no tiene implementación disponible y no puede ejecutarse ni instalarse.`,
  "registry.error.adapterMismatch":
    (p: { engine: string; adapter: string }) =>
      `El adaptador del motor «${p.engine}» se identifica como «${p.adapter}": no coincide con la definición registrada, así que no puede adjuntarse a ella.`,
  "registry.verified.startupFlags": "Flags de arranque y límites verificados (docs/BASALT_CAPABILITIES.md)",
  "registry.verified.realInference": "Inferencia real verificada (T0: AI Workspace, streaming, persistencia)",
  "registry.verified.strataRelease":
    "Estructura de la release verificada de solo lectura (assets de la GitHub API, install-manifest.txt, feed firmado strata-feed.json e install.ps1, el 2026-12-12); la app NO ejecuta Strata (T1.7A instala y prepara; lanzar llega en T1.7B)",

  // ── engines/requirements.rs ──
  "compat.scope.all": "todos los paquetes",
  "compat.scope.platform":
    (p: { platform: string }) =>
      `${p.platform}`,
  "compat.resource.totalRam": "RAM total",
  "compat.resource.freeDisk": "espacio libre de disco",
  "compat.machine.known":
    (p: { os: string; arch: string }) =>
      `${p.os} ${p.arch}`,
  "compat.machine.unknownArch":
    (p: { os: string }) =>
      `${p.os} arquitectura desconocida`,
  "compat.machine.unknownOs":
    (p: { arch: string }) =>
      `SO desconocido ${p.arch}`,
  "compat.machine.unknown": "SO desconocido arquitectura desconocida",
  "compat.gpu.named":
    (p: { name: string; clauses: readonly string[] }) =>
      `${p.name}: ${p.clauses.join("; ")}`,
  "compat.gpu.unnamed":
    (p: { clauses: readonly string[] }) =>
      `${p.clauses.join("; ")}`,
  "compat.axis.requirement":
    (p: { id: string }) =>
      `${p.id}`,
  "compat.axis.accelerator":
    (p: { detail: string }) =>
      `acelerador: ${p.detail}`,
  "compat.requirement.notApplicable":
    (p: { scope: string; machine: string }) =>
      `El requisito apunta a ${p.scope} y este equipo es ${p.machine}.`,
  "compat.requirement.scopeUnknown":
    (p: { scope: string }) =>
      `El alcance del requisito (${p.scope}) depende de un hecho de este equipo que se desconoce: no puede evaluarse.`,
  "compat.requirement.osMet":
    (p: { version: string; minimum: string }) =>
      `La versión del SO de este equipo (${p.version}) cumple el mínimo «${p.minimum}».`,
  "compat.requirement.osNotMet":
    (p: { version: string; minimum: string }) =>
      `La versión del SO de este equipo (${p.version}) no cumple el mínimo «${p.minimum}».`,
  "compat.requirement.osNotComparable":
    (p: { version: string; minimum: string }) =>
      `La versión del SO de este equipo (${p.version}) o el mínimo «${p.minimum}» no son analizables: no se puede comparar.`,
  "compat.requirement.osUnknown":
    "La versión de SO de este equipo no se pudo determinar: el mínimo no puede comprobarse (desconocido, no rechazado).",
  "compat.requirement.cpuMet":
    (p: { extension: string }) =>
      `La extensión ${p.extension} está detectada en la CPU de este equipo.`,
  "compat.requirement.cpuNotMet":
    (p: { extension: string }) =>
      `La extensión ${p.extension} no está detectada en la CPU de este equipo.`,
  "compat.requirement.cpuUndeclared": "El requisito no declara la extensión exigida: no se puede evaluar.",
  "compat.requirement.resourceMet":
    (p: { resource: string; actual: number; required: number }, f: BackendFormat) =>
      `La ${p.resource} de este equipo (${f.raw(p.actual)} bytes) cumple el mínimo exigido (${f.raw(p.required)} bytes).`,
  "compat.requirement.resourceNotMet":
    (p: { resource: string; actual: number; required: number }, f: BackendFormat) =>
      `La ${p.resource} de este equipo (${f.raw(p.actual)} bytes) no cumple el mínimo exigido (${f.raw(p.required)} bytes).`,
  "compat.requirement.resourceUnknown":
    (p: { required: number; resource: string }, f: BackendFormat) =>
      `No hay hecho de sistema sondeado que permita comprobar el mínimo de ${f.raw(p.required)} bytes de ${p.resource} (desconocido, no rechazado).`,
  "compat.requirement.resourceUndeclared":
    (p: { resource: string }) =>
      `El requisito de ${p.resource} no declara la cifra exigida: no se puede evaluar.`,
  "compat.requirement.dependencyUnchecked":
    "La dependencia no tiene resultado de comprobación para este equipo: no puede verificarse (desconocido, no rechazado).",
  "compat.accelerator.notNvidia":
    "el acelerador del paquete no es NVIDIA y sus requisitos numéricos no se evalúan en esta fase",
  "compat.accelerator.noNvidiaGpu": "este equipo no tiene GPUs NVIDIA",
  "compat.accelerator.noRadeon": "este equipo no tiene una tarjeta AMD con memoria propia",
  "compat.gpu.architectureNotCovered": (p: { architecture: string }) =>
    `su arquitectura (${p.architecture}) no está entre las que lleva el paquete`,
  "compat.gpu.architectureUnknown": "no se sabe qué arquitectura tiene",
  "compat.accelerator.gpusNotProbed":
    "las tarjetas gráficas de este equipo no se pudieron sondear (detección no concluyente); el requisito del acelerador queda sin verificar, no rechazado",
  "compat.accelerator.someMeet":
    (p: { clauses: readonly string[] }) =>
      `al menos una GPU de este equipo cumple los requisitos del acelerador (${p.clauses.join("; ")})`,
  "compat.accelerator.noneConfirmed":
    (p: { clauses: readonly string[] }) =>
      `ninguna GPU de este equipo puede confirmarse como cumpleadora de los requisitos del acelerador (${p.clauses.join("; ")}); queda sin verificar, no rechazado`,
  "compat.accelerator.noneMeet":
    (p: { clauses: readonly string[] }) =>
      `ninguna GPU de este equipo cumple los requisitos del acelerador (${p.clauses.join("; ")})`,
  "compat.gpu.capabilityBelow":
    (p: { capability: string; minimum: string }) =>
      `su compute capability (${p.capability}) queda por debajo del mínimo documentado (${p.minimum})`,
  "compat.gpu.capabilityNewer":
    (p: { capability: string; maximum: string }) =>
      `su compute capability (${p.capability}) es más nueva que la máxima documentada para el paquete (${p.maximum}): arquitectura más nueva que la documentada, sin verificar`,
  "compat.gpu.capabilityNotComparable":
    (p: { capability: string; minimum: string }) =>
      `su compute capability (${p.capability}) no es comparable con el mínimo documentado (${p.minimum})`,
  "compat.gpu.capabilityUnreported": "no reporta su compute capability",
  "compat.gpu.driverBelow":
    (p: { api: number; minimum: number }, f: BackendFormat) =>
      `el driver que la sirve soporta la API CUDA ${f.raw(p.api)}, por debajo de la ${f.raw(p.minimum)} que exige el paquete: actualice el driver de NVIDIA a una versión que sirva CUDA ${f.raw(p.minimum)}`,
  "compat.gpu.driverUnreported": "no reporta la API CUDA de su driver",
  "compat.gpu.meets": "cumple los requisitos del acelerador",
  "compat.asset.outOfRange":
    "La versión de la release no está en el rango de versiones del manifiesto (o no es analizable): el manifiesto no respalda ningún paquete de esta release.",
  "compat.asset.noPackage": "Ningún paquete declarado por el manifiesto casa con este nombre de asset.",
  "compat.asset.companion": (p: { name: string }) =>
    `Va junto con «${p.name}»: ForJalAI descarga los dos.`,
  "compat.asset.companionMissing": (p: { pattern: string }) =>
    `A esta versión le falta el otro paquete que necesita (${p.pattern}).`,
  "compat.asset.machineUnknown":
    (p: { os: string; arch: string }) =>
      `El paquete es para ${p.os} ${p.arch}; el SO o la arquitectura de este equipo se desconocen: no puede determinarse.`,
  "compat.asset.otherPlatform":
    (p: { os: string; arch: string; machine: string }) =>
      `El paquete es para ${p.os} ${p.arch}; este equipo es ${p.machine}.`,
  "compat.asset.matches":
    (p: { os: string; arch: string; hardware: string; dependencies: string }) =>
      `Coincide con este equipo (${p.os} ${p.arch}). ${p.hardware} ${p.dependencies}`,
  "compat.hardware.incompatible":
    (p: { items: readonly string[] }) =>
      `Hardware: este equipo no cumple: ${p.items.join("; ")}.`,
  "compat.hardware.unverified":
    (p: { items: readonly string[] }) =>
      `Hardware: sin hecho verificable: ${p.items.join("; ")}.`,
  "compat.hardware.compatible":
    "Hardware: plataforma y requisitos de hardware de este equipo verificados y cumplidos.",
  "compat.dependencies.missing":
    (p: { items: readonly string[] }) =>
      `Dependencias: faltan componentes que requiere el paquete: ${p.items.join("; ")}.`,
  "compat.dependencies.unverified":
    (p: { items: readonly string[] }) =>
      `Dependencias: no se pudieron comprobar: ${p.items.join("; ")}.`,
  "compat.dependencies.compatible":
    "Dependencias: todos los componentes están satisfechos o la app los preparará al instalar.",
  "compat.error.invalidEngineId":
    (p: { engine: string }) =>
      `El identificador de motor «${p.engine}» no es válido.`,
  "compat.error.unknownEngine":
    (p: { engine: string }) =>
      `El registro de motores no conoce ningún motor con el identificador «${p.engine}».`,
  "compat.error.noManifest":
    (p: { engine: string }) =>
      `El motor «${p.engine}» no tiene manifiesto de paquetes y requisitos: no se puede evaluar la compatibilidad de sus paquetes.`,
  "compat.error.invalidManifest":
    (p: { engine: string; error: string }) =>
      `El manifiesto del motor «${p.engine}» es inválido: ${p.error}`,
  "compat.error.librarySearchFailed":
    (p: { error: string }) =>
      `La búsqueda de bibliotecas de dependencias no pudo completarse: ${p.error}`,

  // ── engines/store.rs ──
  "profile.error.invalid": "el perfil no es válido",
  "profile.error.invalidId":
    (p: { id: string; limit: number }, f: BackendFormat) =>
      `El identificador «${p.id}» no es válido: usa letras, números, «-» o «_», empieza por letra o número y no pase de ${f.raw(p.limit)} caracteres.`,
  "profile.error.notFound":
    (p: { id: string }) =>
      `No existe ningún perfil con el identificador «${p.id}».`,
  "profile.error.idExists":
    (p: { id: string }) =>
      `Ya existe un perfil con el identificador «${p.id}». Usa otro.`,
  "profile.error.cannotSave":
    (p: { first: string }) =>
      `El perfil no se puede guardar: ${p.first}`,
  "profile.error.corrupted":
    (p: { id: string }) =>
      `El archivo del perfil «${p.id}» está dañado y no se ha modificado. Bórralo desde la aplicación si quieres sustituirlo.`,
  "profile.error.schemaVersion":
    (p: { found: number }, f: BackendFormat) =>
      `El perfil está guardado con la versión de esquema ${f.raw(p.found)}, que esta versión de la aplicación no sabe leer. Actualiza la aplicación.`,
  "profile.error.tooLarge":
    "El archivo del perfil supera el tamaño máximo permitido, así que no se ha leído por seguridad. Bórralo desde la aplicación si quieres sustituirlo.",
  "profile.error.storageUnavailable":
    "El almacenamiento de perfiles no está disponible en este momento (archivo ocupado o disco no accesible). Vuelve a intentarlo; lo que hubiera guardado sigue intacto.",

  // ── engines/strata.rs ──
  "strata.update.rejected":
    "Strata rechazó la actualización: los archivos descargados no pasaron la verificación de firma o integridad, o el canal de actualizaciones no es de confianza. No se cambió nada.",
  "strata.update.failed":
    "La actualización del motor falló (conexión a Internet, disco o arranque de prueba). La versión anterior del motor sigue en uso.",
  "strata.update.modelRunning":
    "Hay un modelo de Strata en ejecución en este equipo: la actualización no procede mientras sirva. Detén el modelo y vuelve a intentarlo.",
  "strata.update.interrupted": "La actualización fue interrumpida.",
  "strata.feed.rejected":
    "la verificación de la release falló: el canal de actualizaciones no pasó la verificación de firma, o sus datos no son de confianza. No se instaló nada.",
  "strata.feed.unavailable":
    "no se pudo consultar el canal de actualizaciones de la release (conexión a Internet o lectura). No se instaló nada.",
  "strata.feed.modelRunning":
    "hay un modelo de Strata en ejecución en este equipo: la verificación no procede mientras sirva. No se instaló nada.",
  "strata.feed.interrupted": "la verificación fue interrumpida. No se instaló nada.",

  // ── engines/strata_download.rs ──
  "operation.label.otherStrataModel": "otra descarga de modelo de Strata",
  "strataDownload.setup.noSpace": "No hay espacio suficiente en el disco de Strata para la descarga.",
  "strataDownload.setup.noSpaceMessage":
    (p: { message: string }) =>
      `No hay espacio suficiente en el disco de Strata para la descarga. El instalador lo declara: ${p.message}.`,
  "strataDownload.setup.noSpaceFigures":
    (p: { free: number; needed: number; path: string }, f: BackendFormat) =>
      `No hay espacio suficiente en el disco de Strata para la descarga: hay ${f.fixed1(p.free)} GB libres y se necesitan ${f.fixed1(p.needed)} GB para «${p.path}».`,
  "strataDownload.setup.interrupted":
    "La descarga del modelo de Strata se interrumpió antes de terminar. Nada de lo ya descargado se borra: el instalador de Strata conserva lo completado y se puede reintentar.",
  "strataDownload.setup.failed":
    "La descarga del modelo de Strata falló: el instalador se detuvo. Lo ya descargado se conserva; se puede reintentar.",
  "strataDownload.setup.failedMessage":
    (p: { message: string }) =>
      `La descarga del modelo de Strata falló: el instalador se detuvo. Lo ya descargado se conserva. El instalador lo declara: ${p.message}.`,
  "strataDownload.setup.badArguments":
    "El instalador de Strata no reconoció los argumentos de la descarga. La app construye esos argumentos y no debería ocurrir: revisa la instalación de Strata.",
  "strataDownload.setup.refusedMessage":
    (p: { message: string }) =>
      `Strata rechazó la descarga: ${p.message}`,
  "strataDownload.setup.refused":
    "Strata rechazó la descarga: la carpeta de Strata no trae el instalador (setup.py) o la adquisición fue rechazada. La descarga no procede desde esta carpeta.",
  "strataDownload.error.inProgress":
    (p: { occupant: string }) =>
      `Hay otra operación de motor en curso (${p.occupant}): espera a que termine para descargar el modelo.`,
  "strataDownload.error.notAppManaged":
    (p: { reason: string }) =>
      `La instalación pedida no es una instalación de Strata hecha por la app: ${p.reason}`,
  "strataDownload.error.notStrata":
    (p: { reason: string }) =>
      `La instalación pedida no es la de Strata: ${p.reason}`,
  "strataDownload.error.spawn":
    (p: { reason: string }) =>
      `La descarga no pudo lanzarse: ${p.reason}`,
  "strataDownload.error.internal":
    (p: { reason: string }) =>
      `Error interno de la descarga: ${p.reason}`,
  "strataDownload.error.windowsOnly": "La capa de procesos de la app solo tiene implementación en Windows.",
  "strataDownload.error.noBundledRuntime":
    "No se puede descargar: la instalación de Strata no trae el runtime incluido (falta python\\python.exe o strata.py). Vuelve a instalar el motor desde el catálogo.",
  "strataDownload.reason.unexpectedTimeout":
    "la descarga agotó un plazo que no debería tener (incoherencia de la capa de tareas: declarado).",
  "strataDownload.error.inactivity":
    (p: { seconds: number }, f: BackendFormat) =>
      `La descarga del modelo de Strata no reportó actividad durante ${f.raw(p.seconds)} segundos y se detuvo. Nada de lo ya descargado se borra; se puede reintentar.`,
  "strataDownload.error.cancelled":
    "La descarga del modelo de Strata se canceló. Nada de lo ya descargado se borra; se puede reintentar.",
  "strataDownload.reason.noExitCode":
    (p: { detail: string }) =>
      `la descarga terminó sin código de salida reconocible: ${p.detail}`,
  "strataDownload.reason.doneMismatch":
    (p: { declared: number; exitCode: number }, f: BackendFormat) =>
      `el evento done del instalador declara el código ${f.raw(p.declared)} pero el proceso terminó con ${f.raw(p.exitCode)}: declarado.`,
  "strataDownload.setup.unknownExitCode":
    (p: { code: number }, f: BackendFormat) =>
      `La descarga del modelo de Strata terminó con el código de salida ${f.raw(p.code)}: el instalador no documenta una frase específica para ese código.`,
  "strataDownload.error.cancelledBeforeLaunch": "La descarga del modelo de Strata se canceló antes de lanzarse.",
  "strataDownload.error.unconfirmed":
    "La descarga requiere una confirmación explícita: confirma en la interfaz qué modelo descargar y cuánto ocupa antes de lanzarla.",
  "strataDownload.error.unknownModel":
    (p: { family: string; model: string }) =>
      `El modelo «${p.family}/${p.model}» no está en el catálogo documentado de Strata: solo se descargan los modelos documentados (consulta el catálogo).`,
  "strataDownload.error.invalidContext":
    (p: { tokens: number; minimum: number; maximum: number }, f: BackendFormat) =>
      `El contexto pedido (${f.raw(p.tokens)} tokens) queda fuera del rango documentado del instalador de Strata (${f.raw(p.minimum)}–${f.raw(p.maximum)} tokens).`,
  "strataDownload.error.insufficientSpace":
    (p: { needed: number; free: number }, f: BackendFormat) =>
      `La descarga documentada necesita ~${f.fixed1(p.needed)} GB y el destino tiene solo ~${f.fixed1(p.free)} GB libres: no se lanzó nada. Libera espacio en el disco de Strata o elige un modelo más pequeño.`,
  "strataDownload.error.invalidGpu":
    (p: { index: number }, f: BackendFormat) =>
      `No hay ninguna tarjeta NVIDIA con el número ${f.raw(p.index)} en este equipo: elige una tarjeta detectada (o deja que Strata elija las tarjetas).`,
  "strataDownload.reason.taskFailed":
    (p: { error: string }) =>
      `la descarga no pudo completarse: ${p.error}`,
  "strataDownload.reason.otherEngine":
    (p: { installation: string; engine: string }) =>
      `la instalación «${p.installation}» es de «${p.engine}» y no de Strata`,
  "strataDownload.reason.rewriteFailed":
    (p: { error: string }) =>
      `la reescritura no pudo completarse: ${p.error}`,
  "strataDownload.error.modelNotPresent":
    (p: { family: string; model: string }) =>
      `El modelo «${p.family}/${p.model}» no está en tu equipo (no se encontró su run config): descárgalo primero. Este paso solo reescribe la configuración de tarjetas de un modelo ya descargado.`,
  "strataDownload.error.rewriteInactivity":
    (p: { seconds: number }, f: BackendFormat) =>
      `La reescritura de las tarjetas del modelo no reportó actividad durante ${f.raw(p.seconds)} segundos y se detuvo. Nada de lo ya descargado se borra; se puede reintentar (el modelo ya está: no se volverá a descargar).`,
  "task.output.jsonlTruncated": "el flujo jsonl terminó con una línea parcial (truncada: declarado)",
  "task.output.humanLines":
    (p: { lines: number }, f: BackendFormat) =>
      `${f.raw(p.lines)} línea(s) de texto humano del instalador (no jsonl)`,

  // ── engines/strata_models.rs ──
  "cite.strataModel.qwenQ2":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 37,6; expertos del shard 1: 34; descarga 66–76 GB los tres menores; regla «RAM ≥ expertos + ~10 GB») + setup.py de la instalación 0.2.29 (MODELS download_gb 66,4; capa MTP «~5 GB»/«the layer is optional»; discovery.py MTP_FETCH_GB 5,2; MODELS.md «about 6 GB» el primer arranque)",
  "cite.strataModel.qwenIq2":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 39,2; expertos 35,5) + setup.py de la instalación 0.2.29 (MODELS download_gb 68,0; capa MTP ~5 GB)",
  "cite.strataModel.qwenIq3Xxs":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 47,0; expertos 43) + setup.py de la instalación 0.2.29 (MODELS download_gb 75,8; capa MTP ~5 GB)",
  "cite.strataModel.qwenIq3S":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Qwen3.8-Flash-Next (RAM+VRAM 54,8; expertos 50; «With 64 GB of RAM every size fits (IQ3_S with little else open)») + setup.py de la instalación 0.2.29 (MODELS download_gb 83,6; about «needs a 64 GB PC with little else running»; capa MTP ~5 GB)",
  "cite.strataModel.coder":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Coder (IQ1_M; «runs around 32 GB of RAM with a suitable GPU»; shard 1: 29,6 GB; expertos del shard 1: 23 en la tabla de encaje) + §Big graphics card, little RAM («a 32 GB PC with a 12 to 16 GB GPU runs the Coder») + setup.py de la instalación 0.2.29 (MODELS download_gb 58,4; ram_gb 32)",
  "cite.strataModel.swift":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Swift 1.5 («Speed per token and RAM match the same size of the original»; ejemplo documentado --family swift --model IQ2_XS; la sección no fija descarga propia) + setup.py de la instalación 0.2.29 (MODELS IQ2_XS download_gb 68,0: clave compartida con qwen)",
  "cite.strataModel.unslothIq4":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Unsloth's files (tabla: descarga 94 GB; «RAM for all experts» ~72 GB) + setup.py de la instalación 0.2.29 (MODELS download_gb 93,7: la fuente documenta 94)",
  "cite.strataModel.unslothQ4":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Unsloth's files (tabla: 111 GB; ~88 GB) + setup.py de la instalación 0.2.29 (MODELS download_gb 111,3)",
  "cite.strataModel.unslothQ5":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Unsloth's files (tabla: 158 GB; ~108 GB) + setup.py de la instalación 0.2.29 (MODELS download_gb 158,3)",
  "cite.strataModel.unslothQ6":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Unsloth's files (tabla: 169 GB; ~118 GB) + setup.py de la instalación 0.2.29 (MODELS download_gb 169,2)",
  "cite.strataModel.unslothQ8":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Unsloth's files (tabla: 188 GB; ~136 GB; «the reference») + setup.py de la instalación 0.2.29 (MODELS download_gb 188,2; about «for a 192 GB PC»)",
  "cite.strataModel.gyroS":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Gyro-S and Gyro-M (descarga 58,5 GB; memoria VRAM+RAM 27,6 GB; «The download includes the 28 GB n-gram table»; el encaje compara los archivos del modelo SIN la tabla n-gram) + setup.py de la instalación 0.2.29 (MODELS Gyro-S download_gb 58,5; mem_total; GYRO_FILES 58487015808 B)",
  "cite.strataModel.gyroM":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Gyro-S and Gyro-M (descarga 92,0 GB; memoria VRAM+RAM 35 GB) + setup.py de la instalación 0.2.29 (MODELS Gyro-M; GYRO_FILES 91965774272 B)",
  "cite.strataModel.nvfp4":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §NVFP4 (descarga 128 GB; «about 80 GB of RAM to keep every expert in RAM»; «run on NVIDIA cards only») + setup.py de la instalación 0.2.29 (MODELS NVFP4 download_gb 128,0; nvidia_only)",
  "cite.strataModel.nvfp4Nvidia":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §NVFP4 (tabla: 128 GB; «Same size and speed as the first») + setup.py de la instalación 0.2.29 (MODELS NVFP4-NVIDIA download_gb 128,0; nvidia_only)",
  "cite.strataModel.nvfp4Qad":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §NVFP4 (tabla: 102 GB + 110 GB de disco de preparación; «about 110 GB more disk while it runs; the 102 GB can be deleted afterwards») + setup.py de la instalación 0.2.29 (MODELS NVFP4-QAD; nvidia_only)",
  "cite.strataModel.qwen36Q4":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Qwen3.6-35B-A3B (tabla: archivo 22,9 GB; «RAM setup plans for» 32 GB; lector de imágenes +0,9 GB; nota de honestidad de las cifras planificadas) + setup.py de la instalación 0.2.29 (QWEN36_FILES 22853663008 B; models UD-Q4_K_XL ram_gb 32)",
  "cite.strataModel.qwen36Q6":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Qwen3.6-35B-A3B (tabla: 32,6 GB; RAM planificada 44 GB; lector +0,9 GB) + setup.py de la instalación 0.2.29 (QWEN36_FILES 32611711264 B; ram_gb 44)",
  "cite.strataModel.qwen36Q8":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Qwen3.6-35B-A3B (tabla: 37,8 GB; RAM planificada 52 GB; lector +0,9 GB) + setup.py de la instalación 0.2.29 (QWEN36_FILES 37801097504 B; ram_gb 52)",
  "cite.strataModel.ornithQ4":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Ornith-1.5-35B-A3B (tabla: archivo 21,7 GB; RAM planificada 21,7 GB; «The picture reader (mmproj-Ornith-1.5-35B-BF16.gguf, 0.9 GB) is downloaded with the model») + setup.py de la instalación 0.2.29 (ORNITH_FILES 21713463040 B + mmproj 902822240 B; ram_gb 21.7)",
  "cite.strataModel.ornithQ5":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Ornith-1.5-35B-A3B (tabla: 25,3 GB; RAM planificada 25,3 GB; lector 0,9 GB con el modelo) + setup.py de la instalación 0.2.29 (ORNITH_FILES 25347532544 B + mmproj 902822240 B; ram_gb 25.3)",
  "cite.strataModel.ornithQ6":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Ornith-1.5-35B-A3B (tabla: 29,2 GB; RAM planificada 29,2 GB; lector 0,9 GB con el modelo) + setup.py de la instalación 0.2.29 (ORNITH_FILES 29208731392 B + mmproj 902822240 B; ram_gb 29.2)",
  "cite.strataModel.ornithQ8":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Ornith-1.5-35B-A3B (tabla: 37,8 GB; RAM planificada 37,8 GB; lector 0,9 GB con el modelo) + setup.py de la instalación 0.2.29 (ORNITH_FILES 37802149280 B + mmproj 902822240 B; ram_gb 37.8)",
  "cite.strataModel.hy4Sq64":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Tencent Hy4-Flash (tabla: modelo 62,0 GB + shard Engram 67,6 GB en SSD; planificación 64 GB RAM + 8+ GB GPU; vision 0,93 GB) + setup.py de la instalación 0.2.29 (hy4_family.FILES 62030467072 B + ENGRAM_FILE 67584905216 B; BUILD_ABOUT «for 64 GB of RAM and a card of 8 GB or more»)",
  "cite.strataModel.hy4Sq96":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Tencent Hy4-Flash (tabla: 89,6 GB; «96 GB RAM or 128 GB unified»; Engram 67,6 GB; vision 0,93 GB) + setup.py de la instalación 0.2.29 (hy4_family.FILES 89577742336 B; BUILD_ABOUT «for 96 GB of RAM, or a 128 GB shared-memory PC»)",
  "cite.strataModel.hy4Sq128":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Tencent Hy4-Flash (tabla: 113,7 GB; «128 GB RAM or 128 GB unified»; Engram 67,6 GB; vision 0,93 GB) + setup.py de la instalación 0.2.29 (hy4_family.FILES 113654603776 B; BUILD_ABOUT «for 128 GB of RAM, or a 128 GB shared-memory PC»)",
  "cite.strataModel.inklingSq20":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Inkling-2-Mini (tabla nativa: SQ-20 19,4 GB; «24 GB GPU or 32+ GB unified»; «Download size for any build: the model file, the Vision shard (0.64 GB) and the DFlash 2 file (0.55 GB)») + setup.py de la instalación 0.2.29 (inkling_family.FILES SQ20 19374768128 B; VISION_FILE 636551168 B; DFLASH2 551600700 B)",
  "cite.strataModel.inklingSq15":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Inkling-2-Mini (tabla nativa: SQ-15 14,3 GB; «16 GB GPU, 24 GB Mac, or 12 GB hybrid»; descarga = modelo + Vision 0,64 + DFlash2 0,55) + setup.py de la instalación 0.2.29 (inkling_family.FILES «Inkling-2-Mini-SQ-15.strata» 14348316672 B)",
  "cite.strataModel.inklingSq10":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Inkling-2-Mini (tabla nativa: SQ-10 10,5 GB; «12 GB GPU, 16 GB Mac, or 4–8 GB hybrid»; descarga = modelo + Vision 0,64 + DFlash2 0,55) + setup.py de la instalación 0.2.29 (inkling_family.FILES «Inkling-2-Mini-SQ-10.strata» 10471526400 B)",
  "cite.strataModel.inklingGsq":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Inkling-2-Mini (tabla GSQ-RCO: IQ3_S 11,4 GB; «12–16 GB GPU or hybrid RAM»; «keeps 99.2% of the base model's task average»; descarga = modelo + Vision 0,64 + DFlash2 0,55) + setup.py de la instalación 0.2.29 (inkling_family GSQ_IQ3S_FILE; BUILD_ABOUT «for 12–16 GiB GPUs or hybrid RAM»)",
  "cite.strataModel.inklingUnsloth":
    "docs/MODELS.md de la release v0.2.29 (Niko1221/Strata, verificado el 2026-12-12) §Inkling-2-Mini (tabla Unsloth: UD-Q4_K_XL 17,6 GB; «16–24 GB GPUs or hybrid RAM»; «Basic support»; descarga = modelo + Vision 0,64 + DFlash2 0,55) + setup.py de la instalación 0.2.29 (inkling_family UNSLOTH_OFFERED_FILE «Inkling-2-Mini-UD-Q4_K_XL.gguf» 17629760736 B)",
  "strataModels.error.scanFailed":
    (p: { error: string }) =>
      `El escaneo de modelos de Strata no pudo completarse: ${p.error}`,

  // ── engines/strata_serve.rs ──
  "strataServe.reason.noRuntime":
    "la instalación de Strata no trae el runtime incluido (falta python\\python.exe o strata.py)",
  "strataServe.reason.noRunConfig": "la run config del perfil ya no existe",
  "strataServe.error.cannotStart":
    (p: { id: string; reasons: readonly string[] }) =>
      `El perfil «${p.id}» no se puede arrancar: ${p.reasons.join("; ")}. Vuelve a instalar el motor o descarga el modelo desde la aplicación.`,
  "strataServe.error.insufficientMemory":
    (p: { neededGb: number; freeGb: number }, f: BackendFormat) =>
      `No se ha arrancado para no bloquear el equipo: este modelo necesita ${f.gb(p.neededGb)} GB de memoria libre, entre la del equipo y la de la tarjeta gráfica, y ahora hay ${f.gb(p.freeGb)} GB. Cierra otros programas y vuelve a intentarlo; si sigue sin caber, elige un modelo más pequeño.`,
  "strataServe.error.ramShort":
    (p: { neededGb: number; freeGb: number }, f: BackendFormat) =>
      `No se ha arrancado para no bloquear el equipo: además de la tarjeta gráfica, este modelo necesita al menos ${f.gb(p.neededGb)} GB de memoria libre y ahora hay ${f.gb(p.freeGb)} GB. Cierra otros programas o elige un modelo más pequeño.`,
  "strataServe.slow.someOnDisk":
    "No cabe entero entre la tarjeta gráfica y la memoria de este equipo: una parte se leerá del disco mientras escribe, y puede ir muy despacio.",
  "strataServe.slow.allOnDisk":
    "No cabe en la memoria de este equipo: casi todo se leerá del disco mientras escribe. Puede tardar cerca de un segundo en cada palabra.",
  "strataServe.slow.tightRam": (p: { neededGb: number; freeGb: number }, f: BackendFormat) =>
    `Cabe muy justo: mientras esté cargado, todo el equipo puede ir a tirones. Para ir bien hacen falta unos ${f.gb(p.neededGb)} GB de memoria libre y ahora hay ${f.gb(p.freeGb)} GB.`,
  "strataServe.error.expertRam":
    (p: { wantedGb: number; freeGb: number }, f: BackendFormat) =>
      `No se ha arrancado para no bloquear el equipo: el perfil pide ${f.gb(p.wantedGb)} GB de memoria para los expertos y ahora hay ${f.gb(p.freeGb)} GB libres. Baja «Expertos en la memoria (RAM)» en el perfil o cierra otros programas.`,
  "strataServe.error.tunedConfig":
    "No se ha podido guardar en el disco la configuración con tus ajustes, así que no se ha arrancado nada. Comprueba que hay espacio libre y vuelve a intentarlo.",
  "strataServe.error.wrongCard":
    "A Strata le falta el motor para la tarjeta de este equipo: el que hay es para otra. En Motores, elige Strata y pulsa «Descargar el de tu tarjeta».",
  "strataServe.issue.runtimeMissing":
    "el runtime incluido de la instalación de Strata debe existir (python\\python.exe y strata.py).",
  "strataServe.issue.runConfigMissing": "la run config escrita por la descarga del modelo debe existir.",
  "strataServe.exit.declared":
    (p: { phrase: string; message: string }) =>
      `${p.phrase} El servicio lo declara: ${p.message}.`,
  "strataServe.exit.refused":
    "Strata rechazó el arranque del servicio: la run config del perfil no es válida o le falta algo (o los argumentos recibidos no se reconocen). Revisa el modelo y el contexto del perfil.",
  "strataServe.exit.startFailed":
    "El servicio de Strata no pudo arrancar: el motor o la run config fallaron durante el arranque. El motivo concreto está en el diagnóstico de la ejecución.",
  "strataServe.exit.drainTimeout":
    "El servicio de Strata se detuvo agotando el plazo de drenaje: quedaron peticiones pendientes y fueron canceladas.",
  "strataServe.exit.interrupted":
    "El servicio de Strata fue interrumpido antes de terminar. Puedes volver a iniciarlo.",
  "strataServe.exit.endedAlone":
    "El servicio de Strata terminó por sí solo (sin que la app lo hubiera detenido) y no quedó sirviendo.",
  "strataServe.failure.finding":
    (p: { title: string; observation: string }) =>
      `${p.title}. ${p.observation}`,
  "strataServe.failure.exitCode":
    (p: { code: number }, f: BackendFormat) =>
      `El servicio de Strata falló con el código de salida ${f.raw(p.code)}: el detalle está en el diagnóstico de la ejecución.`,
  "strataServe.failure.noExitCode":
    "El servicio de Strata falló y no quedó un código de salida reconocible: el detalle está en el diagnóstico de la ejecución.",

  // ── engines/llama.rs ──
  "llamaProfile.field.exe": "la ruta del motor",
  "llamaProfile.field.model": "la ruta del modelo",
  "llamaProfile.issue.notLlamaServer": "El motor tiene que ser el archivo «llama-server.exe» de llama.cpp.",
  "llamaProfile.issue.exeMissing": "Este archivo no existe.",
  "llamaProfile.issue.modelUnreadable": "No se puede leer este archivo: puede que ya no esté o que otro programa lo tenga abierto.",
  "llamaProfile.issue.notGguf": "Este archivo no es un modelo GGUF o está dañado.",
  "llamaProfile.issue.notAModel": "Este archivo es un complemento de otro modelo (visión, adaptador…), no uno con el que se pueda hablar.",
  "llamaProfile.issue.notFirstShard": "Este modelo está dividido en partes: elige la primera, la que lleva «-00001-of-».",
  "llamaProfile.issue.missingShard":
    (p: { name: string }) =>
      `A este modelo le falta una parte: «${p.name}» no está en la misma carpeta.`,
  "llamaProfile.issue.port":
    (p: { minimum: number }, f: BackendFormat) =>
      `El puerto no puede ser menor que ${f.raw(p.minimum)}.`,
  "llamaProfile.notice.idleCard":
    (p: { cardGb: number; cardTotalGb: number; ramGb: number; ramTotalGb: number }, f: BackendFormat) =>
      `Con estos ajustes la tarjeta queda casi vacía (unos ${f.fixed1(p.cardGb)} de sus ${f.fixed1(p.cardTotalGb)} GB) y la memoria del equipo casi llena (unos ${f.fixed1(p.ramGb)} de ${f.fixed1(p.ramTotalGb)} GB, más lo que ya usa Windows). Irá más despacio y el equipo puede quedarse sin memoria. Prueba a subir las capas en la tarjeta o a dejarlas en automático.`,

  // ── engines/split_proposal.rs ──
  "splitProposal.error.engineRunning": "Hay un motor en marcha. Detenlo antes: ahora la memoria libre es la que deja él.",
  "splitProposal.error.invalid":
    (p: { reason: string }) =>
      `Corrige antes el perfil. ${p.reason}`,
  "splitProposal.error.toolMissing":
    "Junto a este llama.cpp no está su herramienta de cálculo (llama-fit-params.exe). Sin ella no se propone nada: las cifras no serían de fiar.",
  "splitProposal.error.toolTimeout": "La herramienta de cálculo de llama.cpp no ha contestado a tiempo.",
  "splitProposal.error.toolUnreadable": "La herramienta de cálculo de llama.cpp ha contestado algo que ForJalAI no entiende. Puede ser de una versión distinta.",
  "splitProposal.error.cardNotResponding": "La tarjeta gráfica no responde. Reinicia el equipo y vuelve a intentarlo.",
  "splitProposal.error.toolFailed":
    (p: { detail: string }) =>
      `La herramienta de cálculo de llama.cpp ha fallado: ${p.detail}`,
  "llamaProfile.error.wrongCard":
    "Este llama.cpp no es para la tarjeta gráfica de este equipo: iría solo con el procesador.",
  "splitProposal.error.noCard": "Este motor no usa la tarjeta gráfica de este equipo: el modelo va entero en la memoria RAM y no hay nada que repartir.",
  "splitProposal.error.memoryUnknown": "No se ha podido leer cuánta memoria hay libre, así que no se propone nada.",

  // ── engines/speed_test.rs y engines/speed_test_store.rs ──
  "speedTest.error.internal": "Ha fallado algo dentro de ForJalAI. Vuelve a intentarlo.",
  "speedTest.error.engineFailed": "El motor falló durante la prueba.",
  "speedTest.error.engineFailedBecause":
    (p: { reason: string }) =>
      `El motor falló durante la prueba. ${p.reason}`,
  "speedTest.error.engineStopped": "El motor se detuvo desde otra pantalla antes de acabar.",
  "speedTest.error.contextSmall":
    (p: { tokens: number; limit: number }, f: BackendFormat) =>
      `El texto de la prueba (${f.count(p.tokens)} tokens) no cabe en el contexto de esta configuración (${f.count(p.limit)}). Súbelo y vuelve a probar.`,
  "speedTest.error.request":
    (p: { reason: string }) =>
      `El motor no completó la tarea. ${p.reason}`,
  "speedTest.error.noTimings": "El motor no dijo cuánto tardó: esta versión de llama.cpp no sirve para la prueba.",
  "speedTest.error.shortAnswer":
    (p: { tokens: number; minimum: number }, f: BackendFormat) =>
      `El modelo escribió muy poco (${f.count(p.tokens)} tokens) y hacen falta al menos ${f.count(p.minimum)} para medirlo.`,
  "speedTest.error.alreadyRunning": "Ya hay una prueba de velocidad en marcha.",
  "speedTest.error.busy":
    (p: { operation: string }) =>
      `Espera a que termine ${p.operation}: la prueba saldría falseada.`,
  "speedTest.error.engineRunning": "Hay un motor en marcha. Detenlo antes de empezar la prueba.",
  "speedTest.error.sameSettings": "Los dos repartos son iguales: no hay nada que comparar.",
  "speedTest.error.storeUnusable":
    "El archivo de resultados está dañado o es de una versión más nueva de ForJalAI. No se ha tocado.",
  "speedTest.error.storeUnavailable": "No se pueden leer o guardar los resultados de las pruebas en este equipo.",

  // ── engines/speed_test/tune_up.rs ──
  "tuneUp.error.gone": "Esa propuesta ya no está. Vuelve a afinar.",
  "tuneUp.error.tooSlow": (p: { minutes: number }, f: BackendFormat) =>
    `Este modelo va demasiado despacio en tu equipo: afinarlo no cabe en ${f.count(p.minutes)} minutos.`,
  "tuneUp.error.profileChanged":
    (p: { profile: string }) =>
      `El perfil «${p.profile}» ha cambiado desde entonces, así que no se ha tocado. Vuelve a afinarlo.`,

  // ── engines/strata_service.rs ──
  "strataProfile.error.invalidId":
    (p: { id: string }) =>
      `El identificador «${p.id}» no es válido: usa letras, números, «-» o «_», empieza por letra o número y no pase de 64 caracteres.`,
  "strataProfile.error.notFound":
    (p: { id: string }) =>
      `No existe ningún perfil con el identificador «${p.id}».`,
  "strataProfile.error.idExists":
    (p: { id: string }) =>
      `Ya existe un perfil con el identificador «${p.id}». Usa otro.`,
  "strataProfile.issue.notValid": "el perfil no es válido",
  "strataProfile.error.cannotSave":
    (p: { first: string }) =>
      `El perfil no se puede guardar: ${p.first}`,
  "strataProfile.error.corrupted":
    (p: { id: string }) =>
      `El archivo del perfil «${p.id}» está dañado y no se ha modificado. Bórralo desde la aplicación si quieres sustituirlo.`,
  "strataProfile.error.schemaVersion":
    (p: { found: number }, f: BackendFormat) =>
      `El perfil está guardado con la versión de esquema ${f.raw(p.found)}, que esta versión de la aplicación no sabe leer. Actualiza la aplicación.`,
  "strataProfile.error.tooLarge":
    "El archivo del perfil supera el tamaño máximo permitido, así que no se ha leído por seguridad. Bórralo desde la aplicación si quieres sustituirlo.",
  "strataProfile.error.storage":
    "El almacenamiento de perfiles no está disponible en este momento (archivo ocupado o disco no accesible). Vuelve a intentarlo; lo que hubiera guardado sigue intacto.",
  "strataProfile.issue.invalidId":
    (p: { id: string }) =>
      `el identificador «${p.id}» no cumple la política de identificadores`,
  "strataProfile.issue.nameEmpty": "el nombre no puede estar vacío",
  "strataProfile.issue.nameTooLong":
    (p: { limit: number }, f: BackendFormat) =>
      `el nombre no puede pasar de ${f.raw(p.limit)} caracteres`,
  "strataProfile.field.installRoot": "la raíz de instalación",
  "strataProfile.field.runConfig": "la run config",
  "strataProfile.field.family": "la familia",
  "strataProfile.field.model": "el modelo",
  "strataProfile.issue.notAbsolute":
    (p: { field: string }) =>
      `${p.field} debe ser una ruta absoluta`,
  "strataProfile.issue.traversal":
    (p: { field: string }) =>
      `${p.field} no puede contener segmentos de recorrido («..»)`,
  "strataProfile.issue.selectorEmpty":
    (p: { field: string }) =>
      `${p.field} no puede estar vacía`,
  "strataProfile.issue.selectorTooLong":
    (p: { field: string; limit: number }, f: BackendFormat) =>
      `${p.field} no puede pasar de ${f.raw(p.limit)} caracteres`,
  "strataProfile.issue.selectorCharacters":
    (p: { field: string; selector: string }) =>
      `${p.field} «${p.selector}» contiene caracteres fuera del catálogo documentado`,
  "strataProfile.issue.contextOutOfRange":
    (p: { tokens: number; minimum: number; maximum: number }, f: BackendFormat) =>
      `el contexto (${f.raw(p.tokens)} tokens) queda fuera del rango documentado ${f.raw(p.minimum)}..${f.raw(p.maximum)}`,
  "strataProfile.issue.port":
    (p: { minimum: number }, f: BackendFormat) =>
      `el puerto no puede ser menor que ${f.raw(p.minimum)}`,
  "strataProfile.issue.notAnInstallation":
    "esta carpeta no es una instalación completa de Strata (falta su Python o «strata.py»).",
  "strataProfile.issue.configUnreadable": "no se puede leer este archivo como configuración de un modelo de Strata.",
  "strataProfile.issue.configNoContext":
    "este archivo no dice con cuánto contexto arranca el modelo: no parece una configuración creada por Strata.",

  "strataProfile.issue.unknownTuning": "hay un ajuste que esta versión de la aplicación no conoce",

  // ── engines/tuning.rs ──
  "tuning.issue.notOffered":
    (p: { id: string }) =>
      `Este modelo no admite el ajuste «${p.id}» con lo que has elegido. Déjalo en automático.`,
  "tuning.issue.wrongValue": "Este valor no es válido.",
  "tuning.issue.outOfRange":
    (p: { minimum: number; maximum: number }, f: BackendFormat) =>
      `Tiene que estar entre ${f.num(p.minimum)} y ${f.num(p.maximum)}.`,
  "tuning.issue.tooManyCards":
    (p: { maximum: number }, f: BackendFormat) =>
      `Este modelo admite como mucho ${f.raw(p.maximum)} ${p.maximum === 1 ? "tarjeta" : "tarjetas"}.`,
  "tuning.issue.required": "Falta esta cifra: sin ella no se sabe cuánta memoria usar.",

  // ── processes/diagnostics.rs ──
  "diagnosis.title.portInUse": "El puerto ya está ocupado",
  "diagnosis.observation.portInUse": "el motor no pudo escuchar porque el puerto que pidió ya estaba en uso",
  "diagnosis.possibleCause.portInUse":
    "posible causa (los registros no identifican el proceso ocupante): otra instancia del motor u otro programa tiene asignado ese puerto.",
  "diagnosis.recommendation.portInUse":
    "si la app muestra otro motor u otra instancia en ejecución, detén ese servicio desde la propia app; si no, localiza el proceso que ocupa el puerto (por ejemplo, ejecuta `netstat -ano | findstr :PUERTO` en una terminal y busca el PID en el Administrador de tareas) o cambia el puerto en el perfil del motor. Si el puerto quedaba bloqueado tras un cierre brusco, esperar unos segundos suele bastar.",
  "diagnosis.title.outOfMemory": "Memoria insuficiente",
  "diagnosis.observation.outOfMemory": "la asignación de memoria que el motor intentaba falló",
  "diagnosis.possibleCause.outOfMemory":
    "posible causa (los registros no distinguen entre RAM y memoria de vídeo, y pueden ser ambos): memoria física agotada, caché KV demasiado grande, contexto excesivo o el límite de memoria del propio proceso.",
  "diagnosis.recommendation.outOfMemory":
    "cierra otras aplicaciones pesadas; reduce el tamaño del contexto o el número de capas aceleradas en GPU en el perfil del motor; y prueba con un modelo más pequeño o menos cuantizado. Si el equipo tiene GPU, revisa en el Administrador de tareas si la memoria de vídeo llega al máximo antes de culpar solo a la RAM: puede ser cualquiera de las dos.",
  "diagnosis.title.cudaInitFailed": "Error al inicializar CUDA",
  "diagnosis.observation.cudaInitFailed": "la inicialización de CUDA falló",
  "diagnosis.possibleCause.cudaInitFailed":
    "posible causa (los registros no concretan el error de CUDA): driver NVIDIA ausente, estropeado o incompatible con la versión de CUDA para la que se compiló el motor.",
  "diagnosis.recommendation.cudaInitFailed":
    "ejecuta `nvidia-smi` en una terminal: si no responde, instala o reinstala el driver NVIDIA desde el sitio del fabricante; si responde, comprueba que el driver y el motor usan versiones de CUDA compatibles (la documentación del motor indica la suya) y prueba con la build de CPU si no lo consigues.",
  "diagnosis.title.noCudaDevice": "No se detectan dispositivos CUDA",
  "diagnosis.observation.noCudaDevice": "el motor no encontró ningún dispositivo GPU compatible con CUDA",
  "diagnosis.possibleCause.noCudaDevice":
    "posible causa (los registros no dicen qué vio el sistema): el equipo no tiene GPU NVIDIA, el motor es una build compilada sin soporte CUDA, o la GPU no es visible por el driver.",
  "diagnosis.recommendation.noCudaDevice":
    "ejecuta `nvidia-smi` en una terminal para confirmar que el sistema ve la GPU; si la ve, verifica que el motor instalado es la variante con soporte CUDA (existen builds solo de CPU con el mismo nombre). El motor puede seguir funcionando en CPU, mucho más despacio.",
  "diagnosis.title.cardNotResponding": "La tarjeta gráfica no responde",
  "diagnosis.observation.cardNotResponding": "el controlador de la tarjeta gráfica rechazó el trabajo que le mandó el motor",
  "diagnosis.possibleCause.cardNotResponding":
    "posible causa (los registros no dicen qué lo provocó): el controlador se quedó colgado por un fallo de este u otro programa que usaba la tarjeta, y no se ha recuperado.",
  "diagnosis.recommendation.cardNotResponding":
    "reinicia el equipo y vuelve a arrancar el motor. Si se repite, actualiza el controlador desde el sitio del fabricante de la tarjeta y quítale el overclock si se lo has puesto.",
  "diagnosis.title.modelNotFound": "Modelo no encontrado",
  "diagnosis.observation.modelNotFound": "el motor no encontró el modelo que se le pidió (archivo o identificador)",
  "diagnosis.possibleCause.modelNotFound":
    "posible causa (los registros no citan siempre la ruta completa): el archivo del modelo está en otra ruta, fue movido o borrado, la unidad donde vive no está conectada, o la petición pidió un identificador que el motor no tiene cargado.",
  "diagnosis.recommendation.modelNotFound":
    "revisa en el perfil la ruta del archivo del modelo (abre el explorador y comprueba que el archivo existe tal y como está escrito) y que la unidad o disco donde vive está conectada. Si el fallo viene de una petición concreta, compara el identificador pedido con la lista de modelos que muestra el propio motor.",
  "diagnosis.title.permissionDenied": "Acceso denegado a un recurso",
  "diagnosis.observation.permissionDenied": "el sistema operativo denegó el acceso a un recurso que el motor intentaba usar",
  "diagnosis.possibleCause.permissionDenied":
    "posible causa (los registros no siempre nombran el recurso): el archivo o directorio no tiene permisos de lectura para el usuario con que se ejecuta la app, pertenece a otro usuario, vive en una ubicación protegida, o la protección del antivirus impide abrirlo.",
  "diagnosis.recommendation.permissionDenied":
    "comprueba los permisos de la carpeta del modelo (clic derecho → Propiedades → Seguridad) y prueba a copiar el modelo a una carpeta de tu propio usuario; si el recurso es el puerto o un ejecutable, revisa el antivirus y el firewall. Si el problema persiste en varias carpetas, la app debería ejecutarse sin derechos administrativos: consúltalo antes de elevar privilegios.",
  "diagnosis.title.modelFormatIncompatible": "Formato de modelo incompatible",
  "diagnosis.observation.modelFormatIncompatible":
    "el motor rechazó el archivo del modelo por incompatible (formato, versión o contenido)",
  "diagnosis.possibleCause.modelFormatIncompatible":
    "posible causa (los registros no dicen qué esperaba el motor): el archivo es de una versión de formato más nueva que el motor instalado, está corrupto o incompleto (descarga interrumpida), o no es un archivo de modelo.",
  "diagnosis.recommendation.modelFormatIncompatible":
    "comprueba el tamaño del archivo contra el anunciado por el origen (una descarga incompleta suele ser la causa) y vuelve a descargarlo si no coincide; si el archivo es correcto, la build del motor es demasiado antigua para su formato: actualiza el motor o busca un modelo de una versión anterior compatible.",
  "diagnosis.title.unrecognizedArgument": "Parámetro no reconocido por el motor",
  "diagnosis.observation.unrecognizedArgument": "el motor rechazó un argumento que recibió en su línea de comandos",
  "diagnosis.possibleCause.unrecognizedArgument":
    "posible causa (el texto del argumento suele citarse en el propio registro, pero el patrón no lo reproduce aquí): el perfil pasó un parámetro que esta versión del motor no conoce —renombrado o añadido en otra versión— o contiene un error tipográfico.",
  "diagnosis.recommendation.unrecognizedArgument":
    "localiza en el registro el argumento citado junto al error y compruébalo con la ayuda de la versión instalada del motor (ejecuta su ejecutable con `--help` en una terminal); elimina o corrige ese parámetro en el perfil. Si copiaste un perfil de otra versión del motor, parte de sus parámetros pueden no existir.",
  "diagnosis.title.modelLoadFailed": "El motor no pudo cargar el modelo",
  "diagnosis.observation.modelLoadFailed": "la carga del modelo falló",
  "diagnosis.possibleCause.modelLoadFailed":
    "los registros no concretan el motivo: puede ser formato incompatible, memoria insuficiente o archivo dañado. Suele aclararlo el mensaje inmediatamente anterior o posterior, que este hallazgo no reproduce.",
  "diagnosis.recommendation.modelLoadFailed":
    "busca en el visor de registros la línea justo antes de este error: ahí suele estar el motivo concreto (formato, memoria, archivo). Con formato: vuelve a descargar el modelo; con memoria: reduce contexto o usa un modelo menor. Este diagnóstico no afirma cuál de las causas aplica.",
  "diagnosis.observation.records":
    (p: { fact: string; matches: number; sequences: string; notes: readonly string[] }, f: BackendFormat) =>
      `Los registros indican que ${p.fact} (${f.raw(p.matches)} registro(s): ${p.sequences}).${p.notes.map((note) => ` ${note}`).join("")}`,
  "diagnosis.note.capped":
    (p: { cited: number; matches: number }, f: BackendFormat) =>
      `Solo se citan las ${f.raw(p.cited)} primeras de ${f.raw(p.matches)} coincidencias.`,
  "diagnosis.note.truncated": "Algún registro relacionado está truncado: la evidencia puede estar incompleta.",

  // ── processes/error.rs ──
  "process.error.invalidExePath":
    (p: { path: string }) =>
      `La ruta del ejecutable «${p.path}» no es válida: debe ser absoluta y no puede contener caracteres nulos.`,
  "process.error.invalidWorkingDir":
    (p: { path: string }) =>
      `La carpeta de trabajo «${p.path}» no es válida: debe ser absoluta y no puede contener caracteres nulos.`,
  "process.error.invalidUnicode":
    "Un texto del lanzamiento (ruta, argumento o carpeta) contiene un carácter nulo o no puede representarse de forma segura para Windows. Se ha rechazado.",
  "process.error.invalidEnvironment":
    (p: { name: string }) =>
      `El ENTORNO del hijo no se puede representar de forma segura para Windows: la variable «${p.name}» tiene un nombre no válido (vacío, con un carácter nulo o con «=» interior) o un valor con caracteres nulos. Se ha rechazado el lanzamiento: no se ha ejecutado ningún proceso.`,
  "process.error.executableNotFound":
    "El ejecutable indicado no existe o no se ha podido abrir. Revisa la ruta del motor en la configuración.",
  "process.error.pipeSetup":
    "No se han podido crear los conductos de captura de salida del proceso. No se ha lanzado ningún proceso.",
  "process.error.processGone":
    "Este proceso ya no está activo: se terminó o se ha liberado el objeto que lo controlaba.",
  "process.error.native":
    (p: { api: string; code: string }) =>
      `La operación de Windows «${p.api}» ha fallado (código ${p.code}).`,
  "process.error.injected":
    (p: { api: string }) =>
      `Fallo inyectado deliberadamente en «${p.api}» (solo en pruebas).`,

  // ── processes/ipc.rs ──
  "supervisor.work.start": "arranque",
  "supervisor.work.stop": "parada",
  "supervisor.work.restart": "reinicio",
  "supervisor.work.startStrata": "arranque de Strata",
  "supervisor.work.startLlama": "arranque de llama.cpp",
  "supervisor.work.llamaVersions": "versiones de llama.cpp",
  "llamaVersions.error.versionGone": (p: { version: string }) =>
    `La versión ${p.version} de llama.cpp ya no está instalada.`,
  "supervisor.work.checkLlama": "comprobación de llama.cpp",
  "supervisor.error.invalidProfile": "El perfil no es válido.",
  "supervisor.error.invalidProfileBecause":
    (p: { id: string; message: string }) =>
      `El perfil «${p.id}» no es válido: ${p.message}`,
  "supervisor.error.pathsGone":
    (p: { id: string }) =>
      `El perfil «${p.id}» apunta a rutas que ya no existen en este equipo.`,
  "supervisor.error.portInUse":
    (p: { port: number }, f: BackendFormat) =>
      `El puerto ${f.raw(p.port)} ya está en uso por otro proceso, así que no se ha iniciado nada. Cambia el puerto del perfil o cierra ese proceso.`,
  "supervisor.error.portNotChecked":
    (p: { port: number }, f: BackendFormat) =>
      `No se ha podido comprobar la disponibilidad del puerto ${f.raw(p.port)}. No se ha iniciado nada; vuelve a intentarlo.`,
  "supervisor.error.workInterrupted":
    (p: { what: string }) =>
      `El trabajo de control (${p.what}) se interrumpió de forma inesperada. Ningún proceso quedó bajo gestión sin control.`,
  "supervisor.error.portTakenOnRestart":
    (p: { port: number }, f: BackendFormat) =>
      `El puerto ${f.raw(p.port)} quedó ocupado por otro proceso al detener la ejecución anterior, así que no se ha lanzado el nuevo perfil. Cierra ese proceso o cambia el puerto.`,
  "supervisor.error.portNotCheckedOnRestart":
    (p: { port: number }, f: BackendFormat) =>
      `No se pudo comprobar la disponibilidad del puerto ${f.raw(p.port)} tras detener la ejecución anterior; no se ha lanzado el nuevo perfil. Vuelve a intentarlo.`,
  "supervisor.service.portNotOwnedYet":
    (p: { port: number }, f: BackendFormat) =>
      `El puerto ${f.raw(p.port)} aún no es posesión demostrable del motor gestionado (aún no escucha o lo ocupa otro proceso). No se consultó su API.`,
  "supervisor.service.portLost":
    (p: { port: number }, f: BackendFormat) =>
      `El puerto ${f.raw(p.port)} dejó de ser posesión del motor gestionado durante la consulta; los datos recibidos se han descartado.`,
  "supervisor.service.generationChanged":
    "El motor gestionado cambió de generación durante la consulta; los datos recibidos se han descartado.",
  "supervisor.service.runStopped":
    "La ejecución gestionada se detuvo durante la consulta; los datos recibidos se han descartado.",
  "supervisor.service.notLlama":
    "El servicio respondió en el puerto gestionado pero no se identificó como llama.cpp; los modelos se han descartado.",
  "supervisor.service.notStrata":
    "El servicio respondió en el puerto gestionado pero no se identificó como Strata; los modelos se han descartado.",
  "supervisor.service.notBasalt":
    "El servicio respondió en el puerto gestionado pero no se identificó como Basalt; los modelos se han descartado.",

  // ── processes/supervisor.rs ──
  "supervisor.error.alreadyActive":
    "Ya hay un proceso gestionado vivo o en transición. Deténgalo o reinícielo antes de volver a iniciarlo.",
  "supervisor.error.spawnFailed":
    (p: { detail: string }) =>
      `No se pudo crear el proceso gestionado: ${p.detail}`,
  "supervisor.error.stoppedDuringStart":
    "El proceso se creó justo cuando se pedía su parada; se terminó de inmediato y no queda nada en marcha.",
  "supervisor.last.logReaders":
    (p: { error: string }) =>
      `No se pudieron lanzar los lectores de registro: ${p.error}`,
  "supervisor.last.watcher":
    (p: { error: string }) =>
      `No se pudo lanzar el hilo vigilante del arranque: ${p.error}`,
  "supervisor.last.endedStarting":
    (p: { pid: number; code: number }, f: BackendFormat) =>
      `El proceso (PID ${f.raw(p.pid)}) terminó inesperadamente durante el arranque (código ${f.raw(p.code)}).`,
  "supervisor.last.jobNotQueried":
    (p: { pid: number; error: string }, f: BackendFormat) =>
      `No pudo consultarse la pertenencia al Job Object (PID ${f.raw(p.pid)}): ${p.error}. La disponibilidad no puede afirmarse.`,
  "supervisor.last.notOwned":
    (p: { pid: number }, f: BackendFormat) =>
      `El supervisor no posee el proceso (PID ${f.raw(p.pid)}) durante el arranque; la disponibilidad no puede afirmarse.`,
  "supervisor.last.notReady":
    (p: { timeout: string }) =>
      `El servicio no llegó a estar disponible en ${p.timeout}`,
  "supervisor.last.endedReady":
    (p: { pid: number; code: number }, f: BackendFormat) =>
      `El proceso (PID ${f.raw(p.pid)}) terminó inesperadamente estando disponible (código ${f.raw(p.code)}).`,

  // ── system/dependencies.rs ──
  "probe.python.unixName":
    (p: { minor: number }, f: BackendFormat) =>
      `nombre python3.${f.raw(p.minor)} del ejecutable en el PATH`,
  "probe.python.dll":
    (p: { minor: number }, f: BackendFormat) =>
      `python3${f.raw(p.minor)}.dll junto al ejecutable`,
  "probe.python.storeAlias": "alias de la Microsoft Store (componente WindowsApps en la ruta)",
  "probe.python.stateUnknown":
    (p: { error: string }) =>
      `no se pudo comprobar su estado: ${p.error}`,
  "probe.python.reparsePoint": "punto de reanálisis (enlace o junction) del ámbito endurecido",
  "probe.python.emptyFile": "archivo de 0 bytes (alias de la Microsoft Store u otro reanudador)",
  "probe.python.notAFile": "no es un archivo",

  // ── system/ipc.rs ──
  "probe.error.failed":
    (p: { error: string }) =>
      `La tarea de sondeo del sistema no pudo completarse: ${p.error}`,

  // ── system/nvml.rs ──
  "probe.gpu.reasons":
    (p: { items: readonly string[] }) =>
      `${p.items.join("; ")}`,
  "probe.gpu.nameUnreported": "el nombre de la GPU no fue reportado",
  "probe.gpu.nameUnreadable":
    (p: { error: string }) =>
      `el nombre de la GPU no es legible: ${p.error}`,
  "probe.gpu.vramUnreported": "la VRAM total no fue reportada (0)",
  "probe.gpu.vramUnreadable":
    (p: { error: string }) =>
      `la VRAM total no es legible: ${p.error}`,
  "probe.gpu.freeVramUnreadable":
    (p: { error: string }) =>
      `la VRAM libre no es legible: ${p.error}`,
  "probe.gpu.capabilityImplausible":
    (p: { major: number; minor: number }, f: BackendFormat) =>
      `compute capability implausible (${f.raw(p.major)}.${f.raw(p.minor)}): se declara desconocida`,
  "probe.gpu.capabilityUnreadable":
    (p: { error: string }) =>
      `la compute capability no es legible: ${p.error}`,
  "probe.gpu.driverUnreported": "la versión del driver no fue reportada",
  "probe.gpu.driverUnreadable":
    (p: { error: string }) =>
      `la versión del driver no es legible: ${p.error}`,
  "probe.gpu.cudaApiUnreadable":
    (p: { error: string }) =>
      `la API CUDA del driver no es legible: ${p.error}`,
  "probe.gpu.pciUnreported": "el bus PCI de la GPU no fue reportado",
  "probe.gpu.pciUnreadable":
    (p: { error: string }) =>
      `el bus PCI de la GPU no es legible: ${p.error}`,
  "probe.note.nvmlUnavailable":
    (p: { error: string }) =>
      `NVML no disponible (¿driver de NVIDIA ausente o sin instalar?): ${p.error}`,
  "probe.note.nvmlEnumeration":
    (p: { error: string }) =>
      `NVML se inicializó pero la enumeración de GPUs falló: ${p.error}`,

  // ── system/real.rs ──
  "probe.note.pathCapped":
    (p: { limit: number }, f: BackendFormat) =>
      `El PATH tiene más de ${f.raw(p.limit)} entradas; el sondeo de dependencias solo procesó las primeras.`,
  "probe.note.macLibraries":
    "macOS no tiene rutas de búsqueda de bibliotecas conocidas declaradas: las comprobaciones de bibliotecas compartidas informan que no hubo dónde buscar",
  "probe.note.osName": "el sistema no reporta su nombre",
  "probe.note.windowsBuild":
    (p: { build: string }) =>
      `el build de Windows reportado (${p.build}) no es un número: la versión de SO comparable se declara desconocida`,
  "probe.note.osVersion": "el sistema no reporta su versión",
  "probe.note.cpuModel": "el modelo de la CPU no es legible",
  "probe.note.logicalCores": "la cantidad de núcleos lógicos no es legible",
  "probe.note.physicalCores": "la cantidad de núcleos físicos no es determinable",
  "probe.note.ramTotal": "la RAM total no es legible",
  "probe.note.ramAvailable": "la RAM disponible no es legible",
  "probe.note.dataFolder":
    "la carpeta de datos de la app no está determinada: el espacio libre de disco no se puede asociar a un volumen",
  "probe.volume.kindUnknown":
    "el sistema no reporta el tipo del volumen (SSD o mecánico): se declara desconocido",
  "probe.volume.notMounted":
    (p: { path: string }) =>
      `ningún volumen montado contiene la ruta (${p.path}): el tipo y el espacio libre no se pueden determinar`,
  "probe.note.windowsCards":
    (p: { status: string }) => `Windows no ha dado la lista de tarjetas gráficas (${p.status})`,
  "probe.gpu.windowsNvidia":
    "Windows ve esta tarjeta, pero su controlador no contesta: no se sabe qué motores admite",
  "probe.gpu.windowsPartial": "Windows no da todos los datos de esta tarjeta",
  "probe.note.macIntelGpu": "detección de GPU en Mac Intel pendiente (IOKit no se implementa en esta fase)",
  "probe.gpu.appleIntegrated":
    "GPU integrada de Apple Silicon: el nombre comercial no se lee sin IOKit y los conceptos de driver NVIDIA no aplican; la memoria reportada es la unificada (= RAM del sistema), no VRAM dedicada",
  "probe.note.noDrm":
    "sysfs no expone /sys/class/drm: la detección de GPUs no NVIDIA no se pudo realizar",
  "probe.note.drmNvidia":
    (p: { number: number }, f: BackendFormat) =>
      `tarjeta DRM card${f.raw(p.number)} con vendor NVIDIA detectada por sysfs sin lectura NVML: detalles desconocidos`,
  "probe.gpu.sysfs":
    "detección vía sysfs: el nombre comercial y la VRAM libre no se exponen en sysfs",
  "probe.gpu.sysfsNvidia":
    "GPU NVIDIA detectada por sysfs (vendor PCI) sin NVML disponible: nombre, VRAM, compute capability y versiones de driver se desconocen",

  // ── ui_text.rs ──
  "common.data.literal":
    (p: { text: string }) =>
      `${p.text}`,

  // ── system/live.rs (T6) ──
  "live.error.failed":
    (p: { error: string }) =>
      `No se pudo leer el estado del equipo: ${p.error}`,
  "live.reason.firstReading": "Midiendo… hacen falta dos lecturas.",
  "live.reason.memoryUnknown": "Windows no da este dato.",
  "live.reason.processGone": "El motor acaba de terminar.",
  "live.reason.engineNotListed": "Windows no dice cuánta usa este motor.",
  "live.reason.notMounted": "Esta carpeta no está en ningún disco conectado ahora.",
  "live.reason.diskNotListed": "Windows no mide la actividad de este disco.",
  "live.reason.notSupported": "La tarjeta no da este dato.",
  "live.reason.notReported":
    (p: { error: string }) =>
      `No se pudo leer este dato de la tarjeta: ${p.error}`,
  "live.reason.gpuDriver":
    (p: { error: string }) =>
      `No hay una tarjeta gráfica que se pueda leer: ${p.error}`,
  "live.reason.noGpu": "No hay ninguna tarjeta gráfica que se pueda leer.",
  "live.reason.counterFailed":
    (p: { status: string }) =>
      `El contador de Windows no responde (${p.status}).`,
  "live.reason.windowsOnly": "Este dato solo se puede leer en Windows.",
  "live.reason.jobFailed":
    (p: { error: string }) =>
      `No se pudieron consultar los procesos del motor: ${p.error}`,

  // ── performance.rs (T6) ──
  "performance.error.storage":
    (p: { code: string }) =>
      `No se han podido leer las conversaciones guardadas (${p.code}).`,
  "performance.error.write":
    (p: { error: string }) =>
      `No se ha podido guardar el archivo: ${p.error}`,
  "performance.error.failed":
    (p: { error: string }) =>
      `No se ha podido completar la operación: ${p.error}`,

  // ── project_links.rs (T16) ──
  "projectPage.error.none": "Esta página todavía no tiene dirección.",
  "projectPage.error.open": (p: { address: string }) =>
    `No se ha podido abrir el navegador. La dirección es ${p.address}`,

  // ── conversation_export.rs (T8) ──
  "conversation.export.storage":
    (p: { code: string }) =>
      `No se ha podido leer la conversación (${p.code}).`,
  "conversation.export.write":
    (p: { error: string }) =>
      `No se ha podido guardar el archivo: ${p.error}`,
  "conversation.export.failed":
    (p: { error: string }) =>
      `No se ha podido completar la operación: ${p.error}`,

  // ── app_update.rs (T16) ──
  "update.problem.noConnection":
    "No hay conexión con GitHub. Comprueba Internet y vuelve a probar.",
  "update.problem.limitedUntil": (p: { untilMs: number }, f: BackendFormat) =>
    `GitHub limita las consultas de cada conexión a Internet, y ya se han gastado. Vuelve a probar a partir de las ${f.time(p.untilMs)}.`,
  "update.problem.noAnswer": (p: { code: string }) =>
    `GitHub no ha contestado lo que se esperaba (${p.code}). Prueba dentro de un rato.`,
  "update.problem.gone": "Esa versión ya no se puede instalar desde aquí. Descárgala desde su página.",
  "update.problem.busy": (p: { what: string }) => `Espera a que acabe ${p.what}.`,
  "update.problem.disk": (p: { error: string }) => `No se ha podido guardar en el disco: ${p.error}`,
  "update.problem.cancelled": "Has dejado la descarga a medias.",
  "update.problem.changed":
    "Lo descargado no es lo que publicó su autor, así que no se ha instalado. Prueba otra vez y, si sigue pasando, no la instales.",
  "update.problem.notDownloaded": (p: { reason: string }) => `No se ha podido descargar. ${p.reason}`,
  "update.problem.blocked": (p: { error: string }) =>
    `Windows no ha dejado abrir el instalador: ${p.error}`,

  // ── closing.rs (T16) ──
  "closing.reason.own": "Fue un fallo de ForJalAI.",
  "closing.reason.native": "Falló algo que no es de ForJalAI: de Windows o de la tarjeta gráfica.",
  "closing.reason.memory": "La ventana dejó de funcionar porque el equipo se quedó sin memoria.",
  "closing.reason.window": "La ventana dejó de funcionar.",
  "closing.reason.unknown":
    "Se cerró de golpe, sin tiempo de apuntar por qué. Pasa si el equipo se queda sin memoria o si se cierra desde el Administrador de tareas.",
  "closing.detail.own": (p: { place: string; message: string }) =>
    [p.message, p.place === "" ? "" : `(${p.place})`].filter((part) => part !== "").join(" "),
  "closing.detail.native": (p: { code: string; module: string }) => `${p.code} en ${p.module}`,
  "report.title.closings": "Cierres por un fallo",
  "report.closing.none": "Ninguno.",
  "report.closing.plain": (p: { atMs: number; version: string; reason: string }, f: BackendFormat) =>
    `${f.dateTime(p.atMs)} · ForJalAI ${p.version} · ${p.reason}`,
  "report.closing.detailed": (
    p: { atMs: number; version: string; reason: string; detail: string },
    f: BackendFormat,
  ) => `${f.dateTime(p.atMs)} · ForJalAI ${p.version} · ${p.reason} ${p.detail}`,

  // ── system/report.rs (T6) ──
  "report.error.failed":
    (p: { error: string }) =>
      `No se pudo preparar el informe: ${p.error}`,
  "report.data.unknown": "no disponible",
  "report.data.size": (p: { bytes: number }, f: BackendFormat) => `${f.gib1(p.bytes)} GB`,
  "report.title.app": "Aplicación",
  "report.title.machine": "Equipo",
  "report.title.engines": "Motores instalados por ForJalAI",
  "report.title.run": "Última ejecución del motor",
  "report.title.checks": "Comprobaciones",
  "report.title.logs": "Registros recientes (sin conversaciones)",
  "report.app.version": (p: { version: string }) => `ForJalAI ${p.version}`,
  "report.app.system":
    (p: { name: string; version: string }) =>
      `Sistema: ${p.name} (${p.version})`,
  "report.machine.cpu":
    (p: { name: string; physical: string; logical: string }) =>
      `Procesador: ${p.name} · núcleos: ${p.physical} · hilos: ${p.logical}`,
  "report.machine.ram":
    (p: { total: string; available: string }) =>
      `Memoria: ${p.total} · disponible: ${p.available}`,
  "report.machine.disk": (p: { free: string }) => `Disco de ForJalAI, libre: ${p.free}`,
  "report.machine.gpu":
    (p: { name: string; memory: string; driver: string; cuda: string; capability: string }) =>
      `Tarjeta: ${p.name} · memoria: ${p.memory} · controlador: ${p.driver} · CUDA: ${p.cuda} · compute capability: ${p.capability}`,
  "report.machine.gpuOther":
    (p: { name: string; memory: string; driver: string; architecture: string }) =>
      `Tarjeta: ${p.name} · memoria: ${p.memory} · controlador: ${p.driver} · arquitectura: ${p.architecture}`,
  "report.machine.noGpu": "Tarjeta: ninguna de NVIDIA",
  "report.machine.gpuUnknown": "Tarjeta: no se pudo comprobar",
  "report.engine.installed":
    (p: { engine: string; version: string }) =>
      `${p.engine} ${p.version}`,
  "report.engine.none": "Ninguno",
  "report.run.state": (p: { state: string }) => `Estado: ${p.state}`,
  "report.run.counters":
    (p: { starts: number; ready: number; stops: number; restarts: number; unexpected: number }, f: BackendFormat) =>
      `Arranques: ${f.raw(p.starts)} · listo: ${f.raw(p.ready)} · paradas: ${f.raw(p.stops)} · reinicios: ${f.raw(p.restarts)} · cierres inesperados: ${f.raw(p.unexpected)}`,
  "report.run.uptime":
    (p: { seconds: number }, f: BackendFormat) =>
      `Tiempo en marcha: ${f.raw(p.seconds)} s`,
  "report.run.exitCode":
    (p: { code: number }, f: BackendFormat) =>
      `Código de salida: ${f.raw(p.code)}`,
  "report.run.lastError": (p: { error: string }) => `Último fallo: ${p.error}`,
  "report.checks.none": "Los registros no señalan ningún problema conocido.",
  "report.checks.incomplete": "Faltan registros: puede haber algún problema que no se vea aquí.",
  "report.logs.withheld":
    (p: { count: number }, f: BackendFormat) =>
      `Líneas omitidas: ${f.raw(p.count)}. Se escribieron cuando el motor ya podía conversar.`,
  "report.logs.older":
    (p: { count: number }, f: BackendFormat) =>
      `Líneas más antiguas que no se incluyen: ${f.raw(p.count)}.`,
  "report.logs.none": "No hay registros que incluir.",
  "report.logs.line":
    (p: { source: string; message: string }) =>
      `[${p.source}] ${p.message}`,
};
