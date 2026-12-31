//! Parser SSE incremental, puro y sin red (Fase 2.1E.3B.2).
//!
//! Consume fragmentos crudos de bytes tal como llegan del transporte (cualquier
//! tamaño de lectura, cualquier punto de corte) y entrega los `data:` de cada
//! evento SSE completo. No conoce HTTP ni el contrato de Basalt: solo el
//! formato `data: {json}\n\n` verificado de la API del motor (lectura de las
//! fuentes de `serve/`, solo lectura).
//!
//! Garantías de esta capa:
//! - **Fragmentación arbitraria**: un evento, una línea o un carácter UTF-8
//!   pueden partirse entre lecturas cualesquiera. Los bytes se acumulan y una
//!   línea se procesa solo al llegar su `\n`; como ningún byte de continuación
//!   UTF-8 puede valer `0x0A`, una línea completa es siempre UTF-8 completo
//!   (misma decisión de diseño que `LineAssembler` en `processes/logs.rs`).
//! - **Múltiples eventos por lectura**: se extraen todas las líneas completas
//!   de cada fragmento, en orden.
//! - **LF y CRLF**: `\n` separa; la `\r` final de CRLF se descarta. CR suelta
//!   no es separadora (precedente del proyecto: los conductos y APIs locales
//!   emiten LF/CRLF).
//! - **Comentarios**: las líneas `:` (p. ej. `: keep-alive` de Basalt) se
//!   ignoran; no generan evento.
//! - **Memoria acotada**: longitud máxima por línea física y acumulado máximo
//!   del `data` de un evento. Al superarlas se devuelve `Err` y el flujo se
//!   abandona; jamás se acumula sin tope.
//! - **Orden**: los eventos se entregan en el orden en que el servidor los
//!   emitió.

/// Longitud máxima (en bytes) de una línea física del flujo SSE.
pub const MAX_LINE_BYTES: usize = 256 * 1024;
/// Bytes máximos del `data` acumulado de un solo evento SSE.
pub const MAX_EVENT_DATA_BYTES: usize = 512 * 1024;

/// Fallo de protocolo SSE: el flujo no es (o no cabe en) lo admitido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseProtocolError {
    /// Una línea física superó [`MAX_LINE_BYTES`] sin terminar.
    LineTooLong,
    /// El `data` de un evento superó [`MAX_EVENT_DATA_BYTES`].
    EventTooLarge,
    /// Una línea completa no es UTF-8 válido: el flujo es basura.
    InvalidUtf8,
}

/// Un evento SSE completo: el contenido de sus campos `data:` unidos con `\n`
/// (contrato SSE). Los eventos formados solo por comentarios no producen nada.
pub type SseEvent = String;

/// Parser incremental: `push` fragmentos crudos, recoge eventos completos.
#[derive(Debug)]
pub struct SseParser {
    /// Bytes pendientes desde la última línea completa (siempre < MAX_LINE_BYTES).
    pending: Vec<u8>,
    /// Campos `data` del evento en curso, vacíos entre eventos.
    data_lines: Vec<String>,
    /// Bytes de `data` acumulados del evento en curso (control de límite).
    data_bytes: usize,
}

impl SseParser {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            data_lines: Vec::new(),
            data_bytes: 0,
        }
    }

    /// Alimenta un fragmento crudo de bytes (de cualquier tamaño, cortado en
    /// cualquier punto). Entrega, en orden, los eventos SSE completos que el
    /// fragmento permite cerrar. `Err` si el flujo viola el protocolo o los
    /// límites: el llamador debe abandonar el flujo.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, SseProtocolError> {
        let mut events: Vec<SseEvent> = Vec::new();
        self.pending.extend_from_slice(bytes);
        // Extraer todas las líneas terminadas en `\n` que haya en el búfer.
        while let Some(position) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line = self.pending[..position].to_vec();
            self.pending.drain(..position + 1);
            if line.len() > MAX_LINE_BYTES {
                return Err(SseProtocolError::LineTooLong);
            }
            self.consume_line(&line, &mut events)?;
        }
        // Lo pendiente es una línea incompleta: acotada o fuera de protocolo.
        if self.pending.len() > MAX_LINE_BYTES {
            return Err(SseProtocolError::LineTooLong);
        }
        Ok(events)
    }

    /// Procesa una línea física completa (sin su `\n` final).
    fn consume_line(
        &mut self,
        line: &[u8],
        events: &mut Vec<SseEvent>,
    ) -> Result<(), SseProtocolError> {
        // CRLF: retirar la `\r` final antes de interpretar.
        let line = match line.split_last() {
            Some((b'\r', rest)) => rest,
            _ => line,
        };
        if line.is_empty() {
            // Línea en blanco: fin de evento.
            if self.data_bytes > 0 {
                let joined = self.data_lines.join("\n");
                events.push(joined);
            }
            self.data_lines.clear();
            self.data_bytes = 0;
            return Ok(());
        }
        if line[0] == b':' {
            // Comentario (p. ej. `: keep-alive`): se ignora.
            return Ok(());
        }
        // Campo `nombre: valor`; sin dos puntos, el valor es vacío.
        let (name, value) = match line.iter().position(|byte| *byte == b':') {
            Some(position) => {
                let name = &line[..position];
                let mut value = &line[position + 1..];
                // Un espacio tras los dos puntos no forma parte del valor.
                if value.first() == Some(&b' ') {
                    value = &value[1..];
                }
                (name, value)
            }
            None => (line, &line[..0]),
        };
        if name == b"data" {
            let value = std::str::from_utf8(value).map_err(|_| SseProtocolError::InvalidUtf8)?;
            self.data_bytes += value.len();
            if self.data_bytes > MAX_EVENT_DATA_BYTES {
                return Err(SseProtocolError::EventTooLarge);
            }
            self.data_lines.push(value.to_string());
        }
        // `event`, `id`, `retry` y campos desconocidos: ignorados — la API
        // verificada del motor solo usa `data`.
        Ok(())
    }
}

