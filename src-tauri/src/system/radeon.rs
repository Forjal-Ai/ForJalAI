//! Qué chip lleva cada tarjeta Radeon (T11, fase 1).
//!
//! Los motores para AMD se compilan para unas arquitecturas concretas («gfx1032»), y Windows no
//! dice cuál es la de la tarjeta: solo su identificador PCI. La lista sale de `pci.ids` (qué chip
//! es cada identificador) y de `src/amd/common/amd_family.c` de Mesa (qué arquitectura es cada
//! chip), consultados el 2026-12-26. Solo desde RDNA (RX 5000): lo anterior no lo admite ninguno
//! de esos motores.
//!
//! Una tarjeta que no esté aquí no es un error: su arquitectura queda sin saber, y ForJalAI ofrece
//! lo que funciona con cualquiera.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Radeon {
    /// Como la nombra ROCm.
    pub architecture: &'static str,
    /// Va dentro del procesador y usa la RAM.
    pub integrated: bool,
}

const fn card(architecture: &'static str) -> Radeon {
    Radeon {
        architecture,
        integrated: false,
    }
}

const fn in_cpu(architecture: &'static str) -> Radeon {
    Radeon {
        architecture,
        integrated: true,
    }
}

const RADEONS: &[(Radeon, &[u32])] = &[
    // Navi 10, 12 y 14: RX 5000.
    (card("gfx1010"), &[0x7310, 0x7312, 0x7319, 0x731b, 0x731f]),
    (card("gfx1011"), &[0x7360, 0x7362]),
    (card("gfx1012"), &[0x7340, 0x7341, 0x7347, 0x734f]),
    // Navi 21, 22, 23 y 24: RX 6000.
    (
        card("gfx1030"),
        &[
            0x73a1, 0x73a2, 0x73a3, 0x73a5, 0x73ab, 0x73ae, 0x73af, 0x73bf,
        ],
    ),
    (card("gfx1031"), &[0x73c3, 0x73ce, 0x73df]),
    (card("gfx1032"), &[0x73e0, 0x73e1, 0x73e3, 0x73ef, 0x73ff]),
    (card("gfx1034"), &[0x7421, 0x7422, 0x7423, 0x7424, 0x743f]),
    // Navi 31, 32 y 33: RX 7000.
    (
        card("gfx1100"),
        &[0x7448, 0x7449, 0x744a, 0x744b, 0x744c, 0x745e],
    ),
    (card("gfx1101"), &[0x7460, 0x7461, 0x7470, 0x747e]),
    (
        card("gfx1102"),
        &[
            0x73f0, 0x7480, 0x7481, 0x7483, 0x7487, 0x7489, 0x748b, 0x7499, 0x749f,
        ],
    ),
    // Navi 44 y 48: RX 9000.
    (card("gfx1200"), &[0x7590]),
    (card("gfx1201"), &[0x7550, 0x7551]),
    // Van Gogh, Rembrandt, Raphael y Mendocino.
    (in_cpu("gfx1033"), &[0x163f]),
    (in_cpu("gfx1035"), &[0x164d, 0x1681]),
    (in_cpu("gfx1036"), &[0x1506, 0x164e]),
    // Phoenix y Hawk Point.
    (in_cpu("gfx1103"), &[0x15bf, 0x15c8, 0x164f, 0x1900, 0x1901]),
    // Strix, Strix Halo y Krackan.
    (in_cpu("gfx1150"), &[0x150e]),
    (in_cpu("gfx1151"), &[0x1586]),
    (in_cpu("gfx1152"), &[0x1114]),
];

/// La Radeon de ese identificador PCI. `None` = no está en la lista.
pub fn find(pci_device: u32) -> Option<Radeon> {
    RADEONS
        .iter()
        .find_map(|(radeon, devices)| devices.contains(&pci_device).then_some(*radeon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_radeon_tiene_su_arquitectura() {
        // RX 6650 XT, RX 6600, RX 6700 XT, RX 7900 XTX, RX 7600, RX 9070 XT.
        for (device, expected) in [
            (0x73ef, "gfx1032"),
            (0x73ff, "gfx1032"),
            (0x73df, "gfx1031"),
            (0x744c, "gfx1100"),
            (0x7480, "gfx1102"),
            (0x7550, "gfx1201"),
        ] {
            assert_eq!(find(device), Some(card(expected)), "{device:#x}");
        }
        // La del procesador, que no tiene memoria suya.
        assert!(find(0x164e).is_some_and(|radeon| radeon.integrated));
        // RX 580: anterior a RDNA. Y una que aún no existe.
        assert_eq!(find(0x67df), None);
        assert_eq!(find(0xffff), None);
    }

    #[test]
    fn ningun_identificador_se_repite() {
        let mut all: Vec<u32> = RADEONS
            .iter()
            .flat_map(|(_, devices)| devices.iter().copied())
            .collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
    }
}
