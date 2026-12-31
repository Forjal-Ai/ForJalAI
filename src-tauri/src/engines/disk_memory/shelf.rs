//! Lo guardado, y cuánto puede ocupar.
//!
//! Una carpeta propia en los datos locales de la app, con un archivo por conversación y modelo, y un
//! índice (`index.json`) que dice de quién es cada uno. Nada de esto hace falta para abrir una conversación:
//! si algo no cuadra, se borra y el modelo la relee.
//!
//! - **Un archivo dañado no se usa nunca.** El motor no se entera de un daño pequeño y contesta
//!   basura, así que se apunta su SHA-256 al guardarlo y se comprueba antes de cada uso.
//! - Se escribe con otro nombre y solo al final entra en el índice: si ForJalAI se cierra a medias,
//!   vale el de antes.
//! - Al llegar al tope se van las conversaciones que hace más que no se usan. Lo que no esté en el
//!   índice, o sea de una conversación borrada, se quita al abrir ForJalAI.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use super::slim::slim;

const INDEX: &str = "index.json";
const SCHEMA_VERSION: u32 = 1;
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SETTINGS_BYTES: u64 = 4 * 1024;

const GB: u64 = 1_000_000_000;
/// Lo que se puede elegir; 0 es apagada.
pub const CHOICES_GB: [u32; 5] = [0, 5, 10, 20, 50];
const DEFAULT_GB: u32 = 10;
/// Por debajo de esto, el sitio que queda en el disco es para el usuario. Criterio propio.
const ALWAYS_FREE: u64 = 20 * GB;
/// Un SSD aguanta un número de escrituras. A este ritmo, los 300 TB que declara uno corriente de
/// 1 TB duran veinte años. Con Qwen, cada vez son varios GB.
const WRITTEN_A_DAY: u64 = 40 * GB;
const DAY_MS: u64 = 24 * 60 * 60 * 1_000;

/// Un archivo tal como era.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileId {
    path: String,
    bytes: u64,
    modified_ms: u64,
}

impl FileId {
    /// `None` = no se puede ver, y entonces no se guarda nada de él.
    pub fn of(path: &Path) -> Option<Self> {
        let facts = fs::metadata(path).ok()?;
        let modified = facts.modified().ok()?;
        let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(Self {
            path: path.to_string_lossy().into_owned(),
            bytes: facts.len(),
            modified_ms: u64::try_from(since.as_millis()).ok()?,
        })
    }

    /// Un programa, con todo lo que lleva al lado: el `llama-server.exe` de llama.cpp es un
    /// lanzador de 10 KB, y lo que cambia de una versión a otra son sus bibliotecas.
    pub fn of_program(path: &Path) -> Option<Self> {
        let mut whole = Self::of(path)?;
        whole.bytes = 0;
        for entry in fs::read_dir(path.parent()?).ok()?.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let file = Self::of(&entry.path())?;
                whole.bytes += file.bytes;
                whole.modified_ms = whole.modified_ms.max(file.modified_ms);
            }
        }
        Some(whole)
    }
}

/// Con qué se leyó una conversación. Con otro modelo, otro motor u otra precisión, lo guardado no
/// significa lo mismo, y el motor no siempre lo nota.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadWith {
    pub model: FileId,
    pub engine: FileId,
    /// Con qué precisión se guarda la conversación; vacío = la del motor.
    pub kv: String,
}

/// Lo que se sabe de una conversación al guardarla.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reading {
    pub read_with: ReadWith,
    /// Los tokens que hay en el archivo.
    pub tokens: u64,
    /// Los que servirán para la pregunta siguiente: sin lo que leyó con herramientas.
    pub useful: u64,
    /// A cuántos tokens por segundo lee este equipo ese modelo.
    pub speed: f64,
    /// Lleva imágenes: solo la recupera un motor que ve (T13).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub images: bool,
}

/// Una conversación guardada, tal como la leyó un modelo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Kept {
    pub conversation: String,
    pub file: String,
    pub bytes: u64,
    /// Lo que ocupaba antes de aligerarla: lo que ocupa en el motor.
    pub raw: u64,
    sha256: String,
    pub reading: Reading,
    used_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Index {
    schema_version: u32,
    /// Lo escrito en el disco ese día, y qué día.
    day: u64,
    written_bytes: u64,
    kept: Vec<Kept>,
}

impl Kept {
    /// ¿Es la de esa conversación con ese modelo? De cada una se guarda solo la última.
    fn is(&self, conversation: &str, model: &FileId) -> bool {
        self.conversation == conversation && self.reading.read_with.model.path == model.path
    }
}

impl Default for Index {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            day: 0,
            written_bytes: 0,
            kept: Vec::new(),
        }
    }
}

