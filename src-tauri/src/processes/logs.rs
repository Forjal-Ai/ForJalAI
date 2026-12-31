//! Infraestructura temporal de registros de procesos (Fase 2.1D.3B).
//!
//! Conectado al supervisor a través de los lectores de captura
//! ([`super::capture`], Fase 2.1D.3D.2) y de las consultas de diagnóstico por
//! generación ([`super::supervisor::Supervisor::diagnose_generation`],
//! Fase 2.1D.3D.3). Proporciona tres piezas unidas solo por el tipo
//! [`LogRecord`]:
//!
//! - [`LineAssembler`]: ensamblador incremental de líneas a partir de
//!   fragmentos de bytes (lecturas de pipe de cualquier tamaño). Gestiona
//!   líneas fragmentadas, LF/CRLF, UTF-8 dividido entre lecturas, bytes
//!   inválidos (decodificación «lossy»), la última línea sin salto final,
//!   líneas excesivamente largas y secuencias ANSI/caracteres de control.
//!   Su memoria de ensamblado está acotada incluso si nunca llega un `\n`.
//! - [`LogBuffer`]: buffer circular (`VecDeque`) con doble límite global
//!   (nº de registros y bytes almacenados) y límite por registro, contadores
//!   de descartes/truncamientos y consultas acotadas.
//! - [`redact_secrets`]: redacción conservadora de secretos reconocibles.
//!
//! ## Garantías y límites deliberados
//!
//! - El canal **stderr no se clasifica automáticamente como error**: la
//!   severidad se deduce del texto con [`infer_severity`] (heurística
//!   conservadora sobre la primera palabra alfabética) o se fija de forma
//!   explícita con [`LogBuffer::push_with_severity`].
//! - La redacción **no pretende detectar todo secreto posible**: solo
//!   patrones reconocibles (claves `sk-…`, `api key`, `authorization`,
//!   `bearer`, `token`, `password/passwd/pwd/secret`). Nunca se conserva la
//!   versión original de un mensaje redactado.
//! - El contenido del buffer es **solo texto**: nunca se interpreta, evalúa
//!   ni ejecuta nada de lo que contienen los registros.
//! - Los límites de contenido acotan lo almacenado, no el consumo total de
//!   memoria del proceso; esta capa no afirma nada sobre este último.
//! - Secuencias, marcas de descartes y truncamientos permiten detectar
//!   discontinuidades; tras `clear` las secuencias **no se reutilizan**.

// Aviso acotado a este módulo: hay API preparada (p. ej. límites propios,
// `after`, severidad explícita) sin consumidor directo todavía; no debe
// confundirse con código muerto, pero tampoco usarse «porque sí».
#![allow(dead_code)]

use std::borrow::Cow;
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Registros máximo en el buffer (límite inicial del proyecto).
pub const DEFAULT_MAX_RECORDS: usize = 2_000;
/// Suma de bytes de mensajes almacenados (límite inicial del proyecto).
pub const DEFAULT_TOTAL_BYTES: usize = 4 * 1024 * 1024;
/// Bytes máximos del mensaje de un solo registro.
pub const DEFAULT_RECORD_BYTES: usize = 16 * 1024;
/// Bytes máximos de una línea en ensamblado antes de truncar y descartar el
/// resto de esa línea física (memoria de ensamblado acotada).
pub const DEFAULT_MAX_LINE_BYTES: usize = 32 * 1024;

/// Sustituye al valor de un secreto reconocido.
pub const REDACTION_MARKER: &str = "[REDACTADA]";

/// De dónde viene el registro. `Stderr` **no** implica error.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogSource {
    /// Conducto stdout del proceso hijo.
    Stdout,
    /// Conducto stderr del proceso hijo (muchos motores escriben ahí info y
    /// progreso normal; la severidad se deduce del texto, no del canal).
    Stderr,
    /// Evento generado por la propia capa de procesos (no proviene del hijo).
    Supervisor,
}

/// Severidad deducible o declarada del registro.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LogSeverity {
    /// Mensaje informativo (prefijos `info`, `notice`, `debug`, `trace`).
    Info,
    /// Prefijo `warn` / `warning`.
    Warning,
    /// Prefijo `error`, `fatal`, `panic`, `critical`.
    Error,
    /// Sin indicios suficientes para clasificar.
    Unknown,
}

