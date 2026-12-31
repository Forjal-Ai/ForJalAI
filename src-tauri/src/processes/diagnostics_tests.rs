//! Pruebas del motor de diagnóstico (Fase 2.1D.3C).
//!
//! No lanzan procesos ni tocan el supervisor: la entrada se construye con un
//! [`LogBuffer`] real (saneado + redacción + secuencias incluidos) y se pasa
//! al motor.

use super::*;
use crate::processes::logs::{LogBuffer, LogSource};

/// Inserta mensajes en un buffer real y devuelve lo almacenado, tal y como lo
/// recibirá el motor (texto redactado, secuencias asignadas).
fn registros(generacion: u64, mensajes: &[&str]) -> Vec<LogRecord> {
    let mut buf = LogBuffer::new();
    for m in mensajes {
        buf.push(generacion, LogSource::Stderr, m);
    }
    buf.recent(1_000)
}

fn hallazgo<'a>(v: &'a [Diagnostic], code: DiagnosticCode) -> Option<&'a Diagnostic> {
    v.iter().find(|d| d.code == code)
}

/// Mensajes que no deben producir ningún hallazgo (uso general en varias
/// pruebas: progreso normal, información del motor y frases sin patrón).
const NORMALES: &[&str] = &[
    "llm_load_prints: load_info: context size = 4096",
    "server: listening on 127.0.0.1:8080",
    "load_backend: loaded CPU backend",
    "CUDA0: cuBLAS initialized",
    "no CUDA support was compiled in for this build of the tools",
    "progreso: 45%",
    "the requested operation completed successfully",
    "available memory: 12345 MB",
];

// ---------------------------------------------------------------------------
// Detección por categoría
// ---------------------------------------------------------------------------

