//! Strata (T1.7B-1): descarga de un modelo documentado vía `strata install`.
//!
//! # Qué es
//!
//! El comando documentado de descarga del Terminal de Strata
//! (`strata install --family F --model M --context C --vision no --yes
//! --no-start --output jsonl`, verificado en el código instalado de solo
//! lectura: `strata_cli/cli.py` `_install` + `setup.py` `--setup`): el
//! instalador descarga y prepara el modelo en la carpeta de datos de Strata
//! y escribe su run config. La app lo lanza SIEMPRE por la capa de procesos
//! (`processes::task`: Job Object kill-on-close, captura, sin shell, sin
//! plazo total pero con plazo de inactividad) y con el runtime incluido de la
//! instalación de Strata (intérprete + script).
//!
//! # Corrección T1.7B (evidencia de ejecución real, 2026-12-12)
//!
//! El vector reproduce `strata.cmd` EXACTAMENTE: el script de entrada
//! (`<raíz>\strata.py`) es el PRIMER argumento tras el intérprete
//! (`%PY% "%ROOT%\strata.py" %*`) y el entorno es [`super::strata::launch_environment`]
//! (saneado + `PYTHONUTF8=1` + `PROGRAMFILES`/`PROGRAMW6432` que NVML
//! necesita). El defecto corregido: el vector anterior omitía el script y
//! CPython respondía «can't open file '<raíz>\install'» con código de salida
//! 2 — indistinguible por código del rechazo de argparse, y la frase llana lo
//! atribuía a los argumentos («El instalador de Strata no reconoció los
//! argumentos»): nunca se llegó a ejecutar el instalador. Con el script, el
//! mismo comando funciona (verificado en ejecución real: el flujo jsonl
//! llega y el setup corre).
//!
//! # El flujo jsonl (verificado en el setup instalado, 2026-12-12)
//!
//! `--output jsonl` hace que setup escriba UNA línea JSON por evento en la
//! SALIDA REAL (`{"schema_version":1,"event":...}`): `step` (paso), `ok`,
//! `warning`, `progress` (bytes de una descarga: `label`/`done_bytes`/
//! `total_bytes`, ≤1 línea por segundo y etiqueta), `error` (mensaje +
//! `exit_code` + `kind` opcional —`no_space` con `free_bytes`/`needed_bytes`/
//! `path`— + `hint` opcional) y `done` (el último: `exit_code` + `run_config`
//! —ruta de la run config escrita o `null`). El texto humano de setup va a
//! stderr (setup redirige stdout a stderr): el observador de salida recibe
//! AMBOS conductos indistinguibles, así que el parser tolera líneas basura
//! (las declara por conteo) y líneas truncadas al final (las declara).
//!
//! # Códigos de salida de la descarga (verificados en el código instalado)
//!
//! - `0`: éxito.
//! - `1`: `fail()` del setup (el error lleva `kind`: `no_space` = disco
//!   insuficiente con cifras; `interrupted` = interrupción) o «setup ended
//!   with exit code 1».
//! - `2`: argparse (argumento no reconocido; el lanzador documentado no lo
//!   produce porque la app construye los argumentos).
//! - `5`: `AcquisitionRefused` o carpeta sin instalador (`setup.py`).
//! - Cualquier otro: frase genérica con el código (nunca se inventa un
//!   diagnóstico).
//!
//! Los códigos 6/7/130 pertenecen a `strata update` (UPDATES.md), NO a la
//! descarga (corrección de la decisión 73).
//!
//! # Política (fail-closed + cero impactos ajenos)
//!
//! - Solo familias/modelos del CATÁLOGO documentado ([`super::strata_models`]
//!   `CATALOG`): cualquier otro selector se rechaza (`unknownModel`).
//! - `--context` acotado a los límites documentados del setup (8192..=524288,
//!   rango de pantalla 8K–512K verificado en el código instalado).
//! - Confirmación explícita por contrato (`confirmed`): sin ella NO se lanza
//!   nada (`unconfirmed`).
//! - Comprobación de espacio PREVIA sobre la carpeta de datos de Strata
//!   (resuelta como Strata la resuelve): si SE SABE que la descarga
//!   documentada no cabe, se rechaza (`insufficientSpace`) SIN ejecutar nada;
//!   espacio desconocido NO bloquea (misma política que T1.5B).
//! - UNA sola operación de motor a la vez (plaza compartida
//!   [`super::operation`] con instalación y preparación).
//! - La descarga NUNCA borra modelos ajenos: de lo escrito por otros
//!   instaladores de Strata no se toca nada (el propio setup de Strata gestiona
//!   su disco y lo declara).
//!
//! Comandos IPC `strata_model_download`/`strata_model_download_cancel`/
//! `strata_model_download_status`. Las pruebas NUNCA lanzan Strata ni
//! descargan nada de verdad (dobles guionizados de la capa de tareas).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::State;

use super::operation::{OperationGate, OperationKind};
use super::prepare::{RealTaskRunner, TaskRunner};
use super::strata_models::{StrataModelRow, now_ms};
use crate::processes::error::ProcessError;
use crate::processes::{
    JobIoCounters, LineAssembler, SpawnOptions, TaskRequest, TaskResult, redact_secrets,
};
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

// ---------------------------------------------------------------------------
// Parser jsonl PURO (incremental, tolerante a basura y truncamiento)
// ---------------------------------------------------------------------------

/// Etiqueta de la descarga del acelerador leída del texto de setup (la clase
/// [`strata_download_phase`] la reconoce como acelerador).
const DRAFTER_LABEL: &str = "DFlash2";

/// Evento jsonl reconocido del setup instalado (ver cabecera del módulo).
#[derive(Debug, Clone, PartialEq)]
pub enum StrataJsonlEvent {
    /// `{"event":"step","n":N,"title":"..."}`.
    Step { n: u64, title: String },
    /// `{"event":"ok","message":"..."}`.
    Ok { message: String },
    /// `{"event":"warning","message":"..."}`.
    Warning { message: String },
    /// `{"event":"progress","label":"...","done_bytes":N,"total_bytes":N}`.
    Progress {
        label: String,
        done_bytes: u64,
        total_bytes: u64,
    },
    /// `{"event":"error","message":"...","exit_code":N,"kind"?,"hint"?}` con
    /// los campos de máquina de `kind="no_space"` (`free_bytes`/
    /// `needed_bytes`/`path`).
    Error {
        message: String,
        exit_code: Option<u64>,
        kind: Option<String>,
        hint: Option<String>,
        free_bytes: Option<u64>,
        needed_bytes: Option<u64>,
        path: Option<String>,
    },
    /// `{"event":"done","exit_code":N,"run_config":ruta|null}` (el último
    /// evento de toda ejecución; `run_config` es la ruta de la run config
    /// escrita por setup).
    Done {
        exit_code: u64,
        run_config: Option<String>,
    },
}

/// Parser jsonl INCREMENTAL y PURO: recibe los bytes crudos de la ejecución
/// (el observador de la capa de tareas los entrega en trozos que pueden
/// partir UTF-8 o líneas) y produce eventos reconocidos.
///
/// Tolerancia DECLARADA (el setup de Strata en modo jsonl redirige stdout a
/// stderr: el observador recibe AMBOS conductos indistinguibles):
/// - Las líneas que no son JSON válido, no son objeto, no traen `event`
///   conocido o traen `schema_version` distinto de 1 se cuentan como BASURA
///   (`garbage_lines`) y se ignoran: nunca derruban la ejecución.
/// - Una línea INCOMPLETA al terminar el flujo queda declarada
///   ([`StrataJsonlParser::truncated`]) y no se parsea: se conserva el resto
///   para una hipotética continuación.
#[derive(Debug, Default)]
pub struct StrataJsonlParser {
    pending: Vec<u8>,
    events: Vec<StrataJsonlEvent>,
    garbage_lines: usize,
    truncated: bool,
    /// Tramo que anunció el último evento `step` (`None` = ninguno todavía).
    stage: Option<StrataDownloadPhase>,
    /// ¿Hubo bytes (`progress`) desde ese `step`?
    progress_in_stage: bool,
}

impl StrataJsonlParser {
    /// Parser vacío.
    pub fn new() -> Self {
        Self::default()
    }

    /// Alimenta bytes crudos: las líneas completas se parsean; la línea
    /// parcial queda pendiente. `\r` también termina una línea: así reescribe
    /// setup su progreso para personas.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' || byte == b'\r' {
                let line = std::mem::take(&mut self.pending);
                self.consume_line(&line);
            } else {
                self.pending.push(byte);
            }
        }
    }

    /// Cierra el flujo: si quedó una línea parcial, se DECLARA truncada (no
    /// se parsea: un corte a mitad de línea no es un evento).
    pub fn finish(&mut self) {
        if !self.pending.is_empty() {
            self.truncated = true;
            self.pending.clear();
        }
    }

    /// ¿Quedó una línea parcial al cerrar el flujo (declarado, no oculto)?
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Eventos reconocidos en orden de llegada.
    pub fn events(&self) -> &[StrataJsonlEvent] {
        &self.events
    }

    /// Líneas de basura contadas (texto humano de setup, basura): se
    /// declaran por conteo, nunca se muestran como eventos.
    pub fn garbage_lines(&self) -> usize {
        self.garbage_lines
    }

    /// El evento `done` (el último de la ejecución; setup emite siempre uno
    /// al terminar por su cuenta).
    pub fn done(&self) -> Option<&StrataJsonlEvent> {
        self.events
            .iter()
            .rev()
            .find(|e| matches!(e, StrataJsonlEvent::Done { .. }))
    }

    /// El último evento `error` (el mensaje llano de un fallo lleva sus
    /// campos de máquina).
    pub fn last_error(&self) -> Option<&StrataJsonlEvent> {
        self.events
            .iter()
            .rev()
            .find(|e| matches!(e, StrataJsonlEvent::Error { .. }))
    }

    /// El último evento `progress` (la instantánea de bytes más reciente: la
    /// consume el observador EN FLUJO para el canal y el remontaje).
    pub fn last_progress(&self) -> Option<&StrataJsonlEvent> {
        self.events
            .iter()
            .rev()
            .find(|e| matches!(e, StrataJsonlEvent::Progress { .. }))
    }

    /// Qué está haciendo el instalador AHORA: la fase y, si los hay, los bytes
    /// del archivo en curso (etiqueta, hechos, total). Manda el último `step`:
    /// los bytes de un paso anterior ya no describen lo que hace. Dentro del
    /// paso de descarga, la fase la da la etiqueta del archivo.
    pub fn current(&self) -> Option<(StrataDownloadPhase, &str, u64, u64)> {
        match (self.stage, self.last_progress()) {
            (Some(stage), _) if !self.progress_in_stage => Some((stage, "", 0, 0)),
            (
                stage,
                Some(StrataJsonlEvent::Progress {
                    label,
                    done_bytes,
                    total_bytes,
                }),
            ) => {
                let by_label = strata_download_phase(label);
                let phase = match stage {
                    None | Some(StrataDownloadPhase::Downloading) => by_label,
                    // El acelerador se baja dentro del paso de preparar: es
                    // una descarga, y hay que decirlo.
                    Some(StrataDownloadPhase::Preparing)
                        if by_label == StrataDownloadPhase::Draft =>
                    {
                        by_label
                    }
                    Some(other) => other,
                };
                Some((phase, label, *done_bytes, *total_bytes))
            }
            _ => None,
        }
    }

    /// El acelerador DFlash2 de los modelos Qwen es la única descarga que
    /// setup NO anuncia por jsonl: solo escribe texto para personas
    /// (setup.py 0.2.34, `fetch_dflash2_drafter`: «Downloading the DFlash2
    /// drafter… 0.85 of 1.21 GB»). Sin leerlo, un cuarto de hora de descarga
    /// parecía un bloqueo (caso real, 2026-12-18). Devuelve si la línea era
    /// suya. Cualquier otra frase del acelerador (empaquetar, listo) cierra su
    /// descarga.
    fn consume_drafter_line(&mut self, text: &str) -> bool {
        let text = text.trim();
        if text.starts_with('{') || !text.contains("DFlash2 drafter") {
            return false;
        }
        // «<frase> D of T GB», en GB decimales con dos cifras.
        let bytes = |figure: &str| {
            figure
                .parse::<f64>()
                .ok()
                .filter(|gb| gb.is_finite() && *gb >= 0.0)
                .map(|gb| (gb * 1_000_000_000.0).round() as u64)
        };
        let figures = text.strip_suffix(" GB").and_then(|rest| {
            let (rest, total) = rest.rsplit_once(" of ")?;
            let (_, done) = rest.rsplit_once(' ')?;
            Some((bytes(done)?, bytes(total)?))
        });
        match figures {
            Some((done_bytes, total_bytes)) if text.starts_with("Downloading ") => {
                self.progress_in_stage = true;
                let event = StrataJsonlEvent::Progress {
                    label: DRAFTER_LABEL.to_string(),
                    done_bytes,
                    total_bytes,
                };
                // La frase se repite varias veces por segundo con la misma
                // cifra: solo se guarda lo que avanza.
                if self.events.last() != Some(&event) {
                    self.events.push(event);
                }
            }
            _ => self.progress_in_stage = false,
        }
        true
    }

    /// Consume UNA línea (sin su terminador): parsea o cuenta basura.
    fn consume_line(&mut self, line: &[u8]) {
        // Línea vacía (o solo saltos): no es basura, se ignora.
        if line.iter().all(|b| b.is_ascii_whitespace()) {
            return;
        }
        // UTF-8 estricto: el texto humano de setup puede traer cualquier cosa.
        let Ok(text) = std::str::from_utf8(line) else {
            self.garbage_lines += 1;
            return;
        };
        if self.consume_drafter_line(text) {
            return;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim()) else {
            self.garbage_lines += 1;
            return;
        };
        let Some(object) = value.as_object() else {
            self.garbage_lines += 1;
            return;
        };
        // schema_version == 1 (el único que emite el setup verificado).
        if object.get("schema_version").and_then(|v| v.as_u64()) != Some(1) {
            self.garbage_lines += 1;
            return;
        }
        let str_field = |key: &str| object.get(key).and_then(|v| v.as_str()).map(str::to_string);
        let u64_field = |key: &str| object.get(key).and_then(|v| v.as_u64());
        let event_name = object
            .get("event")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        match event_name {
            "step" => match (u64_field("n"), str_field("title")) {
                (Some(n), Some(title)) => {
                    self.stage = Some(strata_step_phase(&title));
                    self.progress_in_stage = false;
                    self.events.push(StrataJsonlEvent::Step { n, title });
                }
                _ => self.garbage_lines += 1,
            },
            "ok" => match str_field("message") {
                Some(message) => self.events.push(StrataJsonlEvent::Ok { message }),
                None => self.garbage_lines += 1,
            },
            "warning" => match str_field("message") {
                Some(message) => self.events.push(StrataJsonlEvent::Warning { message }),
                None => self.garbage_lines += 1,
            },
            "progress" => match (
                str_field("label"),
                u64_field("done_bytes"),
                u64_field("total_bytes"),
            ) {
                (Some(label), Some(done_bytes), Some(total_bytes)) => {
                    self.progress_in_stage = true;
                    self.events.push(StrataJsonlEvent::Progress {
                        label,
                        done_bytes,
                        total_bytes,
                    })
                }
                _ => self.garbage_lines += 1,
            },
            "error" => match str_field("message") {
                Some(message) => self.events.push(StrataJsonlEvent::Error {
                    message,
                    exit_code: u64_field("exit_code"),
                    kind: str_field("kind"),
                    hint: str_field("hint"),
                    free_bytes: u64_field("free_bytes"),
                    needed_bytes: u64_field("needed_bytes"),
                    path: str_field("path"),
                }),
                None => self.garbage_lines += 1,
            },
            "done" => match u64_field("exit_code") {
                Some(exit_code) => self.events.push(StrataJsonlEvent::Done {
                    exit_code,
                    run_config: str_field("run_config"),
                }),
                None => self.garbage_lines += 1,
            },
            _ => self.garbage_lines += 1,
        }
    }
}

// ---------------------------------------------------------------------------
// Frases llanas por código de salida de la descarga (código instalado,
// verificado el 2026-12-12: setup.py `fail()`/`AcquisitionRefused`/argparse)
// ---------------------------------------------------------------------------

/// ¿Es un código de salida reconocible de la descarga? (0 éxito; 1 fallo del
/// setup; 2 argparse; 5 rechazo/adquisición). Cualquier otro: genérico con el
/// código (nunca se inventa un diagnóstico). Los códigos 6/7/130 son de
/// `strata update`, NO de la descarga (corrección de la decisión 73).
pub fn is_known_download_exit_code(exit_code: u32) -> bool {
    matches!(exit_code, 0 | 1 | 2 | 5)
}

/// Frase LLANA del fallo de descarga según el CÓDIGO DE SALIDA y el evento
/// `error` jsonl (si lo hubo). `None` = el código no tiene frase documentada
/// específica (el llamante compone una genérica con el código: nunca se
/// inventa un diagnóstico).
///
/// Códigos verificados en el código instalado de solo lectura:
/// - `1`: `fail()` del setup. Con `kind="no_space"` lleva las cifras del
///   disco (`free_bytes`/`needed_bytes`/`path`); con `kind="interrupted"`,
///   la interrupción; sin `kind`, «setup ended with exit code 1».
/// - `2`: argparse (argumento no reconocido): el lanzador documentado no lo
///   produce porque la app construye los argumentos; se declara.
/// - `5`: `AcquisitionRefused` (salida 5 verificada en acquisition.py) o
///   carpeta sin instalador (`setup.py` ausente, cli.py `_install`).
pub fn download_exit_failure(exit_code: u32, error: Option<&StrataJsonlEvent>) -> Option<UiText> {
    match exit_code {
        1 => {
            // El evento error del fallo lleva el mensaje llano del setup y,
            // si procede, las cifras del disco (kind="no_space").
            let (message, kind, free, needed, path) = match error {
                Some(StrataJsonlEvent::Error {
                    message,
                    kind,
                    free_bytes,
                    needed_bytes,
                    path,
                    ..
                }) => (
                    message.as_str(),
                    kind.as_deref(),
                    *free_bytes,
                    *needed_bytes,
                    path.as_deref(),
                ),
                _ => ("", None, None, None, None),
            };
            match kind {
                Some("no_space") => Some(match (free, needed, path) {
                    (Some(free), Some(needed), Some(path)) => {
                        UiText::new("strataDownload.setup.noSpaceFigures")
                            .num("free", gb(free))
                            .num("needed", gb(needed))
                            .text("path", path)
                    }
                    _ if !message.is_empty() => {
                        UiText::new("strataDownload.setup.noSpaceMessage").text("message", message)
                    }
                    _ => UiText::new("strataDownload.setup.noSpace"),
                }),
                Some("interrupted") => Some(UiText::new("strataDownload.setup.interrupted")),
                _ => {
                    if message.is_empty() {
                        Some(UiText::new("strataDownload.setup.failed"))
                    } else {
                        Some(
                            UiText::new("strataDownload.setup.failedMessage")
                                .text("message", message.to_string()),
                        )
                    }
                }
            }
        }
        2 => Some(UiText::new("strataDownload.setup.badArguments")),
        5 => {
            let message = match error {
                Some(StrataJsonlEvent::Error { message, .. }) => Some(message.as_str()),
                _ => None,
            };
            match message {
                Some(message) => Some(
                    UiText::new("strataDownload.setup.refusedMessage")
                        .text("message", message.to_string()),
                ),
                None => Some(UiText::new("strataDownload.setup.refused")),
            }
        }
        _ => None,
    }
}

/// GB decimales de una cifra en bytes (las cifras jsonl del setup son bytes);
/// el front los escribe con un decimal.
fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1_000_000_000.0
}

// ---------------------------------------------------------------------------
// Constructor del comando documentado (puro, testeable)
// ---------------------------------------------------------------------------

/// Argumentos del comando documentado de descarga (SIN el script de entrada:
/// el llamante lo antepone —`strata.py install --family F --model M --context
/// C --vision no --yes --no-start --output jsonl`; el vector completo lo fija
/// el golden `el_vector_de_descarga_reproduce_a_strata_cmd`). El lanzador
/// documentado pasa TODO lo que va detrás de `install` a setup.py tras un
/// `--` (cli.py `_install_argv`), así que setup recibe
/// `--setup --family F ... --output jsonl`.
///
/// - `--vision no`: la app descarga con visión apagada (decisión 73; el
///   lector de imágenes añade ~0,9 GB y la descarga documentada del catálogo
///   lo declara cuando lo incluye).
/// - `--yes`: nunca pregunta (no hay terminal que responda).
/// - `--no-start`: descarga y prepara; NUNCA arranca el modelo (el arranque
///   gestionado es la fase B2).
/// - `--output jsonl`: el flujo de eventos que esta app parsea.
/// - `--gpu N` (CORRECCIÓN 2 T1.7B, opcional): usa UNA tarjeta (numeración
///   nvidia-smi, la misma que reporta el sondeo de GPUs de la app). Sin él,
///   el setup elige con su política documentada (varias tarjetas si pueden
///   compartir el modelo). Verificado de solo lectura en el setup instalado
///   0.2.29 (`--gpu`: «one GPU, numbered as nvidia-smi numbers them»).
pub fn download_args(
    family: &str,
    model: &str,
    context_tokens: u64,
    gpu_index: Option<u32>,
) -> Vec<String> {
    let mut args = vec![
        "install".to_string(),
        "--family".to_string(),
        family.to_string(),
        "--model".to_string(),
        model.to_string(),
        "--context".to_string(),
        context_tokens.to_string(),
    ];
    if let Some(gpu) = gpu_index {
        args.push("--gpu".to_string());
        args.push(gpu.to_string());
    }
    args.extend([
        "--vision".to_string(),
        "no".to_string(),
        "--yes".to_string(),
        "--no-start".to_string(),
        "--output".to_string(),
        "jsonl".to_string(),
    ]);
    args
}

/// Plazo de INACTIVIDAD de la descarga (PROVISIONAL y DECLARADO, mismo
/// criterio que el de la preparación T1.7A): sin salida en NINGÚN conducto
/// durante 300 s, el proceso se termina y se declara. Toda línea jsonl (y
/// todo texto humano) reinicia el plazo: una descarga que reporta progreso no
/// se aborta por larga que sea. SIN plazo total (la duración legítima
/// depende del tamaño del modelo y de la red).
pub const DOWNLOAD_INACTIVITY_SECS: u64 = 300;

// ---------------------------------------------------------------------------
// Plan de descarga ya resuelto (mismo patrón que PreparePlan de T1.5B)
// ---------------------------------------------------------------------------

/// Plan de descarga YA resuelto y con propiedad propia: lo construyen el
/// comando independiente (localización del recibo, runtime, espacio previo) y
/// el núcleo solo lo consume (no vuelve a resolver nada).
pub struct StrataDownloadPlan {
    /// Identificador de la instalación de Strata (el del recibo).
    pub installation_id: String,
    /// Raíz de la instalación de Strata (`<raíz>/engines/strata/<versión>`:
    /// de ahí salen el intérprete y el script del runtime incluido).
    pub install_root: PathBuf,
    /// Fila del catálogo documentado que se descarga.
    pub row: &'static StrataModelRow,
    /// Tokens de contexto pedidos (ya validados contra los límites
    /// documentados del setup).
    pub context_tokens: u64,
    /// Tarjeta única pedida (CORRECCIÓN 2 T1.7B): índice nvidia-smi ya
    /// validado contra las GPUs detectadas del equipo (`None` = el setup
    /// aplica su política documentada: varias tarjetas si pueden compartir
    /// el modelo).
    pub gpu_index: Option<u32>,
    /// Token de cancelación colaborativa (`None` = no cancelable).
    pub cancel: Option<Arc<AtomicBool>>,
    /// Observador de progreso (canal del comando o doble de pruebas).
    pub observer: Option<Arc<dyn StrataDownloadObserver>>,
}

/// Observador de progreso de la descarga (flujo por canal o doble de
/// pruebas): recibe la instantánea de bytes de la descarga en curso.
pub trait StrataDownloadObserver: Send + Sync {
    fn progress(&self, progress: StrataDownloadProgressDto);
}

/// Fase de la descarga de Strata (concepto LLANO de la app, derivado de la
/// etiqueta que reporta el instalador — convenios verificados de solo
/// lectura en el setup instalado 0.2.29, 2026-12-12—). La interfaz muestra
/// una frase por fase en vez de quedarse con la última etiqueta cruda.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StrataDownloadPhase {
    /// Descargando el archivo del modelo (la etiqueta es el nombre del
    /// archivo del modelo).
    Downloading,
    /// Comprobando el archivo (SHA-256): etiqueta «Verifying <archivo>»
    /// (`verify_progress_label` del setup instalado).
    Verifying,
    /// Bajando el acelerador (el borrador): etiqueta con «dflash2»
    /// (DFlash 2, el único acelerador de Inkling; el catálogo lo documenta
    /// como descarga adicional).
    Draft,
    /// Preparando (preparación del modelo: tokenizador y pasos finales que
    /// el instalador reporta con su propia etiqueta), o el paso «preparing
    /// the model…» del instalador.
    Preparing,
    /// Instalando lo que el modelo necesita para funcionar (pasos previos a
    /// la descarga: comprobaciones, paquetes y el componente de motor).
    Installing,
    /// Escribiendo la configuración de arranque (paso «writing the…»).
    Configuring,
}

