//! Detección y configuración de motores de inferencia locales (Fases 2.0 y 2.1).
//!
//! Arquitectura del módulo, en capas descendentes:
//! - [`types`]: tipos del dominio compartidos con el frontend.
//! - [`error`]: errores del dominio con mensajes legibles en español.
//! - [`http`]: cliente HTTP restringido al loopback IPv4 (127.0.0.1).
//! - [`basalt`]: adaptador del motor Basalt (solo lectura).
//! - [`chat`]: cliente HTTP de inferencia (`POST /v1/chat/completions`)
//!   contra el motor gestionado (Fase 2.1E.3B.1; streaming SSE en 2.1E.3B.2).
//! - [`chat_ipc`]: conector IPC — comandos `basalt_chat_send`/`basalt_chat_cancel`,
//!   eventos incrementales ordenados y cancelación rápida sobre [`chat`] y el
//!   supervisor gestionado (Fase 2.1E.3B.3).
//! - [`context_window`] (T8): qué parte de una conversación viaja al modelo
//!   cuando ya no cabe entera en su contexto.
//! - [`sse`]: parser SSE incremental y puro sobre el que trabaja el modo
//!   streaming de [`chat`] (Fase 2.1E.3B.2), sin conocer HTTP ni el motor.
//! - [`config`]: perfil de arranque tipado, validación y argumentos.
//! - [`store`]: persistencia local y segura de perfiles (JSON versionado).
//! - [`probe`]: sonda de disponibilidad síncrona para el supervisor
//!   (Fase 2.1E.2B), con la misma política de red que [`http`].
//! - [`ipc`]: comandos IPC de perfiles (Fase 2.1E.1), sobre el store ya
//!   montado en el app-data de Tauri.
//! - [`registry`] (T1.1): núcleo del gestor modular de motores — registro
//!   tipado de definiciones ([`registry::EngineDefinition`]), modelo de
//!   dominio (instalaciones, artefactos de modelo) y comando `engines_list`.
//! - [`discovery`] (T1.2): descubrimiento de solo lectura de instalaciones
//!   locales existentes (perfiles, directorios conocidos, PATH y carpetas
//!   del usuario) sobre el contrato [`registry::EngineInstallation`], con
//!   comando `engine_installations_scan`.
//! - [`catalog`] (T1.3): catálogo dinámico remoto de motores —consulta de solo
//!   lectura de las releases publicadas en la fuente oficial de cada motor
//!   (GitHub API, HTTPS con destino autorizado)— sobre el registro de T1.1,
//!   con caché en memoria, límite de peticiones y comandos
//!   `engine_catalog_get`/`engine_catalog_refresh`. Informa: no descarga, no
//!   instala ni ejecuta nada.
//! - [`manifest`] (T1.4A): manifiestos de motor declarativos y versionados
//!   (`src-tauri/manifests/<engine-id>.json`, incrustados con `include_str!`):
//!   qué paquete de una release sirve para este equipo y qué requisitos debe
//!   cumplir, con evidencia por cifra. Carga + validación fail-closed en el
//!   arranque y en las pruebas. No duplica la fuente `EngineSource` de T1.3.
//! - [`system_facts`] (T1.4A + T1.4B): contrato de datos de los hechos del
//!   sistema. La fuente de compilación (T1.4A) los da sin dependencias
//!   nuevas (SO, arquitectura, extensiones de CPU vía
//!   `std::is_x86_feature_detected!`); la fuente del sondeo bajo demanda
//!   (T1.4B) los completa desde [`crate::system`] (sysinfo + NVML dinámico).
//!   Lo que ninguna fuente puede afirmar queda `Unknown` declarado.
//! - [`requirements`] (T1.4A + ejes T1.4B): evaluador PURO de compatibilidad
//!   —manifiesto + hechos del sistema (sonreados bajo demanda) + assets de
//!   una release del catálogo (T1.3) → paquete recomendado + estado de cada
//!   requisito + DOS ejes por paquete (`hardware`/`dependencies`)— y comando
//!   IPC `engine_compatibility` (solo lectura, sin red: evalúa el catálogo
//!   conservado).
//! - [`dependencies`] (T1.4C): comprobación de dependencias de runtime —
//!   dos niveles (equipo e instalación) con hechos de ARCHIVOS reales
//!   (Python base, venv, requisitos fijados, bibliotecas compartidas);
//!   estados `satisfied`/`provisionable`/`missing`/`unknown` y comando
//!   `engine_installation_dependencies` (solo lectura, SIN ejecutar
//!   programas). El módulo [`scope`] comparte la política de ámbito
//!   endurecido con [`discovery`].
//! - [`download`] (T1.5A): transporte de descarga de paquetes —HTTPS contra
//!   `github.com` con destino autorizado, redirecciones acotadas y
//!   verificadas, tope de tamaño y verificación SHA-256 EN STREAMING contra
//!   el digest del catálogo. Separado del cliente de loopback y del cliente
//!   del catálogo (mismo patrón: trait + transporte real + doble de
//!   pruebas). Nunca ejecuta nada descargado.
//! - [`install`] (T1.5A): instalación y desinstalación de paquetes oficiales
//!   —descarga del paquete recomendado (solo si su estado global es
//!   `compatible` y la fuente publica digest), verificación SHA-256,
//!   extracción segura en preparación + paso atómico al destino final
//!   (`app_local_data_dir()/engines/<motor>/<versión>/`), recibo de
//!   instalación (aparición en «Instalaciones locales») y desinstalación
//!   limpia (solo de instalaciones hechas por la app). La instalación no
//!   ejecuta ningún programa; única excepción (T1.7A, Strata): la
//!   verificación post-extracción del canal firmado con el runtime incluido
//!   del Terminal (comando documentado por la capa de procesos). Comandos
//!   IPC `engine_install`/`engine_uninstall`.
//! - [`prepare`] (T1.5B): preparación del entorno Python de las instalaciones
//!   hechas por la app —crear la `.venv` con el Python base detectado del
//!   equipo e instalar `requirements.txt`— ejecutando SIEMPRE por la capa de
//!   procesos (`processes::task`: Job Object kill-on-close, captura, sin
//!   shell, plazos acotados, inactividad y cancelación colaborativa). Es la
//!   primera capa que ejecuta programas que no son el motor. Comandos IPC
//!   `engine_prepare`/`engine_prepare_cancel`/`engine_prepare_status`; el
//!   flujo continuo de instalación la arranca sola al terminar (fases
//!   `creatingEnvironment`/`installingPackages`/`verifyingEnvironment`).
//! - [`operation`] (T1.5B): exclusión mutua de las operaciones de motor —UNA
//!   sola (instalación o preparación) a la vez, la misma exclusión que T1.5A
//!   fijó para las instalaciones—.
//! - [`guided`] (T1.6): configuración guiada del motor instalado al chat —
//!   núcleo PURO de propuesta de configuración con explicación y certeza por
//!   valor (solo opciones documentadas por el motor), descubrimiento de
//!   SOLO LECTURA de modelos `.basalt` (mismo ámbito y límites que T1.2),
//!   comandos `guided_models_scan`/`guided_setup_suggest`/`guided_setup_confirm`
//!   y creación de un perfil NUEVO con nombre único (nunca sobrescribe).
//! - [`model_families`] (T1.6B): tabla DECLARATIVA embebida y versionada de
//!   paquetes documentados → familia + hechos de memoria por familia (solo
//!   cifras documentadas de la instalación de Basalt 0.7.2, leída de solo
//!   lectura). El reconocimiento es por coincidencia EXACTA del nombre del
//!   archivo; sin coincidencia rige el comportamiento prudente de T1.6.
//! - [`adapter`] (T1.1): frontera mínima entre el gestor genérico y la
//!   implementación específica de cada motor ([`adapter::EngineAdapter`]);
//!   Basalt y Strata (T1.7A) tienen implementación.
//! - [`strata`] (T1.7A): conocimiento verificado del segundo motor funcional
//!   (comandos documentados, runtime incluido, canal de la release, mensajes
//!   llanos por código de salida, marcador de preparación y raíces de
//!   descubrimiento externo). Lo componen [`install`] (verificación
//!   post-extracción), [`prepare`] (preparación del motor), [`discovery`] y
//!   [`adapter`].
//! - [`strata_service`] (T1.7B-1): perfil propio de Strata (`StrataProfile`)
//!   y su almacén propio (`StrataProfileStore`, misma política que
//!   [`store`], directorio separado `strata-profiles/`: cero impacto en los
//!   perfiles de Basalt, sin migraciones). El arranque que lo consume llega
//!   en la fase B2.
//! - [`strata_models`] (T1.7B-1): catálogo DECLARATIVO de los modelos que
//!   `docs/MODELS.md` documenta para Strata (fuente por fila), evaluación
//!   PURA de encaje frente a los hechos del equipo y descubrimiento de
//!   SOLO LECTURA de run configs ya presentes (réplica de
//!   `strata_control/discovery.py`). Comandos `strata_models_scan`/
//!   `strata_model_catalog`. No lanza procesos ni toca la red.
//! - [`strata_download`] (T1.7B-1): descarga de un modelo documentado vía
//!   `strata install` (comando verificado en el código instalado): parser
//!   jsonl PURO e incremental (tolerante a basura y truncamiento), frases
//!   llanas por código de salida verificado, comprobación de espacio previa
//!   sobre la carpeta de datos de Strata y plazas compartidas de operación.
//!   Comandos `strata_model_download`/`strata_model_download_cancel`/
//!   `strata_model_download_status`.
//! El inicio y la parada del motor viven en el módulo `processes` (capa de
//! gestión de procesos), que consume [`config`] pero no depende de él el
//! adapter de lectura.

