//! Cliente HTTP restringido al entorno local (loopback IPv4).
//!
//! Reglas de seguridad de esta capa (Fase 2.0):
//! - Solo se permite `http://127.0.0.1:{puerto}`; la URL se construye aquí,
//!   nunca se acepta una URL procedente del frontend.
//! - Sin TLS: no está habilitado ningún backend de cripto, así que tampoco
//!   puede salir a Internet mediante HTTPS.
//! - Redirecciones y proxies del sistema deshabilitados.
//! - Tiempos de espera acotados y tamaño máximo de respuesta.

use std::time::Duration;

use serde_json::Value;

use super::error::EngineError;

/// Único host permitido en esta fase: loopback IPv4.
pub const HOST: &str = "127.0.0.1";
/// Puertos por debajo de este rango son reservados del sistema.
pub const MIN_PORT: u16 = 1024;
/// Tamaño máximo de una respuesta admitida (512 KiB).
pub const MAX_RESPONSE_BYTES: usize = 512 * 1024;
/// Tiempo máximo para establecer la conexión TCP.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Tiempo máximo total de cada petición.
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(8);

/// Valida un puerto tecleado por el usuario.
pub fn validate_port(port: u16) -> Result<(), EngineError> {
    if port < MIN_PORT {
        Err(EngineError::InvalidPort(port.to_string()))
    } else {
        Ok(())
    }
}

/// Construye la URL de una ruta interna. `path` proviene únicamente del
/// propio código del adaptador de motor, nunca del frontend.
pub fn build_url(port: u16, path: &str) -> String {
    format!("http://{HOST}:{port}{path}")
}

/// Respuesta JSON ya validada de un servicio local.
#[derive(Debug)]
pub struct LocalJsonResponse {
    pub status: u16,
    pub json: Value,
}

/// Cliente HTTP de solo lectura para servicios del propio equipo.
#[derive(Debug)]
pub struct LocalHttpClient {
    client: reqwest::Client,
}

impl LocalHttpClient {
    /// Cliente con los tiempos de espera de producción.
    pub fn new() -> Self {
        Self::with_timeouts(CONNECT_TIMEOUT, TOTAL_TIMEOUT)
    }

    /// Cliente con tiempos configurables (usado por las pruebas).
    pub fn with_timeouts(connect: Duration, total: Duration) -> Self {
        // Sin backend TLS: solo HTTP plano contra el loopback.
        let client = reqwest::Client::builder()
            .connect_timeout(connect)
            .timeout(total)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .expect("el cliente HTTP local debe poder crearse");
        Self { client }
    }

    /// GET a una ruta interna sobre el loopback, con límite de tamaño.
    pub async fn get_json(&self, port: u16, path: &str) -> Result<LocalJsonResponse, EngineError> {
        validate_port(port)?;
        let response = self
            .client
            .get(build_url(port, path))
            .send()
            .await
            .map_err(map_reqwest_error)?;
        read_json(response).await
    }

    /// POST de un JSON a una ruta interna, con el mismo límite de respuesta.
    pub async fn post_json(
        &self,
        port: u16,
        path: &str,
        body: &Value,
    ) -> Result<LocalJsonResponse, EngineError> {
        validate_port(port)?;
        let response = self
            .client
            .post(build_url(port, path))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(map_reqwest_error)?;
        read_json(response).await
    }
}

