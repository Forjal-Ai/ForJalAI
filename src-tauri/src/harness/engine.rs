//! Servidor HTTP/SSE efímero del motor de pruebas (T0.I3.2-D).
//!
//! Infraestructura de pruebas del harness integrado: escucha en un puerto
//! efímero del loopback (127.0.0.1, nunca el puerto del motor real) y
//! responde lo que indica el escenario guionizado. Cada conexión se atiende
//! en su propio hilo (un escenario `stall` bloquea su conexión sin bloquear
//! las demás). El ciclo de vida lo fija el proceso del harness: los hilos
//! mueren con él.
//!
//! Esto NO es el motor real (Basalt ni ningún otro): es el doble de red que
//! el cliente de inferencia de producción consume por HTTP real, de modo que
//! la prueba atraviesa el transporte de verdad (sockets, SSE chunked,
//! timeouts del cliente) sin lanzar motores.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::protocol::{EngineChunk, EngineScenario};

/// Levanta un motor de pruebas y devuelve su puerto efímero. Atiende todas
/// las conexiones que lleguen (cada una en su hilo) hasta que el proceso
/// muera.
pub fn spawn(scenario: EngineScenario) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback disponible");
    let port = listener
        .local_addr()
        .expect("dirección local disponible")
        .port();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { break };
            let scenario = scenario.clone();
            thread::spawn(move || handle(stream, &scenario));
        }
    });
    port
}

/// Atiende UNA conexión: consume la petición HTTP (línea + cabeceras +
/// cuerpo) y responde según el escenario. La petición no se inspecciona más
/// allá de su tamaño: el escenario lo guiona todo el consumidor.
fn handle(mut stream: TcpStream, scenario: &EngineScenario) {
    // Consumir la petición hasta la línea vacía + cuerpo declarado.
    let mut reader = match stream.try_clone() {
        Ok(peer) => BufReader::new(peer),
        Err(_) => return,
    };
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => return,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => {
                let lower = line.to_ascii_lowercase();
                if let Some(rest) = lower.strip_prefix("content-length:") {
                    content_length = rest.trim().parse().unwrap_or(0);
                }
            }
            Err(_) => return,
        }
    }
    if content_length > 0 {
        let mut body = vec![0u8; content_length];
        let _ = reader.read_exact(&mut body);
    }
    match scenario {
        EngineScenario::Stream { .. } => stream_sse(&mut stream, scenario),
        EngineScenario::Stall { .. } => stream_stall(&mut stream, scenario),
        EngineScenario::StreamError { .. } => stream_error(&mut stream, scenario),
        EngineScenario::Fail { status, message } => fail(&mut stream, *status, message),
        EngineScenario::Completion { .. } => completion(&mut stream, scenario),
    }
}

// ---------------------------------------------------------------------------
// Flujo SSE
// ---------------------------------------------------------------------------

fn sse_header() -> Vec<u8> {
    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n"
        .to_vec()
}

/// Un chunk HTTP real (`<len>\r\n<data>\r\n`) cuyo cuerpo es un evento SSE.
fn sse_chunk(stream: &mut TcpStream, data: &str) {
    let body = format!("data: {data}\n\n").into_bytes();
    let framed = format!("{:x}\r\n", body.len())
        .into_bytes()
        .into_iter()
        .chain(body)
        .chain(b"\r\n".iter().copied())
        .collect::<Vec<u8>>();
    let _ = stream.write_all(&framed);
    let _ = stream.flush();
}

/// JSON de un fragmento delta con contenido y/o razonamiento separados.
fn delta_json(chunk: &EngineChunk) -> String {
    let mut delta = serde_json::Map::new();
    if let Some(reasoning) = &chunk.reasoning {
        delta.insert("reasoning_content".to_string(), json!(reasoning));
    }
    if let Some(text) = &chunk.text {
        delta.insert("content".to_string(), json!(text));
    }
    json!({ "choices": [{ "index": 0, "delta": Value::Object(delta) }] }).to_string()
}

fn meta_json() -> String {
    json!({
        "id": "chatcmpl-harness",
        "model": "harness-model",
        "created": 1_700_000_000i64,
        "choices": [{ "index": 0, "delta": {} }],
    })
    .to_string()
}