impl Index {
    fn bytes(&self) -> u64 {
        self.kept.iter().map(|kept| kept.bytes).sum()
    }

    fn written_on(&self, day: u64) -> u64 {
        if self.day == day {
            self.written_bytes
        } else {
            0
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    schema_version: u32,
    max_gb: u32,
}

/// Lo que ocupa, para enseñarlo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub max_gb: u32,
    pub bytes: u64,
    pub conversations: usize,
    /// Hoy ya no se escribe más en el disco.
    pub enough_today: bool,
    /// Queda tan poco sitio en el disco que no se guarda nada.
    pub disk_is_full: bool,
}

/// Qué ha pasado con lo que ha escrito el motor.
#[derive(Debug, Clone, PartialEq)]
pub enum Stored {
    Kept(Box<Kept>),
    /// No cabe ni sola.
    TooBig,
    /// No serviría para seguir la conversación ([`slim`]). Lo que hubiera de antes se queda: vale
    /// hasta donde llega.
    Useless,
}

/// Cuánto queda libre en el disco de una carpeta; `None` = no se sabe.
type Free = Box<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

pub struct Shelf {
    folder: PathBuf,
    settings: PathBuf,
    free: Free,
    /// Lo que mide un GB. En las pruebas, mucho menos.
    gb: u64,
    /// Se lee la primera vez que hace falta.
    index: Mutex<Option<Index>>,
}

impl Shelf {
    pub fn new(folder: PathBuf, settings: PathBuf, free: Free) -> Self {
        Self {
            folder,
            settings,
            free,
            gb: GB,
            index: Mutex::new(None),
        }
    }

    /// La carpeta, creada. El motor no arranca si se le da una que no existe.
    pub fn folder(&self) -> Option<&Path> {
        fs::create_dir_all(&self.folder).ok()?;
        self.folder.is_dir().then_some(&self.folder)
    }

    /// Cuánto puede ocupar, en GB. Un ajuste que no se entiende es que no: guardar lo hablado sin
    /// que él quiera sería peor que releer.
    pub fn max_gb(&self) -> u32 {
        match fs::metadata(&self.settings) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => DEFAULT_GB,
            Ok(meta) if meta.len() <= MAX_SETTINGS_BYTES => fs::read(&self.settings)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
                .filter(|settings| settings.schema_version == SCHEMA_VERSION)
                .map(|settings| settings.max_gb)
                .filter(|gb| CHOICES_GB.contains(gb))
                .unwrap_or(0),
            _ => 0,
        }
    }

    /// Cambia el tope. Lo que no quepa se borra ya, y con 0, todo.
    pub fn set_max_gb(&self, gb: u32) -> io::Result<()> {
        if !CHOICES_GB.contains(&gb) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let settings = Settings {
            schema_version: SCHEMA_VERSION,
            max_gb: gb,
        };
        write_whole(&self.settings, &serde_json::to_vec_pretty(&settings)?)?;
        if !self.folder.is_dir() {
            return Ok(());
        }
        self.change(|index| self.make_room(index, None))?;
        self.sweep_files();
        Ok(())
    }

    pub fn usage(&self, now_ms: u64) -> Usage {
        self.with(|index| Usage {
            max_gb: self.max_gb(),
            bytes: index.bytes(),
            conversations: index
                .kept
                .iter()
                .map(|kept| kept.conversation.as_str())
                .collect::<HashSet<_>>()
                .len(),
            enough_today: index.written_on(now_ms / DAY_MS) >= WRITTEN_A_DAY,
            disk_is_full: self.is_short_of(0),
        })
    }

    /// Lo que hay guardado de ella con ese modelo. Puede ser de otra versión suya o del motor:
    /// hay que mirar con qué se leyó.
    pub fn find(&self, conversation: &str, model: &FileId) -> Option<Kept> {
        self.with(|index| {
            let mut all = index.kept.iter();
            all.find(|kept| kept.is(conversation, model)).cloned()
        })
    }

    /// Lo que ocupa con todos los modelos; `None` = no está guardada.
    pub fn bytes_of(&self, conversation: &str) -> Option<u64> {
        self.with(|index| {
            let hers = index.kept.iter();
            let hers = hers.filter(|kept| kept.conversation == conversation);
            hers.map(|kept| kept.bytes).reduce(|all, one| all + one)
        })
    }

