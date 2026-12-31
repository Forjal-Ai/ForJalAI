//! Las claves de las aplicaciones (T9, fase 2b), cifradas por Windows para este usuario
//! (DPAPI) en `claves.bin`, junto a sus fichas.
//!
//! No están en la base, ni en las fichas, ni en los registros, y la interfaz solo sabe
//! cómo se llaman. Todo lo que se pone en una variable se trata como una clave: no hay
//! forma segura de adivinar cuál lo es.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

#[cfg(test)]
use crate::ui_text::UiCode;
use crate::ui_text::UiText;

/// Los valores de cada aplicación, por el nombre de su variable.
type All = BTreeMap<String, BTreeMap<String, String>>;

/// Con menos letras, taparlas en un resultado taparía palabras normales.
const SHORT: usize = 6;
/// Un trozo así de largo ya puede ser una clave.
const LONG: usize = 16;

pub(crate) struct Vault {
    path: PathBuf,
    /// Se lee, se cambia y se escribe de una vez.
    writing: Mutex<()>,
}

#[derive(Clone, Copy)]
enum Way {
    Lock,
    Open,
}

/// Cifra o descifra. Solo puede abrirlo este usuario en este equipo.
fn turn(bytes: &[u8], way: Way) -> Option<Vec<u8>> {
    let given = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).ok()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    let (none, nothing) = (std::ptr::null(), std::ptr::null());
    let quiet = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: `given` apunta a memoria viva de ese tamaño y no se escribe en ella; lo que
    // no se usa va nulo, como admiten las dos funciones.
    let done = unsafe {
        match way {
            Way::Lock => CryptProtectData(
                &given,
                none,
                nothing,
                std::ptr::null(),
                std::ptr::null(),
                quiet,
                &mut out,
            ),
            Way::Open => CryptUnprotectData(
                &given,
                std::ptr::null_mut(),
                nothing,
                std::ptr::null(),
                std::ptr::null(),
                quiet,
                &mut out,
            ),
        }
    };
    if done == 0 || out.pbData.is_null() {
        return None;
    }
    // SAFETY: Windows ha dejado ahí `cbData` bytes; se copian, se borran y se devuelven.
    unsafe {
        let memory = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = memory.to_vec();
        memory.fill(0);
        LocalFree(out.pbData.cast());
        Some(copy)
    }
}

impl Vault {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            writing: Mutex::default(),
        }
    }

    fn read(&self) -> Result<All, UiText> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(All::new()),
            Err(_) => return Err(UiText::new("app.error.keysUnreadable")),
        };
        turn(&bytes, Way::Open)
            .and_then(|plain| serde_json::from_slice(&plain).ok())
            .ok_or_else(|| UiText::new("app.error.keysUnreadable"))
    }

    fn change(&self, work: impl FnOnce(&mut All)) -> Result<(), UiText> {
        let failed = || UiText::new("app.error.keysNotSaved");
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all = match self.read() {
            Ok(all) => all,
            Err(_) => {
                // De otro usuario o estropeado: se aparta, y no se pierde del todo.
                let aside = self.path.with_extension("ilegible");
                std::fs::rename(&self.path, aside).map_err(|_| failed())?;
                All::new()
            }
        };
        work(&mut all);
        all.retain(|_, values| !values.is_empty());
        let plain = serde_json::to_vec(&all).map_err(|_| failed())?;
        let locked = turn(&plain, Way::Lock).ok_or_else(failed)?;
        let partial = self.path.with_extension("nueva");
        if let Some(folder) = self.path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        std::fs::write(&partial, locked)
            .and_then(|()| std::fs::rename(&partial, &self.path))
            .map_err(|_| failed())
    }

    /// Las de una aplicación, para dárselas al arrancar.
    pub(crate) fn of(&self, id: &str) -> Result<BTreeMap<String, String>, UiText> {
        Ok(self.read()?.remove(id).unwrap_or_default())
    }

    /// Guarda una, o la quita con `None`.
    pub(crate) fn set(&self, id: &str, name: &str, value: Option<&str>) -> Result<(), UiText> {
        self.change(|all| {
            let values = all.entry(id.to_string()).or_default();
            match value {
                Some(value) => values.insert(name.to_string(), value.to_string()),
                None => values.remove(name),
            };
        })
    }

    /// Olvida todas las de una aplicación.
    pub(crate) fn forget(&self, id: &str) -> Result<(), UiText> {
        if !self.path.exists() {
            return Ok(());
        }
        self.change(|all| {
            all.remove(id);
        })
    }
}

