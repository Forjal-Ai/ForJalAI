//! Informe para soporte (T6, contrato 4.3).
//!
//! Rust decide QUÉ entra; la pantalla lo redacta en su idioma y lo enseña
//! antes de copiarlo. Nada se envía a ningún sitio.
//!
//! # «Sin conversaciones», por construcción
//! Un motor podría escribir parte de una pregunta en sus registros y el
//! filtrado de secretos no lo detectaría. Por eso este módulo no recibe los
//! registros completos: solo [`Supervisor::run_logs_without_chat`], que del
//! motor da lo escrito antes de que pudiera atender y, después, solo los
//! eventos del propio supervisor. Tampoco accede al almacén de
//! conversaciones.
//!
//! # Privacidad
//! La carpeta personal (que suele llevar el nombre del usuario) se sustituye
//! por `%USERPROFILE%` en TODOS los datos del informe. Nunca se leen UUID,
//! números de serie ni el nombre del equipo.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{Manager, State};

use super::cache::{CachedSystemFacts, SystemFactsCache};
use crate::closing::{self, Closing};
use crate::engines::install::ReceiptScan;
use crate::engines::system_facts::{GpuVendor, SystemFacts};
use crate::processes::logs::{LogRecord, LogSource};
use crate::processes::supervisor::RunLogsWithoutChat;
use crate::processes::{DiagnosticsLimits, Supervisor, SupervisorDiagnostics, SupervisorStatus};
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};
use crate::ui_text::{UiParam, UiText};

/// Registros que entran en el informe (los más recientes).
const MAX_LOG_LINES: usize = 120;

/// Lo que sustituye a la carpeta personal.
const HOME_PLACEHOLDER: &str = "%USERPROFILE%";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportSection {
    pub title: UiText,
    pub lines: Vec<UiText>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportReportDto {
    pub taken_at_ms: u64,
    pub sections: Vec<ReportSection>,
}

/// Todo lo que el informe puede contar (no hay otra entrada).
struct ReportInput<'a> {
    app_version: &'a str,
    facts: &'a SystemFacts,
    receipts: &'a ReceiptScan,
    status: &'a SupervisorStatus,
    diagnostics: &'a SupervisorDiagnostics,
    logs: &'a RunLogsWithoutChat,
    /// T16: los últimos cierres por un fallo.
    closings: &'a [Closing],
}

fn compose(input: &ReportInput<'_>, home: Option<&str>, taken_at_ms: u64) -> SupportReportDto {
    let mut sections = vec![
        section("report.title.app", app_lines(input)),
        section("report.title.machine", machine_lines(input.facts)),
        section("report.title.engines", engine_lines(input.receipts)),
        section("report.title.run", run_lines(input.status)),
        section("report.title.checks", check_lines(input.diagnostics)),
        section("report.title.closings", closing_lines(input.closings)),
        section("report.title.logs", log_lines(input.logs)),
    ];
    if let Some(home) = home {
        for line in sections.iter_mut().flat_map(|section| &mut section.lines) {
            hide_home_in(line, home);
        }
    }
    SupportReportDto {
        taken_at_ms,
        sections,
    }
}

fn section(title: &'static str, lines: Vec<UiText>) -> ReportSection {
    ReportSection {
        title: UiText::new(title),
        lines,
    }
}

/// Un dato que puede faltar: lo ausente se dice, no se omite.
fn known(value: Option<impl Into<String>>) -> UiText {
    value.map_or_else(|| UiText::new("report.data.unknown"), UiText::literal)
}

fn app_lines(input: &ReportInput<'_>) -> Vec<UiText> {
    vec![
        UiText::new("report.app.version").text("version", input.app_version),
        UiText::new("report.app.system")
            .ui("name", known(input.facts.os_name.clone()))
            .ui("version", known(input.facts.os_version.clone())),
    ]
}

