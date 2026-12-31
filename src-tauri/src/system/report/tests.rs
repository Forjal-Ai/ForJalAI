//! Pruebas del informe para soporte (T6).

use super::*;
use crate::closing::Cause;
use crate::engines::install::ReceiptWarning;
use crate::processes::diagnostics::{DiagnosticsLimits, diagnose_with_limits};
use crate::processes::logs::{LogBuffer, LogQuery};
use crate::processes::supervisor::SupervisorState;
use crate::system::fake::{gpu_nvidia, maquina_windows_x64_avx2};

const HOME: &str = r"C:\Users\Ana García";

fn facts() -> SystemFacts {
    SystemFacts {
        os_name: Some("Windows".into()),
        os_version: Some("10.0.26100".into()),
        cpu_model: Some("AMD Ryzen 7 5800X 8-Core Processor".into()),
        physical_cores: Some(8),
        logical_cores: Some(16),
        ram_total_bytes: Some(34_359_738_368),
        ram_available_bytes: Some(17_179_869_184),
        disk_free_bytes: None,
        gpus: vec![gpu_nvidia(
            0,
            "NVIDIA GeForce RTX 3060",
            Some("8.6"),
            Some(12),
            Some(12_884_901_888),
        )],
        nvidia_detection_conclusive: true,
        probe_notes: vec![
            UiText::new("probe.volume.notMounted")
                .text("path", r"C:\Users\Ana García\AppData\Roaming\forjal"),
        ],
        ..maquina_windows_x64_avx2()
    }
}

fn status() -> SupervisorStatus {
    SupervisorStatus {
        state: SupervisorState::Error,
        generation: 3,
        pid: None,
        exit_code: Some(1),
        uptime_ms: Some(42_500),
        last_error: Some(
            UiText::new("supervisor.last.endedStarting")
                .int("pid", 4242)
                .int("code", 1),
        ),
        run_label: Some("perfil-de-ana".into()),
        start_requests: 3,
        stop_requests: 1,
        restart_requests: 0,
        ready_count: 1,
        unexpected_terminations: 1,
    }
}

fn records(lines: &[(LogSource, &str)]) -> Vec<LogRecord> {
    let mut buffer = LogBuffer::new();
    for (source, line) in lines {
        buffer.push(3, *source, line);
    }
    buffer.query(&LogQuery {
        limit: usize::MAX,
        ..LogQuery::default()
    })
}

fn diagnostics(records: &[LogRecord], incomplete: bool) -> SupervisorDiagnostics {
    SupervisorDiagnostics {
        generation: 3,
        findings: diagnose_with_limits(records, &DiagnosticsLimits::default()),
        records_analyzed: records.len(),
        records_in_buffer: records.len(),
        snapshot_capped: false,
        buffer_discontinuity: incomplete,
        dropped_records: 0,
        cleared_records: 0,
        truncated_records: 0,
    }
}

fn closings() -> [Closing; 2] {
    let closing = |at_ms, cause| Closing {
        at_ms,
        version: "0.5.0".into(),
        cause,
    };
    [
        closing(1_764_000_000_000, Cause::Unknown),
        closing(
            1_764_900_000_000,
            Cause::Own {
                place: r"C:\Users\Ana García\forjal\src\lib.rs:3:1".into(),
                message: "index out of bounds: the len is 3 but the index is 7".into(),
            },
        ),
    ]
}

fn full_report() -> SupportReportDto {
    let records = records(&[
        (
            LogSource::Stdout,
            r"loading C:\Users\Ana García\modelos\qwen.basalt",
        ),
        (
            LogSource::Stderr,
            r#"{"path":"c:\\users\\ana garcía\\modelos","error":"out of memory"}"#,
        ),
        (LogSource::Supervisor, "proceso terminado"),
    ]);
    compose(
        &ReportInput {
            app_version: "0.6.0",
            facts: &facts(),
            receipts: &ReceiptScan {
                receipts: Vec::new(),
                warnings: vec![ReceiptWarning {
                    code: "receiptUnreadable".into(),
                    message: UiText::new("install.receipt.rootNotRead")
                        .text("path", r"C:\Users\Ana García\AppData\Local\forjal")
                        .text("error", "Acceso denegado"),
                    path: None,
                }],
            },
            status: &status(),
            diagnostics: &diagnostics(&records, true),
            logs: &RunLogsWithoutChat {
                records,
                withheld: 12,
            },
            closings: &closings(),
        },
        Some(HOME),
        1_765_000_000_000,
    )
}

