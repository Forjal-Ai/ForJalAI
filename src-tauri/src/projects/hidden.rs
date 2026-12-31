//! Lo que no se enseña de entrada en un proyecto: lo delicado y lo que solo
//! ocupa (T8, fase 2a).
//!
//! Se decide por el nombre real del archivo, el que da Windows, y también por el
//! de cada carpeta que lo contiene. Aparte, una clave privada es un secreto se
//! llame como se llame el archivo ([`has_private_key`]).

use super::names::RelPath;

/// Carpetas enteras: control de versiones, credenciales, y dependencias o
/// resultados que se vuelven a generar.
const FOLDERS: [&str; 23] = [
    // Un entorno de Python, a veces.
    ".env",
    ".envs",
    ".git",
    ".hg",
    ".svn",
    ".ssh",
    ".aws",
    ".azure",
    ".gnupg",
    ".kube",
    ".docker",
    ".gcloud",
    ".password-store",
    "node_modules",
    "target",
    "dist",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".nuxt",
    ".terraform",
    ".gradle",
];

/// Las de [`FOLDERS`] que guardan credenciales: tampoco se abren como proyecto.
const SECRET_FOLDERS: [&str; 9] = [
    ".git",
    ".ssh",
    ".aws",
    ".azure",
    ".gnupg",
    ".kube",
    ".docker",
    ".gcloud",
    ".password-store",
];

/// Archivos por su nombre entero.
const FILES: [&str; 24] = [
    ".git",
    ".flaskenv",
    ".npmrc",
    ".yarnrc",
    ".yarnrc.yml",
    ".pypirc",
    ".netrc",
    "_netrc",
    ".git-credentials",
    ".pgpass",
    "pgpass.conf",
    ".my.cnf",
    ".htpasswd",
    ".dockercfg",
    ".dockerconfigjson",
    "kubeconfig",
    ".vault-token",
    ".s3cfg",
    ".boto",
    "wp-config.php",
    "terraform.tfstate",
    "service-account.json",
    "serviceaccount.json",
    "nuget.config",
];

/// Claves, certificados y almacenes de contraseñas.
const EXTENSIONS: [&str; 24] = [
    "env", "pem", "key", "p8", "p12", "pfx", "jks", "keystore", "ppk", "der", "crt", "cer", "csr",
    "p7b", "p7c", "asc", "gpg", "pgp", "kdb", "kdbx", "tfstate", "tfvars", "ovpn", "rdp",
];

/// Nombres que solo son credenciales en un archivo de datos: `secrets.json` sí,
/// `secrets.rs` no.
const CREDENTIALS: [&str; 9] = [
    "credentials",
    "credential",
    "secrets",
    "secret",
    "passwords",
    "password",
    "token",
    "apikeys",
    "api_keys",
];
const DATA: [&str; 13] = [
    "",
    "json",
    "json5",
    "yml",
    "yaml",
    "toml",
    "ini",
    "txt",
    "xml",
    "properties",
    "cfg",
    "conf",
    "csv",
];

/// Las que se reconocen también a mitad del nombre: `servidor.key.bak`,
/// `prod.tfvars.json`.
const MIDDLE: [&str; 13] = [
    "env", "pem", "key", "p8", "p12", "pfx", "ppk", "jks", "keystore", "kdb", "kdbx", "tfstate",
    "tfvars",
];
/// Lo que se añade a una copia: `.npmrc.old` sigue siendo `.npmrc`.
const COPIES: [&str; 8] = [
    "~", ".bak", ".old", ".orig", ".save", ".backup", ".copy", ".swp",
];
/// `env.production` sin el punto delante. `env.ts` es código.
const STAGES: [&str; 9] = [
    "production",
    "prod",
    "local",
    "development",
    "dev",
    "staging",
    "test",
    "example",
    "sample",
];

