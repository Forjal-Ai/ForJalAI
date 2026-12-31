//! Sonda de disponibilidad **síncrona** para el supervisor (Fases 2.1E.2B y
//! 2.1E.2B.1).
//!
//! El hilo vigilante del supervisor consulta sondas de forma bloqueante y
//! acotada; el cliente HTTP asíncrono de [`super::http`] no puede usarse allí
//! (no hay runtime tokio en el proceso de la app en esta capa). Este módulo
//! implementa la mínima petición GET por `std::net::TcpStream` que necesita
//! la sonda, con las mismas garantías de seguridad que la capa HTTP:
//! - solo `127.0.0.1` (la dirección se construye aquí, nunca se acepta del
//!   exterior);
//! - tiempos de espera acotados por construcción (conexión y lectura);
//! - tamaño máximo de respuesta;
//! - sin redirecciones, sin TLS, sin salida a ninguna otra dirección.
//!
//! La sonda no se limita a «algo contesta en el puerto»: esa es justo la
//! trampa que la fase prohíbe. Verifica dos hechos **vinculados a la
//! ejecución gestionada**:
//! 1. el socket en escucha sobre el puerto lo posee un proceso miembro del
//!    Job Object de la ejecución (el proceso principal **o cualquiera de sus
//!    descendientes**, consultedado con `IsProcessInJob` vía
//!    [`crate::processes::JobHandle`]). Esto es esencial: Basalt 0.5.7 no
//!    atiende HTTP él mismo, sino que delega el bind en un proceso hijo
//!    Python; exigir el PID directo produce falsos negativos que se
//!    diagnostican erróneamente como «puerto en uso» (defecto corregido en
//!    2.1E.2B.1). Nunca se confía en el PID a secas, ni en el nombre del
//!    proceso, ni en el `ParentProcessId`;
//! 2. `/health` responde `200` con `service == "basalt"`.
//!
//! Y revalida la titularidad **después** de la comprobación HTTP: si el
//! dueño del socket cambia entre medias (p. ej. un ocupante externo toma el
//! puerto justo al contestar `/health`), el sondeo se descarta.
//!
//! Así, una API externa que responda correctamente en el puerto (p. ej. el
//! Basalt de desarrollo en 8081) nunca lleva a `Ready` a una ejecución
//! gestionada: su proceso no es miembro del job de la ejecución.
//!
//! Todo fallo se resuelve en **fail-closed** (nunca afirman disponibilidad):
//! - la tabla TCP puede leer socket IPv4 y solo PIDs del usuario actual: un
//!   ocupante IPv6/dual-stack u otro usuario es invisible al preflight, pero
//!   aquí la verificación (titularidad + identidad + revalidación) sigue sin
//!   dejar pasar la disponibilidad si no es nuestra;
//! - si `OpenProcess` sobre el dueño del socket falla por permisos (proceso
//!   de otro usuario) o por cualquier error de la API de jobs, la pertenencia
//!   no puede afirmarse: el sondeo devuelve `false`;
//! - si el proceso gestionado desaparece durante la verificación, su
//!   pertenencia deja de poder demostrarse: `false` (y el vigilante caducará
//!   o detectará la muerte por su cuenta).
//! - Reutilización de PID: el PID gestionado no puede ser reciclado mientras
//!   el supervisor mantenga viva la handle del proceso (`OwnedProcess`), que
//!   es justo cuando se consulta la sonda; tras cerrarse el ciclo ya no se
//!   consulta. No existe ventana práctica de colisión.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::processes::{JobHandle, ReadinessProbe};

