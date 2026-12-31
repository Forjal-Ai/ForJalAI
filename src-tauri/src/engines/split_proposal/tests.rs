//! Pruebas del reparto propuesto. Ninguna ejecuta el motor: la herramienta la
//! imita [`FakeTool`] con las salidas que dio la b13368 con gpt-oss 20B en una
//! RTX 3060 de 12 GB (2026-12-22).

use std::cell::RefCell;

use serde_json::{Value, json};

use super::*;
use crate::engines::gguf::fixture;
use crate::engines::golden::assert_golden;
use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor};
use crate::processes::native_tests as wtests;

const AUTOMATIC: &str = "-c 32768 -ngl 25 -ot \"blk\\.19\\.ffn_(gate|up|gate_up|down).*=CPU,blk\\.20\\.ffn_(up|down|gate_up|gate)_(ch|)exps=CPU\"\n";
const MORE_ON_CARD: &str =
    "-c 32768 -ngl 25 -ot \"blk\\.21\\.ffn_(up|down|gate_up|gate)_(ch|)exps=CPU\"\n";
const GB: u64 = 1_000_000_000;
/// Lo que se propone dejar libre en una NVIDIA.
const RESERVE_MIB: u32 = 512;

fn tuning(value: Value) -> Tuning {
    serde_json::from_value(value).expect("ajustes")
}

fn model() -> GgufInfo {
    GgufInfo {
        architecture: "gpt-oss".to_string(),
        context_length: Some(131_072),
        block_count: Some(24),
        expert_count: Some(32),
        size_bytes: 12_109_566_624,
        ..GgufInfo::default()
    }
}

fn card(vendor: GpuVendor, free: Option<u64>) -> GpuFacts {
    GpuFacts {
        index: 0,
        vendor,
        name: None,
        memory_kind: GpuMemoryKind::Vram,
        memory_total_bytes: Some(12_884_901_888),
        memory_free_bytes: free,
        compute_capability: None,
        architecture: None,
        driver_version: None,
        cuda_driver_api: None,
        pci_bus: None,
        unknown_reason: None,
    }
}

fn facts(gpus: Vec<GpuFacts>, free_ram: Option<u64>) -> SystemFacts {
    SystemFacts {
        gpus,
        nvidia_detection_conclusive: true,
        ram_available_bytes: free_ram,
        ..crate::engines::system_facts::current()
    }
}

/// 11.412 MiB libres en la tarjeta.
fn machine() -> SystemFacts {
    facts(
        vec![card(GpuVendor::Nvidia, Some(11_412 * MIB))],
        Some(10_900_000_000),
    )
}

/// Con el llama.cpp para NVIDIA que instala ForJalAI.
fn cuda(facts: &SystemFacts) -> Machine<'_> {
    Machine {
        backend: Backend::Cuda,
        own: true,
        facts,
    }
}

/// Imita la herramienta y anota con qué se la llamó.
#[derive(Default)]
struct FakeTool {
    calls: RefCell<Vec<Vec<String>>>,
    /// Pesos en la RAM (MiB) con la reserva propuesta.
    proposed_ram: u64,
}

impl FakeTool {
    fn run(&self, args: Vec<String>) -> Result<Option<String>, SupervisorCommandError> {
        let has = |flag: &str| args.iter().any(|arg| arg == flag);
        let after = |flag: &str| {
            let at = args.iter().position(|arg| arg == flag)?;
            args.get(at + 1).cloned()
        };
        let smaller_reserve = after("--fit-target").is_some();
        let answer = if has("--fit-print") {
            match (after("--gpu-layers"), smaller_reserve) {
                (Some(layers), _) if layers == "99" => {
                    "CUDA0 10949 786 448 \nHost 586 0 55 \n".to_string()
                }
                (Some(_), _) => "CUDA0 5336 391 415 \nHost 6199 394 55 \n".to_string(),
                (None, true) => {
                    let ram = self.proposed_ram;
                    format!("CUDA0 {} 786 448 \nHost {ram} 0 55 \n", 11_535 - ram)
                }
                (None, false) => "CUDA0 9130 786 448 \nHost 2405 0 55 \n".to_string(),
            }
        } else if has("--gpu-layers") {
            // Elegidas a mano: no las toca.
            self.calls.borrow_mut().push(args);
            return Ok(None);
        } else if smaller_reserve {
            MORE_ON_CARD.to_string()
        } else {
            AUTOMATIC.to_string()
        };
        self.calls.borrow_mut().push(args);
        Ok(Some(answer))
    }
}

