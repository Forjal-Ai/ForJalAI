//! Pruebas de la infraestructura de registros (Fase 2.1D.3B).
//!
//! Independientes del supervisor y de los conductos: no lanzan procesos.

use super::*;

// ---------------------------------------------------------------------------
// LineAssembler
// ---------------------------------------------------------------------------

#[test]
fn ensamblador_emite_lineas_completas() {
    let mut a = LineAssembler::new();
    let lines = a.push(b"primera\nsegunda\n");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].text, "primera");
    assert_eq!(lines[1].text, "segunda");
    assert!(!lines[0].truncated);
    assert_eq!(a.pending_bytes(), 0);
}

#[test]
fn linea_fragmentada_entre_lecturas() {
    let mut a = LineAssembler::new();
    assert!(a.push(b"carg").is_empty());
    assert!(a.push(b"ando mo").is_empty());
    let lines = a.push(b"delo\n");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "cargando modelo");
}

#[test]
fn crlf_termina_linea_sin_dejar_cr() {
    let mut a = LineAssembler::new();
    let lines = a.push(b"uno\r\ndos\r\n");
    assert_eq!(
        lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
        vec!["uno", "dos"]
    );
}

#[test]
fn cr_sueltos_se_retiran_como_control() {
    let mut a = LineAssembler::new();
    let lines = a.push(b"solo\r CR\n");
    assert_eq!(lines[0].text, "solo CR");
}

#[test]
fn unicode_fragmentado_entre_lecturas() {
    let mut a = LineAssembler::new();
    // «español»: la «ñ» (0xC3 0xB1) queda partida justo por la mitad.
    assert!(a.push(b"espa\xc3").is_empty());
    let lines = a.push(b"\xb1ol modelo\n");
    assert_eq!(lines[0].text, "español modelo");
}

#[test]
fn bytes_invalidos_se_decodifican_lossy() {
    let mut a = LineAssembler::new();
    let lines = a.push(b"da\xffta\n");
    assert_eq!(lines[0].text, "da\u{FFFD}ta");
}

#[test]
fn ultima_linea_sin_salto_final_en_finish() {
    let mut a = LineAssembler::new();
    assert!(a.push(b"incompleta").is_empty());
    let lines = a.finish();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "incompleta");
    assert!(!lines[0].truncated);
    // finish con estado vacío no inventa registros.
    assert!(a.finish().is_empty());
}

#[test]
fn linea_vacia_es_una_linea() {
    let mut a = LineAssembler::new();
    let lines = a.push(b"a\n\nb\n");
    assert_eq!(
        lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
        vec!["a", "", "b"]
    );
}

#[test]
fn linea_larga_se_trunca_y_descarta_hasta_el_salto() {
    let mut a = LineAssembler::with_max_line_bytes(8);
    let lines = a.push(b"1234567890123456\nfin\n");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].text, "12345678");
    assert!(lines[0].truncated);
    assert_eq!(lines[1].text, "fin");
    assert!(!lines[1].truncated);
}

#[test]
fn linea_larga_fragmentada_tambien_se_trunca() {
    let mut a = LineAssembler::with_max_line_bytes(8);
    assert!(a.push(b"12345").is_empty());
    // Desborda en pleno fragmento: se emite ya la línea truncada, sin esperar.
    let mut lines = a.push(b"67890");
    assert_eq!(lines.len(), 1);
    lines.extend(a.push(b"abc\nok\n"));
    assert_eq!(lines[0].text, "12345678");
    assert!(lines[0].truncated);
    assert_eq!(lines[1].text, "ok");
}

#[test]
fn memoria_de_ensamblado_acotada_sin_salto_final() {
    let cap = 1024;
    let mut a = LineAssembler::with_max_line_bytes(cap);
    // 20 bloques de 512 bytes sin ningún \n: nunca debe crecer de la capacidad.
    let bloque = vec![b'x'; 512];
    let mut emitidas: Vec<AssembledLine> = Vec::new();
    for _ in 0..20 {
        emitidas.extend(a.push(&bloque));
        assert!(
            a.pending_bytes() <= cap,
            "pending creció a {} (cap {})",
            a.pending_bytes(),
            cap
        );
    }
    // El tercer bloque desborda la capacidad: se emite UNA línea truncada de
    // inmediato (llenando la capacidad) y el resto se descarta hasta un
    // hipotético `\n` que nunca llega.
    assert_eq!(emitidas.len(), 1);
    assert!(emitidas[0].truncated);
    assert_eq!(emitidas[0].text.len(), cap);
    assert_eq!(a.pending_bytes(), 0);
}