/// Tiempo máximo de conexión TCP de la sonda. Corto: la sonda se repite cada
/// `poll_interval` y no debe encadenar esperas largas.
pub const PROBE_CONNECT_TIMEOUT: Duration = Duration::from_millis(750);
/// Tiempo máximo de lectura de la respuesta de la sonda.
pub const PROBE_READ_TIMEOUT: Duration = Duration::from_millis(1_500);
/// Tamaño máximo de respuesta admitida por la sonda (64 KiB). `/health` de
/// Basalt son decenas de bytes; un cuerpo mayor se descarta sin parsear.
pub const PROBE_MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// Resultado de una petición GET síncrona: estado HTTP y cuerpo crudo.
pub struct SyncHttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// GET síncrono y acotado a `127.0.0.1:port`. Solo lectura: abre una conexión
/// efímera, envía una petición mínima `HTTP/1.0` con `Connection: close` y
/// lee hasta el cierre o el tope de tamaño. Nunca sigue redirecciones (el
/// código de estado viaja tal cual) ni prueba otra dirección.
pub fn sync_get(port: u16, path: &str) -> std::io::Result<SyncHttpResponse> {
    // La dirección se construye aquí: el llamante solo aporta el puerto, ya
    // validado por la capa de perfiles (>= 1024).
    let address = format!("127.0.0.1:{port}");
    // Resolver «127.0.0.1:port» es local y no envía tráfico: el primer
    // resultado es siempre la propia dirección literal.
    let socket_address = address
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::other(format!("no se resolvió {address}")))?;
    let mut stream = TcpStream::connect_timeout(&socket_address, PROBE_CONNECT_TIMEOUT)?;
    stream.set_read_timeout(Some(PROBE_READ_TIMEOUT))?;
    stream.set_write_timeout(Some(PROBE_CONNECT_TIMEOUT))?;

    // HTTP/1.0 + Connection: close: el servidor cierra tras la respuesta, así
    // la lectura termina rápido sin depender de keep-alive ni Content-Length.
    let request = format!("GET {path} HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes())?;
    stream.flush()?;

    let mut buffer = vec![0u8; PROBE_MAX_RESPONSE_BYTES + 1];
    let mut received: Vec<u8> = Vec::new();
    let mut total = 0usize;
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                received.extend_from_slice(&buffer[..n]);
                total += n;
                if total > PROBE_MAX_RESPONSE_BYTES {
                    // Respuesta excesiva: se descarta entera sin parsear.
                    return Err(std::io::Error::other("respuesta demasiado grande"));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(error) => return Err(error),
        }
    }

    let text = String::from_utf8_lossy(&received).into_owned();
    let Some(header_end) = text.find("\r\n\r\n") else {
        return Err(std::io::Error::other("respuesta HTTP sin fin de cabeceras"));
    };
    let head = &text[..header_end];
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| std::io::Error::other("línea de estado HTTP ilegible"))?;
    let body = text[header_end + 4..].as_bytes().to_vec();
    Ok(SyncHttpResponse { status, body })
}

/// Sonda de disponibilidad de una ejecución gestionada de Basalt.
///
/// Un solo criterio inseparable: titularidad del puerto por un miembro del
/// Job Object de la ejecución, `/health` declarando `service == "basalt"`, y
/// revalidación de la titularidad tras la comprobación HTTP. Es síncrona y
/// acotada (timeouts internos de [`sync_get`] más las consultas de tabla y
/// de pertenencia, que son lecturas inmediatas del kernel).
#[derive(Debug, Clone)]
pub struct BasaltReadinessProbe {
    /// Puerto donde se lanzó el motor (el del perfil, fijado por Rust).
    pub port: u16,
}

impl ReadinessProbe for BasaltReadinessProbe {
    fn is_ready(&self, pid: u32, job: &JobHandle) -> bool {
        // 1. Titularidad (antes del HTTP): la evidencia debe existir incluso
        //    para no gastar una conexión contra un puerto que no es nuestro.
        if !self.port_owned_by_job(pid, job) {
            return false;
        }
        // 2. Identidad: /health debe declarar Basalt. Que el puerto sea
        //    nuestro no basta si el servicio no se identifica como tal.
        let Ok(response) = sync_get(self.port, "/health") else {
            return false;
        };
        if response.status != 200 {
            return false;
        }
        if !health_says_basalt(&response.body) {
            return false;
        }
        // 3. Revalidación de la titularidad: entre la comprobación 1 y esta
        //    puede haber transcurrido toda la ventana HTTP (hasta ~2.3 s).
        //    Si el dueño cambió o desapareció entretanto, el sondeo se
        //    descarta aunque el HTTP fuera perfecto (fail-closed).
        self.port_owned_by_job(pid, job)
    }
}

impl BasaltReadinessProbe {
    /// Ver. [`port_owned_by_job`] (misma lógica, misma justificación; el
    /// método existe para que la sonda exprese su puerto sin copiarlo).
    fn port_owned_by_job(&self, pid: u32, job: &JobHandle) -> bool {
        port_owned_by_job(self.port, pid, job)
    }
}

