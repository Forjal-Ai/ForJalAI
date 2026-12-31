use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use super::super::slim::tests::saved;
use super::*;

/// Un disco de mentira: lo libre no depende del equipo.
pub(in crate::engines::disk_memory) struct Desk {
    pub root: PathBuf,
    pub free: Arc<AtomicU64>,
    pub shelf: Shelf,
}

impl Desk {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("forjal-memoria-{}-{next}", std::process::id()));
        fs::create_dir_all(&root).expect("carpeta de la prueba");
        let free = Arc::new(AtomicU64::new(500 * GB));
        let shelf = open(&root, &free);
        Self { root, free, shelf }
    }

    /// Otra vez, como al abrir ForJalAI.
    pub fn open(&self) -> Shelf {
        open(&self.root, &self.free)
    }

    /// Lo mismo, con los GB de otro tamaño.
    pub fn open_with(&self, gb: u64) -> Shelf {
        let mut shelf = self.open();
        shelf.gb = gb;
        shelf
    }

    pub fn folder(&self) -> PathBuf {
        self.root.join("memoria")
    }

    /// Los archivos que hay, sin el índice.
    pub fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.folder())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name != INDEX)
            .collect();
        names.sort();
        names
    }

    /// Lo mismo, como lo haría el motor.
    pub fn save(&self, conversation: &str, bytes: &[u8], now_ms: u64) -> Option<Kept> {
        let draft = self.shelf.room_for(conversation, 0, now_ms)?;
        fs::write(self.folder().join(&draft), bytes).expect("el motor escribe");
        let kept = self
            .shelf
            .keep(&draft, conversation, reading(100), None, now_ms);
        kept.expect("guardar").kept()
    }
}