/// Un registro almacenado en el buffer. Inmutable una vez creado.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogRecord {
    /// Secuencia monotónica global del buffer: nunca se reutiliza, ni tras
    /// `clear`. Sirve para consultar «todo lo posterior a N».
    pub sequence: u64,
    /// Momento de registro (epoch en milisegundos, UTC).
    pub timestamp_ms: u64,
    /// Generación de ejecución del proceso asociado (ver supervisor).
    pub generation: u64,
    pub source: LogSource,
    pub severity: LogSeverity,
    /// Mensaje ya sanitizado (ANSI y controles retirados) y redactado.
    /// La versión original no se conserva en ningún sitio.
    pub message: String,
    /// `true` si el contenido se cortó por un límite (línea o registro).
    pub truncated: bool,
}

// ---------------------------------------------------------------------------
// Ensamblador de líneas
// ---------------------------------------------------------------------------

/// Una línea completada por [`LineAssembler`] ya sanitizada y decodificada.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssembledLine {
    /// Texto limpio (ANSI y caracteres de control retirados; bytes UTF-8
    /// inválidos sustituidos por el carácter de reemplazo).
    pub text: String,
    /// `true` si la línea física superaba el límite de ensamblado y se
    /// descartó parte de ella.
    pub truncated: bool,
}

/// Ensamblador incremental de líneas a partir de fragmentos de bytes.
///
/// Estado acotado: como máximo `max_line_bytes` pendientes, **incluso si el
/// productor nunca envía un salto de línea**. Al alcanzar el límite, se emite
/// lo ensamblado marcado como truncado y se descarta el resto de esa línea
/// física hasta el siguiente `\n` (no se guarda el excedente).
///
/// Decisiones:
/// - El separador de línea es `\n` (LF); `\r` antes se retira como carácter
///   de control, por lo que CRLF y CR sueltos quedan limpios. No se admite
///   CR como separador propio (documentado: los conductos de Windows emiten
///   LF o CRLF).
/// - El UTF-8 no se decodifica hasta cerrar la línea, así que un carácter
///   multibyte partido entre lecturas se reconstruye solo.
/// - Los bytes UTF-8 inválidos no abortan: se decodifican «lossy».
pub struct LineAssembler {
    max_line_bytes: usize,
    /// Bytes de la línea en curso (siempre `len() <= max_line_bytes`).
    pending: Vec<u8>,
    /// La línea en curso ya se emitió truncada: se ignora todo hasta el `\n`.
    skipping: bool,
}

impl Default for LineAssembler {
    fn default() -> Self {
        Self::new()
    }
}

impl LineAssembler {
    pub fn new() -> Self {
        Self::with_max_line_bytes(DEFAULT_MAX_LINE_BYTES)
    }

    pub fn with_max_line_bytes(max_line_bytes: usize) -> Self {
        Self {
            max_line_bytes: max_line_bytes.max(1),
            pending: Vec::new(),
            skipping: false,
        }
    }

    pub fn max_line_bytes(&self) -> usize {
        self.max_line_bytes
    }

    /// Bytes en ensamblado ahora mismo. Nunca supera `max_line_bytes()`.
    pub fn pending_bytes(&self) -> usize {
        self.pending.len()
    }

    /// Descarta la línea en curso (p. ej. al morir el productor).
    pub fn reset(&mut self) {
        self.pending.clear();
        self.skipping = false;
    }