/// Comprueba si el socket en escucha sobre `port` lo posee la propia
/// ejecución gestionada: el proceso principal o uno de sus descendientes
/// (miembros todos del Job Object). Dos condiciones, ambas necesarias:
///
/// * el proceso gestionado (`pid`) sigue vivo y es miembro del job — si
///   él desapareció, su árbol solo puede seguir escuchando mientras el
///   job no se cierre, y declarar una ejecución viva sobre ella ya muerta
///   sería falso;
/// * la tabla TCP informa de **al menos un** dueño del puerto y **todos**
///   los dueños informados son miembros del job. «Nadie» es dueño es
///   ausencia de evidencia; un solo dueño externo invalida la prueba.
///
/// Cualquier fallo de lectura (tabla TCP, `OpenProcess` denegado, error
/// de la API de jobs) o desaparición del dueño responde `false`: jamás
/// se afirma propiedad sin evidencia completa.
///
/// Compartida entre la sonda de disponibilidad y la consulta del motor
/// gestionado (Fase 2.1E.3A): ambas interrogan el mismo contrato, así que
/// verificarlo dos veces con criterios distintos sería una grieta, no una
/// salvaguarda.
pub fn port_owned_by_job(port: u16, pid: u32, job: &JobHandle) -> bool {
    if !member_of_job(job, pid) {
        return false;
    }
    let Ok(owners) = crate::processes::tcp_listen_pids(port) else {
        return false;
    };
    if owners.is_empty() {
        return false;
    }
    owners.iter().all(|owner| member_of_job(job, *owner))
}

/// `true` solo si `pid` es miembro demostrable del job. `Ok(None)` (proceso
/// desaparecido) y `Err` (p. ej. acceso denegado a un proceso de otro
/// usuario) valen `false`: sin evidencia no hay afirmación.
///
/// `pub(crate)` (T1.7B corrección): la sonda de Strata la reutiliza para la
/// puerta del evento `ready` —el evento puede llevar el PID de un DESCENDIENTE
/// del proceso gestionado (el Control que recibió el traspaso de la línea de
/// mando: `strata_cli/handover.py`, verificado en ejecución real el
/// 2026-12-12)— y la pertenencia al job es la única evidencia demostrable de
/// que ese PID es de la MISMA ejecución.
pub(crate) fn member_of_job(job: &JobHandle, pid: u32) -> bool {
    matches!(job.contains_process(pid), Ok(Some(true)))
}

/// `true` si el cuerpo JSON de `/health` declara `service == "basalt"`.
/// Comparte criterio con `basalt::identity_from_health` (la misma clave y el
/// mismo valor), pero sobre bytes crudos por venir de la sonda síncrona.
fn health_says_basalt(body: &[u8]) -> bool {
    let Ok(json) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    matches!(json.get("service").and_then(Value::as_str), Some("basalt"))
}

