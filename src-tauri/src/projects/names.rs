//! Rutas que pide el modelo o la interfaz, antes de tocar el disco (T8, fase 2a).
//!
//! Son siempre relativas al proyecto. Aquí se rechaza por su forma todo lo que
//! Windows entendería de otra manera; que lo abierto esté de verdad dentro lo
//! comprueba [`super::disk`] con el archivo ya abierto.

/// Longitudes que nadie necesita en un proyecto.
const MAX_CHARS: usize = 1_024;
pub(crate) const MAX_DEPTH: usize = 64;
/// El máximo de NTFS para un nombre.
const MAX_NAME: usize = 255;

/// Por qué una ruta no vale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameProblem {
    /// `C:\x`, `\x`, `/x`.
    Absolute,
    /// `C:x`: relativa a la carpeta en que esté esa unidad.
    Drive,
    /// `\\servidor\x`.
    Network,
    /// `\\?\` y `\\.\`: se saltan las reglas de Windows.
    Device,
    /// `..`
    Parent,
    /// `archivo.txt:x`, otro contenido escondido en el mismo archivo.
    Stream,
    /// `CON`, `NUL`, `COM1`…, también con extensión.
    Reserved,
    /// Windows quita el punto y el espacio del final: abriría otro archivo.
    Trailing,
    /// Caracteres que un nombre de Windows no puede llevar.
    Characters,
    TooLong,
}

/// Una ruta relativa ya comprobada. Vacía, es la carpeta del proyecto.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct RelPath(Vec<String>);

impl RelPath {
    pub(crate) fn parse(raw: &str) -> Result<Self, NameProblem> {
        let raw = raw.trim_start();
        // Así se nombra a menudo la carpeta del proyecto. Es la única barra
        // inicial que se admite, y no lleva a ningún otro sitio.
        if matches!(raw.trim_end(), "" | "." | "./" | ".\\" | "/") {
            return Ok(Self::default());
        }
        if raw.chars().count() > MAX_CHARS {
            return Err(NameProblem::TooLong);
        }
        let slashes = raw.replace('\\', "/");
        if slashes.starts_with("//?/") || slashes.starts_with("//./") || raw.starts_with("\\??\\") {
            return Err(NameProblem::Device);
        }
        if slashes.starts_with("//") {
            return Err(NameProblem::Network);
        }
        if slashes.starts_with('/') {
            return Err(NameProblem::Absolute);
        }
        let bytes = slashes.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return Err(if bytes.get(2) == Some(&b'/') {
                NameProblem::Absolute
            } else {
                NameProblem::Drive
            });
        }
        let mut parts = Vec::new();
        for part in slashes.split('/').filter(|part| !matches!(*part, "" | ".")) {
            check_name(part)?;
            parts.push(part.to_string());
        }
        if parts.len() > MAX_DEPTH {
            return Err(NameProblem::TooLong);
        }
        Ok(Self(parts))
    }

    /// Nombres que da Windows o un `.zip` ya comprobado: no se vuelven a mirar.
    pub(crate) fn from_parts(parts: Vec<String>) -> Self {
        Self(parts)
    }

    pub(crate) fn join(&self, name: &str) -> Self {
        let mut parts = self.0.clone();
        parts.push(name.to_string());
        Self(parts)
    }

    pub(crate) fn parts(&self) -> &[String] {
        &self.0
    }

    pub(crate) fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// ¿Es esa carpeta, o algo que hay dentro?
    pub(crate) fn is_within(&self, folder: &Self) -> bool {
        self.0.len() >= folder.0.len()
            && folder
                .0
                .iter()
                .zip(&self.0)
                .all(|(one, other)| fold(one) == fold(other))
    }

    /// La misma para Windows, que no distingue mayúsculas.
    pub(crate) fn key(&self) -> String {
        fold(&self.to_string())
    }
}

impl std::fmt::Display for RelPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.join("/"))
    }
}

/// Para comparar nombres como Windows. Si alguna letra rara no coincide con su
/// tabla, dos nombres salen distintos y se rechaza: nunca al revés.
pub(crate) fn fold(text: &str) -> String {
    text.to_lowercase()
}