    /// Aporta un fragmento de bytes y devuelve las líneas completadas.
    /// Vaciar el pipe (`Ok(0)`/EOF) no es aquí responsabilidad de esta capa.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<AssembledLine> {
        let mut out = Vec::new();
        let mut offset = 0;
        while offset < chunk.len() {
            let rest = &chunk[offset..];
            // Separar la siguiente línea física (todo hasta `\n`, exclusive).
            let (body, has_newline) = match rest.iter().position(|&b| b == b'\n') {
                Some(pos) => (&rest[..pos], true),
                None => (rest, false),
            };
            if self.skipping {
                // Excedente de una línea ya emitida truncada: se descarta.
                if has_newline {
                    self.skipping = false;
                }
            } else if body.len() <= self.max_line_bytes - self.pending.len() {
                self.pending.extend_from_slice(body);
                if has_newline {
                    self.flush_line(&mut out);
                }
            } else {
                // Caben hasta el límite: se emite ya lo que cabe, truncada, y
                // se descarta el resto de la línea física hasta el `\n`. Esto
                // garantiza progreso acotado aunque el productor nunca envíe
                // saltos de línea (barras de progreso que solo usan CR).
                let room = self.max_line_bytes - self.pending.len();
                self.pending.extend_from_slice(&body[..room]);
                self.flush_line_truncated(&mut out);
                self.skipping = !has_newline;
            }
            offset += if has_newline {
                body.len() + 1
            } else {
                body.len()
            };
        }
        out
    }

    /// Emite la última línea si no terminaba en `\n`, y deja el ensamblador
    /// listo para una nueva fuente. Con estado vacío no devuelve nada.
    pub fn finish(&mut self) -> Vec<AssembledLine> {
        let mut out = Vec::new();
        if !self.pending.is_empty() {
            self.flush_line(&mut out);
        }
        self.skipping = false;
        out
    }

    /// Emite la línea en curso (aunque esté vacía: `\n\n` son dos líneas) y
    /// reinicia el estado de ensamblado.
    fn flush_line(&mut self, out: &mut Vec<AssembledLine>) {
        let bytes = std::mem::take(&mut self.pending);
        self.skipping = false;
        out.push(AssembledLine {
            text: sanitize_and_decode(&bytes),
            truncated: false,
        });
    }

    /// Como [`flush_line`] pero marcando el truncamiento; solo tiene sentido
    /// con `pending` no vacío (el límite es ≥ 1 byte, así que siempre lo está).
    fn flush_line_truncated(&mut self, out: &mut Vec<AssembledLine>) {
        let bytes = std::mem::take(&mut self.pending);
        out.push(AssembledLine {
            text: sanitize_and_decode(&bytes),
            truncated: true,
        });
    }
}

/// Retira secuencias ANSI y caracteres de control a nivel de bytes (nunca
/// parte caracteres UTF-8 multibyte: solo retira ASCII) y decodifica «lossy».
fn sanitize_and_decode(bytes: &[u8]) -> String {
    let clean = strip_controls_and_ansi(bytes);
    String::from_utf8_lossy(&clean).into_owned()
}

/// Deja solo: tabuladores, imprimibles ASCII y bytes ≥ 0x80 (partes de UTF-8).
/// Retira ESC y sus secuencias (CSI, OSC y de dos/tres caracteres), el resto
/// de controles C0 y DEL. Una secuencia sin terminator se retira hasta el
/// final de la línea (su longitud sigue acotada por `max_line_bytes`).
fn strip_controls_and_ansi(bytes: &[u8]) -> Cow<'_, [u8]> {
    let mut clean = false; // se copia solo si hay algo que limpiar
    for &b in bytes {
        if b == 0x1B || b == 0x7F || (b < 0x20 && b != b'\t') {
            clean = true;
            break;
        }
    }
    if !clean {
        return Cow::Borrowed(bytes);
    }
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == 0x1B {
            // ESC: se consume la secuencia entera (se retira).
            i += esc_sequence_len(&bytes[i..]);
            continue;
        }
        if b == b'\t' {
            out.push(b);
        } else if b >= 0x20 && b != 0x7F {
            out.push(b);
        }
        // C0 (salvo tab), DEL: retirados.
        i += 1;
    }
    Cow::Owned(out)
}

/// Longitud en bytes de una secuencia de escape que empieza en `bytes[0]`
/// (`0x1B`). Si no hay secuencia reconocible, consume solo el ESC (1).
fn esc_sequence_len(bytes: &[u8]) -> usize {
    debug_assert_eq!(bytes[0], 0x1B);
    if bytes.len() < 2 {
        return 1;
    }
    match bytes[1] {
        // CSI: ESC [ params(0x30-0x3F) intermedios(0x20-0x2F) final(0x40-0x7E)
        b'[' => {
            let mut j = 2;
            while j < bytes.len() {
                if (0x40..=0x7E).contains(&bytes[j]) {
                    return j + 1;
                }
                j += 1;
            }
            bytes.len() // sin terminator hasta el final de línea
        }
        // OSC: ESC ] ... BEL o ST (ESC \)
        b']' => {
            let mut j = 2;
            while j < bytes.len() {
                if bytes[j] == 0x07 {
                    return j + 1;
                }
                if bytes[j] == 0x1B && j + 1 < bytes.len() && bytes[j + 1] == b'\\' {
                    return j + 2;
                }
                j += 1;
            }
            bytes.len()
        }
        // Secuencias de dos caracteres (p. ej. ESC K) y prefijos de juego de
        // caracteres (ESC ( B): consume hasta 3 bytes.
        _ if (0x40..=0x7E).contains(&bytes[1]) => 2,
        _ if (0x20..=0x2F).contains(&bytes[1]) => bytes.len().min(3),
        // ESC seguido de control: se retira solo el ESC (el control caerá
        // después en el filtro de C0).
        _ => 1,
    }
}