/// Lo que hay que tapar allá donde salga ([`super::hide`]): cada valor, y cómo quedaría
/// dentro de una dirección o de un JSON. De más largo a más corto.
///
/// Una carpeta o una dirección sin contraseña no son una clave, y taparlas dejaría sin
/// sentido lo que contesta.
pub(crate) fn to_hide<'a>(values: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut all: Vec<String> = values
        .filter(|value| value.chars().count() >= SHORT && !is_public(value))
        // Una de varias líneas puede salir de una en una.
        .flat_map(|value| {
            let lines = value
                .lines()
                .map(str::trim)
                .filter(|line| line.len() >= LONG);
            std::iter::once(value.clone()).chain(lines.map(str::to_string))
        })
        .flat_map(|value| {
            let value = &value;
            let in_json = serde_json::to_string(value).unwrap_or_default();
            let in_json = in_json.trim_matches('"').to_string();
            let in_address: String = value
                .bytes()
                .map(|byte| match byte {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                        char::from(byte).to_string()
                    }
                    byte => format!("%{byte:02X}"),
                })
                .collect();
            [value.clone(), in_json, in_address]
        })
        .collect();
    all.sort_by_key(|value| std::cmp::Reverse(value.len()));
    all.dedup();
    all
}

/// Las que van en la orden de arranque: el dato de una opción que se llama como una clave,
/// o una dirección que la lleva dentro.
pub(crate) fn in_args(args: &[String]) -> Vec<String> {
    let names_key = |name: &str| {
        let name = name.to_lowercase();
        [
            "key",
            "token",
            "secret",
            "passw",
            "pwd",
            "auth",
            "bearer",
            "header",
            "credential",
        ]
        .iter()
        .any(|word| name.contains(word))
    };
    let mut found = Vec::new();
    for (at, arg) in args.iter().enumerate() {
        let value = match arg.split_once('=') {
            Some((name, value)) if names_key(name) => Some(value),
            _ if arg.contains("://") && arg.contains('@') => Some(arg.as_str()),
            _ => at
                .checked_sub(1)
                .filter(|before| args[*before].starts_with('-') && names_key(&args[*before]))
                .filter(|_| !arg.starts_with('-'))
                .map(|_| arg.as_str()),
        };
        let Some(value) = value else {
            continue;
        };
        found.push(value.to_string());
        // «Authorization: Bearer …», y lo que va entre «:» y «@».
        found.extend(value.split_whitespace().last().map(str::to_string));
        let password = value.split_once("://").and_then(|(_, rest)| {
            let (who, _) = rest.rsplit_once('@')?;
            Some(who.split_once(':')?.1)
        });
        found.extend(password.map(str::to_string));
    }
    found
}

