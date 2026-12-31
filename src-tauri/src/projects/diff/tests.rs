use super::*;

/// Números al azar, siempre los mismos: una prueba que falla se puede repetir.
pub(crate) struct Dice(pub u64);

impl Dice {
    pub(crate) fn below(&mut self, limit: usize) -> usize {
        // xorshift64*, de Vigna.
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % limit
    }
}

fn shown(before: &str, after: &str) -> Vec<String> {
    diff(before, after)
        .hunks
        .into_iter()
        .flat_map(|hunk| hunk.lines)
        .collect()
}

#[test]
fn ensena_lo_que_cambia_con_tres_lineas_alrededor() {
    let before = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
    let after = "1\n2\n3\n4\ncinco\n6\n7\n8\n9\n";
    let found = diff(before, after);
    assert_eq!((found.added, found.removed), (1, 1));
    assert_eq!(
        found.hunks,
        [Hunk {
            old_start: 2,
            new_start: 2,
            lines: [" 2", " 3", " 4", "-5", "+cinco", " 6", " 7", " 8"]
                .map(str::to_string)
                .to_vec(),
        }]
    );
}

#[test]
fn dos_cambios_lejanos_van_en_dos_trozos_y_dos_cercanos_en_uno() {
    let lines = |changed: &[usize]| {
        (1..=30)
            .map(|n| {
                if changed.contains(&n) {
                    format!("cambia {n}\n")
                } else {
                    format!("{n}\n")
                }
            })
            .collect::<String>()
    };
    let far = diff(&lines(&[]), &lines(&[5, 25]));
    assert_eq!(far.hunks.len(), 2);
    assert_eq!((far.hunks[1].old_start, far.hunks[1].new_start), (22, 22));
    assert_eq!(diff(&lines(&[]), &lines(&[5, 11])).hunks.len(), 1);
    // Con una línea más en medio, ya no se tocan.
    assert_eq!(diff(&lines(&[]), &lines(&[5, 13])).hunks.len(), 2);
}

#[test]
fn poner_y_quitar_lineas_mueve_los_numeros() {
    let before = "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\n";
    let after = "nueva\na\nb\nc\nd\ne\nf\ng\nh\ni\nj\nl\n";
    let found = diff(before, after);
    assert_eq!((found.added, found.removed), (1, 1));
    assert_eq!((found.hunks[0].old_start, found.hunks[0].new_start), (1, 1));
    assert_eq!((found.hunks[1].old_start, found.hunks[1].new_start), (8, 9));
}

#[test]
fn se_ve_si_la_ultima_linea_pierde_o_gana_su_salto() {
    assert_eq!(shown("a\nb\n", "a\nb"), [" a", "-b", "+b", "\\"]);
    assert_eq!(shown("a\nb", "a\nb\n"), [" a", "-b", "\\", "+b"]);
    assert_eq!(shown("a\nb", "z\nb"), ["-a", "+z", " b", "\\"]);
}

#[test]
fn un_archivo_vacio_y_uno_igual() {
    assert_eq!(shown("", "a\nb\n"), ["+a", "+b"]);
    assert_eq!(shown("a\n", ""), ["-a"]);
    assert_eq!(diff("a\nb\n", "a\nb\n"), Diff::default());
    // Acabar de otra manera no es un cambio de lo escrito.
    assert_eq!(diff("a\r\nb\r\n", "a\nb\n"), Diff::default());
}

#[test]
fn un_cambio_solo_de_espacios_se_ve() {
    assert_eq!(shown("  a\n", "\ta\n"), ["-  a", "+\ta"]);
    assert_eq!(shown("a \n", "a\n"), ["-a ", "+a"]);
}

#[test]
fn al_escribir_se_conservan_los_saltos_de_linea() {
    let crlf = "uno\r\ndos\r\ntres\r\n";
    assert_eq!(
        restore(crlf, "uno\n2\ny medio\ntres\n"),
        "uno\r\n2\r\ny medio\r\ntres\r\n"
    );
    // Mezclados: lo que no se toca se queda como estaba, y lo nuevo, como su sitio.
    let mixed = "a\r\nb\nc\r\nd\n";
    assert_eq!(restore(mixed, "a\nB\nc\nD\nE\n"), "a\r\nB\nc\r\nD\nE\n");
    assert_eq!(restore("a\r\nb", "a\nb\nc"), "a\r\nb\r\nc");
    assert_eq!(restore("a\r\nb", "a\nz"), "a\r\nz");
    assert_eq!(restore("", "a\nb\n"), "a\nb\n");
    assert_eq!(restore("a", "a\nb"), "a\nb");
}

#[test]
fn con_textos_al_azar_el_resultado_es_siempre_el_nuevo() {
    let mut dice = Dice(7);
    let words = ["a", "b", "", "  a", "}", "si (x) {", "b "];
    for round in 0..2_000 {
        let text = |dice: &mut Dice, crlf: bool| {
            let lines = dice.below(25);
            let mut text = String::new();
            for _ in 0..lines {
                text.push_str(words[dice.below(words.len())]);
                text.push_str(if crlf && dice.below(2) == 0 {
                    "\r\n"
                } else {
                    "\n"
                });
            }
            if dice.below(3) == 0 {
                text.push_str("fin");
            }
            text
        };
        let before = text(&mut dice, true);
        let after = text(&mut dice, false);
        let written = restore(&before, &after);
        assert_eq!(plain(&written), after, "vuelta {round}: {before:?}");
        if plain(&before) == after {
            assert_eq!(written, before);
        }
        // Lo que se enseña, aplicado, da el texto nuevo.
        let found = diff(&before, &after);
        assert_eq!(applied(&before, &found), after, "vuelta {round}");
    }
}

/// Aplica lo que se enseña, como haría quien lo leyera.
fn applied(before: &str, found: &Diff) -> String {
    let old = split(before);
    let mut text = String::new();
    let mut from = 0;
    for hunk in &found.hunks {
        for line in &old[from..hunk.old_start - 1] {
            text.push_str(line.text);
            text.push('\n');
        }
        from = hunk.old_start - 1;
        for (at, line) in hunk.lines.iter().enumerate() {
            let (mark, body) = line.split_at(1);
            if mark == "-" || mark == " " {
                assert_eq!(old[from].text, body);
                from += 1;
            }
            if mark == "+" || mark == " " {
                text.push_str(body);
                if hunk.lines.get(at + 1).is_none_or(|next| next != "\\") {
                    text.push('\n');
                }
            }
        }
    }
    for line in &old[from..] {
        text.push_str(line.text);
        text.push_str(if line.end.is_empty() { "" } else { "\n" });
    }
    text
}

#[test]
fn dos_textos_sin_nada_en_comun_no_tardan() {
    let one: String = (0..20_000).map(|n| format!("a{n}\n")).collect();
    let other: String = (0..20_000).map(|n| format!("b{n}\n")).collect();
    let started = std::time::Instant::now();
    let found = diff(&one, &other);
    assert_eq!((found.added, found.removed), (20_000, 20_000));
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    assert_eq!(restore(&one, &other), other);
}