pub(crate) mod abilities;
pub mod adapter;
pub mod basalt;
pub mod card_fit;
pub mod catalog;
pub mod catalog_store;
pub mod chat;
pub mod chat_ipc;
mod companions;
pub mod config;
pub mod context_window;
// Comprobación de dependencias de los motores (T1.4C): hechos del equipo y
// de cada instalación (solo lectura de archivos, sin ejecutar programas),
// evaluación de los `runtimeDependency` del manifiesto y comando
// `engine_installation_dependencies`.
pub mod dependencies;
pub mod discovery;
// T12, segunda parte: lo que el modelo ya ha leído de cada conversación, en el disco, para no
// releerlo al volver. Solo con el llama.cpp que instala ForJalAI.
pub mod disk_memory;
// Transporte de descarga de paquetes de motor (T1.5A): destino autorizado,
// verificación SHA-256 en streaming; separado del cliente de loopback y del
// cliente del catálogo (mismo patrón de frontera inyectable).
pub mod download;
pub mod error;
// Extracción segura de archives de paquetes (T1.5A): rutas de entrada
// validadas, enlaces prohibidos, tope anti-archive-desmedido. La consume
// `install` (él es el dueño del ciclo de vida de la carpeta de preparación).
pub mod extract;
// La memoria libre justo antes de arrancar un motor (decisión 116).
pub mod free_memory;
// Golden files de los contratos IPC (T1.5A, corrección): comparación con
// regeneración deliberada (LAWA_UPDATE_GOLDEN=1). Solo pruebas. `pub(crate)`
// (T1.6): los contratos del supervisor (`processes::ipc`) también dejan
// golden y sus pruebas los consumen.
#[cfg(test)]
pub(crate) mod golden;
// Configuración guiada del motor instalado al chat (T1.6): núcleo puro de
// propuesta (solo opciones documentadas), descubrimiento de modelos de solo
// lectura y creación de perfiles nuevos con nombre único.
pub mod gguf;
pub mod guided;
// Familias de modelo documentadas por Basalt 0.7.2 (T1.6B): tabla
// declarativa embebida (paquetes → familia) y hechos de memoria por familia
// (solo cifras documentadas). La consume `guided`.
pub mod http;
pub mod model_families;
// Tabla de conocimiento de modelos (T2): modelos base con capacidades
// (sí / no / sin dato, fuente por dato), variantes por motor con descarga
// fijada (paquetes de Basalt: commit + tamaño + SHA-256 publicados; Strata:
// filas de su catálogo) y excluidos con motivo. Módulo puro.
pub mod model_knowledge;
// Descarga de paquetes `.basalt` desde su fuente oficial (T2, fase 2).
pub mod basalt_model_download;
// Recomendador de UN motor + UN modelo (T2, fase 3): núcleo puro con reglas
// declaradas sobre la tabla A y los evaluadores de encaje existentes.
pub mod recommender;
// Carpetas de modelos que recuerda el usuario (T5, D1): archivo propio
// gestionado por Rust, escritura atómica, nunca toca los modelos.
pub mod model_folders;
// Inventario de modelos del equipo (T5, Model Studio): reúne la carpeta de
// la app, los perfiles, Strata y las carpetas recordadas; identifica cada
// modelo contra la tabla A y borra solo lo descargado por la app.
pub mod model_inventory;
// Catálogo de Model Studio (T5, fase 3): las variantes con el veredicto
// del recomendador en este equipo, sus usos documentados y la acción.
pub mod model_catalog;
// Estado global de las descargas de modelos y del recorrido «Instalar y
// empezar» (T5, fase 4): lo que la interfaz necesita para reengancharse.
pub mod model_downloads;
// Instalación y desinstalación de paquetes oficiales (T1.5A): descarga
// verificada + extracción segura + recibo + rename atómico en la carpeta de
// datos local de la app; nunca ejecuta nada. Consume `download` y `extract`.
pub mod install;
// Preparación del entorno Python de las instalaciones de la app (T1.5B):
// crea la .venv con el Python base detectado e instala requirements.txt
// ejecutando SIEMPRE por la capa de procesos (`processes::task`). Consume
// `install` (recibos, ámbito, uso) y `dependencies` (verificación final).
pub mod ipc;
/// llama.cpp: perfiles, arranque y lectura del servicio (T7, fase 2a).
pub mod llama;
pub mod machine_log;
pub mod manifest;
/// Prueba de velocidad y comparación de repartos (T7, fase 3).
pub mod speed_test;
/// Resultados guardados de esas pruebas.
pub mod speed_test_store;
/// «Reparto propuesto» de un perfil de llama.cpp (T7, fase 3b).
pub mod split_proposal;
// Exclusión mutua de las operaciones de motor (T1.5B): UNA sola operación
// (instalación o preparación) a la vez —la misma exclusión que T1.5A fijó
// para las instalaciones, extendida a la unión de ambas—.
pub mod operation;
pub mod paths;
pub mod prepare;
pub mod probe;
// De quién es un perfil (T6, 1d): de ForJalAI o externo, deducido al listar.
pub mod profile_origin;
pub mod registry;
pub mod requirements;
// Política de ámbito autorizado de rutas (compartida entre descubrimiento y
// comprobación de dependencias; extraída de `discovery` en T1.4C).
pub(crate) mod scope;
pub mod sse;
pub mod store;
// Conocimiento verificado de Strata (T1.7A): segundo motor funcional.
// Comandos documentados, runtime incluido, mensajes llanos y raíces de
// descubrimiento externo. Módulo puro (no lanza procesos ni toca la red).
pub mod strata;
pub mod strata_engines;
// Perfil propio de Strata y su almacén (T1.7B-1): tipo propio + almacén
// propio (misma política que `store`, directorio separado, sin migraciones).
pub mod strata_service;
// Catálogo documentado de modelos de Strata + encaje puro + descubrimiento
// de solo lectura (T1.7B-1). Módulo puro: no lanza procesos ni toca la red.
pub mod strata_models;
// Descarga de un modelo documentado vía `strata install` (T1.7B-1): parser
// jsonl puro, frases llanas por código verificado, manager con plazas y
// comandos IPC. Ejecuta SIEMPRE por la capa de procesos.
pub mod strata_download;
// Arranque gestionado del servicio de Strata (T1.7B-2): `strata serve` en
// primer plano bajo el supervisor existente, sonda de disponibilidad,
// parser del ciclo de vida jsonl, frases llanas del fallo y comandos
// `strata_service_start`/`strata_service_status`.
pub mod strata_serve;
pub mod system_facts;
/// Ajustes finos de los perfiles: tabla por motor y traducción al arranque.
pub(crate) mod tool_loop;
pub mod tuning;
pub mod types;
// T16 — Lo que un Windows recién instalado no trae y llama.cpp necesita.
#[cfg(windows)]
pub(crate) mod vc_runtime;

