//! PDF: el texto con su sitio en la página, y las páginas escaneadas.
//!
//! Lo lee `hayro`, sin código inseguro propio. Aquí se recogen las letras según se pintan, con lo
//! que valen también los formularios rellenados y las notas. Una página que es una imagen se pinta
//! en memoria y la lee Windows ([`super::ocr`]).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::kurbo::{Affine, BezPath, Point, Rect};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

use super::layout::{Letter, layout};
use super::ocr::{Eye, Picture};
use super::votes::{agree, is_unanimous};
use super::{Tell, Text};
use crate::documents::{Document, Format, MAX_PAGES, Problem, Unit};

/// Con menos letras que estas, en la página no hay texto que leer.
const HARDLY_ANY: usize = 20;
/// Una página con una foto de fondo y este texto no es un escaneado.
const PLENTY: usize = 600;
/// Letras escondidas detrás de la imagen: ya la leyó quien la escaneó.
const READ_BEFORE: usize = 50;
/// Un texto convertido en dibujos: sin letras y con muchos trazos.
const MANY_STROKES: usize = 100;
/// Puntos de pantalla por punto de papel al pintarla. El primero son 150 por pulgada: es el que más
/// acierta solo, y la mitad justa de lo que da un escáner. Con más, las tablas se leen peor.
const SCALES: [f64; 3] = [2.0833, 1.7, 2.6];
/// Hasta estas páginas se lee cada una varias veces, y vale lo que digan la mayoría: los números mal
/// leídos pasan de 49 a 28 de cada 4.460 (2026-12-27). En un libro entero sería esperar de más.
const CAREFUL: usize = 40;
/// Hasta aquí mide de verdad una página (A3). Hay escáneres que dicen que un punto de la imagen es
/// uno de papel, y sale una de un metro.
const LONGEST: f64 = 1_300.0;
/// Con palabras más bajas que esto, en puntos de pantalla, se pinta más grande.
const TOO_SMALL: f64 = 9.0;
/// Páginas que se leen a la vez.
const READERS: usize = 3;

/// Lo que se ve en una página.
#[derive(Default)]
struct Glance {
    letters: Vec<Letter>,
    hidden: usize,
    /// Letras que no dicen cuáles son.
    unknown: usize,
    strokes: usize,
    images: f64,
    area: f64,
}

impl Glance {
    /// ¿Hay que leerla de su imagen?
    fn is_picture(&self) -> bool {
        let covered = self.images / self.area.max(1.0);
        let letters = self.letters.len();
        if self.is_nameless() {
            return true;
        }
        if self.hidden >= READ_BEFORE {
            return false;
        }
        if letters < HARDLY_ANY {
            return covered > 0.3 || self.strokes > MANY_STROKES;
        }
        letters < PLENTY && covered > 0.5
    }

    /// Sus letras se pintan, pero el archivo no dice cuáles son.
    fn is_nameless(&self) -> bool {
        self.unknown >= HARDLY_ANY && self.unknown > self.letters.len() / 2
    }
}

impl<'a> Device<'a> for Glance {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {
        self.strokes += 1;
    }

    fn push_clip_path(&mut self, _: &ClipPath) {}

    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(letter)) => plain(&letter.to_string()),
                Some(BfString::String(letters)) => plain(&letters),
                None => {
                    self.unknown += 1;
                    continue;
                }
            };
            let wide = match &**glyph {
                Glyph::Outline(glyph) => glyph.advance_width(),
                Glyph::Type3(glyph) => glyph.advance_width(),
            };
            let at = props.transform * glyph.transform();
            let from = at * Point::ZERO;
            let to = at * Point::new(f64::from(wide.unwrap_or(500.0)), 0.0);
            let size = from.distance(at * Point::new(0.0, 1000.0));
            let is_there = size.is_finite() && from.x.is_finite() && from.y.is_finite();
            if !is_there || size < 0.5 || !to.x.is_finite() || !to.y.is_finite() {
                continue;
            }
            if matches!(mode, DrawMode::Invisible) {
                self.hidden += 1;
            }
            let long = from.distance(to);
            let degrees = (to.y - from.y).atan2(to.x - from.x).to_degrees();
            // De cinco en cinco: una línea un poco torcida es la misma línea.
            let angle = ((degrees / 5.0).round() as i32 * 5).rem_euclid(360);
            let angle = if long < 0.01 { 0 } else { angle };
            self.letters.push(Letter {
                text,
                x0: from.x,
                x1: from.x + long,
                y: from.y,
                middle: from.y,
                size,
                angle,
            });
        }
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let whole = Rect::new(
            0.0,
            0.0,
            f64::from(image.width()),
            f64::from(image.height()),
        );
        let area = props.transform.transform_rect_bbox(whole).area();
        self.images += area.min(self.area);
    }

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}
}