    /// El archivo en el que puede escribir el motor `bytes` más; `None` = no hay sitio, está apagada
    /// o por hoy ya vale. Si hace falta, antes se van las que hace más que no se usan.
    pub fn room_for(&self, conversation: &str, bytes: u64, now_ms: u64) -> Option<String> {
        self.folder()?;
        if self.max_gb() == 0 {
            return None;
        }
        self.with(|index| {
            if index.written_on(now_ms / DAY_MS) >= WRITTEN_A_DAY {
                return None;
            }
            let before = index.kept.len();
            while self.is_short_of(bytes) && self.drop_oldest(index, Some(conversation)) {}
            if index.kept.len() != before {
                let _ = self.write(index);
            }
            (!self.is_short_of(bytes)).then(|| draft_name(conversation, now_ms))
        })
    }

    /// Lo que acaba de escribir el motor pasa a ser lo guardado de esa conversación con ese modelo:
    /// se aligera, se apunta su suma y se quita lo de antes. `needed`: véase [`slim`].
    pub fn keep(
        &self,
        draft: &str,
        conversation: &str,
        reading: Reading,
        needed: Option<u64>,
        now_ms: u64,
    ) -> io::Result<Stored> {
        let path = self.folder.join(draft);
        let model = reading.read_with.model.clone();
        let stored = weigh(&path, needed).and_then(|weighed| {
            let day = now_ms / DAY_MS;
            let count = |index: &mut Index| {
                index.written_bytes = index.written_on(day) + weighed.raw + weighed.moved;
                index.day = day;
            };
            let Some(sha256) = weighed.sha256 else {
                fs::remove_file(&path)?;
                self.change(count)?;
                return Ok(Stored::Useless);
            };
            let file = draft.replace(DRAFT, SAVED);
            fs::rename(&path, self.folder.join(&file))?;
            self.change(|index| {
                count(index);
                self.drop_where(index, |other| other.is(conversation, &model));
                index.kept.push(Kept {
                    conversation: conversation.to_string(),
                    file,
                    bytes: weighed.bytes,
                    raw: weighed.raw,
                    sha256,
                    reading,
                    used_at_ms: now_ms,
                });
                self.make_room(index, Some(conversation));
            })?;
            let kept = self.find(conversation, &model);
            Ok(kept.map_or(Stored::TooBig, |kept| Stored::Kept(Box::new(kept))))
        });
        stored.inspect_err(|_| {
            let _ = fs::remove_file(&path);
        })
    }

    /// ¿Está entero, tal como se guardó? Si no, se borra: no se vuelve a mirar.
    pub fn is_whole(&self, kept: &Kept) -> bool {
        let path = self.folder.join(&kept.file);
        let whole = fs::metadata(&path).is_ok_and(|meta| meta.len() == kept.bytes)
            && sum(&path).is_ok_and(|sum| sum == kept.sha256);
        if !whole {
            self.discard(kept);
        }
        whole
    }

    /// Ese archivo no sirve.
    pub fn discard(&self, kept: &Kept) {
        let _ = self.change(|index| self.drop_where(index, |other| other.file == kept.file));
    }

    /// Se ha vuelto a usar: será de los últimos en irse.
    pub fn used(&self, kept: &Kept, now_ms: u64) {
        let _ = self.change(|index| {
            let mut all = index.kept.iter_mut();
            if let Some(kept) = all.find(|other| other.file == kept.file) {
                kept.used_at_ms = now_ms;
            }
        });
    }

    /// Se ha borrado la conversación.
    pub fn forget(&self, conversation: &str) {
        if self.bytes_of(conversation).is_some() {
            let _ = self.change(|index| {
                self.drop_where(index, |kept| kept.conversation == conversation);
            });
        }
    }

    pub fn clear(&self) -> io::Result<()> {
        if !self.folder.is_dir() {
            return Ok(());
        }
        self.change(|index| self.drop_where(index, |_| true))?;
        self.sweep_files();
        Ok(())
    }

    /// Al abrir ForJalAI: quita lo que quedara a medias y lo de las conversaciones que ya no existen.
    pub fn sweep(&self, exists: impl Fn(&str) -> bool) {
        if !self.folder.is_dir() {
            return;
        }
        let _ = self.change(|index| {
            self.drop_where(index, |kept| {
                !exists(&kept.conversation) || !self.folder.join(&kept.file).is_file()
            });
            self.make_room(index, None);
        });
        self.sweep_files();
    }

    /// Quita todo lo que haya en la carpeta sin estar en el índice: solo ForJalAI escribe ahí.
    pub fn sweep_files(&self) {
        self.with(|index| {
            for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
                let name = entry.file_name();
                let known = name == INDEX || index.kept.iter().any(|kept| name == *kept.file);
                if !known && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        });
    }

