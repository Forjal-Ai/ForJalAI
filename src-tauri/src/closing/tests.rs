use super::*;
use crate::processes::native_tests::TestDir;

const VERSION: &str = "0.1.0";

fn open(started_at_ms: u64) -> Open {
    Open {
        started_at_ms,
        version: VERSION.to_string(),
        session: "0-1f".to_string(),
    }
}

fn own(message: &str) -> Cause {
    Cause::Own {
        place: "src\\engines\\catalog.rs:10:5".to_string(),
        message: message.to_string(),
    }
}

fn native() -> Cause {
    Cause::Native {
        code: "0xC0000005".to_string(),
        module: "amdxc64.dll".to_string(),
    }
}

/// Windows no ha apuntado nada.
fn nothing(_: u64) -> Option<Cause> {
    None
}

fn begin(dir: &TestDir, now: Open, crash: fn(u64) -> Option<Cause>) -> Diary {
    Diary::begin(dir.path().join(FOLDER), now, crash, true)
}

fn reason(diary: &Diary) -> Option<Cause> {
    diary.previous.clone().map(|closing| closing.cause)
}

#[test]
fn si_se_cierra_bien_no_hay_nada_que_contar() {
    let dir = TestDir::new("cierre-bien");
    let first = begin(&dir, open(1_000), nothing);
    assert_eq!(first.previous, None, "la primera vez que se abre");
    first.end();
    let second = begin(&dir, open(2_000), nothing);
    assert_eq!(second.previous, None);
    assert!(second.history().is_empty());
}

#[test]
fn un_fallo_de_forjal_se_cuenta_una_vez() {
    let dir = TestDir::new("cierre-fallo");
    begin(&dir, open(1_000), nothing).last_words(own("falta la lista"));
    let next = begin(&dir, open(2_000), nothing);
    assert_eq!(reason(&next), Some(own("falta la lista")));
    assert_eq!(next.previous.as_ref().unwrap().version, VERSION);
    assert_eq!(next.history().len(), 1);
    next.end();
    let later = begin(&dir, open(3_000), nothing);
    assert_eq!(later.previous, None, "ya se contó");
    assert_eq!(later.history().len(), 1, "sigue en el informe");
}

/// En desarrollo un hilo puede fallar sin que ForJalAI se cierre: eso no es un cierre.
#[test]
fn un_fallo_del_que_se_recupera_no_cuenta() {
    let dir = TestDir::new("cierre-recuperado");
    let first = begin(&dir, open(1_000), nothing);
    first.last_words(own("en un hilo"));
    first.end();
    assert_eq!(begin(&dir, open(2_000), nothing).previous, None);
}

/// Lo que apuntara otra vez que se abrió no explica esta.
#[test]
fn lo_apuntado_antes_de_abrirse_no_vale() {
    let old = Closing {
        at_ms: 500,
        version: VERSION.to_string(),
        cause: own("de antes"),
    };
    let end = |at_ms| {
        let told = Closing {
            at_ms,
            ..old.clone()
        };
        how_it_ended(Some(open(1_000)), Some(told), &open(9_000), nothing, true)
    };
    assert_eq!(end(500).map(|it| it.cause), Some(Cause::Unknown));
    assert_eq!(end(1_000).map(|it| it.cause), Some(own("de antes")));
}

#[test]
fn lo_que_apunto_windows_explica_lo_que_forjal_no_pudo() {
    let dir = TestDir::new("cierre-windows");
    drop(begin(&dir, open(1_000), nothing));
    let asked_since = |since| (since == 1_000).then(native);
    let next = begin(&dir, open(2_000), asked_since);
    assert_eq!(reason(&next), Some(native()));
    // ForJalAI sabe más de sus propios fallos que Windows.
    next.last_words(own("falta la lista"));
    let last = begin(&dir, open(3_000), |_| Some(native()));
    assert_eq!(reason(&last), Some(own("falta la lista")));
}

