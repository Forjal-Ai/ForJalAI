//! Pruebas de los datos en vivo (T6). Las reales leen ESTE equipo sin lanzar
//! nada; ninguna arranca un motor.

use super::*;

const GIB: u64 = 1024 * 1024 * 1024;

fn raw_gpu() -> RawGpu {
    RawGpu {
        index: 0,
        name: Some("NVIDIA GeForce RTX 3060".into()),
        load_percent: Ok(7),
        memory: Ok((2 * GIB, 12 * GIB)),
        temperature_c: Ok(41),
        power_mw: Ok(18_250),
    }
}

#[test]
fn una_lectura_que_falla_lleva_motivo_y_nunca_un_cero() {
    let gpu = live_gpu(RawGpu {
        load_percent: Err(GpuMiss::NotSupported),
        power_mw: Err(GpuMiss::NotSupported),
        memory: Ok((0, 0)),
        name: Some("  ".into()),
        ..raw_gpu()
    });
    assert_eq!(gpu.name, None);
    for (value, reason) in [
        (
            gpu.load_percent.value.map(u64::from),
            gpu.load_percent.reason,
        ),
        (gpu.memory_used_bytes.value, gpu.memory_used_bytes.reason),
        (gpu.memory_total_bytes.value, gpu.memory_total_bytes.reason),
        (gpu.power_w.value.map(|w| w as u64), gpu.power_w.reason),
    ] {
        assert_eq!(value, None);
        // «No da este dato» tiene frase propia: sin el error del controlador
        // (en inglés) en la pantalla de Sencillo.
        let reason = reason.unwrap();
        assert_eq!(reason.code, "live.reason.notSupported");
        assert!(reason.params.is_empty());
    }
    assert_eq!(gpu.temperature_c, Reading::of(41));
}

#[test]
fn un_fallo_de_verdad_dice_cual() {
    let gpu = live_gpu(RawGpu {
        temperature_c: Err(GpuMiss::Failed("GPU is lost".into())),
        ..raw_gpu()
    });
    assert_eq!(gpu.temperature_c.value, None);
    let reason = gpu.temperature_c.reason.unwrap();
    assert_eq!(reason.code, "live.reason.notReported");
    assert_eq!(
        reason.params.get("error"),
        Some(&crate::ui_text::UiParam::Text("GPU is lost".into()))
    );
    assert_eq!(gpu.load_percent, Reading::of(7));
}

/// Pasa en una máquina virtual, y en un Windows que aún no tiene el controlador de su tarjeta.
#[test]
fn sin_la_biblioteca_de_nvidia_no_hay_tarjeta_y_no_un_error_en_ingles() {
    let missing = nvml_wrapper::Nvml::builder()
        .lib_path(std::ffi::OsStr::new("no-esta-en-ningun-sitio.dll"))
        .init();
    let reason = no_nvidia(missing.err().expect("no existe"));
    assert_eq!(reason, UiText::new("live.reason.noGpu"));
    // Un controlador que está y falla, sí.
    let broken = no_nvidia(nvml_wrapper::error::NvmlError::DriverNotLoaded);
    assert_eq!(broken.code, "live.reason.gpuDriver");
}

#[test]
fn la_memoria_en_uso_es_total_menos_disponible_y_lo_imposible_se_declara() {
    let ram = ram_reading(32 * GIB, 20 * GIB);
    assert_eq!(ram.used_bytes, Reading::of(12 * GIB));
    assert_eq!(ram.total_bytes, Reading::of(32 * GIB));
    for (total, available) in [(0, 0), (32 * GIB, 0), (GIB, 2 * GIB)] {
        assert_eq!(ram_reading(total, available).used_bytes.value, None);
    }
}