    /// Lo que pasa del tope, o del sitio que se le deja al usuario, se va: primero lo que hace más
    /// que no se usa, y la de `but` la última.
    fn make_room(&self, index: &mut Index, but: Option<&str>) {
        let limit = u64::from(self.max_gb()) * self.gb;
        let too_much = |index: &Index| index.bytes() > limit || self.is_short_of(0);
        while too_much(index) && self.drop_oldest(index, but) {}
        if too_much(index) {
            self.drop_where(index, |_| true);
        }
    }

    fn is_short_of(&self, bytes: u64) -> bool {
        (self.free)(&self.folder).is_some_and(|free| free < ALWAYS_FREE + bytes)
    }

    fn drop_oldest(&self, index: &mut Index, but: Option<&str>) -> bool {
        let others = index
            .kept
            .iter()
            .filter(|kept| Some(kept.conversation.as_str()) != but);
        let Some(oldest) = others.min_by_key(|kept| kept.used_at_ms) else {
            return false;
        };
        let file = oldest.file.clone();
        self.drop_where(index, |kept| kept.file == file);
        true
    }

    fn drop_where(&self, index: &mut Index, gone: impl Fn(&Kept) -> bool) {
        index.kept.retain(|kept| {
            let gone = gone(kept);
            if gone {
                // El que no se deje ahora se va al abrir ForJalAI.
                let _ = fs::remove_file(self.folder.join(&kept.file));
            }
            !gone
        });
    }

    fn change(&self, change: impl FnOnce(&mut Index)) -> io::Result<()> {
        self.with(|index| {
            change(index);
            self.write(index)
        })
    }

    fn write(&self, index: &Index) -> io::Result<()> {
        write_whole(&self.folder.join(INDEX), &serde_json::to_vec(index)?)
    }

    fn with<T>(&self, work: impl FnOnce(&mut Index) -> T) -> T {
        let mut index = self.index.lock().unwrap_or_else(PoisonError::into_inner);
        work(index.get_or_insert_with(|| self.read()))
    }

    /// Uno dañado o de otra versión es como ninguno: sus archivos se van al barrer.
    fn read(&self) -> Index {
        let path = self.folder.join(INDEX);
        fs::metadata(&path)
            .ok()
            .filter(|meta| meta.len() <= MAX_INDEX_BYTES)
            .and_then(|_| serde_json::from_slice(&fs::read(&path).ok()?).ok())
            .filter(|index: &Index| index.schema_version == SCHEMA_VERSION)
            .filter(|index: &Index| index.kept.iter().all(|kept| is_ours(&kept.file)))
            .unwrap_or_default()
    }
}

/// Lo que ha escrito el motor, ya aligerado.
struct Weighed {
    /// Lo que ocupaba, y lo que se ha vuelto a escribir para aligerarlo.
    raw: u64,
    moved: u64,
    bytes: u64,
    /// `None` = no sirve.
    sha256: Option<String>,
}

fn weigh(path: &Path, needed: Option<u64>) -> io::Result<Weighed> {
    let mut file = File::options().read(true).write(true).open(path)?;
    let raw = file.metadata()?.len();
    let slimmed = slim(&mut file, needed)?;
    let bytes = file.metadata()?.len();
    drop(file);
    Ok(Weighed {
        raw,
        moved: slimmed.unwrap_or(0),
        bytes,
        sha256: slimmed.map(|_| sum(path)).transpose()?,
    })
}

/// Lo que queda libre en el disco de esa carpeta. No mira los demás discos: uno parado se
/// despertaría.
#[cfg(windows)]
pub fn free_bytes(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt as _;
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0;
    // SAFETY: la ruta acaba en nulo y `free` está viva durante la llamada; lo demás no se pide.
    let known = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, null_mut(), null_mut()) };
    (known != 0).then_some(free)
}

#[cfg(not(windows))]
pub fn free_bytes(_folder: &Path) -> Option<u64> {
    None
}

const DRAFT: &str = ".tmp";
const SAVED: &str = ".bin";

/// ¿Es un nombre de los que pone ForJalAI? Lo que diga el índice se borra: nunca algo de otra carpeta.
fn is_ours(name: &str) -> bool {
    let stem = name.strip_suffix(SAVED).unwrap_or_default();
    stem.len() == 32 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Un nombre que nadie pueda adivinar por la conversación, y distinto cada vez.
fn draft_name(conversation: &str, now_ms: u64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(conversation);
    hasher.update(now_ms.to_le_bytes());
    let name = format!("{:x}", hasher.finalize());
    format!("{}{DRAFT}", &name[..32])
}

fn sum(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut piece = vec![0; 1 << 20];
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(format!("{:x}", hasher.finalize())),
            read => hasher.update(&piece[..read]),
        }
    }
}

/// De una vez, para que nunca quede a medias.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temp, bytes)
        .and_then(|()| fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
}

#[cfg(test)]
pub(super) mod tests;