/// Escribe el prefijo común de un flujo (cabecera + meta + a lo sumo
/// `limit` fragmentos; `None` = todos), aplicando el retardo de cada uno.
/// Devuelve el número de fragmentos realmente escritos.
fn write_stream_prefix(
    stream: &mut TcpStream,
    scenario: &EngineScenario,
    limit: Option<usize>,
) -> usize {
    let _ = stream.write_all(&sse_header());
    let _ = stream.flush();
    let (meta, chunks) = match scenario {
        EngineScenario::Stream { meta, chunks, .. } => (*meta, chunks.clone()),
        EngineScenario::Stall { chunks, .. } => (false, chunks.clone()),
        EngineScenario::StreamError { chunks, .. } => (false, chunks.clone()),
        _ => (false, Vec::new()),
    };
    if meta {
        sse_chunk(stream, &meta_json());
    }
    let mut written = 0;
    for chunk in &chunks {
        if limit.is_some_and(|limit| written >= limit) {
            break;
        }
        if chunk.delay_ms > 0 {
            thread::sleep(Duration::from_millis(chunk.delay_ms));
        }
        sse_chunk(stream, &delta_json(chunk));
        written += 1;
    }
    written
}

fn stream_sse(stream: &mut TcpStream, scenario: &EngineScenario) {
    let (finish_reason, usage) = match scenario {
        EngineScenario::Stream {
            finish_reason,
            usage,
            ..
        } => (finish_reason.clone(), usage.clone()),
        _ => (None, None),
    };
    write_stream_prefix(stream, scenario, None);
    if finish_reason.is_some() || usage.is_some() {
        let mut obj = json!({
            "choices": [{ "index": 0, "delta": {}, "finish_reason": finish_reason }],
        });
        if let Some(usage) = &usage {
            obj["usage"] = json!({
                "prompt_tokens": usage.prompt_tokens,
                "completion_tokens": usage.completion_tokens,
            });
        }
        sse_chunk(stream, &obj.to_string());
    }
    sse_chunk(stream, "[DONE]");
    // Chunk final: cierre ordenado del cuerpo chunked.
    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
}

/// Escribe los `stall_after` primeros fragmentos y luego mantiene la
/// conexión viva leyendo hasta que el cliente la cierre (cancelación/abort):
/// el worker queda bloqueado en una lectura real, determinista.
fn stream_stall(stream: &mut TcpStream, scenario: &EngineScenario) {
    let stall_after = match scenario {
        EngineScenario::Stall { stall_after, .. } => *stall_after,
        _ => 0,
    };
    write_stream_prefix(stream, scenario, Some(stall_after));
    // Bloqueo hasta que el cliente cierre (read → Ok(0)/Err = conexión muerta).
    let mut buf = [0u8; 512];
    loop {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

/// Chunks normales y luego un evento de error en mitad del flujo: el parser
/// del cliente lo traduce en `streamAborted` (terminal `failed`).
fn stream_error(stream: &mut TcpStream, scenario: &EngineScenario) {
    let message = match scenario {
        EngineScenario::StreamError { message, .. } => message.clone(),
        _ => String::new(),
    };
    write_stream_prefix(stream, scenario, None);
    sse_chunk(
        stream,
        &json!({ "error": { "message": message } }).to_string(),
    );
    // Sin `[DONE]`: el flujo aborta en el evento de error.
    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
}

/// Error HTTP sin SSE, con su explicación: el cliente lo clasifica
/// `engineRejected`.
fn fail(stream: &mut TcpStream, status: u16, message: &str) {
    let body = json!({ "error": { "message": message } }).to_string();
    let response = format!(
        "HTTP/1.1 {status} Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// Finalización no streaming: JSON único con el contrato de
/// `parse_completion` (`choices[0].message.content` ± `reasoning_content`,
/// `finish_reason`, `usage`).
fn completion(stream: &mut TcpStream, scenario: &EngineScenario) {
    let (content, reasoning, finish_reason, usage) = match scenario {
        EngineScenario::Completion {
            content,
            reasoning,
            finish_reason,
            usage,
        } => (
            content.clone(),
            reasoning.clone(),
            finish_reason.clone(),
            usage.clone(),
        ),
        _ => (String::new(), None, None, None),
    };
    let mut message = json!({ "content": content });
    if let Some(reasoning) = &reasoning {
        message["reasoning_content"] = json!(reasoning);
    }
    let mut obj = json!({
        "id": "chatcmpl-harness",
        "model": "harness-model",
        "created": 1_700_000_000i64,
        "choices": [{ "index": 0, "message": message, "finish_reason": finish_reason }],
    });
    if let Some(usage) = &usage {
        obj["usage"] = json!({
            "prompt_tokens": usage.prompt_tokens,
            "completion_tokens": usage.completion_tokens,
        });
    }
    let body = obj.to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}