fn run(chosen: Value, tool: &FakeTool) -> SplitProposalDto {
    propose(
        &model(),
        "D:\\m\\gpt.gguf",
        &tuning(chosen),
        cuda(&machine()),
        &|args| tool.run(args),
    )
    .expect("propuesta")
}

fn better() -> FakeTool {
    FakeTool {
        proposed_ram: 2_000,
        ..FakeTool::default()
    }
}

#[test]
fn propone_dejar_menos_libre_y_conserva_los_demas_ajustes() {
    let tool = better();
    let answer = run(json!({"maxContext": 32768, "cpuThreads": 6}), &tool);
    assert_eq!(answer.free_card_bytes, 11_412 * MIB);
    assert_eq!(answer.read_at_start_bytes, 12_109_566_624);
    let now = answer.now;
    assert_eq!(now.context_tokens, Some(32_768));
    assert_eq!(now.card.weights_bytes, 9_130 * MIB);
    assert_eq!(now.card.conversation_bytes, 786 * MIB);
    assert_eq!(now.card.working_bytes, 448 * MIB);
    assert_eq!(now.card.left_bytes, (11_412 - 9_130 - 786 - 448) * MIB);
    assert_eq!(now.ram.weights_bytes, 2_405 * MIB);
    assert_eq!((now.card.missing_bytes, now.ram.missing_bytes), (0, 0));

    let proposed = answer.proposed.expect("propone");
    assert_eq!(
        proposed.tuning,
        tuning(json!({"maxContext": 32768, "cpuThreads": 6, "vramReserveMib": RESERVE_MIB}))
    );
    assert_eq!(proposed.split.ram.weights_bytes, 2_000 * MIB);

    // Primero se ajusta y luego se cuenta justo lo que ha salido, sin pedir
    // dos veces lo mismo.
    let calls = tool.calls.borrow();
    assert_eq!(calls.len(), 4);
    assert_eq!(
        calls[0],
        [
            "--offline",
            "--model",
            "D:\\m\\gpt.gguf",
            "--ctx-size",
            "32768"
        ]
    );
    assert_eq!(
        calls[1],
        [
            "--offline",
            "--model",
            "D:\\m\\gpt.gguf",
            "-c",
            "32768",
            "-ngl",
            "25",
            "-ot",
            AUTOMATIC.trim().split('"').nth(1).unwrap(),
            "--fit-print",
            "on"
        ]
    );
    let reserve = RESERVE_MIB.to_string();
    assert!(calls[2].ends_with(&["--fit-target".to_string(), reserve]));
}

#[test]
fn si_no_saca_peso_de_la_ram_no_propone_nada() {
    let tool = FakeTool {
        proposed_ram: 2_405,
        ..FakeTool::default()
    };
    assert_eq!(run(json!({}), &tool).proposed, None);
}

#[test]
fn quita_las_capas_puestas_a_mano() {
    let answer = run(
        json!({"gpuLayers": 12, "moeStore": "allRam", "moeCacheMib": 100, "maxContext": 32768}),
        &better(),
    );
    assert_eq!(answer.now.card.weights_bytes, 5_336 * MIB);
    assert_eq!(answer.now.context_tokens, Some(32_768));
    assert_eq!(
        answer.proposed.expect("propone").tuning,
        tuning(json!({"maxContext": 32768, "vramReserveMib": RESERVE_MIB}))
    );
}

#[test]
fn arregla_un_reparto_que_no_cabe_en_la_tarjeta() {
    // Todo en la tarjeta: 12.183 MiB y hay 11.412.
    let answer = run(json!({"gpuLayers": 99}), &better());
    assert_eq!(answer.now.card.missing_bytes, (12_183 - 11_412) * MIB);
    assert_eq!(answer.now.card.left_bytes, 0);
    assert!(answer.proposed.is_some());
}

#[test]
fn respeta_la_memoria_que_el_usuario_quiso_dejar_libre() {
    let tool = better();
    let answer = run(json!({"vramReserveMib": 3000}), &tool);
    assert_eq!(answer.proposed, None);
    // No hacía falta hacer la segunda cuenta.
    assert_eq!(tool.calls.borrow().len(), 2);
    let manual = run(json!({"vramReserveMib": 3000, "gpuLayers": 12}), &better());
    let proposed = manual.proposed.expect("propone");
    assert_eq!(proposed.reserve_mib, 3000);
    assert_eq!(proposed.tuning, tuning(json!({"vramReserveMib": 3000})));
}