fn machine_lines(facts: &SystemFacts) -> Vec<UiText> {
    let size = |bytes: Option<u64>| {
        bytes.map_or_else(
            || UiText::new("report.data.unknown"),
            |bytes| UiText::new("report.data.size").int("bytes", bytes),
        )
    };
    let count = |value: Option<u32>| known(value.map(|value| value.to_string()));
    let mut lines = vec![
        UiText::new("report.machine.cpu")
            .ui("name", known(facts.cpu_model.clone()))
            .ui("physical", count(facts.physical_cores))
            .ui("logical", count(facts.logical_cores)),
        UiText::new("report.machine.ram")
            .ui("total", size(facts.ram_total_bytes))
            .ui("available", size(facts.ram_available_bytes)),
        UiText::new("report.machine.disk").ui("free", size(facts.disk_free_bytes)),
    ];
    for gpu in &facts.gpus {
        let nvidia = gpu.vendor == GpuVendor::Nvidia;
        let line = UiText::new(if nvidia {
            "report.machine.gpu"
        } else {
            "report.machine.gpuOther"
        })
        .ui("name", known(gpu.name.clone()))
        .ui("memory", size(gpu.memory_total_bytes))
        .ui("driver", known(gpu.driver_version.clone()));
        lines.push(if nvidia {
            line.ui("cuda", count(gpu.cuda_driver_api))
                .ui("capability", known(gpu.compute_capability.clone()))
        } else {
            line.ui("architecture", known(gpu.architecture.clone()))
        });
        lines.extend(gpu.unknown_reason.clone());
    }
    if facts.gpus.is_empty() {
        lines.push(UiText::new(if facts.nvidia_detection_conclusive {
            "report.machine.noGpu"
        } else {
            "report.machine.gpuUnknown"
        }));
    }
    lines.extend(facts.probe_notes.iter().cloned());
    lines
}

fn engine_lines(receipts: &ReceiptScan) -> Vec<UiText> {
    let mut lines: Vec<UiText> = receipts
        .receipts
        .iter()
        .map(|receipt| {
            UiText::new("report.engine.installed")
                .text("engine", receipt.engine_id.as_str())
                .text("version", receipt.version.as_str())
        })
        .collect();
    if lines.is_empty() {
        lines.push(UiText::new("report.engine.none"));
    }
    lines.extend(
        receipts
            .warnings
            .iter()
            .map(|warning| warning.message.clone()),
    );
    lines
}

fn run_lines(status: &SupervisorStatus) -> Vec<UiText> {
    let mut lines = vec![
        UiText::new("report.run.state").text("state", status.state.code()),
        UiText::new("report.run.counters")
            .int("starts", status.start_requests)
            .int("ready", status.ready_count)
            .int("stops", status.stop_requests)
            .int("restarts", status.restart_requests)
            .int("unexpected", status.unexpected_terminations),
    ];
    if let Some(uptime_ms) = status.uptime_ms {
        lines.push(UiText::new("report.run.uptime").int("seconds", uptime_ms / 1000));
    }
    if let Some(code) = status.exit_code {
        lines.push(UiText::new("report.run.exitCode").int("code", code));
    }
    if let Some(error) = &status.last_error {
        lines.push(UiText::new("report.run.lastError").ui("error", error.clone()));
    }
    lines
}

/// Del más nuevo al más antiguo.
fn closing_lines(closings: &[Closing]) -> Vec<UiText> {
    if closings.is_empty() {
        return vec![UiText::new("report.closing.none")];
    }
    closings.iter().rev().map(closing::report_line).collect()
}

/// Los hallazgos son textos fijos con recuentos: nunca citan una línea.
fn check_lines(diagnostics: &SupervisorDiagnostics) -> Vec<UiText> {
    let mut lines: Vec<UiText> = diagnostics
        .findings
        .iter()
        .flat_map(|finding| {
            [
                finding.title.clone(),
                finding.observation.clone(),
                finding.recommendation.clone(),
            ]
        })
        .collect();
    if lines.is_empty() {
        lines.push(UiText::new("report.checks.none"));
    }
    if diagnostics.snapshot_capped || diagnostics.buffer_discontinuity {
        lines.push(UiText::new("report.checks.incomplete"));
    }
    lines
}