/// Constructor compartido por la capa IPC: la sonda vive ligada al puerto
/// elegido por el backend al construir los argumentos de arranque.
pub fn basalt_probe(port: u16) -> Arc<dyn ReadinessProbe> {
    Arc::new(BasaltReadinessProbe { port })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::http::test_server::spawn;
    use crate::processes::native_tests as wtests;
    use std::time::Instant;

    /// Lanza un auxiliar listener gestionado (`zlisten*`) con `spawn` —bajo
    /// su propio Job Object, igual que haría el supervisor— y devuelve la
    /// pareja (proceso, puerto publicado). `args` debe acabar en
    /// `[fichero_puerto, fichero_pid_hijo, comportamiento]`.
    fn spawn_managed_listener(mode: &str, args: &[&str]) -> (crate::processes::OwnedProcess, u16) {
        let owned = wtests::must_spawn_helper(mode, args);
        let port = wtests::wait_u32_file(std::path::Path::new(args[0]), Duration::from_secs(20));
        (owned, port as u16)
    }

    #[test]
    fn sonda_acepta_puerto_del_proceso_principal() {
        // Caso clásico: el propio proceso gestionado posee el socket.
        let _tree = wtests::tree_guard();
        let dir = wtests::TestDir::new("probe-main");
        let portfile = dir.path().join("port.txt");
        let (owned, port) = spawn_managed_listener(
            wtests::MODE_LISTEN,
            &[&portfile.to_string_lossy(), "basalt"],
        );
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe { port };
        assert!(
            probe.is_ready(owned.process_id(), &job),
            "el principal es titular y /health declara Basalt: debe aceptarse"
        );
    }

    #[test]
    fn sonda_acepta_puerto_de_hijo_directo() {
        // El defecto de 2.1E.2B: Basalt 0.5.7 delega el bind en un hijo
        // Python. El socket es del HIJO y la sonda debe aceptarlo.
        let _tree = wtests::tree_guard();
        let dir = wtests::TestDir::new("probe-child");
        let portfile = dir.path().join("port.txt");
        let childpidfile = dir.path().join("child.txt");
        let (owned, port) = spawn_managed_listener(
            wtests::MODE_LISTEN_CHILD,
            &[
                &portfile.to_string_lossy(),
                &childpidfile.to_string_lossy(),
                "basalt",
            ],
        );
        let listener_pid = wtests::wait_u32_file(&childpidfile, Duration::from_secs(20));
        assert_ne!(
            listener_pid,
            owned.process_id(),
            "el socket debe pertenecer a un proceso distinto del principal"
        );
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe { port };
        assert!(
            probe.is_ready(owned.process_id(), &job),
            "un titular hijo directo del job es legítimo"
        );
        // Confirmado por la tabla TCP del kernel: el dueño real NO es el
        // principal (que era el criterio erróneo anterior).
        let owners = crate::processes::tcp_listen_pids(port).expect("tabla TCP");
        assert!(
            owners.contains(&listener_pid) && !owners.contains(&owned.process_id()),
            "la tabla TCP debe informar al hijo como dueño: {owners:?}"
        );
    }

    #[test]
    fn sonda_acepta_puerto_de_descendiente_indirecto() {
        // Principal → intermedio → listener: la pertenencia se hereda en
        // toda la cadena, la titularidad no exige adyacencia.
        let _tree = wtests::tree_guard();
        let dir = wtests::TestDir::new("probe-grand");
        let portfile = dir.path().join("port.txt");
        let childpidfile = dir.path().join("child.txt");
        let (owned, port) = spawn_managed_listener(
            wtests::MODE_LISTEN_GRAND,
            &[
                &portfile.to_string_lossy(),
                &childpidfile.to_string_lossy(),
                "basalt",
            ],
        );
        let listener_pid = wtests::wait_u32_file(&childpidfile, Duration::from_secs(20));
        assert_ne!(listener_pid, owned.process_id());
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe { port };
        assert!(
            probe.is_ready(owned.process_id(), &job),
            "un titular descendiente indirecto del job es legítimo"
        );
    }

    #[test]
    fn sonda_rechaza_puerto_externo_que_se_declara_basalt() {
        // El ataque de la fase: una API EXTERNA (p. ej. el Basalt de
        // desarrollo en otro puerto) responde perfectamente como Basalt, pero
        // su proceso no es miembro del job de la ejecución. Identidad sí,
        // titularidad no: nunca `Ready`.
        let _tree = wtests::tree_guard();
        let external = wtests::ExternalListener::spawn("probe-ext", "basalt");
        // Proceso gestionado cualquiera (durmiente) para tener un job propio.
        let owned = wtests::must_spawn_helper(wtests::MODE_SLEEP, &["8"]);
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe {
            port: external.port,
        };
        assert!(
            !probe.is_ready(owned.process_id(), &job),
            "la identidad sin pertenencia al job no puede afirmar disponibilidad"
        );
    }

    #[test]
    fn sonda_rechaza_titular_del_job_que_no_declara_basalt() {
        // Inverso del anterior: el socket SÍ es del job, pero el servicio
        // no se declara Basalt (motor u ocupante equivocado).
        let _tree = wtests::tree_guard();
        let dir = wtests::TestDir::new("probe-other");
        let portfile = dir.path().join("port.txt");
        let (owned, port) =
            spawn_managed_listener(wtests::MODE_LISTEN, &[&portfile.to_string_lossy(), "other"]);
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe { port };
        assert!(
            !probe.is_ready(owned.process_id(), &job),
            "titularidad sin identidad Basalt no basta"
        );
    }

    /// T1.7B corrección: la sonda de Basalt debe RECHAZAR un servicio de
    /// Strata con sus respuestas **REALES** (cuerpos verificados de solo
    /// lectura en `serve/server.py` el 2026-12-12, los mismos que emite el
    /// auxiliar `zlisten` con comportamiento «strata»): la titularidad hay
    /// (el puerto lo posee un miembro del job) pero el servicio se declara
    /// Strata —la identidad es POR MOTOR— y un Strata sano no es Basalt.
    #[test]
    fn sonda_basalt_rechaza_servicio_strata_real_del_job() {
        let _tree = wtests::tree_guard();
        let dir = wtests::TestDir::new("probe-strata");
        let portfile = dir.path().join("port.txt");
        let (owned, port) = spawn_managed_listener(
            wtests::MODE_LISTEN,
            &[&portfile.to_string_lossy(), "strata"],
        );
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe { port };
        assert!(
            !probe.is_ready(owned.process_id(), &job),
            "un servicio Strata REAL (con su modelo cargado) no es Basalt: \
             titularidad sin identidad Basalt no basta"
        );
    }

    /// El mismo rechazo en la capa pura de identidad: el cuerpo `/health`
    /// REAL de Strata (verificado de solo lectura en `serve/server.py`) no
    /// declara Basalt ni siquiera con `loaded: true` (el «listo» de Strata
    /// es ajeno a la identidad de Basalt).
    #[test]
    fn la_identidad_de_basalt_rechaza_el_cuerpo_real_de_strata() {
        let strata_health = concat!(
            r#"{"status":"ok","service":"strata","loaded":true,"#,
            r#""max_context":32768,"model":"modelo-strata","family":"qwen","#,
            r#""images":false,"api_key":false,"image_generation":false}"#
        );
        let port = spawn(|_| json_ok(strata_health).into_bytes());
        let response = sync_get(port, "/health").expect("respuesta de la sonda");
        assert_eq!(response.status, 200);
        assert!(
            !health_says_basalt(&response.body),
            "el cuerpo REAL de Strata no es identidad de Basalt"
        );
    }

    #[test]
    fn sonda_rechaza_dueño_desaparecido_durante_verificacion() {
        // El listener HIJO (`zlistenchild` + `vanish`) solo se marcha tras
        // responder al `/health` de la sonda (la precomprobación de titularidad
        // conecta sin escribir y no dispara la salida): la precomprobación
        // pasa, `/health` responde bien (lo atiende el hijo), y la revalidación
        // de titularidad posterior ve un dueño desaparecido. La sonda debe
        // decir NO pese a la respuesta HTTP perfecta. El gestionado (principal)
        // sigue vivo: la sonda no mata a nadie.
        let _tree = wtests::tree_guard();
        let dir = wtests::TestDir::new("probe-vanish");
        let portfile = dir.path().join("port.txt");
        let childpidfile = dir.path().join("child.txt");
        let (owned, port) = spawn_managed_listener(
            wtests::MODE_LISTEN_CHILD,
            &[
                &portfile.to_string_lossy(),
                &childpidfile.to_string_lossy(),
                "vanish",
            ],
        );
        let owned_pid = owned.process_id();
        let listener_pid = wtests::wait_u32_file(&childpidfile, Duration::from_secs(20));
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe { port };
        assert!(
            !probe.is_ready(owned_pid, &job),
            "el titular del socket desapareció durante el sondeo: fail-closed"
        );
        // El proceso gestionado sigue vivo (detectar su muerte le corresponde
        // al vigilante, no afirmar `Ready` por un hijo ya ido).
        assert!(
            wtests::probe_alive(owned_pid),
            "la sonda no termina al gestionado"
        );
        // El listener se marchó solo y el padre lo recogió: la prueba
        // objetiva es la marca de recolección del padre, no «PID ausente»:
        // el Job Object del gestionado —vivo por diseño, porque la sonda no
        // mata a nadie— sostiene referencias de sus miembros y el PID del
        // hijo muerto sigue abreble mientras el job exista.
        // El helper escribe la marca como `${childpidfile}.exited`.
        let exited = std::path::PathBuf::from(format!("{}.exited", childpidfile.display()));
        assert_eq!(
            wtests::wait_u32_file(&exited, Duration::from_secs(15)),
            0,
            "el listener respondió y se marchó solo (código 0)"
        );
        let owners = crate::processes::tcp_listen_pids(port).expect("tabla TCP");
        assert!(
            !owners.contains(&listener_pid),
            "el listener ya no posee el puerto: {owners:?}"
        );
        // Y el árbol se limpia al liberar el proceso.
        drop(job);
        drop(owned);
        assert!(wtests::wait_pid_gone(owned_pid, Duration::from_secs(15)));
    }

    #[test]
    fn sonda_rechaza_gestionado_o_dueño_inexistentes() {
        // Sin evidencia completa de titularidad no hay disponibilidad:
        // proceso gestionado inexistente, PID fuera del job y puerto sin
        // dueño escuchando. Nota: el acceso denegado de `OpenProcess` sobre
        // un proceso de OTRO usuario no es reproducible de forma
        // determinista sin un proceso protegido; la rama `Err` del tri-estado
        // se deja cubierta por el contrato (`false`), no por este test.
        let _tree = wtests::tree_guard();
        // Puerto con listener vivo externo: para tener un puerto que responde
        // pero que nunca será nuestro sin pertenencia.
        let external = wtests::ExternalListener::spawn("probe-ghost", "basalt");
        // Auxiliares vivos para obtener jobs propios (ajenos al externo).
        let owned = wtests::must_spawn_helper(wtests::MODE_SLEEP, &["8"]);
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe {
            port: external.port,
        };
        // PID gestionado inexistente (nunca reciclable aquí: ninguna ventana
        // práctica con el job de este propio proceso).
        assert!(
            !probe.is_ready(0xFFFF_FFFE, &job),
            "un gestionado que no existe no puede ser listo"
        );
        // PID vivo pero de otro job (el del propio proceso de pruebas).
        assert!(
            !probe.is_ready(std::process::id(), &job),
            "un gestionado fuera del job del sondeo no puede ser listo"
        );
        // Puerto sin ningún listener: bind y liberación inmediata.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let free_port = listener.local_addr().expect("dirección").port();
        drop(listener);
        let probe_free = BasaltReadinessProbe { port: free_port };
        assert!(
            !probe_free.is_ready(owned.process_id(), &job),
            "sin dueño del socket no hay evidencia"
        );
        drop(job);
    }

    #[test]
    fn sonda_es_acotada_con_dueños_del_job() {
        // Garantía de tiempo: un sondeo rechazado (ocupante externo del job
        // sin identidad) nunca puede colgar el vigilante más allá de los
        // timeouts internos de la sonda + margen generoso.
        let _tree = wtests::tree_guard();
        let dir = wtests::TestDir::new("probe-bound");
        let portfile = dir.path().join("port.txt");
        let (owned, port) =
            spawn_managed_listener(wtests::MODE_LISTEN, &[&portfile.to_string_lossy(), "other"]);
        let job = owned
            .job_handle()
            .expect("handle del job de un proceso vivo");
        let probe = BasaltReadinessProbe { port };
        let started = Instant::now();
        assert!(!probe.is_ready(owned.process_id(), &job));
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "sondeo no acotado: {:?}",
            started.elapsed()
        );
    }

    fn json_ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn sonda_lee_la_identidad_de_salud() {
        let port = spawn(|path| {
            if path == "/health" {
                json_ok(r#"{"status":"ok","service":"basalt"}"#).into_bytes()
            } else {
                json_ok("{}").into_bytes()
            }
        });
        let response = sync_get(port, "/health").expect("respuesta de la sonda");
        assert_eq!(response.status, 200);
        assert!(health_says_basalt(&response.body));
    }

    #[test]
    fn sonda_rechaza_otro_servicio() {
        let port = spawn(|_| json_ok(r#"{"service":"otro-motor"}"#).into_bytes());
        let response = sync_get(port, "/health").expect("respuesta de la sonda");
        assert_eq!(response.status, 200);
        assert!(!health_says_basalt(&response.body));
    }

    #[test]
    fn sonda_rechaza_respuestas_invalidas() {
        // JSON inválido: no se afirma identidad.
        let port = spawn(|_| json_ok("no-es-json").into_bytes());
        let response = sync_get(port, "/health").expect("respuesta de la sonda");
        assert!(!health_says_basalt(&response.body));
    }

    #[test]
    fn sin_servidor_la_sonda_falla_acotada() {
        // Puerto loopback sin nadie escuchando: error de conexión inmediato
        // (nunca espera indefinida).
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("dirección").port();
        drop(listener);
        let started = std::time::Instant::now();
        let result = sync_get(port, "/health");
        assert!(result.is_err(), "sin servidor debe fallar");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "espera no acotada"
        );
    }
}
