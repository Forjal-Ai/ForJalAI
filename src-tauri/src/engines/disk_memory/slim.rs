//! Aligerar lo que guarda llama.cpp de una conversación.
//!
//! Hay modelos que no saben retroceder: para seguir desde un poco antes necesitan una copia de cómo
//! estaban allí, y el motor guarda hasta 32 («puntos»). Con cada pregunta crecen: en Ornith 9B son
//! 58 MB cada uno, y en Qwen3.8 27B, 171. Una conversación corta de Qwen con cinco preguntas ocupa
//! 3,3 GB, casi todo puntos (medido con b13368 el 2026-12-26).
//!
//! Para la pregunta siguiente solo hace falta volver al final de la anterior, así que se dejan los
//! tres últimos que lleguen hasta ahí. Medido con Ornith, Qwen, Gemma y gpt-oss: contestan igual y
//! releen lo mismo, y el archivo se queda en la mitad o menos.
//!
//! Con más de unos quince pasos en una respuesta de Programar, el motor ya ha soltado ese punto. Lo
//! que queda no sirve: relee la conversación entera, la recupere o no.
//!
//! El formato es el de `save_slot_checkpoints` y `save_slot_draft`
//! (`tools/server/server-context.cpp`): detrás de la conversación, `SCKP`, versión, cuántos y cada
//! punto; y, si hay acelerador, `SDFT`, versión y lo suyo. Se recorre entero, y solo se toca si todo
//! cuadra hasta el último byte: el de otra versión del motor se queda como está.

use std::fs::File;
use std::io::{self, BufRead as _, Read as _, Seek as _, SeekFrom, Write as _};

const POINTS: [u8; 4] = *b"SCKP";
const DRAFT: [u8; 4] = *b"SDFT";
const VERSION: u32 = 1;
/// Los que se dejan: el final de la pregunta, su principio (para editarla) y uno más.
const KEPT: usize = 3;
/// El motor guarda 32; con más de estos no es una lista de puntos.
const MOST: u32 = 4_096;
/// Uno vacío no sirve para volver a ningún sitio.
const SMALLEST: u64 = 1_024;
const PIECE: usize = 4 << 20;

/// Un punto al que volver, y dónde está.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Point {
    /// Tokens que tenía leídos entonces.
    tokens: u64,
    from: u64,
    to: u64,
}

impl Point {
    fn size(&self) -> u64 {
        self.to - self.from
    }
}

/// Los puntos de un archivo.
#[derive(Debug, PartialEq, Eq)]
struct Points {
    at: u64,
    all: Vec<Point>,
}

/// Lee números seguidos, sin salirse del archivo.
struct Walk<'a> {
    file: &'a mut File,
    at: u64,
    len: u64,
}

impl Walk<'_> {
    fn bytes<const N: usize>(&mut self) -> io::Result<Option<[u8; N]>> {
        if self.len - self.at < N as u64 {
            return Ok(None);
        }
        let mut bytes = [0; N];
        self.file.seek(SeekFrom::Start(self.at))?;
        self.file.read_exact(&mut bytes)?;
        self.at += N as u64;
        Ok(Some(bytes))
    }

    /// Salta un bloque con su tamaño delante.
    fn block(&mut self) -> io::Result<Option<u64>> {
        let Some(size) = self.bytes()?.map(u64::from_le_bytes) else {
            return Ok(None);
        };
        if size > self.len - self.at {
            return Ok(None);
        }
        self.at += size;
        Ok(Some(size))
    }

    fn is(&mut self, mark: [u8; 4]) -> io::Result<bool> {
        Ok(self.bytes()? == Some(mark) && self.bytes()?.map(u32::from_le_bytes) == Some(VERSION))
    }
}

/// La lista de puntos que empieza en `at`, si de verdad lo es: entera, y sin nada detrás salvo lo
/// del acelerador.
fn points_at(file: &mut File, at: u64, len: u64) -> io::Result<Option<Points>> {
    let mut walk = Walk { file, at, len };
    if !walk.is(POINTS)? {
        return Ok(None);
    }
    let Some(count) = walk.bytes()?.map(u32::from_le_bytes) else {
        return Ok(None);
    };
    if !(1..=MOST).contains(&count) {
        return Ok(None);
    }
    let mut all = Vec::new();
    for _ in 0..count {
        let from = walk.at;
        let tokens = walk.bytes()?.map(i64::from_le_bytes);
        let Some(tokens) = tokens.and_then(|tokens| u64::try_from(tokens).ok()) else {
            return Ok(None);
        };
        // Dónde empieza y dónde acaba, que aquí no hacen falta.
        if walk.bytes::<8>()?.is_none() {
            return Ok(None);
        }
        for _ in 0..3 {
            if walk.block()?.is_none() {
                return Ok(None);
            }
        }
        all.push(Point {
            tokens,
            from,
            to: walk.at,
        });
    }
    let whole = walk.at == len
        || (walk.is(DRAFT)?
            && walk.block()?.is_some()
            && walk.block()?.is_some()
            && walk.at == len);
    Ok(whole.then_some(Points { at, all }))
}