#[test]
fn secuencias_ansi_y_controles_se_retiran() {
    let mut a = LineAssembler::new();
    // Rojo CSI, borrado de línea, BEL, CR ya visto, NUL y DEL; el tab se conserva.
    let lines = a.push(b"\x1b[31mERROR\x1b[0m\x1b[K\x07ok\x00\x7f\ttab\n");
    assert_eq!(lines[0].text, "ERRORok\ttab");
}

#[test]
fn osc_y_secuencia_sin_terminar_hasta_fin_de_linea() {
    let mut a = LineAssembler::new();
    // OSC (título de terminal) terminada en BEL y CSI sin terminar al final.
    let lines = a.push(b"\x1b]0;titulo\x07clean\n");
    assert_eq!(lines[0].text, "clean");
    let lines = a.push(b"final\x1b[3");
    assert!(lines.is_empty());
    let lines = a.finish();
    assert_eq!(lines[0].text, "final");
}

#[test]
fn esc_sueltos_no_dejen_residuos_imprimibles() {
    let mut a = LineAssembler::new();
    // ESC K (secuencia de dos caracteres) y ESC ( B (juego de caracteres).
    let lines = a.push(b"abc\x1bKdef\x1b(Bghi\n");
    assert_eq!(lines[0].text, "abcdefghi");
}

// ---------------------------------------------------------------------------
// Severidad
// ---------------------------------------------------------------------------

#[test]
fn stderr_no_es_error_automatico() {
    // El canal no clasifica: el texto manda.
    assert_eq!(infer_severity("warning: cache bajo"), LogSeverity::Warning);
    assert_eq!(infer_severity("loading model 42%"), LogSeverity::Unknown);
    assert_eq!(infer_severity("ERROR: oom"), LogSeverity::Error);
    assert_eq!(infer_severity("[INFO] ready on :8080"), LogSeverity::Info);
    assert_eq!(infer_severity(""), LogSeverity::Unknown);
    assert_eq!(infer_severity("tokenizer warmup"), LogSeverity::Unknown);

    let mut buf = LogBuffer::new();
    buf.push(1, LogSource::Stderr, "progreso normal de descarga");
    buf.push(1, LogSource::Stderr, "warning: baja memoria");
    buf.push(1, LogSource::Stderr, "error: modelo no encontrado");
    let v = buf.recent(10);
    assert_eq!(v[0].severity, LogSeverity::Unknown);
    assert_eq!(v[1].severity, LogSeverity::Warning);
    assert_eq!(v[2].severity, LogSeverity::Error);
}

// ---------------------------------------------------------------------------
// LogBuffer: límites y descartes
// ---------------------------------------------------------------------------

fn limites(max_records: usize, total_bytes: usize, record_bytes: usize) -> LogBufferLimits {
    LogBufferLimits {
        max_records,
        total_bytes,
        record_bytes,
    }
}