fn log_lines(logs: &RunLogsWithoutChat) -> Vec<UiText> {
    let mut lines = Vec::new();
    if logs.withheld > 0 {
        lines.push(UiText::new("report.logs.withheld").int("count", logs.withheld));
    }
    let older = logs.records.len().saturating_sub(MAX_LOG_LINES);
    if older > 0 {
        lines.push(UiText::new("report.logs.older").int("count", older));
    }
    if logs.records.is_empty() {
        lines.push(UiText::new("report.logs.none"));
    }
    lines.extend(logs.records[older..].iter().map(log_line));
    lines
}

fn log_line(record: &LogRecord) -> UiText {
    let source = match record.source {
        LogSource::Stdout => "stdout",
        LogSource::Stderr => "stderr",
        LogSource::Supervisor => "supervisor",
    };
    UiText::new("report.logs.line")
        .text("source", source)
        .text("message", record.message.as_str())
}

/// Sustituye la carpeta personal en un texto y en todos los que lleva dentro.
fn hide_home_in(text: &mut UiText, home: &str) {
    for param in text.params.values_mut() {
        match param {
            UiParam::Text(value) => *value = hide_home(value, home),
            UiParam::Ui(inner) => hide_home_in(inner, home),
            UiParam::List(items) => items.iter_mut().for_each(|item| hide_home_in(item, home)),
            UiParam::Int(_) | UiParam::Number(_) => {}
        }
    }
}

/// Sustituye la carpeta personal, esté escrita con `\`, `/` o `\\` (como en
/// JSON), y sin distinguir mayúsculas (tampoco en letras con tilde).
fn hide_home(text: &str, home: &str) -> String {
    let home: Vec<char> = home.trim_end_matches(['\\', '/']).chars().collect();
    if home.is_empty() {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut result = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        match match_home(&chars[at..], &home) {
            Some(length) => {
                result.push_str(HOME_PLACEHOLDER);
                at += length;
            }
            None => {
                result.push(chars[at]);
                at += 1;
            }
        }
    }
    result
}

/// Letras de `text` que ocupa la carpeta personal si empieza por ella. El
/// nombre tiene que acabar ahí: `C:\Users\Ana` no es `C:\Users\Anabel`.
fn match_home(text: &[char], home: &[char]) -> Option<usize> {
    let separator = |letter: char| letter == '\\' || letter == '/';
    let mut at = 0;
    for &expected in home {
        let actual = *text.get(at)?;
        if separator(expected) {
            if !separator(actual) {
                return None;
            }
            while text.get(at).copied().is_some_and(separator) {
                at += 1;
            }
        } else if actual.to_lowercase().eq(expected.to_lowercase()) {
            at += 1;
        } else {
            return None;
        }
    }
    let ends = text
        .get(at)
        .is_none_or(|next| !next.is_alphanumeric() && !matches!(next, '_' | '-'));
    ends.then_some(at)
}

