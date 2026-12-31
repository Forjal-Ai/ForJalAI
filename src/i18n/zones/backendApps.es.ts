/**
 * Textos de Rust de «Aplicaciones» (T9, fase 2): lo que se pega para añadir una, lo que
 * puede salir mal y el encierro. Mismo contrato que `backend.es.ts` (se fusionan en la
 * zona `backend`): códigos estables publicados en el golden `ui_text_codes`; un dato que
 * es otro texto llega ya redactado.
 */
import type { BackendFormat } from "./backend.es";

export const backendApps = {
  // ── apps/config.rs: lo que se pega ──
  "app.config.empty": "No hay nada pegado.",
  "app.config.tooLong": "Es demasiado largo para ser la configuración de una aplicación.",
  "app.config.badJson":
    "No se entiende: quizá falta una llave, una coma o unas comillas. Cópialo otra vez entero.",
  "app.config.noServers":
    "Ahí no hay ninguna aplicación. Copia el trozo que empieza por «mcpServers», o la orden que empieza por npx o uvx.",
  "app.config.remote":
    "Está en Internet, no en tu equipo, y ForJalAI solo usa las que se ejecutan aquí.",
  "app.config.noCommand": "No dice con qué orden arranca.",
  "app.config.badArgs": "No se entienden los datos de su orden.",
  "app.config.loadsCode": (p: { name: string }) =>
    `Con la variable «${p.name}» se ejecutaría algo más, y la ventana que confirma la orden no lo enseñaría. Quítala y vuelve a pegarlo.`,
  "app.error.elsewhere":
    "Trae piezas que no salen de npm, sino de otro sitio que nadie comprueba. No se ha instalado.",
  "app.error.changesCode": (p: { name: string; folder: string }) =>
    `En «${p.folder}» está el programa de una de las dos, y la otra puede cambiar esa carpeta: decidiría lo que hace. Déjala en solo leer, aquí o en «${p.name}».`,
  "app.config.badVariables": "No se entienden sus variables: cada una es un nombre y un texto.",
  "app.config.shell":
    "Arranca con una consola de Windows o con un guion, y así podría ejecutar cualquier cosa. Busca en sus instrucciones una orden con npx o uvx.",
  "app.config.docker":
    "Necesita Docker, y ForJalAI no lo usa. Busca en sus instrucciones una orden con npx o uvx.",
  "app.config.installs": (p: { command: string }) =>
    `Con «${p.command}» se instalaría algo distinto cada vez, y no se sabría qué has aceptado. Busca en sus instrucciones una orden con npx o uvx.`,
  "app.config.runtime": (p: { command: string }) =>
    `Necesita «${p.command}», y ForJalAI solo sabe usar Node y Python. Busca en sus instrucciones una orden con npx o uvx.`,
  "app.config.option": (p: { option: string }) =>
    `Su orden lleva «${p.option}», y ForJalAI no admite esa opción.`,
  "app.config.notPackage": (p: { package: string }) =>
    `«${p.package}» no es un paquete publicado en npm ni en PyPI, y ForJalAI no instala nada de otros sitios.`,
  "app.config.badVersion": (p: { version: string }) =>
    `Pide la versión «${p.version}», que puede cambiar sola. Pon una exacta, o quítala.`,

  // ── apps/cards.rs, fetch.rs, install.rs, plan.rs, secrets.rs, confirm.rs ──
  "app.error.noName": "De ese nombre no sale ninguno que valga: hacen falta letras o números.",
  "app.error.notSaved": (p: { error: string }) => `No se ha podido guardar: ${p.error}`,
  "app.error.noInternet":
    "No se ha podido mirar en Internet. Comprueba la conexión y vuelve a intentarlo.",
  "app.error.noPackage": "No existe ese paquete, o no existe esa versión.",
  "app.error.noSpace": "No queda sitio en el disco.",
  // Los paquetes de un proyecto de Programar (T10, fase 2).
  "packages.error.notOfficial":
    "Alguno de los paquetes no viene del registro de npm, y ForJalAI solo instala los de ahí. No se ha cambiado nada.",
  "packages.error.stopped": "Se ha cancelado.",
  "packages.error.tooLong": "No ha acabado en 10 minutos y se ha parado. Prueba otra vez.",
  "packages.error.tooBig": "El proyecto es demasiado grande para que ForJalAI instale sus paquetes. Hazlo en su carpeta con npm install.",
  "packages.error.changed": "Los paquetes de la carpeta han cambiado mientras tanto, y no se han tocado. Prueba otra vez.",
  "packages.error.inUse":
    "Algo los está usando. Cierra lo que tengas en marcha de este proyecto (su servidor, por ejemplo) y prueba otra vez.",
  "packages.error.offline": "No hay conexión a Internet. Prueba otra vez cuando la haya.",
  "packages.error.failed": (p: { error: string }) => `No se han podido instalar: ${p.error}`,
  "app.error.stopped": "Detenida: no se ha instalado nada.",
  "app.error.installFailed": (p: { error: string }) => `No se ha podido instalar: ${p.error}`,
  "app.error.noProgram": "Se ha descargado, pero dentro no hay ningún programa que arrancar.",
  "app.error.inUse": (p: { error: string }) => `Sus archivos están en uso: ${p.error}`,
  "app.error.programGone": (p: { path: string }) =>
    `Su programa ya no está donde estaba: ${p.path}`,
  "app.error.programFolder": (p: { reason: string }) =>
    `Encerrada no puede arrancar desde la carpeta de su programa. ${p.reason}`,
  "app.error.notInstalled": "Todavía no está instalada.",
  "app.error.noNode": "Le falta Node, que es lo que la hace funcionar. Vuelve a instalarla.",
  "app.error.keysUnreadable":
    "No se pueden leer las claves guardadas: Windows solo las abre con la cuenta que las guardó. Escríbelas otra vez.",
  "app.error.keysNotSaved": "No se ha podido guardar la clave.",
  "app.error.orderTooLong":
    "Su orden es tan larga que no se puede enseñar entera, y ForJalAI no arranca lo que no puede enseñarte.",

  // ── protected/apps.rs ──
  "app.error.already": "Ya la tienes.",
  "app.error.blank": "Falta por rellenar algún dato de su orden.",
  "app.error.changedMeanwhile": "Ha cambiado mientras la mirabas. Mírala otra vez.",
  "app.error.folderInside": (p: { folder: string }) =>
    `Ya tiene «${p.folder}», y una carpeta no puede ir dentro de otra. Quita antes esa.`,
  "app.error.gone": "Ya no está en la lista.",
  "app.error.manyFolders": (p: { limit: number }, f: BackendFormat) =>
    `Se le pueden dar ${f.raw(p.limit)} carpetas como mucho.`,
  "app.error.needsFolder": "Dale antes una carpeta: sin ninguna no tiene nada que leer.",
  "app.error.notReady": "No está lista para usarse: mírala en «Aplicaciones».",
  "app.error.programMissing": (p: { program: string }) =>
    `No se encuentra el programa «${p.program}». Instálalo, o escribe la ruta entera.`,
  "app.error.tooLate": "Ya no espera tu permiso.",
  "app.error.unconfirmed": "Ha cambiado cómo arranca: tienes que confirmarlo otra vez.",
  "app.trouble.cancelled": "Se ha detenido.",
  "app.trouble.changed": "Una herramienta suya ha cambiado desde que la miraste.",
  "app.trouble.died": "Se ha cerrado sola. En su registro suele decir por qué.",
  "app.trouble.nonsense":
    "Contesta algo que no se entiende: quizá no es una aplicación para modelos.",
  "app.trouble.notStarted": (p: { reason: string }) => `No ha podido arrancar: ${p.reason}`,
  "app.trouble.off": "Las aplicaciones están apagadas.",
  "app.trouble.refused": (p: { reason: string }) => `Dice que no puede: ${p.reason}`,
  "app.trouble.silent":
    "No ha contestado a tiempo. Vuelve a intentarlo: la primera vez algunas tardan más.",
  "app.trouble.tooLong": "Ha contestado algo demasiado largo.",
  "app.trouble.version": "Habla una versión que ForJalAI todavía no conoce.",

  // ── apps/cage.rs: el encierro ──
  "app.cage.container": (p: { code: string }) =>
    `Windows no ha podido preparar su encierro (${p.code}).`,
  "app.cage.gone": (p: { folder: string }) => `La carpeta ya no está ahí: ${p.folder}`,
  "app.cage.notYours": (p: { folder: string }) =>
    `Esa carpeta no es tuya, y Windows no deja darle permiso: ${p.folder}`,
  "app.cage.noPermissions": (p: { folder: string }) =>
    `El disco de esa carpeta no guarda permisos, así que encerrada no podría entrar: ${p.folder}`,
  "app.cage.failed": (p: { folder: string; code: number }, f: BackendFormat) =>
    `Windows no ha dejado darle permiso en ${p.folder} (error ${f.raw(p.code)}).`,
};