/// ¿Se puede enseñar? Una carpeta, o una dirección que no lleve nada que parezca una clave:
/// las de avisos de Slack o Discord la llevan en la propia ruta.
pub(crate) fn is_public(value: &str) -> bool {
    let folder = std::path::Path::new(value).is_absolute();
    let address = ["http://", "https://"]
        .iter()
        .find_map(|start| value.strip_prefix(start))
        .is_some_and(|rest| {
            !rest.contains(['@', '?', '#']) && rest.split('/').skip(1).all(|part| part.len() < LONG)
        });
    folder || address
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("app.error.keysUnreadable", &[]),
    UiCode::new("app.error.keysNotSaved", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::disk::tests::TempDir;

    #[test]
    fn se_guardan_cifradas_y_solo_se_ven_al_pedirlas() {
        let dir = TempDir::new("claves");
        let vault = Vault::new(dir.0.join("apps").join("claves.bin"));
        assert!(vault.of("notas").unwrap().is_empty());
        vault.set("notas", "TOKEN", Some("ntn_secreto-ñ")).unwrap();
        vault.set("otra", "CLAVE", Some("otra-clave")).unwrap();
        vault.set("notas", "PUERTO", Some("80")).unwrap();
        let bytes = std::fs::read(&vault.path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for plain in ["secreto", "TOKEN", "notas", "otra-clave"] {
            assert!(!text.contains(plain), "{plain} está a la vista");
        }
        let again = Vault::new(vault.path.clone());
        assert_eq!(again.of("notas").unwrap()["TOKEN"], "ntn_secreto-ñ");
        vault.set("notas", "PUERTO", None).unwrap();
        assert_eq!(vault.of("notas").unwrap().len(), 1);
        vault.forget("notas").unwrap();
        assert!(vault.of("notas").unwrap().is_empty());
        assert_eq!(vault.of("otra").unwrap()["CLAVE"], "otra-clave");
    }

    #[test]
    fn si_no_se_pueden_leer_se_dice_y_no_se_pierden() {
        let dir = TempDir::new("claves-rotas");
        let vault = Vault::new(dir.0.join("claves.bin"));
        std::fs::write(&vault.path, b"no es de aqui").unwrap();
        assert_eq!(vault.of("a").unwrap_err().code, "app.error.keysUnreadable");
        vault.set("a", "B", Some("nueva-clave")).unwrap();
        assert_eq!(vault.of("a").unwrap()["B"], "nueva-clave");
        let aside = std::fs::read(dir.0.join("claves.ilegible")).unwrap();
        assert_eq!(aside, b"no es de aqui");
    }

    #[test]
    fn se_tapan_tambien_dentro_de_una_direccion_o_de_un_json() {
        let values = [
            "a\"b/c d+e".to_string(),
            "corta".to_string(),
            r"C:\notas\base.db".to_string(),
            "https://ejemplo.test/api".to_string(),
            "https://yo:clave@ejemplo.test".to_string(),
        ];
        let hidden = to_hide(values.iter());
        let hide = |text: &str| crate::apps::hide(text, &hidden);
        for text in [
            "va a\"b/c d+e aquí",
            "va https://x.test/?k=a%22b%2Fc%20d%2Be aquí",
            r#"va {"k":"a\"b/c d+e"} aquí"#,
            "va https://yo:clave@ejemplo.test aquí",
        ] {
            let seen = hide(text);
            assert!(seen.contains("[clave tapada]"), "{seen}");
            assert!(!seen.contains("d+e") && !seen.contains("%20d"), "{seen}");
        }
        for plain in ["corta", r"C:\notas\base.db", "https://ejemplo.test/api"] {
            assert_eq!(hide(plain), plain);
        }
    }

    #[test]
    fn se_tapan_las_que_van_en_la_orden_en_la_ruta_o_en_varias_lineas() {
        let args = [
            "--api-key",
            "sk-uno-largo",
            "--token=tk-dos-largo",
            "--header",
            "Authorization: Bearer tres-largo",
            "postgresql://ana:cuatro-largo@casa/base",
            "--puerto",
            "8080-normal",
        ]
        .map(str::to_string);
        let values = [
            "https://hooks.example/T000/abcdefghijklmnop1234".to_string(),
            "-----BEGIN-----\nMIIEvQIBADANBgkqhkiG9w0\n-----END-----".to_string(),
        ];
        let hidden = to_hide(values.iter().chain(&in_args(&args)));
        let hide = |text: &str| crate::apps::hide(text, &hidden);
        for secret in [
            "sk-uno-largo",
            "tk-dos-largo",
            "tres-largo",
            "cuatro-largo",
            "abcdefghijklmnop1234",
            "MIIEvQIBADANBgkqhkiG9w0",
        ] {
            let whole = values.iter().find(|value| value.contains(secret));
            let text = whole
                .filter(|value| value.starts_with("https"))
                .map_or(secret, |one| one);
            assert!(!hide(text).contains(secret), "{secret}");
        }
        assert_eq!(hide("8080-normal"), "8080-normal");
        let mut tool = serde_json::json!({ "a": ["usa sk-uno-largo"], "sk-uno-largo": 1 });
        crate::apps::hide_in(&mut tool, &hidden);
        assert!(!tool.to_string().contains("sk-uno"), "{tool}");
    }
}
