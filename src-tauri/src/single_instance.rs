//! Una sola ventana de ForJalAI (decisión 142).
//!
//! Dos a la vez comparten la carpeta de datos, y cada una, al abrirse, limpia
//! los restos de instalaciones: si la otra está instalando algo, le borra lo que
//! lleva. Por eso la segunda le pide a la primera que enseñe su ventana y se
//! cierra sin haber tocado nada.
//!
//! La señal es un mutex de Windows con el identificador de la app. No deja
//! archivos, y el sistema lo suelta cuando el proceso acaba, aunque se cierre a
//! la fuerza.

/// Ya hay otra abierta, y se le ha pedido que se enseñe.
#[derive(Debug, PartialEq, Eq)]
pub struct AlreadyOpen;

#[cfg(windows)]
pub use windows::claim;

#[cfg(windows)]
mod windows {
    use super::AlreadyOpen;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_ABANDONED,
        WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    /// Lo que se espera a la otra antes de darse por la segunda: quien cierra
    /// ForJalAI y lo abre enseguida no tiene que quedarse sin ninguna.
    const CLOSING: Duration = Duration::from_secs(3);

    /// La única abierta. Lo es mientras siga vivo el hilo que la pidió.
    pub struct Only {
        _mutex: OwnedHandle,
        /// Lo enciende la que se abra después.
        called: OwnedHandle,
    }

    impl Only {
        /// Llama a `show` cada vez que se abra otra. Es un hilo dormido: hasta
        /// entonces no gasta nada.
        pub fn on_call(self, show: impl Fn() + Send + 'static) {
            // Sin hilo, ForJalAI funciona igual: solo no se pone delante.
            let _ = std::thread::Builder::new()
                .name("una-sola-ventana".to_string())
                .spawn(move || {
                    // Entera: usar solo `called` soltaría aquí el mutex.
                    let only = self;
                    while wait(&only.called, INFINITE) {
                        show();
                    }
                });
        }
    }

    /// Pide ser la única con ese identificador. `Ok(None)` = Windows no deja
    /// comprobarlo, y se abre como siempre.
    pub fn claim(identifier: &str) -> Result<Option<Only>, AlreadyOpen> {
        claim_within(identifier, CLOSING)
    }

    fn claim_within(identifier: &str, closing: Duration) -> Result<Option<Only>, AlreadyOpen> {
        // El aviso, antes que el mutex: así nunca hay una primera sin él.
        let name = wide(&format!(r"Local\{identifier}.enseñar"));
        // SAFETY: nombre terminado en nulo; sin atributos de seguridad propios.
        let Some(called) = own(unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) })
        else {
            return unavailable();
        };
        let name = wide(&format!(r"Local\{identifier}.abierto"));
        // SAFETY: como arriba. El código se lee antes de llamar a nada más.
        let (mutex, code) = unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            (mutex, GetLastError())
        };
        let Some(mutex) = own(mutex) else {
            return unavailable();
        };
        if code == ERROR_ALREADY_EXISTS {
            // SAFETY: el aviso es nuestro y está vivo. Windows solo deja ponerse
            // delante a quien se lo cede el programa que acaba de abrir el usuario.
            unsafe {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(raw(&called));
            }
            let limit = u32::try_from(closing.as_millis()).unwrap_or(INFINITE);
            if !wait(&mutex, limit) {
                return Err(AlreadyOpen);
            }
        }
        Ok(Some(Only {
            _mutex: mutex,
            called,
        }))
    }

    /// Un ForJalAI abierto como administrador no deja ni mirar su señal: existe.
    fn unavailable() -> Result<Option<Only>, AlreadyOpen> {
        // SAFETY: solo lee el último código de este hilo.
        if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
            return Err(AlreadyOpen);
        }
        Ok(None)
    }

    fn wait(handle: &OwnedHandle, limit_ms: u32) -> bool {
        // SAFETY: el identificador está vivo durante la llamada.
        let answer = unsafe { WaitForSingleObject(raw(handle), limit_ms) };
        // Abandonado: el proceso que lo tenía ya no existe.
        answer == WAIT_OBJECT_0 || answer == WAIT_ABANDONED
    }

    fn own(handle: HANDLE) -> Option<OwnedHandle> {
        // SAFETY: recién creado por esta función y sin otro dueño.
        (!handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    fn raw(handle: &OwnedHandle) -> HANDLE {
        handle.as_raw_handle()
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::mpsc;
        use std::time::Instant;

        /// Un nombre por prueba y por proceso: nunca el de ForJalAI.
        fn name(tag: &str) -> String {
            format!("prueba.{tag}.{}", std::process::id())
        }

        const SOON: Duration = Duration::from_millis(50);

        /// El mutex es del hilo: cada «ForJalAI» de estas pruebas es uno.
        fn other(name: &str, closing: Duration) -> Result<bool, AlreadyOpen> {
            let name = name.to_string();
            std::thread::spawn(move || claim_within(&name, closing).map(|only| only.is_some()))
                .join()
                .expect("la otra")
        }

        #[test]
        fn la_segunda_se_retira_y_la_primera_se_entera() {
            let name = name("segunda");
            let first = claim_within(&name, SOON).expect("sola").expect("con señal");
            assert!(!wait(&first.called, 0), "nadie ha llamado todavía");
            assert_eq!(other(&name, SOON), Err(AlreadyOpen));

            let (tell, told) = mpsc::channel();
            first.on_call(move || tell.send(()).expect("avisar"));
            let limit = Duration::from_secs(5);
            told.recv_timeout(limit).expect("la llamada de antes");
            // Y cada vez, no solo la primera.
            assert_eq!(other(&name, SOON), Err(AlreadyOpen));
            told.recv_timeout(limit).expect("otra vez");
        }

        #[test]
        fn si_la_primera_se_esta_cerrando_se_queda_la_segunda() {
            let name = name("cerrando");
            let (ready, open) = mpsc::channel();
            let closing = std::thread::spawn({
                let name = name.clone();
                move || {
                    let only = claim_within(&name, SOON).expect("sola");
                    ready.send(()).expect("avisar");
                    std::thread::sleep(Duration::from_millis(150));
                    // Acaba sin soltarlo, como un proceso que se cierra.
                    std::mem::forget(only);
                }
            });
            open.recv().expect("abierta");
            let start = Instant::now();
            let second = claim_within(&name, Duration::from_secs(20)).expect("se queda");
            assert!(second.is_some());
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "sin agotar la espera"
            );
            closing.join().expect("cerrada");
        }

        #[test]
        fn cada_aplicacion_tiene_la_suya() {
            let _first = claim_within(&name("una"), SOON).expect("sola");
            assert_eq!(other(&name("otra"), SOON), Ok(true));
        }
    }
}

#[cfg(not(windows))]
pub struct Only;

#[cfg(not(windows))]
impl Only {
    pub fn on_call(self, _show: impl Fn() + Send + 'static) {}
}

/// ForJalAI es para Windows: en otro sistema se abre como siempre.
#[cfg(not(windows))]
pub fn claim(_identifier: &str) -> Result<Option<Only>, AlreadyOpen> {
    Ok(None)
}
