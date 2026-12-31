fn main() {
    // T0.I3.3-B — Separación efectiva de la compilación experimental.
    //
    // La ventana de producción se declara en `tauri.conf.json`
    // (`app.windows`) y Tauri la crea automáticamente ANTES del hook `setup`
    // del usuario (verificado en tauri 2.12.7 `src/app.rs::setup`: el bucle
    // `for window_config in app.config().app.windows.iter().filter(|w| w.create)`
    // precede a `(setup)(app)`). En la compilación experimental
    // (feature `experimental-ipc`) la única ventana autorizada es la que
    // Rust crea programáticamente (`experimental`), así que la ventana de
    // producción NO debe crearse.
    //
    // Resolución sin ampliar permisos, sin tocar CSP y sin modificar
    // `tauri.conf.json` (la compilación normal queda intacta): se aplica el
    // mecanismo de configuración que la propia pila Tauri ya soporta —
    // `TAURI_CONFIG` (JSON Merge Patch RFC 7396)— por las dos vías que lo
    // leen (verificado en el código de la pila instalada):
    //
    // - `tauri-build` (este script): `tauri_build::try_build` hace
    //   `json_patch::merge(&mut config, TAURI_CONFIG)` (tauri-build 2.7.6
    //   `src/lib.rs`). Por eso se fija la variable en EL proceso del build
    //   script antes de llamar a `tauri_build::build()`. `std::env::set_var`
    //   es `unsafe` en la edición 2024 (misma práctica que la pila: tauri-build
    //   2.7.6 `src/lib.rs` hace `unsafe { env::set_var(...) }` para
    //   `TAURI_ENV_TARGET_TRIPLE`); aquí es seguro: el build script corre
    //   aislado y no hay hilos en este punto.
    // - `tauri::generate_context!` (codegen en la compilación del crate):
    //   `tauri_codegen::get_config` también fusiona `TAURI_CONFIG`
    //   (tauri-codegen 2.7.6 `src/lib.rs`), y la lectura la hace el proceso
    //   de rustc: por eso se emite además `cargo:rustc-env=TAURI_CONFIG`, que
    //   cargo aplica al entorno del compilador (tauri-build usa el mismo
    //   mecanismo para `TAURI_ENV_TARGET_TRIPLE`).
    //
    // El parche vacía `app.windows`: con la feature activada no existe
    // ninguna ventana de configuración que crear (ni la de producción). Sin
    // la feature, este bloque no se ejecuta y `tauri.conf.json` se usa tal
    // cual: compilación normal INTACTA.
    //
    // Fail-closed ante `TAURI_CONFIG` externo: si algo ya fijó esa variable
    // (p. ej. `tauri dev/build --config`), esta compilación no la descarta en
    // silencio (perdería la configuración ajena) ni la ignora (crearía la
    // ventana de producción, rompiendo el aislamiento): aborta con un mensaje
    // explícito. La ruta experimental documentada no usa `--config`.
    if std::env::var_os("CARGO_FEATURE_EXPERIMENTAL_IPC").is_some() {
        if std::env::var_os("TAURI_CONFIG").is_some() {
            panic!(
                "TAURI_CONFIG ya está definido y la feature `experimental-ipc` necesita \
                 controlar la configuración de ventanas (no crear la ventana de producción). \
                 Ejecute la compilación experimental sin `--config` ni TAURI_CONFIG externo: \
                 `npm.cmd run tauri -- dev --features experimental-ipc`."
            );
        }
        const EXPERIMENTAL_WINDOWS_PATCH: &str = r#"{"app":{"windows":[]}}"#;
        // Safety: build script aislado de cargo, sin hilos creados aún; el
        // valor es una constante analizable. Misma práctica que tauri-build.
        unsafe {
            std::env::set_var("TAURI_CONFIG", EXPERIMENTAL_WINDOWS_PATCH);
        }
        println!("cargo:rustc-env=TAURI_CONFIG={EXPERIMENTAL_WINDOWS_PATCH}");
    }

    tauri_build::build()
}