#[test]
fn dice_lo_que_no_cabe_en_la_ram() {
    let little = facts(vec![card(GpuVendor::Nvidia, Some(11_412 * MIB))], Some(GB));
    let tool = better();
    let answer = propose(&model(), "m", &Tuning::new(), cuda(&little), &|args| {
        tool.run(args)
    })
    .expect("propuesta");
    assert_eq!(answer.now.ram.missing_bytes, (2_405 + 55) * MIB - GB);
    assert_eq!(answer.now.ram.left_bytes, 0);
}

#[test]
fn sin_saber_la_memoria_libre_no_hay_propuesta() {
    let nvidia = |free| vec![card(GpuVendor::Nvidia, free)];
    for (machine, code) in [
        (facts(vec![], Some(GB)), "splitProposal.error.noCard"),
        // El motor es para NVIDIA y la tarjeta no: todo va a la RAM.
        (
            facts(vec![card(GpuVendor::Amd, Some(GB))], Some(GB)),
            "splitProposal.error.noCard",
        ),
        (
            facts(nvidia(None), Some(GB)),
            "splitProposal.error.memoryUnknown",
        ),
        (
            facts(nvidia(Some(GB)), None),
            "splitProposal.error.memoryUnknown",
        ),
    ] {
        let error = propose(&model(), "m", &Tuning::new(), cuda(&machine), &|_| {
            panic!("no se ejecuta nada")
        })
        .expect_err("sin propuesta");
        assert_eq!(error.message.code, code);
    }
}

#[test]
fn con_una_radeon_se_hace_la_misma_cuenta_que_al_arrancar() {
    // 12.288 MiB, con 1.000 ocupados por otros programas.
    let radeon = facts(
        vec![card(GpuVendor::Amd, Some(11_288 * MIB))],
        Some(20 * GB),
    );
    let machine = Machine {
        backend: Backend::Rocm,
        ..cuda(&radeon)
    };
    let tool = better();
    let answer = propose(&model(), "m", &Tuning::new(), machine, &|args| {
        tool.run(args)
    })
    .expect("propuesta");
    let calls = tool.calls.borrow();
    let joined = calls[0].join(" ");
    assert!(
        joined.contains("--ubatch-size 1024 --fit-target 1800"),
        "{joined}"
    );
    // ForJalAI ya deja lo justo al arrancar: no queda nada que proponer.
    assert_eq!(answer.proposed, None);
    // Un motor que no es de ForJalAI arranca con lo suyo, y se cuenta así.
    let tool = better();
    let other = Machine {
        own: false,
        ..machine
    };
    propose(&model(), "m", &Tuning::new(), other, &|args| tool.run(args)).expect("propuesta");
    assert!(!tool.calls.borrow()[0].contains(&"--fit-target".to_string()));
}

#[test]
fn con_una_radeon_dice_lo_que_quedara_libre_de_verdad() {
    let radeon = facts(
        vec![card(GpuVendor::Amd, Some(11_288 * MIB))],
        Some(20 * GB),
    );
    let machine = Machine {
        backend: Backend::Rocm,
        ..cuda(&radeon)
    };
    let kept = |chosen: u64, machine: Machine<'_>| {
        let tool = better();
        let chosen = tuning(json!({"vramReserveMib": chosen, "gpuLayers": 12}));
        propose(&model(), "m", &chosen, machine, &|args| tool.run(args))
            .expect("propuesta")
            .proposed
            .expect("propone")
            .reserve_mib
    };
    // El perfil viene de un equipo con NVIDIA y pide 512. Al arrancar se dejan 800.
    assert_eq!(kept(512, machine), 800);
    assert_eq!(kept(3_000, machine), 3_000);
    // Un motor que no es de ForJalAI arranca con lo pedido.
    let other = Machine {
        own: false,
        ..machine
    };
    assert_eq!(kept(512, other), 512);
}

#[test]
fn con_un_motor_o_una_prueba_en_marcha_no_se_calcula() {
    use crate::engines::speed_test::{RunningTestDto, Side, Step};
    let idle = SpeedTestStatusDto::default();
    let testing = SpeedTestStatusDto {
        running: Some(RunningTestDto {
            profile_id: "llama_a".to_string(),
            profile_name: "A".to_string(),
            comparing: true,
            side: Side::B,
            step: Step::Starting,
            round: 0,
            rounds: 5,
            started_at_ms: 1,
            cancelling: false,
            tune: None,
        }),
        last: None,
    };
    assert!(free_to_propose(SupervisorState::Stopped, &idle).is_ok());
    assert!(free_to_propose(SupervisorState::Error, &idle).is_ok());
    for (state, tests) in [
        (SupervisorState::Ready, &idle),
        (SupervisorState::Starting, &idle),
        (SupervisorState::Stopped, &testing),
    ] {
        let error = free_to_propose(state, tests).expect_err("ocupado");
        assert_eq!(error.message.code, "splitProposal.error.engineRunning");
    }
}

