//! Las dos clases de núcleos de algunos procesadores (T12): unos rápidos y otros de bajo consumo.
//!
//! Un motor reparte cada cuenta entre sus hilos y espera al último: con los lentos dentro, los
//! rápidos esperan. «Afinar» prueba a usar solo los rápidos, y para eso hay que saber cuántos hay.
//! Lo dice Windows (`GetLogicalProcessorInformationEx`), sin permisos y sin ejecutar nada.

/// Núcleos rápidos. `None` = son todos iguales, o no se sabe.
pub fn fast_cores() -> Option<u32> {
    fast_of(&classes(&read()?))
}

/// `RelationProcessorCore`: un registro por núcleo físico.
const CORE_RELATION: u32 = 0;
/// Dónde va la clase en cada registro: tras el tipo, el tamaño y los avisos.
const CLASS_AT: usize = 9;

/// La clase de cada núcleo: cuanto más alta, más rápido. Cada registro empieza por su tipo y lo
/// que mide; uno que no cuadre corta la lista.
fn classes(records: &[u8]) -> Vec<u8> {
    let number = |at: usize| {
        let bytes = records.get(at..at + 4)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    };
    let mut found = Vec::new();
    let mut at = 0;
    while let (Some(relation), Some(size)) = (number(at), number(at + 4)) {
        let size = size as usize;
        if size <= CLASS_AT || at + size > records.len() {
            break;
        }
        if relation == CORE_RELATION {
            found.push(records[at + CLASS_AT]);
        }
        at += size;
    }
    found
}

fn fast_of(classes: &[u8]) -> Option<u32> {
    let best = classes.iter().max()?;
    let fast = classes.iter().filter(|class| *class == best).count();
    (fast < classes.len())
        .then(|| u32::try_from(fast).ok())
        .flatten()
}

#[cfg(windows)]
fn read() -> Option<Vec<u8>> {
    use windows_sys::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, RelationProcessorCore,
    };
    let mut size = 0u32;
    // SAFETY: sin búfer solo dice cuánto hace falta.
    unsafe {
        GetLogicalProcessorInformationEx(RelationProcessorCore, std::ptr::null_mut(), &mut size);
    }
    // Alineado a 8, como piden los registros.
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    if buffer.is_empty() {
        return None;
    }
    // SAFETY: `buffer` mide al menos `size` bytes, que es lo que ha pedido la llamada anterior.
    let read = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if read == 0 {
        return None;
    }
    let bytes = buffer.iter().flat_map(|word| word.to_le_bytes());
    Some(bytes.take(size as usize).collect())
}

#[cfg(not(windows))]
fn read() -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Los registros de un procesador, como los da Windows: 48 bytes por núcleo.
    fn records(classes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for class in classes {
            let mut record = vec![0u8; 48];
            record[4..8].copy_from_slice(&48u32.to_le_bytes());
            record[CLASS_AT] = *class;
            out.extend(record);
        }
        out
    }

    #[test]
    fn cuenta_los_nucleos_rapidos_solo_si_hay_de_dos_clases() {
        // Un i7-13700F: 8 rápidos y 8 de bajo consumo.
        let hybrid = [[1u8; 8], [0; 8]].concat();
        assert_eq!(fast_of(&classes(&records(&hybrid))), Some(8));
        // Un Ryzen 5 5600X: seis iguales.
        assert_eq!(fast_of(&classes(&records(&[0; 6]))), None);
        assert_eq!(fast_of(&[]), None);
    }

    #[test]
    fn unos_registros_que_no_cuadran_no_se_siguen() {
        let mut cut = records(&[1, 1, 0]);
        cut.truncate(100);
        assert_eq!(classes(&cut), [1, 1]);
        // Un tamaño de cero no avanzaría nunca.
        assert_eq!(classes(&[0; 64]), Vec::<u8>::new());
    }

    #[cfg(windows)]
    #[test]
    fn en_este_equipo_no_hay_mas_rapidos_que_nucleos() {
        let all = classes(&read().expect("Windows lo dice"));
        assert!(!all.is_empty());
        assert!(fast_cores().is_none_or(|fast| (fast as usize) < all.len()));
    }
}