/// Comando IPC: comprueba la API del motor configurado en el puerto dado
/// (solo lectura).
///
/// T1.1 — la comprobación discurre por el registro de motores y su contrato
/// común ([`adapter::EngineAdapter`]): el registro selecciona el adaptador de
/// Basalt (el único motor funcional) y éste delega en el mismo comportamiento
/// verificado (`basalt::check`). La URL se construye dentro del backend; el
/// frontend solo aporta un puerto (`u16`), nunca una URL arbitraria. El
/// comando es asíncrono para no bloquear el hilo principal del runtime de
/// Tauri ni la interfaz.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn engine_check(port: u16) -> types::EngineCheckResult {
    let registry = registry::EngineRegistry::builtin();
    match registry.adapter_for(&registry::basalt_id()) {
        Ok(adapter) => adapter.check_service(port).await,
        // Ruta de fallo declarada: con el registro integrado es inalcanzable
        // (el identificador es un literal validado y Basalt tiene
        // implementación). Si algún día lo fuera, el fallo se reporta dentro
        // del resultado —nunca como rechazo de IPC— y sin inventar datos: la
        // comprobación no se realizó.
        Err(error) => types::EngineCheckResult {
            engine: basalt::ENGINE_ID.to_string(),
            url: http::build_url(port, basalt::MODELS_PATH),
            reachable: false,
            http_status: None,
            identity: types::ServerIdentity::NotChecked,
            models: Vec::new(),
            checked_at_ms: basalt::now_ms(),
            error_code: Some(error.code().to_string()),
            error: Some(error.text()),
        },
    }
}