#[test]
fn los_discos_se_agrupan_por_unidad_y_el_mas_especifico_gana() {
    let root = std::env::temp_dir();
    let nested = root.join("montada");
    let volumes = [
        Volume {
            mount: root.clone(),
            free: 10,
            total: 100,
        },
        Volume {
            mount: nested.clone(),
            free: 5,
            total: 50,
        },
    ];
    let paths = [
        (root.join("motores"), DiskUse::Engines),
        (nested.join("modelos"), DiskUse::Models),
        (root.join("modelos"), DiskUse::Models),
        (root.join("otros"), DiskUse::Models),
        (PathBuf::from("sin-unidad"), DiskUse::Models),
    ];
    let disks = group_disks(&paths, &volumes);
    assert_eq!(disks.len(), 3);
    assert_eq!(disks[0].uses, [DiskUse::Engines, DiskUse::Models]);
    assert_eq!(disks[0].free_bytes, Reading::of(10));
    assert_eq!(disks[1].total_bytes, Reading::of(50));
    assert_eq!(disks[2].free_bytes.value, None);
    assert_eq!(
        disks[2].free_bytes.reason.as_ref().unwrap().code,
        "live.reason.notMounted"
    );
}

#[test]
fn la_actividad_es_la_de_su_unidad_y_sin_listar_no_se_sabe() {
    let counter = |c, total| vec![("C:".to_string(), c), ("_Total".to_string(), total)];
    let found = [counter(97, 50), counter(4_096, 9_000), counter(0, 9_000)];
    assert_eq!(disk_activity(&found, "C:\\"), Ok([97, 4_096, 0]));
    assert_eq!(disk_activity(&found, "c:"), Ok([97, 4_096, 0]));
    for (found, mount) in [
        (&found[..], "D:\\"),
        (&found[..2], "C:\\"),
        (&[][..], "C:\\"),
    ] {
        assert_eq!(
            disk_activity(found, mount).unwrap_err().code,
            "live.reason.diskNotListed"
        );
    }
}

#[test]
fn la_memoria_de_tarjeta_suma_solo_los_procesos_del_motor() {
    let instances = [
        ("pid_10_luid_0x0_0x1_phys_0".to_string(), 3),
        ("pid_10_luid_0x0_0x2_phys_0".to_string(), 4),
        ("pid_101_luid_0x0_0x1_phys_0".to_string(), 50),
        ("pid_11_luid_0x0_0x1_phys_0".to_string(), 5),
        ("_Total".to_string(), 900),
        ("pid_x_luid".to_string(), 900),
    ];
    assert_eq!(sum_process_vram(&instances, &[10, 11]), Ok(12));
    // Sin instancia no se sabe; con instancia a cero, usa cero.
    assert_eq!(
        sum_process_vram(&instances, &[12]).unwrap_err().code,
        "live.reason.engineNotListed"
    );
    assert_eq!(
        sum_process_vram(&[("pid_12_luid_0".to_string(), 0)], &[12]),
        Ok(0)
    );
}

/// Lectura REAL de este equipo (sin motores): este proceso hace de motor.
#[test]
fn la_lectura_real_trae_valor_o_motivo_y_parar_suelta_la_sesion() {
    let live = SystemLive::default();
    let target = Some(EngineTarget {
        engine: Some("basalt".into()),
        state: "ready".into(),
        pids: Ok(vec![std::process::id()]),
    });
    let paths = || vec![(std::env::temp_dir(), DiskUse::Engines)];
    let first = live.read(paths, target);
    assert_eq!(
        first.cpu.load_percent.reason.as_ref().unwrap().code,
        "live.reason.firstReading"
    );
    assert!(first.ram.used_bytes.value.unwrap() > 0);
    let engine = first.engine.unwrap();
    assert!(engine.ram_bytes.value.unwrap() > 0);
    assert_ne!(
        engine.vram_bytes.value.is_some(),
        engine.vram_bytes.reason.is_some()
    );
    assert_eq!(first.gpus.is_empty(), first.gpus_reason.is_some());
    // La actividad del disco también es la diferencia entre dos lecturas.
    let code = |disk: &LiveDisk| disk.active_percent.reason.as_ref().map(|r| r.code);
    assert_eq!(
        code(&first.disks[0]),
        Some(if cfg!(windows) {
            "live.reason.firstReading"
        } else {
            "live.reason.windowsOnly"
        })
    );

    std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL * 2);
    // La segunda lectura sigue con la misma sesión: no recalcula carpetas.
    let second = live.read(|| unreachable!("la sesión ya estaba abierta"), None);
    let load = second.cpu.load_percent.value.unwrap();
    assert!((0.0..=100.0).contains(&load), "{load}");
    if cfg!(windows) {
        let disk = &second.disks[0];
        assert!(disk.active_percent.value.unwrap() <= 100);
        assert!(disk.read_bytes_per_second.value.is_some());
        assert!(disk.written_bytes_per_second.value.is_some());
    }
    assert_eq!(second.engine, None);
    println!("{}", serde_json::to_string_pretty(&second).unwrap());

    live.stop();
    assert!(live.0.lock().unwrap().is_none());
    live.stop();
    let again = live.read(paths, None);
    assert_eq!(again.cpu.load_percent.value, None);
}

