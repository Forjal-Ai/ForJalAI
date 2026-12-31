//! La memoria libre justo antes de arrancar un motor (decisión 116).
//!
//! Al cambiar de modelo, el nuevo arranca nada más parar el otro, y la tarjeta
//! tarda un momento en soltar su memoria. Arrancar antes daría un «no cabe»
//! falso o, peor, un reparto con más capas en la RAM para toda la sesión.

use std::convert::Infallible;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tauri::Manager;

use super::system_facts::{GpuMemoryKind, SystemFacts};
use crate::processes::supervisor::Supervisor;
use crate::system::cache::SystemFactsCache;

/// Lo que puede faltar para dar la memoria por devuelta.
const MARGIN_BYTES: u64 = 256 << 20;
const POLL: Duration = Duration::from_millis(250);
/// Lo que se espera como mucho.
const LIMIT: Duration = Duration::from_secs(5);
/// Un motor parado hace más ya la ha soltado: lo que falte lo usa otro
/// programa y no va a volver por esperar.
const RECENT: Duration = Duration::from_secs(15);

/// Cuánta memoria tenía libre la tarjeta antes del último arranque.
#[derive(Debug, Default)]
pub struct CardBaseline(Mutex<Option<u64>>);

impl CardBaseline {
    fn replace(&self, free: Option<u64>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = free;
    }

    /// Lo que hay que esperar a que vuelva: solo si acaba de pararse un motor.
    fn wanted(&self, stopped_ago: Option<Duration>) -> Option<u64> {
        stopped_ago
            .filter(|ago| *ago < RECENT)
            .and(*self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Memoria libre de las tarjetas. `None` = alguna no se puede leer, o no hay.
pub(crate) fn free_vram(facts: &SystemFacts) -> Option<u64> {
    facts
        .gpus
        .iter()
        .filter(|gpu| gpu.memory_kind == GpuMemoryKind::Vram)
        .map(|gpu| gpu.memory_free_bytes)
        .reduce(|sum, free| Some(sum? + free?))
        .flatten()
}

/// El equipo cuando la tarjeta vuelve a tener libre `wanted`, o lo que haya al
/// agotar `limit`. `check` corta la espera.
pub(crate) fn settled<E>(
    read: &dyn Fn() -> SystemFacts,
    wanted: Option<u64>,
    limit: Duration,
    check: &dyn Fn() -> Result<(), E>,
) -> Result<SystemFacts, E> {
    let deadline = Instant::now() + limit;
    loop {
        check()?;
        let facts = read();
        let enough = match (wanted, free_vram(&facts)) {
            (Some(wanted), Some(free)) => free + MARGIN_BYTES >= wanted,
            _ => true,
        };
        if enough || Instant::now() >= deadline {
            return Ok(facts);
        }
        std::thread::sleep(POLL);
    }
}

/// El equipo justo antes de arrancar un motor. Si acaba de pararse otro,
/// después de que la tarjeta suelte su memoria. `None` = no se pudo leer.
pub(crate) async fn before_start(
    app: &tauri::AppHandle,
    supervisor: &Supervisor,
) -> Option<SystemFacts> {
    let baseline = app.state::<CardBaseline>();
    let wanted = baseline.wanted(supervisor.stopped_ago());
    let cache = SystemFactsCache::clone(&app.state::<SystemFactsCache>());
    let data_dir = app.path().app_data_dir().ok();
    let facts = tauri::async_runtime::spawn_blocking(move || {
        let read = || cache.resolve(true, false, data_dir.as_deref()).facts;
        match settled::<Infallible>(&read, wanted, LIMIT, &|| Ok(())) {
            Ok(facts) => facts,
            Err(never) => match never {},
        }
    })
    .await
    .ok()?;
    baseline.replace(free_vram(&facts));
    Some(facts)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::engines::system_facts::{GpuFacts, GpuVendor, current};

    fn with_free_mib(free: Option<u64>) -> SystemFacts {
        SystemFacts {
            gpus: vec![GpuFacts {
                index: 0,
                vendor: GpuVendor::Nvidia,
                name: None,
                memory_kind: GpuMemoryKind::Vram,
                memory_total_bytes: None,
                memory_free_bytes: free.map(|mib| mib << 20),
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

    /// Lecturas hasta que la espera termina.
    fn reads(free_mib: &[Option<u64>], wanted_mib: Option<u64>, limit: Duration) -> usize {
        let count = Cell::new(0);
        let read = || {
            let index = count.replace(count.get() + 1);
            with_free_mib(free_mib[index.min(free_mib.len() - 1)])
        };
        let wanted = wanted_mib.map(|mib| mib << 20);
        settled::<Infallible>(&read, wanted, limit, &|| Ok(())).expect("no se corta");
        count.get()
    }

    #[test]
    fn espera_a_que_la_tarjeta_devuelva_la_memoria_y_ni_un_momento_mas() {
        let long = Duration::from_secs(30);
        // Aún ocupada, casi libre (dentro del margen): dos lecturas.
        assert_eq!(reads(&[Some(1_000), Some(11_800)], Some(12_000), long), 2);
        // Sin nada que esperar, o sin poder leerla, una sola.
        assert_eq!(reads(&[Some(1_000)], None, long), 1);
        assert_eq!(reads(&[None], Some(12_000), long), 1);
        // Si no vuelve (la usa otro programa), se sigue con lo que hay.
        assert_eq!(reads(&[Some(1_000)], Some(12_000), Duration::ZERO), 1);
    }

    #[test]
    fn quien_espera_puede_dejarlo() {
        let read = || with_free_mib(Some(0));
        let stop = || Err("cancelado");
        assert_eq!(
            settled(&read, Some(1 << 30), Duration::from_secs(30), &stop).err(),
            Some("cancelado")
        );
    }

    #[test]
    fn solo_se_espera_si_acaba_de_pararse_un_motor() {
        let baseline = CardBaseline::default();
        let now = Some(Duration::from_secs(1));
        assert_eq!(baseline.wanted(now), None);
        baseline.replace(Some(7));
        assert_eq!(baseline.wanted(now), Some(7));
        assert_eq!(baseline.wanted(None), None);
        assert_eq!(baseline.wanted(Some(RECENT)), None);
    }
}
