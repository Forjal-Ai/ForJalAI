//! Caché EN MEMORIA del último sondeo de hechos del sistema (T1.4B).
//!
//! Política: sondeo BAJO DEMANDA. SIN bucles, SIN sondeo periódico ni histórico.
//!
//! Lo leído vale [`FRESH`]: lo justo para que las preguntas de una misma pantalla
//! compartan lectura (unos 30 ms). Al principio valía para toda la sesión, y después
//! de liberar disco o memoria, o de instalar lo que faltaba, ForJalAI seguía diciendo que
//! no (decisión 140).
//!
//! Una cifra no es la de ahora: con un motor en marcha, la memoria libre que se
//! conserva es la de antes de arrancarlo. Con ella se decide qué modelo cabe, y para
//! poner otro ese motor se para primero. Quien pide `refresh` sí recibe la de ahora.
//!
//! Concurrencia: un [`std::sync::Mutex`] con recuperación ante envenenamiento
//! (mismo patrón que [`crate::engines::catalog`]): un pánico en una lectura
//! no deja el estado inutilizable para el resto de la ejecución.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::engines::system_facts::SystemFacts;
use crate::system::probe::SystemProbe;
use crate::system::real::RealSystemProbe;

/// Lo que vale una lectura para otra pregunta.
const FRESH: Duration = Duration::from_secs(2);

/// Último sondeo conservado: los hechos y cuándo se tomaron. Serializado
/// hacia el frontend (`system_facts_get`): `facts` + `probedAtMs`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedSystemFacts {
    pub facts: SystemFacts,
    /// Marca de tiempo del sondeo (ms desde el epoch UNIX), para mostrar
    /// «última detección» en la interfaz.
    pub probed_at_ms: u64,
}

/// Caché en memoria del sondeo de hechos del sistema.
///
/// Clonable con estado COMPARTIDO (`Arc` interno): las copias son la MISMA
/// caché, lo que permite mover un handle a `spawn_blocking` sin estado
/// duplicado.
#[derive(Debug, Clone, Default)]
pub struct SystemFactsCache {
    inner: Arc<Mutex<Option<Kept>>>,
    /// Lo tiene quien está leyendo el equipo: los demás esperan esa lectura en vez de
    /// hacer otra.
    reading: Arc<Mutex<()>>,
}

/// Lo conservado, y cuándo se leyó según un reloj que no se cambia de hora.
#[derive(Debug, Clone)]
struct Kept {
    at: Instant,
    facts: CachedSystemFacts,
}

impl SystemFactsCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resuelve los hechos del sistema con la política de bajo demanda:
    /// - `refresh = false`, para decidir: lo leído hace un momento vale, y si hay un
    ///   motor en marcha (`engine_on`) la memoria libre es la de antes de arrancarlo.
    /// - `refresh = true`, para enseñarlo o justo antes de arrancar un motor: SONDEA
    ///   SIEMPRE, y todo es de ahora.
    ///
    /// El llamador decide el hilo: esta función es SÍNCRONA y bloqueante
    /// (el IPC la invoca desde `spawn_blocking`; nunca desde el hilo del
    /// runtime de Tauri).
    pub fn resolve(
        &self,
        refresh: bool,
        engine_on: bool,
        data_dir: Option<&Path>,
    ) -> CachedSystemFacts {
        self.resolve_with(refresh, engine_on, || RealSystemProbe.probe(data_dir))
    }

    fn resolve_with(
        &self,
        refresh: bool,
        engine_on: bool,
        probe: impl FnOnce() -> SystemFacts,
    ) -> CachedSystemFacts {
        let _reading = lock(&self.reading);
        let before = lock(&self.inner).clone();
        if let Some(kept) = &before
            && !refresh
            && kept.at.elapsed() < FRESH
        {
            return kept.facts.clone();
        }
        let now = CachedSystemFacts {
            facts: probe(),
            probed_at_ms: now_ms(),
        };
        let mut to_decide = now.clone();
        if engine_on {
            match before {
                Some(before) => keep_free_memory(&mut to_decide.facts, &before.facts.facts),
                // Lo que ocupa un motor no es todo suyo: mejor no saberlo que cargárselo a Windows.
                None => to_decide.facts.system_ram_bytes = None,
            }
        }
        *lock(&self.inner) = Some(Kept {
            at: Instant::now(),
            facts: to_decide.clone(),
        });
        if refresh { now } else { to_decide }
    }
}