/// Tramo del instalador a partir del título de su evento `step` (PURO).
/// Títulos verificados de solo lectura en el setup instalado 0.2.34
/// (2026-12-18), iguales en todas las familias: «downloading …» / «using local
/// … files», «preparing the model …», «writing the start script» / «writing
/// the run settings»; el resto («checking …», «your choices», «Python
/// packages», «the … engine») son los pasos previos. El NÚMERO del paso no
/// sirve: cambia de una ruta a otra.
pub fn strata_step_phase(title: &str) -> StrataDownloadPhase {
    let lower = title.to_lowercase();
    if lower.starts_with("downloading ") || lower.starts_with("using local ") {
        StrataDownloadPhase::Downloading
    } else if lower.starts_with("preparing the model") {
        StrataDownloadPhase::Preparing
    } else if lower.starts_with("writing the ") {
        StrataDownloadPhase::Configuring
    } else {
        StrataDownloadPhase::Installing
    }
}

/// Clasifica la fase a partir de la etiqueta del instalador (PURO):
/// reglas verificadas de solo lectura en el setup instalado 0.2.29
/// (2026-12-12):
/// - «Verifying <archivo>»: etiqueta del progreso del SHA-256
///   (`verify_progress_label`);
/// - «dflash2»: el sidecar DFlash 2 (el acelerador de cada construcción de
///   Inkling);
/// - «tokenizer»: los archivos del tokenizador (preparación del modelo);
/// - cualquier otra: descarga del modelo (las etiquetas de descarga son los
///   nombres de los archivos del modelo).
/// La comparación ignora mayúsculas (la app nunca depende del caso de una
/// etiqueta ajena).
pub fn strata_download_phase(label: &str) -> StrataDownloadPhase {
    let lower = label.to_lowercase();
    if lower.starts_with("verifying ") {
        StrataDownloadPhase::Verifying
    } else if lower.contains("dflash2") {
        StrataDownloadPhase::Draft
    } else if lower.contains("tokenizer") {
        StrataDownloadPhase::Preparing
    } else {
        StrataDownloadPhase::Downloading
    }
}

// ---------------------------------------------------------------------------
// Medidor de descarga (CORRECCIÓN 3 T1.7B): medición del sistema
// ---------------------------------------------------------------------------
//
// Evidencia real (2026-12-12/13): la descarga de Inkling-2-Mini
// UD-Q4_K_XL (17,6 GB) avanzó a plena velocidad mientras la barra estaba
// congelada en «0,3 de 17,6 GB» con aviso de silencio (al cancelar y
// relanzar, Strata reanudó el .part y su PRIMER evento informó 17,2 de
// 17,6 GB: 97 %). El fallo era solo de VISIBILIDAD: los eventos jsonl de
// Strata llegan cada 1–2 min (medido: 2 eventos en 165 s) y el medidor
// dependía de ellos.
//
// Solución: medir NOSOTROS. La descarga corre en su propio Job Object; la
// capa de tareas sondea sus contadores de E/S (`QueryInformationJobObject`,
// clase `JobObjectBasicAndIoAccountingInformation`, del crate `windows-sys`
// YA presente con las features necesarias: sin dependencias nuevas) y el
// medidor los combina con los eventos reales de Strata:
//
// - Velocidad REAL (media móvil de ~5 s de los contadores) y tiempo
//   restante, etiquetados como estimación.
// - Progreso MOSTRADO (CORRECCIÓN 3b, MONOTÓNICO): máximo entre (a) el
//   mayor done_bytes recibido de Strata y (b) los bytes ya presentes al
//   lanzar la fase (reanudación: los informa el primer evento de la
//   ejecución) + los bytes escritos medidos desde el lanzamiento, acotado
//   al total. NUNCA retrocede: un evento repetido (aunque sean los mismos
//   bytes) ni uno menor bajan la barra. Evidencia real 2026-12-13 (Inkling-
//   2-Mini SQ-20, 19,4 GB): «Último evento de Strata: 0,3 GB» con 5,1→6,3 GB
//   escritos medidos y la barra RETROCEDiendo (0,5→0,3 GB): la estimación se
//   reiniciaba con cada evento repetido y el evento real «mandaba aunque sea
//   menor».
// - Fase «Comprobando el archivo»: ahí Strata LEE (SHA-256), no escribe:
//   la velocidad de LECTURA muestra la actividad, sin porcentaje
//   inventado.
// - Silencio: si los contadores no avanzan en 2 min se declara (el aviso
//   de silencio de la interfaz); si avanzan, NUNCA se declara «sin
//   noticias».
//
// ¿Por qué los bytes ESCRITOS sirven de medida (lectura de solo lectura del
// setup instalado 0.2.29, `setup.py`)? El .part NO se prerreserva: la ruta
// paralela lo toca vacío (`part.touch()`) y cada hilo escribe su trozo
// (32 MiB, `DL_CHUNK`) en su offset con `_PartFile` (abre «r+b», seek,
// write, cierra); la ruta de un solo flujo escribe en secuencial (bloques
// de 8 MiB). Al terminar: `truncate(total)` + `fsync`. Por tanto el archivo
// CRECE con los bytes que llegan: los bytes escritos por el árbol
// (WriteTransferCount del job) ≈ bytes del .part escritos.
//
// ¿Por qué la medida del sistema MANDA sobre la de Strata (CORRECCIÓN 3b)?
// Los done_bytes de Strata se quedan MUY por detrás de lo realmente escrito
// (verificado de solo lectura en el setup instalado 0.2.29 + evidencia
// real): `have()` —lo que reporta `progress_event`— suma solo los trozos
// (32 MiB) YA RECORRIDOS como terminados + los bytes en vuelo de los trozos
// activos; al reanudar, el sidecar `.part.chunks` puede no registrar todos
// los trozos que el .part ya tiene (evidencia real: 8,49 GB en disco con un
// sidecar de 61 B → el primer evento informó 0,27 GB; Ornith: 12,9 GB en
// disco → primer evento 7,46 GB) y esos bytes son invisibles para `have()`
// aunque el disco los tenga. Además los eventos llegan RAROS (medido: 1
// evento en 146 s de descarga activa; 2 en 165 s) y el observador del app
// los RE-registra con cualquier byte de salida (el parser conserva el
// último evento de progreso): la cifra de Strata es una foto vieja y
// parcial; los contadores del kernel miden TODO lo escrito desde el
// lanzamiento. Por eso el progreso mostrado es el MÁXIMO de ambos (la
// medida manda cuando es mayor) y NUNCA retrocede.
//
// MARGEN DE ERROR DECLARADO (CORRECCIÓN 3b): los contadores cubren TODO el
// árbol de la descarga —no solo el archivo del modelo—: los registros, el
// sidecar de trozos `.part.chunks` (JSON PEQUEÑO cada 5 s), la run config y,
// en fases posteriores, los archivos del tokenizador. Ese margen es PEQUEÑO
// frente al modelo (KB–MB contra GB: el sidecar y los registros son
// cientos de bytes–kilobytes; el tokenizador, MB frente a decenas de GB),
// así que la medida del sistema no se desvía de forma apreciable del
// progreso del archivo. Los reintentos de trozo incompleto reescriben bytes
// (Strata continúa por donde llegó cuando puede: «a try that moved forward
// is not a failed one»): la medida puede quedar por ENCIMA de los trozos
// realmente completados —se DECLARA y la barra está acotada al total—.

/// Intervalo del sondeo de E/S del job de la descarga (segundos): la barra
/// y la velocidad se refrescan por segundo AUNQUE el instalador reporte
/// poco (evidencia real 2026-12-12/13).
pub const DOWNLOAD_IO_POLL_SECS: u64 = 1;

/// Ventana de la media móvil de velocidad (ms): las muestras de los últimos
/// ~5 s.
pub const DOWNLOAD_IO_SPEED_WINDOW_MS: u64 = 5_000;

/// Ventaja mínima de tiempo entre la primera y la última muestra de la
/// ventana para calcular velocidad (ms): menos, la cifra fingiría una
/// precisión que nadie pidió.
pub const DOWNLOAD_IO_SPEED_MIN_SPAN_MS: u64 = 2_000;

/// Espera declarada sin actividad medida: contadores del job quietos este
/// plazo o más → «esperando al servidor» (`Waiting`). Cubre los reintentos
/// documentados de Strata (backoff de 1–8 s por petición, 10 s entre
/// rondas y sondeo de cobertura de 0,25 s —verificados de solo lectura en
/// el setup instalado 0.2.29: `DL_BACKOFF`/`DL_CHUNK_TRIES`/`HEDGE_POLL_S`);
/// más largo = espera real, no trabajo.
pub const DOWNLOAD_METER_WAITING_MS: u64 = 10_000;

/// Tramo final (declaración LLANA): con el progreso en esta fracción del
/// total o más (9/10 = 90 %) Y la velocidad de escritura medida por debajo
/// de esta fracción del pico de la sesión (6/10 = 60 %), el medidor
/// declara «terminando la descarga (últimos trozos, va más lento)»
/// (`Finishing`). Motivo (verificado de solo lectura en el setup instalado
/// 0.2.29): Strata parte el archivo en trozos de 32 MiB (`DL_CHUNK`) y los
/// reparte entre hasta 16 conexiones (`DL_CONNECTIONS`); cada ronda usa
/// `min(conexiones, trozos_pendientes)` conexiones, así que en el tramo
/// final queda UNA conexión por trozo pendiente —mucho más lenta que la
/// descarga en paralelo (evidencia real 2026-12-13: ~13,6 Mbps en una sola
/// conexión con el disco a ~4 MB/s, sin estar atascada). «Va más lento» se
/// declara con la caída MEDIDA, no supuesta.
const DOWNLOAD_FINISHING_PROGRESS: (u64, u64) = (9, 10);
const DOWNLOAD_FINISHING_SPEED_DROP: (u64, u64) = (6, 10);

/// Muestra de los contadores de E/S del job en un momento (CORRECCIÓN 3
/// T1.7B): bytes ACUMULADOS desde el lanzamiento, medidos por el kernel
/// para todo el árbol de la descarga (`JobObjectBasicAndIoAccountingInformation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StrataIoSample {
    /// Momento de la muestra (epoch ms, reloj de la app).
    at_ms: u64,
    /// Bytes escritos acumulados por el árbol.
    write_bytes: u64,
    /// Bytes leídos acumulados por el árbol.
    read_bytes: u64,
}

/// Estado LLANO del medidor (CORRECCIÓN 3 T1.7B): cómo se presenta la
/// instantánea, derivado por el backend de datos REALES (evento de Strata +
/// contadores de E/S del sistema). La interfaz lo muestra; nunca lo
/// recalcula.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StrataDownloadState {
    /// Actividad medida normal (la descarga escribe a ritmo).
    Active,
    /// Tramo final lento: «Terminando la descarga (últimos trozos, va más
    /// lento)». Actividad medida, pero pocos trozos pendientes y velocidad
    /// mucho menor que el pico de la sesión (ver `DOWNLOAD_FINISHING_*`).
    Finishing,
    /// Comprobando el archivo: Strata LEE (SHA-256), no escribe; la
    /// instantánea lleva la velocidad de LECTURA (sin porcentaje
    /// inventado).
    Verifying,
    /// Esperando al servidor: los contadores del sistema no avanzan
    /// (sin actividad medida durante [`DOWNLOAD_METER_WAITING_MS`] o más).
    Waiting,
}

/// Qué término manda en el progreso mostrado (CORRECCIÓN 3 T1.7B + 3b;
/// espejo TS `StrataProgressSourceDto`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StrataProgressSource {
    /// Manda el mayor done_bytes recibido de Strata (evento real).
    StrataEvent,
    /// Manda la medida del sistema: bytes ya presentes al lanzar la fase +
    /// escritos medidos desde el lanzamiento (el progreso mostrado es el
    /// MÁXIMO de ambos términos, acotado al total: la medida manda cuando
    /// es mayor y la barra NUNCA retrocede).
    Estimated,
}

/// Velocidad media móvil (bytes/s) de los contadores de E/S sobre la
/// ventana de ~5 s (PURA): delta de bytes entre la muestra más antigua
/// dentro de la ventana (`now_ms - DOWNLOAD_IO_SPEED_WINDOW_MS`) y la más
/// reciente. `0` = no calculable (menos de dos muestras, tramo demasiado
/// corto o bytes sin avanzar). Es una ESTIMACIÓN DECLARADA: los contadores
/// cubren todo el árbol (sidecar de trozos, registros, otros archivos), no
/// solo el archivo del modelo.
fn io_moving_speed(samples: &[StrataIoSample], now_ms: u64, reads: bool) -> u64 {
    let Some(&newest) = samples.last() else {
        return 0;
    };
    if samples.len() < 2 {
        return 0;
    }
    let cutoff = now_ms.saturating_sub(DOWNLOAD_IO_SPEED_WINDOW_MS);
    let mut oldest = samples[0];
    for sample in samples {
        if sample.at_ms >= cutoff {
            oldest = *sample;
            break;
        }
    }
    let span_ms = newest.at_ms.saturating_sub(oldest.at_ms);
    if span_ms < DOWNLOAD_IO_SPEED_MIN_SPAN_MS {
        return 0;
    }
    let pick = |sample: &StrataIoSample| {
        if reads {
            sample.read_bytes
        } else {
            sample.write_bytes
        }
    };
    let advanced = pick(&newest).saturating_sub(pick(&oldest));
    if advanced == 0 {
        return 0;
    }
    ((advanced as f64 / span_ms as f64) * 1000.0).round() as u64
}

/// Progreso MOSTRADO de una fase+etiqueta (PURO, CORRECCIÓN 3b): máximo
/// entre (a) el mayor done_bytes recibido de Strata y (b) los bytes ya
/// presentes al lanzar la fase (reanudación) + los bytes escritos medidos
/// por el sistema desde entonces, ACOTADO al total. NUNCA retrocede: ambos
/// términos son monotónicos por fase+etiqueta (el máximo de eventos solo
/// crece; el contador de escrituras del kernel solo crece y su ancla es
/// fija), así que un evento repetido o menor no baja la barra (evidencia
/// real 2026-12-13: eventos de 0,3 GB repetidos con 5,1→6,3 GB escritos
/// mostraron 0,5→0,3 GB —la barra RETROCEDÍA—). La medida del sistema manda
/// sobre la de Strata cuando es mayor: los done_bytes de Strata cuentan solo
/// los trozos recorridos como terminados + los en vuelo (al reanudar, el
/// sidecar `.part.chunks` puede no registrar los trozos que el .part ya
/// tiene: evidencias reales 8,49 GB en disco → evento 0,27 GB; 12,9 GB →
/// evento 7,46 GB) y sus eventos llegan raros (medido: 1 en 146 s).
fn monotonic_done_bytes(max_event_done: u64, present_plus_written: u64, total: u64) -> u64 {
    max_event_done.max(present_plus_written).min(total)
}

/// Deriva el estado llano del medidor (PURA) a partir de datos reales:
/// - fase «verificando» → [`StrataDownloadState::Verifying`] (Strata lee,
///   no escribe; la instantánea lleva la velocidad de lectura);
/// - sin actividad medida (contadores quietos durante
///   [`DOWNLOAD_METER_WAITING_MS`] o más, CON medición disponible) →
///   [`StrataDownloadState::Waiting`];
/// - tramo final (progreso en la fracción de
///   [`DOWNLOAD_FINISHING_PROGRESS`] o más, velocidad de escritura > 0 y
///   por debajo de la fracción de [`DOWNLOAD_FINISHING_SPEED_DROP`] del
///   pico de la sesión) → [`StrataDownloadState::Finishing`];
/// - resto → [`StrataDownloadState::Active`].
///
/// Sin medición disponible (`measured_available = false`) NUNCA se declara
/// `Waiting`: se declara la ausencia de medición, no se inventa una
/// espera.
fn strata_meter_state(
    phase: StrataDownloadPhase,
    done_bytes: u64,
    total_bytes: u64,
    write_speed: u64,
    peak_write_speed: u64,
    idle_ms: u64,
    measured_available: bool,
) -> StrataDownloadState {
    if phase == StrataDownloadPhase::Verifying {
        return StrataDownloadState::Verifying;
    }
    // Solo se espera a un servidor mientras se baja algo: en los pasos del
    // instalador sin bytes que bajar, la quietud no es una espera de red.
    let transferring = total_bytes > 0
        || matches!(
            phase,
            StrataDownloadPhase::Downloading | StrataDownloadPhase::Draft
        );
    if transferring && measured_available && idle_ms >= DOWNLOAD_METER_WAITING_MS {
        return StrataDownloadState::Waiting;
    }
    let in_tail = matches!(
        phase,
        StrataDownloadPhase::Downloading | StrataDownloadPhase::Draft
    ) && total_bytes > 0
        && done_bytes.saturating_mul(DOWNLOAD_FINISHING_PROGRESS.1)
            >= total_bytes.saturating_mul(DOWNLOAD_FINISHING_PROGRESS.0);
    let slower_than_peak = write_speed > 0
        && peak_write_speed > 0
        && write_speed.saturating_mul(DOWNLOAD_FINISHING_SPEED_DROP.1)
            < peak_write_speed.saturating_mul(DOWNLOAD_FINISHING_SPEED_DROP.0);
    if in_tail && slower_than_peak {
        return StrataDownloadState::Finishing;
    }
    StrataDownloadState::Active
}

/// El último evento REAL de Strata (lo que la instantánea muestra): fase,
/// etiqueta, bytes y momento. Las cifras de progreso (máximo y ancla de la
/// medida) viven en el rastreador de la fase+etiqueta ([`PhaseProgress`]):
/// este evento es la etiqueta corriente y la procedencia de sus bytes CRUDOS
/// (lo que Strata dijo la última vez).
#[derive(Debug, Clone)]
struct CurrentEvent {
    phase: StrataDownloadPhase,
    label: String,
    done_bytes: u64,
    total_bytes: u64,
    observed_at_ms: u64,
}

/// Rastreador de progreso de UNA fase+etiqueta de la descarga (CORRECCIÓN
/// 3b): MONOTÓNICO por unidad de trabajo. Cada (fase, etiqueta) conserva su
/// propio rastreador: al cambiar de fase («Comprobando el archivo»,
/// borrador, etc.) la barra de esa fase empieza de cero (su primer evento)
/// y la de la fase anterior NO baja (su rastreador se conserva).
#[derive(Debug, Clone)]
struct PhaseProgress {
    /// El MAYOR done_bytes recibido de Strata para esta fase+etiqueta
    /// (monótono: un evento repetido —aunque sean los mismos bytes— o uno
    /// menor NUNCA lo baja).
    max_event_done: u64,
    /// Total de la fase+etiqueta (lo fija su primer evento; tope del
    /// progreso mostrado).
    total: u64,
    /// done_bytes del PRIMER evento: ancla de la medida del sistema. En
    /// reanudación el primer evento de la ejecución informa los bytes ya
    /// presentes en disco (evidencia real: 17,2 de 17,6 GB al reanudar;
    /// pero el sidecar `.part.chunks` puede subinformar: 8,49 GB en disco →
    /// evento 0,27 GB —se DECLARA el margen).
    anchor_done: u64,
    /// Contador de escrituras en el momento del ancla: la última muestra
    /// anterior al primer evento (`None` = pendiente: la primera muestra
    /// posterior la fija —así los bytes escritos antes del evento no inflan
    /// el término medido). Término medido = anchor_done + (escritos −
    /// anchor_writes) = bytes ya presentes al lanzar la fase + escritos
    /// medidos desde el lanzamiento: la parte del primer evento que va más
    /// allá de lo escrito desde el lanzamiento es lo ya presente; no se
    /// cuenta dos veces.
    anchor_writes: Option<u64>,
    /// Contador de LECTURAS en el momento del ancla (T1.8, mismo criterio
    /// que `anchor_writes`). En la fase «Comprobando el archivo» Strata LEE
    /// el modelo (SHA-256) y no escribe: su término medido = anchor_done +
    /// (leídos − anchor_reads) = bytes ya comprobados al abrir la fase +
    /// leídos medidos desde entonces (evidencia real: «0,0 de 21,7 GB ·
    /// 1723 MB/s (lectura)» con 17,8 GB leídos —la barra quedaba en 0 %—).
    anchor_reads: Option<u64>,
}

/// Estado del medidor de la descarga (CORRECCIÓN 3 T1.7B + 3b): último
/// evento real + rastreadores por (fase, etiqueta) + historial acotado de
/// muestras de E/S del sistema + pico de velocidad de la sesión + última
/// instantánea publicada (deduplicación).
///
/// Lo comparten el observador de salida (eventos reales) y el sondeo de
/// E/S (muestras): ambos corren en el hilo de la tarea (pool de bloqueo,
/// mismo bucle de la capa de tareas), de modo que no hay concurrencia
/// entre ellos; el manager lee la última instantánea publicada desde otro
/// hilo (el estado del comando).
#[derive(Debug, Default)]
struct DownloadMeter {
    /// Rastreadores por (fase, etiqueta) (en orden de primer evento: son
    /// pocos —la descarga avanza por fases en orden—).
    trackers: Vec<(StrataDownloadPhase, String, PhaseProgress)>,
    /// Evento corriente (lo que la instantánea muestra).
    event: Option<CurrentEvent>,
    /// Historial de muestras (orden cronológico; acotado: solo se conserva
    /// lo reciente —la ventana de velocidad es de ~5 s—).
    samples: Vec<StrataIoSample>,
    last_sample: Option<StrataIoSample>,
    /// Momento en que los contadores avanzaron por última vez (epoch ms;
    /// 0 = todavía no se midió actividad: la referencia es el inicio de la
    /// medición).
    last_activity_ms: u64,
    /// Pico de velocidad de escritura de la sesión (bytes/s): referencia
    /// de la caída medida para «va más lento».
    peak_write_speed: u64,
    /// Última instantánea publicada (deduplicación: una instantánea
    /// idéntica a la última NO se reenvía).
    last_snapshot: Option<StrataDownloadProgressDto>,
}

/// Tope del historial de muestras del medidor (1 s de sondeo → ~1 min de
/// historia; la ventana de velocidad es de ~5 s, el resto es holgura
/// acotada de memoria).
const DOWNLOAD_METER_SAMPLE_CAP: usize = 64;

impl DownloadMeter {
    /// Busca el rastreador de una (fase, etiqueta) (mutable).
    fn tracker_mut(
        &mut self,
        phase: StrataDownloadPhase,
        label: &str,
    ) -> Option<&mut PhaseProgress> {
        self.trackers
            .iter_mut()
            .find(|(tracker_phase, tracker_label, _)| {
                *tracker_phase == phase && tracker_label == label
            })
            .map(|(_, _, progress)| progress)
    }

    /// Registra una muestra de E/S del job (sondeo de la capa de tareas,
    /// cada [`DOWNLOAD_IO_POLL_SECS`]): actualiza la actividad medida, el
    /// pico de la sesión y el ancla pendiente del término medido. Devuelve
    /// la instantánea a publicar (deduplicada: `None` si es idéntica a la
    /// última publicada o si aún no hay evento real de Strata —sin
    /// etiqueta ni total no se fabrica una fase—).
    fn on_io_sample(
        &mut self,
        counters: JobIoCounters,
        at_ms: u64,
    ) -> Option<StrataDownloadProgressDto> {
        let sample = StrataIoSample {
            at_ms,
            write_bytes: counters.write_bytes,
            read_bytes: counters.read_bytes,
        };
        match self.last_sample {
            Some(previous) => {
                // Actividad medida: los contadores avanzaron entre
                // muestras. La interfaz declara el silencio SOLO contra
                // este dato (si avanzan, NUNCA «sin noticias»).
                if sample.write_bytes > previous.write_bytes
                    || sample.read_bytes > previous.read_bytes
                {
                    self.last_activity_ms = at_ms;
                }
            }
            // Primera muestra: empieza la medición (todavía no hay
            // comparación posible; la referencia de actividad es este
            // momento).
            None => self.last_activity_ms = at_ms,
        }
        self.last_sample = Some(sample);
        self.samples.push(sample);
        let excess = self.samples.len().saturating_sub(DOWNLOAD_METER_SAMPLE_CAP);
        if excess > 0 {
            self.samples.drain(..excess);
        }
        // Pico de la sesión: velocidad de escritura de la media móvil.
        let write_speed = io_moving_speed(&self.samples, at_ms, false);
        if write_speed > self.peak_write_speed {
            self.peak_write_speed = write_speed;
        }
        // Ancla pendiente del término medido: el primer evento llegó antes
        // que la primera muestra; ESTA muestra fija el ancla (los bytes
        // escritos antes del evento no la inflan: el término medido cuenta
        // desde aquí).
        if let Some(event) = self.event.clone() {
            if let Some(progress) = self.tracker_mut(event.phase, &event.label) {
                if progress.anchor_writes.is_none() {
                    progress.anchor_writes = Some(sample.write_bytes);
                }
                if progress.anchor_reads.is_none() {
                    progress.anchor_reads = Some(sample.read_bytes);
                }
            }
        }
        self.publish(self.snapshot(at_ms))
    }