/// Apagar el equipo o actualizar ForJalAI con ella abierta no son fallos.
#[test]
fn sin_apunte_de_nadie_solo_cuenta_si_nada_mas_ha_cambiado() {
    let end = |now: Open, tell_unknown| {
        how_it_ended(Some(open(1_000)), None, &now, nothing, tell_unknown).map(|it| it.cause)
    };
    assert_eq!(end(open(2_000), true), Some(Cause::Unknown));
    let other_session = Open {
        session: "0-2a".to_string(),
        ..open(2_000)
    };
    assert_eq!(end(other_session, true), None, "se apagó el equipo");
    let updated = Open {
        version: "0.2.0".to_string(),
        ..open(2_000)
    };
    assert_eq!(end(updated, true), None, "la cerró el instalador");
    let unknown_session = Open {
        session: String::new(),
        ..open(2_000)
    };
    assert_eq!(end(unknown_session.clone(), true), None);
    let both = how_it_ended(
        Some(unknown_session.clone()),
        None,
        &unknown_session,
        nothing,
        true,
    );
    assert_eq!(both, None, "sin saber la sesión no se sabe si cambió");
    // Al programar, cada compilación la cierra de golpe.
    assert_eq!(end(open(2_000), false), None);
    // Pero un fallo de verdad se cuenta igual.
    let crash = how_it_ended(
        Some(open(1_000)),
        None,
        &open(2_000),
        |_| Some(native()),
        false,
    );
    assert_eq!(crash.map(|it| it.cause), Some(native()));
}

#[test]
fn el_informe_guarda_los_ultimos_y_en_orden() {
    let dir = TestDir::new("cierre-lista");
    let diary = begin(&dir, open(1_000), nothing);
    for number in 1..=7 {
        diary.keep(diary.closing(own(&number.to_string())));
    }
    let kept: Vec<Cause> = diary.history().into_iter().map(|it| it.cause).collect();
    let expected: Vec<Cause> = (3..=7).map(|number| own(&number.to_string())).collect();
    assert_eq!(kept, expected);
}