#[test]
fn secuencias_monotonicas_y_consistentes() {
    let mut buf = LogBuffer::new();
    let s1 = buf.push(1, LogSource::Stdout, "a");
    let s2 = buf.push(1, LogSource::Stdout, "b");
    let s3 = buf.push(1, LogSource::Stdout, "c");
    assert_eq!((s1, s2, s3), (1, 2, 3));
    let v = buf.recent(10);
    assert_eq!(
        v.iter().map(|r| r.sequence).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(buf.first_sequence(), Some(1));
    assert_eq!(buf.last_sequence(), Some(3));
    assert!(v.iter().all(|r| r.timestamp_ms > 0));
}

#[test]
fn limite_de_registros_descarta_los_antiguos() {
    let mut buf = LogBuffer::with_limits(limites(3, 1_000_000, 1_000));
    for i in 0..5 {
        buf.push(1, LogSource::Stdout, &format!("m{i}"));
    }
    assert_eq!(buf.len(), 3);
    let v = buf.recent(10);
    assert_eq!(
        v.iter().map(|r| r.message.as_str()).collect::<Vec<_>>(),
        vec!["m2", "m3", "m4"]
    );
    assert_eq!(buf.dropped_records(), 2);
    assert!(buf.has_discontinuity());
}

#[test]
fn limite_global_de_bytes_descarta_antes_de_llenar_registros() {
    // Caben 3 registros por nº, pero solo 2 por bytes.
    let mut buf = LogBuffer::with_limits(limites(3, 10, 100));
    buf.push(1, LogSource::Stdout, "12345678"); // 8 bytes
    assert_eq!(buf.len(), 1);
    buf.push(1, LogSource::Stdout, "abcdefgh"); // total 16 > 10 ⇒ descarta el primero
    assert_eq!(buf.len(), 1);
    assert_eq!(buf.stored_bytes(), 8);
    assert_eq!(buf.recent(10)[0].message, "abcdefgh");
    assert_eq!(buf.dropped_records(), 1);
    assert!(buf.has_discontinuity());
    // Un registro individual mayor que el límite global no sobrevive.
    buf.push(1, LogSource::Stdout, "1234567890123456"); // 16 > 10: entra y se autoexpulsa
    assert!(buf.is_empty());
    assert_eq!(buf.stored_bytes(), 0);
}

#[test]
fn truncamiento_por_registro_con_contador() {
    let mut buf = LogBuffer::with_limits(limites(10, 100_000, 8));
    let seq = buf.push(1, LogSource::Stdout, "1234567890");
    let rec = &buf.recent(10)[0];
    assert_eq!(rec.sequence, seq);
    assert_eq!(rec.message, "12345678");
    assert!(rec.truncated);
    assert_eq!(buf.truncated_records(), 1);
}

#[test]
fn truncamiento_respeta_la_frontiera_de_utf8() {
    // cap 5 bytes; «á» son 2: caben «á» + «é» (4), la tercera desborda.
    let mut buf = LogBuffer::with_limits(limites(10, 100_000, 5));
    buf.push(1, LogSource::Stdout, "áéó");
    let rec = &buf.recent(10)[0];
    assert_eq!(rec.message, "áé");
    assert!(rec.truncated);
}

#[test]
fn limites_por_defecto_del_proyecto() {
    let lim = LogBuffer::new().limits();
    assert_eq!(lim.max_records, 2_000);
    assert_eq!(lim.total_bytes, 4 * 1024 * 1024);
    assert_eq!(lim.record_bytes, 16 * 1024);
}

// ---------------------------------------------------------------------------
// LogBuffer: consultas
// ---------------------------------------------------------------------------

#[test]
fn recientes_acotados() {
    let mut buf = LogBuffer::with_limits(limites(5, 1_000_000, 100));
    for i in 0..5 {
        buf.push(1, LogSource::Stdout, &format!("m{i}"));
    }
    assert_eq!(buf.recent(2).len(), 2);
    assert_eq!(buf.recent(2)[0].message, "m3");
    // Pedir más de lo permitido nunca devuelve más de max_records.
    assert_eq!(buf.recent(1_000_000).len(), 5);
}

#[test]
fn consulta_por_secuencia_posterior() {
    let mut buf = LogBuffer::new();
    for i in 0..5 {
        buf.push(1, LogSource::Stdout, &format!("m{i}"));
    }
    let v = buf.after(3, 10);
    assert_eq!(v.iter().map(|r| r.sequence).collect::<Vec<_>>(), vec![4, 5]);
    // Acotado: de los posteriores a 0, solo los 2 últimos.
    assert_eq!(buf.after(0, 2).len(), 2);
    assert!(buf.after(5, 10).is_empty());
}

#[test]
fn filtrado_por_generacion_origen_y_severidad() {
    let mut buf = LogBuffer::new();
    buf.push(1, LogSource::Stdout, "info: arranque gen1");
    buf.push(1, LogSource::Stderr, "error: fuese gen1");
    buf.push(2, LogSource::Stdout, "info: arranque gen2");
    buf.push_with_severity(
        2,
        LogSource::Supervisor,
        LogSeverity::Warning,
        "sin indicios textuales pero el supervisor lo sabe",
    );

    let q_gen2 = LogQuery {
        generation: Some(2),
        limit: 100,
        ..Default::default()
    };
    assert_eq!(buf.query(&q_gen2).len(), 2);

    let q_stderr_error = LogQuery {
        source: Some(LogSource::Stderr),
        severity: Some(LogSeverity::Error),
        limit: 100,
        ..Default::default()
    };
    let v = buf.query(&q_stderr_error);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].message, "error: fuese gen1");

    let q_combinado = LogQuery {
        generation: Some(2),
        source: Some(LogSource::Supervisor),
        severity: Some(LogSeverity::Warning),
        after: Some(2),
        limit: 100,
    };
    let v = buf.query(&q_combinado);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].source, LogSource::Supervisor);

    // El supervisor conserva la severidad explícita aunque el texto no la indique.
    assert_eq!(
        buf.query(&LogQuery {
            source: Some(LogSource::Supervisor),
            limit: 10,
            ..Default::default()
        })[0]
            .severity,
        LogSeverity::Warning
    );
}

