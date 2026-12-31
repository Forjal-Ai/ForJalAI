mod engines;
mod processes;
// Textos de la interfaz como códigos estables + datos (T3b, fase 4b; D6 A):
// Rust no redacta frases para la interfaz; el front las redacta en su idioma.
mod ui_text;
// Sondeo real del equipo, solo lectura (T1.4B): tras el trait
// `system::probe::SystemProbe`, la lectura de SO/CPU/RAM/disco (sysinfo) y
// de GPUs NVIDIA (NVML, carga dinámica —nunca se distribuye código de
// NVIDIA—). Bajo demanda con caché en memoria: sin bucles ni sondeo
// periódico. Comando `system_facts_get`; sus hechos alimentan también al
// evaluador de `engines::requirements`.
mod system;
// Rendimiento (T6): velocidad de los modelos según las respuestas guardadas y
// su CSV. Solo lee cifras, títulos y fechas; une `storage` y `engines`.
mod performance;
// Programar (T8, fase 2): un proyecto en una carpeta o en un `.zip`, y las tres
// herramientas con las que el modelo lo lee. Solo lee, y nunca sale de él.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod projects;
// Habilidades (T9, fase 1): instrucciones para una tarea, en el formato abierto de
// Agent Skills. La ventana experimental no las tiene.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod skills;
// Aplicaciones de este equipo que un modelo puede usar (T9, fase 2): encerradas, y con
// permiso en cada llamada. La ventana experimental no las tiene.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod apps;
// Ejecutar lo que pide el modelo en Programar (T10, fase 1): en una copia y encerrado. La
// ventana experimental no lo tiene.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod runs;
// Leer archivos de trabajo (T13): PDF, Word, Excel… Los abre otro proceso, encerrado.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod documents;
// «Guardar conversación…» (T8): una conversación en un archivo Markdown.
mod conversation_export;
// Almacén local de conversaciones (2.1E.3B.6.1) conectado al IPC en
// 2.1E.3B.6.2: comandos `storage_*` y una única instancia en el estado
// gestionado, abierta sobre el app-data de Tauri.
mod storage;
// Núcleo aislado de autoridad de sesión (T0.I3.1-A): máquina de estados
// de adquisición única con operación protegida sin TOCTOU. Sin conectar
// al IPC, sin persistencia y sin tocar los dominios anteriores; su
// consumidor futuro se decidirá en T0.I3.1-B y posteriores.
mod authority;
// Harness de integración vertical de pruebas (T0.I3.2-D): infraestructura
// de pruebas consumida por el binario `turn_gateway_harness` (las pruebas
// de TypeScript lo lanzan). NO registra comandos IPC de producción ni toca
// capacidades, esquema ni configuración. Desde T0.I3.2-E su compilación
// está gateada por la feature `harness` (desactivada por defecto): el
// producto distribuido NO incluye este módulo en absoluto —ni siquiera
// «sin referenciar»—, y el binario que lo consume tiene
// `required-features = ["harness"]`. Ver el cabecero del módulo.
#[cfg(feature = "harness")]
pub mod harness;
// Ruta experimental de IPC real de Tauri (T0.I3.3): gateada por la feature
// `experimental-ipc` (desactivada por defecto). La compilación normal y el
// comportamiento de producción quedan INTACTOS: sin esta feature no existe
// ningún comando experimental, ninguna ventana experimental ni ningún
// módulo experimental en el binario. Ver el cabecero del módulo.
#[cfg(feature = "experimental-ipc")]
mod experimental;
// Infraestructura compartida de turnos (T0.I6): el persister de progreso
// incremental (T0.I3.3-D) y la recuperación de arranque (T0.I5) dejan de ser
// exclusivos de la ruta experimental y se convierten en componentes comunes
// que reutilizan la ruta experimental y la ruta protegida oficial. El motor
// HTTP/SSE de pruebas solo existe donde hay pruebas o la feature
// experimental. Ver el cabecero del módulo.
mod turns;
// Ruta protegida oficial de conversaciones (T0.I6): integra en la compilación
// NORMAL la infraestructura de autoridad/persistencia/recuperación de T0 con
// el destino resuelto desde el backend (supervisor + perfiles). Solo
// compilación normal (con la feature `experimental-ipc` activa la ruta
// experimental es el mundo entero y la separación de compilaciones no admite
// coexistencia): es el comportamiento PREDDETERMINADO de la compilación
// normal desde T0.I6-C (arranque sin variables de entorno); la reversión
// temporal explícita es `LAWA_PROTECTED_WORKSPACE=0` y los valores
// inválidos abortan el arranque con un error declarado (sin degradación
// automática a la arquitectura anterior). Ver el cabecero del módulo.
#[cfg(not(feature = "experimental-ipc"))]
mod protected;
// T16 — Abrir en el navegador dónde está el código y dónde donar.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod project_links;
// Una sola ventana a la vez. La experimental no la necesita: cada una tiene su
// propia base temporal.
#[cfg(not(feature = "experimental-ipc"))]
mod single_instance;
// T16 — Lo que hay que quitar al desinstalar ForJalAI.
#[cfg(not(feature = "experimental-ipc"))]
mod uninstall;
// T16 — Versiones nuevas de ForJalAI.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod app_update;
// T16 — Por qué se cerró la vez anterior, si fue por un fallo.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
mod closing;
// T16 — Encontrar WebView2 donde Windows no la tiene apuntada.
mod webview_folder;
#[cfg(not(feature = "experimental-ipc"))]
mod webview_memory;