/// Un nombre suelto de archivo o carpeta.
pub(crate) fn check_name(name: &str) -> Result<(), NameProblem> {
    if name == ".." {
        return Err(NameProblem::Parent);
    }
    if name.contains(':') {
        return Err(NameProblem::Stream);
    }
    if name.ends_with(['.', ' ']) {
        // Tres puntos o más también suben de carpeta en algunos Windows.
        return Err(NameProblem::Trailing);
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*' | '/' | '\\'))
    {
        return Err(NameProblem::Characters);
    }
    if name.encode_utf16().count() > MAX_NAME {
        return Err(NameProblem::TooLong);
    }
    if is_reserved(name) {
        return Err(NameProblem::Reserved);
    }
    Ok(())
}

/// Nombres que Windows da a sus dispositivos, lleven o no extensión.
fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return true;
    }
    ["COM", "LPT"].iter().any(|port| {
        stem.strip_prefix(port).is_some_and(|number| {
            let mut chars = number.chars();
            matches!(chars.next(), Some('0'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(raw: &str) -> NameProblem {
        RelPath::parse(raw).expect_err(raw)
    }

    #[test]
    fn una_ruta_relativa_vale_con_cualquier_barra() {
        for raw in [
            "src/app.ts",
            "src\\app.ts",
            "./src/app.ts",
            "src//app.ts",
            "src/./app.ts",
        ] {
            assert_eq!(RelPath::parse(raw).unwrap().to_string(), "src/app.ts");
        }
    }

    #[test]
    fn la_carpeta_del_proyecto_se_puede_nombrar() {
        for raw in ["", ".", "./", "/", "  "] {
            assert!(RelPath::parse(raw).unwrap().is_root(), "{raw:?}");
        }
    }

    #[test]
    fn no_se_sube_de_carpeta() {
        for raw in ["..", "../x", "src/../../x", "src\\..\\x", "src/.."] {
            assert_eq!(problem(raw), NameProblem::Parent, "{raw}");
        }
        assert_eq!(problem("src/.../x"), NameProblem::Trailing);
    }

    #[test]
    fn no_vale_una_ruta_absoluta() {
        for raw in ["C:\\Windows\\win.ini", "c:/x", "/etc/passwd", "\\Windows"] {
            assert_eq!(problem(raw), NameProblem::Absolute, "{raw}");
        }
    }

    #[test]
    fn no_vale_una_unidad_sin_barra() {
        for raw in ["C:archivo.txt", "z:", "C:..\\x"] {
            assert_eq!(problem(raw), NameProblem::Drive, "{raw}");
        }
    }

    #[test]
    fn no_vale_una_ruta_de_red() {
        for raw in ["\\\\servidor\\x", "//servidor/x", "\\/servidor/x"] {
            assert_eq!(problem(raw), NameProblem::Network, "{raw}");
        }
    }

    #[test]
    fn no_valen_las_rutas_de_dispositivo() {
        for raw in [
            "\\\\?\\C:\\x",
            "\\\\.\\PhysicalDrive0",
            "//?/C:/x",
            "//./pipe/x",
            "\\??\\C:\\x",
        ] {
            assert_eq!(problem(raw), NameProblem::Device, "{raw}");
        }
    }

    #[test]
    fn no_valen_los_flujos_alternativos() {
        for raw in ["archivo.txt:x", "src/a.txt::$DATA", "src/a:b/c"] {
            assert_eq!(problem(raw), NameProblem::Stream, "{raw}");
        }
    }

    #[test]
    fn no_valen_los_nombres_reservados() {
        for raw in [
            "CON",
            "nul",
            "NUL.txt",
            "src/aux.c",
            "COM1",
            "com1.log",
            "LPT9",
            "COM¹",
            "CON .txt",
            "CONIN$",
        ] {
            assert_eq!(problem(raw), NameProblem::Reserved, "{raw}");
        }
        for raw in ["console.ts", "COM10", "comun.rs", "auxiliar.c", "nulo"] {
            assert!(RelPath::parse(raw).is_ok(), "{raw}");
        }
    }

    #[test]
    fn no_vale_acabar_en_punto_o_espacio() {
        for raw in [".env.", ".env ", "src./a.txt", "src /a.txt"] {
            assert_eq!(problem(raw), NameProblem::Trailing, "{raw}");
        }
    }

    #[test]
    fn no_valen_caracteres_que_windows_no_admite() {
        for raw in ["a*.ts", "a?.ts", "a|b", "a\u{0}b", "a\nb", "<x>"] {
            assert_eq!(problem(raw), NameProblem::Characters, "{raw:?}");
        }
    }

    #[test]
    fn una_ruta_desmedida_no_se_mira() {
        assert_eq!(problem(&"a/".repeat(600)), NameProblem::TooLong);
        assert_eq!(problem(&"a/".repeat(100)), NameProblem::TooLong);
        assert_eq!(problem(&"a".repeat(300)), NameProblem::TooLong);
    }
}