/// Comando IPC: compone el informe. Solo lectura; no lo guarda ni lo envía.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn support_report_get(
    app: tauri::AppHandle,
    cache: State<'_, SystemFactsCache>,
    supervisor: State<'_, Arc<Supervisor>>,
) -> Result<SupportReportDto, UiText> {
    let CachedSystemFacts { facts, .. } =
        super::ipc::resolve_system_facts(&app, &cache, true).await?;
    let supervisor = Arc::clone(&supervisor);
    tauri::async_runtime::spawn_blocking(move || {
        let receipts = crate::engines::install::app_installation_root(&app)
            .map(|root| crate::engines::install::scan_receipts(&root))
            .unwrap_or_default();
        let home = app.path().home_dir().ok();
        let home = home.map(|home| home.to_string_lossy().into_owned());
        compose(
            &ReportInput {
                app_version: &app.package_info().version.to_string(),
                facts: &facts,
                receipts: &receipts,
                status: &supervisor.status(),
                diagnostics: &supervisor.diagnose_generation(
                    supervisor.last_run_generation(),
                    &DiagnosticsLimits::default(),
                ),
                logs: &supervisor.run_logs_without_chat(),
                closings: &closing::history(),
            },
            home.as_deref(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as u64)
                .unwrap_or(0),
        )
    })
    .await
    .map_err(|error| UiText::new("report.error.failed").text("error", error.to_string()))
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("report.error.failed", &[("error", ParamKind::Text)]),
    UiCode::new("report.data.unknown", &[]),
    UiCode::new("report.data.size", &[("bytes", ParamKind::Int)]),
    UiCode::new("report.title.app", &[]),
    UiCode::new("report.title.closings", &[]),
    UiCode::new("report.closing.none", &[]),
    UiCode::new("report.title.machine", &[]),
    UiCode::new("report.title.engines", &[]),
    UiCode::new("report.title.run", &[]),
    UiCode::new("report.title.checks", &[]),
    UiCode::new("report.title.logs", &[]),
    UiCode::new("report.app.version", &[("version", ParamKind::Text)]),
    UiCode::new(
        "report.app.system",
        &[("name", ParamKind::UiText), ("version", ParamKind::UiText)],
    ),
    UiCode::new(
        "report.machine.cpu",
        &[
            ("name", ParamKind::UiText),
            ("physical", ParamKind::UiText),
            ("logical", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "report.machine.ram",
        &[
            ("total", ParamKind::UiText),
            ("available", ParamKind::UiText),
        ],
    ),
    UiCode::new("report.machine.disk", &[("free", ParamKind::UiText)]),
    UiCode::new(
        "report.machine.gpuOther",
        &[
            ("name", ParamKind::UiText),
            ("memory", ParamKind::UiText),
            ("driver", ParamKind::UiText),
            ("architecture", ParamKind::UiText),
        ],
    ),
    UiCode::new(
        "report.machine.gpu",
        &[
            ("name", ParamKind::UiText),
            ("memory", ParamKind::UiText),
            ("driver", ParamKind::UiText),
            ("cuda", ParamKind::UiText),
            ("capability", ParamKind::UiText),
        ],
    ),
    UiCode::new("report.machine.noGpu", &[]),
    UiCode::new("report.machine.gpuUnknown", &[]),
    UiCode::new(
        "report.engine.installed",
        &[("engine", ParamKind::Text), ("version", ParamKind::Text)],
    ),
    UiCode::new("report.engine.none", &[]),
    UiCode::new("report.run.state", &[("state", ParamKind::Text)]),
    UiCode::new(
        "report.run.counters",
        &[
            ("starts", ParamKind::Int),
            ("ready", ParamKind::Int),
            ("stops", ParamKind::Int),
            ("restarts", ParamKind::Int),
            ("unexpected", ParamKind::Int),
        ],
    ),
    UiCode::new("report.run.uptime", &[("seconds", ParamKind::Int)]),
    UiCode::new("report.run.exitCode", &[("code", ParamKind::Int)]),
    UiCode::new("report.run.lastError", &[("error", ParamKind::UiText)]),
    UiCode::new("report.checks.none", &[]),
    UiCode::new("report.checks.incomplete", &[]),
    UiCode::new("report.logs.withheld", &[("count", ParamKind::Int)]),
    UiCode::new("report.logs.older", &[("count", ParamKind::Int)]),
    UiCode::new("report.logs.none", &[]),
    UiCode::new(
        "report.logs.line",
        &[("source", ParamKind::Text), ("message", ParamKind::Text)],
    ),
];

#[cfg(test)]
mod tests;