    /// Registra un evento REAL de Strata (observador de salida): actualiza
    /// el rastreador de la (fase, etiqueta) —el máximo solo crece; el ancla
    /// la fija SOLO el primer evento de esa fase+etiqueta— y publica la
    /// instantánea. Las RE-registraciones del mismo evento (Strata lo repite
    /// —aunque sean los mismos bytes—, o el observador en flujo lo
    /// re-registra con cualquier byte de salida porque el parser lo
    /// conserva) son IDMPOTENTES: no mueven el ancla, no bajan el máximo y
    /// no refrescan el momento del evento (la CORRECCIÓN 3b medía con cada
    /// repetición la estimación reiniciada: la barra RETROCEDÍA).
    fn on_real_event(
        &mut self,
        phase: StrataDownloadPhase,
        label: &str,
        done_bytes: u64,
        total_bytes: u64,
        at_ms: u64,
    ) -> Option<StrataDownloadProgressDto> {
        // Rastreador de la (fase, etiqueta): el primer evento lo abre (la
        // barra de esa fase empieza de cero: sus bytes); los posteriores
        // solo hacen crecer el máximo.
        let position = self
            .trackers
            .iter()
            .position(|(tracker_phase, tracker_label, _)| {
                *tracker_phase == phase && tracker_label == label
            });
        match position {
            Some(index) => {
                let progress = &mut self.trackers[index].2;
                progress.max_event_done = progress.max_event_done.max(done_bytes);
            }
            None => self.trackers.push((
                phase,
                label.to_string(),
                PhaseProgress {
                    max_event_done: done_bytes,
                    total: total_bytes,
                    anchor_done: done_bytes,
                    // Sin muestras todavía: el ancla la fija la primera
                    // muestra posterior (ver `on_io_sample`).
                    anchor_writes: self.last_sample.map(|sample| sample.write_bytes),
                    anchor_reads: self.last_sample.map(|sample| sample.read_bytes),
                },
            )),
        }
        // Evento corriente: uno REPETIDO (misma fase, etiqueta, bytes y
        // total) no refresca su momento (se conserva cuando Strata lo
        // reportó por primera vez); uno nuevo sí.
        let repeated = self.event.as_ref().is_some_and(|event| {
            event.phase == phase
                && event.label == label
                && event.done_bytes == done_bytes
                && event.total_bytes == total_bytes
        });
        if !repeated {
            self.event = Some(CurrentEvent {
                phase,
                label: label.to_string(),
                done_bytes,
                total_bytes,
                observed_at_ms: at_ms,
            });
        }
        self.publish(self.snapshot(at_ms))
    }

    /// Construye la instantánea del medidor: progreso MOSTRADO (CORRECCIÓN
    /// 3b: máximo entre el mayor evento y la medida del sistema, acotado al
    /// total —monótono por fase+etiqueta—), velocidad medida (media móvil
    /// ~5 s), estado llano y datos de procedencia. `None` si aún no hay
    /// evento real de Strata (sin etiqueta ni total no se fabrica una
    /// fase: la interfaz declara «el instalador todavía no ha reportado
    /// bytes»).
    ///
    /// Sin medición disponible (todavía no hay muestras de E/S) la
    /// instantánea se publica IGUAL con los bytes del evento real y los
    /// campos medidos en 0 (declarado: medición no disponible, nunca se
    /// inventa una cifra).
    fn snapshot(&self, now_ms: u64) -> Option<StrataDownloadProgressDto> {
        let event = self.event.as_ref()?;
        let progress = self
            .trackers
            .iter()
            .find(|(phase, label, _)| *phase == event.phase && *label == event.label)
            .map(|(_, _, progress)| progress)?;
        // Medición disponible: la última muestra (con sus contadores
        // acumulados). Sin muestras: campos medidos en 0 (declarado).
        let (latest_write, latest_read, latest_at, measured_available) = match self.last_sample {
            Some(sample) => (sample.write_bytes, sample.read_bytes, sample.at_ms, true),
            None => (0, 0, 0, false),
        };
        // Progreso MOSTRADO (CORRECCIÓN 3b): máximo entre (a) el mayor
        // done_bytes de Strata y (b) bytes ya presentes al lanzar la fase +
        // escritos medidos desde entonces (ancla del primer evento),
        // ACOTADO al total. Sin ancla (no hay muestras) solo (a). Ambos
        // términos son monotónicos: la barra NUNCA retrocede (un evento
        // repetido o menor no la baja).
        //
        // T1.8: en la fase «Comprobando el archivo» el término medido usa los
        // bytes LEÍDOS desde el inicio de la fase (Strata lee para el SHA-256
        // y no escribe), con la MISMA regla monotónica. Margen declarado: las
        // lecturas cubren todo el árbol (módulos de Python, registros…), por
        // eso el término está acotado al total y nunca retrocede.
        let measured_term = if event.phase == StrataDownloadPhase::Verifying {
            progress.anchor_reads.map(|anchor| {
                progress
                    .anchor_done
                    .saturating_add(latest_read.saturating_sub(anchor))
            })
        } else {
            progress.anchor_writes.map(|anchor| {
                progress
                    .anchor_done
                    .saturating_add(latest_write.saturating_sub(anchor))
            })
        };
        let done_bytes = match measured_term {
            Some(present_plus_written) => monotonic_done_bytes(
                progress.max_event_done,
                present_plus_written,
                progress.total,
            ),
            None => progress.max_event_done.min(progress.total),
        };
        // Procedencia: qué término manda ahora (la medida del sistema manda
        // cuando es mayor que el mayor evento; en empate, el evento).
        let done_source = match measured_term {
            Some(present_plus_written) if present_plus_written > progress.max_event_done => {
                StrataProgressSource::Estimated
            }
            _ => StrataProgressSource::StrataEvent,
        };
        let write_speed = io_moving_speed(&self.samples, now_ms, false);
        let read_speed = io_moving_speed(&self.samples, now_ms, true);
        // Referencia de actividad medida: el último avance; sin avances,
        // el inicio de la medición (declarado: «sin actividad desde que se
        // mide»). Sin medición: 0 (la interfaz cae a la referencia de
        // eventos, declarada).
        let activity_reference = if self.last_activity_ms > 0 {
            self.last_activity_ms
        } else {
            self.samples.first().map_or(0, |sample| sample.at_ms)
        };
        let idle_ms = now_ms.saturating_sub(activity_reference);
        let state = strata_meter_state(
            event.phase,
            done_bytes,
            progress.total,
            write_speed,
            self.peak_write_speed,
            idle_ms,
            measured_available,
        );
        Some(StrataDownloadProgressDto {
            phase: event.phase,
            state,
            label: event.label.clone(),
            done_bytes,
            total_bytes: progress.total,
            done_source,
            observed_at_ms: now_ms,
            last_event_done_bytes: event.done_bytes,
            last_event_at_ms: event.observed_at_ms,
            measured_write_bytes: latest_write,
            measured_read_bytes: latest_read,
            measured_at_ms: latest_at,
            write_speed_bytes_per_sec: write_speed,
            read_speed_bytes_per_sec: read_speed,
            last_activity_ms: activity_reference,
        })
    }

    /// Publica una instantánea (deduplicación: una instantánea idéntica a
    /// la última publicada SALVO el momento de observación NO se
    /// reenvía —si el momento formara parte de la comparación, cada
    /// lectura reenviaría el mismo snapshot; el reloj de 1 s de la
    /// interfaz reevalúa el silencio AUNQUE no llegue nada nuevo—).
    fn publish(
        &mut self,
        dto: Option<StrataDownloadProgressDto>,
    ) -> Option<StrataDownloadProgressDto> {
        let dto = dto?;
        if self
            .last_snapshot
            .as_ref()
            .is_some_and(|previous| same_snapshot_except_moment(previous, &dto))
        {
            return None;
        }
        self.last_snapshot = Some(dto.clone());
        Some(dto)
    }
}

/// ¿Dos instantáneas llevan la MISMA información salvo el momento de
/// observación? (clave de deduplicación del medidor: el momento NO forma
/// parte —ver [`DownloadMeter::publish`]).
fn same_snapshot_except_moment(
    a: &StrataDownloadProgressDto,
    b: &StrataDownloadProgressDto,
) -> bool {
    a.phase == b.phase
        && a.state == b.state
        && a.label == b.label
        && a.done_bytes == b.done_bytes
        && a.total_bytes == b.total_bytes
        && a.done_source == b.done_source
        && a.last_event_done_bytes == b.last_event_done_bytes
        && a.last_event_at_ms == b.last_event_at_ms
        && a.measured_write_bytes == b.measured_write_bytes
        && a.measured_read_bytes == b.measured_read_bytes
        && a.measured_at_ms == b.measured_at_ms
        && a.write_speed_bytes_per_sec == b.write_speed_bytes_per_sec
        && a.read_speed_bytes_per_sec == b.read_speed_bytes_per_sec
        && a.last_activity_ms == b.last_activity_ms
}

/// Progreso de la descarga (bytes de la descarga en curso, etiqueta del
/// instalador y fase derivada): lo que recibe el canal del comando.
///
/// CORRECCIÓN 3 T1.7B (medidor real): entre eventos de Strata la
/// instantánea sigue refrescándose con la medición del sistema (contadores
/// de E/S del job de la descarga: bytes escritos/leídos por todo el árbol,
/// medidos por el kernel cada [`DOWNLOAD_IO_POLL_SECS`]). CORRECCIÓN 3b:
/// el progreso MOSTRADO es MONOTÓNICO —máximo entre el mayor done_bytes
/// recibido de Strata y (bytes ya presentes al lanzar la fase + bytes
/// escritos medidos desde el lanzamiento), acotado al total—: un evento
/// repetido o menor NO baja la barra (evidencia real 2026-12-13); la
/// velocidad es la media móvil de ~5 s de los contadores (estimación
/// declarada: cubren todo el árbol, no solo el archivo del modelo); el
/// estado llano («terminando…», «esperando al servidor») se deriva de
/// datos reales ([`strata_meter_state`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataDownloadProgressDto {
    /// Fase de la descarga derivada de la etiqueta (ver
    /// [`strata_download_phase`]).
    pub phase: StrataDownloadPhase,
    /// Estado LLANO del medidor (actividad normal, tramo final lento,
    /// comprobación, espera al servidor): derivado por el backend de
    /// datos reales (ver [`StrataDownloadState`]). La interfaz lo muestra;
    /// nunca lo recalcula.
    pub state: StrataDownloadState,
    /// Etiqueta de la descarga en curso (la fija el instalador de Strata).
    pub label: String,
    /// Bytes MOSTRADOS como progreso (CORRECCIÓN 3b, MONOTÓNICOS por
    /// fase+etiqueta): máximo entre el mayor done_bytes recibido de Strata
    /// y (bytes ya presentes al lanzar la fase + bytes escritos medidos por
    /// el sistema desde el lanzamiento), acotado al total. NUNCA
    /// retroceden: un evento repetido o menor no los baja.
    pub done_bytes: u64,
    /// Bytes totales de la fase+etiqueta en curso (tope de `done_bytes`).
    pub total_bytes: u64,
    /// Qué término manda ahora en `done_bytes`: el mayor evento de Strata o
    /// la medida del sistema (ver [`StrataProgressSource`]).
    pub done_source: StrataProgressSource,
    /// Momento en que esta instantánea se observó (epoch ms, reloj de la
    /// app): la interfaz calcula con él el tiempo restante (como
    /// estimación) y detecta el silencio sin quedarse congelada.
    pub observed_at_ms: u64,
    /// Bytes CRUDOS del último evento REAL de Strata (0 = todavía no hay
    /// evento real): la procedencia de lo que Strata dijo la última vez. La
    /// regla del progreso mostrado (CORRECCIÓN 3b) usa el MAYOR done_bytes
    /// de la fase (`done_bytes` nunca baja de él).
    pub last_event_done_bytes: u64,
    /// Momento del último evento REAL de Strata (epoch ms; 0 = todavía no
    /// hay evento real).
    pub last_event_at_ms: u64,
    /// Bytes ESCRITOS medidos por el sistema para todo el árbol de la
    /// descarga (job, contadores del kernel, acumulados desde el
    /// lanzamiento). 0 = sin medición disponible (declarado, nunca se
    /// inventa).
    pub measured_write_bytes: u64,
    /// Bytes LEÍDOS medidos por el sistema (mismos contadores: la fase
    /// «Comprobando el archivo» LEE —SHA-256—, no escribe).
    pub measured_read_bytes: u64,
    /// Momento de la última muestra de E/S (epoch ms; 0 = sin muestras).
    pub measured_at_ms: u64,
    /// Velocidad de ESCRITURA medida (bytes/s): media móvil de ~5 s de
    /// los contadores del job. ESTIMACIÓN (los contadores cubren todo el
    /// árbol: sidecar de trozos, registros…). 0 = no calculable (nunca se
    /// inventa una cifra).
    pub write_speed_bytes_per_sec: u64,
    /// Velocidad de LECTURA medida (bytes/s): media móvil ~5 s (la fase
    /// «Comprobando el archivo» muestra esta actividad). 0 = no
    /// calculable.
    pub read_speed_bytes_per_sec: u64,
    /// Momento en que los contadores de E/S avanzaron por última vez
    /// (epoch ms; sin avances, el inicio de la medición). La interfaz
    /// declara el silencio (2 min) SOLO contra esta referencia: si los
    /// contadores avanzan, NUNCA «sin noticias». 0 = sin medición
    /// disponible (la interfaz cae a la referencia de eventos, declarada).
    pub last_activity_ms: u64,
}

/// Informe de una descarga terminada con éxito.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataDownloadReportDto {
    /// Instalación de Strata que hizo la descarga (la del recibo).
    pub installation_id: String,
    /// Familia del modelo descargado.
    pub family: String,
    /// Modelo descargado.
    pub model: String,
    /// Tokens de contexto de la descarga.
    pub context_tokens: u64,
    /// Ruta de la run config escrita por setup (evento `done` del flujo
    /// jsonl; `None` si setup no la escribió —declarado—).
    pub run_config: Option<String>,
    /// Fin de la descarga (epoch ms).
    pub finished_at_ms: u64,
}

/// Error de la descarga con código estable (camelCase) + mensaje llano en
/// español. Los códigos son los del contrato IPC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StrataDownloadError {
    /// Hay OTRA operación de motor en curso (instalación/preparación/otra
    /// descarga): el mensaje declara al ocupante.
    OperationInProgress(UiText),
    /// La instalación pedida no tiene recibo de la app (las instalaciones del
    /// usuario no se tocan nunca).
    NotAppManaged(UiText),
    /// La instalación con recibo no es la de Strata.
    NotStrataInstallation(UiText),
    /// La instalación no trae el runtime incluido (falta `python\python.exe`
    /// o `strata.py`): sin él NO se ejecuta nada.
    BundledRuntimeMissing(UiText),
    /// Familia+modelo fuera del catálogo documentado (fail-closed: no se
    /// improvisan selectores ni cifras).
    UnknownModel(UiText),
    /// Contexto fuera de los límites documentados del setup.
    InvalidContext(UiText),
    /// Tarjeta inexistente en este equipo (CORRECCIÓN 2 T1.7B): el índice
    /// pedido no es el de ninguna GPU NVIDIA detectada (fail-closed: se
    /// rechaza ANTES de lanzar nada).
    InvalidGpuIndex(UiText),
    /// El modelo no está en el equipo (CORRECCIÓN 2 T1.7B): la run config
    /// del modelo no existe en el escaneo —este comando REESCRIBE la
    /// configuración de un modelo YA descargado; nunca lanza descargas—.
    ModelNotPresent(UiText),
    /// Falta la confirmación explícita por contrato (sin ella no se lanza
    /// nada).
    Unconfirmed(UiText),
    /// La descarga documentada no cabe en el espacio libre CONOCIDO del
    /// destino: se rechaza SIN ejecutar nada.
    InsufficientSpace(UiText),
    /// Cancelada por el usuario (colaborativa).
    Cancelled(UiText),
    /// Plazo de inactividad agotado (sin salida durante el plazo): declarado.
    InactivityTimedOut(UiText),
    /// El proceso no pudo lanzarse (error técnico de la capa de procesos).
    SpawnFailed(UiText),
    /// Fallo del instalador de Strata: código de salida + frase llana +
    /// detalle acotado de la ejecución.
    StrataInstallFailed {
        exit_code: u32,
        message: UiText,
        detail: UiText,
    },
    /// Error técnico interno (tarea no completada, salida incoherente).
    Internal(UiText),
}

impl StrataDownloadError {
    /// Código estable del error (contrato IPC).
    pub fn code(&self) -> &'static str {
        match self {
            Self::OperationInProgress(_) => "operationInProgress",
            Self::NotAppManaged(_) => "notAppManaged",
            Self::NotStrataInstallation(_) => "notStrataInstallation",
            Self::BundledRuntimeMissing(_) => "bundledRuntimeMissing",
            Self::UnknownModel(_) => "unknownModel",
            Self::InvalidContext(_) => "invalidContext",
            Self::InvalidGpuIndex(_) => "invalidGpuIndex",
            Self::ModelNotPresent(_) => "modelNotPresent",
            Self::Unconfirmed(_) => "unconfirmed",
            Self::InsufficientSpace(_) => "insufficientSpace",
            Self::Cancelled(_) => "cancelled",
            Self::InactivityTimedOut(_) => "inactivityTimedOut",
            Self::SpawnFailed(_) => "spawnFailed",
            Self::StrataInstallFailed { .. } => "strataInstallFailed",
            Self::Internal(_) => "internal",
        }
    }
}

impl StrataDownloadError {
    /// Texto del error para la interfaz (código y datos; lo redacta el front).
    pub fn text(&self) -> UiText {
        match self {
            Self::OperationInProgress(occupant) => {
                UiText::new("strataDownload.error.inProgress").ui("occupant", occupant.clone())
            }
            Self::NotAppManaged(reason) => {
                UiText::new("strataDownload.error.notAppManaged").ui("reason", reason.clone())
            }
            Self::NotStrataInstallation(reason) => {
                UiText::new("strataDownload.error.notStrata").ui("reason", reason.clone())
            }
            Self::BundledRuntimeMissing(reason) => reason.clone(),
            Self::UnknownModel(reason) => reason.clone(),
            Self::InvalidContext(reason) => reason.clone(),
            Self::InvalidGpuIndex(reason) => reason.clone(),
            Self::ModelNotPresent(reason) => reason.clone(),
            Self::Unconfirmed(reason) => reason.clone(),
            Self::InsufficientSpace(reason) => reason.clone(),
            Self::Cancelled(reason) => reason.clone(),
            Self::InactivityTimedOut(reason) => reason.clone(),
            Self::SpawnFailed(reason) => {
                UiText::new("strataDownload.error.spawn").ui("reason", reason.clone())
            }
            Self::StrataInstallFailed { message, .. } => message.clone(),
            Self::Internal(reason) => {
                UiText::new("strataDownload.error.internal").ui("reason", reason.clone())
            }
        }
    }
}

impl std::fmt::Display for StrataDownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text().fmt(f)
    }
}

/// Error serializado hacia la interfaz: código estable + mensaje llano.
/// `detail` (T1.7B corrección): detalle acotado y SANEADO de la ejecución
/// fallida (código de salida + últimas líneas reales de stdout/stderr del
/// instalador) para el modo AVANZADO; `None` en el resto de rechazos (el
/// mensaje llano basta). Solo se conserva lo que la propia ejecución
/// produjo: nunca se inventa detalle.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataDownloadCommandError {
    pub code: String,
    pub message: UiText,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<UiText>,
}

impl From<StrataDownloadError> for StrataDownloadCommandError {
    fn from(error: StrataDownloadError) -> Self {
        Self {
            code: error.code().to_string(),
            message: error.text(),
            // El detalle real de la ejecución solo existe en el fallo del
            // instalador (código de salida + stdout/stderr acotados); el
            // resto de rechazos no tienen ejecución que detallar.
            detail: match &error {
                StrataDownloadError::StrataInstallFailed { detail, .. } => Some(detail.clone()),
                _ => None,
            },
        }
    }
}

/// Máximo de líneas de detalle que viajan al fallo de la descarga (las ÚLTIMAS:
/// es lo que el modo avanzado necesita para ver qué dijo el instalador).
const DETAIL_MAX_LINES: usize = 20;

/// Últimas líneas NO vacías de un texto, SANEADAS con el mismo criterio que el
/// buffer de registros del supervisor (ANSI/controles retirados por
/// [`LineAssembler`] + secretos redactados por [`redact_secrets`]) y acotadas
/// a `max_lines`: lo que se corta se DECLARA (`true`), nunca se oculta.
fn sanitized_last_lines(text: &str, max_lines: usize) -> (String, bool) {
    let mut assembler = LineAssembler::new();
    let mut lines: Vec<String> = Vec::new();
    for line in assembler.push(text.as_bytes()) {
        lines.push(line.text);
    }
    for line in assembler.finish() {
        lines.push(line.text);
    }
    let non_empty: Vec<String> = lines
        .iter()
        .map(|line| redact_secrets(line.trim_end()).into_owned())
        .filter(|line| !line.trim().is_empty())
        .collect();
    let cut = non_empty.len().saturating_sub(max_lines);
    let tail = non_empty[cut..].join("\n");
    (tail, cut > 0)
}

/// Detalle legible del resultado de una ejecución fallida (código de salida +
/// ÚLTIMAS líneas reales de stdout/stderr, SANEADAS y acotadas; lo truncado y
/// lo cortado se DECLARA, nunca se oculta; mismo criterio que la preparación
/// de T1.5B). Este detalle es el que viaja al modo avanzado del fallo de
/// descarga (T1.7B corrección).
fn execution_detail(result: &TaskResult) -> Vec<UiText> {
    let mut parts = vec![super::prepare::exit_code_part(result.exit_code)];
    for (label, text, truncated) in [
        ("stderr", result.stderr.as_str(), result.stderr_truncated),
        ("stdout", result.stdout.as_str(), result.stdout_truncated),
    ] {
        let (tail, lines_cut) = sanitized_last_lines(text, DETAIL_MAX_LINES);
        if tail.is_empty() {
            continue;
        }
        let part = match (lines_cut, truncated) {
            (false, false) => UiText::new("task.output.stream"),
            (false, true) => UiText::new("task.output.streamTruncated"),
            (true, false) => UiText::new("task.output.streamCut"),
            (true, true) => UiText::new("task.output.streamCutTruncated"),
        };
        parts.push(part.text("label", label).text("text", tail));
    }
    parts
}

/// Las partes del detalle como un solo texto.
fn detail_text(parts: Vec<UiText>) -> UiText {
    UiText::new("task.output.detail").list("parts", parts)
}

// ---------------------------------------------------------------------------
// Núcleo de la descarga (independiente de Tauri para poder probarse)
// ---------------------------------------------------------------------------

/// Construye el observador de salida EN FLUJO de la descarga (la cadena
/// EXACTA que usa [`run_strata_download`], extraída a función propia para
/// que las pruebas de estrés de canales la ejerciten con un hijo falso que
/// escribe mucho por AMBOS conductos).
///
/// Alimenta el parser jsonl PURO con los bytes crudos de los dos conductos
/// (indistinguibles: el setup redirige stdout a stderr y el jsonl viaja por
/// el stdout real; el parser tolera la basura y el truncamiento). Lo que el
/// instalador hace ahora ([`StrataJsonlParser::current`]: su paso y, si los
/// hay, los bytes del archivo) se registra en el medidor
/// ([`DownloadMeter::on_real_event`]) con CUALquier byte de salida que
/// llegue (el parser lo conserva: el registro se repite) y notifica al
/// observador del plan la instantánea publicada (deduplicada por el propio
/// medidor: una instantánea idéntica a la última NO se reenvía; el reloj de
/// 1 s de la interfaz reevalúa el silencio AUNQUE no llegue nada nuevo).
/// Los registros REPETIDOS del mismo evento son IDMPOTENTES en el medidor
/// (CORRECCIÓN 3b: no mueven el ancla ni bajan el máximo —la repetición era
/// una de las causas de la barra que retrocedía—).
pub(crate) fn download_output_observer(
    parser: Arc<Mutex<StrataJsonlParser>>,
    meter: Arc<Mutex<DownloadMeter>>,
    progress_observer: Option<Arc<dyn StrataDownloadObserver>>,
) -> Arc<dyn Fn(&[u8]) + Send + Sync> {
    let feed_parser = Arc::clone(&parser);
    let feed_meter = Arc::clone(&meter);
    Arc::new(move |bytes: &[u8]| {
        let Ok(mut feed_parser) = feed_parser.lock() else {
            return;
        };
        feed_parser.feed(bytes);
        if let Some((phase, label, done_bytes, total_bytes)) = feed_parser.current() {
            let dto = {
                let Ok(mut meter) = feed_meter.lock() else {
                    return;
                };
                meter.on_real_event(phase, label, done_bytes, total_bytes, now_ms())
            };
            if let (Some(dto), Some(observer)) = (dto, progress_observer.as_ref()) {
                observer.progress(dto);
            }
        }
    })
}