// ---------------------------------------------------------------------------
// Severidad
// ---------------------------------------------------------------------------

/// Heurística **conservadora**: clasifica solo por la primera palabra
/// alfabética de la línea (ignora puntuación y prefijos numéricos tipo
/// `[ERROR]`, `ERROR[0123]`). Sin indicios ⇒ `Unknown`.
///
/// No depende del canal: stderr no implica error (muchos motores escriben
/// progreso normal por stderr). El origen y el llamante pueden fijar la
/// severidad explícitamente con [`LogBuffer::push_with_severity`].
pub fn infer_severity(message: &str) -> LogSeverity {
    let first = message.split_whitespace().next().unwrap_or("");
    let word: String = first
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    match word.as_str() {
        "error" | "fatal" | "panic" | "critical" | "crit" => LogSeverity::Error,
        "warn" | "warning" => LogSeverity::Warning,
        "info" | "information" | "notice" | "debug" | "trace" => LogSeverity::Info,
        _ => LogSeverity::Unknown,
    }
}

// ---------------------------------------------------------------------------
// Redacción de secretos
// ---------------------------------------------------------------------------

/// Palabras clave cuyo valor asociado se redacta (`token`, `password`…).
const SECRET_KEYS: &[&str] = &[
    "api_key",
    "api-key",
    "apikey",
    "authorization",
    "auth",
    "bearer",
    "token",
    "access_token",
    "refresh_token",
    "client_secret",
    "secret",
    "password",
    "passwd",
    "pwd",
];

/// Valor mínimo de caracteres tras `sk-` para redactar la clave.
const SK_MIN_REMAINDER: usize = 16;

/// Sustituye por [`REDACTION_MARKER`] los valores asociados a secretos
/// reconocibles: claves con prefijo `sk-…`, y pares
/// `clave[ :=]valor` / `clave valor` (authorization, bearer, token,
/// api key, password/passwd/pwd/secret).
///
/// **Conservadora y deliberadamente imperfecta**: no pretende detectar todo
/// secreto posible (no busca en cadenas opacas ni formatos propios de cada
/// motor). Documentado para no afirmar cobertura total. La llamada recibe el
/// texto y devuelve el resultado: el original nunca se almacena aquí.
pub fn redact_secrets(message: &str) -> Cow<'_, str> {
    let bytes = message.as_bytes();
    let mut out: Option<Vec<u8>> = None; // se copia solo si hay que redactar
    let mut i = 0;
    let mut pos = 0; // bytes copiados ya a `out`
    while i < bytes.len() {
        // En `sk-…` se redacta la clave entera (offset 0); en los pares
        // `clave[ :=]valor` solo el valor: el nombre del campo ayuda a leer
        // el registro y nunca contiene el secreto.
        let span = match sk_key_span(bytes, i) {
            Some(len) => Some((0, len)),
            None => secret_value_span(bytes, i),
        };
        if let Some((value_off, value_len)) = span {
            let buf = out.get_or_insert_with(|| Vec::with_capacity(message.len()));
            buf.extend_from_slice(&bytes[pos..i + value_off]);
            buf.extend_from_slice(REDACTION_MARKER.as_bytes());
            i += value_off + value_len;
            pos = i;
            continue;
        }
        i += 1;
    }
    match out {
        None => Cow::Borrowed(message),
        Some(mut buf) => {
            // Cola final: el bucle copia lo no redactado al encontrar el
            // siguiente secreto; aquí va lo que hay tras el último.
            buf.extend_from_slice(&bytes[pos..]);
            // `message` es UTF-8 válido y la marca es ASCII: resultado válido.
            String::from_utf8(buf)
                .expect("marcas de redacción ASCII sobre texto UTF-8")
                .into()
        }
    }
}

/// Span de una clave `sk-…` que empieza en `i`, o `None`.
fn sk_key_span(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes[i..].len() < 4
        || !bytes[i..i + 3].eq_ignore_ascii_case(b"sk-")
        || !bytes[i + 3].is_ascii_alphanumeric()
    {
        return None;
    }
    // Contorno por la izquierda: no dentro de un identificador.
    if i > 0 && bytes[i - 1].is_ascii_alphanumeric() {
        return None;
    }
    let mut j = i + 3;
    while j < bytes.len()
        && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-' || bytes[j] == b'_')
    {
        j += 1;
    }
    if j - (i + 3) >= SK_MIN_REMAINDER {
        Some(j - i)
    } else {
        None
    }
}