async fn read_json(mut response: reqwest::Response) -> Result<LocalJsonResponse, EngineError> {
    let status = response.status();
    // La política de redirecciones es `none`, así que un 3xx llega aquí:
    // se rechaza explícitamente en lugar de seguirlo.
    if status.is_redirection() {
        return Err(EngineError::Redirect);
    }
    if !status.is_success() {
        return Err(EngineError::HttpStatus(status.as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
    {
        return Err(EngineError::TooLarge);
    }

    // Lectura por partes para no admitir respuestas mayores del límite,
    // aunque el servidor declare un `Content-Length` pequeño o ausente.
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(map_reqwest_error)? {
        if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(EngineError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }

    let json = serde_json::from_slice(&bytes).map_err(|_| EngineError::InvalidJson)?;
    Ok(LocalJsonResponse {
        status: status.as_u16(),
        json,
    })
}

impl Default for LocalHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

fn map_reqwest_error(error: reqwest::Error) -> EngineError {
    if error.is_timeout() {
        EngineError::Timeout
    } else if error.is_connect() {
        EngineError::Unreachable
    } else if error.is_redirect() {
        EngineError::Redirect
    } else {
        EngineError::Other
    }
}

/// Servidor TCP mínimo de pruebas, exclusivo de `#[cfg(test)]`.
///
/// Escucha en un puerto efímero del loopback y responde lo que indique el
/// handler. Nunca usa el puerto de Basalt real (8081): las pruebas quedan
/// aisladas del motor de desarrollo.
#[cfg(test)]
pub(crate) mod test_server {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    /// Levanta un servidor de un solo uso y devuelve el puerto asignado.
    /// El handler recibe la ruta solicitada y devuelve los bytes crudos de la
    /// respuesta HTTP (incluidas cabeceras). Atiende hasta 8 conexiones.
    pub(crate) fn spawn(handler: impl Fn(&str) -> Vec<u8> + Send + 'static) -> u16 {
        let listener =
            TcpListener::bind("127.0.0.1:0").expect("debería poder escuchar en loopback");
        let port = listener
            .local_addr()
            .expect("dirección local disponible")
            .port();
        thread::spawn(move || {
            for stream in listener.incoming().take(8) {
                let Ok(stream) = stream else { break };
                handle(stream, &handler);
            }
        });
        port
    }

    /// Cota de seguridad para escrituras parciales y bucles de reenvío del
    /// servidor de pruebas (evita colgar la suite si un caso escribe de más).
    pub(crate) const MAX_TEST_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

    /// Respuesta cruda que declara `Content-Length`; el servidor la escribe de
    /// golpe (como `spawn`). Útil para verificar el payload del cliente.
    ///
    /// Dice que cierra la conexión, porque la cierra. Si no lo dice, el cliente la
    /// guarda para la petición siguiente y a veces la usa mientras se está cerrando:
    /// con el equipo cargado, las pruebas que preguntan varias veces fallaban.
    pub(crate) fn full_response(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
        let mut response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(body);
        response
    }

    /// Respuesta con transfer-encoding chunked cuyo cuerpo produce `writes`:
    /// cada elemento es un fragmento que se escribe como un chunk real, con un
    /// pequeño retardo entre ellos, de modo que el cliente los observa como
    /// lecturas parciales separadas (necesario para probar SSE incremental,
    /// eventos fragmentados y timeouts de inactividad). El servidor termina la
    /// conexión al acabar los fragmentos (sin chunk final si `terminate` es
    /// falso: desconexión prematura).
    /// Cabecera de respuesta con transfer-encoding chunked. El cuerpo y su
    /// cierre los escribe `spawn_chunked`.
    pub(crate) fn chunked_response(status: &str, content_type: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\n\r\n"
        )
        .into_bytes()
    }

    /// Levanta un servidor de pruebas que atiende UNA conexión y escribe el
    /// cuerpo `body` como chunks HTTP reales en un hilo aparte, aplicando los
    /// retardos de `waits` entre ellos. El hilo principal de la prueba controla
    /// el ritmo mediante `waits` (sleeping dentro de la prueba no bloquearía el
    /// runtime de todos modos, pero el orden de escritura es el garantizado).
    /// Atiende hasta 8 conexiones (la misma prueba puede reintentar).
    pub(crate) fn spawn_chunked(
        header: Vec<u8>,
        body: Vec<Vec<u8>>,
        waits: Vec<std::time::Duration>,
        terminate: bool,
    ) -> u16 {
        let listener =
            TcpListener::bind("127.0.0.1:0").expect("debería poder escuchar en loopback");
        let port = listener
            .local_addr()
            .expect("dirección local disponible")
            .port();
        thread::spawn(move || {
            for stream in listener.incoming().take(8) {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().expect("clon disponible"));
                // Consumir la petición hasta la línea vacía (no se inspecciona).
                loop {
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) => break,
                        Ok(_) if line == "\r\n" || line == "\n" => break,
                        Ok(_) => continue,
                        Err(_) => break,
                    }
                }
                if stream.write_all(&header).is_err() {
                    continue;
                }
                let _ = stream.flush();
                let mut written = 0usize;
                let mut ok = true;
                for (index, chunk) in body.iter().enumerate() {
                    if written + chunk.len() > MAX_TEST_RESPONSE_BYTES {
                        ok = false;
                        break;
                    }
                    if let Some(wait) = waits.get(index) {
                        thread::sleep(*wait);
                    }
                    let framed = format!("{:x}\r\n", chunk.len()).into_bytes();
                    if stream
                        .write_all(&framed)
                        .and_then(|_| stream.write_all(chunk))
                        .and_then(|_| stream.write_all(b"\r\n"))
                        .and_then(|_| stream.flush())
                        .is_err()
                    {
                        ok = false;
                        break;
                    }
                    written += chunk.len();
                }
                if ok && terminate {
                    let _ = stream.write_all(b"0\r\n\r\n");
                    let _ = stream.flush();
                }
                // Aquí se cierra la conexión: sin chunk final = corte prematuro.
            }
        });
        port
    }

    fn handle(mut stream: TcpStream, handler: &impl Fn(&str) -> Vec<u8>) {
        let peer = match stream.try_clone() {
            Ok(peer) => peer,
            Err(_) => return,
        };
        let mut reader = BufReader::new(peer);
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).is_err() {
            return;
        }
        // Descartar las cabeceras restantes antes de responder.
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) if line == "\r\n" || line == "\n" => break,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        let path = request_line
            .split_whitespace()
            .nth(1)
            .unwrap_or("/")
            .to_string();
        let response = handler(&path);
        let _ = stream.write_all(&response);
        let _ = stream.flush();
    }

    /// Levanta un servidor de pruebas que ADEMÁS registra cada petición
    /// recibida como `(método, ruta, cuerpo)`. Necesario para verificar qué
    /// envía exactamente un cliente POST (Fase 2.1E.3B.1). Atiende 8 conexiones.
    pub(crate) fn spawn_capturing(
        handler: impl Fn(&str, &str, &str) -> Vec<u8> + Send + 'static,
    ) -> (
        u16,
        std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    ) {
        spawn_capturing_up_to(8, handler)
    }

    /// Como [`spawn_capturing`], para quien pregunta más de 8 veces.
    pub(crate) fn spawn_capturing_up_to(
        connections: usize,
        handler: impl Fn(&str, &str, &str) -> Vec<u8> + Send + 'static,
    ) -> (
        u16,
        std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    ) {
        let listener =
            TcpListener::bind("127.0.0.1:0").expect("debería poder escuchar en loopback");
        let port = listener
            .local_addr()
            .expect("dirección local disponible")
            .port();
        let captured: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured_thread = std::sync::Arc::clone(&captured);
        thread::spawn(move || {
            for stream in listener.incoming().take(connections) {
                let Ok(stream) = stream else { break };
                handle_capturing(stream, &handler, &captured_thread);
            }
        });
        (port, captured)
    }

    fn handle_capturing(
        mut stream: TcpStream,
        handler: &impl Fn(&str, &str, &str) -> Vec<u8>,
        captured: &std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    ) {
        let peer = match stream.try_clone() {
            Ok(peer) => peer,
            Err(_) => return,
        };
        let mut reader = BufReader::new(peer);
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).is_err() {
            return;
        }
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("GET").to_string();
        let path = parts.next().unwrap_or("/").to_string();
        // Leer cabeceras: solo nos interesa Content-Length para el cuerpo.
        let mut content_length = 0usize;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) if line == "\r\n" || line == "\n" => break,
                Ok(_) => {
                    let lower = line.to_ascii_lowercase();
                    if let Some(rest) = lower.strip_prefix("content-length:") {
                        // `rest` conserva la longitud exacta: recortar del original.
                        let original = &line[line.len() - rest.len()..];
                        content_length = original.trim().parse().unwrap_or(0);
                    }
                    continue;
                }
                Err(_) => break,
            }
        }
        // Cuerpo crudo (bytes exactos declarados).
        let mut body = vec![0u8; content_length];
        if content_length > 0 {
            use std::io::Read;
            let _ = reader.read_exact(&mut body);
        }
        let body = String::from_utf8_lossy(&body).to_string();
        captured.lock().expect("captura disponible").push((
            method.clone(),
            path.clone(),
            body.clone(),
        ));
        let response = handler(&method, &path, &body);
        let _ = stream.write_all(&response);
        let _ = stream.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::http::test_server::spawn;
    use std::thread;
    use std::time::Duration;

    fn json_ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn client() -> LocalHttpClient {
        LocalHttpClient::with_timeouts(Duration::from_millis(500), Duration::from_millis(1000))
    }

    #[test]
    fn acepta_el_rango_valido_de_puertos() {
        for port in [1024u16, 8081, 65535] {
            assert_eq!(
                validate_port(port),
                Ok(()),
                "puerto {port} debería ser válido"
            );
        }
    }

    #[test]
    fn rechaza_puertos_reservados() {
        for port in [0u16, 1, 80, 808] {
            let error = validate_port(port).expect_err("puerto {port} debería ser inválido");
            assert_eq!(error.code(), "invalidPort");
        }
    }

    #[test]
    fn construye_la_url_contra_loopback() {
        assert_eq!(
            build_url(8081, "/v1/models"),
            "http://127.0.0.1:8081/v1/models"
        );
        assert!(build_url(9000, "/health").starts_with("http://127.0.0.1:"));
    }

    #[tokio::test]
    async fn lee_una_respuesta_valida() {
        let port = spawn(|path| {
            let body = r#"{"object":"list","data":[{"id":"m1"}]}"#;
            if path == "/v1/models" {
                json_ok(body).into_bytes()
            } else {
                json_ok("{}").into_bytes()
            }
        });
        let response = client()
            .get_json(port, "/v1/models")
            .await
            .expect("respuesta válida");
        assert_eq!(response.status, 200);
        assert_eq!(response.json["data"][0]["id"], "m1");
    }

    #[tokio::test]
    async fn un_json_malformado_es_un_error() {
        let body = "{no json!!";
        let port = spawn(move |_| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
        });
        let error = client()
            .get_json(port, "/v1/models")
            .await
            .expect_err("no debería aceptar JSON inválido");
        assert_eq!(error.code(), "invalidJson");
    }

    #[tokio::test]
    async fn un_error_http_se_propaga_con_el_codigo() {
        let port = spawn(|_| {
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n"
                .as_bytes()
                .to_vec()
        });
        let error = client()
            .get_json(port, "/v1/models")
            .await
            .expect_err("500 debería fallar");
        assert_eq!(error, EngineError::HttpStatus(500));
        assert_eq!(error.code(), "httpStatus");
    }

    #[tokio::test]
    async fn rechaza_redirecciones_sin_seguirlas() {
        // Servidor de destino que jamás debería recibir la petición.
        let target_listened = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let target_flag = std::sync::Arc::clone(&target_listened);
        let target_port = spawn(move |_| {
            target_flag.store(true, std::sync::atomic::Ordering::SeqCst);
            json_ok("{}").into_bytes()
        });
        let source_port = spawn(move |path| {
            let _ = path;
            format!(
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{target_port}/v1/models\r\nContent-Length: 0\r\n\r\n"
            )
            .into_bytes()
        });
        let error = client()
            .get_json(source_port, "/v1/models")
            .await
            .expect_err("la redirección debe rechazarse");
        assert_eq!(error.code(), "redirect");
        assert!(
            !target_listened.load(std::sync::atomic::Ordering::SeqCst),
            "el cliente no debe seguir redirecciones"
        );
    }

    #[tokio::test]
    async fn limita_el_tamano_de_la_respuesta() {
        let big_body = "x".repeat(600 * 1024); // supera los 512 KiB
        let port = spawn(move |_| json_ok(&format!("{{\"relleno\":\"{big_body}\"}}")).into_bytes());
        let error = client()
            .get_json(port, "/v1/models")
            .await
            .expect_err("debería rechazar la respuesta gigante");
        assert_eq!(error.code(), "tooLarge");
    }

    #[tokio::test]
    async fn agota_el_tiempo_de_espera() {
        let port = spawn(|_| {
            // Acepta la conexión pero nunca responde.
            thread::sleep(Duration::from_secs(5));
            Vec::new()
        });
        let error = client()
            .get_json(port, "/v1/models")
            .await
            .expect_err("debería expirar");
        assert_eq!(error.code(), "timeout");
    }

    #[tokio::test]
    async fn un_servidor_no_disponible_es_alcanzable_como_fallo() {
        // Puerto recién cerrado: nadie escucha.
        let listener =
            std::net::TcpListener::bind("127.0.0.1:0").expect("debería poder reservar un puerto");
        let port = listener
            .local_addr()
            .expect("dirección local disponible")
            .port();
        drop(listener);
        let error = client()
            .get_json(port, "/v1/models")
            .await
            .expect_err("no debería haber servidor");
        // En Windows, un puerto loopback cerrado puede no rechazar la conexión
        // de forma inmediata (el firewall local descarta los SYN), así que el
        // fallo se manifiesta como `timeout` en lugar de `unreachable`. Ambos
        // significan lo mismo para la app: no hay motor en ese puerto.
        assert!(
            matches!(error.code(), "unreachable" | "timeout"),
            "se esperaba unreachable o timeout, obtenido {}",
            error.code()
        );
    }

    #[tokio::test]
    async fn nunca_consulta_un_puerto_invalido() {
        // Sin servidor: si intentara conectar, fallaría por otro motivo.
        let error = client()
            .get_json(80, "/v1/models")
            .await
            .expect_err("puerto reservado");
        assert_eq!(error.code(), "invalidPort");
    }
}