#[test]
fn sin_procesos_vivos_la_memoria_del_motor_dice_por_que_falta() {
    let mut session = LiveSession::open(Vec::new());
    for (pids, code) in [
        (Ok(Vec::new()), "live.reason.processGone"),
        (
            Err(UiText::new("live.reason.jobFailed").text("error", "x")),
            "live.reason.jobFailed",
        ),
    ] {
        let engine = session.read_engine(EngineTarget {
            engine: None,
            state: "stopping".into(),
            pids,
        });
        assert_eq!(engine.ram_bytes.reason.unwrap().code, code);
        assert_eq!(engine.vram_bytes.reason.unwrap().code, code);
    }
}

/// El contador de Windows responde en este equipo, o dice por qué no.
#[cfg(windows)]
#[test]
fn el_contador_de_windows_se_abre_y_se_lee() {
    match counters::Counters::open(&[VRAM_COUNTER]).and_then(|counters| counters.read()) {
        Ok(found) => {
            let instances = &found[0];
            println!("{} procesos con memoria de tarjeta", instances.len());
            for (name, _) in instances {
                assert!(instance_pid(name).is_some(), "instancia inesperada: {name}");
            }
        }
        Err(reason) => {
            println!("{reason:?}");
            assert_eq!(reason.code, "live.reason.counterFailed");
        }
    }
}

#[test]
fn golden_de_los_datos_en_vivo() {
    let unmounted = || Reading::missing(UiText::new("live.reason.notMounted"));
    let complete = SystemLiveDto {
        taken_at_ms: 1_765_000_000_000,
        gpus: vec![
            live_gpu(raw_gpu()),
            live_gpu(RawGpu {
                index: 1,
                name: None,
                load_percent: Err(GpuMiss::NotSupported),
                memory: Err(GpuMiss::NotSupported),
                temperature_c: Err(GpuMiss::Failed("Unknown Error".into())),
                power_mw: Err(GpuMiss::NotSupported),
            }),
        ],
        gpus_reason: None,
        cpu: LiveCpu {
            name: Some("AMD Ryzen 7 5800X 8-Core Processor".into()),
            load_percent: Reading::of(12.5),
        },
        ram: ram_reading(32 * GIB, 20 * GIB),
        disks: vec![
            LiveDisk {
                mount: "C:\\".into(),
                free_bytes: Reading::of(200 * GIB),
                total_bytes: Reading::of(1000 * GIB),
                active_percent: Reading::of(12),
                read_bytes_per_second: Reading::of(350_000_000),
                written_bytes_per_second: Reading::of(0),
                uses: vec![DiskUse::Engines, DiskUse::Models, DiskUse::Conversations],
            },
            LiveDisk {
                mount: "Z:\\modelos".into(),
                free_bytes: unmounted(),
                total_bytes: unmounted(),
                active_percent: Reading::missing(UiText::new("live.reason.notMounted")),
                read_bytes_per_second: unmounted(),
                written_bytes_per_second: unmounted(),
                uses: vec![DiskUse::Models],
            },
        ],
        engine: Some(LiveEngine {
            engine: Some("strata".into()),
            state: "ready".into(),
            ram_bytes: Reading::of(9 * GIB),
            vram_bytes: Reading::missing(UiText::new("live.reason.engineNotListed")),
        }),
    };
    let bare = SystemLiveDto {
        gpus: Vec::new(),
        gpus_reason: Some(
            UiText::new("live.reason.gpuDriver").text("error", "the library was not found"),
        ),
        cpu: LiveCpu {
            name: None,
            load_percent: Reading::missing(UiText::new("live.reason.firstReading")),
        },
        ram: ram_reading(0, 0),
        disks: Vec::new(),
        engine: None,
        ..complete.clone()
    };
    let contract = [complete, bare];
    assert_eq!(
        crate::ui_text::unregistered(&serde_json::to_value(&contract).unwrap()),
        Vec::<String>::new()
    );
    crate::engines::golden::assert_golden("system_live_get", &contract);
}

