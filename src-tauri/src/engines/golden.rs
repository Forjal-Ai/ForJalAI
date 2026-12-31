//! Golden files de los contratos IPC (T1.5A, corrección).
//!
//! # Qué es
//!
//! Las pruebas de los módulos de motores serializan la respuesta REAL que
//! consume la interfaz (la misma serialización que produce el comando IPC)
//! y la contrastan contra el golden file del contrato
//! (`src/lib/__tests__/fixtures/<nombre>.golden.json`). La regresión
//! TypeScript lee ese MISMO golden y valida la aceptación del JSON realmente
//! serializado con las guardas TS —no un fixture escrito a mano—.
//!
//! # Modo de comparación (no de generación)
//!
//! El golden es el CONTRATO público: la prueba COMPARA y FALLA si la
//! serialización real difiere del golden, con un mensaje que dice cómo
//! regenerarlo. La regeneración SOLO ocurre con la variable de entorno
//! `LAWA_UPDATE_GOLDEN=1` (acto deliberado: cambiar el contrato exige
//! conciencia). Antes (T1.5A inicial) la prueba refrescaba el golden en cada
//! ejecución —eso no es una regresión—; desde la corrección se compara.
//!
//! Solo se usa en pruebas (`#[cfg(test)]` en la declaración del módulo).

use std::path::{Path, PathBuf};

/// Regenera el golden si `LAWA_UPDATE_GOLDEN=1`; si no, COMPARA y falla.
///
/// `actual` se serializa DIRECTAMENTE (orden de declaración de los campos
/// para structs; los `serde_json::Value` ya serializados conservan su orden
/// interno): la comparación es byte a byte contra el golden.
pub fn assert_golden<T: serde::Serialize>(contract_name: &str, actual: &T) {
    assert_golden_replacing(contract_name, actual, &[]);
}

/// Como [`assert_golden`], para salidas reales con datos que cambian en cada
/// ejecución o en cada equipo (carpeta temporal, puerto libre, mensaje del
/// sistema operativo): cada `(real, ficticio)` se sustituye en el JSON ya
/// serializado. Un dato real que no aparece es un fallo: la sustitución
/// sobra o la salida dejó de llevarlo.
pub fn assert_golden_replacing<T: serde::Serialize>(
    contract_name: &str,
    actual: &T,
    replacements: &[(&str, &str)],
) {
    let fixtures_dir = fixtures_dir();
    let golden_path = fixtures_dir.join(format!("{contract_name}.golden.json"));
    let mut expected = format!(
        "{}\n",
        serde_json::to_string_pretty(actual).expect("serialización determinista del golden")
    );
    for (real, fictitious) in replacements {
        let real = json_fragment(real);
        assert!(
            expected.contains(&real),
            "el golden «{contract_name}» no lleva el dato que se quería sustituir: {real}"
        );
        expected = expected.replace(&real, &json_fragment(fictitious));
    }
    if golden_update_requested() {
        std::fs::create_dir_all(&fixtures_dir).expect("crear el directorio de fixtures");
        std::fs::write(&golden_path, &expected).expect("escribir el golden file del contrato IPC");
        // Regenerado deliberadamente (LAWA_UPDATE_GOLDEN=1): el contrato
        // cambió a propósito. La ejecución siguiente compara contra lo nuevo.
        return;
    }
    match std::fs::read_to_string(&golden_path) {
        Ok(current) => assert_eq!(
            current,
            expected,
            "el golden del contrato «{contract_name}» DIFIERE de la serialización \
             REAL de Rust ({}).\n\
             El contrato IPC público cambió (o cambió esta prueba). Si el cambio \
             es DELIBERADO, regenera el golden con LAWA_UPDATE_GOLDEN=1 y vuelve \
             a ejecutar las pruebas: PowerShell: `$env:LAWA_UPDATE_GOLDEN=1; \
             cargo test --lib` · cmd: `set LAWA_UPDATE_GOLDEN=1 && cargo test \
             --lib`. Si el cambio NO es deliberado, corrige el código: el golden \
             es el contrato que consume la interfaz (nunca se regenera para \
             tapar un fallo).",
            golden_path.display()
        ),
        Err(_) => panic!(
            "falta el golden del contrato «{contract_name}» ({}).\n\
             Regenera con LAWA_UPDATE_GOLDEN=1 y vuelve a ejecutar las pruebas: \
             PowerShell: `$env:LAWA_UPDATE_GOLDEN=1; cargo test --lib` · cmd: \
             `set LAWA_UPDATE_GOLDEN=1 && cargo test --lib`",
            golden_path.display()
        ),
    }
}

/// Un texto tal como aparece dentro de una cadena JSON (con sus escapes).
fn json_fragment(text: &str) -> String {
    let quoted = serde_json::to_string(text).expect("una cadena siempre se serializa");
    quoted[1..quoted.len() - 1].to_string()
}

/// ¿Se pidió la regeneración deliberada (`LAWA_UPDATE_GOLDEN=1`)?
fn golden_update_requested() -> bool {
    std::env::var("LAWA_UPDATE_GOLDEN")
        .map(|value| value == "1")
        .unwrap_or(false)
}

/// Directorio de fixtures del frontend (los goldens viven junto a las
/// pruebas TS que los leen).
fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src")
        .join("lib")
        .join("__tests__")
        .join("fixtures")
}