/// Longitud de `clave[ :=]valor` o `clave valor` si en `i` empieza una
/// palabra clave de secreto completa y le sigue un valor. Devuelve
/// `(offset_del_valor_desde_i, longitud_del_valor)`, o `None`.
fn secret_value_span(bytes: &[u8], i: usize) -> Option<(usize, usize)> {
    for key in SECRET_KEYS {
        let kb = key.as_bytes();
        if bytes[i..].len() < kb.len() || !bytes[i..i + kb.len()].eq_ignore_ascii_case(kb) {
            continue;
        }
        // La palabra clave debe ser un término completo…
        if i > 0 {
            let prev = bytes[i - 1];
            // «x-api-key» sí cuenta (el guion es separador de tokens HTTP);
            // pero no «myapikey» ni «la-clave-api» al uso: se acepta si el
            // prefijo delimitado por separadores termina en la clave.
            let preceded_by_separator = !prev.is_ascii_alphanumeric();
            if !preceded_by_separator {
                continue;
            }
        }
        let after_key = i + kb.len();
        if after_key < bytes.len() {
            let next = bytes[after_key];
            if next.is_ascii_alphanumeric() {
                continue; // p. ej. «tokenizer», «passwordlength»
            }
        }
        // …y le sigue un valor: tras separadores opcionales (`:` `=` y
        // espacios) o tras espacios directos («Bearer abc»).
        let mut j = after_key;
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        let mut value_start = j;
        if j < bytes.len() && (bytes[j] == b':' || bytes[j] == b'=') {
            j += 1;
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                j += 1;
            }
            value_start = j;
        } else if value_start == after_key
            && !(after_key < bytes.len() && matches!(bytes[after_key], b' ' | b'\t'))
        {
            return None; // «token=» con valor vacío → None; «token» solo → None
        }
        if value_start == after_key {
            // Sin separador ni espacio intermedio (p. ej. «token,»): no hay valor.
            return None;
        }
        let value_len = value_span(bytes, value_start)?;
        let mut total_valor = value_len;
        // Si el valor era él mismo una palabra clave (p. ej. «Bearer» dentro
        // de «Authorization: Bearer <token>»), el valor real sigue a
        // continuación: se extiende el valor para no dejar el token a la vista.
        let value = &bytes[value_start..value_start + value_len];
        let value_es_clave = [
            b"bearer".as_slice(),
            b"token".as_slice(),
            b"auth".as_slice(),
            b"secret".as_slice(),
        ]
        .iter()
        .any(|kw| value.eq_ignore_ascii_case(kw));
        if value_es_clave {
            let pos_valor = value_start + value_len;
            let mut j = pos_valor;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b':' | b'=') {
                j += 1;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
            }
            if j > pos_valor {
                if let Some(extra) = value_span(bytes, j) {
                    total_valor += (j - pos_valor) + extra;
                }
            }
        }
        return Some((value_start - i, total_valor));
    }
    None
}

/// Longitud del valor que empieza en `start`: hasta un separador, o entre
/// comillas completas. `None` si no hay valor.
fn value_span(bytes: &[u8], start: usize) -> Option<usize> {
    if start >= bytes.len() {
        return None;
    }
    let quote = bytes[start];
    if quote == b'"' || quote == b'\'' || quote == b'`' {
        // Valor entrecomillado: hasta la comilla de cierre (o final).
        let mut j = start + 1;
        while j < bytes.len() && bytes[j] != quote {
            j += 1;
        }
        let end = (j + 1).min(bytes.len());
        if end - start <= 1 {
            return None; // comilla vacía: no hay secreto
        }
        return Some(end - start);
    }
    let mut j = start;
    while j < bytes.len() {
        let b = bytes[j];
        if b.is_ascii_whitespace()
            || matches!(
                b,
                b',' | b';' | b'"' | b'\'' | b'`' | b')' | b']' | b'}' | b'<' | b'>'
            )
        {
            break;
        }
        j += 1;
    }
    if j == start { None } else { Some(j - start) }
}

// ---------------------------------------------------------------------------
// Buffer circular
// ---------------------------------------------------------------------------

/// Límites del [`LogBuffer`]. Acotan el **contenido almacenado**, no la
/// memoria total del proceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogBufferLimits {
    pub max_records: usize,
    pub total_bytes: usize,
    pub record_bytes: usize,
}