/// Un archivo a medias o de otra versión no impide abrirse.
#[test]
fn lo_que_no_se_puede_leer_no_estorba() {
    let dir = TestDir::new("cierre-roto");
    let folder = dir.path().join(FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    for name in [OPEN, LAST_WORDS, HISTORY] {
        std::fs::write(folder.join(name), b"{ a medias").unwrap();
    }
    let diary = begin(&dir, open(1_000), nothing);
    assert_eq!(diary.previous, None);
    assert!(diary.history().is_empty());
    diary.last_words(own("uno nuevo"));
    assert_eq!(
        reason(&begin(&dir, open(2_000), nothing)),
        Some(own("uno nuevo"))
    );
}

/// Un fallo puede citar lo que estaba leyendo: una frase del usuario, el nombre de su archivo.
#[test]
fn lo_que_va_entre_comillas_no_se_guarda() {
    // El de verdad: así lo dice Rust.
    let private = "mañana voy al médico";
    let panicked = std::panic::catch_unwind(|| {
        let read: Result<(), String> = Err(std::hint::black_box(private).to_string());
        read.unwrap();
    });
    let said = panicked.unwrap_err();
    let said = said.downcast_ref::<String>().unwrap();
    assert!(said.contains(private), "{said}");
    let clean = tidy(said);
    assert!(
        !clean.contains("médico") && !clean.contains("mañana"),
        "{clean}"
    );
    assert!(clean.starts_with("called"), "se sigue entendiendo: {clean}");
    assert_eq!(
        tidy("called `Result::unwrap()` on an `Err` value: Os { code: 5, message: \"C:\\\\Ana\" }"),
        "called `…` on an `…` value: Os { code: 5, message: \"…\" }"
    );
    assert_eq!(tidy("sin cerrar `esto se queda dentro"), "sin cerrar `…");
    assert_eq!(tidy("solo la primera\nla segunda no"), "solo la primera");
    assert_eq!(tidy(&"ñ".repeat(1_000)).chars().count(), MAX_LETTERS);
    assert_eq!(tidy(""), "");
}

#[test]
fn cada_causa_se_dice_con_sus_palabras() {
    let say = |cause| {
        let told = told(&Closing {
            at_ms: 1,
            version: VERSION.to_string(),
            cause,
        });
        (told.reason.code, told.detail.map(|it| it.code))
    };
    let mine = std::env::current_exe().unwrap();
    let mine = mine.file_name().unwrap().to_string_lossy().to_uppercase();
    let in_module = |module: &str| Cause::Native {
        code: "0xC0000409".to_string(),
        module: module.to_string(),
    };
    let own_text = ("closing.reason.own", Some("closing.detail.own"));
    assert_eq!(say(own("x")), own_text);
    let screen = Cause::Screen {
        message: "x".to_string(),
    };
    assert_eq!(say(screen), own_text);
    let native_detail = Some("closing.detail.native");
    assert_eq!(say(in_module(&mine)), ("closing.reason.own", native_detail));
    assert_eq!(say(native()), ("closing.reason.native", native_detail));
    let window = |out_of_memory| Cause::Window { out_of_memory };
    assert_eq!(say(window(true)), ("closing.reason.memory", None));
    assert_eq!(say(window(false)), ("closing.reason.window", None));
    assert_eq!(say(Cause::Unknown), ("closing.reason.unknown", None));
}

#[test]
fn lo_que_recibe_la_interfaz() {
    let of = |cause| {
        told(&Closing {
            at_ms: 1_767_100_000_000,
            version: VERSION.to_string(),
            cause,
        })
    };
    let all = [
        of(own("called `…` on a `…` value")),
        of(native()),
        of(Cause::Window {
            out_of_memory: true,
        }),
        of(Cause::Window {
            out_of_memory: false,
        }),
        of(Cause::Unknown),
    ];
    let value = serde_json::to_value(&all).unwrap();
    assert!(crate::ui_text::unregistered(&value).is_empty());
    crate::engines::golden::assert_golden("closing_last", &value);
}

#[cfg(windows)]
mod con_windows {
    use std::os::windows::process::CommandExt as _;

    use windows_sys::Win32::System::Threading::CREATE_DEFAULT_ERROR_MODE;

    use super::super::windows::*;
    use super::*;

    #[test]
    fn la_sesion_de_windows_es_la_misma_mientras_dura() {
        let session = session().expect("hay una");
        assert!(session.contains('-') && session.len() > 2, "{session}");
        assert_eq!(super::super::windows::session(), Some(session));
    }

    /// Un programa que falla de verdad, y lo que Windows apunta de él. A mano (`--ignored`): depende
    /// de cómo esté configurado Windows.
    #[test]
    #[ignore = "necesita que Windows apunte los fallos"]
    fn se_lee_lo_que_windows_apunto_de_un_fallo() {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy().into_owned();
        let one_minute = 60_000;
        let status = std::process::Command::new(&exe)
            .args(["--ignored", "--exact", "closing::tests::con_windows::falla"])
            .env("FORJAL_PRUEBA_FALLA", "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            // Hay terminales que apagan estos apuntes en lo que abren.
            .creation_flags(CREATE_DEFAULT_ERROR_MODE)
            .status()
            .unwrap();
        assert!(!status.success());
        // Windows lo apunta un momento después.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let cause = loop {
            match crash_of(&name.to_uppercase(), one_minute) {
                Some(cause) => break cause,
                None if std::time::Instant::now() > end => panic!("no lo ha apuntado"),
                None => std::thread::sleep(std::time::Duration::from_millis(200)),
            }
        };
        let Cause::Native { code, module } = &cause else {
            panic!("{cause:?}");
        };
        assert_eq!(code, "0xC0000005");
        assert!(module.eq_ignore_ascii_case(&name), "{module}");
        assert_eq!(crash_of("un-programa-que-no-existe.exe", one_minute), None);
    }

    /// Lo llama la de arriba, en otro proceso.
    #[test]
    #[ignore = "acaba con el programa"]
    fn falla() {
        if std::env::var_os("FORJAL_PRUEBA_FALLA").is_some() {
            // SAFETY: ninguna: es escribir donde no se puede, a propósito.
            unsafe { std::ptr::null_mut::<u8>().write_volatile(1) };
        }
    }

    #[test]
    fn los_avisos_de_windows_dicen_lo_mismo_en_los_dos_idiomas() {
        let failed = could_not_open_text(true, "sin permiso en la carpeta");
        assert!(
            failed.contains("sin permiso en la carpeta") && failed.contains("siguen donde estaban")
        );
        assert!(could_not_open_text(false, "x").contains("still where they were"));
        for (spanish, memory, saved) in [
            (true, "sin memoria", "están guardadas"),
            (false, "out of memory", "are saved"),
        ] {
            assert!(window_failed_text(spanish, true).contains(memory));
            assert!(!window_failed_text(spanish, false).contains(memory));
            for out_of_memory in [true, false] {
                assert!(window_failed_text(spanish, out_of_memory).contains(saved));
            }
        }
    }
}
