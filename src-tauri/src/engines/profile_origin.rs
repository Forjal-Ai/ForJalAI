//! T6 (1d) — De quién es un perfil: de ForJalAI o externo.
//!
//! El almacén NO guarda quién creó un perfil y no se cambia su formato: se
//! deduce al listarlos, comparando las rutas que ya guarda (como texto; no
//! se toca el disco, así que una ruta que ya no existe se clasifica igual).
//!
//! - Basalt: de la app si el motor está en la carpeta de motores de la app Y
//!   el modelo en la de modelos de la app o en una carpeta recordada.
//! - Strata: de la app si su instalación está en la carpeta de motores de la
//!   app Y su run config en una de las carpetas donde Strata las guarda
//!   (ahí las escriben las descargas de ForJalAI).
//!
//! Sin poder resolver la carpeta de la app no se afirma que algo sea suyo:
//! externo.

use std::path::{Component, Path};

use serde::Serialize;

use super::model_folders::is_inside;

/// Procedencia de un perfil guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileOrigin {
    /// Motor y modelo que gestiona ForJalAI.
    App,
    /// Usa un motor o un archivo de modelo ajenos.
    External,
}

/// Perfil guardado con su procedencia: la forma que listan los comandos. El
/// sobre del almacén viaja intacto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListedProfile<P> {
    #[serde(flatten)]
    pub stored: P,
    pub origin: ProfileOrigin,
}

/// Carpetas propias con las que se compara.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnFolders {
    pub engines: Option<String>,
    /// La de modelos de la app y las recordadas por el usuario.
    pub models: Vec<String>,
    /// Donde Strata guarda las run configs de los modelos descargados.
    pub strata_configs: Vec<String>,
}

impl OwnFolders {
    /// Carpetas reales de la app. Un archivo de carpetas ilegible cuenta como
    /// «ninguna recordada» (quien lo declara es Modelos).
    pub(crate) fn resolve(
        app: &tauri::AppHandle,
        folders: &super::model_folders::ModelFoldersStore,
    ) -> Self {
        use tauri::Manager;
        let text = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
        let mut models: Vec<String> = app
            .path()
            .app_local_data_dir()
            .map(|base| text(base.join("models")))
            .into_iter()
            .collect();
        models.extend(folders.load().unwrap_or_default().folders);
        Self {
            engines: super::install::app_installation_root(app).map(text),
            models,
            strata_configs: super::strata_models::config_folders()
                .into_iter()
                .map(text)
                .collect(),
        }
    }

    fn own_engine(&self, path: &str) -> bool {
        self.engines
            .as_deref()
            .is_some_and(|root| contained(path, root))
    }

    pub fn basalt(&self, exe_path: &str, model_path: &str) -> ProfileOrigin {
        origin(
            self.own_engine(exe_path) && self.models.iter().any(|root| contained(model_path, root)),
        )
    }

    pub fn strata(&self, install_root: &str, run_config: &str) -> ProfileOrigin {
        origin(
            self.own_engine(install_root)
                && self
                    .strata_configs
                    .iter()
                    .any(|root| contained(run_config, root)),
        )
    }
}

fn origin(own: bool) -> ProfileOrigin {
    if own {
        ProfileOrigin::App
    } else {
        ProfileOrigin::External
    }
}