impl Default for LogBufferLimits {
    fn default() -> Self {
        Self {
            max_records: DEFAULT_MAX_RECORDS,
            total_bytes: DEFAULT_TOTAL_BYTES,
            record_bytes: DEFAULT_RECORD_BYTES,
        }
    }
}

impl LogBufferLimits {
    /// Evita límites degenerados (0) que harían impossible almacenar nada
    /// y provocarían descartes en bucle en cada inserción.
    fn normalized(self) -> Self {
        Self {
            max_records: self.max_records.max(1),
            total_bytes: self.total_bytes.max(1),
            record_bytes: self.record_bytes.max(1),
        }
    }
}

/// Filtro/acotador para [`LogBuffer::query`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LogQuery {
    /// Solo registros con `sequence > after`.
    pub after: Option<u64>,
    pub generation: Option<u64>,
    pub source: Option<LogSource>,
    pub severity: Option<LogSeverity>,
    /// Máximo de registros devueltos; el buffer lo acota además a
    /// `max_records`.
    pub limit: usize,
}

/// Copia acotada de los registros de una generación con los indicadores de
/// integridad que necesita un consumidor que va a analizarlos sin volver a
/// tocar el buffer (Fase 2.1D.3D.3, consultas de diagnóstico del supervisor).
///
/// Los contadores `dropped_records`, `cleared_records` y `truncated_records`
/// son **globales** del buffer: este no los lleva por generación, así que el
/// consumidor debe tratarlos como discontinuidad *posible* de cualquier
/// evidencia, no como hechos atribuibles a esta generación. Es deliberado:
/// mejor señalar la duda real que fingir una precisión que el buffer no
/// tiene. La marca por registro (`LogRecord::truncated`) sí es exacta y sigue
/// viajando con cada registro copiado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerationSnapshot {
    pub generation: u64,
    /// Registros de la generación aún presentes en el buffer, en orden de
    /// inserción. Texto ya saneado y redactado: nunca hay secretos.
    pub records: Vec<LogRecord>,
    /// Total de registros de la generación presentes al copiar. Puede ser
    /// mayor que `records.len()` si `limit` cortó la copia.
    pub total_in_generation: usize,
    /// `true` si el límite de la copia dejó registros de la generación fuera.
    pub snapshot_capped: bool,
    /// Descartes globales por saturación ([`LogBuffer::dropped_records`]).
    pub dropped_records: u64,
    /// Registros perdidos por limpiezas ([`LogBuffer::cleared_records`]).
    pub cleared_records: u64,
    /// Truncamientos globales ([`LogBuffer::truncated_records`]).
    pub truncated_records: u64,
}

impl GenerationSnapshot {
    /// `true` si el buffer ha perdido registros en cualquier momento: la
    /// evidencia copiada puede estar incompleta y la ausencia de hallazgos no
    /// puede afirmarse como «el proceso no reportó errores».
    pub fn discontinuity(&self) -> bool {
        self.dropped_records > 0 || self.cleared_records > 0
    }
}

/// Buffer circular de registros con dobles límites y consultas acotadas.
///
/// Los límites se aplican **simultáneamente**: al superar cualquiera de los
/// dos globales se eliminan los registros más antiguos hasta cumplir ambos.
/// Los identificadores de secuencia no se reutilizan nunca, ni tras `clear`,
/// lo que permite detectar discontinuidades por descartes o limpiezas.
///
/// No es `Sync`: se concibe para un hilo lector dedicado o protegido por el
/// mutex del futuro supervisor (igual que el resto del estado).
pub struct LogBuffer {
    limits: LogBufferLimits,
    records: VecDeque<LogRecord>,
    /// Suma de `message.len()` de lo almacenado (no incluye overhead de la
    /// estructura: es un límite de contenido, no una medida de RSS).
    total_bytes: usize,
    next_sequence: u64,
    dropped_records: u64,
    truncated_records: u64,
    cleared_records: u64,
    last_stored_sequence: Option<u64>,
}

impl Default for LogBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl LogBuffer {
    pub fn new() -> Self {
        Self::with_limits(LogBufferLimits::default())
    }

    pub fn with_limits(limits: LogBufferLimits) -> Self {
        Self {
            limits: limits.normalized(),
            records: VecDeque::new(),
            total_bytes: 0,
            // Secuencia 0 queda reservada como «sin registros previos».
            next_sequence: 1,
            dropped_records: 0,
            truncated_records: 0,
            cleared_records: 0,
            last_stored_sequence: None,
        }
    }

    pub fn limits(&self) -> LogBufferLimits {
        self.limits
    }

