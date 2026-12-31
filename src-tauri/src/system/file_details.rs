//! Lo que un programa o una biblioteca de Windows cuenta de sí mismo en su propio archivo.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

/// `14.44.35211.0`
pub(crate) type Version = [u16; 4];

struct Details(Vec<u64>);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

impl Details {
    fn of(file: &Path) -> Option<Self> {
        let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: ruta terminada en nulo.
        let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut()) };
        if size == 0 {
            return None;
        }
        let mut data = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `data` mide al menos `size` bytes.
        let read = unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) };
        (read != 0).then_some(Self(data))
    }

    /// Lo que hay en una ruta de los datos, en palabras de 16 bits. `bytes`: así cuenta Windows el
    /// largo de lo que no es texto.
    fn query(&self, what: &str, bytes: bool) -> Option<&[u16]> {
        let (mut found, mut length) = (ptr::null_mut::<c_void>(), 0u32);
        // SAFETY: los datos son los que rellenó `GetFileVersionInfoW`.
        let read = unsafe {
            VerQueryValueW(
                self.0.as_ptr().cast(),
                wide(what).as_ptr(),
                &mut found,
                &mut length,
            )
        };
        if read == 0 || found.is_null() {
            return None;
        }
        let words = if bytes { length / 2 } else { length } as usize;
        let (from, end) = (found as usize, self.0.as_ptr() as usize + self.0.len() * 8);
        if from % 2 != 0 || from + words * 2 > end {
            return None;
        }
        // SAFETY: `found` apunta dentro de los datos, está alineado y no se sale (comprobado).
        Some(unsafe { std::slice::from_raw_parts(found.cast::<u16>(), words) })
    }
}

/// Cómo se llama un programa («Google Chrome»).
pub(crate) fn description(file: &Path) -> Option<String> {
    let details = Details::of(file)?;
    let languages = details.query(r"\VarFileInfo\Translation", true)?;
    let (pairs, _) = languages.as_chunks::<2>();
    pairs.iter().find_map(|[language, page]| {
        let what = format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription");
        let text = String::from_utf16_lossy(details.query(&what, false)?);
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_string())
    })
}

/// Su versión, de los números que lleva (`VS_FIXEDFILEINFO`) y no de los textos. Con los archivos del
/// propio Windows no sirve: a un programa sin manifiesto le dice la 6.2 aunque sea la 10.0.
pub(crate) fn version(file: &Path) -> Option<Version> {
    let details = Details::of(file)?;
    match details.query(r"\", true)? {
        // La marca, la versión del propio formato, y la del archivo: cada pareja, al revés.
        [0x04BD, 0xFEEF, _, _, minor, major, revision, build, ..] => {
            Some([*major, *minor, *build, *revision])
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_la_version_y_el_nombre_de_un_programa_de_windows() {
        let windows = std::env::var("SystemRoot").unwrap();
        let program = Path::new(&windows).join(r"System32\cmd.exe");
        assert!(version(&program).is_some());
        assert!(description(&program).is_some());
        let not_a_program = Path::new(&windows).join("win.ini");
        assert_eq!(version(&not_a_program), None);
        assert_eq!(description(&not_a_program), None);
        assert_eq!(version(Path::new(r"C:\no\esta.dll")), None);
    }
}