impl Default for SseParser {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(parser: &mut SseParser, text: &str) -> Vec<SseEvent> {
        parser.push(text.as_bytes()).expect("flujo válido")
    }

    fn feed_all(parser: &mut SseParser, parts: &[&str]) -> Vec<SseEvent> {
        let mut out = Vec::new();
        for part in parts {
            out.extend(feed(parser, part));
        }
        out
    }

    #[test]
    fn un_evento_completo_en_una_sola_lectura() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, "data: {\"a\":1}\n\n");
        assert_eq!(events, vec!["{\"a\":1}".to_string()]);
    }

    #[test]
    fn multiples_eventos_en_una_sola_lectura() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, "data: uno\n\ndata: dos\n\ndata: tres\n\n");
        assert_eq!(events, vec!["uno", "dos", "tres"]);
    }

    #[test]
    fn un_evento_fragmentado_en_cualquier_punto() {
        // Corte arbitrario: dentro del campo, del valor y del separador final.
        let mut parser = SseParser::new();
        assert_eq!(
            feed_all(&mut parser, &["data: bo", "rso", " "]),
            Vec::<SseEvent>::new()
        );
        assert_eq!(feed(&mut parser, "\n"), Vec::<SseEvent>::new()); // cierra la línea data, no el evento
        let events = feed(&mut parser, "\ndata: siguiente\n\n");
        assert_eq!(events, vec!["borso ", "siguiente"]);
    }

    #[test]
    fn una_lectura_puede_cerrar_un_evento_y_dejar_otro_a_medias() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, "data: primero\n\ndata: seg");
        assert_eq!(events, vec!["primero"]);
        let events = feed(&mut parser, "undo\n\n");
        assert_eq!(events, vec!["segundo"]);
    }

    #[test]
    fn crlf_se_acepta_igual_que_lf() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, "data: hola\r\n\r\ndata: adiós\r\n\r\n");
        assert_eq!(events, vec!["hola", "adiós"]);
    }

    #[test]
    fn mezclar_lf_y_crlf_en_el_mismo_flujo() {
        // LF, CRLF y línea en blanco CRLF conviviendo. Dos líneas `data`
        // consecutivas forman un único evento unido con \n (contrato SSE).
        let mut parser = SseParser::new();
        let events = feed(
            &mut parser,
            "data: a\ndata: b\r\n\ndata: c\r\n\r\ndata: d\n\n",
        );
        assert_eq!(events, vec!["a\nb", "c", "d"]);
    }

    #[test]
    fn caracter_utf8_fragmentado_entre_lecturas() {
        // «ñ» (2 bytes), «→» (3) y «🔥» (4) partido por la mitad: el parser
        // alimenta bytes crudos, así que un corte dentro de un carácter es
        // admisible y solo entrega el evento cuando llega el `\n` final.
        let mut parser = SseParser::new();
        let full = "data: ñ→漢🔥\n\n";
        let bytes = full.as_bytes();
        let cut = bytes.len() - 3; // dentro de los 4 bytes del 🔥
        assert_eq!(
            parser.push(&bytes[..cut]).expect("primer corte"),
            Vec::<SseEvent>::new(),
            "sin línea completa no hay evento"
        );
        let events = parser.push(&bytes[cut..]).expect("segundo corte");
        assert_eq!(events, vec!["ñ→漢🔥"]);
        // Y el peor caso: byte a byte.
        let mut parser = SseParser::new();
        let mut events = Vec::new();
        for part in bytes.windows(1) {
            events.extend(parser.push(part).expect("flujo válido"));
        }
        assert_eq!(events, vec!["ñ→漢🔥"]);
    }

    #[test]
    fn texto_espanol_y_unicode_se_conservan() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, "data: Ñoño — «¿cómo?», 漢字 → 🔥 🇪🇸\n\n");
        assert_eq!(events, vec!["Ñoño — «¿cómo?», 漢字 → 🔥 🇪🇸"]);
    }

    #[test]
    fn los_saltos_no_rompen_secuencias_utf8() {
        // Verificación del invariante usado por el parser: ningún byte de una
        // secuencia UTF-8 multibyte puede ser 0x0A, así que cortar por \n jamsi
        // parte un carácter.
        for code in 0x80u32..=0x10FFFF {
            if let Some(c) = char::from_u32(code) {
                assert!(
                    !c.encode_utf8(&mut [0u8; 4])
                        .bytes()
                        .any(|byte| byte == b'\n'),
                    "U+{code:04X} no debe contener 0x0A"
                );
            }
        }
    }

    #[test]
    fn los_comentarios_no_producen_evento() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, ": keep-alive\n\n");
        assert_eq!(events, Vec::<SseEvent>::new());
        // Comentario entre dos eventos legítimos: no los altera.
        let events = feed(&mut parser, "data: uno\n: keep-alive\ndata: dos\n\n");
        assert_eq!(events, vec!["uno\ndos"]);
    }

    #[test]
    fn multiplos_data_en_un_evento_se_unen_con_saltos() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, "data: línea1\ndata: línea2\n\n");
        assert_eq!(events, vec!["línea1\nlínea2"]);
    }

    #[test]
    fn el_espacio_tras_los_dos_puntos_no_es_valor() {
        let mut parser = SseParser::new();
        let events = feed(&mut parser, "data:con espacio\n\ndata: sin espacio\n\n");
        assert_eq!(events, vec!["con espacio", "sin espacio"]);
    }

    #[test]
    fn campos_desconocidos_se_ignoran() {
        let mut parser = SseParser::new();
        let events = feed(
            &mut parser,
            "event: delta\nid: 42\nretry: 1000\ndata: útil\n\n",
        );
        assert_eq!(events, vec!["útil"]);
    }

    #[test]
    fn un_evento_solo_de_comentarios_no_emite_nada() {
        let mut parser = SseParser::new();
        let mut events = feed(&mut parser, ": ping\n");
        events.extend(feed(&mut parser, "\n: ping\n\n"));
        assert_eq!(events, Vec::<SseEvent>::new());
    }

    #[test]
    fn lineas_largas_se_rechazan_sin_acumular() {
        let mut parser = SseParser::new();
        let noise = "x".repeat(MAX_LINE_BYTES + 1);
        let error = parser
            .push(format!("data: {noise}\n").as_bytes())
            .expect_err("la línea excede el límite");
        assert_eq!(error, SseProtocolError::LineTooLong);
        // Y el exceso llega también sin `\n` (fragmento suelto).
        let mut parser = SseParser::new();
        let error = parser
            .push(vec![b'y'; MAX_LINE_BYTES + 1].as_slice())
            .expect_err("línea incompleta gigante");
        assert_eq!(error, SseProtocolError::LineTooLong);
    }

    #[test]
    fn eventos_gigantes_se_rechazan() {
        let mut parser = SseParser::new();
        // Varias líneas `data` que, sumadas, superan el límite del evento.
        let chunk = "x".repeat(64 * 1024);
        let mut error = None;
        for _ in 0..9 {
            if let Err(found) = parser.push(format!("data: {chunk}\n").as_bytes()) {
                error = Some(found);
                break;
            }
        }
        // 9 × 64 KiB > 512 KiB → rechazo.
        assert_eq!(error, Some(SseProtocolError::EventTooLarge));
    }

    #[test]
    fn utf8_invalido_es_rechazado() {
        let mut parser = SseParser::new();
        let mut bytes = b"data: ok".to_vec();
        bytes.extend_from_slice(&[0xC3, 0x28]); // secuencia UTF-8 rota
        bytes.push(b'\n');
        bytes.extend_from_slice(b"\n");
        let error = parser.push(&bytes).expect_err("UTF-8 roto");
        assert_eq!(error, SseProtocolError::InvalidUtf8);
    }

    #[test]
    fn lineas_incompletas_no_emiten_eventos() {
        let mut parser = SseParser::new();
        assert_eq!(feed(&mut parser, "data: parcial"), Vec::<SseEvent>::new());
        // Al completarse la línea y el evento, la unión aparece entera.
        assert_eq!(feed(&mut parser, "o\n\n"), vec!["parcialo"]);
    }
}
