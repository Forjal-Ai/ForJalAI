//! Cuántos módulos de RAM hay y cuántas ranuras libres (T12, parte D).
//!
//! Con un solo módulo, la RAM va a la mitad de lo que podría, y un modelo repartido con ella
//! escribe tan deprisa como ella le deje. Lo declara la placa (SMBIOS, tipo 17), y Windows lo da
//! sin permisos: es lo mismo que enseña el Administrador de tareas.
//!
//! # Por qué no se dice si va por debajo de su velocidad
//! La tabla trae dos, la que admite el módulo y a la que está puesto, pero no sirven para avisar.
//! Con el perfil de la BIOS sin activar, que es el caso normal, la primera es la básica del módulo
//! y no la que anuncia su caja: salen iguales y no se ve nada. Y un módulo de 3.200 en un
//! procesador que solo admite 2.933 sale como mal puesto, sin que se pueda arreglar.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RamSlots {
    pub modules: u32,
    pub empty: u32,
}

/// `None` = no se sabe, o parte de la RAM va soldada: entonces no se puede contar así.
pub fn ram_slots() -> Option<RamSlots> {
    count(&read()?)
}

/// Lo que va delante de la tabla en lo que da Windows.
const HEADER: usize = 8;
const MEMORY_DEVICE: u8 = 17;
const LAST: u8 = 127;
/// Dónde están, dentro de cada ficha, el tamaño (dos bytes) y la forma.
const SIZE_AT: usize = 0x0C;
const FORM_AT: usize = 0x0E;
/// Los que se pueden quitar y poner: DIMM y SODIMM.
const REMOVABLE: [u8; 2] = [0x09, 0x0D];
const UNKNOWN_SIZE: u16 = 0xFFFF;

fn count(table: &[u8]) -> Option<RamSlots> {
    let mut slots = RamSlots {
        modules: 0,
        empty: 0,
    };
    let mut at = HEADER;
    while let Some(&[kind, length]) = table.get(at..at + 2) {
        let length = usize::from(length);
        let record = table.get(at..at + length).filter(|_| length >= 4)?;
        if kind == MEMORY_DEVICE {
            let size = u16::from_le_bytes([*record.get(SIZE_AT)?, *record.get(SIZE_AT + 1)?]);
            let removable = REMOVABLE.contains(record.get(FORM_AT)?);
            match size {
                0 => slots.empty += u32::from(removable),
                UNKNOWN_SIZE => return None,
                _ if removable => slots.modules += 1,
                _ => return None,
            }
        }
        if kind == LAST {
            break;
        }
        // Detrás de cada ficha van sus textos, y dos ceros.
        let texts = &table[at + length..];
        at += length + texts.windows(2).position(|pair| pair == [0, 0])? + 2;
    }
    (slots.modules > 0).then_some(slots)
}

#[cfg(windows)]
fn read() -> Option<Vec<u8>> {
    use windows_sys::Win32::System::SystemInformation::GetSystemFirmwareTable;
    /// «RSMB»: la tabla SMBIOS tal cual.
    const RAW: u32 = u32::from_be_bytes(*b"RSMB");
    // SAFETY: sin búfer solo dice cuánto hace falta.
    let size = unsafe { GetSystemFirmwareTable(RAW, 0, std::ptr::null_mut(), 0) };
    let mut table = vec![0u8; size as usize];
    // SAFETY: `table` mide lo que se dice.
    let written = unsafe { GetSystemFirmwareTable(RAW, 0, table.as_mut_ptr(), size) };
    (written > 0 && written <= size).then_some(table)
}

#[cfg(not(windows))]
fn read() -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIMM: u8 = 0x09;
    const SODIMM: u8 = 0x0D;
    /// Soldada.
    const CHIPS: u8 = 0x0B;

    /// Una tabla con una ficha de otra cosa, estas ranuras (tamaño en MB y forma) y el final.
    fn table(slots: &[(u16, u8)]) -> Vec<u8> {
        let mut all = vec![0u8; HEADER];
        all.extend([4, 6, 0, 0, 1, 2]);
        all.extend(b"Procesador\0AMD\0\0");
        for (size, form) in slots {
            let mut record = vec![0u8; 0x22];
            (record[0], record[1]) = (MEMORY_DEVICE, 0x22);
            record[SIZE_AT..SIZE_AT + 2].copy_from_slice(&size.to_le_bytes());
            record[FORM_AT] = *form;
            all.extend(record);
            // Una ranura vacía puede no llevar textos.
            all.extend(if *size == 0 {
                b"\0\0".to_vec()
            } else {
                b"DIMM_A1\0\0".to_vec()
            });
        }
        all.extend([LAST, 4, 0, 0, 0, 0]);
        all
    }

    fn of(slots: &[(u16, u8)]) -> Option<(u32, u32)> {
        count(&table(slots)).map(|it| (it.modules, it.empty))
    }

    #[test]
    fn cuenta_los_modulos_y_las_ranuras_libres() {
        assert_eq!(
            of(&[(16_384, DIMM), (0, DIMM), (16_384, DIMM), (0, DIMM)]),
            Some((2, 2))
        );
        assert_eq!(of(&[(8_192, SODIMM), (0, SODIMM)]), Some((1, 1)));
        // Un módulo de 32 GB o más: el tamaño va en otro sitio, y aquí solo dice que lo hay.
        assert_eq!(of(&[(0x7FFF, DIMM), (0, DIMM)]), Some((1, 1)));
    }

    #[test]
    fn si_no_se_puede_contar_no_se_dice_nada() {
        // Con parte soldada, un solo módulo no es la mitad de nada.
        assert_eq!(of(&[(8_192, CHIPS), (8_192, SODIMM), (0, SODIMM)]), None);
        assert_eq!(of(&[(UNKNOWN_SIZE, DIMM), (0, DIMM)]), None);
        assert_eq!(of(&[]), None);
        // Una tabla cortada, o basura, no la rompe.
        let whole = table(&[(16_384, DIMM), (0, DIMM)]);
        for end in 0..whole.len() {
            let _ = count(&whole[..end]);
        }
        assert_eq!(count(&[0xFF; 64]), None);
        assert_eq!(count(&[0; 64]), None);
    }

    #[test]
    fn en_este_equipo_lo_que_dice_cuadra() {
        if let Some(slots) = ram_slots() {
            assert!(
                (1..=16).contains(&slots.modules) && slots.empty <= 16,
                "{slots:?}"
            );
        }
    }
}