// T0.I3.3-B: el `Manager` solo lo necesita el bloque de inicialización de
// producción (`app.manage`); en la compilación experimental ese bloque no
// compila (la ruta experimental gestiona su estado dentro de su propio
// módulo), así que el import se gatea con ellos.
#[cfg(not(feature = "experimental-ipc"))]
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // T13 — Este programa se llama a sí mismo para abrir un documento, encerrado. Antes que nada: ni
    // ventana, ni datos, ni la comprobación de que solo haya uno abierto.
    if documents::helper::asked() {
        documents::helper::serve();
        return;
    }
    // T0.I6-C — La ruta protegida es el comportamiento PREDDETERMINADO: la
    // selección se resuelve UNA sola vez aquí (inmutable durante la
    // ejecución del proceso) y la consumen el `setup` (autoridad,
    // recuperación y cableado fail-closed) y el registro del hook de cargas
    // de página. Un valor de configuración inválido ABORTA el arranque con
    // un error explícito y seguro: en este punto nada se ha inicializado
    // todavía (sin ventana, proceso ni base de datos) y NO hay degradación
    // automática a la arquitectura anterior (relegada a reversión temporal
    // explícita `LAWA_PROTECTED_WORKSPACE=0`).
    #[cfg(not(feature = "experimental-ipc"))]
    let protected_enabled = match protected::protected_mode_from_env() {
        Ok(enabled) => enabled,
        Err(error) => {
            // Error explícito y seguro: se declara en stderr con su código
            // estable y el proceso termina con código de error. Visible en
            // `tauri dev` (consola del desarrollo); en un paquete Windows sin
            // consola, en un aviso (T16).
            eprintln!("[{}] {}", error.code, error.message);
            closing::could_not_open(&error.message);
        }
    };
    let context = tauri::generate_context!();
    // T16 — Lo llama el desinstalador: borra lo que se le pida y acaba, sin abrir nada.
    #[cfg(not(feature = "experimental-ipc"))]
    if let Some(what) = uninstall::asked(std::env::args_os().skip(1)) {
        std::process::exit(uninstall::run(&context.config().identifier, what));
    }
    // Antes de crear la ventana y de tocar la carpeta de datos (decisión 142).
    #[cfg(not(feature = "experimental-ipc"))]
    let only = match single_instance::claim(&context.config().identifier) {
        Ok(only) => only,
        Err(single_instance::AlreadyOpen) => {
            eprintln!("[forjalai] ForJalAI ya está abierto: se enseña su ventana.");
            return;
        }
    };
    // T16 — Cuanto antes: lo que falle a partir de aquí se podrá contar.
    #[cfg(not(feature = "experimental-ipc"))]
    closing::listen(
        &context.config().identifier,
        &context.package_info().version.to_string(),
    );
    // T0.I6-B — Vigilante del documento de la ventana de producción
    // (compilación normal): observa las cargas de página del documento de
    // producción mediante el hook global `tauri::Builder::on_page_load`
    // (registrado más abajo solo con el modo activo). Con la reversión
    // explícita (T0.I6-C) el modo queda inactivo y ni el vigilante se
    // cablea ni se registra el hook: el comportamiento anterior queda
    // INTACTO.
    #[cfg(not(feature = "experimental-ipc"))]
    let document_watcher = std::sync::Arc::new(protected::ProtectedDocumentWatcher::new());
    // El `setup` se lo lleva (closure `move`); el hook global de carga se
    // lleva su propia referencia después de construir el builder.
    #[cfg(not(feature = "experimental-ipc"))]
    let setup_document_watcher = std::sync::Arc::clone(&document_watcher);

    webview_folder::find();
    let builder = tauri::Builder::default()
        // Fase 2.1E.1A: plugin oficial de diálogos nativos. La capability solo
        // concede `dialog:allow-open` (elegir exe/modelo/Python); el diálogo es
        // nativo de Windows y no da al webview permisos de lectura de archivos.
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // T0.I3.3-B — Inicialización INDEPENDIENTE según la feature:
            //
            // - Compilación NORMAL (feature desactivada): se inicializan los
            //   recursos de producción tal cual (perfiles, supervisor,
            //   manager de inferencias y base real de conversaciones).
            //   Compilación INTACTA.
            // - Compilación EXPERIMENTAL (feature activada): SOLO la ruta
            //   experimental aislada. NO se inicializa la base de datos real,
            //   ni los perfiles, ni el supervisor de producción, ni el
            //   manager de inferencias de producción: la ruta experimental
            //   es autosuficiente (autoridad, manager exclusivo, base
            //   temporal exclusiva por instancia y motor de pruebas propios)
            //   y lo verifica fail-closed al arrancar.
            #[cfg(not(feature = "experimental-ipc"))]
            {
                if let Some(only) = only {
                    let handle = app.handle().clone();
                    only.on_call(move || {
                        if protected::disk_memory::is_closing() {
                            return;
                        }
                        let label = protected::PRODUCTION_WINDOW_LABEL;
                        if let Some(window) = handle.get_webview_window(label) {
                            // Lo que falle no cambia nada: ForJalAI sigue abierto.
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    });
                }
                // Fase 2.1E.1: el almacén de perfiles vive en el app-data de
                // Tauri (`<app-data>/profiles`). La ruta la fija el backend: el
                // frontend no puede elegir nunca un directorio arbitrario.
                let app_data = app.path().app_data_dir()?;
                app.manage(engines::store::ProfileStore::new(app_data.join("profiles")));
                // T5 (fase 1) — Carpetas de modelos que recuerda el usuario
                // (`<app-data>/model-folders.json`). Solo cambian la lista de
                // Model Studio: nunca tocan los modelos.
                app.manage(engines::model_folders::ModelFoldersStore::new(
                    app_data.join(engines::model_folders::FILE_NAME),
                ));
                // T11 — En qué equipos ha estado (`<app-data>/machines.json`):
                // lo medido en otro no cuenta aquí.
                app.manage(engines::machine_log::MachineLog::new(
                    app_data.join(engines::machine_log::FILE_NAME),
                ));
                // T1.7B-1 — Almacén de perfiles de Strata: directorio propio
                // (`<app-data>/strata-profiles`), MISMA política que el store
                // de Basalt (create nunca sobrescribe, escritura atómica,
                // bloqueo entre procesos, sin migraciones); cero impacto en
                // los perfiles de Basalt. Lo consumen el asistente (fase B3)
                // y el arranque gestionado (fase B2), según la decisión 73.
                app.manage(engines::strata_service::StrataProfileStore::new(
                    app_data.join("strata-profiles"),
                ));
                // T7 (2a) — Perfiles de llama.cpp, en su propia carpeta y con
                // la misma política.
                app.manage(engines::llama::LlamaProfileStore::new(
                    app_data.join("llama-profiles"),
                ));
                // T16 — Los modelos que no pasan a la versión más nueva.
                app.manage(engines::llama::versions::Versions::new(
                    app_data.join(engines::llama::versions::FILE_NAME),
                ));
                // T7 (fase 3) — Prueba de velocidad: la que está en curso y su
                // archivo de resultados, aparte de la base de conversaciones.
                app.manage(std::sync::Arc::new(
                    engines::speed_test::SpeedTests::default(),
                ));
                app.manage(std::sync::Arc::new(
                    engines::speed_test_store::SpeedTestStore::new(
                        app_data.join(engines::speed_test_store::FILE_NAME),
                    ),
                ));
                // T12 — Lo afinado para este equipo, y con qué deshacerlo.
                app.manage(std::sync::Arc::new(
                    engines::speed_test::tune_up::TuneUpStore::new(
                        app_data.join(engines::speed_test::tune_up::FILE_NAME),
                    ),
                ));
                // T1.8 — Observación compartida de la sonda de Strata (última
                // `/health` verificada de la ejecución en arranque): la lee
                // `strata_service_status` para exponer «Cargando el modelo…».
                app.manage(std::sync::Arc::new(
                    engines::strata_serve::StrataStartObservation::default(),
                ));
                // T1.4A — Validación de los manifiestos de motor
                // incorporados en el arranque. Un manifiesto inválido es un
                // error de programación (los JSON están incrustados en el
                // binario y las pruebas lo detectan antes): se declara por
                // stderr y la superficie de compatibilidad lo reporta con el
                // error dentro; el resto de la aplicación (T0, perfiles,
                // supervisor) queda INTACTO.
                #[cfg(not(feature = "experimental-ipc"))]
                if let Err(error) = engines::manifest::validate_builtins() {
                    eprintln!(
                        "[forjalai] manifiestos de motor inválidos: {error} — la compatibilidad de paquetes no se evaluará hasta corregirlos."
                    );
                }
                // T1.3 — Catálogo remoto de motores (últimas releases
                // consultadas por motor). T16 — También en disco: cada
                // conexión a Internet tiene 60 consultas por hora.
                app.manage(engines::catalog::CatalogCache::kept_in(
                    app.path()
                        .app_local_data_dir()?
                        .join(engines::catalog_store::FOLDER),
                ));
                // T1.5B — Plaza compartida de operaciones de motor: UNA sola
                // operación a la vez —instalación (T1.5A) o preparación
                // (T1.5B)—: la segunda concurrente se rechaza con su código
                // estable (`installInProgress`/`operationInProgress`)
                // describiendo al ocupante. Compartida por los dos managers.
                let engine_operation_gate = std::sync::Arc::new(engines::operation::OperationGate::new());
                // T1.5A (corrección) — Gestor de la instalación de motor en
                // curso: una sola instalación a la vez (`installInProgress`),
                // estado recuperable en el remontaje de la interfaz
                // (`engine_install_status`) y token de cancelación
                // (`engine_install_cancel`). Instancia única por app.
                app.manage(engines::install::InstallManager::new(std::sync::Arc::clone(
                    &engine_operation_gate,
                )));
                // T1.5B — Gestor de la preparación del entorno Python en
                // curso: una sola preparación a la vez
                // (`operationInProgress`), estado recuperable en el remontaje
                // (`engine_prepare_status`) y token de cancelación
                // (`engine_prepare_cancel`). Instancia única por app.
                app.manage(engines::prepare::PrepareManager::new(std::sync::Arc::clone(
                    &engine_operation_gate,
                )));
                // T1.7B-1 — Gestor de la descarga de modelos de Strata: UNA
                // sola descarga a la vez (misma plaza compartida que
                // instalación y preparación: la segunda concurrente se
                // rechaza describiendo al ocupante), estado recuperable en el
                // remontaje (`strata_model_download_status`) y token de
                // cancelación (`strata_model_download_cancel`).
                app.manage(engines::strata_download::StrataDownloadManager::new(
                    std::sync::Arc::clone(&engine_operation_gate),
                ));
                // T2 (fase 2) — Gestor de la descarga de modelos de Basalt:
                // una sola a la vez, en la MISMA plaza compartida de
                // operaciones de motor (instalación, preparación y descarga
                // de Strata la ocupan igual), estado recuperable y cancelación.
                app.manage(engines::basalt_model_download::BasaltModelDownloadManager::new(
                    std::sync::Arc::clone(&engine_operation_gate),
                ));
                // T5 (fase 4) — Último resultado y recorrido «Instalar y
                // empezar» abierto: con los dos gestores de arriba, lo que la
                // interfaz necesita para reengancharse desde cualquier página.
                app.manage(engines::model_downloads::ModelDownloadsState::default());
                // CORRECCIÓN 2 T1.7B — la plaza compartida de operaciones de
                // motor también como estado gestionado: el comando de
                // reescritura de tarjetas (`strata_model_cards`) la adquiere
                // directamente (no es una descarga: no pasa por el manager de
                // descargas).
                app.manage(std::sync::Arc::clone(&engine_operation_gate));
                app.manage(app_update::Updates::new(
                    &app.path().app_local_data_dir()?,
                    &app.package_info().version.to_string(),
                    std::sync::Arc::clone(&engine_operation_gate),
                ));
                // T1.5A (corrección) — Limpieza de ARRANQUE: los restos de
                // ejecuciones anteriores dentro de `engines/.staging/` y
                // `engines/.trash/` se retiran solo dentro de esas dos
                // carpetas, sin seguir nunca enlaces/puntos de reanálisis.
                // Un fallo se declara por stderr; la app sigue arrancando
                // (mismo patrón que la validación de manifiestos).
                if let Some(root) = engines::install::app_installation_root(app.handle()) {
                    let report = engines::install::cleanup_startup_leftovers(&root);
                    for warning in &report.warnings {
                        eprintln!(
                            "[forjalai] limpieza de arranque de instalaciones: {warning}"
                        );
                    }
                }
                // T5 (fase 2) — Misma limpieza para la papelera propia de los
                // modelos (`models/.trash/`): lo que un borrado o una
                // actualización no pudo retirar en su momento. Solo dentro de
                // esa carpeta y sin seguir enlaces.
                if let Ok(paths) = engines::basalt_model_download::app_model_paths(app.handle()) {
                    for problem in engines::model_inventory::cleanup_trash(&paths) {
                        eprintln!("[forjalai] limpieza de la papelera de modelos: {problem}");
                    }
                }
                // T1.4B — Caché en memoria del sondeo de hechos del sistema
                // (último sondeo + marca de tiempo). Bajo demanda: sin
                // bucles ni sondeo periódico (Fase 2.3). Vive solo durante
                // la ejecución de la app.
                app.manage(system::cache::SystemFactsCache::new());
                app.manage(engines::free_memory::CardBaseline::default());
                // T6 — Datos en vivo de Sistema › Ahora: vacío hasta que la
                // pantalla pregunta y otra vez al salir de ella.
                app.manage(system::live::SystemLive::default());
                // Fase 2.1E.2A: una única instancia del supervisor vive en el
                // estado gestionado de Tauri, compartida como `Arc` con los
                // comandos IPC. Su `Drop` termina cualquier proceso gestionado al
                // cerrar la app (Job Object `KILL_ON_JOB_CLOSE`). Desde 2.1E.2B
                // los comandos `supervisor_start/stop/restart` lo usan; sigue con
                // la configuración por defecto (arranque en reposo).
                app.manage(std::sync::Arc::new(processes::Supervisor::new(
                    processes::SupervisorConfig::default(),
                )));
                // Fase 2.1E.3B.3: el manager de inferencias sostiene la única
                // inferencia activa y responde a la cancelación. Vive como `Arc`
                // para que la tarea del worker pueda desmontarse a sí misma.
                // T0.I6: la ruta protegida reutiliza esta MISMA instancia
                // (no crea un gestor paralelo).
                let inference_manager =
                    std::sync::Arc::new(engines::chat_ipc::InferenceManager::new());
                app.manage(std::sync::Arc::clone(&inference_manager));
                // Fase 2.1E.3B.6.2: una única instancia del almacén de
                // conversaciones, abierta sobre `<app-data>/conversations.sqlite3`
                // (la ruta la fija el backend; el frontend nunca elige rutas).
                // Un fallo de apertura NO detiene la app: queda declarado en el
                // estado y los comandos `storage_*` lo reportan con su código
                // estable; la inferencia y el supervisor siguen intactos.
                // T0.I6: la ruta protegida reutiliza esta MISMA base
                // (esquema y datos anteriores respetados; exclusividad real
                // entre procesos la impone `storage::lock` al abrirla).
                let conversation_db_path = app_data.join(storage::DB_FILE_NAME);
                let conversation_store =
                    std::sync::Arc::new(storage::StorageState::open(&conversation_db_path));
                app.manage(std::sync::Arc::clone(&conversation_store));
                // T12 — Lo que el modelo ya ha leído de cada conversación, en el disco.
                app.manage(protected::disk_memory::start(app, &conversation_store)?);
                // T8 (fase 2) — El proyecto abierto en Programar.
                app.manage(std::sync::Arc::new(projects::open::Projects::default()));
                // T10 (fase 2) — Dónde nacen los proyectos nuevos.
                app.manage(std::sync::Arc::new(protected::projects::Birthplace::new(
                    app_data.join("new-projects.json"),
                )));
                // T8 (fase 3) — Lo que decide el usuario sobre los cambios que
                // propone el modelo, y las copias de lo que había antes.
                app.manage(std::sync::Arc::new(protected::changes::Desk::new(
                    projects::copies::Copies::new(app_data.join("file-copies")),
                )));
                // T10 (fase 1) — Node o Python, mientras se bajan para ejecutar.
                app.manage(std::sync::Arc::new(protected::runs::Shop::default()));
                // T10 (fase 2) — Lo que se está resumiendo a petición del usuario.
                app.manage(std::sync::Arc::new(
                    protected::compaction::Compacting::default(),
                ));
                // T10 (fase 2) — Los paquetes de un proyecto, camino de su carpeta.
                app.manage(std::sync::Arc::new(
                    protected::packages::Courier::default(),
                ));
                // T9 (fase 1) — Las habilidades que guarda ForJalAI.
                app.manage(std::sync::Arc::new(protected::skills::Workshop::new(
                    app_data.join("skills"),
                )));
                // Aplicaciones de este equipo (T9, fase 2): sus fichas y sus claves,
                // junto a los perfiles; los programas, con los motores. No arranca
                // ninguna hasta que se use.
                if let Some(homes) = protected::apps::homes(app.handle()) {
                    // Lo que dejara a medias un ForJalAI que se cerró mientras el modelo
                    // ejecutaba algo.
                    runs::sweep(&homes);
                    app.manage(std::sync::Arc::new(protected::apps::Apps::new(
                        app_data.join("apps"),
                        homes.clone(),
                    )));
                    // T13 — Los archivos adjuntos. Los abre este mismo programa, en otro
                    // proceso y encerrado.
                    let reader = documents::client::Reader::new(&homes)?;
                    reader.tidy();
                    let attachments =
                        std::sync::Arc::new(protected::documents::Attachments::new(reader, &app_data));
                    let (sweeping, storage) = (
                        std::sync::Arc::clone(&attachments),
                        std::sync::Arc::clone(&conversation_store),
                    );
                    std::thread::spawn(move || sweeping.sweep(&storage));
                    app.manage(attachments);
                }
                // T0.I6-C — Ruta protegida oficial: es el comportamiento
                // PREDDETERMINADO de la compilación normal. El modo se
                // resolvió UNA sola vez al inicio de `run()` (inmutable
                // durante la ejecución del proceso) y es la fuente única de
                // verdad que bloquea los comandos heredados incompatibles
                // cuando está activo. Con la reversión explícita
                // (`LAWA_PROTECTED_WORKSPACE=0`) el modo queda INACTIVO y
                // la ruta es inerte: sin autoridad, sin recuperación, sin
                // efectos — el comportamiento anterior de compatibilidad y
                // diagnóstico queda INTACTO.
                let protected_runtime = std::sync::Arc::new(protected::ProtectedWorkspace::new(
                    protected_enabled,
                    std::sync::Arc::clone(&inference_manager),
                    std::sync::Arc::clone(&conversation_store),
                    conversation_db_path,
                ));
                if protected_enabled {
                    // Cableado fail-closed del ciclo de vida de la ventana de
                    // producción (destrucción → invalidación terminal). Un
                    // fallo de cableado aborta el arranque: sin política de
                    // ventana efectiva no hay ruta que declarar viva.
                    protected::wire_production_window(app, &protected_runtime)?;
                    if let Some(window) = app.get_webview_window(protected::PRODUCTION_WINDOW_LABEL)
                    {
                        closing::watch_window(&window);
                    }
                    // T0.I6-B — el vigilante rige las cargas de página del
                    // documento de producción (hook global
                    // `Builder::on_page_load`, registrado SOLO con el modo
                    // activo): la URL legítima la fija el cableado desde la
                    // configuración de la app (precede a todo evento de
                    // carga por el orden verificado de tauri: la ventana de
                    // configuración y este `setup` corren en el hilo del
                    // event loop antes de despachar eventos de WebView2) y
                    // el runtime se enlaza para la invalidación terminal
                    // ante recarga/sustitución del documento.
                    setup_document_watcher.configure(protected::legitimate_document_url(app));
                    setup_document_watcher.link(&protected_runtime);
                }
                protected::set_protected_mode(protected_enabled);
                app.manage(protected_runtime);
            }
            // T0.I3.3/T0.I3.3-A/T0.I3.3-B: ruta experimental de IPC real
            // (feature `experimental-ipc`, desactivada por defecto). Crea la
            // ventana experimental con el ciclo de vida cableado (navegación,
            // carga de página y destrucción) sobre una autoridad propia, un
            // manager exclusivo de la ruta y una base SQLite temporal
            // EXCLUSIVA por instancia (sin eliminaciones de directorios
            // ajenos). En esta compilación NO existe inicialización de
            // producción (el bloque anterior no compila) y la propia ruta lo
            // verifica fail-closed: si encontrara estado de producción en el
            // estado gestionado, abortaría el arranque. La ventana de
            // producción tampoco se crea: `build.rs` vacía `app.windows` en
            // la configuración empotrada cuando la feature está activa.
            #[cfg(feature = "experimental-ipc")]
            experimental::setup_experimental(app)?;
            Ok(())
        })
        // T0.I3.3-B — Registro EXCLUSIVO de comandos según la feature:
        //
        // - Compilación NORMAL: únicamente los comandos de producción (la
        //   superficie IPC de producción no cambia).
        // - Compilación EXPERIMENTAL: únicamente los comandos
        //   `experimental_*`. Los comandos de producción NO se registran:
        //   Tauri rechaza con «Command … not found» cualquier invocación a un
        //   comando no registrado (verificado en tauri 2.12.7
        //   `src/webview/mod.rs::on_message`: `run_invoke_handler` sin
        //   manejador ⇒ `resolver.reject`), desde cualquier ventana —incluida
        //   la consola de DevTools de la experimental—. Las funciones de esos
        //   comandos siguen compiladas (sus cuerpos mantienen referenciados
        //   los tipos compartidos y las pruebas de sus módulos), pero con
        //   `allow(dead_code)` activada solo por la feature declaran su
        //   exclusión deliberada del registro.
        .invoke_handler(tauri::generate_handler![
            #[cfg(not(feature = "experimental-ipc"))]
            engines::engine_check,
            // T1.1 — Núcleo del gestor modular de motores: lectura del
            // registro de motores (solo lectura; la interfaz solo anuncia
            // como disponibles los motores con integración funcional).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::registry::engines_list,
            // T1.2 — Descubrimiento de solo lectura de instalaciones locales
            // existentes (perfiles, directorios conocidos, PATH y carpetas
            // elegidas en el diálogo seguro). No inicia, detiene ni adopta
            // procesos detectados; los problemas parciales viajan dentro del
            // informe, nunca como rechazo.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::discovery::engine_installations_scan,
            // T1.3 — Catálogo dinámico remoto de motores: consulta de solo
            // lectura de las releases publicadas en la fuente oficial
            // (GitHub API). Con caché en memoria y límite de peticiones; no
            // descarga paquetes ni ejecuta nada.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::catalog::engine_catalog_get,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::catalog::engine_catalog_refresh,
            // T1.4A — Compatibilidad del catálogo conservado de un motor con
            // este equipo: manifiesto incorporado + hechos del sistema
            // (sondeo real bajo demanda desde T1.4B) + assets del catálogo
            // (T1.3). Solo lectura y SIN red: evalúa lo conservado.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::requirements::engine_compatibility,
            // T1.4C — Comprobación de dependencias de instalaciones
            // existentes: solo lectura de archivos y del entorno de cada
            // carpeta (venv, requisitos fijados, bibliotecas). No se ejecuta
            // ningún programa.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::dependencies::engine_installation_dependencies,
            // T1.5A — Instalación y desinstalación de paquetes oficiales de
            // motor: descarga verificada (SHA-256) + extracción segura +
            // recibo + rename atómico en la carpeta de datos local de la app.
            // La interfaz solo envía `engineId` + `version` (instalar) o el
            // identificador de instalación (desinstalar). NUNCA se ejecuta
            // nada: ni el motor, ni Python, ni pip. T1.5A (corrección):
            // progreso por canal (≤4/s), cancelación colaborativa, una sola
            // instalación a la vez, estado recuperable y desinstalación
            // segura (uso + papelera + sin seguir enlaces).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::install::engine_install,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::install::engine_install_cancel,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::install::engine_install_status,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::install::engine_uninstall,
            // T11: si el motor instalado aprovecha la tarjeta de este equipo.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::card_fit::engine_card_fit,
            // T1.5B — Preparación del entorno Python de las instalaciones
            // hechas por la app: crea la .venv con el Python base detectado
            // del equipo e instala requirements.txt, ejecutando SIEMPRE por
            // la capa de procesos (Job Object kill-on-close, sin shell,
            // plazos acotados, cancelación colaborativa). La interfaz solo
            // envía el identificador de instalación. Verificación final:
            // repetición de la comprobación de dependencias de T1.4C +
            // `pip check`; solo si todo pasa, «Lista para usarse».
            #[cfg(not(feature = "experimental-ipc"))]
            engines::prepare::engine_prepare,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::prepare::engine_prepare_cancel,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::prepare::engine_prepare_status,
            // T1.7B-1 — Strata: catálogo documentado de modelos con encaje
            // puro frente a los hechos del equipo, escaneo de SOLO LECTURA
            // de modelos ya presentes y descarga vía `strata install`
            // (comando verificado en el código instalado; ejecución por la
            // capa de procesos, confirmación explícita por contrato y plaza
            // compartida de operaciones de motor). La descarga NUNCA borra
            // modelos ajenos.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_models::strata_models_scan,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_models::strata_model_catalog,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_download::strata_model_download,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_download::strata_model_cards,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_download::strata_model_download_cancel,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_download::strata_model_download_status,
            // T2 (fase 2) — Basalt: descarga de paquetes `.basalt` desde su
            // fuente oficial (la interfaz solo envía el nombre del paquete),
            // con cancelación, estado para el remontaje y descarte de lo
            // descargado a medias (solo su carpeta `.partial/<paquete>/`).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::basalt_model_download::basalt_model_download,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::basalt_model_download::basalt_model_download_cancel,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::basalt_model_download::basalt_model_download_status,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::basalt_model_download::basalt_model_download_discard,
            // T2 (fase 3) — Recomendador de UN motor + UN modelo (solo
            // lectura: hechos del equipo, manifiestos, modelos presentes e
            // instalaciones de la app; no descarga ni ejecuta nada).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::recommender::model_recommend,
            // T5 (fases 1 y 2) — Model Studio: inventario de solo lectura,
            // carpetas recordadas y «quitar de la lista» (solo cambian la
            // lista), borrar SOLO lo descargado por la app (la interfaz envía
            // el nombre del paquete, nunca una ruta) y actualizar a la versión
            // publicada.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_inventory::model_inventory,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_inventory::model_folders_list,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_inventory::model_folders_add,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_inventory::model_folders_remove,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_inventory::model_set_hidden,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_inventory::model_delete,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_inventory::model_update,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_catalog::model_catalog,
            // T5 (fase 4) — Estado global de las descargas y del recorrido
            // «Instalar y empezar» (en memoria; ninguno cancela nada).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_downloads::model_downloads_status,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_downloads::model_downloads_dismiss,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_downloads::model_downloads_pending,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_downloads::install_flow_set,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::model_downloads::install_flow_clear,
            // T1.7B-2 — Strata: arranque gestionado del servicio (`strata
            // serve` en primer plano bajo el supervisor existente), estado
            // con evidencia de ciclo de vida y frase llana del fallo, y
            // comandos mínimos de perfiles (crear nunca sobrescribe, listar,
            // borrar). La parada de la ejecución gestionada es
            // `supervisor_stop` existente (idempotente; decisión 73).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_service::strata_profiles_create,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_service::strata_profiles_list,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_service::strata_profiles_delete,
            // T6 — Editor de perfiles también para Strata: guardar cambios y
            // comprobar sus archivos (solo lectura).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_service::strata_profiles_update,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_service::strata_profile_check,
            // Ajustes finos que admite un modelo de Basalt (solo lectura).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::tuning::basalt_tuning_options,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_serve::strata_service_start,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::strata_serve::strata_service_status,
            // T7 (2a) — llama.cpp: perfiles, comprobación de sus archivos (solo
            // lectura) y arranque. Se para con `supervisor_stop`.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::llama_profiles_list,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::llama_profiles_create,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::llama_profiles_update,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::llama_profiles_delete,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::llama_profile_check,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::llama_service_start,
            engines::llama::vision::llama_vision_profiles,
            // T16 — Qué versión de llama.cpp usa cada modelo.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::versions::llama_versions,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::versions::llama_version_choose,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::llama::versions::llama_version_seen,
            // T1.6 — Configuración guiada del motor instalado al chat:
            // descubrimiento de modelos de solo lectura (mismo ámbito y
            // límites que T1.2), propuesta de configuración con explicación
            // y certeza por valor (solo opciones documentadas por el motor)
            // y creación de un perfil NUEVO con nombre único (nunca
            // sobrescribe). El arranque en sí usa los comandos del supervisor
            // existentes (`supervisor_start`).
            #[cfg(not(feature = "experimental-ipc"))]
            engines::guided::guided_models_scan,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::guided::guided_setup_suggest,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::guided::guided_setup_confirm,
            // T1.4B — Hechos del sistema de este equipo sonreados bajo
            // demanda (SO, CPU, RAM, disco y GPUs NVIDIA vía NVML de carga
            // dinámica). Solo lectura, sin red; el frontend solo envía el
            // booleano `refresh`.
            #[cfg(not(feature = "experimental-ipc"))]
            system::ipc::system_facts_get,
            // T6 — Sistema: datos en vivo (solo lectura, sin hilos propios;
            // `stop` suelta lo abierto) e informe para soporte (texto que la
            // pantalla enseña antes de copiar; sin conversaciones).
            #[cfg(not(feature = "experimental-ipc"))]
            system::live::system_live_get,
            #[cfg(not(feature = "experimental-ipc"))]
            system::live::system_live_stop,
            #[cfg(not(feature = "experimental-ipc"))]
            system::report::support_report_get,
            // T12 — «Hacer sitio»: qué programas ocupan más memoria, y pedir a uno
            // que se cierre como al pulsar su X. Nada de Windows ni servicios.
            #[cfg(not(feature = "experimental-ipc"))]
            system::room::room_programs,
            #[cfg(not(feature = "experimental-ipc"))]
            system::room::room_close,
            // T6 (fase 4) — Rendimiento: informe de solo lectura y CSV (la
            // ruta sale del diálogo nativo que abre Rust, sin permisos nuevos).
            #[cfg(not(feature = "experimental-ipc"))]
            performance::performance_report,
            #[cfg(not(feature = "experimental-ipc"))]
            performance::performance_export_csv,
            #[cfg(not(feature = "experimental-ipc"))]
            project_links::project_page_open,
            // T16 — Por qué se cerró la vez anterior, y volver a abrirla.
            #[cfg(not(feature = "experimental-ipc"))]
            closing::closing_last,
            #[cfg(not(feature = "experimental-ipc"))]
            closing::closing_screen_failed,
            #[cfg(not(feature = "experimental-ipc"))]
            closing::app_reopen,
            // T16 — Versiones nuevas de ForJalAI.
            #[cfg(not(feature = "experimental-ipc"))]
            app_update::app_update_get,
            #[cfg(not(feature = "experimental-ipc"))]
            app_update::app_update_check,
            #[cfg(not(feature = "experimental-ipc"))]
            app_update::app_update_install,
            #[cfg(not(feature = "experimental-ipc"))]
            app_update::app_update_cancel,
            // T7 (fase 3) — Prueba de velocidad y comparación de dos repartos.
            // Arranca un motor por el supervisor y lo para al terminar.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::speed_test_start,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::speed_test_status,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::speed_test_cancel,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::speed_test_results,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::speed_test_delete,
            // T12 — Afinar un perfil para este equipo. Se sigue y se cancela con
            // los dos comandos de la prueba. Solo `keep` y `undo` cambian el perfil.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::tune_up::tune_up_start,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::tune_up::tune_ups,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::tune_up::tune_up_keep,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::speed_test::tune_up::tune_up_undo,
            // T7 (fase 3b) — Reparto propuesto: ejecuta la herramienta de
            // cálculo del motor, sin cargar el modelo. No guarda nada.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::split_proposal::llama_split_propose,
            // T8 (fase 2) — El mayor contexto que cabe, para programar.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::split_proposal::llama_context_propose,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_list,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_unreadable,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_get,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_create,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_update,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_duplicate,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_delete,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::profiles_validate,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::paths_check,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::ipc::python_detect,
            #[cfg(not(feature = "experimental-ipc"))]
            processes::ipc::supervisor_status,
            // Fase 2.1E.2B: control real del motor gestionado (arrancar/detener/
            // reiniciar) siempre a partir de un perfil guardado; el frontend no
            // envía nunca comandos ni rutas.
            #[cfg(not(feature = "experimental-ipc"))]
            processes::ipc::supervisor_start,
            #[cfg(not(feature = "experimental-ipc"))]
            processes::ipc::supervisor_stop,
            #[cfg(not(feature = "experimental-ipc"))]
            processes::ipc::supervisor_restart,
            #[cfg(not(feature = "experimental-ipc"))]
            processes::ipc::managed_service_status,
            // T1.6 — Diagnóstico de la ejecución gestionada en curso o de la
            // última terminada, derivado del motor de diagnóstico existente
            // sobre los registros reales del buffer. Solo lectura: lo consume
            // la configuración guiada para explicar un arranque fallido.
            #[cfg(not(feature = "experimental-ipc"))]
            processes::ipc::managed_run_diagnostics,
            // T1.7B — Últimas líneas REALES (saneadas y redactadas) del
            // registro de la ejecución gestionada: el modo avanzado del fallo
            // de arranque enseña lo que el motor dijo de veras. Solo lectura.
            #[cfg(not(feature = "experimental-ipc"))]
            processes::ipc::managed_run_logs,
            // Fase 2.1E.3B.3: inferencia streaming y cancelación contra el
            // servicio gestionado. El frontend no envía destino alguno: el
            // backend resuelve el puerto desde el supervisor verificado.
            #[cfg(not(feature = "experimental-ipc"))]
            engines::chat_ipc::basalt_chat_send,
            #[cfg(not(feature = "experimental-ipc"))]
            engines::chat_ipc::basalt_chat_cancel,
            // Fase 2.1E.3B.6.2: persistencia de conversaciones por IPC. El
            // frontend no envía rutas, SQL ni identificadores de orden: el
            // backend fija la ubicación y el store asigna el `seq`.
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_status,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_conversations_list,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_conversation_get,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_conversation_create,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_conversation_rename,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_conversation_delete,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_message_append,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_message_progress,
            #[cfg(not(feature = "experimental-ipc"))]
            storage::ipc::storage_message_finish,
            // T0.I6 — Ruta protegida oficial (solo compilación normal):
            // conversaciones y turnos sobre los componentes COMPARTIDOS de
            // producción (autoridad + gateway + persister + recuperación +
            // destino resuelto desde el backend). Procedencia de ventana
            // verificada (la ventana de producción) y modo protegido exigido.
            // La credencial de sesión nunca viaja por IPC y los eventos se
            // entregan por `tauri::ipc::Channel` al consumidor de cada turno
            // (sin canal global ni ACL nueva). Con la ruta inactiva (reversión
            // explícita temporal, T0.I6-C) se rechazan con
            // `protectedModeInactive`.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_status,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversation_create,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversations_list,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversation_rename,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversation_instructions,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversation_export,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversation_show_version,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversation_delete,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_conversation_get,
            // T8 (fase 2) — Programar: proyectos (solo leen; la ruta sale de la
            // ventana de Windows que abre Rust) y sus conversaciones.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::projects_list,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_choose,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_open,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_close,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_tree,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_show,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_hidden_count,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_conversations_list,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_conversation_create,
            // T8 (fase 3) — Lo único que escribe en un proyecto, siempre desde
            // un clic. La interfaz nombra el cambio; ni ruta ni contenido salen
            // de ella.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::changes::changes_check,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::changes::change_apply,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::changes::change_reject,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::changes::change_undo,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::changes::change_save_copy,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::changes::project_unpack,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_unlist,
            // T10 (fase 1) — Un proyecto nuevo, y lo que puede hacer el modelo en uno sin
            // preguntar: escribir sus cambios y ejecutar en una copia.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_create,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::projects::project_birthplace,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::runs::project_abilities,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::runs::project_ability_set,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::runs::project_language,
            // T10 (fase 2) — Resumir una conversación.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::compaction::conversation_compact,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::compaction::conversation_compact_stop,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::compaction::conversation_summary_remove,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::disk_memory::disk_memory_status,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::disk_memory::disk_memory_limit,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::disk_memory::disk_memory_clear,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::disk_memory::conversation_opened,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::disk_memory::conversation_memory,
            // T13 — Los archivos adjuntos.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::documents::attachment_read,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::documents::attachment_image,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::documents::attachment_picture,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::documents::attachment_progress,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::documents::attachment_stop,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::documents::attachment_drop,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::documents::attachment_text,
            // T10 (fase 2) — Los paquetes de npm de un proyecto.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::packages::project_packages,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::packages::project_packages_do,
            // T9 (fase 1) — Habilidades. Nada de lo que traen se ejecuta; la ruta sale
            // de la ventana de Windows, de dos carpetas fijas o de su ficha.
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skills_list,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skills_look,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_preview,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_add,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_write,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_view,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::project_skill_view,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_compare,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_settle,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_remove,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skills_here,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::skills::skill_switch,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::apps_list,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::apps_switch_all,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_read,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_write,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_about,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_add,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_install,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_install_cancel,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_change,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_key,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_folder_add,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_folder_set,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_open,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_stop,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_choose,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_remove,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_log,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_sizes,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::apps_here,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_switch,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::apps::app_permit,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_turn_begin,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_turn_confirm,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_turn_abandon,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_turn_reconcile,
            #[cfg(not(feature = "experimental-ipc"))]
            protected::ipc::protected_turn_cancel,
            // T0.I3.3: ruta experimental de IPC real (feature
            // `experimental-ipc`, desactivada por defecto). En la compilación
            // experimental estos son los ÚNICOS comandos registrados. La
            // credencial de sesión nunca viaja por IPC y los eventos se
            // entregan por `tauri::ipc::Channel` al consumidor de cada turno
            // (sin canal global ni ACL nueva).
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_status,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_conversation_create,
            // T0.I5: gestión completa de conversaciones persistentes (listado,
            // renombrado y borrado protegidos por la autoridad interna).
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_conversations_list,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_conversation_rename,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_conversation_delete,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_conversation_get,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_turn_begin,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_turn_confirm,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_turn_abandon,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_turn_reconcile,
            #[cfg(feature = "experimental-ipc")]
            experimental::ipc::experimental_turn_cancel,
        ]);

    // T0.I6-B — Hook global de carga de página (solo compilación normal):
    // observa las cargas de página de la ventana de producción —el hook de
    // alcance de app de tauri 2.12.7 se aplica a TODOS los webviews creados,
    // incluida la ventana de configuración, y en WebView2 se cablea a
    // `ContentLoading`/`NavigationCompleted`, que se disparan en toda
    // navegación incluida la recarga (verificado en la pila instalada)— y,
    // a través del vigilante, invalida terminalmente la autoridad ante toda
    // carga posterior a la generación inicial legítima. Desde T0.I6-C la
    // ruta protegida es el comportamiento PREDDETERMINADO: con la selección
    // resuelta en `run()` el hook se registra por defecto; solo la reversión
    // explícita (`LAWA_PROTECTED_WORKSPACE=0`) deja de registrarlo y el
    // comportamiento anterior queda INTACTO.
    #[cfg(not(feature = "experimental-ipc"))]
    let builder = if protected_enabled {
        let watcher = std::sync::Arc::clone(&document_watcher);
        builder.on_page_load(move |webview, payload| {
            // La etiqueta identifica la INSTANCIA de ventana; la identidad de
            // generación la aporta la secuencia de eventos del vigilante (no
            // se confunden: ver el cabecero del módulo protegido).
            if webview.label() == protected::PRODUCTION_WINDOW_LABEL {
                watcher.on_page_load(
                    payload.url(),
                    matches!(payload.event(), tauri::webview::PageLoadEvent::Finished),
                );
            }
        })
    } else {
        builder
    };

    // T0.I3.3-B — Guardia de ventanas de la compilación experimental: la
    // única ventana autorizada es la experimental (`experimental`). Cualquier
    // ventana con otra etiqueta —creada por cualquier vía— se cierra al
    // recibir su primer evento (defensa en profundidad junto al vaciado de
    // `app.windows` en `build.rs` y al barrido de `setup_experimental`; la
    // compilación normal no registra este guardia). El error de cierre se
    // ignora: una ventana ya destruida no vuelve a crear efectos, y el
    // barrido de arranque cubre el caso real (ventanas de configuración).
    // Sombreado (no `mut`): la compilación normal no tiene esta instrucción
    // y un `let mut` avisaría `unused_mut` en ella.
    #[cfg(feature = "experimental-ipc")]
    let builder = builder.on_window_event(|window, _event| {
        if !experimental::is_authorized_window_label(window.label()) {
            let _ = window.close();
        }
    });

    // T12 — Minimizada, WebView2 suelta memoria.
    #[cfg(not(feature = "experimental-ipc"))]
    let builder = builder.on_window_event(webview_memory::follow);
    // T12 — Y al cerrar, lo leído de la última conversación se guarda.
    #[cfg(not(feature = "experimental-ipc"))]
    let builder = builder.on_window_event(protected::disk_memory::on_close);

    builder
        .build(context)
        .expect("error while running tauri application")
        .run(|_, event| {
            // T16 — Se cierra bien: no habrá nada que contar.
            if matches!(event, tauri::RunEvent::Exit) {
                closing::ended();
            }
        });
}