#[test]
fn limpiar_no_reutiliza_secuencias_y_marca_discontinuidad() {
    let mut buf = LogBuffer::new();
    for i in 0..3 {
        buf.push(1, LogSource::Stdout, &format!("m{i}"));
    }
    assert!(!buf.has_discontinuity());
    buf.clear();
    assert!(buf.is_empty());
    assert_eq!(buf.stored_bytes(), 0);
    assert_eq!(buf.cleared_records(), 3);
    assert!(buf.has_discontinuity());
    // La numeración continúa: imposible que un consumidor reciba un
    // identificador ya entregado.
    assert_eq!(buf.push(2, LogSource::Stdout, "nuevo"), 4);
    assert_eq!(buf.first_sequence(), Some(4));
    // Consultas antiguas siguen sin devolver nada viejo.
    assert!(buf.after(1, 10).iter().all(|r| r.sequence > 3));
}

// ---------------------------------------------------------------------------
// Redacción de secretos
// ---------------------------------------------------------------------------

#[test]
fn redacta_claves_api_y_bearer() {
    // Se redacta solo el valor; el nombre del campo se conserva legible.
    let r = redact_secrets("x-api-key: sk-abc123def456ghi789jkl iniciado");
    assert_eq!(r, "x-api-key: [REDACTADA] iniciado");

    // «Bearer» como valor de «Authorization» no deja el token a la vista.
    let r = redact_secrets("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.ok");
    assert_eq!(r, "Authorization: [REDACTADA]");

    let r = redact_secrets("api_key=MiClaveSecreta123, host=127.0.0.1");
    assert_eq!(r, "api_key=[REDACTADA], host=127.0.0.1");

    let r = redact_secrets("using token: 'abc.def.ghi' now");
    assert_eq!(r, "using token: [REDACTADA] now");
}

#[test]
fn redacta_contrasenas_y_prefijo_sk() {
    let r = redact_secrets("contraseña? no; pero password=hunter2 pass ok");
    assert_eq!(r, "contraseña? no; pero password=[REDACTADA] pass ok");

    // «sk-» con resto largo basta, sin necesidad de palabra clave previa.
    let r = redact_secrets("clave enviada: sk-proj-SuperLargo1234567890 listo");
    assert_eq!(r, "clave enviada: [REDACTADA] listo");

    // «sk-» corto es un prefijo habitual inofensivo: no se redacta.
    let r = redact_secrets("version sk-0.1 soportada");
    assert_eq!(r, "version sk-0.1 soportada");
}