fn find(file: &mut File) -> io::Result<Option<Points>> {
    let len = file.metadata()?.len();
    let mut piece = vec![0; PIECE];
    let mut at = 0;
    while at < len {
        file.seek(SeekFrom::Start(at))?;
        let read = fill(file, &mut piece)?;
        let mut rest = &piece[..read];
        while !rest.is_empty() {
            // Son cientos de MB. Con esto va a varios GB por segundo también en una compilación
            // de desarrollo; mirando cada trozo de cuatro letras, a 0,09.
            rest.skip_until(POINTS[0])?;
            if rest.starts_with(&POINTS[1..]) {
                let before = read - rest.len() - 1;
                if let Some(points) = points_at(file, at + before as u64, len)? {
                    return Ok(Some(points));
                }
            }
        }
        // La marca puede caer entre dos trozos.
        at += if read < PIECE { read } else { read - 3 } as u64;
    }
    Ok(None)
}

/// Llena el trozo, salvo que el archivo acabe antes.
fn fill(file: &mut File, piece: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < piece.len() {
        match file.read(&mut piece[filled..])? {
            0 => break,
            read => filled += read,
        }
    }
    Ok(filled)
}

/// Los que sirven para la pregunta siguiente. `needed` es lo que había leído el modelo al acabar la
/// última: si después usó herramientas, los puntos de esos pasos ya no valen, porque no se le
/// vuelven a enviar.
fn chosen(all: &[Point], needed: Option<u64>) -> Vec<Point> {
    let mut useful = all.to_vec();
    useful.retain(|point| needed.is_none_or(|needed| point.tokens <= needed));
    let extra = useful.len().saturating_sub(KEPT);
    useful.drain(..extra);
    useful
}

/// Deja en el archivo solo los puntos que hacen falta, si lo que se quita es más de lo que hay que
/// mover. Devuelve cuántos bytes ha vuelto a escribir; `None` = con lo que hay no se puede seguir la
/// conversación, y guardarlo no ahorraría nada.
pub(super) fn slim(file: &mut File, needed: Option<u64>) -> io::Result<Option<u64>> {
    let Some(mut points) = find(file)? else {
        return Ok(Some(0));
    };
    let len = file.metadata()?.len();
    let draft = Point {
        tokens: 0,
        from: points.all.last().map_or(len, |last| last.to),
        to: len,
    };
    points.all.retain(|point| point.size() >= SMALLEST);
    if points.all.is_empty() {
        return Ok(Some(0));
    }
    let kept = chosen(&points.all, needed);
    if kept.is_empty() {
        return Ok(None);
    }
    let count = u32::try_from(kept.len()).unwrap_or(MOST);
    let mut to = points.at + 12;
    let mut moves = Vec::new();
    for part in kept.into_iter().chain([draft]) {
        if part.from != to {
            moves.push((part, to));
        }
        to += part.size();
    }
    let moved = moves.iter().map(|(part, _)| part.size()).sum();
    if len - to <= moved {
        return Ok(Some(0));
    }
    // Siempre hacia el principio del archivo: nada se pisa antes de copiarlo.
    for (part, to) in &moves {
        shift(file, part, *to)?;
    }
    file.seek(SeekFrom::Start(points.at + 8))?;
    file.write_all(&count.to_le_bytes())?;
    file.set_len(to)?;
    Ok(Some(moved))
}