/// La memoria libre y la que usa Windows, las de `before`; lo demás, lo de ahora.
fn keep_free_memory(now: &mut SystemFacts, before: &SystemFacts) {
    now.ram_available_bytes = before.ram_available_bytes;
    now.system_ram_bytes = before.system_ram_bytes;
    for gpu in &mut now.gpus {
        if let Some(same) = before
            .gpus
            .iter()
            .find(|other| (other.vendor, other.index) == (gpu.vendor, gpu.index))
        {
            gpu.memory_free_bytes = same.memory_free_bytes;
        }
    }
}

/// Ms desde el epoch UNIX (marca de tiempo de la caché).
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Bloquea recuperando de un mutex envenenado: un pánico ajeno no inutiliza
/// la caché (el último sondeo conservado sigue siendo lectura válida).
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::engines::system_facts::{GpuFacts, GpuMemoryKind, GpuVendor, current};

    /// Un equipo con esa memoria y ese disco libres, en GB. La tarjeta tiene libre lo
    /// mismo que la RAM.
    fn machine(memory: u64, disk: u64) -> SystemFacts {
        SystemFacts {
            ram_available_bytes: Some(memory),
            disk_free_bytes: Some(disk),
            gpus: vec![GpuFacts {
                index: 0,
                vendor: GpuVendor::Nvidia,
                name: None,
                memory_kind: GpuMemoryKind::Vram,
                memory_total_bytes: Some(12),
                memory_free_bytes: Some(memory),
                compute_capability: None,
                architecture: None,
                driver_version: None,
                cuda_driver_api: None,
                pci_bus: None,
                unknown_reason: None,
            }],
            ..current()
        }
    }

    /// `(RAM libre, memoria libre de la tarjeta, disco libre)`.
    fn free(cached: &CachedSystemFacts) -> (Option<u64>, Option<u64>, Option<u64>) {
        let facts = &cached.facts;
        (
            facts.ram_available_bytes,
            facts.gpus.first().and_then(|gpu| gpu.memory_free_bytes),
            facts.disk_free_bytes,
        )
    }

    /// Como si lo conservado se hubiera leído hace `ago`.
    fn age(cache: &SystemFactsCache, ago: Duration) {
        let mut inner = lock(&cache.inner);
        let kept = inner.as_mut().expect("hay algo conservado");
        kept.at = Instant::now().checked_sub(ago).expect("reloj");
    }

    fn at(memory: u64, disk: u64) -> (Option<u64>, Option<u64>, Option<u64>) {
        (Some(memory), Some(memory), Some(disk))
    }

    #[test]
    fn varias_preguntas_seguidas_comparten_lectura_y_despues_se_vuelve_a_mirar() {
        let cache = SystemFactsCache::new();
        let reads = Cell::new(0);
        let ask = |refresh: bool, memory: u64, disk: u64| {
            let answer = cache.resolve_with(refresh, false, || {
                reads.set(reads.get() + 1);
                machine(memory, disk)
            });
            assert!(answer.probed_at_ms > 0, "marca de tiempo presente");
            free(&answer)
        };
        assert_eq!(ask(false, 2, 1), at(2, 1));
        assert_eq!(ask(false, 9, 200), at(2, 1), "la de hace un momento vale");
        assert_eq!(reads.get(), 1);
        // Ha liberado memoria y disco, y vuelve a intentarlo.
        age(&cache, FRESH);
        assert_eq!(ask(false, 9, 200), at(9, 200));
        assert_eq!(reads.get(), 2);
        // Quien pide lo de ahora no se conforma con lo de hace un momento.
        assert_eq!(ask(true, 8, 190), at(8, 190));
        assert_eq!(reads.get(), 3);
    }

    #[test]
    fn con_un_motor_en_marcha_se_decide_con_la_memoria_de_antes_de_arrancarlo() {
        let cache = SystemFactsCache::new();
        // Justo antes de arrancar.
        cache.resolve_with(true, false, || machine(9, 200));
        age(&cache, FRESH);
        // El modelo ocupa casi todo, y se ha llenado el disco.
        let loaded = || machine(1, 50);
        assert_eq!(free(&cache.resolve_with(false, true, loaded)), at(9, 50));
        // «Volver a detectar» enseña lo de ahora, y no estropea lo que se decide después.
        assert_eq!(free(&cache.resolve_with(true, true, loaded)), at(1, 50));
        assert_eq!(free(&cache.resolve_with(false, true, loaded)), at(9, 50));
        age(&cache, FRESH);
        assert_eq!(free(&cache.resolve_with(false, true, loaded)), at(9, 50));
        // Al parar el motor vuelve a valer la de ahora.
        age(&cache, FRESH);
        assert_eq!(
            free(&cache.resolve_with(false, false, || machine(8, 50))),
            at(8, 50)
        );
        // Sin nada anterior, lo que hay.
        let new = SystemFactsCache::new();
        assert_eq!(free(&new.resolve_with(false, true, loaded)), at(1, 50));
    }

    /// T12: con un motor en marcha, parte de lo suyo parecería de Windows.
    #[test]
    fn con_un_motor_en_marcha_vale_lo_que_usaba_windows_antes() {
        let windows_uses = |bytes: u64| SystemFacts {
            system_ram_bytes: Some(bytes),
            ..machine(9, 200)
        };
        let ask = |cache: &SystemFactsCache, engine_on: bool, bytes: u64| {
            let answer = cache.resolve_with(false, engine_on, || windows_uses(bytes));
            answer.facts.system_ram_bytes
        };
        let cache = SystemFactsCache::new();
        assert_eq!(ask(&cache, false, 5), Some(5));
        age(&cache, FRESH);
        assert_eq!(ask(&cache, true, 14), Some(5));
        // Sin nada anterior, no se sabe.
        assert_eq!(ask(&SystemFactsCache::new(), true, 14), None);
    }

    #[test]
    fn si_varios_preguntan_a_la_vez_solo_lee_uno() {
        let cache = SystemFactsCache::new();
        let reads = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    cache.resolve_with(false, false, || {
                        reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        std::thread::sleep(Duration::from_millis(50));
                        machine(9, 200)
                    })
                });
            }
        });
        assert_eq!(reads.into_inner(), 1);
    }

    #[test]
    fn un_mutex_envenenado_no_inutiliza_la_cache() {
        // Mismo patrón que el catálogo: un pánico mientras se sostenía el
        // lock no debe dejar la caché inutilizable.
        let cache = SystemFactsCache::new();
        let facts = cache.resolve_with(false, false, || machine(9, 200)).facts;
        // Envenenar a propósito: un hilo que haga panic con el lock tomado
        // (la caché es `Arc` interno: la copia viaja al hilo y es la MISMA).
        let inner = std::sync::Arc::clone(&cache.inner);
        let join = std::thread::spawn(move || {
            let _guard = inner.lock().expect("lock sin envenenar");
            panic!("pánico de prueba con el lock tomado");
        })
        .join();
        assert!(join.is_err(), "el hilo de prueba paniquea");
        // La caché sigue disponible tras el envenenamiento.
        let again = cache.resolve_with(false, false, || unreachable!("sigue conservado"));
        assert_eq!(again.facts, facts);
    }

    /// El contrato de `system_facts_get` (T3b, 4b-3/4b-4). Los hechos son
    /// ficticios (el golden no puede depender del equipo), pero las tarjetas y
    /// los Python los producen las MISMAS funciones que el sondeo real. Dos
    /// equipos: uno con todo leído y otro en el que casi nada se pudo leer.
    #[test]
    #[cfg(windows)]
    fn system_facts_get_deja_un_golden_para_el_contrato_ipc() {
        use crate::engines::manifest::{Arch, CpuExtension, Os};
        use crate::system::dependencies::probe_python_base;
        use crate::system::nvml::{NvmlGpuReading, nvml_reading_to_facts};
        use crate::ui_text::UiText;

        let tmp = std::env::temp_dir().join(format!("lawa-facts-golden-{:x}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let write = |directory: &str, file: &str, content: &[u8]| {
            let directory = tmp.join(directory);
            std::fs::create_dir_all(&directory).expect("crear la carpeta ficticia");
            std::fs::write(directory.join(file), content).expect("escribir el archivo ficticio");
            directory
        };
        let known = write("Python312", "python.exe", b"ficticio");
        write("Python312", "python312.dll", b"ficticia");
        let no_version = write("raro", "python.exe", b"ficticio");
        let empty = write("vacio", "python.exe", b"");
        let store = tmp.join("WindowsApps");
        let (python_base, python_base_excluded) =
            probe_python_base(&[no_version, empty, store], &[known]);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!((python_base.len(), python_base_excluded.len()), (2, 2));

        let complete = NvmlGpuReading {
            index: 0,
            name: Ok("GPU de prueba 9099".to_string()),
            memory_total_bytes: Ok(17_179_869_184),
            memory_free_bytes: Ok(8_589_934_592),
            compute_capability: Ok((12, 0)),
            driver_version: Ok("999.99".to_string()),
            cuda_driver_api: Ok(13),
            pci_bus: Ok("0000:01:00.0".to_string()),
        };
        let unreadable = NvmlGpuReading {
            index: 1,
            name: Err("Driver Not Loaded".to_string()),
            memory_total_bytes: Ok(0),
            memory_free_bytes: Err("Not Supported".to_string()),
            compute_capability: Ok((0, 0)),
            driver_version: Ok(String::new()),
            cuda_driver_api: Err("Not Supported".to_string()),
            pci_bus: Ok(String::new()),
        };

        let radeon = crate::system::adapters::Card {
            pci_vendor: 0x1002,
            pci_device: 0x73ef,
            name: Some("Radeon de prueba".to_string()),
            own_bytes: 8_589_934_592,
            shared_bytes: 17_179_869_184,
            used_bytes: Some(1_073_741_824),
            driver_version: Some("32.0.99999.9999".to_string()),
            pci_bus: Some("0000:02:00.0".to_string()),
        };

        let read = SystemFacts {
            os: Some(Os::Windows),
            os_version: Some("10.0.26200".to_string()),
            arch: Some(Arch::X64),
            cpu_extensions: vec![CpuExtension::Avx2],
            os_name: Some("Windows".to_string()),
            cpu_model: Some("CPU de prueba 9000X".to_string()),
            physical_cores: Some(8),
            logical_cores: Some(16),
            fast_cores: None,
            system_ram_bytes: None,
            ram_slots: None,
            ram_total_bytes: Some(68_719_476_736),
            ram_available_bytes: Some(34_359_738_368),
            disk_free_bytes: Some(500_000_000_000),
            gpus: vec![
                nvml_reading_to_facts(&complete),
                nvml_reading_to_facts(&unreadable),
                radeon.facts(2),
            ],
            probe_notes: vec![UiText::new("probe.note.cpuModel")],
            nvidia_detection_conclusive: true,
            python_base,
            python_base_excluded,
            library_search_directories: vec!["C:\\ficticio\\CUDA\\bin".to_string()],
        };
        let unread = SystemFacts {
            os: Some(Os::Windows),
            os_version: None,
            arch: Some(Arch::X64),
            cpu_extensions: Vec::new(),
            os_name: None,
            cpu_model: None,
            physical_cores: None,
            logical_cores: None,
            fast_cores: None,
            system_ram_bytes: None,
            ram_slots: Some(crate::system::ram_slots::RamSlots {
                modules: 2,
                empty: 2,
            }),
            ram_total_bytes: None,
            ram_available_bytes: None,
            disk_free_bytes: None,
            gpus: Vec::new(),
            probe_notes: vec![
                UiText::new("probe.note.osName"),
                UiText::new("probe.note.windowsBuild").text("build", "None"),
                UiText::new("probe.note.cpuModel"),
                UiText::new("probe.note.logicalCores"),
                UiText::new("probe.note.physicalCores"),
                UiText::new("probe.note.ramTotal"),
                UiText::new("probe.note.ramAvailable"),
                UiText::new("probe.note.dataFolder"),
                UiText::new("probe.note.nvmlUnavailable").text("error", "Driver Not Loaded"),
                UiText::new("probe.note.cpuModel"),
                UiText::new("probe.note.pathCapped").int("limit", 128),
            ],
            nvidia_detection_conclusive: false,
            python_base: Vec::new(),
            python_base_excluded: Vec::new(),
            library_search_directories: Vec::new(),
        };
        let answers = [read, unread].map(|facts| CachedSystemFacts {
            facts,
            probed_at_ms: 1_700_000_000_000,
        });
        crate::engines::golden::assert_golden_replacing(
            "system_facts_get",
            &answers,
            &[(&tmp.to_string_lossy(), "C:\\ficticio")],
        );
    }
}