fn problem(error: LoadPdfError) -> Problem {
    match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Problem::Password,
        _ => Problem::Damaged,
    }
}

pub(super) fn read(bytes: Vec<u8>, tell: &Tell<'_>) -> Result<Document, Problem> {
    read_with(bytes, tell, &Eye::open)
}

/// Quien lee las páginas que son una imagen, si este Windows lo tiene.
type OpenEye<'a> = &'a (dyn Fn() -> Option<Eye> + Sync);

pub(super) fn read_with(
    bytes: Vec<u8>,
    tell: &Tell<'_>,
    open: OpenEye<'_>,
) -> Result<Document, Problem> {
    let pdf = Pdf::new(bytes).map_err(problem)?;
    let mut document = Document::new(Format::Pdf, Unit::Page);
    let mut text = Text::default();
    let cache = InterpreterCache::new();
    let mut pictures: Vec<(usize, Glance)> = Vec::new();
    let pages = pdf.pages();
    document.cut = pages.len() > MAX_PAGES;
    for (at, page) in pages.iter().take(MAX_PAGES).enumerate() {
        let seen = look(page, &cache);
        let letters = if seen.is_picture() {
            pictures.push((at, seen));
            Vec::new()
        } else {
            seen.letters
        };
        if !text.push(&mut document.parts, layout(letters)) {
            document.cut = true;
            break;
        }
    }
    if !pictures.is_empty() {
        let read = read_pictures(&pdf, pictures, tell, open);
        for (at, page, by_eye) in read {
            match by_eye {
                Some(true) => document.scanned += 1,
                Some(false) => {}
                None => document.unread += 1,
            }
            if let Some(part) = document.parts.get_mut(at) {
                *part = page;
            }
        }
        // Vacío no está: es que no hay con qué leerlo.
        if document.unread > 0 && document.is_empty() && open().is_none() {
            return Err(Problem::NoReader);
        }
    }
    Ok(document)
}

/// Las letras de una página, y cuánto ocupan sus imágenes.
fn look<'a>(page: &'a Page<'a>, cache: &InterpreterCache<'a>) -> Glance {
    let (width, height) = page.render_dimensions();
    let (width, height) = (f64::from(width), f64::from(height));
    let at = Affine::new(page.initial_transform(true).as_coeffs().map(f64::from));
    let mut seen = Glance {
        area: width * height,
        ..Glance::default()
    };
    let whole = Rect::new(0.0, 0.0, width, height);
    let settings = InterpreterSettings::default();
    let mut context = Context::new(at, whole, cache, page.xref(), settings);
    interpret_page(page, &mut context, &mut seen);
    seen
}