fn shift(file: &mut File, part: &Point, to: u64) -> io::Result<()> {
    let mut piece = vec![0; PIECE];
    let mut moved = 0;
    while moved < part.size() {
        let left = part.size() - moved;
        let now = usize::try_from(left).unwrap_or(PIECE).min(PIECE);
        file.seek(SeekFrom::Start(part.from + moved))?;
        file.read_exact(&mut piece[..now])?;
        file.seek(SeekFrom::Start(to + moved))?;
        file.write_all(&piece[..now])?;
        moved += now as u64;
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Un archivo como los del motor: la conversación, un punto por cada número de tokens (con
    /// `size` bytes) y, si se pide, lo del acelerador.
    pub(in crate::engines::disk_memory) fn saved(
        chat: &[u8],
        points: &[(u64, usize)],
        draft: Option<&[u8]>,
    ) -> Vec<u8> {
        let mut out = chat.to_vec();
        if !points.is_empty() {
            out.extend(POINTS);
            out.extend(VERSION.to_le_bytes());
            out.extend(u32::try_from(points.len()).expect("pocos").to_le_bytes());
        }
        for (tokens, size) in points {
            out.extend(i64::try_from(*tokens).expect("cabe").to_le_bytes());
            out.extend([0; 8]);
            for block in [vec![(*tokens % 251) as u8; *size], vec![7; 5], Vec::new()] {
                out.extend((block.len() as u64).to_le_bytes());
                out.extend(block);
            }
        }
        if let Some(draft) = draft {
            out.extend(DRAFT);
            out.extend(VERSION.to_le_bytes());
            for block in [draft, b"spec".as_slice()] {
                out.extend((block.len() as u64).to_le_bytes());
                out.extend(block);
            }
        }
        out
    }

    fn slimmed(bytes: &[u8], needed: Option<u64>) -> (Vec<u8>, Option<u64>) {
        let mut file = tempfile(bytes);
        let written = slim(&mut file, needed).expect("aligerar");
        let mut out = Vec::new();
        file.seek(SeekFrom::Start(0)).expect("al principio");
        file.read_to_end(&mut out).expect("leer");
        (out, written)
    }

    /// Un archivo que Windows borra al soltarlo.
    fn tempfile(bytes: &[u8]) -> File {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("forjal-slim-{}-{next}", std::process::id()));
        std::fs::write(&path, bytes).expect("escribir");
        let mut options = std::fs::OpenOptions::new();
        options.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
            options.custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
        }
        options.open(&path).expect("abrir")
    }

    const CHAT: &[u8] = b"la conversacion SCKP con una marca que no lo es";

    #[test]
    fn deja_los_tres_ultimos_y_lo_del_acelerador() {
        let mut all = vec![(1, 0)];
        all.extend((1..=9).map(|n| (n * 10, 2_000)));
        let (out, written) = slimmed(&saved(CHAT, &all, Some(b"acelerador")), None);
        assert_eq!(out, saved(CHAT, &all[7..], Some(b"acelerador")));
        let moved = written.is_some_and(|written| (6_000..7_000).contains(&written));
        assert!(moved, "ha movido tres puntos: {written:?}");
        // Y otra vez no hay nada que quitar.
        assert_eq!(slimmed(&out, None), (out.clone(), Some(0)));
    }

    #[test]
    fn despues_de_usar_herramientas_los_de_esos_pasos_no_sirven() {
        let all = [
            (100, 2_000),
            (200, 2_000),
            (300, 2_000),
            (304, 2_000),
            // Lo que leyó con las herramientas.
            (900, 9_000),
            (1_500, 9_000),
        ];
        let (out, _) = slimmed(&saved(CHAT, &all, None), Some(308));
        assert_eq!(out, saved(CHAT, &all[1..4], None));
    }

    #[test]
    fn si_no_se_puede_volver_a_la_pregunta_no_sirve() {
        let whole = saved(CHAT, &[(1, 0), (900, 2_000), (1_000, 2_000)], None);
        assert_eq!(slimmed(&whole, Some(500)), (whole.clone(), None));
        // Uno vacío no es un sitio al que volver, y sin ninguno de verdad no hacen falta.
        let none = saved(CHAT, &[(1, 0)], Some(b"acelerador"));
        assert_eq!(slimmed(&none, Some(500)), (none.clone(), Some(0)));
    }

    #[test]
    fn no_se_mueve_mas_de_lo_que_se_quita() {
        // Quitar uno obligaría a mover tres.
        let four: Vec<(u64, usize)> = (1..=4).map(|n| (n * 10, 2_000)).collect();
        let whole = saved(CHAT, &four, None);
        assert_eq!(slimmed(&whole, None), (whole.clone(), Some(0)));
        // Los que sobran por detrás no obligan a mover nada.
        let (out, written) = slimmed(&whole, Some(30));
        assert_eq!((out, written), (saved(CHAT, &four[..3], None), Some(0)));
    }

    #[test]
    fn lo_que_no_cuadra_hasta_el_final_se_queda_como_esta() {
        let all: Vec<(u64, usize)> = (1..=9).map(|n| (n * 10, 2_000)).collect();
        let good = saved(CHAT, &all, Some(b"acelerador"));
        let at = CHAT.len();
        let cut = good[..good.len() - 1].to_vec();
        let longer = [good.as_slice(), b"!"].concat();
        let mut other_version = good.clone();
        other_version[at + 4] = 2;
        let mut one_more = good.clone();
        one_more[at + 8] += 1;
        let mut bad_size = good.clone();
        bad_size[at + 12 + 16 + 7] = 0xff;
        let mut negative = good.clone();
        negative[at + 12 + 7] = 0x80;
        for (what, bytes) in [
            ("sin puntos", CHAT.to_vec()),
            ("vacío", Vec::new()),
            ("cortado", cut),
            ("con algo detrás", longer),
            ("de otra versión", other_version),
            ("con un punto de más", one_more),
            ("con un tamaño imposible", bad_size),
            ("con tokens negativos", negative),
        ] {
            assert_eq!(slimmed(&bytes, None), (bytes.clone(), Some(0)), "{what}");
        }
        assert_ne!(slimmed(&good, None).0, good, "el bueno sí se aligera");
    }

    #[test]
    fn encuentra_la_marca_aunque_caiga_entre_dos_trozos() {
        let all: Vec<(u64, usize)> = (1..=8).map(|n| (n * 10, 1_500)).collect();
        for before in PIECE - 5..=PIECE + 1 {
            let chat = vec![b'S'; before];
            let (out, _) = slimmed(&saved(&chat, &all, None), None);
            assert!(out == saved(&chat, &all[5..], None), "a los {before}");
        }
    }
}