    /// Inserta un registro deduciendo la severidad del texto ([`infer_severity`]).
    pub fn push(&mut self, generation: u64, source: LogSource, message: &str) -> u64 {
        let severity = infer_severity(message);
        self.push_with_severity(generation, source, severity, message)
    }

    /// Inserta una línea ya ensamblada por [`LineAssembler`] propagando su
    /// bandera `truncated`: si la línea física superó el límite de ensamblado,
    /// el registro queda marcado como truncado aunque el mensaje quepa entero
    /// en el límite por registro (parte de la línea se perdió al ensamblar).
    ///
    /// La severidad se deduce del texto (`infer_severity`), como en [`push`].
    pub fn push_line(&mut self, generation: u64, source: LogSource, line: &AssembledLine) -> u64 {
        let severity = infer_severity(&line.text);
        self.push_truncated(generation, source, severity, &line.text, line.truncated)
    }

    /// Inserta un registro con severidad explícita (eventos del supervisor, o
    /// mensajes que el llamante ya haya clasificado).
    ///
    /// Aplica, en este orden: saneado (ANSI/controles), redacción de secretos,
    /// límite por registro y límites globales (descarte del más antiguo).
    pub fn push_with_severity(
        &mut self,
        generation: u64,
        source: LogSource,
        severity: LogSeverity,
        message: &str,
    ) -> u64 {
        self.push_truncated(generation, source, severity, message, false)
    }

    /// Variante interna de [`push_with_severity`] que acepta una marca
    /// `line_truncated` previa: `true` cuando el contenido llegó ya truncado
    /// de una fase anterior (p. ej. el ensamblado de línea). El registro se
    /// marca truncado si llega truncado por cualquiera de las dos vías.
    pub fn push_truncated(
        &mut self,
        generation: u64,
        source: LogSource,
        severity: LogSeverity,
        message: &str,
        line_truncated: bool,
    ) -> u64 {
        let cleaned = sanitize_str(message);
        let redacted = redact_secrets(&cleaned);
        let mut message = redacted.into_owned();
        let mut truncated = line_truncated;
        if message.len() > self.limits.record_bytes {
            let mut end = self.limits.record_bytes;
            while end > 0 && !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
            truncated = true;
        }
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        let bytes = message.len();
        if truncated {
            self.truncated_records += 1;
        }
        self.last_stored_sequence = Some(sequence);
        self.total_bytes += bytes;
        self.records.push_back(LogRecord {
            sequence,
            timestamp_ms: now_ms(),
            generation,
            source,
            severity,
            message,
            truncated,
        });
        self.evict_overflow();
        sequence
    }

    /// Descarta del frente hasta cumplir ambos límites globales a la vez.
    fn evict_overflow(&mut self) {
        while self.records.len() > self.limits.max_records
            || self.total_bytes > self.limits.total_bytes
        {
            match self.records.pop_front() {
                Some(old) => {
                    self.total_bytes -= old.message.len();
                    self.dropped_records += 1;
                }
                None => break,
            }
        }
    }

