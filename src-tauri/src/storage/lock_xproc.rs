//! Auxiliar de pruebas de la exclusividad entre procesos (Fase 2.1E.3B.6.4-D).
//!
//! El ejecutable auxiliar es el propio binario de pruebas re-ejecutándose en
//! modo ignorado: inocuo, aislado y sin dependencias. Nunca se lanza un motor
//! ni se usa la base real de la aplicación: solo rutas que la prueba que
//! lanzó creó en su directorio temporal.
//!
//! Hace falta un PROCESO de verdad por dos motivos. Primero, el escenario que
//! importa son dos instancias **separadas** de la aplicación, que es lo que `T0`
//! expone; un segundo objeto en este mismo proceso sería otro caso. Segundo, y
//! decisivo: la liberación automática al morir el dueño no puede observarse
//! desde dentro —si el dueño fuera este proceso, su handle seguiría vivo—. Aquí
//! solo se terminan procesos lanzados por esta propia prueba, en rutas temporales.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::lock::StoreLock;
use super::store::ConversationStore;
use crate::storage::types::{NewConversation, StorageError};

/// Ruta completa del test auxiliar tal como la ve libtest.
const AUXILIAR: &str = "storage::lock_xproc::auxiliar";

/// Modos del auxiliar (prefijo `z` para que nunca coincidan con un nombre de
/// test al filtrar con `--exact`).
/// Toma solo la exclusividad del sistema operativo sobre la base (no abre
/// SQLite): ejercita el mecanismo puro.
pub(crate) const MODO_BLOQUEO: &str = "zbloqueo";
/// Abre la base de verdad (`ConversationStore::open`), escribe una
/// conversación y se la queda abierta: una segunda instancia tal y como
/// existiría en la realidad.
pub(crate) const MODO_TIENDA: &str = "zstore";

/// Contenido de la marca cuando el auxiliar logró lo que se le pidió.
const MARCA_OK: &str = "ok";

/// Tope duro de vida del auxiliar: ni un bug del propio auxiliar ni un
/// supervisor muerto pueden dejar un proceso sosteniendo la exclusividad más
/// allá de este plazo.
const VIDA_AUXILIAR: Duration = Duration::from_secs(25);

/// Tope de espera al veredicto del auxiliar (arranque del proceso incluido).
const ESPERA_MARCA: Duration = Duration::from_secs(15);

static MARCA_CONTADOR: AtomicUsize = AtomicUsize::new(0);

// ───────────────────────── El auxiliar ─────────────────────────

/// Test auxiliar: toma la exclusividad que se le pida sobre la base indicada,
/// publica el veredicto y espera a que lo terminen. Sin él las pruebas de
/// exclusividad entre procesos no podrían existir.
#[test]
#[ignore = "auxiliar de las pruebas de exclusividad entre procesos"]
fn auxiliar() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(posicion) = args
        .iter()
        .position(|arg| arg == MODO_BLOQUEO || arg == MODO_TIENDA)
    else {
        std::process::exit(2);
    };
    let Some(vista) = args.get(posicion + 1..posicion + 3) else {
        std::process::exit(2);
    };
    let (db, marca) = (Path::new(&vista[0]), Path::new(&vista[1]));
    if args[posicion] == MODO_BLOQUEO {
        sostener_bloqueo(db, marca);
    } else {
        sostener_tienda(db, marca);
    }
}

/// Toma solo la exclusividad del sistema operativo (no abre SQLite) y se
/// queda con ella.
fn sostener_bloqueo(db: &Path, marca: &Path) {
    match StoreLock::acquire(db) {
        Ok(bloqueo) => sostener_vivo(&bloqueo, marca),
        Err(error) => publicar_fallo(marca, &error),
    }
}

/// Abre la base como lo haría otra instancia de la aplicación y escribe datos
/// verdaderos (con commit), de modo que lo que la segunda instancia ve es una
/// base realmente en uso, no un bloqueo artificial.
fn sostener_tienda(db: &Path, marca: &Path) {
    let abierto = ConversationStore::open(db).and_then(|store| {
        store.create_conversation(NewConversation {
            id: "conv-auxiliar".to_string(),
            title: "Escrita por la otra instancia".to_string(),
            system_prompt: None,
            profile_id: None,
            model_id: None,
            created_at_ms: 1,
            updated_at_ms: 1,
        })?;
        Ok(store)
    });
    match abierto {
        Ok(store) => sostener_vivo(&store, marca),
        Err(error) => publicar_fallo(marca, &error),
    }
}