/// ¿Es un nombre de los que no se enseñan? `folder`: si es una carpeta.
fn hidden_name(name: &str, folder: bool) -> bool {
    let name = name.to_lowercase();
    if folder {
        return FOLDERS.contains(&name.as_str());
    }
    let mut name = name.as_str();
    while let Some(original) = COPIES.iter().find_map(|copy| name.strip_suffix(copy)) {
        name = original;
    }
    if FILES.contains(&name) || name.starts_with(".env") {
        return true;
    }
    // `.credentials.json` cuenta como `credentials.json`.
    let bare = name.strip_prefix('.').unwrap_or(name);
    let (stem, extension) = bare.rsplit_once('.').unwrap_or((bare, ""));
    EXTENSIONS.contains(&extension)
        || bare.split('.').skip(1).any(|part| MIDDLE.contains(&part))
        || stem == "kubeconfig"
        || stem == "env" && STAGES.contains(&extension)
        || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "id_xmss"]
            .iter()
            .any(|key| bare.starts_with(key))
        || (stem.starts_with("client_secret") || stem.starts_with("service-account"))
            && extension == "json"
        || (DATA.contains(&extension) && names_credentials(stem))
}

/// `secrets`, y también `secrets.production`, `credentials-prod` o `db_secrets`.
/// Con «password» o «token» no: así se llaman muchos textos de una interfaz.
fn names_credentials(stem: &str) -> bool {
    CREDENTIALS.contains(&stem)
        || stem
            .split(['.', '-', '_'])
            .any(|part| CREDENTIALS[..4].contains(&part))
}

/// ¿Está oculta esa ruta, por su nombre o por el de una carpeta que la contiene?
pub(crate) fn hidden_path(path: &RelPath, folder: bool) -> bool {
    let Some((last, above)) = path.parts().split_last() else {
        return false;
    };
    above.iter().any(|name| hidden_name(name, true))
        || hidden_name(last, folder)
        || !folder && is_data(last) && above.iter().any(|name| is_secrets(name))
}

/// `secrets/clave.txt`, como en Docker. El código que haya ahí sí se ve.
fn is_secrets(folder: &str) -> bool {
    matches!(folder.to_lowercase().as_str(), "secrets" | ".secrets")
}

fn is_data(name: &str) -> bool {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    DATA.contains(&extension.to_lowercase().as_str())
}

/// ¿Es una carpeta de credenciales, o está dentro de una?
pub(crate) fn secret_folder(name: &str) -> bool {
    SECRET_FOLDERS.contains(&name.to_lowercase().as_str())
}

/// Lo que se mira detrás del título de una clave, con su final y sin él.
const KEY_WINDOW: usize = 4_096;
const OPEN_KEY_WINDOW: usize = 400;

/// ¿Lleva dentro una clave privada? Tiene que haber clave detrás del título: el
/// código que solo busca ese título no es un secreto.
pub(crate) fn has_private_key(text: &str) -> bool {
    let after = |mark: &'static str| {
        text.match_indices(mark)
            .map(move |(at, _)| &text.as_bytes()[at + mark.len()..])
    };
    text.contains("PuTTY-User-Key-File-") && text.contains("Private-Lines:")
        || after("-----BEGIN ").any(pem_key)
        // Lo mismo en base64, como lo lleva un `kubeconfig`.
        || after("LS0tLS1CRUdJTi").any(|rest| names_private_key(&from_base64(rest)))
        || after("AGE-SECRET-KEY-1").any(|rest| key_letters(rest) >= 40)
        // Una clave en JSON (JWK): `d` es su parte privada.
        || text.contains("\"kty\"")
            && after("\"d\"").any(|rest| {
                let gap = rest.iter().take_while(|b| b" \t\r\n:\"".contains(b)).count();
                key_letters(&rest[gap..]) >= 40
            })
}

/// Cuántas letras de clave seguidas hay al principio, hasta donde hace falta.
fn key_letters(rest: &[u8]) -> usize {
    rest.iter()
        .take(64)
        .take_while(|b| b.is_ascii_alphanumeric() || b"-_".contains(b))
        .count()
}

fn names_private_key(text: &[u8]) -> bool {
    text.windows(11).any(|piece| piece == b"PRIVATE KEY")
}