/// Ejecuta la descarga documentada por la capa de tareas (inyectable: las
/// pruebas guionizan resultados SIN ejecutar Strata de verdad).
///
/// Contrato (ver cabecera del módulo): runtime incluido de la instalación,
/// entorno saneado + `PYTHONUTF8=1`, sin plazo total, plazo de inactividad
/// [`DOWNLOAD_INACTIVITY_SECS`], cancelación colaborativa y observador de
/// salida EN FLUJO (el parser jsonl consume los bytes de AMBOS conductos).
pub fn run_strata_download(
    plan: &StrataDownloadPlan,
    runner: &dyn TaskRunner,
) -> Result<StrataDownloadReportDto, StrataDownloadError> {
    // Puerta de plataforma (la capa de procesos solo tiene implementación en
    // Windows).
    if !cfg!(windows) {
        return Err(StrataDownloadError::BundledRuntimeMissing(UiText::new(
            "strataDownload.error.windowsOnly",
        )));
    }
    check_cancelled(plan)?;
    // Runtime incluido: intérprete + script presentes (comprobación de solo
    // lectura de metadatos; sin él NO se ejecuta nada —el propio lanzador
    // documentado lo declara: el archive trae su runtime).
    let (python, script) = super::strata::runtime_paths(&plan.install_root);
    if !(std::fs::metadata(&python).is_ok_and(|m| m.is_file())
        && std::fs::metadata(&script).is_ok_and(|m| m.is_file()))
    {
        return Err(StrataDownloadError::BundledRuntimeMissing(UiText::new(
            "strataDownload.error.noBundledRuntime",
        )));
    }
    // Lanzamiento: el comando documentado con el runtime incluido —el vector
    // reproduce `strata.cmd` EXACTAMENTE: el script de entrada es el PRIMER
    // argumento tras el intérprete (`%PY% "%ROOT%\strata.py" %*`; omitirlo era
    // el defecto de la descarga: CPython respondía «can't open file» con código
    // 2). Entorno de lanzamiento de Strata (saneado + UTF-8 del lanzador + las
    // variables de sistema que NVML necesita: ver
    // [`super::strata::launch_environment`]).
    let env = super::strata::launch_environment();
    let mut args = vec![script.to_string_lossy().into_owned()];
    args.extend(download_args(
        plan.row.family,
        plan.row.model,
        plan.context_tokens,
        plan.gpu_index,
    ));
    let mut request = TaskRequest::new(SpawnOptions {
        program: python,
        args,
        working_dir: Some(plan.install_root.clone()),
        hide_window: true,
        env: Some(env),
    });
    // SIN plazo total (la descarga legítima depende del tamaño del modelo y
    // de la red —mismo criterio que `pip install` en T1.5B—); la inactividad
    // queda acotada (el flujo jsonl reporta progreso y reinicia el plazo).
    request.timeout = None;
    request.inactivity_timeout = Some(Duration::from_secs(DOWNLOAD_INACTIVITY_SECS));
    request.cancel = plan.cancel.clone();
    // Parser jsonl compartido con el observador de salida EN FLUJO: el
    // observador recibe los bytes de AMBOS conductos (indistinguibles) y el
    // parser tolera la basura (texto humano de setup) y el truncamiento.
    // Cada instantánea de progreso nueva se notifica al observer del plan
    // (el canal del comando la reenvía; un canal muerto no detiene nada).
    // La cadena completa vive en [`download_output_observer`] (extraída: las
    // pruebas de estrés de canales la ejercitan con un hijo falso que escribe
    // mucho por los dos conductos).
    //
    // CORRECCIÓN 3 T1.7B (medidor real): el MEDIDOR de la descarga combina
    // los eventos reales de Strata con la medición del sistema —contadores
    // de E/S del job (todo el árbol), sondeados por la capa de tareas cada
    // [`DOWNLOAD_IO_POLL_SECS`]—: entre eventos, la barra y la velocidad se
    // refrescan con bytes ESCRITOS medidos (la descarga avanzó aunque el
    // instalador reporte poco: evidencia real 2026-12-12/13). CORRECCIÓN
    // 3b: el progreso mostrado es MONOTÓNICO (máximo entre el mayor evento
    // y la medida, acotado al total: la barra nunca retrocede —evidencia
    // real 2026-12-13—). Sin observador (reescritura de tarjetas) no hay a
    // quién publicar: tampoco se sondea (declarado).
    let parser = Arc::new(Mutex::new(StrataJsonlParser::new()));
    let meter = Arc::new(Mutex::new(DownloadMeter::default()));
    request.on_output = Some(download_output_observer(
        parser.clone(),
        Arc::clone(&meter),
        plan.observer.clone(),
    ));
    if let Some(observer) = plan.observer.clone() {
        request.io_poll_interval = Some(Duration::from_secs(DOWNLOAD_IO_POLL_SECS));
        let feed_meter = Arc::clone(&meter);
        request.io_observer = Some(Arc::new(move |counters: JobIoCounters| {
            let dto = {
                let Ok(mut meter) = feed_meter.lock() else {
                    return;
                };
                meter.on_io_sample(counters, now_ms())
            };
            if let Some(dto) = dto {
                observer.progress(dto);
            }
        }));
    }
    let result = runner
        .run(request)
        .map_err(|error| StrataDownloadError::SpawnFailed(UiText::literal(error.to_string())))?;
    // Cierre del flujo jsonl: la línea parcial que quedó (si la hay) se
    // DECLARA truncada.
    let events_summary = {
        let mut parser = parser.lock().unwrap_or_else(|e| e.into_inner());
        parser.finish();
        (parser.truncated(), parser.garbage_lines())
    };
    if result.timed_out {
        return Err(StrataDownloadError::Internal(UiText::new(
            "strataDownload.reason.unexpectedTimeout",
        )));
    }
    if result.inactivity_timed_out {
        return Err(StrataDownloadError::InactivityTimedOut(
            UiText::new("strataDownload.error.inactivity").int("seconds", DOWNLOAD_INACTIVITY_SECS),
        ));
    }
    if result.cancelled {
        return Err(StrataDownloadError::Cancelled(UiText::new(
            "strataDownload.error.cancelled",
        )));
    }
    let exit_code = result.exit_code.ok_or_else(|| {
        StrataDownloadError::Internal(
            UiText::new("strataDownload.reason.noExitCode")
                .ui("detail", detail_text(execution_detail(&result))),
        )
    })?;
    // Evento done (setup lo emite siempre al terminar por su cuenta): su
    // `run_config` es la ruta de la run config escrita.
    let done = {
        let parser = parser.lock().unwrap_or_else(|e| e.into_inner());
        match parser.done() {
            Some(StrataJsonlEvent::Done {
                exit_code,
                run_config,
            }) => Some((*exit_code, run_config.clone())),
            _ => None,
        }
    };
    // Coherencia del evento done con el código de salida del proceso: si el
    // proceso terminó por sí solo, ambos coinciden (setup emite done con su
    // propio código). Descoherencia = declarado (nunca se improvisa).
    if let Some((done_code, _)) = &done {
        if *done_code as u32 != exit_code {
            return Err(StrataDownloadError::Internal(
                UiText::new("strataDownload.reason.doneMismatch")
                    .int("declared", *done_code)
                    .int("exitCode", exit_code),
            ));
        }
    }
    let (truncated, garbage_lines) = events_summary;
    if exit_code != 0 {
        // Frase llana por código + evento error jsonl (si lo hubo).
        let last_error = {
            let parser = parser.lock().unwrap_or_else(|e| e.into_inner());
            parser.last_error().cloned()
        };
        let message = download_exit_failure(exit_code, last_error.as_ref()).unwrap_or_else(|| {
            UiText::new("strataDownload.setup.unknownExitCode").int("code", exit_code)
        });
        let mut detail = execution_detail(&result);
        if truncated {
            detail.push(UiText::new("task.output.jsonlTruncated"));
        }
        if garbage_lines > 0 {
            detail.push(UiText::new("task.output.humanLines").int("lines", garbage_lines));
        }
        return Err(StrataDownloadError::StrataInstallFailed {
            exit_code,
            message,
            detail: detail_text(detail),
        });
    }
    // Éxito: la run config del evento done (si setup la escribió).
    let run_config = done.and_then(|(_, run_config)| run_config);
    Ok(StrataDownloadReportDto {
        installation_id: plan.installation_id.clone(),
        family: plan.row.family.to_string(),
        model: plan.row.model.to_string(),
        context_tokens: plan.context_tokens,
        run_config,
        finished_at_ms: now_ms(),
    })
}

/// Cancelación colaborativa antes de lanzar (la capa de procesos la recoge
/// entre sondeos durante la ejecución).
fn check_cancelled(plan: &StrataDownloadPlan) -> Result<(), StrataDownloadError> {
    if plan
        .cancel
        .as_deref()
        .is_some_and(|token| token.load(Ordering::SeqCst))
    {
        return Err(StrataDownloadError::Cancelled(UiText::new(
            "strataDownload.error.cancelledBeforeLaunch",
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Manager (plaza propia + plaza compartida de operaciones)
// ---------------------------------------------------------------------------

/// Estado del manager: UNA sola descarga a la vez (la segunda concurrente se
/// rechaza describiendo al ocupante; no se encola ni sustituye).
#[derive(Debug, Default)]
struct StrataDownloadManagerState {
    job: Option<ActiveStrataDownloadJob>,
}

/// Descarga en curso (identidad + cancelación + progreso compartido).
#[derive(Debug)]
struct ActiveStrataDownloadJob {
    installation_id: String,
    family: String,
    model: String,
    started_at_ms: u64,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<StrataDownloadProgressDto>>>,
}

/// Manager de descargas de modelos de Strata: plaza propia (UNA descarga a la
/// vez) + plaza compartida de operaciones de motor (misma exclusión que
/// instalación y preparación).
#[derive(Debug)]
pub struct StrataDownloadManager {
    state: Mutex<StrataDownloadManagerState>,
    gate: Arc<OperationGate>,
}

impl StrataDownloadManager {
    /// Manager sobre la plaza compartida de operaciones de motor.
    pub fn new(gate: Arc<OperationGate>) -> Self {
        Self {
            state: Mutex::new(StrataDownloadManagerState::default()),
            gate,
        }
    }

    /// Intenta reservar las plazas (propia + compartida). `Err` con el
    /// ocupante si hay OTRA operación de motor en curso o si ya hay otra
    /// descarga de modelo. Si procede, devuelve el guard que libera las
    /// plazas al terminar la tarea (aunque termine por pánico).
    pub fn begin(
        &self,
        installation_id: &str,
        family: &str,
        model: &str,
        started_at_ms: u64,
    ) -> Result<StrataDownloadJobGuard<'_>, StrataDownloadError> {
        let mut state = self.lock_state();
        if state.job.is_some() {
            return Err(StrataDownloadError::OperationInProgress(UiText::new(
                "operation.label.otherStrataModel",
            )));
        }
        match self.gate.try_acquire(OperationKind::StrataModel) {
            Ok(()) => {}
            Err(occupant) => {
                return Err(StrataDownloadError::OperationInProgress(occupant.label()));
            }
        }
        let job = ActiveStrataDownloadJob {
            installation_id: installation_id.to_string(),
            family: family.to_string(),
            model: model.to_string(),
            started_at_ms,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(None)),
        };
        let handle = StrataDownloadJobHandle {
            cancel: Arc::clone(&job.cancel),
            progress: Arc::clone(&job.progress),
        };
        state.job = Some(job);
        Ok(StrataDownloadJobGuard {
            manager: self,
            handle,
        })
    }

    /// Pide la cancelación de la descarga en curso (señal colaborativa: la
    /// capa de procesos la recoge entre sondeos). `false` si no había descarga
    /// en curso.
    pub fn cancel(&self) -> bool {
        let state = self.lock_state();
        match &state.job {
            Some(job) => {
                job.cancel.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// Estado actual (lo que devuelve `strata_model_download_status`):
    /// permite el remontaje de la interfaz sin esperar el siguiente evento.
    pub fn status(&self) -> StrataDownloadStatusDto {
        let state = self.lock_state();
        match &state.job {
            None => StrataDownloadStatusDto {
                in_progress: false,
                installation_id: None,
                family: None,
                model: None,
                started_at_ms: None,
                progress: None,
            },
            Some(job) => StrataDownloadStatusDto {
                in_progress: true,
                installation_id: Some(job.installation_id.clone()),
                family: Some(job.family.clone()),
                model: Some(job.model.clone()),
                started_at_ms: Some(job.started_at_ms),
                progress: job
                    .progress
                    .lock()
                    .ok()
                    .and_then(|snapshot| snapshot.clone()),
            },
        }
    }

    /// Libera las plazas propia Y compartida (lo llama el `Drop` del guard).
    fn finish(&self) {
        self.lock_state().job = None;
        self.gate.release();
    }

    /// Bloquea el estado recuperándose de un mutex envenenado (un pánico
    /// dentro del manager no deja las plazas inutilizables para siempre).
    fn lock_state(&self) -> std::sync::MutexGuard<'_, StrataDownloadManagerState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Plaza reservada de una descarga en curso: token de cancelación +
/// instantánea de progreso compartida. La libera el `Drop` del guard (aunque
/// la tarea muera por pánico: las plazas nunca quedan ocupadas de más).
#[derive(Debug)]
pub struct StrataDownloadJobGuard<'a> {
    manager: &'a StrataDownloadManager,
    /// Plaza reservada (la consume la tarea de descarga).
    pub handle: StrataDownloadJobHandle,
}

/// Plaza de una descarga en curso (identidad + cancelación + progreso).
#[derive(Debug)]
pub struct StrataDownloadJobHandle {
    /// Token de cancelación colaborativa.
    pub cancel: Arc<AtomicBool>,
    /// Instantánea compartida de progreso (la registra el observador; la lee
    /// [`StrataDownloadManager::status`]).
    pub progress: Arc<Mutex<Option<StrataDownloadProgressDto>>>,
}

impl std::ops::Deref for StrataDownloadJobGuard<'_> {
    type Target = StrataDownloadJobHandle;
    fn deref(&self) -> &Self::Target {
        &self.handle
    }
}

impl Drop for StrataDownloadJobGuard<'_> {
    fn drop(&mut self) {
        self.manager.finish();
    }
}

/// Estado de la descarga en curso (lo que devuelve
/// `strata_model_download_status`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataDownloadStatusDto {
    /// Hay una descarga de modelo en curso.
    pub in_progress: bool,
    /// Instalación de Strata que descarga.
    pub installation_id: Option<String>,
    /// Familia del modelo en descarga.
    pub family: Option<String>,
    /// Modelo en descarga.
    pub model: Option<String>,
    /// Inicio de la descarga en curso (epoch ms).
    pub started_at_ms: Option<u64>,
    /// Último progreso conocido (bytes de la descarga en curso): permite
    /// recuperar el estado sin esperar el siguiente evento del canal.
    pub progress: Option<StrataDownloadProgressDto>,
}

// ---------------------------------------------------------------------------
// Comandos IPC (la interfaz solo envía identificadores y la confirmación)
// ---------------------------------------------------------------------------

/// Observador del comando: registra el progreso en la instantánea compartida
/// del manager (remontaje) y lo envía por el canal de la invocación. Un canal
/// muerto NO es un error que detenga la descarga (un remontaje recupera el
/// estado).
struct StrataChannelObserver {
    channel: Option<tauri::ipc::Channel<StrataDownloadProgressDto>>,
    snapshot: Arc<Mutex<Option<StrataDownloadProgressDto>>>,
}

impl StrataDownloadObserver for StrataChannelObserver {
    fn progress(&self, progress: StrataDownloadProgressDto) {
        if let Ok(mut snapshot) = self.snapshot.lock() {
            *snapshot = Some(progress.clone());
        }
        if let Some(channel) = &self.channel {
            let _ = channel.send(progress);
        }
    }
}

/// Comando IPC: descarga un modelo documentado de Strata vía `strata install`
/// (T1.7B-1). La interfaz solo envía el identificador de instalación, los
/// selectores, el contexto y la CONFIRMACIÓN explícita: la ruta del runtime
/// incluido, el entorno, los plazos y la carpeta de datos los resuelve Rust.
///
/// CORRECCIÓN 2 T1.7B: `gpu_index` opcional —el índice nvidia-smi de UNA
/// tarjeta, validado contra las GPUs detectadas del equipo (`invalidGpuIndex`
/// si no existe)—. Sin él, el setup aplica su política documentada (varias
/// tarjetas si pueden compartir el modelo).
///
/// Fail-closed: solo familias/modelos del catálogo documentado
/// (`unknownModel`), contexto acotado a los límites del setup
/// (`invalidContext`), sin confirmación explícita no se lanza nada
/// (`unconfirmed`), espacio conocido insuficiente → rechazo SIN ejecutar nada
/// (`insufficientSpace`), UNA sola operación de motor a la vez
/// (`operationInProgress`). La descarga NUNCA borra modelos ajenos.
///
/// T0.I3.3-B: en la compilación experimental el comando NO se registra (el
/// `invoke_handler` solo contiene los comandos `experimental_*`); el cuerpo
/// sigue compilado y `allow(dead_code)` (activa solo con la feature) declara
/// la exclusión deliberada sin tocar la compilación normal.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn strata_model_download(
    app: tauri::AppHandle,
    manager: State<'_, StrataDownloadManager>,
    cache: State<'_, crate::system::cache::SystemFactsCache>,
    installation_id: String,
    family: String,
    model: String,
    context_tokens: u64,
    gpu_index: Option<u32>,
    confirmed: bool,
    on_progress: tauri::ipc::Channel<StrataDownloadProgressDto>,
) -> Result<StrataDownloadReportDto, StrataDownloadCommandError> {
    let report = run_strata_download_command(
        &app,
        &manager,
        &cache,
        &installation_id,
        &family,
        &model,
        context_tokens,
        gpu_index,
        confirmed,
        on_progress,
    )
    .await;
    report.map_err(StrataDownloadCommandError::from)
}

/// Valida el contrato de la descarga (PURE y testeable): confirmación
/// explícita + selectores del catálogo documentado + contexto acotado a los
/// límites del setup. Devuelve la fila del catálogo validada.
pub fn validate_download_request(
    family: &str,
    model: &str,
    context_tokens: u64,
    confirmed: bool,
) -> Result<&'static StrataModelRow, StrataDownloadError> {
    // Contrato de confirmación explícita: sin ella NO se lanza nada (la
    // interfaz debe mostrar antes qué se descarga y cuánto).
    if !confirmed {
        return Err(StrataDownloadError::Unconfirmed(UiText::new(
            "strataDownload.error.unconfirmed",
        )));
    }
    // Selectores del CATÁLOGO documentado (fail-closed: cualquier otro se
    // rechaza; no se improvisan selectores ni cifras).
    let row = StrataModelRow::find(family, model).ok_or_else(|| {
        StrataDownloadError::UnknownModel(
            UiText::new("strataDownload.error.unknownModel")
                .text("family", family.to_string())
                .text("model", model.to_string()),
        )
    })?;
    // Contexto acotado a los límites documentados del setup (rango de
    // pantalla 8K–512K verificado en el código instalado).
    let context_min = u64::from(super::strata_service::CONTEXT_MIN_TOKENS);
    let context_max = u64::from(super::strata_service::CONTEXT_MAX_TOKENS);
    if !(context_min..=context_max).contains(&context_tokens) {
        return Err(StrataDownloadError::InvalidContext(
            UiText::new("strataDownload.error.invalidContext")
                .int("tokens", context_tokens)
                .int("minimum", context_min)
                .int("maximum", context_max),
        ));
    }
    Ok(row)
}

/// Comprobación de espacio PREVIA (PURE): la descarga TOTAL documentada de la
/// fila, más la copia que escribe el instalador en equipos con poca RAM
/// ([`StrataModelRow::low_ram_copy_gb`]), frente al espacio libre CONOCIDO del volumen de la carpeta de datos
/// de Strata. Si SE SABE que no cabe → `insufficientSpace` (sin ejecutar
/// nada); espacio o cifras desconocidos NO bloquean (misma política que la
/// preparación de T1.5B: solo se rechaza cuando SE SABE que no cabe).
pub fn check_space_before(
    row: &StrataModelRow,
    free_bytes: Option<u64>,
    ram_total_bytes: Option<u64>,
) -> Result<(), StrataDownloadError> {
    let Some(total_gb) = row.download_total_gb() else {
        return Ok(()); // sin cifras documentadas: no se puede comprobar, no bloquea.
    };
    let Some(free_bytes) = free_bytes else {
        return Ok(()); // espacio desconocido: no bloquea (declarado en el catálogo).
    };
    let needed_gb = total_gb + row.low_ram_copy_gb(ram_total_bytes).unwrap_or(0.0);
    let free_gb = free_bytes as f64 / 1_000_000_000.0;
    if free_gb < needed_gb {
        return Err(StrataDownloadError::InsufficientSpace(
            UiText::new("strataDownload.error.insufficientSpace")
                .num("needed", needed_gb)
                .num("free", free_gb),
        ));
    }
    Ok(())
}

/// Valida la tarjeta pedida (CORRECCIÓN 2 T1.7B, PURO): `None` = el setup
/// aplica su política documentada (sin tarjeta fijada por la app).
/// `Some(n)`: `n` debe ser el índice de una GPU NVIDIA DETECTADA en este
/// equipo (la numeración nvidia-smi que reporta el sondeo de GPUs de la app,
/// la misma que usa `--gpu` del setup instalado). Fail-closed: un índice que
/// no existe en el equipo se rechaza ANTES de lanzar nada.
pub fn validate_gpu_index(
    gpu_index: Option<u32>,
    gpus: &[super::system_facts::GpuFacts],
) -> Result<Option<u32>, StrataDownloadError> {
    match gpu_index {
        None => Ok(None),
        Some(index) => {
            let detected = gpus.iter().any(|gpu| {
                gpu.index == index && gpu.vendor == super::system_facts::GpuVendor::Nvidia
            });
            if detected {
                Ok(Some(index))
            } else {
                Err(StrataDownloadError::InvalidGpuIndex(
                    UiText::new("strataDownload.error.invalidGpu").int("index", index),
                ))
            }
        }
    }
}

/// Cuerpo del comando (separado del wrapper IPC para que el error tipado
/// viaje sin anotaciones repetidas): validaciones de contrato, localización
/// del recibo, runtime, espacio previo y ejecución en el pool de bloqueo.
async fn run_strata_download_command(
    app: &tauri::AppHandle,
    manager: &StrataDownloadManager,
    cache: &crate::system::cache::SystemFactsCache,
    installation_id: &str,
    family: &str,
    model: &str,
    context_tokens: u64,
    gpu_index: Option<u32>,
    confirmed: bool,
    on_progress: tauri::ipc::Channel<StrataDownloadProgressDto>,
) -> Result<StrataDownloadReportDto, StrataDownloadError> {
    // 1–3. Contrato de la descarga (PURE): confirmación + selectores +
    //    contexto.
    let row = validate_download_request(family, model, context_tokens, confirmed)?;
    // 3b. Tarjeta pedida (CORRECCIÓN 2 T1.7B): validada contra las GPUs
    //    NVIDIA detectadas del equipo (fail-closed antes de lanzar nada).
    let (gpu_index, ram_total_bytes) = {
        let cached = crate::system::ipc::resolve_system_facts(app, cache, false)
            .await
            .map_err(|error| StrataDownloadError::Internal(error))?;
        (
            validate_gpu_index(gpu_index, &cached.facts.gpus)?,
            cached.facts.ram_total_bytes,
        )
    };
    // 4. Recibo de la instalación de Strata hecha por la app (las
    //    instalaciones del usuario no se tocan nunca).
    let base = super::install::resolve_install_base(app)
        .map_err(|error| StrataDownloadError::NotAppManaged(error.text()))?;
    let root = super::install::engines_root(&base);
    let receipt = tauri::async_runtime::spawn_blocking({
        let root = root.clone();
        let installation_id = installation_id.to_string();
        move || super::install::locate_installation(&root, &installation_id)
    })
    .await
    .map_err(|error| {
        StrataDownloadError::Internal(
            UiText::new("strataDownload.reason.taskFailed").text("error", error.to_string()),
        )
    })?
    .map_err(|error| StrataDownloadError::NotAppManaged(error.text()))?;
    if receipt.engine_id != super::strata::ENGINE_ID {
        return Err(StrataDownloadError::NotStrataInstallation(
            UiText::new("strataDownload.reason.otherEngine")
                .text("installation", installation_id.to_string())
                .text("engine", receipt.engine_id.to_string()),
        ));
    }
    let install_root = PathBuf::from(&receipt.install_dir);
    // 5. Comprobación de espacio PREVIA sobre la carpeta de datos de Strata
    //    (resuelta como Strata la resuelve —solo lectura—): si SE SABE que la
    //    descarga documentada no cabe, se rechaza SIN ejecutar nada.
    let data_folder_free = tauri::async_runtime::spawn_blocking(|| {
        let scan = super::strata_models::scan_models();
        let folder = PathBuf::from(&scan.data_folder.path);
        crate::system::real::probe_volume_at(&folder).free_bytes
    })
    .await
    .map_err(|error| {
        StrataDownloadError::Internal(
            UiText::new("strataDownload.reason.taskFailed").text("error", error.to_string()),
        )
    })?;
    check_space_before(row, data_folder_free, ram_total_bytes)?;
    // 6. Plazas (propia + compartida) y ejecución en el pool de bloqueo.
    let guard = manager.begin(installation_id, family, model, now_ms())?;
    let downloads = tauri::Manager::state::<super::model_downloads::ModelDownloadsState>(app);
    downloads.started();
    let observer = Arc::new(StrataChannelObserver {
        channel: Some(on_progress),
        snapshot: Arc::clone(&guard.progress),
    });
    let plan = StrataDownloadPlan {
        installation_id: installation_id.to_string(),
        install_root,
        row,
        context_tokens,
        gpu_index,
        cancel: Some(Arc::clone(&guard.cancel)),
        observer: Some(observer),
    };
    let result =
        tauri::async_runtime::spawn_blocking(move || run_strata_download(&plan, &RealTaskRunner))
            .await
            .map_err(|error| {
                StrataDownloadError::Internal(
                    UiText::new("strataDownload.reason.taskFailed")
                        .text("error", error.to_string()),
                )
            })
            .and_then(|result| result);
    // Antes de liberar la plaza: la interfaz nunca ve «ni en curso ni
    // terminada».
    downloads.finished(
        super::model_downloads::DownloadTargetDto::strata(family, model),
        result
            .as_ref()
            .err()
            .map(|error| (error.code(), error.text())),
        now_ms(),
    );
    // El guard libera las plazas al caer (éxito, error o unwind).
    drop(guard);
    result
}

/// Comando IPC: cancela la descarga en curso (colaborativa: la capa de
/// procesos la recoge entre sondeos). Devuelve `true` si había descarga que
/// cancelar; `false` si no había ninguna en curso.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_model_download_cancel(manager: State<'_, StrataDownloadManager>) -> bool {
    manager.cancel()
}