    /// Registros almacenados ahora.
    /// Secuencia que llevará el próximo registro.
    pub fn next_sequence(&self) -> u64 {
        self.next_sequence
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Suma de bytes de mensaje almacenados (contenido, no RSS).
    pub fn stored_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn dropped_records(&self) -> u64 {
        self.dropped_records
    }

    pub fn truncated_records(&self) -> u64 {
        self.truncated_records
    }

    pub fn cleared_records(&self) -> u64 {
        self.cleared_records
    }

    /// Secuencia del registro más antiguo aún almacenado.
    pub fn first_sequence(&self) -> Option<u64> {
        self.records.front().map(|r| r.sequence)
    }

    /// Secuencia del último registro insertado alguna vez (aunque se haya
    /// descartado o limpiado ya).
    pub fn last_sequence(&self) -> Option<u64> {
        self.last_stored_sequence
    }

    /// `true` si han desaparecido registros que el buffer prometía conservar
    /// (por descartes de capacidad o por limpiezas). Las secuencias no se
    /// reutilizan, así que un consumidor detecta el hueco comparando
    /// secuencias; este método es el aviso rápido.
    pub fn has_discontinuity(&self) -> bool {
        self.dropped_records > 0 || self.cleared_records > 0
    }

    /// Los `limit` registros más recientes, en orden de inserción.
    /// El resultado está acotado a `min(limit, max_records)`.
    pub fn recent(&self, limit: usize) -> Vec<LogRecord> {
        let mut query = LogQuery::default();
        query.limit = limit;
        self.query(&query)
    }

    /// Registros con `sequence > after`, en orden de inserción y acotados.
    pub fn after(&self, sequence: u64, limit: usize) -> Vec<LogRecord> {
        let mut query = LogQuery::default();
        query.after = Some(sequence);
        query.limit = limit;
        self.query(&query)
    }

    /// Consulta combinada con filtros opcionales. Como máximo devuelve
    /// `min(query.limit, max_records)` registros (los más recientes que
    /// cumplen, devueltos en orden de inserción).
    pub fn query(&self, query: &LogQuery) -> Vec<LogRecord> {
        let cap = query.limit.min(self.limits.max_records);
        if cap == 0 {
            return Vec::new();
        }
        let matched: Vec<&LogRecord> = self
            .records
            .iter()
            .filter(|r| {
                query.after.is_none_or(|a| r.sequence > a)
                    && query.generation.is_none_or(|g| r.generation == g)
                    && query.source.is_none_or(|s| r.source == s)
                    && query.severity.is_none_or(|s| r.severity == s)
            })
            .collect();
        // Devolver los más recientes dentro del cap, pero en orden de inserción.
        let start = matched.len().saturating_sub(cap);
        matched.into_iter().skip(start).cloned().collect()
    }

    /// Copia acotada de los registros de una generación ([`GenerationSnapshot`],
    /// Fase 2.1D.3D.3). El llamante obtiene el resultado por valor y puede
    /// analizarlo **fuera** del mutex que protegía el buffer: este método solo
    /// copia, nunca interpreta ni retiene nada. Devuelve como máximo
    /// `min(limit, max_records)` registros (los más recientes de la
    /// generación, en orden de inserción) y nunca registros de otras
    /// generaciones.
    pub fn snapshot_generation(&self, generation: u64, limit: usize) -> GenerationSnapshot {
        let matched: Vec<&LogRecord> = self
            .records
            .iter()
            .filter(|r| r.generation == generation)
            .collect();
        let total_in_generation = matched.len();
        let cap = limit.min(self.limits.max_records);
        let start = total_in_generation.saturating_sub(cap);
        let records: Vec<LogRecord> = matched.into_iter().skip(start).cloned().collect();
        GenerationSnapshot {
            generation,
            snapshot_capped: total_in_generation > records.len(),
            records,
            total_in_generation,
            dropped_records: self.dropped_records,
            cleared_records: self.cleared_records,
            truncated_records: self.truncated_records,
        }
    }

    /// Generaciones presentes en el buffer, sin duplicados y en orden
    /// ascendente (los registros están en orden de inserción y las
    /// generaciones del supervisor nunca retroceden, así que una única pasada
    /// las ordena). Coste O(`len`) y salida acotada.
    pub fn generations(&self) -> Vec<u64> {
        let mut out: Vec<u64> = Vec::new();
        for r in &self.records {
            if out.last() != Some(&r.generation) {
                out.push(r.generation);
            }
        }
        out
    }

    /// Vacía el contenido. Las secuencias **no** se reinician: la siguiente
    /// inserción continúa la numeración, de modo que ningún consumidor que
    /// recuerde una secuencia antigua puede recibir registros ya vistos con
    /// ese mismo identificador.
    pub fn clear(&mut self) {
        self.cleared_records += self.records.len() as u64;
        self.records.clear();
        self.total_bytes = 0;
    }
}

/// Momento actual en epoch ms (UTC). Un reloj anterior al epoch devuelve 0.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Saneado equivalente al de una línea ensamblada, para mensajes que no
/// pasan por el [`LineAssembler`] (p. ej. eventos del supervisor).
fn sanitize_str(message: &str) -> Cow<'_, str> {
    match strip_controls_and_ansi(message.as_bytes()) {
        Cow::Borrowed(b) => Cow::Borrowed(std::str::from_utf8(b).unwrap_or(message)),
        // El `bytes` aquí es local: hay que poseer el texto, no prestarlo.
        Cow::Owned(bytes) => String::from_utf8_lossy(&bytes).into_owned().into(),
    }
}

// Nota Git: el `.gitignore` de plantilla ignora cualquier ruta llamada
// `logs`, lo que ocultaría un subdirectorio `logs/`. El módulo de pruebas
// vive por eso en `logs_tests.rs` (plano) y se declara con `#[path]`.
#[cfg(test)]
#[path = "logs_tests.rs"]
mod tests;