/// Dentro de la carpeta, sin segmentos `..` que la saquen de ella.
pub(crate) fn contained(path: &str, root: &str) -> bool {
    is_inside(path, root)
        && !Path::new(path)
            .components()
            .any(|component| component == Component::ParentDir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own() -> OwnFolders {
        OwnFolders {
            engines: Some("C:\\app\\engines".to_string()),
            models: vec!["C:\\app\\models".to_string(), "D:\\mis modelos".to_string()],
            strata_configs: vec!["C:\\datos\\Strata\\install".to_string()],
        }
    }

    const STRATA_CONFIG: &str = "C:\\datos\\Strata\\install\\strata-a.json";
    const APP_EXE: &str = "C:\\app\\engines\\basalt\\0.7.2\\bin\\basalt.exe";

    #[test]
    fn basalt_es_de_la_app_solo_si_lo_son_el_motor_y_el_modelo() {
        let cases = [
            (
                APP_EXE,
                "C:\\app\\models\\basalt\\a.basalt",
                ProfileOrigin::App,
            ),
            // Carpeta recordada, sin distinguir mayúsculas ni separador.
            (APP_EXE, "d:/Mis Modelos/b.basalt", ProfileOrigin::App),
            (APP_EXE, "E:\\suelto\\c.basalt", ProfileOrigin::External),
            // Carpeta con el mismo principio, pero otra.
            (
                APP_EXE,
                "D:\\mis modelos 2\\c.basalt",
                ProfileOrigin::External,
            ),
            (
                "E:\\basalt\\bin\\basalt.exe",
                "C:\\app\\models\\basalt\\a.basalt",
                ProfileOrigin::External,
            ),
            // Sale de la carpeta de la app por un `..`.
            (
                "C:\\app\\engines\\..\\otro\\basalt.exe",
                "C:\\app\\models\\a.basalt",
                ProfileOrigin::External,
            ),
        ];
        for (exe, model, expected) in cases {
            assert_eq!(own().basalt(exe, model), expected, "{exe} + {model}");
        }
    }

    #[test]
    fn strata_es_de_la_app_solo_si_lo_son_la_instalacion_y_la_run_config() {
        let engine = "C:\\app\\engines\\strata\\0.2.29";
        for (root, config, expected) in [
            (engine, STRATA_CONFIG, ProfileOrigin::App),
            (engine, "E:\\suelto\\strata-a.json", ProfileOrigin::External),
            ("D:\\strata", STRATA_CONFIG, ProfileOrigin::External),
        ] {
            assert_eq!(own().strata(root, config), expected, "{root} + {config}");
        }
    }

    #[test]
    fn sin_carpeta_de_la_app_nada_se_afirma_como_suyo() {
        let unknown = OwnFolders::default();
        assert_eq!(
            unknown.basalt(APP_EXE, "C:\\app\\models\\a.basalt"),
            ProfileOrigin::External
        );
        assert_eq!(
            unknown.strata("C:\\app\\engines\\strata\\0.2.29", STRATA_CONFIG),
            ProfileOrigin::External
        );
    }

    /// Contrato de las dos listas: el sobre de siempre más `origin`. Lo lee
    /// `profileOrigin.golden.test.ts`.
    #[test]
    fn golden_perfiles_listados() {
        use crate::engines::store::StoredProfile;
        use crate::engines::strata_service::{StoredStrataProfile, StrataProfile};
        let basalt: StoredProfile = serde_json::from_value(serde_json::json!({
            "schemaVersion": 1,
            "createdAtMs": 1,
            "updatedAtMs": 2,
            "profile": {
                "id": "perfil", "name": "Perfil",
                "exePath": APP_EXE, "modelPath": "E:\\suelto\\c.basalt",
                "port": 8_099, "maxContext": 32_768,
                "gpu": { "kind": "auto" },
                "peerReserveMib": 0, "kv": "int8", "kvResident": 0,
                "expertCache": { "mode": "auto" }, "vramReserveMib": 0, "ramReserveMib": 0,
                "residentExperts": false, "parallel": 1, "slotFullContext": false,
            },
        }))
        .expect("sobre válido");
        let strata = StoredStrataProfile {
            schema_version: 1,
            created_at_ms: 1,
            updated_at_ms: 2,
            profile: StrataProfile {
                id: "strata-1".to_string(),
                name: "Strata".to_string(),
                install_root: "C:\\app\\engines\\strata\\0.2.29".to_string(),
                run_config: STRATA_CONFIG.to_string(),
                family: "qwen36".to_string(),
                model: "UD-Q4_K_XL".to_string(),
                context_tokens: 32_768,
                port: 8_100,
                tuning: Default::default(),
            },
        };
        crate::engines::golden::assert_golden(
            "profiles_list",
            &serde_json::json!({
                "basalt": [ListedProfile {
                    origin: own().basalt(
                        &basalt.profile.exe_path.to_string_lossy(),
                        &basalt.profile.model_path.to_string_lossy(),
                    ),
                    stored: basalt,
                }],
                "strata": [ListedProfile {
                    origin: own()
                        .strata(&strata.profile.install_root, &strata.profile.run_config),
                    stored: strata,
                }],
            }),
        );
    }
}