#[test]
fn la_carpeta_personal_no_aparece_en_ningun_dato() {
    let json = serde_json::to_string(&full_report()).unwrap();
    let lower = json.to_lowercase();
    assert!(!lower.contains("ana garc"), "{json}");
    // Se ve dónde estaba: 1 nota del equipo, 1 aviso, 1 cierre y 2 líneas de registro.
    assert_eq!(json.matches(HOME_PLACEHOLDER).count(), 5);
    // Tampoco el perfil, que puede llevar cualquier nombre.
    assert!(!json.contains("perfil-de-ana"));
}

#[test]
fn la_carpeta_personal_se_reconoce_en_cualquier_escritura() {
    for (text, expected) in [
        (r"C:\Users\Ana\x", r"%USERPROFILE%\x"),
        (r"c:/users/ANA/x", r"%USERPROFILE%/x"),
        (r#""C:\\Users\\Ana\\x""#, r#""%USERPROFILE%\\x""#),
        (r"en C:\Users\Ana.", r"en %USERPROFILE%."),
        (r"C:\Users\Ana", r"%USERPROFILE%"),
        // Otra persona y otra unidad no son esta carpeta.
        (r"C:\Users\Anabel\x", r"C:\Users\Anabel\x"),
        (r"C:\Users\Ana-2\x", r"C:\Users\Ana-2\x"),
        (r"D:\Users\Ana\x", r"D:\Users\Ana\x"),
        (
            r"C:\Users\Ana\a C:\Users\Ana\b",
            r"%USERPROFILE%\a %USERPROFILE%\b",
        ),
    ] {
        assert_eq!(hide_home(text, r"C:\Users\Ana\"), expected, "{text}");
    }
    assert_eq!(
        hide_home(r"C:\USERS\JOSÉ\x", r"C:\Users\José"),
        r"%USERPROFILE%\x"
    );
    assert_eq!(hide_home("texto", ""), "texto");
}

#[test]
fn lo_que_falta_se_dice_y_lo_que_se_deja_fuera_tambien() {
    let report = full_report();
    let codes: Vec<&str> = report
        .sections
        .iter()
        .flat_map(|section| section.lines.iter().map(|line| line.code))
        .collect();
    for code in [
        "report.engine.none",
        "report.logs.withheld",
        "report.checks.incomplete",
        "report.run.exitCode",
        "report.run.lastError",
    ] {
        assert!(codes.contains(&code), "falta {code}");
    }
    let disk = report.sections[1]
        .lines
        .iter()
        .find(|line| line.code == "report.machine.disk")
        .unwrap();
    assert!(disk.has("report.data.unknown"));
}

#[test]
fn solo_entran_los_registros_mas_recientes_y_se_dice_cuantos_hay_antes() {
    let lines: Vec<String> = (0..MAX_LOG_LINES + 5)
        .map(|n| format!("línea {n}"))
        .collect();
    let records = records(
        &lines
            .iter()
            .map(|line| (LogSource::Stdout, line.as_str()))
            .collect::<Vec<_>>(),
    );
    let lines = log_lines(&RunLogsWithoutChat {
        records,
        withheld: 0,
    });
    assert_eq!(lines.len(), MAX_LOG_LINES + 1);
    assert_eq!(lines[0], UiText::new("report.logs.older").int("count", 5));
    assert!(lines[1].carries("línea 5"));
    assert!(lines.last().unwrap().carries("línea 124"));
}

#[test]
fn los_cierres_por_un_fallo_van_del_mas_nuevo_al_mas_antiguo() {
    let lines = closing_lines(&closings());
    let codes: Vec<&str> = lines.iter().map(|line| line.code).collect();
    assert_eq!(codes, ["report.closing.detailed", "report.closing.plain"]);
    assert!(lines[0].carries("index out of bounds: the len is 3 but the index is 7"));
    let none: Vec<&str> = closing_lines(&[]).iter().map(|line| line.code).collect();
    assert_eq!(none, ["report.closing.none"]);
}

#[test]
fn golden_del_informe() {
    let report = full_report();
    assert_eq!(
        crate::ui_text::unregistered(&serde_json::to_value(&report).unwrap()),
        Vec::<String>::new()
    );
    crate::engines::golden::assert_golden("support_report_get", &report);
}