#[test]
fn no_se_fia_de_una_salida_que_no_entiende() {
    for bad in [
        "",
        "-ngl 25",
        "-c muchos -ngl 25",
        "-c 4096 -ngl",
        "-c 4096 -ngl 25 --otra cosa",
        "error: algo",
    ] {
        assert_eq!(parse_fitted(bad), None, "{bad}");
    }
    // `-ngl -1` = todas: cabe sin tocar nada.
    assert_eq!(
        parse_fitted("un aviso\n-c 4096 -ngl -1\n").unwrap().args,
        ["-c", "4096", "-ngl", "-1"]
    );
    for bad in [
        "",
        "Host 1 2 3",
        "CUDA0 1 2 3",
        "CUDA0 1 2\nHost 1 2 3",
        "CUDA0 a 2 3\nHost 1 2 3",
    ] {
        assert_eq!(parse_places(bad), None, "{bad}");
    }
    let (card, ram) = parse_places("CUDA0 1 2 3 \nCUDA1 10 20 30 \nHost 5 6 7 \n").unwrap();
    assert_eq!(card.total(), 66 * MIB);
    assert_eq!(ram.total(), 18 * MIB);
}

#[test]
fn sin_la_herramienta_junto_al_motor_lo_dice_y_no_ejecuta_nada() {
    let dir = wtests::TestDir::new("reparto-sin-herramienta");
    let exe = dir.path().join("llama-server.exe");
    let model = dir.path().join("Modelo.gguf");
    std::fs::write(&exe, b"nunca se ejecuta").expect("escribir");
    std::fs::write(&model, fixture::model(true)).expect("escribir");
    let (exe, model) = (exe.to_string_lossy(), model.to_string_lossy());
    let code = |tuning: &Tuning| {
        preflight(&exe, &model, tuning, false)
            .expect_err("rechazado")
            .message
            .code
    };
    assert_eq!(code(&Tuning::new()), "splitProposal.error.toolMissing");
    assert_eq!(
        code(&tuning(json!({"gpuLayers": 5000}))),
        "splitProposal.error.invalid"
    );
    std::fs::write(dir.path().join(TOOL), b"nunca se ejecuta").expect("escribir");
    assert!(preflight(&exe, &model, &Tuning::new(), false).is_ok());

    // La herramienta necesita las mismas bibliotecas que el motor (T16).
    #[cfg(windows)]
    {
        let _bench = crate::engines::vc_runtime::tests::Bench::new(None);
        let library = dir.path().join("msvcp140.dll");
        assert!(!library.exists());
        assert!(preflight(&exe, &model, &Tuning::new(), true).is_ok());
        assert!(library.is_file());
    }
}

/// Lo leen `splitProposal.test.tsx` y su prueba de contrato.
#[test]
fn golden_del_reparto_propuesto() {
    let manual = json!({"gpuLayers": 12, "maxContext": 32768});
    assert_golden(
        "split_proposal",
        &json!({
            "better": run(json!({"maxContext": 32768}), &better()),
            "fromManual": run(manual, &better()),
            "best": run(json!({"vramReserveMib": RESERVE_MIB}), &better()),
            "tooBig": run(json!({"gpuLayers": 99}), &better()),
        }),
    );
}

// ---------------------------------------------------------------------------
// Más contexto (T8, fase 2c)
// ---------------------------------------------------------------------------

/// Lo que dio la herramienta con Qwen3.8 27B en la RTX 3060 (2026-12-23): MiB
/// de pesos, conversación y trabajo en la tarjeta y en la RAM. Los dos de 16
/// bits con más de 16.384 no se midieron: aquí mandan demasiado a la RAM.
fn qwen_places(context: &str, eight_bits: bool) -> [u64; 6] {
    match (context, eight_bits) {
        ("8192", false) => [9_663, 410, 525, 5_788, 251, 48],
        ("16384", false) => [9_407, 727, 525, 6_044, 446, 56],
        ("16384", true) => [9_663, 433, 525, 5_788, 264, 56],
        ("24576", true) => [9_407, 599, 525, 6_044, 369, 64],
        ("32768", true) => [9_407, 769, 525, 6_044, 471, 72],
        _ => [8_100, 1_500, 525, 7_351, 900, 72],
    }
}