/// Comando IPC: estado de la descarga en curso (remontaje de la interfaz: qué
/// modelo se está descargando + último progreso conocido). Solo lectura del
/// manager.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub fn strata_model_download_status(
    manager: State<'_, StrataDownloadManager>,
) -> StrataDownloadStatusDto {
    manager.status()
}

/// Comando IPC: aplica la elección de tarjetas a la run config de un modelo
/// YA descargado (CORRECCIÓN 2 T1.7B): el comando documentado
/// (`strata install ... [--gpu N] ... --yes --no-start --output jsonl`)
/// reescribe la run config SIN volver a descargar (el modelo ya está: la
/// lógica propia de Strata conserva lo que existe —verificado de solo
/// lectura en el setup instalado y en ejecución real 2026-12-12: «already
/// downloaded» + run config reescrita y `done`—).
///
/// Comprobación PREVIA de solo lectura: la run config del modelo debe
/// existir en el escaneo (`modelNotPresent`: este comando NUNCA lanza una
/// descarga). Comparte la plaza de operaciones de motor (exclusión mutua con
/// descargas, instalaciones y preparaciones). Devuelve el MISMO informe que
/// la descarga (identidad + run config reescrita): es la MISMA ejecución
/// documentada, sin descarga.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn strata_model_cards(
    app: tauri::AppHandle,
    gate: State<'_, Arc<OperationGate>>,
    cache: State<'_, crate::system::cache::SystemFactsCache>,
    installation_id: String,
    family: String,
    model: String,
    context_tokens: u64,
    gpu_index: Option<u32>,
    confirmed: bool,
) -> Result<StrataDownloadReportDto, StrataDownloadCommandError> {
    let report = run_strata_cards_command(
        &app,
        &gate,
        &cache,
        &installation_id,
        &family,
        &model,
        context_tokens,
        gpu_index,
        confirmed,
    )
    .await;
    report.map_err(StrataDownloadCommandError::from)
}

/// Cuerpo del comando de tarjetas (separado del wrapper IPC): contrato,
/// tarjeta validada, recibo, presencia del modelo (solo lectura), plaza
/// compartida y ejecución del comando documentado en el pool de bloqueo.
async fn run_strata_cards_command(
    app: &tauri::AppHandle,
    gate: &Arc<OperationGate>,
    cache: &crate::system::cache::SystemFactsCache,
    installation_id: &str,
    family: &str,
    model: &str,
    context_tokens: u64,
    gpu_index: Option<u32>,
    confirmed: bool,
) -> Result<StrataDownloadReportDto, StrataDownloadError> {
    // 1. Contrato (el mismo de la descarga): confirmación + selectores +
    //    contexto.
    let row = validate_download_request(family, model, context_tokens, confirmed)?;
    // 2. Tarjeta pedida: validada contra las GPUs NVIDIA detectadas del
    //    equipo (fail-closed antes de lanzar nada).
    let gpu_index = {
        let cached = crate::system::ipc::resolve_system_facts(app, cache, false)
            .await
            .map_err(|error| StrataDownloadError::Internal(error))?;
        validate_gpu_index(gpu_index, &cached.facts.gpus)?
    };
    // 3. Recibo de la instalación de Strata hecha por la app (las
    //    instalaciones del usuario no se tocan nunca).
    let base = super::install::resolve_install_base(app)
        .map_err(|error| StrataDownloadError::NotAppManaged(error.text()))?;
    let root = super::install::engines_root(&base);
    let receipt = tauri::async_runtime::spawn_blocking({
        let root = root.clone();
        let installation_id = installation_id.to_string();
        move || super::install::locate_installation(&root, &installation_id)
    })
    .await
    .map_err(|error| {
        StrataDownloadError::Internal(
            UiText::new("strataDownload.reason.rewriteFailed").text("error", error.to_string()),
        )
    })?
    .map_err(|error| StrataDownloadError::NotAppManaged(error.text()))?;
    if receipt.engine_id != super::strata::ENGINE_ID {
        return Err(StrataDownloadError::NotStrataInstallation(
            UiText::new("strataDownload.reason.otherEngine")
                .text("installation", installation_id.to_string())
                .text("engine", receipt.engine_id.to_string()),
        ));
    }
    let install_root = PathBuf::from(&receipt.install_dir);
    // 4. Presencia del modelo (SOLO LECTURA): la run config del modelo debe
    //    existir en el escaneo. Este comando reescribe la configuración de
    //    un modelo YA descargado: si no está, se DECLARA (nunca lanza una
    //    descarga).
    let present = tauri::async_runtime::spawn_blocking(move || {
        let scan = super::strata_models::scan_models();
        super::strata_models::find_run_config_for_row(&scan.run_configs, row).is_some()
    })
    .await
    .map_err(|error| {
        StrataDownloadError::Internal(
            UiText::new("strataDownload.reason.rewriteFailed").text("error", error.to_string()),
        )
    })?;
    if !present {
        return Err(StrataDownloadError::ModelNotPresent(
            UiText::new("strataDownload.error.modelNotPresent")
                .text("family", family.to_string())
                .text("model", model.to_string()),
        ));
    }
    // 5. Plaza compartida de operaciones de motor (misma exclusión que
    //    descargas e instalaciones): la ejecución es el comando documentado
    //    (mismo núcleo que la descarga; el modelo ya está, no se descarga).
    match gate.try_acquire(OperationKind::StrataModel) {
        Ok(()) => {}
        Err(occupant) => {
            return Err(StrataDownloadError::OperationInProgress(occupant.label()));
        }
    }
    let plan = StrataDownloadPlan {
        installation_id: installation_id.to_string(),
        install_root,
        row,
        context_tokens,
        gpu_index,
        cancel: None,
        observer: None,
    };
    let result =
        tauri::async_runtime::spawn_blocking(move || run_strata_download(&plan, &RealTaskRunner))
            .await
            .map_err(|error| {
                StrataDownloadError::Internal(
                    UiText::new("strataDownload.reason.rewriteFailed")
                        .text("error", error.to_string()),
                )
            });
    gate.release();
    // 6. La ejecución es la misma que la descarga; el error de inactividad se
    //    dice en los términos de este paso (no hubo descarga).
    match result {
        Ok(Ok(report)) => Ok(report),
        Ok(Err(StrataDownloadError::InactivityTimedOut(_))) => {
            Err(StrataDownloadError::InactivityTimedOut(
                UiText::new("strataDownload.error.rewriteInactivity")
                    .int("seconds", DOWNLOAD_INACTIVITY_SECS),
            ))
        }
        Ok(Err(error)) => Err(error),
        Err(error) => Err(error),
    }
}