fn card(pci_vendor: u32, pci_device: u32, own_bytes: u64) -> crate::system::adapters::Card {
    crate::system::adapters::Card {
        pci_vendor,
        pci_device,
        name: Some("tarjeta".into()),
        own_bytes,
        shared_bytes: 16 * GIB,
        ..Default::default()
    }
}

#[test]
fn la_del_procesador_solo_se_ensena_si_no_hay_otra() {
    let radeon = || card(0x1002, 0x73ef, 8 * GIB);
    let raphael = || card(0x1002, 0x164e, GIB / 2);
    let geforce = || card(0x10de, 0x2503, 12 * GIB);
    let shown = |cards, has_nvidia| -> Vec<usize> {
        watched(cards, has_nvidia).iter().map(|w| w.at).collect()
    };
    assert_eq!(shown(vec![raphael(), radeon()], false), [1]);
    assert_eq!(shown(vec![raphael()], false), [0]);
    // Con una NVIDIA, que lee NVML, tampoco; y la NVIDIA no sale dos veces.
    assert_eq!(shown(vec![geforce(), raphael()], true), [] as [usize; 0]);
    assert_eq!(shown(vec![geforce(), radeon()], true), [1]);
}

#[test]
fn el_uso_de_una_radeon_sale_de_dos_lecturas() {
    use crate::system::adapters::Pulse;
    let mut radeon = watched(vec![card(0x1002, 0x73ef, 8 * GIB)], false).remove(0);
    let pulse = |worked, decidegrees| Pulse {
        own_used_bytes: Some(6 * GIB),
        shared_used_bytes: Some(GIB),
        decidegrees,
        worked: vec![0, worked],
    };
    let start = Instant::now();
    let first = live_gpu(radeon.read(1, pulse(0, 449), start));
    assert_eq!(first.index, 1);
    assert_eq!(
        first.load_percent.reason.unwrap().code,
        "live.reason.firstReading"
    );
    assert_eq!(first.memory_used_bytes, Reading::of(6 * GIB));
    assert_eq!(first.memory_total_bytes, Reading::of(8 * GIB));
    assert_eq!(first.temperature_c, Reading::of(44));
    // Dos segundos después, trabajando la mitad del tiempo; y ya sin dar la temperatura.
    let later = start + Duration::from_secs(2);
    let second = live_gpu(radeon.read(1, pulse(10_000_000, 0), later));
    assert_eq!(second.load_percent, Reading::of(50));
    assert_eq!(second.temperature_c.value, None);
    // La del procesador enseña la RAM que usa.
    let mut raphael = watched(vec![card(0x1002, 0x164e, GIB / 2)], false).remove(0);
    let gpu = live_gpu(raphael.read(0, pulse(0, 0), start));
    assert_eq!(gpu.memory_used_bytes, Reading::of(GIB));
    assert_eq!(gpu.memory_total_bytes, Reading::of(16 * GIB));
}