#[test]
fn detecta_puerto_en_uso() {
    let regs = registros(
        1,
        &[
            "error: bind: address already in use",
            "error: port 8080 is already in use",
            "error: only one usage of each socket address (protocol/network address/port) is normally permitted",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(
        v.len(),
        1,
        "las tres frases comparten un hallazgo sin duplicar"
    );
    assert_eq!(v[0].code, DiagnosticCode::PortInUse);
    assert_eq!(v[0].severity, DiagnosticSeverity::Error);
    assert_eq!(v[0].evidence_total, 3);
    assert_eq!(v[0].evidence, vec![1, 2, 3]);
    assert!(!v[0].evidence_incomplete);
}

#[test]
fn detecta_memoria_insuficiente_sin_culpar_a_la_vram() {
    let regs = registros(
        1,
        &[
            "error: out of memory",
            "error: failed to allocate memory for kv cache",
            "ggml_mmap_init: could not allocate buffer",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    let d = &v[0];
    assert_eq!(d.code, DiagnosticCode::OutOfMemory);
    // La observación solo afirma lo que dicen los registros…
    assert!(d.observation.has("diagnosis.observation.outOfMemory"));
    // …y ni observación ni causa declaran la VRAM como culpable: la hipótesis
    // menciona explícitamente que no se distinguen RAM y VRAM.
    // (T3b 4b-4, D6 A: la frase está en el diccionario.)
    assert_eq!(d.possible_cause.code, "diagnosis.possibleCause.outOfMemory");
    // La recomendación habla de ambas posibilidades, sin promesa:
    assert!(d.recommendation.has("diagnosis.recommendation.outOfMemory"));
}

#[test]
fn detecta_fallo_inicializacion_cuda() {
    let regs = registros(
        1,
        &[
            "error: CUDA initialization failure with error: 101",
            "cuda runtime error at cuda-init.cpp: failed to initialize CUDA",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::CudaInitFailed);
    assert_eq!(v[0].evidence, vec![1, 2]);
}

/// T11: lo que escribieron de verdad llama.cpp con ROCm y con Vulkan.
#[test]
fn detecta_que_la_tarjeta_no_responde() {
    let regs = registros(
        1,
        &[
            "W ggml_backend_cuda_device_get_memory: cudaMemGetInfo failed (unspecified launch failure), returning 0/0",
            "E ROCm error: unspecified launch failure",
            "E ggml_vulkan: device lost on Vulkan0",
            "E llama_init_from_model: failed to initialize the context: vk::Queue::submit: ErrorDeviceLost",
            // Un fallo de memoria es otra cosa.
            "I srv load_model: device Vulkan0 ready",
        ],
    );
    let found = diagnose(&regs);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].code, DiagnosticCode::CardNotResponding);
    assert_eq!(found[0].code.as_str(), "CARD_NOT_RESPONDING");
    assert_eq!(found[0].evidence, vec![1, 2, 3, 4]);
}

#[test]
fn detecta_ausencia_de_dispositivos_cuda_y_es_warning() {
    let regs = registros(
        1,
        &[
            "error: no CUDA-capable device is detected",
            // Frase genérica (podría ser de otro subsistema): sin la palabra
            // «CUDA» no se diagnostica: se prefiere el falso negativo.
            "system_info: no devices were detected",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::NoCudaDevice);
    assert_eq!(v[0].severity, DiagnosticSeverity::Warning);
    assert_eq!(v[0].evidence, vec![1]);
    assert_eq!(v[0].evidence_total, 1);
}

#[test]
fn detecta_modelo_no_encontrado() {
    let regs = registros(
        1,
        &[
            "error: model file not found: C:\\modelos\\mistral.gguf",
            "the requested model does not exist",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::ModelNotFound);
    assert_eq!(v[0].evidence_total, 2);
}

#[test]
fn detecta_permiso_denegado() {
    let regs = registros(
        1,
        &[
            "error: open: permission denied",
            "CreateFile failed: Access is denied. (0x5)",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::PermissionDenied);
    assert_eq!(v[0].evidence_total, 2);
}

#[test]
fn detecta_formato_de_modelo_incompatible() {
    let regs = registros(
        1,
        &[
            "error: unsupported model version 3 in file",
            "llm_load_tensors: invalid GGUF magic in file",
            "model file appears to be corrupt",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::ModelFormatIncompatible);
    assert_eq!(v[0].evidence_total, 3);
}

#[test]
fn detecta_parametro_no_reconocido() {
    let regs = registros(
        1,
        &[
            "error: unknown argument --n-parrallel",
            "usage error: unrecognized option --n-gpu-layerss",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::UnrecognizedArgument);
    assert_eq!(v[0].evidence_total, 2);
}

#[test]
fn detecta_fallo_de_carga_del_modelo() {
    let regs = registros(1, &["error: failed to load model from 'model.gguf'"]);
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::ModelLoadFailed);
    // La causa se deriva a la línea concreta: no se inventa el motivo.
    assert!(
        v[0].possible_cause
            .has("diagnosis.possibleCause.modelLoadFailed")
    );
}

// ---------------------------------------------------------------------------
// Conservadurismo: normales y falsos positivos
// ---------------------------------------------------------------------------

#[test]
fn mensajes_normales_no_producen_hallazgos() {
    let regs = registros(1, NORMALES);
    assert!(diagnose(&regs).is_empty());
}

#[test]
fn no_clasifica_stderr_informativo_como_error() {
    // Frases típicamente informativas que los motores emiten por stderr.
    let regs = registros(
        7,
        &[
            "load_tokens: loading vocabulary",
            "system_info: n_threads = 8 / 16",
            "main: model loading progress: 12%",
        ],
    );
    for r in &regs {
        assert_eq!(r.source, LogSource::Stderr);
    }
    assert!(diagnose(&regs).is_empty());
}

#[test]
fn falsos_positivos_de_memoria_y_formato() {
    let regs = registros(
        1,
        &[
            // «memory» sin fallo de asignación: no es falta de memoria.
            "available memory: 16 GB",
            "setmem: memory cache disabled on purpose",
            // Formato no denegado: una descarga/info normal que menciona el modelo.
            "downloading model of the chat assistant",
            "loading models directory completed",
            // Puerto mencionado sin conflicto.
            "server: configured port 8080",
        ],
    );
    assert!(diagnose(&regs).is_empty());
}

#[test]
fn no_inventa_degradacion_o_temperatura_a_partir_de_logs_ambigos() {
    // Frases informativas sobre hardware: ninguna regla debe interpretarlas.
    let regs = registros(
        1,
        &[
            "nvml: driver 552.22 loaded",
            "ggml-cpu: using AVX2",
            "power draw: 120 W",
            "temperature: 65 C",
            "pcie link width: 16x",
        ],
    );
    assert!(diagnose(&regs).is_empty());
}

// ---------------------------------------------------------------------------
// Mayúsculas, mezcla de casos, entradas vacías/truncadas
// ---------------------------------------------------------------------------

#[test]
fn coincide_ignorando_mayusculas() {
    let regs = registros(
        1,
        &[
            "ERROR: ADDRESS ALREADY IN USE",
            "Failed To Allocate Memory",
            "NO CUDA-CAPABLE DEVICE IS DETECTED",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 3);
    let mut codes: Vec<_> = v.iter().map(|d| d.code.as_str()).collect();
    codes.sort();
    assert_eq!(
        codes,
        vec!["NO_CUDA_DEVICE", "OUT_OF_MEMORY", "PORT_IN_USE"]
    );
}

#[test]
fn entrada_vacia_no_produce_hallazgos() {
    assert!(diagnose(&[]).is_empty());
}

#[test]
fn registro_truncado_conservando_el_patron_sigue_diagnosticando() {
    // El límite de registro parte el mensaje tras el patrón: la coincidencia
    // está presente, pero se advierte de evidencia incompleta.
    let mut buf = LogBuffer::with_limits(crate::processes::logs::LogBufferLimits {
        record_bytes: 32,
        ..Default::default()
    });
    buf.push(
        1,
        LogSource::Stderr,
        "error: failed to allocate memory for the entire kv cache of this huge model",
    );
    let recs = buf.recent(10);
    assert!(recs[0].truncated);
    let v = diagnose(&recs);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].code, DiagnosticCode::OutOfMemory);
    assert!(v[0].evidence_incomplete);
    assert!(v[0].observation.has("diagnosis.note.truncated"));
}

#[test]
fn registro_truncado_antes_del_patron_no_inventa_nada() {
    // El límite corta justo antes del término que confirmaría el patrón.
    let mut buf = LogBuffer::with_limits(crate::processes::logs::LogBufferLimits {
        record_bytes: 40,
        ..Default::default()
    });
    buf.push(
        1,
        LogSource::Stderr,
        "loading model and preparing runtime error: out of memory during load",
    );
    let recs = buf.recent(10);
    assert!(recs[0].truncated);
    assert!(!recs[0].message.contains("out of memory"));
    assert!(diagnose(&recs).is_empty());
}

// ---------------------------------------------------------------------------
// Deduplicación, generaciones y límites
// ---------------------------------------------------------------------------

#[test]
fn deduplica_mensajes_repetidos_en_la_misma_generacion() {
    let regs = registros(
        2,
        &[
            "error: address already in use",
            "info: retrying startup",
            "error: address already in use",
        ],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    // Las secuencias de evidencia no se repiten, pero el total sí cuenta.
    assert_eq!(v[0].evidence, vec![1, 3]);
    assert_eq!(v[0].evidence_total, 2);
}

#[test]
fn no_mezcla_hallazgos_de_distintas_generaciones() {
    let mut buf = LogBuffer::new();
    buf.push(3, LogSource::Stderr, "error: address already in use");
    buf.push(4, LogSource::Stderr, "error: address already in use");
    buf.push(
        4,
        LogSource::Stderr,
        "error: model file not found: llama.gguf",
    );
    let recs = buf.recent(100);
    let v = diagnose(&recs);
    assert_eq!(v.len(), 3);
    // Cada hallazgo pertenece a una sola generación y su evidencia también.
    for d in &v {
        for e in &d.evidence {
            let rec = recs.iter().find(|r| r.sequence == *e).unwrap();
            assert_eq!(rec.generation, d.generation);
        }
    }
    let puertos: Vec<&Diagnostic> = v
        .iter()
        .filter(|d| d.code == DiagnosticCode::PortInUse)
        .collect();
    assert_eq!(puertos.len(), 2, "uno por generación, sin mezclar");
    assert_eq!(puertos[0].generation, 3);
    assert_eq!(puertos[0].evidence, vec![1]);
    assert_eq!(puertos[1].generation, 4);
    assert_eq!(puertos[1].evidence, vec![2]);
    // Orden determinista: generación 3 antes que la 4.
    assert!(v[0].generation < v[1].generation);
}

#[test]
fn limita_el_numero_de_hallazgos() {
    // Seis códigos distintos; límite de 2 hallazgos.
    let regs = registros(
        1,
        &[
            "error: address already in use",
            "error: out of memory",
            "error: CUDA initialization failure",
            "error: no CUDA-capable device is detected",
            "error: model file not found",
            "error: permission denied",
        ],
    );
    let limites = DiagnosticsLimits {
        max_findings: 2,
        ..Default::default()
    };
    let v = diagnose_with_limits(&regs, &limites);
    assert_eq!(v.len(), 2);
    // Los conservados son los de la primera pasada determinista (orden de
    // aparición por primera evidencia).
    assert_eq!(v[0].code, DiagnosticCode::PortInUse);
    assert_eq!(v[1].code, DiagnosticCode::OutOfMemory);
    // Un límite nulo no puede suprimirlo todo: se normaliza a 1.
    let v0 = diagnose_with_limits(
        &regs,
        &DiagnosticsLimits {
            max_findings: 0,
            max_evidence_per_finding: 0,
        },
    );
    assert_eq!(v0.len(), 1);
    assert_eq!(v0[0].evidence.len(), 1);
}

#[test]
fn limita_y_anota_la_evidencia_de_un_hallazgo() {
    let mut mensajes = vec!["error: address already in use"; 20];
    mensajes.extend(NORMALES.iter().copied());
    let regs = registros(1, &mensajes);
    let limites = DiagnosticsLimits {
        max_findings: 10,
        max_evidence_per_finding: 3,
    };
    let v = diagnose_with_limits(&regs, &limites);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].evidence.len(), 3);
    assert_eq!(v[0].evidence, vec![1, 2, 3]);
    assert_eq!(v[0].evidence_total, 20);
    assert!(v[0].evidence_incomplete);
    assert!(v[0].observation.has("diagnosis.note.capped") && v[0].observation.carries("3"));
}

// ---------------------------------------------------------------------------
// Evidencia redactada y ausencia de secretos
// ---------------------------------------------------------------------------

#[test]
fn el_hallazgo_referencia_secuencias_y_no_copia_texto_original() {
    let regs = registros(1, &["error: bind: address already in use"]);
    let v = diagnose(&regs);
    assert_eq!(v.len(), 1);
    // Solo secuencias: el texto vive en el buffer, no en el hallazgo.
    assert_eq!(v[0].evidence, vec![1]);
    let d = &v[0];
    assert!(!d.observation.carries("bind"));
    assert!(!d.observation.carries("address already in use"));
    // La referencia es comprobable contra los registros de entrada.
    let rec = regs
        .iter()
        .find(|r| r.sequence == v[0].evidence[0])
        .unwrap();
    assert!(rec.message.contains("address already in use"));
}

#[test]
fn no_filtra_secretos_aunque_el_registro_los_contenga() {
    // El registro pasa por el buffer real: se redacta antes de llegar al motor.
    let regs = registros(
        1,
        &[
            "fatal: out of memory loading model with token sk-proj-Enorme1234567890abc",
            "authorization: Bearer sk-proj-Otro9876543210zyx failed to load model",
        ],
    );
    // Confirmación previa: lo que entra al motor ya está redactado.
    assert!(!regs[0].message.contains("Enorme1234567890"));
    assert!(!regs[1].message.contains("Otro9876543210"));
    let v = diagnose(&regs);
    assert!(!v.is_empty());
    for d in &v {
        let texto = format!(
            "{}{}{}{}{}{:?}",
            d.title,
            d.observation,
            d.possible_cause,
            d.recommendation,
            d.code.as_str(),
            d.evidence
        );
        assert!(!texto.contains("Enorme1234567890"));
        assert!(!texto.contains("Otro9876543210"));
        assert!(!texto.contains("sk-proj"));
        assert!(!texto.contains("REDACTADA"));
    }
}

#[test]
fn salida_determinista_para_la_misma_entrada() {
    let regs = registros(
        5,
        &[
            "error: address already in use",
            "info: retrying",
            "error: failed to load model",
        ],
    );
    assert_eq!(diagnose(&regs), diagnose(&regs));
}

#[test]
fn codigos_estables_en_la_salida_serializada() {
    // Los códigos son el contrato estable de la fase: se comprueba también la
    // forma JSON que verá la futura interfaz (camelCase + snake case externo).
    let regs = registros(
        9,
        &["error: address already in use", "error: out of memory"],
    );
    let v = diagnose(&regs);
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].code.as_str(), "PORT_IN_USE");
    assert_eq!(v[1].code.as_str(), "OUT_OF_MEMORY");
    assert_eq!(v[1].generation, 9);
    let json = serde_json::to_string(&v[0]).unwrap();
    assert!(json.contains("\"code\":\"PORT_IN_USE\""));
    assert!(json.contains("\"severity\":\"error\""));
    assert!(json.contains("\"possibleCause\""));
    assert!(json.contains("\"generation\":9"));
    assert!(json.contains("\"evidence\":[1]"));
}