/// Lo que sigue a «-----BEGIN »: ¿es el título de una clave, y hay clave? No
/// importa cómo esté escrita (comillas, «\n», comentarios…): se buscan trozos de
/// base64 que sumen más de lo que tendría un nombre largo.
fn pem_key(rest: &[u8]) -> bool {
    let dashes = |text: &[u8]| text.windows(5).position(|piece| piece == b"-----");
    let Some(title) = dashes(&rest[..rest.len().min(48)]) else {
        return false;
    };
    if !names_private_key(&rest[..title]) {
        return false;
    }
    let body = &rest[title + 5..];
    let body = match dashes(&body[..body.len().min(KEY_WINDOW)]) {
        Some(end) => &body[..end],
        None => &body[..body.len().min(OPEN_KEY_WINDOW)],
    };
    body.split(|b| !(b.is_ascii_alphanumeric() || b"+/=".contains(b)))
        .filter(|piece| {
            piece.len() >= 16
                && piece.iter().any(u8::is_ascii_uppercase)
                && piece.iter().any(u8::is_ascii_lowercase)
                && piece.iter().any(|b| !b.is_ascii_alphabetic())
        })
        .map(<[u8]>::len)
        .sum::<usize>()
        >= 40
}

/// Lo que dice el título de una clave en base64: «-----BEGIN» y lo que quepa
/// detrás. `rest` empieza a mitad de un grupo, con dos letras ya leídas («Ti»).
fn from_base64(rest: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for &letter in b"Ti".iter().chain(rest.iter().take(60)) {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => break,
        };
        bits = bits << 6 | u32::from(value);
        count += 1;
        if count == 4 {
            bytes.extend_from_slice(&bits.to_be_bytes()[1..]);
            (bits, count) = (0, 0);
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(path: &str) -> bool {
        hidden_path(&RelPath::parse(path).unwrap(), false)
    }

    #[test]
    fn lo_delicado_no_se_ensena() {
        for path in [
            ".env",
            ".ENV",
            ".env.local",
            ".env.production",
            "config/.env.example",
            "produccion.env",
            ".envrc",
            "clave.pem",
            "servidor.key",
            "servidor.key.bak",
            "certificado.crt",
            "almacen.pfx",
            "id_rsa",
            "id_ed25519.pub",
            ".npmrc",
            ".git-credentials",
            "credentials.json",
            ".credentials.json",
            "secrets.yaml",
            "client_secret_123.json",
            "claves.kdbx",
            "infra/terraform.tfstate",
            "terraform.tfstate.backup",
            ".env~",
            "credentials.json.bak",
            ".npmrc.old",
            "secrets.yaml.orig~",
            "prod.tfvars.json",
            "almacen.jks.1",
            "secrets.production.json",
            "credentials-prod.json",
            "db-secrets.yml",
            "kubeconfig.yaml",
            ".flaskenv",
            "env.production",
            ".yarnrc.yml",
        ] {
            assert!(hidden(path), "{path}");
        }
    }

    #[test]
    fn las_carpetas_ocultas_lo_son_enteras() {
        for path in [
            ".git/config",
            "node_modules/x/index.js",
            "paquetes/a/NODE_MODULES/b.js",
            "target/debug/x",
            "dist/index.html",
            ".ssh/known_hosts",
            ".env/lib/x.py",
            ".envs/.production/.postgres",
            "secrets/db_password.txt",
            "despliegue/.secrets/api",
        ] {
            assert!(hidden(path), "{path}");
        }
        let folder = RelPath::parse("src/node_modules").unwrap();
        assert!(hidden_path(&folder, true));
    }

    #[test]
    fn el_codigo_normal_se_ve() {
        for path in [
            "src/app.ts",
            "src/target.rs",
            "distancia/a.rs",
            "src/secrets.rs",
            "src/token.ts",
            "src/keyboard.js",
            "monkey.txt",
            "entorno.md",
            "environment.ts",
            "src/dist.ts",
            "estilos/tokens.json",
            "textos/es/auth.json",
            "package.json",
            ".gitignore",
            ".github/workflows/ci.yml",
            "src/env.ts",
            "env.d.ts",
            "src/secrets-panel.tsx",
            "textos/es/password-reset.json",
            "copia.bak",
            "secretaria.json",
            "src/secrets/panel.tsx",
        ] {
            assert!(!hidden(path), "{path}");
        }
    }

    #[test]
    fn una_clave_privada_se_reconoce_por_dentro() {
        let line = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj";
        for text in [
            format!("-----BEGIN PRIVATE KEY-----\n{line}\n-----END PRIVATE KEY-----"),
            format!(
                "x\r\n-----BEGIN RSA PRIVATE KEY-----\r\nProc-Type: 4,ENCRYPTED\r\n\r\n{line}\r\n"
            ),
            format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{line}"),
            format!("{{\"private_key\": \"-----BEGIN PRIVATE KEY-----\\n{line}\\n\"}}"),
            format!("const K = \"-----BEGIN EC PRIVATE KEY-----\" +\n  \"{line}\" +"),
            "PuTTY-User-Key-File-3: ssh-ed25519\nPrivate-Lines: 1\nAAAA".to_string(),
        ] {
            assert!(has_private_key(&text), "{text}");
        }
    }

    /// La misma clave, como se escribe de verdad en el código.
    #[test]
    fn una_clave_escrita_de_otra_forma_tambien_se_reconoce() {
        let line = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj";
        let (one, two) = line.split_at(32);
        let filler = "Comment: una cabecera cualquiera\n".repeat(20);
        for text in [
            format!("k = (b\"-----BEGIN PRIVATE KEY-----\\n\"\n     b\"{line}\\n\")"),
            format!("-----BEGIN PRIVATE KEY----- {line} -----END PRIVATE KEY-----"),
            format!("# -----BEGIN RSA PRIVATE KEY-----\n# {line}\n"),
            format!("// -----BEGIN RSA PRIVATE KEY-----\\\\n{line}\\\\n"),
            format!("-----BEGIN EC PRIVATE KEY-----\n{one}\n{two}\n"),
            format!(
                "-----BEGIN PGP PRIVATE KEY BLOCK-----\n{filler}\n{line}\n-----END PGP PRIVATE KEY BLOCK-----"
            ),
            // En base64, como en un kubeconfig, con las tres alineaciones.
            "client-key-data: LS0tLS1CRUdJTiBSU0EgUFJJVkFURSBLRVktLS0tLQpNSUlFcEFJQkFBS0NBUUVB"
                .to_string(),
            "age: AGE-SECRET-KEY-1QQPQYQSZGPQYQSZGPQYQSZGPQYQSZGPQYQSZGPQYQSZGPQYQSZQQ9QYZ"
                .to_string(),
            "{\"kty\":\"EC\",\"d\" : \"870MB6gfuTJ4HtUnUvYMyJpr5eUZNP4Bk43bVdj3eAE\"}".to_string(),
        ] {
            assert!(has_private_key(&text), "{text}");
        }
    }

    /// Un archivo hecho para que mirarlo no acabe nunca.
    #[test]
    fn buscar_claves_no_se_atasca() {
        let text = "-----BEGIN PRIVATE KEY-----".repeat(37_000);
        let since = std::time::Instant::now();
        assert!(!has_private_key(&text));
        assert!(!has_private_key(&"\"kty\" \"d\"".repeat(100_000)));
        assert!(!has_private_key(&"LS0tLS1CRUdJTi".repeat(70_000)));
        assert!(since.elapsed().as_secs() < 3, "{:?}", since.elapsed());
    }

    #[test]
    fn hablar_de_claves_no_es_tener_una() {
        let certificate = "certificate-authority-data: \
                           LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0tCk1JSUM1ekNDQWMrZ0F3SUJBZ0lCQURBTkJna3E=";
        let code = format!(
            "if (t.includes(\"-----BEGIN PRIVATE KEY-----\")) {{ return true; }}\n{}",
            "const unNombreBastanteLargo = otraFuncionTambienLarga(valor);\n".repeat(100)
        );
        for text in [
            certificate,
            &code,
            "pem.replace(\"-----BEGIN PRIVATE KEY-----\", \"\").replace(\"-----END PRIVATE KEY-----\", \"\")",
            "AGE-SECRET-KEY-1 es como empiezan las de age",
            "{ \"kty\": \"EC\", \"d\": \"parte privada\" }",
            "if (texto.includes(\"-----BEGIN PRIVATE KEY-----\")) return true;",
            "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAu1SU1LfVLPHCozMx",
            "-----BEGIN PRIVATE KEY-----\n(aquí va tu clave)\n-----END PRIVATE KEY-----",
        ] {
            assert!(!has_private_key(text), "{text}");
        }
    }
}