#[test]
fn no_redacta_falsos_positivos() {
    // «tokenizer» no es «token»; «passwordless» no es un par clave=valor.
    let r = redact_secrets("tokenizer warmup; modo passwordless sin secreto");
    assert_eq!(r, "tokenizer warmup; modo passwordless sin secreto");
    // Palabra clave sola, sin valor asociado.
    let r = redact_secrets("el token");
    assert_eq!(r, "el token");
    // Una dirección normal no se toca.
    let r = redact_secrets("listening on 127.0.0.1:8080");
    assert_eq!(r, "listening on 127.0.0.1:8080");
}

#[test]
fn el_buffer_almacena_redactado_nunca_el_original() {
    let mut buf = LogBuffer::new();
    buf.push(
        1,
        LogSource::Stderr,
        "fallo autenticación api_key=Sup3rS3creto",
    );
    let rec = &buf.recent(10)[0];
    assert!(!rec.message.contains("Sup3rS3creto"));
    assert!(rec.message.contains(REDACTION_MARKER));
}

// ---------------------------------------------------------------------------
// Propagación del truncado de línea al registro (Fase 2.1D.3D.2)
// ---------------------------------------------------------------------------

#[test]
fn push_line_propaga_truncado_de_linea() {
    let mut buf = LogBuffer::new();
    // Línea entera, sin truncar: el registro no se marca truncado.
    let entera = AssembledLine {
        text: "modelo cargado".to_string(),
        truncated: false,
    };
    buf.push_line(1, LogSource::Stdout, &entera);
    // Línea física recortada por el ensamblado, con el trozo que sobrevivió
    // muy por debajo del límite por registro: DEBE marcarse truncada.
    let recortada = AssembledLine {
        text: "carg".to_string(),
        truncated: true,
    };
    buf.push_line(1, LogSource::Stdout, &recortada);

    let recs = buf.recent(10);
    assert_eq!(recs.len(), 2);
    assert!(!recs[0].truncated, "línea entera mal marcada");
    assert!(
        recs[1].truncated,
        "el truncado de línea debe propagarse al registro"
    );
    assert_eq!(recs[1].message, "carg");
    // Un solo registro truncado computado (no dos marcas, no cero).
    assert_eq!(buf.truncated_records(), 1);
}

#[test]
fn push_truncated_combina_ambas_vias_y_cuenta_una_vez() {
    let mut buf = LogBuffer::new();
    // Vía línea: mensaje que cabe entero pero llegó truncado del ensamblado.
    buf.push_truncated(
        1,
        LogSource::Stdout,
        LogSeverity::Unknown,
        "cabe entero",
        true,
    );
    // Vía registro: mensaje largo recortado por `record_bytes`.
    let limits = LogBufferLimits {
        record_bytes: 8,
        ..LogBufferLimits::default()
    };
    let mut buf = {
        let mut b = LogBuffer::with_limits(limits);
        // Reinicia el contador de truncados: se prueba la otra vía aislada.
        b.push_truncated(
            1,
            LogSource::Stdout,
            LogSeverity::Unknown,
            "12345678901234",
            false,
        );
        b
    };
    let recs = buf.recent(10);
    assert_eq!(recs.len(), 1);
    assert!(
        recs[0].truncated,
        "el recorte por límite de registro sigue marcando"
    );
    assert_eq!(recs[0].message, "12345678");
    assert_eq!(buf.truncated_records(), 1);

    // Ambas vías a la vez en el mismo registro: se marca una vez y se computa
    // una vez.
    buf.push_truncated(
        1,
        LogSource::Stdout,
        LogSeverity::Unknown,
        "12345678901234",
        true,
    );
    let recs = buf.recent(10);
    assert!(recs[0].truncated);
    assert_eq!(
        buf.truncated_records(),
        2,
        "cada registro truncado se computa una sola vez"
    );
}

#[test]
fn push_y_push_with_severity_no_marcan_truncado_por_defecto() {
    let mut buf = LogBuffer::new();
    buf.push(1, LogSource::Stdout, "normal");
    buf.push_with_severity(1, LogSource::Stderr, LogSeverity::Info, "normal 2");
    let recs = buf.recent(10);
    assert_eq!(recs.len(), 2);
    assert!(!recs[0].truncated);
    assert!(!recs[1].truncated);
    assert_eq!(buf.truncated_records(), 0);
}