// ---------------------------------------------------------------------------
// Pruebas (NUNCA se lanza Strata ni se descarga nada de verdad: dobles
// guionizados de la capa de tareas)
// ---------------------------------------------------------------------------

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("strataDownload.setup.noSpace", &[]),
    UiCode::new(
        "strataDownload.setup.noSpaceMessage",
        &[("message", ParamKind::Text)],
    ),
    UiCode::new(
        "strataDownload.setup.noSpaceFigures",
        &[
            ("free", ParamKind::Number),
            ("needed", ParamKind::Number),
            ("path", ParamKind::Text),
        ],
    ),
    UiCode::new("strataDownload.setup.interrupted", &[]),
    UiCode::new("strataDownload.setup.failed", &[]),
    UiCode::new(
        "strataDownload.setup.failedMessage",
        &[("message", ParamKind::Text)],
    ),
    UiCode::new("strataDownload.setup.badArguments", &[]),
    UiCode::new(
        "strataDownload.setup.refusedMessage",
        &[("message", ParamKind::Text)],
    ),
    UiCode::new("strataDownload.setup.refused", &[]),
    UiCode::new(
        "strataDownload.error.inProgress",
        &[("occupant", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataDownload.error.notAppManaged",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataDownload.error.notStrata",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataDownload.error.spawn",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataDownload.error.internal",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("strataDownload.error.windowsOnly", &[]),
    UiCode::new("strataDownload.error.noBundledRuntime", &[]),
    UiCode::new("strataDownload.reason.unexpectedTimeout", &[]),
    UiCode::new(
        "strataDownload.error.inactivity",
        &[("seconds", ParamKind::Int)],
    ),
    UiCode::new("strataDownload.error.cancelled", &[]),
    UiCode::new(
        "strataDownload.reason.noExitCode",
        &[("detail", ParamKind::UiText)],
    ),
    UiCode::new(
        "strataDownload.reason.doneMismatch",
        &[("declared", ParamKind::Int), ("exitCode", ParamKind::Int)],
    ),
    UiCode::new(
        "strataDownload.setup.unknownExitCode",
        &[("code", ParamKind::Int)],
    ),
    UiCode::new("task.output.jsonlTruncated", &[]),
    UiCode::new("task.output.humanLines", &[("lines", ParamKind::Int)]),
    UiCode::new("strataDownload.error.cancelledBeforeLaunch", &[]),
    UiCode::new("operation.label.otherStrataModel", &[]),
    UiCode::new("strataDownload.error.unconfirmed", &[]),
    UiCode::new(
        "strataDownload.error.unknownModel",
        &[("family", ParamKind::Text), ("model", ParamKind::Text)],
    ),
    UiCode::new(
        "strataDownload.error.invalidContext",
        &[
            ("tokens", ParamKind::Int),
            ("minimum", ParamKind::Int),
            ("maximum", ParamKind::Int),
        ],
    ),
    UiCode::new(
        "strataDownload.error.insufficientSpace",
        &[("needed", ParamKind::Number), ("free", ParamKind::Number)],
    ),
    UiCode::new(
        "strataDownload.error.invalidGpu",
        &[("index", ParamKind::Int)],
    ),
    UiCode::new(
        "strataDownload.reason.taskFailed",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "strataDownload.reason.otherEngine",
        &[
            ("installation", ParamKind::Text),
            ("engine", ParamKind::Text),
        ],
    ),
    UiCode::new(
        "strataDownload.reason.rewriteFailed",
        &[("error", ParamKind::Text)],
    ),
    UiCode::new(
        "strataDownload.error.modelNotPresent",
        &[("family", ParamKind::Text), ("model", ParamKind::Text)],
    ),
    UiCode::new(
        "strataDownload.error.rewriteInactivity",
        &[("seconds", ParamKind::Int)],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    // ── Parser jsonl PURO ────────────────────────────────────────────────

    #[test]
    fn el_parser_reconoce_todos_los_eventos_documentados() {
        let stream = concat!(
            "{\"schema_version\":1,\"event\":\"step\",\"n\":1,\"title\":\"Comprobar\"}\n",
            "{\"schema_version\":1,\"event\":\"ok\",\"message\":\"Hecho\"}\n",
            "{\"schema_version\":1,\"event\":\"warning\",\"message\":\"Aviso\"}\n",
            "{\"schema_version\":1,\"event\":\"progress\",\"label\":\"modelo\",\"done_bytes\":1000,\"total_bytes\":2000}\n",
            "{\"schema_version\":1,\"event\":\"error\",\"message\":\"falló\",\"exit_code\":1,\"kind\":\"no_space\",\"free_bytes\":100,\"needed_bytes\":200,\"path\":\"C:\\\\ficticio\"}\n",
            "{\"schema_version\":1,\"event\":\"done\",\"exit_code\":1,\"run_config\":null}\n",
        );
        let mut parser = StrataJsonlParser::new();
        parser.feed(stream.as_bytes());
        parser.finish();
        assert_eq!(parser.events().len(), 6);
        assert!(matches!(
            &parser.events()[0],
            StrataJsonlEvent::Step { n: 1, title } if title == "Comprobar"
        ));
        assert!(matches!(
            &parser.events()[1],
            StrataJsonlEvent::Ok { message } if message == "Hecho"
        ));
        assert!(matches!(
            &parser.events()[2],
            StrataJsonlEvent::Warning { message } if message == "Aviso"
        ));
        assert!(matches!(
            &parser.events()[3],
            StrataJsonlEvent::Progress { label, done_bytes: 1000, total_bytes: 2000 } if label == "modelo"
        ));
        match &parser.events()[4] {
            StrataJsonlEvent::Error {
                message,
                exit_code,
                kind,
                free_bytes,
                needed_bytes,
                path,
                ..
            } => {
                assert_eq!(message, "falló");
                assert_eq!(*exit_code, Some(1));
                assert_eq!(kind.as_deref(), Some("no_space"));
                assert_eq!(*free_bytes, Some(100));
                assert_eq!(*needed_bytes, Some(200));
                assert_eq!(path.as_deref(), Some("C:\\ficticio"));
            }
            other => panic!("evento 4: {other:?}"),
        }
        assert!(matches!(
            parser.done(),
            Some(StrataJsonlEvent::Done {
                exit_code: 1,
                run_config: None
            })
        ));
        assert_eq!(parser.garbage_lines(), 0);
        assert!(!parser.truncated());
    }

    #[test]
    fn el_parser_tolera_basura_humana_y_sigue_parseando() {
        // El setup en modo jsonl redirige stdout a stderr: el observador
        // recibe AMBOS conductos indistinguibles (texto humano mezclado).
        let stream = concat!(
            "=== Step 1: Comprobar ===\n",
            "{\"schema_version\":1,\"event\":\"ok\",\"message\":\"Hecho\"}\n",
            "  [!]  un aviso humano\n",
            "{\"schema_version\":1,\"event\":\"done\",\"exit_code\":0,\"run_config\":\"C:\\\\ficticio\\\\strata-x.json\"}\n",
            "línea cualquier\0con binarios\n",
        );
        let mut parser = StrataJsonlParser::new();
        parser.feed(stream.as_bytes());
        parser.finish();
        // Basura contada (3 líneas no jsonl válidas), eventos reconocidos 2.
        assert_eq!(parser.garbage_lines(), 3);
        assert_eq!(parser.events().len(), 2);
        assert!(matches!(
            parser.done(),
            Some(StrataJsonlEvent::Done { exit_code: 0, run_config: Some(p) }) if p == "C:\\ficticio\\strata-x.json"
        ));
    }

    #[test]
    fn el_parser_declara_el_truncamiento_y_no_derrumba() {
        let mut parser = StrataJsonlParser::new();
        parser.feed(b"{\"schema_version\":1,\"event\":\"ok\",\"message\":\"Par");
        parser.finish();
        assert!(parser.truncated(), "la línea parcial se DECLARA");
        assert!(parser.events().is_empty());
        // Tras el truncamiento, las líneas completas siguientes se parsean
        // con normalidad (el flujo no se contamina).
        parser.feed(b"{\"schema_version\":1,\"event\":\"ok\",\"message\":\"Otra\"}\n");
        assert_eq!(parser.events().len(), 1);
        assert_eq!(parser.garbage_lines(), 0);
    }

    #[test]
    fn el_parser_trocea_utf8_entre_entradas() {
        // Un trozo puede partir un carácter UTF-8: solo se parsea la línea
        // completa (terminada en \n); los bytes parciales se acumulan.
        let mut parser = StrataJsonlParser::new();
        let full = "{\"schema_version\":1,\"event\":\"ok\",\"message\":\"Hecho — guión largo\"}\n";
        let bytes = full.as_bytes();
        parser.feed(&bytes[..30]);
        assert!(parser.events().is_empty());
        parser.feed(&bytes[30..]);
        assert_eq!(parser.events().len(), 1);
        assert!(matches!(
            &parser.events()[0],
            StrataJsonlEvent::Ok { message } if message.contains("guión largo")
        ));
    }

    #[test]
    fn el_parser_declara_esquemas_ajenos() {
        let stream = concat!(
            "{\"schema_version\":2,\"event\":\"ok\",\"message\":\"x\"}\n",
            "{\"schema_version\":1,\"event\":\"evento-desconocido\"}\n",
            "{\"schema_version\":1,\"event\":\"ok\"}\n",
            "[1,2,3]\n",
        );
        let mut parser = StrataJsonlParser::new();
        parser.feed(stream.as_bytes());
        parser.finish();
        // Todas basura declarada: esquema ajeno, evento desconocido, campo
        // faltante y no-objeto.
        assert_eq!(parser.garbage_lines(), 4);
        assert!(parser.events().is_empty());
    }

    // ── Frases llanas por código de salida ───────────────────────────────

    #[test]
    fn las_frases_llanas_cubren_los_códigos_verificados() {
        // 1 + no_space con cifras: la frase lleva GB y la ruta.
        let error = StrataJsonlEvent::Error {
            message: "sin espacio".to_string(),
            exit_code: Some(1),
            kind: Some("no_space".to_string()),
            hint: None,
            free_bytes: Some(5_000_000_000),
            needed_bytes: Some(71_600_000_000),
            path: Some(r"C:\ficticio\Strata-data\models".to_string()),
        };
        let phrase = download_exit_failure(1, Some(&error)).expect("frase no_space");
        assert!(
            phrase.has("strataDownload.setup.noSpaceFigures"),
            "{phrase}"
        );
        assert!(phrase.carries("5") && phrase.carries("71.6"), "{phrase}");
        assert!(
            phrase.carries(r"C:\ficticio\Strata-data\models"),
            "{phrase}"
        );
        // 1 + interrupted.
        let error = StrataJsonlEvent::Error {
            message: "stopped".to_string(),
            exit_code: Some(1),
            kind: Some("interrupted".to_string()),
            hint: None,
            free_bytes: None,
            needed_bytes: None,
            path: None,
        };
        let phrase = download_exit_failure(1, Some(&error)).expect("frase interrupted");
        assert!(phrase.has("strataDownload.setup.interrupted"), "{phrase}");
        // 1 genérico sin evento error.
        let phrase = download_exit_failure(1, None).expect("frase genérica");
        assert!(phrase.has("strataDownload.setup.failed"), "{phrase}");
        // 2 argparse.
        let phrase = download_exit_failure(2, None).expect("frase argparse");
        assert!(phrase.has("strataDownload.setup.badArguments"), "{phrase}");
        // 5 con mensaje del evento y sin él.
        let error = StrataJsonlEvent::Error {
            message: "this folder has no installer".to_string(),
            exit_code: Some(5),
            kind: Some("refused".to_string()),
            hint: None,
            free_bytes: None,
            needed_bytes: None,
            path: None,
        };
        let phrase = download_exit_failure(5, Some(&error)).expect("frase 5");
        assert!(phrase.carries("this folder has no installer"), "{phrase}");
        let phrase = download_exit_failure(5, None).expect("frase 5 genérica");
        assert!(phrase.has("strataDownload.setup.refused"), "{phrase}");
        // Códigos de `strata update` (6/7/130): NO tienen frase de descarga.
        assert!(download_exit_failure(6, None).is_none());
        assert!(download_exit_failure(7, None).is_none());
        assert!(download_exit_failure(130, None).is_none());
        assert!(is_known_download_exit_code(1));
        assert!(is_known_download_exit_code(5));
        assert!(!is_known_download_exit_code(7));
    }

    // ── Constructor del comando documentado ──────────────────────────────

    #[test]
    fn el_comando_documentado_se_construye_exactamente() {
        // Sin tarjeta fijada (la política documentada del setup elige).
        let args = download_args("qwen", "IQ3_XXS", 32768, None);
        assert_eq!(
            args,
            vec![
                "install",
                "--family",
                "qwen",
                "--model",
                "IQ3_XXS",
                "--context",
                "32768",
                "--vision",
                "no",
                "--yes",
                "--no-start",
                "--output",
                "jsonl",
            ]
        );
        // CORRECCIÓN 2 T1.7B: con tarjeta única el flag documentado `--gpu N`
        // viaja tras el contexto (numeración nvidia-smi).
        let args = download_args("inkling-2-mini", "SQ-10", 32768, Some(1));
        assert_eq!(
            args,
            vec![
                "install",
                "--family",
                "inkling-2-mini",
                "--model",
                "SQ-10",
                "--context",
                "32768",
                "--gpu",
                "1",
                "--vision",
                "no",
                "--yes",
                "--no-start",
                "--output",
                "jsonl",
            ]
        );
    }

    /// El detalle de un fallo de descarga muestra las ÚLTIMAS líneas reales de
    /// stdout/stderr, SANEADAS (ANSI retirado, secretos redactados) y
    /// acotadas; lo cortado y lo truncado se DECLARAN (T1.7B corrección: el
    /// modo avanzado necesita ver lo que el instalador dijo de verdad).
    #[test]
    fn el_detalle_muestra_las_últimas_líneas_reales_saneadas() {
        // ANSI + secreto reconocible + muchas líneas: solo llegan las últimas.
        let mut stderr = String::new();
        stderr.push_str("\x1b[31mlínea con color\x1b[0m\n");
        for i in 0..50 {
            stderr.push_str(&format!("línea {i}\n"));
        }
        stderr.push_str("token=sk-1234567890abcdef\n");
        let mut result = result_for(2);
        result.stderr = stderr;
        let detail = UiText::new("task.output.detail").list("parts", execution_detail(&result));
        assert!(detail.has("task.output.exitCode"), "{detail}");
        // La última línea real viaja; las primeras se cortan y se DECLARA.
        assert!(detail.has("task.output.streamCut"), "{detail}");
        assert!(detail.carries("línea 49"), "{detail}");
        assert!(!detail.carries("línea 0"), "{detail}");
        // ANSI retirado (el color no viaja) y secreto redactado.
        assert!(!detail.carries("\x1b"), "{detail}");
        assert!(!detail.carries("sk-1234567890abcdef"), "{detail}");
        assert!(detail.carries("[REDACTADA]"), "{detail}");
        // El truncado de la capa de tareas se declara tal cual.
        let mut result2 = result_for(1);
        result2.stdout = "última línea de stdout".to_string();
        result2.stdout_truncated = true;
        let detail2 = UiText::new("task.output.detail").list("parts", execution_detail(&result2));
        assert!(detail2.carries("última línea de stdout"), "{detail2}");
        assert!(detail2.has("task.output.streamTruncated"), "{detail2}");
    }

    // ── Validación de contrato (pura) ────────────────────────────────────

    #[test]
    fn el_contrato_exige_confirmación_selectores_y_contexto() {
        // Sin confirmación explícita: no se lanza nada.
        let err =
            validate_download_request("qwen", "Q2_0", 32768, false).expect_err("sin confirmación");
        assert_eq!(err.code(), "unconfirmed");
        // Selectores fuera del catálogo documentado (fail-closed): las
        // familias NO documentadas en MODELS.md tampoco entran.
        let err = validate_download_request("ling-3.2-air", "IQ2_XS", 32768, true)
            .expect_err("familia no documentada");
        assert_eq!(err.code(), "unknownModel");
        let err = validate_download_request("qwen", "NOEXISTE", 32768, true)
            .expect_err("modelo no documentado");
        assert_eq!(err.code(), "unknownModel");
        // Contexto fuera de los límites documentados del setup.
        let err = validate_download_request("qwen", "Q2_0", 8191, true).expect_err("bajo");
        assert_eq!(err.code(), "invalidContext");
        let err = validate_download_request("qwen", "Q2_0", 524289, true).expect_err("alto");
        assert_eq!(err.code(), "invalidContext");
        // Contrato válido: la fila del catálogo.
        let row = validate_download_request("qwen", "Q2_0", 8192, true).expect("válido");
        assert_eq!(row.family, "qwen");
        assert_eq!(
            validate_download_request("qwen", "Q2_0", 524288, true).is_ok(),
            true
        );
    }

    // ── Comprobación de espacio previa (pura) ────────────────────────────

    #[test]
    fn el_espacio_previo_solo_rechaza_cuando_se_sabe_que_no_cabe() {
        let row = StrataModelRow::find("qwen", "Q2_0").expect("fila");
        // 71,6 GB documentados; 50 GB libres → rechazo SIN ejecutar.
        let err = check_space_before(row, Some(50_000_000_000), None).expect_err("no cabe");
        assert_eq!(err.code(), "insufficientSpace");
        // Las cifras del mensaje son las del catálogo (~71,6 GB
        // documentados). T3b 4b-3 (D6 A): viajan como número; el formato con
        // un decimal lo pone el front en cada idioma (`f.fixed1`, probado en
        // backend.test.ts).
        let text = err.text();
        assert_eq!(text.code, "strataDownload.error.insufficientSpace");
        match &text.params["needed"] {
            crate::ui_text::UiParam::Number(gb) => assert!((gb - 71.6).abs() < 1e-9, "{gb}"),
            other => panic!("{other:?}"),
        }
        // 100 GB libres → procede.
        assert!(check_space_before(row, Some(100_000_000_000), None).is_ok());
        // Espacio desconocido → NO bloquea (misma política que T1.5B).
        assert!(check_space_before(row, None, None).is_ok());
        // Fila sin cifras de descarga documentadas → no bloquea.
        // (todas las filas del catálogo tienen cifras; se prueba con la
        // política: sin cifras no se puede comprobar.)
        assert!(check_space_before(row, Some(0), None).is_err());
        // Con poca RAM setup escribe además una copia: Gyro-S, 59,7 + 25,8 GB.
        let gyro = StrataModelRow::find("gyro", "Gyro-S").expect("fila");
        let free = Some(80_000_000_000);
        assert!(check_space_before(gyro, free, Some(64_000_000_000)).is_ok());
        let err = check_space_before(gyro, free, Some(16_000_000_000)).expect_err("no cabe");
        match &err.text().params["needed"] {
            crate::ui_text::UiParam::Number(gb) => assert!((gb - 85.5).abs() < 1e-9, "{gb}"),
            other => panic!("{other:?}"),
        }
    }

    // ── Núcleo con doble guionizado (NUNCA se lanza Strata de verdad) ────

    /// Lanzamiento registrado por el doble (verificación del contrato).
    #[derive(Debug, Clone)]
    struct RecordedLaunch {
        program: PathBuf,
        args: Vec<String>,
        working_dir: Option<PathBuf>,
        hide_window: bool,
        env: Option<Vec<(String, String)>>,
        timeout: Option<Duration>,
        inactivity_timeout: Option<Duration>,
        cancel: bool,
    }

    /// Doble de la capa de tareas: guioniza el resultado y la salida EN FLUJO
    /// SIN ejecutar nada (las pruebas nunca lanzan Strata ni descargan).
    struct ScriptedTaskRunner {
        result: TaskResult,
        output: Vec<u8>,
        launched: Mutex<Vec<RecordedLaunch>>,
    }

    impl ScriptedTaskRunner {
        fn new(result: TaskResult, output: &str) -> Self {
            Self {
                result,
                output: output.as_bytes().to_vec(),
                launched: Mutex::new(Vec::new()),
            }
        }

        fn launches(&self) -> Vec<RecordedLaunch> {
            self.launched.lock().unwrap().clone()
        }
    }

    impl TaskRunner for ScriptedTaskRunner {
        fn run(&self, request: TaskRequest) -> Result<TaskResult, ProcessError> {
            self.launched.lock().unwrap().push(RecordedLaunch {
                program: request.options.program.clone(),
                args: request.options.args.clone(),
                working_dir: request.options.working_dir.clone(),
                hide_window: request.options.hide_window,
                env: request.options.env.clone(),
                timeout: request.timeout,
                inactivity_timeout: request.inactivity_timeout,
                cancel: request.cancel.is_some(),
            });
            if let Some(observer) = &request.on_output {
                observer(&self.output);
            }
            Ok(self.result.clone())
        }
    }

    /// Resultado guionizado por código de salida.
    fn result_for(exit_code: u32) -> TaskResult {
        TaskResult {
            exit_code: Some(exit_code),
            timed_out: false,
            inactivity_timed_out: false,
            cancelled: false,
            stdout: String::new(),
            stderr: String::new(),
            stdout_truncated: false,
            stderr_truncated: false,
        }
    }

    /// Árbol temporal con el runtime incluido ficticio (archivos vacíos: la
    /// comprobación del núcleo es de metadatos).
    struct RuntimeDir {
        path: PathBuf,
    }

    impl RuntimeDir {
        fn new(tag: &str) -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let n = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "lawa-strata-download-{tag}-{:x}-{n}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(path.join("python")).expect("crear python");
            std::fs::write(path.join("python").join("python.exe"), b"ficticio")
                .expect("escribir python.exe");
            std::fs::write(path.join("strata.py"), b"# ficticio").expect("escribir strata.py");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for RuntimeDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn plan_for(install_root: &Path, cancel: Option<Arc<AtomicBool>>) -> StrataDownloadPlan {
        StrataDownloadPlan {
            installation_id: "strata-ficticia".to_string(),
            install_root: install_root.to_path_buf(),
            row: StrataModelRow::find("qwen", "Q2_0").expect("fila del catálogo"),
            context_tokens: 32768,
            gpu_index: None,
            cancel,
            observer: None,
        }
    }

    /// Éxito: la run config del evento `done` viaja en el informe y el
    /// lanzamiento respeta el contrato EXACTO documentado.
    #[test]
    fn el_exito_lleva_la_run_config_del_evento_done() {
        let dir = RuntimeDir::new("exito");
        let output = concat!(
            "=== Step 1: Descargar ===\n", // texto humano (basura declarada)
            "{\"schema_version\":1,\"event\":\"step\",\"n\":1,\"title\":\"Descargar\"}\n",
            "{\"schema_version\":1,\"event\":\"progress\",\"label\":\"modelo\",\"done_bytes\":5,\"total_bytes\":10}\n",
            "{\"schema_version\":1,\"event\":\"done\",\"exit_code\":0,\"run_config\":\"C:\\\\ficticio\\\\strata-qwen-q2_0.json\"}\n",
        );
        let runner = ScriptedTaskRunner::new(result_for(0), output);
        let report =
            run_strata_download(&plan_for(dir.path(), None), &runner).expect("descarga exitosa");
        assert_eq!(report.family, "qwen");
        assert_eq!(report.model, "Q2_0");
        assert_eq!(report.context_tokens, 32768);
        assert_eq!(
            report.run_config.as_deref(),
            Some("C:\\ficticio\\strata-qwen-q2_0.json")
        );
        // Contrato de lanzamiento EXACTO (verificado en el código instalado:
        // cli.py `_install` + runtime incluido documentado): el golden completo
        // del vector vive en `el_vector_de_descarga_reproduce_a_strata_cmd`.
        let launches = runner.launches();
        assert_eq!(launches.len(), 1);
        let launch = &launches[0];
        assert_eq!(launch.program, dir.path().join("python").join("python.exe"));
        // El script de entrada es el PRIMER argumento (corrección T1.7B:
        // omitirlo hacía que CPython respondiera «can't open file»).
        assert_eq!(
            launch.args.first().map(String::as_str),
            Some(dir.path().join("strata.py").to_string_lossy().as_ref()),
            "el script de entrada debe ser el primer argumento"
        );
        assert_eq!(
            &launch.args[1..],
            &download_args("qwen", "Q2_0", 32768, None)[..],
            "los argumentos del comando documentado"
        );
        assert_eq!(launch.working_dir.as_deref(), Some(dir.path()));
        assert!(launch.hide_window);
        // Plazos: SIN plazo total, inactividad acotada (300 s declarados).
        assert_eq!(launch.timeout, None);
        assert_eq!(launch.inactivity_timeout, Some(Duration::from_secs(300)));
    }

    /// GOLDEN del vector de lanzamiento de la descarga (T1.7B corrección):
    /// reproduce `strata.cmd` EXACTAMENTE —intérprete incluido, script de
    /// entrada como primer argumento, argumentos del comando documentado,
    /// carpeta de trabajo = raíz de la instalación, ventana oculta, entorno de
    /// lanzamiento de Strata (saneado + `PYTHONUTF8=1` + las variables de
    /// sistema que NVML necesita) y plazos declarados—. Ningún proceso se
    /// lanza aquí (doble guionizado).
    #[test]
    fn el_vector_de_descarga_reproduce_a_strata_cmd() {
        let dir = RuntimeDir::new("vector-golden");
        let runner = ScriptedTaskRunner::new(
            result_for(0),
            "{\"schema_version\":1,\"event\":\"done\",\"exit_code\":0,\"run_config\":null}\n",
        );
        run_strata_download(&plan_for(dir.path(), None), &runner)
            .expect("descarga guionizada exitosa");
        let launch = runner
            .launches()
            .into_iter()
            .next()
            .expect("un lanzamiento");
        // Programa: el intérprete del runtime incluido.
        assert_eq!(launch.program, dir.path().join("python").join("python.exe"));
        // Argumentos: script + comando documentado (el oro del vector).
        let mut expected_args = vec![dir.path().join("strata.py").to_string_lossy().into_owned()];
        expected_args.extend(download_args("qwen", "Q2_0", 32768, None));
        assert_eq!(launch.args, expected_args);
        // Carpentera de trabajo = raíz de la instalación; ventana oculta.
        assert_eq!(launch.working_dir.as_deref(), Some(dir.path()));
        assert!(launch.hide_window, "nunca consolas de motor");
        // Entorno: el de lanzamiento de Strata (una sola fuente compartida).
        let env = launch.env.clone().expect("entorno explícito");
        assert_eq!(env, crate::engines::strata::launch_environment());
        assert!(env.contains(&("PYTHONUTF8".to_string(), "1".to_string())));
        assert!(env.contains(&("PYTHONNOUSERSITE".to_string(), "1".to_string())));
        // Aislamiento: PYTHONHOME/PYTHONPATH no están en la lista permitida.
        assert!(!env.iter().any(|(k, _)| k == "PYTHONHOME"));
        assert!(!env.iter().any(|(k, _)| k == "PYTHONPATH"));
        // Las variables de sistema que NVML necesita viajan si existen.
        for name in ["PROGRAMFILES", "PROGRAMW6432"] {
            assert_eq!(
                env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()),
                std::env::var(name).ok(),
                "{name} debe viajar tal cual el entorno heredado"
            );
        }
    }

    /// CORRECCIÓN 2 T1.7B — vector de lanzamiento con tarjeta única: el
    /// flag documentado `--gpu N` (numeración nvidia-smi) viaja en el mismo
    /// vector verificado; el resto del contrato NO cambia. Doble guionizado
    /// (ningún proceso se lanza aquí).
    #[test]
    fn el_vector_con_tarjeta_única_añade_el_flag_documentado() {
        let dir = RuntimeDir::new("vector-gpu");
        let mut plan = plan_for(dir.path(), None);
        plan.gpu_index = Some(1);
        let runner = ScriptedTaskRunner::new(
            result_for(0),
            "{\"schema_version\":1,\"event\":\"done\",\"exit_code\":0,\"run_config\":null}\n",
        );
        run_strata_download(&plan, &runner).expect("descarga guionizada exitosa");
        let launch = runner
            .launches()
            .into_iter()
            .next()
            .expect("un lanzamiento");
        let mut expected_args = vec![dir.path().join("strata.py").to_string_lossy().into_owned()];
        expected_args.extend(download_args("qwen", "Q2_0", 32768, Some(1)));
        assert_eq!(launch.args, expected_args);
        // El flag documentado viaja con su número.
        let gpu_pos = launch
            .args
            .iter()
            .position(|arg| arg == "--gpu")
            .expect("el flag --gpu debe viajar");
        assert_eq!(launch.args[gpu_pos + 1], "1");
    }

    /// Cancelación colaborativa: la capa la declara (nada se borra).
    #[test]
    fn la_cancelación_se_declara() {
        let dir = RuntimeDir::new("cancelada");
        let mut result = result_for(0);
        result.cancelled = true;
        result.exit_code = None;
        let runner = ScriptedTaskRunner::new(result, "");
        let err =
            run_strata_download(&plan_for(dir.path(), None), &runner).expect_err("debe cancelar");
        assert_eq!(err.code(), "cancelled");
    }

    /// La cancelación pedida ANTES de lanzar tampoco lanza nada.
    #[test]
    fn la_cancelación_previa_no_lanza_nada() {
        let dir = RuntimeDir::new("cancelada-antes");
        let cancel = Arc::new(AtomicBool::new(true));
        let runner = ScriptedTaskRunner::new(result_for(0), "");
        let err = run_strata_download(&plan_for(dir.path(), Some(cancel)), &runner)
            .expect_err("debe cancelar");
        assert_eq!(err.code(), "cancelled");
        assert!(runner.launches().is_empty(), "no se lanzó nada");
    }

    /// Plazo de inactividad agotado: declarado (nada se borra).
    #[test]
    fn la_inactividad_se_declara() {
        let dir = RuntimeDir::new("inactividad");
        let mut result = result_for(0);
        result.inactivity_timed_out = true;
        result.exit_code = None;
        let runner = ScriptedTaskRunner::new(result, "");
        let err = run_strata_download(&plan_for(dir.path(), None), &runner)
            .expect_err("debe declarar inactividad");
        assert_eq!(err.code(), "inactivityTimedOut");
    }

    /// Fallo sin espacio (código 1 + evento error con las cifras del
    /// instalador): la frase llana lleva los GB y la ruta.
    #[test]
    fn el_fallo_sin_espacio_lleva_las_cifras_del_instalador() {
        let dir = RuntimeDir::new("sin-espacio");
        let output = concat!(
            "{\"schema_version\":1,\"event\":\"error\",\"message\":\"sin espacio\",\"exit_code\":1,\"kind\":\"no_space\",\"free_bytes\":5000000000,\"needed_bytes\":71600000000,\"path\":\"C:\\\\ficticio\\\\Strata-data\\\\models\"}\n",
            "{\"schema_version\":1,\"event\":\"done\",\"exit_code\":1,\"run_config\":null}\n",
        );
        let runner = ScriptedTaskRunner::new(result_for(1), output);
        let err =
            run_strata_download(&plan_for(dir.path(), None), &runner).expect_err("debe fallar");
        match &err {
            StrataDownloadError::StrataInstallFailed {
                exit_code,
                message,
                detail,
            } => {
                assert_eq!(*exit_code, 1);
                // Cifras del instalador en GB decimales (formato Rust: punto).
                assert!(
                    message.has("strataDownload.setup.noSpaceFigures"),
                    "{message}"
                );
                assert!(message.carries("5") && message.carries("71.6"), "{message}");
                assert!(
                    message.carries(r"C:\ficticio\Strata-data\models"),
                    "{message}"
                );
                assert!(detail.has("task.output.exitCode"), "{detail}");
            }
            other => panic!("error inesperado: {other:?}"),
        }
    }

    /// Códigos 2 (argparse) y 5 (rechazo/instalador ausente): frases
    /// propias verificadas.
    #[test]
    fn el_argparse_y_el_rechazo_llevan_frase_propia() {
        let dir = RuntimeDir::new("argparse");
        let runner = ScriptedTaskRunner::new(result_for(2), "");
        let err = run_strata_download(&plan_for(dir.path(), None), &runner).expect_err("falla");
        match &err {
            StrataDownloadError::StrataInstallFailed {
                exit_code, message, ..
            } => {
                assert_eq!(*exit_code, 2);
                assert!(
                    message.has("strataDownload.setup.badArguments"),
                    "{message}"
                );
            }
            other => panic!("error inesperado: {other:?}"),
        }
        let dir2 = RuntimeDir::new("rechazo");
        let output = concat!(
            "{\"schema_version\":1,\"event\":\"error\",\"message\":\"this folder has no installer (setup.py)\",\"exit_code\":5,\"kind\":\"refused\"}\n",
        );
        let runner2 = ScriptedTaskRunner::new(result_for(5), output);
        let err = run_strata_download(&plan_for(dir2.path(), None), &runner2).expect_err("falla");
        match &err {
            StrataDownloadError::StrataInstallFailed {
                exit_code, message, ..
            } => {
                assert_eq!(*exit_code, 5);
                assert!(message.carries("this folder has no installer"), "{message}");
            }
            other => panic!("error inesperado: {other:?}"),
        }
    }

    /// La basura humana del instalador NO derruba el éxito (el observador
    /// recibe stdout y stderr indistinguibles).
    #[test]
    fn la_basura_humana_no_derruba_el_exito() {
        let dir = RuntimeDir::new("basura");
        let output = "=== Step 1: Comprobar ===\n  [ok] todo bien\n".to_string()
            + "{\"schema_version\":1,\"event\":\"done\",\"exit_code\":0,\"run_config\":null}\n";
        let runner = ScriptedTaskRunner::new(result_for(0), &output);
        let report = run_strata_download(&plan_for(dir.path(), None), &runner)
            .expect("éxito pese a la basura");
        assert_eq!(report.run_config, None); // setup no escribió run config: declarado.
    }

    /// Sin runtime incluido: NO se ejecuta nada (comprobación de metadatos).
    #[test]
    fn sin_runtime_incluido_no_se_ejecuta_nada() {
        let tmp = std::env::temp_dir().join(format!(
            "lawa-strata-download-sin-runtime-{:x}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("crear temporal");
        let runner = ScriptedTaskRunner::new(result_for(0), "");
        let err = run_strata_download(&plan_for(&tmp, None), &runner).expect_err("debe rechazar");
        assert_eq!(err.code(), "bundledRuntimeMissing");
        assert!(runner.launches().is_empty(), "no se lanzó nada");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    // ── Prueba REAL opcional (fuera de la suite normal) ──────────────────

    /// Prueba REAL opcional: `cargo test` la salta (`#[ignore]`). Con
    /// `LAWA_REAL_STRATA_ROOT` (raíz de una instalación REAL de Strata) y
    /// `LAWA_REAL_STRATA_MODEL` (`familia/modelo` del catálogo documentado, p.
    /// ej. `inkling-2-mini/SQ-10`) ejecuta el vector EXACTO de descarga de la
    /// app contra el instalador real. Regla de la tarea (2026-12-12): el
    /// modelo YA está presente, así que NO debe volver a descargarlo —si el
    /// instalador reportara progreso real de descarga, el observador cancela
    /// el proceso y la prueba FALLA (se declara, nunca se oculta). Sin las
    /// variables de entorno no se toca el motor real.
    #[test]
    #[ignore]
    fn la_descarga_real_no_vuelve_a_descargar_un_modelo_presente() {
        let (Ok(root), Ok(selector)) = (
            std::env::var("LAWA_REAL_STRATA_ROOT"),
            std::env::var("LAWA_REAL_STRATA_MODEL"),
        ) else {
            // Sin autorización explícita no se toca el motor real.
            return;
        };
        let root = PathBuf::from(root);
        let (family, model) = selector
            .split_once('/')
            .expect("LAWA_REAL_STRATA_MODEL debe ser familia/modelo");
        let row = StrataModelRow::find(family, model)
            .expect("el modelo debe estar en el catálogo documentado");
        // Observador que CANCELA si aparece progreso real de descarga (la
        // regla de la tarea: el modelo ya está presente).
        let cancel = Arc::new(AtomicBool::new(false));
        struct CancelOnProgress(Arc<AtomicBool>);
        impl StrataDownloadObserver for CancelOnProgress {
            fn progress(&self, _progress: StrataDownloadProgressDto) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let plan = StrataDownloadPlan {
            installation_id: "instalación-real".to_string(),
            install_root: root,
            row,
            context_tokens: 32_768,
            gpu_index: None,
            cancel: Some(Arc::clone(&cancel)),
            observer: Some(Arc::new(CancelOnProgress(Arc::clone(&cancel)))),
        };
        let report = run_strata_download(&plan, &RealTaskRunner);
        match report {
            Ok(report) => {
                assert!(!cancel.load(Ordering::SeqCst), "no hubo descarga");
                assert_eq!(report.family, family);
                assert_eq!(report.model, model);
                assert_eq!(report.context_tokens, 32_768);
            }
            Err(error) => panic!(
                "la descarga real falló (código {}): {}\n\
                 si empezó a descargar, la regla de la tarea la cancela: revisa el modelo",
                error.code(),
                error
            ),
        }
    }

    /// Prueba REAL opcional (fuera de la suite normal) — CORRECCIÓN 2
    /// T1.7B: descarga REAL CON CAPTURA DE EVENTOS. Con
    /// `LAWA_REAL_STRATA_ROOT` (raíz de una instalación REAL de Strata),
    /// `LAWA_REAL_STRATA_MODEL` (`familia/modelo` del catálogo) y opcionalmente
    /// `LAWA_REAL_STRATA_EVIDENCE` (directorio de evidencia, por defecto
    /// `%TEMP%\forjal\strata-evidence`) ejecuta el vector EXACTO de la app
    /// contra el instalador real —esta SÍ descarga (se hizo UNA, el 2026-12-12: Inkling-2-Mini
    /// SQ-15)— y captura:
    /// - `eventos.jsonl`: cada instantánea de progreso con el momento de
    ///   observación (epoch ms), el tiempo transcurrido desde el arranque, la
    ///   fase derivada, la etiqueta del instalador y los bytes;
    /// - `partes.log`: muestreo PERIÓDICO (5 s, solo lectura) de los archivos
    ///   `.part`/`.part.chunks`/`.part.src` de la carpeta de datos: evidencia
    ///   de si el descargador seguía escribiendo mientras la interfaz no
    ///   recibía progreso;
    /// - `resumen.txt`: el resultado final.
    /// Si la descarga se atasca de verdad (ningún canal con salida durante el
    /// plazo de inactividad), la capa la termina y la prueba FALLA con la
    /// evidencia recogida hasta ese instante (se declara, nunca se oculta).
    #[test]
    #[ignore]
    fn la_descarga_real_captura_los_eventos_del_final() {
        use std::io::Write;
        let (Ok(root), Ok(selector)) = (
            std::env::var("LAWA_REAL_STRATA_ROOT"),
            std::env::var("LAWA_REAL_STRATA_MODEL"),
        ) else {
            // Sin autorización explícita no se toca el motor real.
            return;
        };
        let evidence = std::env::var("LAWA_REAL_STRATA_EVIDENCE").unwrap_or_else(|_| {
            std::env::var("TEMP")
                .map(|temp| Path::new(&temp).join("forjal").join("strata-evidence"))
                .unwrap_or_else(|_| std::env::temp_dir().join("strata-evidence"))
                .to_string_lossy()
                .into_owned()
        });
        let evidence = PathBuf::from(evidence);
        std::fs::create_dir_all(&evidence).expect("crear el directorio de evidencia");
        let root = PathBuf::from(root);
        let (family, model) = selector
            .split_once('/')
            .expect("LAWA_REAL_STRATA_MODEL debe ser familia/modelo");
        let row = StrataModelRow::find(family, model)
            .expect("el modelo debe estar en el catálogo documentado");

        // Observador de captura: cada instantánea, con su momento y su
        // tiempo transcurrido (la evidencia del atasco vive aquí).
        let events_file = evidence.join("sq15-eventos.jsonl");
        let parts_file = evidence.join("sq15-partes.log");
        let summary_file = evidence.join("sq15-resumen.txt");
        let start = std::time::Instant::now();
        let events = Arc::new(Mutex::new(None::<std::fs::File>));
        struct CaptureObserver {
            file: Arc<Mutex<Option<std::fs::File>>>,
            events_file: PathBuf,
            start: std::time::Instant,
        }
        impl StrataDownloadObserver for CaptureObserver {
            fn progress(&self, progress: StrataDownloadProgressDto) {
                let line = format!(
                    "{{\"observed_at_ms\":{},\"phase\":\"{:?}\",\"label\":\"{}\",\"done_bytes\":{},\"total_bytes\":{}}}\n",
                    progress.observed_at_ms,
                    progress.phase,
                    progress.label.replace('\\', "\\\\").replace('"', "\\\""),
                    progress.done_bytes,
                    progress.total_bytes
                );
                if let Ok(mut guard) = self.file.lock() {
                    if guard.is_none() {
                        *guard = std::fs::File::create(&self.events_file).ok();
                    }
                    if let Some(file) = guard.as_mut() {
                        let _ = file.write_all(line.as_bytes());
                        let _ = file.flush();
                    }
                }
            }
        }

        // Muestreo periódico (solo lectura) de los .part de la carpeta de
        // datos: ¿seguía escribiendo el descargador mientras la interfaz no
        // recibía progreso?
        let data_folder = {
            let scan = crate::engines::strata_models::scan_models();
            PathBuf::from(scan.data_folder.path)
        };
        let parts_clone = parts_file.clone();
        let watcher_stop = Arc::new(AtomicBool::new(false));
        let watcher = {
            let stop = Arc::clone(&watcher_stop);
            std::thread::spawn(move || {
                let mut last_state: std::collections::BTreeMap<String, (u64, u64)> =
                    std::collections::BTreeMap::new();
                while !stop.load(Ordering::SeqCst) {
                    let mut changed = false;
                    let mut lines = Vec::new();
                    let mut stack = vec![data_folder.join("models")];
                    while let Some(dir) = stack.pop() {
                        let Ok(entries) = std::fs::read_dir(&dir) else {
                            continue;
                        };
                        for entry in entries.flatten() {
                            let path = entry.path();
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                            let Some(name) = name else { continue };
                            let interesting = name.ends_with(".part")
                                || name.ends_with(".part.chunks")
                                || name.ends_with(".part.src");
                            if interesting && path.is_file() {
                                if let Ok(meta) = std::fs::metadata(&path) {
                                    let size = meta.len();
                                    let mtime = meta
                                        .modified()
                                        .ok()
                                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                        .map(|d| d.as_millis() as u64)
                                        .unwrap_or(0);
                                    let key = path.to_string_lossy().into_owned();
                                    if last_state.get(&key) != Some(&(size, mtime)) {
                                        last_state.insert(key.clone(), (size, mtime));
                                        changed = true;
                                        lines.push(format!(
                                            "{{\"observed_at_ms\":{},\"path\":\"{}\",\"size\":{},\"mtime_ms\":{}}}\n",
                                            now_ms(),
                                            key.replace('\\', "\\\\").replace('"', "\\\""),
                                            size,
                                            mtime
                                        ));
                                    }
                                }
                            }
                            if path.is_dir() {
                                stack.push(path);
                            }
                        }
                    }
                    if changed {
                        if let Ok(mut file) = std::fs::OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&parts_clone)
                        {
                            for line in lines {
                                let _ = file.write_all(line.as_bytes());
                            }
                            let _ = file.flush();
                        }
                    }
                    std::thread::sleep(Duration::from_secs(5));
                }
            })
        };

        let plan = StrataDownloadPlan {
            installation_id: "instalación-real".to_string(),
            install_root: root,
            row,
            context_tokens: 32_768,
            gpu_index: None,
            cancel: None,
            observer: Some(Arc::new(CaptureObserver {
                file: Arc::clone(&events),
                events_file: events_file.clone(),
                start,
            })),
        };
        let result = run_strata_download(&plan, &RealTaskRunner);
        watcher_stop.store(true, Ordering::SeqCst);
        let _ = watcher.join();

        let summary = match &result {
            Ok(report) => format!(
                "ÉXATO tras {} s: run_config={:?}\n",
                start.elapsed().as_secs(),
                report.run_config
            ),
            Err(error) => format!(
                "FALLO tras {} s: código={} mensaje={}\n",
                start.elapsed().as_secs(),
                error.code(),
                error
            ),
        };
        let _ = std::fs::write(&summary_file, summary);
        result.unwrap_or_else(|error| {
            panic!(
                "la descarga real falló ({}): {}\n\
                 evidencia recogida en {} (eventos, partes y resumen)",
                error.code(),
                error,
                evidence.display()
            )
        });
    }

    /// Prueba REAL opcional (fuera de la suite normal) — CORRECCIÓN 3
    /// T1.7B: descarga REAL CORTA con el medidor activo. Con
    /// `LAWA_REAL_STRATA_ROOT` (raíz de una instalación REAL de Strata) y
    /// `LAWA_REAL_STRATA_MODEL` (`familia/modelo` del catálogo) ejecuta el
    /// vector EXACTO de la app con el observador del medidor; cuando la
    /// medición del sistema muestra actividad real (≥ 32 MiB de escrituras
    /// medidas desde la primera instantánea del medidor) CANCELA
    /// (una descarga real corta, el 2026-12-13; lo ya descargado se conserva —Strata reanuda el
    /// `.part`—). Evidencia en
    /// `LAWA_REAL_STRATA_EVIDENCE` (por defecto
    /// `%TEMP%\forjal\strata-evidence\`): `medidor-eventos.jsonl` (cada
    /// instantánea del medidor con su momento, bytes del evento real,
    /// bytes medidos por el sistema, velocidad y estado) y
    /// `medidor-resumen.txt` (totales). La prueba FALLA si la medición no
    /// vio actividad real o si la descarga no volvió cancelada (se
    /// declara, nunca se oculta). Sin las variables de entorno no se toca
    /// el motor real.
    #[test]
    #[ignore]
    fn la_descarga_real_corta_mide_velocidad_con_los_contadores_del_job() {
        use std::io::Write;
        let (Ok(root), Ok(selector)) = (
            std::env::var("LAWA_REAL_STRATA_ROOT"),
            std::env::var("LAWA_REAL_STRATA_MODEL"),
        ) else {
            // Sin autorización explícita no se toca el motor real.
            return;
        };
        let evidence = std::env::var("LAWA_REAL_STRATA_EVIDENCE").unwrap_or_else(|_| {
            std::env::var("TEMP")
                .map(|temp| Path::new(&temp).join("forjal").join("strata-evidence"))
                .unwrap_or_else(|_| std::env::temp_dir().join("strata-evidence"))
                .to_string_lossy()
                .into_owned()
        });
        let evidence = PathBuf::from(evidence);
        std::fs::create_dir_all(&evidence).expect("crear el directorio de evidencia");
        let root = PathBuf::from(root);
        let (family, model) = selector
            .split_once('/')
            .expect("LAWA_REAL_STRATA_MODEL debe ser familia/modelo");
        let row = StrataModelRow::find(family, model)
            .expect("el modelo debe estar en el catálogo documentado");

        // Observador del medidor: registra cada instantánea (evidencia) y
        // CANCELA en cuanto la medición del sistema muestra actividad real
        // (≥ 32 MiB escritos por el job desde el arranque: la descarga
        // avanzada de verdad, medida por el kernel).
        let events_file = evidence.join("medidor-eventos.jsonl");
        let summary_file = evidence.join("medidor-resumen.txt");
        let cancel = Arc::new(AtomicBool::new(false));
        let first_measured = Arc::new(Mutex::new(None::<u64>));
        let stats = Arc::new(Mutex::new(Stats::default()));
        #[derive(Default)]
        struct Stats {
            snapshots: usize,
            max_write_speed: u64,
            max_read_speed: u64,
            last_measured_write: u64,
            last_state: String,
        }
        struct MeasureAndCancel {
            file: Arc<Mutex<Option<std::fs::File>>>,
            events_file: PathBuf,
            cancel: Arc<AtomicBool>,
            first_measured: Arc<Mutex<Option<u64>>>,
            stats: Arc<Mutex<Stats>>,
        }
        impl StrataDownloadObserver for MeasureAndCancel {
            fn progress(&self, progress: StrataDownloadProgressDto) {
                let line = format!(
                    "{{\"observed_at_ms\":{},\"phase\":\"{:?}\",\"state\":\"{:?}\",\
                     \"label\":\"{}\",\"done_bytes\":{},\"total_bytes\":{},\
                     \"done_source\":\"{:?}\",\"last_event_done_bytes\":{},\
                     \"measured_write_bytes\":{},\"measured_read_bytes\":{},\
                     \"write_speed_bytes_per_sec\":{},\"read_speed_bytes_per_sec\":{},\
                     \"last_activity_ms\":{}}}\n",
                    progress.observed_at_ms,
                    progress.phase,
                    progress.state,
                    progress.label.replace('\\', "\\\\").replace('"', "\\\""),
                    progress.done_bytes,
                    progress.total_bytes,
                    progress.done_source,
                    progress.last_event_done_bytes,
                    progress.measured_write_bytes,
                    progress.measured_read_bytes,
                    progress.write_speed_bytes_per_sec,
                    progress.read_speed_bytes_per_sec,
                    progress.last_activity_ms,
                );
                if let Ok(mut guard) = self.file.lock() {
                    if guard.is_none() {
                        *guard = std::fs::File::create(&self.events_file).ok();
                    }
                    if let Some(file) = guard.as_mut() {
                        let _ = file.write_all(line.as_bytes());
                        let _ = file.flush();
                    }
                }
                // Estadística + cancelación por actividad medida.
                {
                    let mut stats = self.stats.lock().expect("mutex de estadísticas");
                    stats.snapshots += 1;
                    stats.max_write_speed = stats
                        .max_write_speed
                        .max(progress.write_speed_bytes_per_sec);
                    stats.max_read_speed =
                        stats.max_read_speed.max(progress.read_speed_bytes_per_sec);
                    stats.last_measured_write = progress.measured_write_bytes;
                    stats.last_state = format!("{:?}", progress.state);
                }
                let mut first = self
                    .first_measured
                    .lock()
                    .expect("mutex de primera muestra");
                if first.is_none() && progress.measured_write_bytes > 0 {
                    *first = Some(progress.measured_write_bytes);
                }
                if let Some(base) = *first {
                    if progress.measured_write_bytes.saturating_sub(base) >= 32 << 20 {
                        self.cancel.store(true, Ordering::SeqCst);
                    }
                }
            }
        }

        let plan = StrataDownloadPlan {
            installation_id: "instalación-real".to_string(),
            install_root: root,
            row,
            context_tokens: 32_768,
            gpu_index: None,
            cancel: Some(Arc::clone(&cancel)),
            observer: Some(Arc::new(MeasureAndCancel {
                file: Arc::new(Mutex::new(None)),
                events_file,
                cancel: Arc::clone(&cancel),
                first_measured: Arc::clone(&first_measured),
                stats: Arc::clone(&stats),
            })),
        };
        let start = std::time::Instant::now();
        let result = run_strata_download(&plan, &RealTaskRunner);
        let elapsed_secs = start.elapsed().as_secs();

        // Resumen de la evidencia (totales de la medición).
        let stats = stats.lock().expect("mutex de estadísticas");
        let summary = format!(
            "descarga real corta (medidor activo), {elapsed_secs} s\n\
             instantáneas: {}\n\
             velocidad máxima de escritura medida: {} B/s\n\
             velocidad máxima de lectura medida: {} B/s\n\
             últimos bytes escritos medidos: {}\n\
             último estado: {}\n\
             resultado: {:?}\n",
            stats.snapshots,
            stats.max_write_speed,
            stats.max_read_speed,
            stats.last_measured_write,
            stats.last_state,
            result.as_ref().err().map(|e| e.code()),
        );
        let _ = std::fs::write(&summary_file, summary);

        // La descarga debió volver CANCELADA (la cancelación la pidió la
        // medición al ver actividad real) y la medición debió ver
        // actividad real (escrituras que avanzan + velocidad calculada).
        match &result {
            Err(error) => assert_eq!(
                error.code(),
                "cancelled",
                "la descarga debió volver cancelada (la pidió el medidor): {error}"
            ),
            Ok(_) => panic!(
                "la descarga real terminó sin cancelarse (¿no se pidió la cancelación?): revisa {} y {}",
                evidence.join("medidor-eventos.jsonl").display(),
                summary_file.display()
            ),
        }
        assert!(
            stats.max_write_speed > 0 || stats.last_measured_write > 0,
            "la medición del sistema debió ver actividad real: revisa {}",
            evidence.join("medidor-eventos.jsonl").display()
        );
    }

    // ── Estrés de canales (CORRECCIÓN 2 T1.7B) ───────────────────────────

    /// Un hijo FALSO (`zchatter`: el propio binario de pruebas relanzado en
    /// modo auxiliar —nunca el motor real—) escribe MUCHO por AMBOS conductos
    /// a la vez: jsonl de progreso por stdout (etiquetas que ciclan las
    /// cuatro fases) y texto humano por stderr, muy por encima del búfer de
    /// los conductos anónimos. Se ejercita la cadena EXACTA de la descarga
    /// (parser jsonl + deduplicación + observador) con la capa de tareas real.
    ///
    /// Lo que fija (evidencia de la corrección del atasco de descarga):
    /// - el hijo NUNCA se bloquea contra conductos llenos: termina solo con
    ///   código 0 (si un canal dejara de drenarse, el hijo se colgaría contra
    ///   el conducto lleno y la tarea no volvería dentro de su plazo);
    /// - el observador recibe instantáneas NUEVAS con bytes que avanzan (la
    ///   última es la última emitida) y reconoce las CUATRO fases;
    /// - la inactividad NO se dispara (tráfico continuo en los dos canales);
    /// - la basura humana se declara por conteo y lo conservado queda acotado
    ///   (truncamiento declarado).
    #[test]
    fn el_estres_de_los_dos_canales_no_bloquea_a_la_descarga() {
        use crate::processes::{native_tests as native, run_task_process};
        const LINES: u64 = 20_000;

        // Doble de observador: registra cada instantánea notificada.
        struct Recorder(Arc<Mutex<Vec<StrataDownloadProgressDto>>>);
        impl StrataDownloadObserver for Recorder {
            fn progress(&self, progress: StrataDownloadProgressDto) {
                if let Ok(mut guard) = self.0.lock() {
                    guard.push(progress);
                }
            }
        }
        let seen = Arc::new(Mutex::new(Vec::<StrataDownloadProgressDto>::new()));
        let parser = Arc::new(Mutex::new(StrataJsonlParser::new()));
        let meter = Arc::new(Mutex::new(DownloadMeter::default()));
        let observer = download_output_observer(
            Arc::clone(&parser),
            Arc::clone(&meter),
            Some(Arc::new(Recorder(Arc::clone(&seen)))),
        );
        let lines_arg = LINES.to_string();
        let mut request =
            TaskRequest::new(native::helper_options(native::MODE_CHATTER, &[&lines_arg]));
        request.timeout = Some(Duration::from_secs(60));
        request.inactivity_timeout = Some(Duration::from_secs(30));
        request.on_output = Some(observer);
        // Tope pequeño a propósito: lo conservado se acota y se DECLARA el
        // truncamiento (el hijo sigue escribiendo: nunca se bloquea).
        request.max_output_bytes = 4096;
        let result = run_task_process(request).expect("la tarea de estrés se completa");

        // 1. El hijo jamás se bloqueó contra los conductos: terminó solo.
        assert_eq!(result.exit_code, Some(0), "el hijo debió terminar solo");
        assert!(
            !result.inactivity_timed_out,
            "tráfico continuo: la inactividad no debió dispararse"
        );
        assert!(!result.timed_out);
        // 2. Lo conservado queda acotado y el truncamiento se declara.
        assert!(result.stdout_truncated, "stdout superó el tope conservado");
        assert!(result.stderr_truncated, "stderr superó el tope conservado");
        // 3. El observador vio instantáneas nuevas con bytes que avanzan.
        let snapshots = seen.lock().expect("mutex del observador").clone();
        assert!(
            snapshots.len() >= 100,
            "instantáneas vistas: {}",
            snapshots.len()
        );
        let last = snapshots.last().expect("alguna instantánea");
        assert_eq!(
            last.done_bytes,
            LINES * 1000,
            "la última instantánea es la última emitida"
        );
        let mut previous = 0u64;
        for snapshot in &snapshots {
            assert!(
                snapshot.done_bytes >= previous,
                "los bytes notificados no retroceden"
            );
            previous = snapshot.done_bytes;
            assert!(
                snapshot.observed_at_ms > 0,
                "el momento de observación viaja en cada instantánea"
            );
        }
        // Las CUATRO fases se reconocieron (las etiquetas ciclan en el hijo).
        let phases: Vec<StrataDownloadPhase> =
            snapshots.iter().map(|snapshot| snapshot.phase).collect();
        assert!(phases.contains(&StrataDownloadPhase::Downloading));
        assert!(phases.contains(&StrataDownloadPhase::Verifying));
        assert!(phases.contains(&StrataDownloadPhase::Draft));
        assert!(phases.contains(&StrataDownloadPhase::Preparing));
        // 4. La basura humana se declara por conteo (el parser vio los dos
        //    conductos: jsonl + texto humano indistinguibles).
        let parser = parser.lock().expect("mutex del parser");
        assert!(
            parser.garbage_lines() > 0,
            "la basura humana del stderr se cuenta"
        );
        assert!(!parser.events().is_empty());
    }

    /// La clasificación de fases es PURA y cubre las etiquetas reales
    /// capturadas del instalador (evidencia 2026-12-12: «Verifying …»,
    /// «dflash2.safetensors», «tokenizer.json» y los nombres de los archivos
    /// del modelo).
    #[test]
    fn las_fases_se_clasifican_por_la_etiqueta_real_del_instalador() {
        use StrataDownloadPhase::*;
        assert_eq!(
            strata_download_phase("Inkling-2-Mini-SQ-15.strata"),
            Downloading
        );
        assert_eq!(
            strata_download_phase("Inkling-2-Mini-GSQ-RCO-IQ3_S.gguf"),
            Downloading
        );
        assert_eq!(
            strata_download_phase("Verifying Inkling-2-Mini-SQ-15.strata"),
            Verifying
        );
        // Sin mayúsculas exactas la clasificación no depende del caso.
        assert_eq!(
            strata_download_phase("verifying dflash2.safetensors"),
            Verifying
        );
        assert_eq!(strata_download_phase("dflash2.safetensors"), Draft);
        assert_eq!(strata_download_phase("tokenizer.json"), Preparing);
        // Etiqueta vacía o ajena: descarga (la etiqueta la fija el instalador;
        // lo que no se reconoce NO se inventa como otra cosa).
        assert_eq!(strata_download_phase(""), Downloading);
        assert_eq!(strata_download_phase("cualquier-cosa"), Downloading);
    }

    /// Los títulos REALES de los pasos del instalador (setup instalado 0.2.34,
    /// solo lectura, 2026-12-18): manda el título, no el número (cambia de una
    /// ruta a otra).
    #[test]
    fn el_paso_del_instalador_dice_que_hace_de_verdad() {
        use StrataDownloadPhase::*;
        for (title, phase) in [
            ("checking your PC", Installing),
            ("checking this computer", Installing),
            ("your choices", Installing),
            ("Python packages", Installing),
            ("the Inkling-2-Mini engine", Installing),
            ("the Strata engine", Installing),
            ("downloading Inkling-2-Mini GSQ-RCO-IQ3_S", Downloading),
            ("using local Inkling-2-Mini files", Downloading),
            ("preparing the model for Strata", Preparing),
            ("preparing the model for this graphics card", Preparing),
            ("writing the start script", Configuring),
            ("writing the run settings", Configuring),
        ] {
            assert_eq!(strata_step_phase(title), phase, "{title}");
        }
    }

    /// El fallo real (2026-12-18, GSQ-RCO-IQ3_S con el acelerador y el
    /// tokenizador ya en disco): tras el último byte el instalador sigue
    /// —prepara el modelo y escribe la configuración— sin más eventos de
    /// bytes, y la app seguía diciendo «Descargando».
    #[test]
    fn la_fase_sigue_los_pasos_del_instalador_y_no_se_queda_en_descargando() {
        use StrataDownloadPhase::*;
        struct Recorder(Arc<Mutex<Vec<StrataDownloadProgressDto>>>);
        impl StrataDownloadObserver for Recorder {
            fn progress(&self, progress: StrataDownloadProgressDto) {
                self.0.lock().expect("mutex").push(progress);
            }
        }
        let seen = Arc::new(Mutex::new(Vec::<StrataDownloadProgressDto>::new()));
        let observer = download_output_observer(
            Arc::new(Mutex::new(StrataJsonlParser::new())),
            Arc::new(Mutex::new(DownloadMeter::default())),
            Some(Arc::new(Recorder(Arc::clone(&seen)))),
        );
        let last = || seen.lock().expect("mutex").last().cloned().expect("aviso");
        let step = |n: u64, title: &str| {
            observer(
                format!(
                    "{{\"schema_version\":1,\"event\":\"step\",\"n\":{n},\"title\":\"{title}\"}}\n"
                )
                .as_bytes(),
            );
        };
        let bytes = |label: &str, done: u64, total: u64| {
            observer(
                format!(
                    "{{\"schema_version\":1,\"event\":\"progress\",\"label\":\"{label}\",\"done_bytes\":{done},\"total_bytes\":{total}}}\n"
                )
                .as_bytes(),
            );
        };
        const TOTAL: u64 = 11_425_259_648;

        step(4, "the Inkling-2-Mini engine");
        assert_eq!((last().phase, last().total_bytes), (Installing, 0));
        // Lo que baje el paso del motor es instalar, no bajar el modelo.
        bytes("Strata engine", 5, 10);
        assert_eq!((last().phase, last().done_bytes), (Installing, 5));

        step(5, "downloading Inkling-2-Mini GSQ-RCO-IQ3_S");
        assert_eq!((last().phase, last().total_bytes), (Downloading, 0));
        bytes("Inkling-2-Mini-GSQ-RCO-IQ3_S.gguf", TOTAL, TOTAL);
        assert_eq!((last().phase, last().done_bytes), (Downloading, TOTAL));
        bytes("Verifying Inkling-2-Mini-GSQ-RCO-IQ3_S.gguf", 1, TOTAL);
        assert_eq!(last().phase, Verifying);

        step(6, "preparing the model for Strata");
        assert_eq!((last().phase, last().done_bytes), (Preparing, 0));
        // La salida sin eventos no devuelve la fase anterior.
        observer(b"texto humano del instalador\n");
        assert_eq!(last().phase, Preparing);
        step(7, "writing the start script");
        let end = last();
        assert_eq!((end.phase, end.total_bytes), (Configuring, 0));
        assert_eq!(end.label, "");
        assert!(end.last_event_at_ms > 0);
    }

    /// El fallo real (Gyro-S, 2026-12-18): 1,2 GB del acelerador sin un solo
    /// evento jsonl, solo la frase que setup reescribe con `\r`.
    #[test]
    fn la_descarga_del_acelerador_se_lee_aunque_setup_no_la_anuncie() {
        use StrataDownloadPhase::*;
        let mut parser = StrataJsonlParser::new();
        let now = |parser: &StrataJsonlParser| {
            parser
                .current()
                .map(|(phase, label, done, total)| (phase, label.to_string(), done, total))
                .expect("algo en curso")
        };
        let draft = |done: u64| (Draft, "DFlash2".to_string(), done, 1_210_000_000);
        let preparing = (Preparing, String::new(), 0, 0);
        parser.feed(
            b"{\"schema_version\":1,\"event\":\"step\",\"n\":6,\"title\":\"preparing the model for Strata\"}\r\n",
        );
        assert_eq!(now(&parser), preparing);
        parser.feed("\r  Downloading the DFlash2 drafter… 0.00 of 1.21 GB".as_bytes());
        parser.feed("\r  Downloading the DFlash2 drafter… 0.85 of 1.21 GB   ".as_bytes());
        assert_eq!(now(&parser), draft(0));
        parser.feed("\r  Downloading the tuned DFlash2 drafter… 0.86 of 1.21 GB\r".as_bytes());
        assert_eq!(now(&parser), draft(860_000_000));
        // La misma cifra repetida no acumula eventos.
        let events = parser.events().len();
        for _ in 0..50 {
            parser.feed("  Downloading the DFlash2 drafter… 0.86 of 1.21 GB\r".as_bytes());
        }
        assert_eq!(parser.events().len(), events);
        // Empaquetarlo ya no es descargar.
        parser.feed("  Packing the DFlash2 drafter for the engine… 1.21 of 1.21 GB\r".as_bytes());
        assert_eq!(now(&parser), preparing);
        assert_eq!(parser.garbage_lines(), 0);
        // Frases parecidas que no llevan cifras, o de otra cosa, no cuentan.
        parser.feed(b"DFlash2 is the drafter: the MTP draft layer is not downloaded\n");
        assert_eq!(parser.garbage_lines(), 1);
        parser.feed(b"Downloading the DFlash2 drafter... x of 1.21 GB\n");
        assert_eq!(now(&parser), preparing);
        parser.feed(
            b"{\"schema_version\":1,\"event\":\"step\",\"n\":7,\"title\":\"writing the start script\"}\n",
        );
        assert_eq!(now(&parser).0, Configuring);
    }

    /// Sin nada que bajar, la quietud no es «esperando al servidor».
    #[test]
    fn instalar_y_configurar_no_esperan_a_ningun_servidor() {
        use StrataDownloadPhase::*;
        let state = |phase, total| strata_meter_state(phase, 0, total, 0, 0, 999_999, true);
        for phase in [Installing, Preparing, Configuring] {
            assert_eq!(state(phase, 0), StrataDownloadState::Active, "{phase:?}");
            assert_eq!(state(phase, 10), StrataDownloadState::Waiting, "{phase:?}");
        }
        assert_eq!(state(Downloading, 0), StrataDownloadState::Waiting);
    }

    /// La deduplicación del observador: instantáneas idénticas NO se reenvían
    /// (el instalador puede reportar el mismo snapshot una y otra vez sin
    /// bytes nuevos); las que avanzan SÍ. El timestamp no forma parte de la
    /// comparación (si formara, cada lectura reenviaría el mismo snapshot).
    #[test]
    fn la_deduplicación_del_observador_no_reenvía_el_mismo_snapshot() {
        struct Recorder(Arc<Mutex<Vec<StrataDownloadProgressDto>>>);
        impl StrataDownloadObserver for Recorder {
            fn progress(&self, progress: StrataDownloadProgressDto) {
                if let Ok(mut guard) = self.0.lock() {
                    guard.push(progress);
                }
            }
        }
        let seen = Arc::new(Mutex::new(Vec::<StrataDownloadProgressDto>::new()));
        let parser = Arc::new(Mutex::new(StrataJsonlParser::new()));
        let meter = Arc::new(Mutex::new(DownloadMeter::default()));
        let observer = download_output_observer(
            Arc::clone(&parser),
            Arc::clone(&meter),
            Some(Arc::new(Recorder(Arc::clone(&seen)))),
        );
        let progress_line = |done: u64| {
            format!(
                "{{\"schema_version\":1,\"event\":\"progress\",\"label\":\"modelo\",\"done_bytes\":{done},\"total_bytes\":1000}}\n"
            )
        };
        // El mismo snapshot tres veces: solo una notificación.
        observer(progress_line(100).as_bytes());
        observer(progress_line(100).as_bytes());
        observer(progress_line(100).as_bytes());
        // Bytes nuevos: nueva notificación (aunque la etiqueta no cambie).
        observer(progress_line(200).as_bytes());
        // Misma etiqueta, nuevos bytes + salto de fase por etiqueta.
        observer(
            format!(
                "{{\"schema_version\":1,\"event\":\"progress\",\"label\":\"Verifying modelo\",\"done_bytes\":300,\"total_bytes\":1000}}\n"
            )
            .as_bytes(),
        );
        let snapshots = seen.lock().expect("mutex del observador").clone();
        assert_eq!(snapshots.len(), 3, "notificaciones: {}", snapshots.len());
        assert_eq!(snapshots[0].done_bytes, 100);
        assert_eq!(snapshots[1].done_bytes, 200);
        assert_eq!(snapshots[2].phase, StrataDownloadPhase::Verifying);
        // El timestamp viaja en cada instantánea notificada.
        assert!(snapshots.iter().all(|s| s.observed_at_ms > 0));
    }

    // ── Medidor de descarga (CORRECCIÓN 3 T1.7B) ─────────────────────────

    /// Contadores de E/S ficticios para las pruebas del medidor.
    fn io_counters(write_bytes: u64, read_bytes: u64) -> JobIoCounters {
        JobIoCounters {
            read_bytes,
            write_bytes,
            read_ops: 0,
            write_ops: 0,
        }
    }

    /// La velocidad media móvil mide una tasa sostenida (500 MB en 5 s →
    /// 100 MB/s) y no finge precisión en tramos cortos (< 2 s → 0) ni con
    /// bytes que no avanzan (→ 0). La velocidad de LECTURA es independiente
    /// de la de escritura (la fase «Comprobando el archivo» LEE).
    #[test]
    fn la_velocidad_media_mide_las_tasas_sostenidas() {
        let sample = |at_ms: u64, write_bytes: u64, read_bytes: u64| StrataIoSample {
            at_ms,
            write_bytes,
            read_bytes,
        };
        // Escritura: 500 MB en 5 s → 100 MB/s.
        let samples = vec![sample(0, 0, 0), sample(5_000, 500_000_000, 0)];
        assert_eq!(io_moving_speed(&samples, 5_000, false), 100_000_000);
        // Lectura: 1,7 GB en 2 s → 850 MB/s (la escritura no cuenta).
        let samples = vec![sample(0, 0, 0), sample(2_000, 0, 1_700_000_000)];
        assert_eq!(io_moving_speed(&samples, 2_000, true), 850_000_000);
        assert_eq!(io_moving_speed(&samples, 2_000, false), 0);
        // Tramo demasiado corto: no finge precisión.
        let samples = vec![sample(0, 0, 0), sample(1_500, 500_000_000, 0)];
        assert_eq!(io_moving_speed(&samples, 1_500, false), 0);
        // Una sola muestra: no calculable (nunca se inventa una cifra).
        let samples = vec![sample(0, 500_000_000, 0)];
        assert_eq!(io_moving_speed(&samples, 0, false), 0);
        // Bytes que no avanzan: 0 (aunque haya muestras).
        let samples = vec![sample(0, 500_000_000, 0), sample(5_000, 500_000_000, 0)];
        assert_eq!(io_moving_speed(&samples, 5_000, false), 0);
    }

    /// El progreso MOSTRADO (PURO, CORRECCIÓN 3b): máximo entre el mayor
    /// evento de Strata y (bytes ya presentes + escritos medidos), acotado
    /// al total. NUNCA retrocede: ambos términos son monotónicos.
    #[test]
    fn el_progreso_mostrado_es_el_maximo_acotado_al_total() {
        // Evento 0,3 GB vs medida 0,3+5,1 GB → manda la medida (5,4 GB).
        assert_eq!(
            monotonic_done_bytes(300_000_000, 5_400_000_000, 19_400_000_000),
            5_400_000_000
        );
        // Evento mayor que la medida → manda el evento.
        assert_eq!(
            monotonic_done_bytes(16_000_000_000, 5_400_000_000, 17_600_000_000),
            16_000_000_000
        );
        // Superaría el total: se acota (nunca se afirma más de lo total).
        assert_eq!(
            monotonic_done_bytes(17_000_000_000, 20_000_000_000, 17_600_000_000),
            17_600_000_000
        );
        // La medida solo crece (contadores del kernel): el resultado no
        // retrocede (5,1 → 6,3 GB de la captura real).
        let anterior = monotonic_done_bytes(300_000_000, 5_100_000_000, 19_400_000_000);
        let posterior = monotonic_done_bytes(300_000_000, 6_300_000_000, 19_400_000_000);
        assert!(posterior > anterior, "la barra sube, nunca baja");
    }

    /// El estado llano del medidor refleja la actividad REAL: normal,
    /// tramo final lento («va más lento» con la caída MEDIDA), espera al
    /// servidor (SOLO sin contadores avanzando Y con medición disponible)
    /// y comprobación (lectura).
    #[test]
    fn el_estado_del_medidor_refleja_la_actividad_real() {
        use StrataDownloadState::*;
        // Actividad normal: ≥ 90 % pero al ritmo del pico → Active.
        assert_eq!(
            strata_meter_state(
                StrataDownloadPhase::Downloading,
                16_000_000_000,
                17_600_000_000,
                45_000_000,
                50_000_000,
                0,
                true,
            ),
            Active
        );
        // Tramo final: ≥ 90 % y velocidad < 60 % del pico → Finishing.
        assert_eq!(
            strata_meter_state(
                StrataDownloadPhase::Downloading,
                17_100_000_000,
                17_600_000_000,
                1_700_000,
                45_000_000,
                0,
                true,
            ),
            Finishing
        );
        // < 90 % aunque haya caída → Active (no es el tramo final).
        assert_eq!(
            strata_meter_state(
                StrataDownloadPhase::Downloading,
                8_000_000_000,
                17_600_000_000,
                1_700_000,
                45_000_000,
                0,
                true,
            ),
            Active
        );
        // Contadores quietos (actividad medida ≥ 10 s) → Waiting.
        assert_eq!(
            strata_meter_state(
                StrataDownloadPhase::Downloading,
                8_000_000_000,
                17_600_000_000,
                0,
                45_000_000,
                10_000,
                true,
            ),
            Waiting
        );
        // Sin medición disponible NUNCA Waiting (se declara la ausencia,
        // no se inventa una espera).
        assert_eq!(
            strata_meter_state(
                StrataDownloadPhase::Downloading,
                8_000_000_000,
                17_600_000_000,
                0,
                0,
                999_999,
                false,
            ),
            Active
        );
        // Fase «verificando» → Verifying (Strata LEE; aunque los
        // contadores estén quietos, la fase manda la presentación).
        assert_eq!(
            strata_meter_state(StrataDownloadPhase::Verifying, 0, 0, 0, 0, 999_999, true,),
            Verifying
        );
    }

    /// La secuencia REAL de la captura (CORRECCIÓN 3b, 2026-12-13): eventos
    /// 0,3 GB repetidos con 5,1→6,3 GB escritos —la barra SUBE y NUNCA
    /// baja. La estimación NO se reinicia con el evento repetido y el
    /// evento real ya no la hace bajar aunque sea menor (la regla antiga
    /// hacía RETROCEDER la barra: 0,5→0,3 GB en la máquina real).
    #[test]
    fn la_barra_sube_y_nunca_baja_con_eventos_repetidos() {
        use StrataDownloadPhase::Downloading;
        let mut meter = DownloadMeter::default();
        // Sin evento real no se publica nada (no se fabrica una fase).
        assert!(
            meter
                .on_io_sample(io_counters(1_000_000, 0), 1_000)
                .is_none()
        );
        // Primer evento real: 0,3 GB de 19,4 GB (la etiqueta de la captura).
        // El ancla es la última muestra anterior al evento (W = 1 MB).
        let dto = meter
            .on_real_event(
                Downloading,
                "Inkling-2-Mini-SQ-20.strata",
                300_000_000,
                19_400_000_000,
                1_500,
            )
            .expect("instantánea del evento real");
        assert_eq!(dto.done_bytes, 300_000_000);
        assert_eq!(dto.done_source, StrataProgressSource::StrataEvent);
        // Escritos medidos: 5,1 GB (la captura). Mostrado = máximo entre el
        // evento (0,3) y la medida (0,3 + 5,1 − 0,001 desde el ancla): la
        // barra SUBE.
        let dto = meter
            .on_io_sample(io_counters(5_100_000_000, 0), 30_000)
            .expect("instantánea medida");
        assert_eq!(dto.done_bytes, 5_399_000_000);
        assert_eq!(dto.done_source, StrataProgressSource::Estimated);
        // Strata REPITE el evento (los mismos bytes): la estimación NO se
        // reinicia —la barra NO baja— y el momento del evento no se
        // refresca (se conserva cuando Strata lo reportó la primera vez).
        let dto = meter
            .on_real_event(
                Downloading,
                "Inkling-2-Mini-SQ-20.strata",
                300_000_000,
                19_400_000_000,
                40_000,
            )
            .expect("instantánea del evento repetido");
        assert_eq!(dto.done_bytes, 5_399_000_000);
        assert_eq!(dto.done_source, StrataProgressSource::Estimated);
        assert_eq!(dto.last_event_at_ms, 1_500);
        // Escritos que siguen llegando: 6,3 GB —la barra SUBE otra vez.
        let dto = meter
            .on_io_sample(io_counters(6_300_000_000, 0), 60_000)
            .expect("instantánea medida");
        assert_eq!(dto.done_bytes, 6_599_000_000);
        // Un evento real MENOR ya no la hace bajar (regla antiga: bajaba).
        let dto = meter
            .on_real_event(
                Downloading,
                "Inkling-2-Mini-SQ-20.strata",
                100_000_000,
                19_400_000_000,
                70_000,
            )
            .expect("instantánea del evento menor");
        assert_eq!(dto.done_bytes, 6_599_000_000);
        // Procedencia CRUD: el último evento es el menor (lo que Strata dijo
        // la última vez viaja tal cual).
        assert_eq!(dto.last_event_done_bytes, 100_000_000);
    }

    /// Reanudación con .part previo (CORRECCIÓN 3b): el PRIMER evento de la
    /// ejecución informa los bytes ya presentes (evidencia real: 7,46 GB de
    /// 21,7 GB al reanudar el .part de Ornith); el progreso mostrado los
    /// CONSERVA y les suma lo escrito medido desde entonces.
    #[test]
    fn la_reanudacion_conserva_lo_ya_presente() {
        use StrataDownloadPhase::Downloading;
        let mut meter = DownloadMeter::default();
        // Primera muestra: empieza la medición (W = 0).
        meter.on_io_sample(io_counters(0, 0), 0);
        // Primer evento de la ejecución: reanudación (7,46 GB de 21,7 GB).
        let dto = meter
            .on_real_event(
                Downloading,
                "Ornith-1.5-35B-Q4_K_M.gguf",
                7_460_000_000,
                21_700_000_000,
                1_000,
            )
            .expect("instantánea del evento");
        assert_eq!(dto.done_bytes, 7_460_000_000);
        // Escritos nuevos tras el evento: +0,4 GB —mostrado = 7,46 + 0,4 (el
        // .part previo se conserva).
        let dto = meter
            .on_io_sample(io_counters(400_000_000, 0), 5_000)
            .expect("instantánea medida");
        assert_eq!(dto.done_bytes, 7_860_000_000);
        // Un evento repetido con los mismos bytes no pierde lo ya presente.
        let dto = meter
            .on_real_event(
                Downloading,
                "Ornith-1.5-35B-Q4_K_M.gguf",
                7_460_000_000,
                21_700_000_000,
                6_000,
            )
            .expect("instantánea del evento repetido");
        assert_eq!(dto.done_bytes, 7_860_000_000);
    }

    /// Cambio de fase (CORRECCIÓN 3b): la barra de la fase nueva empieza de
    /// cero (su propio evento) y la de la fase anterior NO baja (su
    /// rastreador se conserva: al volver a ella, retoma su máximo).
    #[test]
    fn el_cambio_de_fase_empieza_de_cero_sin_bajar_la_anterior() {
        use StrataDownloadPhase::*;
        let mut meter = DownloadMeter::default();
        meter.on_io_sample(io_counters(0, 0), 0);
        // Descargando: 17 GB de 17,6 GB (los 17 GB ya están ESCRITOS: el
        // contador del job los mide antes del evento).
        meter.on_io_sample(io_counters(17_000_000_000, 0), 1_000);
        meter.on_real_event(Downloading, "modelo", 17_000_000_000, 17_600_000_000, 1_500);
        // «Comprobando el archivo»: SU barra empieza de cero (bytes del
        // hash), no de los 17 GB de la descarga.
        let dto = meter
            .on_real_event(
                Verifying,
                "Verifying modelo",
                500_000_000,
                17_600_000_000,
                3_000,
            )
            .expect("instantánea de comprobación");
        assert_eq!(dto.phase, Verifying);
        assert_eq!(dto.done_bytes, 500_000_000);
        // Vuelta a descargando (misma fase+etiqueta): su rastreador se
        // CONSERVA —la barra de la fase anterior no baja (17 GB, no 200 MB)—.
        let dto = meter
            .on_real_event(Downloading, "modelo", 200_000_000, 17_600_000_000, 4_000)
            .expect("instantánea posterior");
        assert_eq!(dto.phase, Downloading);
        assert_eq!(dto.done_bytes, 17_000_000_000);
    }

    /// Tope al total (CORRECCIÓN 3b): el término medido no pasa del total
    /// de la fase (margen declarado: otros archivos del árbol + reescrituras
    /// de trozos) y un evento menor no baja la barra acotada.
    #[test]
    fn el_progreso_mostrado_no_pasa_del_total() {
        use StrataDownloadPhase::Downloading;
        let mut meter = DownloadMeter::default();
        meter.on_io_sample(io_counters(0, 0), 0);
        meter.on_real_event(Downloading, "modelo", 17_000_000_000, 17_600_000_000, 1_000);
        // Escrituras que superarían el total (margen del árbol): se acotan.
        let dto = meter
            .on_io_sample(io_counters(30_000_000_000, 0), 2_000)
            .expect("instantánea medida");
        assert_eq!(dto.done_bytes, 17_600_000_000);
        // Un evento real menor no baja la barra acotada al total.
        let dto = meter
            .on_real_event(Downloading, "modelo", 16_000_000_000, 17_600_000_000, 3_000)
            .expect("instantánea del evento");
        assert_eq!(dto.done_bytes, 17_600_000_000);
    }

    /// La actividad medida se reinicia con los contadores que avanzan: la
    /// referencia del silencio (`lastActivityMs`) es el último avance, no
    /// el momento del último evento ni el de la última muestra.
    #[test]
    fn la_actividad_medida_se_reinicia_con_los_contadores() {
        let mut meter = DownloadMeter::default();
        meter.on_io_sample(io_counters(0, 0), 1_000); // empieza la medición.
        meter.on_io_sample(io_counters(100_000_000, 0), 2_000); // avance: actividad a 2 s.
        meter.on_io_sample(io_counters(100_000_000, 0), 3_000); // quieto: sigue a 2 s.
        meter.on_io_sample(io_counters(100_000_000, 50_000_000), 4_000); // lectura: actividad a 4 s.
        let dto = meter
            .on_real_event(
                StrataDownloadPhase::Downloading,
                "modelo",
                0,
                1_000_000_000,
                4_500,
            )
            .expect("instantánea del evento");
        assert_eq!(
            dto.last_activity_ms, 4_000,
            "la actividad medida es la del último avance (lectura incluida)"
        );
    }

    /// La fase de comprobación muestra la velocidad de LECTURA (Strata lee,
    /// no escribe) sin porcentaje inventado: los bytes del evento son los
    /// reales del hash (lo fija el instalador) y la lectura se mide.
    #[test]
    fn la_fase_de_comprobacion_muestra_la_lectura_medida() {
        let mut meter = DownloadMeter::default();
        meter.on_io_sample(io_counters(0, 0), 0);
        meter.on_io_sample(io_counters(0, 850_000_000), 2_000);
        let dto = meter
            .on_real_event(
                StrataDownloadPhase::Verifying,
                "Verifying modelo",
                5_000_000_000,
                17_600_000_000,
                2_500,
            )
            .expect("instantánea de comprobación");
        assert_eq!(dto.state, StrataDownloadState::Verifying);
        assert_eq!(dto.read_speed_bytes_per_sec, 425_000_000); // 850 MB en 2 s.
        assert_eq!(dto.write_speed_bytes_per_sec, 0);
        // Los bytes mostrados son los del evento real (nunca se inventa un
        // porcentaje de comprobación).
        assert_eq!(dto.done_bytes, 5_000_000_000);
        assert_eq!(dto.done_source, StrataProgressSource::StrataEvent);
    }

    /// T1.8 — La fase «Comprobando el archivo» mueve la barra con los bytes
    /// LEÍDOS desde el inicio de la fase (secuencia de la evidencia real:
    /// «0,0 de 21,7 GB · 1723 MB/s (lectura)» con 17,8 GB leídos —la barra
    /// quedaba en 0 %—). Misma regla monotónica de la decisión 75(6): nunca
    /// retrocede, se acota al total y la fase de descarga anterior no baja.
    #[test]
    fn la_fase_de_comprobacion_avanza_con_los_bytes_leidos() {
        use StrataDownloadPhase::*;
        let mut meter = DownloadMeter::default();
        // Descarga terminada: 21,7 GB escritos; lecturas previas (resolución
        // de URL, módulos) que NO deben contar para la comprobación.
        meter.on_io_sample(io_counters(0, 0), 0);
        meter.on_real_event(Downloading, "modelo", 0, 21_700_000_000, 500);
        meter.on_io_sample(io_counters(21_700_000_000, 300_000_000), 1_000);
        // Strata abre la comprobación con su evento a 0 bytes.
        let dto = meter
            .on_real_event(Verifying, "Verifying modelo", 0, 21_700_000_000, 1_500)
            .expect("instantánea de comprobación");
        assert_eq!(dto.done_bytes, 0, "la comprobación empieza de cero");
        // El sistema mide 17,8 GB leídos desde la apertura de la fase.
        let dto = meter
            .on_io_sample(io_counters(21_700_000_000, 18_100_000_000), 12_000)
            .expect("instantánea medida");
        assert_eq!(dto.state, StrataDownloadState::Verifying);
        assert_eq!(dto.done_bytes, 17_800_000_000);
        assert_eq!(dto.done_source, StrataProgressSource::Estimated);
        assert_eq!(
            dto.last_event_done_bytes, 0,
            "el evento crudo viaja tal cual"
        );
        // Un evento repetido de Strata (0 bytes) no baja la barra: no hay
        // nada nuevo que publicar (deduplicación del medidor) y el estado
        // del medidor conserva los 17,8 GB.
        assert!(
            meter
                .on_real_event(Verifying, "Verifying modelo", 0, 21_700_000_000, 12_500)
                .is_none(),
            "el evento repetido no publica una instantánea distinta"
        );
        let dto = meter.snapshot(12_500).expect("estado del medidor");
        assert_eq!(dto.done_bytes, 17_800_000_000);
        // Lecturas que superarían el total (margen del árbol): acotadas.
        let dto = meter
            .on_io_sample(io_counters(21_700_000_000, 60_000_000_000), 20_000)
            .expect("instantánea acotada");
        assert_eq!(dto.done_bytes, 21_700_000_000);
        // La fase de descarga conserva su barra (no baja por la comprobación).
        let dto = meter
            .on_real_event(Downloading, "modelo", 0, 21_700_000_000, 21_000)
            .expect("vuelta a la fase de descarga");
        assert_eq!(dto.done_bytes, 21_700_000_000);
    }

    /// T1.8 — Las ESCRITURAS no cuentan en la comprobación ni las LECTURAS en
    /// la descarga: cada fase usa su contador.
    #[test]
    fn cada_fase_usa_su_contador() {
        use StrataDownloadPhase::*;
        let mut meter = DownloadMeter::default();
        meter.on_io_sample(io_counters(0, 0), 0);
        meter.on_real_event(Downloading, "modelo", 0, 1_000_000_000, 100);
        // Solo lecturas durante la descarga: la barra de descarga no se mueve.
        let dto = meter
            .on_io_sample(io_counters(0, 600_000_000), 1_000)
            .expect("instantánea de descarga");
        assert_eq!(dto.done_bytes, 0);
        meter.on_real_event(Verifying, "Verifying modelo", 0, 1_000_000_000, 1_500);
        // Solo escrituras durante la comprobación: su barra no se mueve.
        let dto = meter
            .on_io_sample(io_counters(400_000_000, 600_000_000), 2_000)
            .expect("instantánea de comprobación");
        assert_eq!(dto.done_bytes, 0);
    }

    // ── Manager (plazas propia + compartida) ─────────────────────────────

    #[test]
    fn el_manager_permite_una_sola_descarga_a_la_vez() {
        let gate = Arc::new(OperationGate::new());
        let manager = StrataDownloadManager::new(Arc::clone(&gate));
        // Sin descarga: libre.
        assert!(!manager.status().in_progress);
        assert!(!manager.cancel(), "nada que cancelar");
        // Primera descarga: reserva las dos plazas.
        let guard = manager
            .begin("strata-ficticia", "qwen", "Q2_0", 1_700_000_000_000)
            .expect("primera descarga");
        assert!(manager.status().in_progress);
        assert_eq!(manager.status().family.as_deref(), Some("qwen"));
        assert_eq!(manager.status().model.as_deref(), Some("Q2_0"));
        assert!(manager.cancel(), "cancelación pedida");
        // Segunda descarga concurrente: rechazada (no se encola).
        let err = manager
            .begin("strata-ficticia", "gyro", "Gyro-S", 1_700_000_000_001)
            .expect_err("debe rechazar");
        assert_eq!(err.code(), "operationInProgress");
        // La plaza compartida también la ocupa OTRA operación de motor.
        drop(guard);
        assert!(!manager.status().in_progress);
        gate.try_acquire(OperationKind::Install)
            .expect("plaza libre");
        let err = manager
            .begin("strata-ficticia", "qwen", "Q2_0", 1_700_000_000_002)
            .expect_err("ocupada por instalación");
        assert_eq!(err.code(), "operationInProgress");
        assert!(
            err.to_string().contains("operation.label.install"),
            "{}",
            err
        );
        gate.release();
    }

    #[test]
    fn el_guard_libera_las_plazas_aunque_haya_pánico() {
        let gate = Arc::new(OperationGate::new());
        let manager = StrataDownloadManager::new(Arc::clone(&gate));
        {
            let _guard = manager
                .begin("strata-ficticia", "qwen", "Q2_0", 1_700_000_000_000)
                .expect("reserva");
            assert_eq!(gate.current(), Some(OperationKind::StrataModel));
        } // el guard cae aquí: ambas plazas liberadas.
        assert_eq!(gate.current(), None);
        assert!(!manager.status().in_progress);
    }

    // ── Golden del contrato de descarga (T1.7B-1) ────────────────────────

    /// Golden del INFORME de descarga y del ERROR de comando: la FORMA del
    /// contrato (claves camelCase, tipos) con valores FICTICIOS
    /// deterministas. La regresión TS valida la aceptación real.
    #[test]
    fn el_contrato_de_descarga_deja_un_golden() {
        let report = StrataDownloadReportDto {
            installation_id: "strata-ficticia".to_string(),
            family: "qwen".to_string(),
            model: "Q2_0".to_string(),
            context_tokens: 32768,
            run_config: Some(r"C:\ficticio\Strata-data\strata-qwen-q2_0.json".to_string()),
            finished_at_ms: 1_700_000_000_000,
        };
        crate::engines::golden::assert_golden("strata_model_download_report", &report);
        let error = StrataDownloadCommandError {
            code: StrataDownloadError::UnknownModel("".into())
                .code()
                .to_string(),
            message: UiText::new("strataDownload.error.unknownModel")
                .text("family", "qwen")
                .text("model", "NOEXISTE"),
            // Rechazo SIN ejecución: no hay detalle que detallar (`None` no
            // se serializa: el golden del contrato no cambia).
            detail: None,
        };
        crate::engines::golden::assert_golden("strata_model_download_error", &error);
    }
}