/// Publica «ok» y mantiene vivo al proceso —y a su exclusividad— hasta que lo
/// terminen. El `guard` se conserva vivo de forma explícita: si cayera fuera de
/// alcance, el sistema liberaría la exclusividad y el auxiliar habría afirmado
/// algo falso.
fn sostener_vivo<T>(guard: &T, marca: &Path) {
    if std::fs::write(marca, MARCA_OK).is_err() {
        std::process::exit(3);
    }
    std::hint::black_box(guard);
    std::thread::sleep(VIDA_AUXILIAR);
    std::process::exit(0);
}

/// Veredicto negativo: se publica el código del dominio (nunca rutas) y el
/// auxiliar se marcha sin sostener nada.
fn publicar_fallo(marca: &Path, error: &StorageError) {
    let _ = std::fs::write(marca, format!("error:{}", error.code()));
    std::process::exit(0);
}

// ─────────────────────── El supervisor (prueba) ───────────────────────

/// Segunda instancia en pruebas: un proceso real que sostiene la exclusividad
/// sobre una base hasta que se lo termina.
pub(crate) struct Auxiliar {
    child: std::process::Child,
    /// Archivo de veredicto: el auxiliar escribe aquí solo DESPUÉS de lograr
    /// (o descartar) la exclusividad, así que el supervisor nunca pregunta
    /// antes de tiempo ni confunde «todavía no» con «no».
    marca: PathBuf,
    /// Base sobre la que actúa, solo para los mensajes de fallo.
    db: PathBuf,
}

impl Auxiliar {
    /// Lanza al auxiliar pidiéndole que tome la exclusividad sobre `db`, y no
    /// devuelve hasta que el auxiliar lo confirma explícitamente. Si el
    /// auxiliar no lo consigue, la prueba falla: un auxiliar mudo no prueba
    /// nada.
    pub(crate) fn lanzar(modo: &str, db: &Path) -> Self {
        Self::lanzar_en(modo, db, AUXILIAR)
    }

    /// Variante para auxiliares de OTRO módulo (mismo mecanismo: el propio
    /// binario de pruebas re-ejecutándose en modo ignorado): `auxiliar` es la
    /// ruta completa del test auxiliar tal como la ve libtest. La prueba que
    /// la use debe pasar su propio test ignorado, nunca el de este módulo.
    pub(crate) fn lanzar_en(modo: &str, db: &Path, auxiliar: &str) -> Self {
        let n = MARCA_CONTADOR.fetch_add(1, Ordering::Relaxed);
        let marca = db.with_extension(format!("lock-marca-{n}"));
        let child = Command::new(std::env::current_exe().expect("current_exe"))
            .args(["--ignored", "--exact", auxiliar, modo])
            .arg(db)
            .arg(&marca)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("el auxiliar de pruebas no pudo lanzarse");
        let mut auxiliar_inst = Self {
            child,
            marca,
            db: db.to_path_buf(),
        };
        auxiliar_inst.esperar_veredicto();
        auxiliar_inst
    }

    /// Termina al auxiliar de forma abrupta (`TerminateProcess`): el mismo
    /// desenlace que una caída o un cierre forzoso. La exclusividad debe
    /// liberarla el sistema operativo, no nosotros.
    pub(crate) fn matar(&mut self) -> std::io::Result<std::process::ExitStatus> {
        self.child.kill()?;
        self.child.wait()
    }

    /// Espera, con tope duro, el veredicto del auxiliar.
    fn esperar_veredicto(&mut self) {
        let inicio = Instant::now();
        loop {
            if let Ok(texto) = std::fs::read_to_string(&self.marca) {
                if !texto.is_empty() {
                    assert_eq!(
                        texto,
                        MARCA_OK,
                        "el auxiliar rechazó la exclusividad sobre {}: {texto}",
                        self.db.display()
                    );
                    return;
                }
            }
            if inicio.elapsed() >= ESPERA_MARCA {
                let estado = self.child.try_wait().ok().flatten();
                panic!(
                    "el auxiliar no confirmó la exclusividad en {ESPERA_MARCA:?} \
                     (estado del proceso: {estado:?})"
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Auxiliar {
    /// Ningún auxiliar puede quedar vivo, ni siquiera si la prueba entró en
    /// pánico: un proceso ajeno sosteniendo la exclusividad envenenaría las
    /// pruebas siguientes y los directorios temporales. Solo se termina al
    /// auxiliar lanzado por esta propia prueba.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.marca);
    }
}