fn more_context(chosen: Value, longest: u32, free_ram: u64) -> ContextProposalDto {
    let model = GgufInfo {
        context_length: Some(longest),
        expert_count: None,
        ..model()
    };
    let facts = facts(
        vec![card(GpuVendor::Nvidia, Some(11_412 * MIB))],
        Some(free_ram),
    );
    propose_context(
        &model,
        "D:\\m\\qwen.gguf",
        &tuning(chosen),
        cuda(&facts),
        &|args| {
            let after = |flag: &str| {
                let at = args.iter().position(|arg| arg == flag)?;
                args.get(at + 1).cloned()
            };
            if !args.iter().any(|arg| arg == "--fit-print") {
                return Ok(Some(format!(
                    "-c {} -ngl 41\n",
                    after("--ctx-size").unwrap()
                )));
            }
            let eight = after("--cache-type-k").is_some();
            let p = qwen_places(&after("-c").unwrap(), eight);
            Ok(Some(format!(
                "CUDA0 {} {} {} \nHost {} {} {} \n",
                p[0], p[1], p[2], p[3], p[4], p[5]
            )))
        },
    )
    .expect("propuesta")
}

#[test]
fn con_qwen_el_mayor_que_cabe_guarda_la_conversacion_en_8_bits() {
    let found = more_context(
        json!({ "maxContext": 8_192, "cpuThreads": 6 }),
        262_144,
        12 * GB,
    );
    let proposed = found.proposed.unwrap();
    assert_eq!(
        (proposed.context_tokens, proposed.eight_bits),
        (32_768, true)
    );
    // Lo demás del perfil no se toca.
    assert_eq!(
        proposed.tuning,
        tuning(json!({ "maxContext": 32_768, "cpuThreads": 6, "kv": "q8_0" }))
    );
    assert_eq!(found.now.context_tokens, Some(8_192));
}

#[test]
fn no_se_pide_mas_contexto_del_que_admite_el_modelo() {
    let found = more_context(json!({ "maxContext": 8_192 }), 20_000, 12 * GB);
    let proposed = found.proposed.unwrap();
    // Aquí cabe sin tocar la precisión.
    assert_eq!(
        (proposed.context_tokens, proposed.eight_bits),
        (16_384, false)
    );
    assert!(
        more_context(json!({ "maxContext": 8_192 }), 8_192, 12 * GB)
            .proposed
            .is_none()
    );
}

#[test]
fn si_no_cabe_en_la_ram_no_se_propone() {
    let found = more_context(json!({ "maxContext": 8_192 }), 262_144, 6 * GB);
    assert!(found.proposed.is_none());
}

#[test]
fn con_el_maximo_puesto_no_hay_mas_que_proponer() {
    let found = more_context(
        json!({ "maxContext": 32_768, "kv": "q8_0" }),
        262_144,
        12 * GB,
    );
    assert!(found.proposed.is_none());
}

/// Quien eligió 4 bits se queda en 4: pasar a 8 pediría más memoria y no es lo
/// que se ofrece.
#[test]
fn no_cambia_una_precision_elegida() {
    let found = more_context(
        json!({ "maxContext": 8_192, "kv": "q4_0" }),
        262_144,
        12 * GB,
    );
    let kept = found.proposed.map(|proposed| proposed.tuning["kv"].clone());
    assert_eq!(kept, Some(json!("q4_0")));
}

/// T11: lo que escribió de verdad la herramienta con el controlador colgado, y con
/// otro fallo que también la corta a media línea.
#[test]
fn dice_en_claro_por_que_falla_la_herramienta() {
    let hung = "0.18.845.069 W ggml_backend_cuda_device_get_memory: cudaMemGetInfo failed \
                (unspecified launch failure), returning 0/0\n\
                0.18.845.083 E ROCm error: unspecified launch failure\n\
                D:/a/llama.cpp/ggml/src/ggml-cuda/ggml-cuda.cu:115: ROCm error\n0.18.845.090 \n";
    let error = why_it_failed(hung, false);
    assert_eq!(error.code, "splitCard");
    assert_eq!(error.message.code, "splitProposal.error.cardNotResponding");
    let other = "0.01.000.001 E ggml_abort: no se puede\n0.01.000.002 \n";
    let error = why_it_failed(other, false);
    assert_eq!(
        error.message,
        UiText::new("splitProposal.error.toolFailed")
            .text("detail", "0.01.000.001 E ggml_abort: no se puede")
    );
    assert_eq!(
        why_it_failed(other, true).message.code,
        "splitProposal.error.toolTimeout"
    );
    assert_eq!(
        why_it_failed("", false).message.code,
        "splitProposal.error.toolUnreadable"
    );
}