/// Lee las que son una imagen, varias a la vez. De cada una, su texto y si lo ha puesto Windows
/// (`None` = no se ha podido leer).
fn read_pictures(
    pdf: &Pdf,
    pictures: Vec<(usize, Glance)>,
    tell: &Tell<'_>,
    open: OpenEye<'_>,
) -> Vec<(usize, String, Option<bool>)> {
    let total = u32::try_from(pictures.len()).unwrap_or(u32::MAX);
    let scales = if pictures.len() > CAREFUL {
        &SCALES[..1]
    } else {
        &SCALES[..]
    };
    let (next, done) = (AtomicUsize::new(0), AtomicU32::new(0));
    let waiting: Vec<Mutex<Option<(usize, Glance)>>> = pictures
        .into_iter()
        .map(|picture| Mutex::new(Some(picture)))
        .collect();
    let found = Mutex::new(Vec::new());
    tell(0, total);
    std::thread::scope(|scope| {
        for _ in 0..READERS.min(waiting.len()) {
            scope.spawn(|| {
                let eye = open();
                let cache = RenderCache::new();
                while let Some(slot) = waiting.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let taken = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
                    let Some((at, seen)) = taken else { continue };
                    let page = pdf.pages().get(at);
                    let words = page
                        .zip(eye.as_ref())
                        .and_then(|(page, eye)| read_picture(page, &cache, eye, scales));
                    let by_eye = words.as_ref().map(|words| !words.is_empty());
                    let words = words.unwrap_or_default();
                    // Lo poco que diga un archivo así no vale: mejor lo que se ve.
                    let written = if seen.is_nameless() && words.len() > seen.letters.len() / 8 {
                        Vec::new()
                    } else {
                        seen.letters
                    };
                    let text = layout(together(written, words));
                    let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
                    found.push((at, text, by_eye));
                    tell(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                }
            });
        }
    });
    found.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Lo que ya decía el archivo vale más que lo leído de la imagen: de esto, solo lo que falta.
fn together(written: Vec<Letter>, seen: Vec<Letter>) -> Vec<Letter> {
    let mut all = written;
    let known = all.len();
    for word in seen {
        let (x, y) = ((word.x0 + word.x1) / 2.0, word.y - word.size * 0.3);
        let is_known = all[..known].iter().any(|letter| {
            letter.x0 - letter.size <= x
                && x <= letter.x1 + letter.size
                && letter.y - letter.size <= y
                && y <= letter.y + 0.3 * letter.size
        });
        if !is_known {
            all.push(word);
        }
    }
    all
}

/// Pinta la página a varios tamaños y la lee Windows cada vez. Las palabras vuelven en las medidas de
/// la página.
fn read_picture<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    eye: &Eye,
    scales: &[f64],
) -> Option<Vec<Letter>> {
    let (width, height) = page.render_dimensions();
    let longest = f64::from(width.max(height)).max(1.0);
    let fit = (LONGEST / longest).min(1.0);
    let looks: Vec<Look> = scales
        .iter()
        .map(|scale| Look::plain(scale * fit))
        .collect();
    let size = (f64::from(width), f64::from(height));
    let paint = |look: Look| paint(page, cache, look.scale, eye);
    read_at(size, &looks, f64::INFINITY, eye, &paint)
}

/// Cómo se mira una vez: lo grande que se pinta, y si se le da más contraste.
#[derive(Debug, Clone, Copy)]
pub(super) struct Look {
    pub scale: f64,
    pub bold: bool,
}

impl Look {
    pub(super) const fn plain(scale: f64) -> Self {
        Self { scale, bold: false }
    }

    pub(super) const fn bold(scale: f64) -> Self {
        Self { scale, bold: true }
    }
}

/// Lee lo que pinta `paint` cada una de esas veces, y vale lo que digan la mayoría. Las palabras
/// vuelven en las medidas de `size`. Con las letras más altas que `tall` puntos, las demás veces se
/// pinta más pequeño.
pub(super) fn read_at(
    size: (f64, f64),
    looks: &[Look],
    tall: f64,
    eye: &Eye,
    paint: &dyn Fn(Look) -> Option<Picture>,
) -> Option<Vec<Letter>> {
    let center = (size.0 / 2.0, size.1 / 2.0);
    let mut reads: Vec<Vec<Letter>> = Vec::new();
    let (mut larger, mut tilt) = (1.0, 0.0);
    for (at, look) in looks.iter().enumerate() {
        if let [one, other] = &reads[..]
            && is_unanimous(one, other)
        {
            break;
        }
        let see = |scale: f64| paint(Look { scale, ..*look }).and_then(|it| eye.read(&it));
        let mut scale = look.scale * larger;
        let mut seen = match see(scale) {
            Some(seen) => seen,
            None if at == 0 => return None,
            None => continue,
        };
        // Letra muy pequeña: todo más grande.
        if at == 0 && seen.height > 0.0 && seen.height < TOO_SMALL {
            larger = 1.6;
            scale *= larger;
            seen = see(scale).unwrap_or(seen);
        } else if at == 0 && seen.height > tall {
            larger = tall / seen.height;
        }
        let mut words = seen.words;
        for word in &mut words {
            word.text = eye.mended(&plain(&word.text));
            let places = [&mut word.x0, &mut word.x1, &mut word.y, &mut word.middle];
            for value in places.into_iter().chain([&mut word.size]) {
                *value /= scale;
            }
        }
        // Cada lectura la endereza a su manera: todas como la primera, o no coincidirían.
        if at == 0 {
            tilt = seen.tilt;
        } else {
            turn(&mut words, seen.tilt - tilt, center);
        }
        reads.push(words);
    }
    Some(agree(reads))
}