impl Stored {
    fn kept(self) -> Option<Kept> {
        match self {
            Self::Kept(kept) => Some(*kept),
            _ => None,
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn open(root: &Path, free: &Arc<AtomicU64>) -> Shelf {
    let free = Arc::clone(free);
    Shelf::new(
        root.join("memoria"),
        root.join("datos").join("memoria.json"),
        Box::new(move |_| Some(free.load(Ordering::Relaxed))),
    )
}

pub(in crate::engines::disk_memory) fn read_with(model: &str) -> ReadWith {
    let id = |path: &str| FileId {
        path: path.to_string(),
        bytes: 10,
        modified_ms: 1,
    };
    ReadWith {
        model: id(model),
        engine: id("llama-server.exe"),
        kv: String::new(),
    }
}

pub(in crate::engines::disk_memory) fn reading(tokens: u64) -> Reading {
    Reading {
        images: false,
        read_with: read_with("modelo.gguf"),
        tokens,
        useful: tokens,
        speed: 1_000.0,
    }
}

fn model() -> FileId {
    read_with("modelo.gguf").model
}

/// Deja el índice como si esa conversación ocupara tanto, sin escribirlo de verdad.
fn weighs(desk: &Desk, conversation: &str, bytes: u64) {
    desk.shelf.with(|index| {
        let mut all = index.kept.iter_mut();
        let kept = all.find(|kept| kept.conversation == conversation);
        kept.expect("guardada").bytes = bytes;
    });
}

fn who(shelf: &Shelf) -> Vec<String> {
    shelf.with(|index| {
        let names = index.kept.iter().map(|kept| kept.conversation.clone());
        names.collect()
    })
}

#[test]
fn lo_guardado_sigue_ahi_al_volver_a_abrir() {
    let desk = Desk::new();
    let kept = desk.save("a", b"lo leido", 1_000).expect("cabe");
    assert_eq!((kept.bytes, kept.reading.tokens), (8, 100));
    assert_eq!(desk.files(), std::slice::from_ref(&kept.file));

    let again = desk.open();
    assert_eq!(again.find("a", &model()), Some(kept.clone()));
    assert!(again.is_whole(&kept));
    assert_eq!(again.find("b", &model()), None);
    let usage = again.usage(1_000);
    assert_eq!((usage.bytes, usage.conversations), (8, 1));
    assert_eq!(usage.max_gb, 10, "de fábrica");
}

#[test]
fn guardar_otra_vez_quita_lo_de_antes() {
    let desk = Desk::new();
    let first = desk.save("a", b"uno", 1_000).expect("cabe");
    let second = desk.save("a", b"uno y dos", 2_000).expect("cabe");
    assert_ne!(first.file, second.file);
    assert_eq!(desk.files(), std::slice::from_ref(&second.file));
    assert_eq!(desk.shelf.find("a", &model()), Some(second));
}

#[test]
fn cada_modelo_guarda_la_suya() {
    let desk = Desk::new();
    let save = |name: &str, bytes: &[u8], at| {
        let draft = desk.shelf.room_for("a", 0, at).expect("cabe");
        fs::write(desk.folder().join(&draft), bytes).expect("el motor escribe");
        let mut reading = reading(100);
        reading.read_with = read_with(name);
        let kept = desk.shelf.keep(&draft, "a", reading, None, at);
        kept.expect("guardar").kept().expect("cabe")
    };
    let first = save("uno.gguf", b"uno", 1);
    let other = save("dos.gguf", b"del otro", 2);
    let find = |name: &str| desk.shelf.find("a", &read_with(name).model);
    assert_eq!(
        (find("uno.gguf"), find("dos.gguf")),
        (Some(first), Some(other.clone()))
    );
    assert_eq!(desk.shelf.bytes_of("a"), Some(11));
    assert_eq!(desk.shelf.usage(2).conversations, 1, "es la misma");
    let again = save("uno.gguf", b"uno y uno", 3);
    assert_eq!(
        (find("uno.gguf"), find("dos.gguf")),
        (Some(again.clone()), Some(other))
    );
    // Tirar un archivo no toca el del otro; borrar la conversación, los dos.
    desk.shelf.discard(&again);
    assert_eq!((find("uno.gguf"), desk.files().len()), (None, 1));
    desk.shelf.forget("a");
    assert_eq!((desk.shelf.bytes_of("a"), desk.files().len()), (None, 0));
}

#[test]
fn al_guardar_se_aligera() {
    let desk = Desk::new();
    let all: Vec<(u64, usize)> = (1..=9).map(|n| (n * 10, 2_000)).collect();
    let whole = saved(b"chat", &all, None);
    let draft = desk.shelf.room_for("a", 0, 1).expect("cabe");
    fs::write(desk.folder().join(&draft), &whole).expect("el motor escribe");
    let kept = desk
        .shelf
        .keep(&draft, "a", reading(100), Some(50), 1)
        .expect("guardar")
        .kept()
        .expect("cabe");
    let slim = saved(b"chat", &all[2..5], None);
    assert_eq!(
        (kept.bytes, kept.raw),
        (slim.len() as u64, whole.len() as u64)
    );
    assert_eq!(
        fs::read(desk.folder().join(&kept.file)).expect("está"),
        slim
    );
    assert!(desk.shelf.is_whole(&kept), "la suma es la de lo aligerado");
}

#[test]
fn un_archivo_que_no_es_el_que_se_guardo_no_se_usa_y_se_borra() {
    type Harm = fn(&Path);
    let harms: [(&str, Harm); 4] = [
        ("un byte cambiado", |path| {
            let mut bytes = fs::read(path).expect("está");
            bytes[3] ^= 1;
            fs::write(path, bytes).expect("escribir");
        }),
        ("cortado", |path| {
            let file = File::options().write(true).open(path).expect("está");
            file.set_len(4).expect("cortar");
        }),
        ("con algo detrás", |path| {
            let mut bytes = fs::read(path).expect("está");
            bytes.push(0);
            fs::write(path, bytes).expect("escribir");
        }),
        ("borrado", |path| fs::remove_file(path).expect("borrar")),
    ];
    for (what, harm) in harms {
        let desk = Desk::new();
        let kept = desk.save("a", b"lo que ha leido", 1).expect("cabe");
        harm(&desk.folder().join(&kept.file));
        assert!(!desk.shelf.is_whole(&kept), "{what}");
        assert_eq!(desk.shelf.find("a", &model()), None, "{what}");
        assert!(desk.files().is_empty(), "{what}: {:?}", desk.files());
    }
}

#[test]
fn al_llegar_al_tope_se_van_las_que_hace_mas_que_no_se_usan() {
    let desk = Desk::new();
    for (at, name) in ["a", "b", "c"].into_iter().enumerate() {
        desk.save(name, name.as_bytes(), at as u64 + 1);
        weighs(&desk, name, 3 * GB);
    }
    // La primera se vuelve a usar: ya no es la más antigua.
    let first = desk.shelf.find("a", &model()).expect("guardada");
    desk.shelf.used(&first, 10);
    desk.save("d", b"d", 11);
    assert_eq!(who(&desk.shelf), ["a", "b", "c", "d"], "9 GB caben en 10");
    weighs(&desk, "d", 3 * GB);
    desk.save("e", b"e", 12);
    assert_eq!(who(&desk.shelf), ["a", "c", "d", "e"], "se va la segunda");
    assert_eq!(desk.files().len(), 4);
}

#[test]
fn una_que_no_cabe_ni_sola_no_se_queda() {
    let desk = Desk::new();
    desk.save("a", b"a", 1);
    weighs(&desk, "a", 11 * GB);
    desk.shelf.set_max_gb(10).expect("el mismo tope");
    assert!(who(&desk.shelf).is_empty());
    assert!(desk.files().is_empty());
}

#[test]
fn cambiar_el_tope_quita_lo_que_ya_no_cabe_y_apagarla_lo_borra_todo() {
    let desk = Desk::new();
    for (at, name) in ["a", "b", "c"].into_iter().enumerate() {
        desk.save(name, name.as_bytes(), at as u64);
        weighs(&desk, name, 2 * GB);
    }
    desk.shelf.set_max_gb(5).expect("5 GB");
    assert_eq!(who(&desk.shelf), ["b", "c"]);
    fs::write(desk.folder().join("a medias.tmp"), b"resto").expect("escribir");
    desk.shelf.set_max_gb(0).expect("apagada");
    assert!(who(&desk.shelf).is_empty() && desk.files().is_empty());
    assert_eq!(desk.shelf.room_for("a", 0, 1), None, "y no guarda nada más");
    let again = desk.open();
    assert_eq!(again.max_gb(), 0, "se recuerda");
    assert!(again.set_max_gb(7).is_err(), "solo lo que se ofrece");
    again.set_max_gb(20).expect("encendida otra vez");
    assert!(again.room_for("a", 0, 1).is_some());
}

#[test]
fn un_ajuste_que_no_se_entiende_es_que_no() {
    let desk = Desk::new();
    let path = desk.root.join("datos").join("memoria.json");
    desk.shelf.set_max_gb(20).expect("20 GB");
    for bad in [
        "",
        "{",
        r#"{"schemaVersion":2,"maxGb":20}"#,
        r#"{"schemaVersion":1,"maxGb":21}"#,
    ] {
        fs::write(&path, bad).expect("escribir");
        assert_eq!(desk.shelf.max_gb(), 0, "{bad:?}");
    }
    fs::write(&path, " ".repeat(5_000)).expect("escribir");
    assert_eq!(desk.shelf.max_gb(), 0, "enorme");
}

#[test]
fn siempre_deja_sitio_libre_en_el_disco() {
    let desk = Desk::new();
    for (at, name) in ["a", "b"].into_iter().enumerate() {
        desk.save(name, name.as_bytes(), at as u64);
    }
    // Quedan 21 GB: cabe 1 más, pero no 2.
    desk.free.store(21 * GB, Ordering::Relaxed);
    assert!(desk.shelf.room_for("a", GB, 5).is_some());
    assert_eq!(who(&desk.shelf), ["a", "b"]);
    assert_eq!(desk.shelf.room_for("a", 2 * GB, 5), None);
    assert_eq!(
        who(&desk.shelf),
        ["a"],
        "antes ha quitado la otra, no la suya"
    );
    assert!(!desk.shelf.usage(5).disk_is_full);

    // Y si el disco se llena por otra cosa, lo guardado se va.
    desk.free.store(19 * GB, Ordering::Relaxed);
    assert!(desk.shelf.usage(5).disk_is_full);
    desk.shelf.sweep(|_| true);
    assert!(who(&desk.shelf).is_empty() && desk.files().is_empty());
}

#[test]
fn no_escribe_sin_fin_en_el_disco() {
    let desk = Desk::new();
    let day = 20_000 * DAY_MS;
    desk.save("a", b"12345678", day);
    desk.shelf.with(|index| {
        assert_eq!((index.day, index.written_bytes), (20_000, 8));
        index.written_bytes = WRITTEN_A_DAY - 1;
    });
    assert!(!desk.shelf.usage(day).enough_today);
    desk.save("b", b"1", day + 1).expect("todavía cabe hoy");
    assert!(desk.shelf.usage(day + 2).enough_today);
    assert_eq!(desk.shelf.room_for("c", 0, day + 2), None);
    // Mañana, otra vez.
    assert!(!desk.shelf.usage(day + DAY_MS).enough_today);
    desk.save("c", b"123", day + DAY_MS)
        .expect("al día siguiente");
    desk.shelf
        .with(|index| assert_eq!((index.day, index.written_bytes), (20_001, 3)));
}

#[test]
fn al_abrir_se_quita_lo_que_ya_no_es_de_nadie() {
    let desk = Desk::new();
    let stays = desk.save("viva", b"viva", 1).expect("cabe");
    desk.save("borrada", b"borrada", 2).expect("cabe");
    let lost = desk.save("sin archivo", b"x", 3).expect("cabe");
    fs::remove_file(desk.folder().join(&lost.file)).expect("borrar");
    for name in ["a medias.tmp", "de nadie.bin", "index.99.tmp"] {
        fs::write(desk.folder().join(name), b"resto").expect("escribir");
    }
    fs::create_dir(desk.folder().join("carpeta")).expect("carpeta");

    let again = desk.open();
    again.sweep(|conversation| conversation != "borrada");
    assert_eq!(who(&again), ["viva"]);
    assert_eq!(desk.files(), [stays.file.clone(), "carpeta".to_string()]);
    assert!(again.is_whole(&stays));
}

#[test]
fn un_indice_danado_o_de_otra_version_es_como_ninguno() {
    type Harm = fn(String) -> String;
    let harms: [Harm; 5] = [
        |_| String::new(),
        // Un nombre que saldría de la carpeta: al borrarla se llevaría otro archivo.
        |index| index.replace(r#""file":""#, r#""file":"../"#),
        |index| index[..index.len() - 1].to_string(),
        |_| "[]".to_string(),
        |index| index.replace(r#""schemaVersion":1"#, r#""schemaVersion":2"#),
    ];
    for harm in harms {
        let desk = Desk::new();
        desk.save("a", b"a", 1).expect("cabe");
        let path = desk.folder().join(INDEX);
        let bad = harm(fs::read_to_string(&path).expect("está"));
        fs::write(&path, &bad).expect("escribir");
        let again = desk.open();
        assert_eq!(again.find("a", &model()), None, "{bad:?}");
        again.sweep(|_| true);
        assert!(desk.files().is_empty(), "{bad:?}: {:?}", desk.files());
    }
}

#[test]
fn borrar_una_conversacion_o_vaciar_no_deja_nada() {
    let desk = Desk::new();
    desk.shelf.clear().expect("sin nada guardado");
    assert!(!desk.folder().exists(), "no hace falta crear la carpeta");
    for name in ["a", "b", "c"] {
        desk.save(name, name.as_bytes(), 1).expect("cabe");
    }
    desk.shelf.forget("b");
    desk.shelf.forget("no existe");
    assert_eq!(who(&desk.shelf), ["a", "c"]);
    assert_eq!(desk.files().len(), 2);
    fs::write(desk.folder().join("a medias.tmp"), b"resto").expect("escribir");
    desk.shelf.clear().expect("vaciar");
    assert!(who(&desk.shelf).is_empty() && desk.files().is_empty());
}

#[test]
fn lo_que_no_sirve_para_seguir_no_se_queda_y_lo_de_antes_si() {
    let desk = Desk::new();
    let before = desk.save("a", b"antes", 1).expect("cabe");
    let draft = desk.shelf.room_for("a", 0, 2).expect("cabe");
    let steps = saved(b"chat", &[(900, 2_000), (1_000, 2_000)], None);
    fs::write(desk.folder().join(&draft), &steps).expect("el motor escribe");
    let stored = desk.shelf.keep(&draft, "a", reading(1_000), Some(500), 2);
    assert_eq!(stored.expect("guardar"), Stored::Useless);
    assert_eq!(desk.shelf.find("a", &model()), Some(before.clone()));
    assert_eq!(desk.files(), [before.file]);
    let written = desk.shelf.with(|index| index.written_bytes);
    assert_eq!(written, 5 + steps.len() as u64, "aun así, se ha escrito");
}

#[test]
fn si_el_motor_no_ha_escrito_nada_se_queda_lo_de_antes() {
    let desk = Desk::new();
    let before = desk.save("a", b"antes", 1).expect("cabe");
    let draft = desk.shelf.room_for("a", 0, 2).expect("cabe");
    let kept = desk.shelf.keep(&draft, "a", reading(200), None, 2);
    assert!(kept.is_err());
    assert_eq!(desk.shelf.find("a", &model()), Some(before));
}

#[test]
fn sabe_lo_que_queda_libre_en_el_disco() {
    let desk = Desk::new();
    assert!(free_bytes(&desk.root).is_some_and(|free| free > 0));
    assert_eq!(free_bytes(&desk.root.join("no existe")), None);
}

#[test]
fn un_archivo_es_el_mismo_si_no_ha_cambiado() {
    let desk = Desk::new();
    let path = desk.root.join("modelo.gguf");
    assert_eq!(FileId::of(&path), None, "no existe");
    fs::write(&path, b"pesos").expect("escribir");
    let first = FileId::of(&path).expect("está");
    assert_eq!((first.bytes, FileId::of(&path)), (5, Some(first.clone())));
    fs::write(&path, b"otros pesos").expect("escribir");
    assert_ne!(FileId::of(&path), Some(first));
}