/// Gira las palabras alrededor del centro de la página.
fn turn(words: &mut [Letter], degrees: f64, (x, y): (f64, f64)) {
    if degrees.abs() < 0.001 {
        return;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    for word in words {
        let (across, down) = ((word.x0 + word.x1) / 2.0 - x, word.middle - y);
        let right = across * cos - down * sin - across;
        let lower = across * sin + down * cos - down;
        word.x0 += right;
        word.x1 += right;
        word.y += lower;
        word.middle += lower;
    }
}

pub(super) fn paint<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    scale: f64,
    eye: &Eye,
) -> Option<Picture> {
    let (width, height) = page.render_dimensions();
    let side = |points: f32| (f64::from(points) * scale).ceil() as usize;
    if !eye.fits(side(width), side(height)) {
        return None;
    }
    let settings = PixmapSettings {
        x_scale: scale as f32,
        y_scale: scale as f32,
        // Sin fondo, lo que no está pintado es transparente y Windows no lee nada.
        bg_color: WHITE,
    };
    let map = hayro::render(
        page,
        cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &settings,
    );
    let gray = map.data().iter().map(|point| {
        let light = u32::from(point.r) * 77 + u32::from(point.g) * 150 + u32::from(point.b) * 29;
        (light >> 8) as u8
    });
    Some(Picture {
        width: usize::from(map.width()),
        height: usize::from(map.height()),
        gray: gray.collect(),
    })
}

/// Las letras unidas de la imprenta, sueltas; los espacios raros, espacios; y nada que no se vea.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            '\u{a0}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{3000}' | '\t' => out.push(' '),
            '\u{ad}' => out.push('-'),
            '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}' => {}
            letter if letter.is_control() => {}
            '\u{fe80}'..='\u{fefc}' => arabic(letter, &mut out),
            letter => out.push(letter),
        }
    }
    out
}

/// En la imprenta, una letra árabe tiene hasta cuatro formas, según vaya sola, al principio, en medio
/// o al final, y en Unicode cada una puede ir por separado. Aquí, siempre la misma letra.
fn arabic(letter: char, out: &mut String) {
    const FORMS: [(u32, &str); 40] = [
        (1, "ء"),
        (2, "آ"),
        (2, "أ"),
        (2, "ؤ"),
        (2, "إ"),
        (4, "ئ"),
        (2, "ا"),
        (4, "ب"),
        (2, "ة"),
        (4, "ت"),
        (4, "ث"),
        (4, "ج"),
        (4, "ح"),
        (4, "خ"),
        (2, "د"),
        (2, "ذ"),
        (2, "ر"),
        (2, "ز"),
        (4, "س"),
        (4, "ش"),
        (4, "ص"),
        (4, "ض"),
        (4, "ط"),
        (4, "ظ"),
        (4, "ع"),
        (4, "غ"),
        (4, "ف"),
        (4, "ق"),
        (4, "ك"),
        (4, "ل"),
        (4, "م"),
        (4, "ن"),
        (4, "ه"),
        (2, "و"),
        (2, "ى"),
        (4, "ي"),
        // Dos letras en una. Van al revés: el texto se da la vuelta después.
        (2, "آل"),
        (2, "أل"),
        (2, "إل"),
        (2, "ال"),
    ];
    let mut at = u32::from(letter) - 0xFE80;
    for (forms, plain) in FORMS {
        match at.checked_sub(forms) {
            Some(rest) => at = rest,
            None => return out.push_str(plain),
        }
    }
    out.push(letter);
}
