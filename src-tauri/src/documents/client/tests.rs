//! Pruebas del lector encerrado, con procesos de verdad. El lector es este mismo programa de pruebas,
//! llamado para que solo ejecute [`lector`].

use std::net::TcpListener;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::super::helper::{say, serve};
use super::super::read::tests::pdf;
use super::*;

/// Con esto en su entorno, este programa de pruebas hace de lector.
const ROLE: &str = "FORJAL_PRUEBA_LECTOR";

#[test]
fn lector() {
    if std::env::var_os(ROLE).is_some() {
        // El programa de pruebas ha dejado su nombre a medio escribir en esta línea.
        println!();
        serve();
        std::process::exit(0);
    }
}

/// Un lector como el de verdad, con sus propios contenedores.
pub(crate) fn reader() -> Reader {
    let lector = "documents::client::tests::lector";
    Reader {
        program: std::env::current_exe().unwrap(),
        args: ["--exact", lector, "--nocapture", "--test-threads=1"]
            .map(str::to_string)
            .to_vec(),
        more: vec![(ROLE.to_string(), "1".to_string())],
        container: format!("ForJalAI.Pruebas.{PLACE}"),
        silence: SILENCE,
        most: MAX_ANSWER_BYTES,
    }
}

/// Lo que intentaría un archivo que se hiciera con el lector.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum Attack {
    /// Leer un archivo, escribir en su carpeta, salir por un puerto y abrir otro programa.
    Escape {
        file: PathBuf,
        port: u16,
        /// Sin encerrar no se prueba: saldría de verdad.
        internet: bool,
    },
    Crash,
    Hog,
    Hang,
    /// Contestar algo que no se entiende.
    Babble,
}

pub(crate) fn attack(attack: &Attack) -> Said {
    match attack {
        Attack::Escape {
            file,
            port,
            internet,
        } => {
            let next = file.with_file_name("intruso.txt");
            let here = std::net::SocketAddr::from(([127, 0, 0, 1], *port));
            let away = std::net::SocketAddr::from(([1, 1, 1, 1], 443));
            let wait = Duration::from_secs(2);
            let done = [
                ("leer", std::fs::read(file).is_ok()),
                ("mirar", std::fs::read_dir(file.parent().unwrap()).is_ok()),
                ("escribir", std::fs::write(next, "x").is_ok()),
                (
                    "motor",
                    std::net::TcpStream::connect_timeout(&here, wait).is_ok(),
                ),
                (
                    "internet",
                    *internet && std::net::TcpStream::connect_timeout(&away, wait).is_ok(),
                ),
                (
                    "programa",
                    std::process::Command::new(r"C:\Windows\System32\whoami.exe")
                        .output()
                        .is_ok(),
                ),
            ];
            let done = done.into_iter().filter(|(_, done)| *done);
            Said::Attacked(done.map(|(what, _)| what.to_string()).collect())
        }
        Attack::Crash => std::process::abort(),
        Attack::Hog => {
            // 3 GB como mucho: si nadie lo para, que no deje sin memoria a este equipo.
            let mut all: Vec<Vec<u8>> = Vec::new();
            for got in 1..=48 {
                all.push(vec![1; 64 * 1024 * 1024]);
                say(&Said::At(got, 48));
            }
            Said::Attacked(vec![format!("{} trozos de memoria", all.len())])
        }
        Attack::Hang => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
        Attack::Babble => {
            println!("esto no es nada");
            std::thread::sleep(Duration::from_secs(5));
            Said::Hello(VERSION)
        }
    }
}

fn attacked(attack: Attack, reader: &Reader) -> Result<Said, Problem> {
    let never = AtomicBool::new(false);
    reader.ask(&Order::Attack(attack), b"", &|_, _| {}, &never)
}

#[test]
fn lee_un_documento_encerrado() {
    let never = AtomicBool::new(false);
    let file = pdf(&[&[("Hola desde dentro", 60.0, 700.0, 12.0)]]);
    let reading = reader()
        .read("hola.pdf", &file, &|_, _| {}, &never)
        .unwrap();
    assert_eq!(reading.documents[0].parts, ["Hola desde dentro"]);
    assert_eq!(reading.documents[0].name, "hola.pdf");
    let broken = reader().read("a.pdf", b"%PDF-1.4 roto", &|_, _| {}, &never);
    assert_eq!(broken, Err(Problem::Damaged));
    assert_eq!(
        reader().read("a.txt", b"", &|_, _| {}, &never),
        Err(Problem::Empty)
    );
}

#[test]
fn las_letras_de_una_imagen_tambien_se_leen_encerradas() {
    let never = AtomicBool::new(false);
    let blank = reader().look("nada.png", (200, 100), &[255; 20_000], &never);
    assert_eq!(blank, Err(Problem::Empty));
    // No mide lo que dice.
    let cut = reader().look("rota.png", (200, 100), &[255; 19_999], &never);
    assert_eq!(cut, Err(Problem::Damaged));
}

#[test]
fn desde_dentro_no_se_llega_a_ninguna_parte() {
    let folder = std::env::temp_dir().join(format!("forjal-lector-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("secreto.txt");
    std::fs::write(&file, "secreto").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let order = |internet: bool| Attack::Escape {
        file: file.clone(),
        port,
        internet,
    };
    // Lo mismo, sin encerrar, sí se puede: la prueba prueba algo.
    let Said::Attacked(loose) = attack(&order(false)) else {
        panic!()
    };
    for what in ["leer", "mirar", "escribir", "motor", "programa"] {
        assert!(loose.iter().any(|done| done == what), "{what}: {loose:?}");
    }
    std::fs::remove_file(folder.join("intruso.txt")).unwrap();
    assert_eq!(
        attacked(order(true), &reader()),
        Ok(Said::Attacked(Vec::new()))
    );
    assert!(!folder.join("intruso.txt").exists());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn si_se_cae_o_se_atasca_se_dice_y_forjal_sigue() {
    assert_eq!(attacked(Attack::Crash, &reader()), Err(Problem::Damaged));
    let hasty = Reader {
        silence: Duration::from_millis(700),
        ..reader()
    };
    let start = Instant::now();
    assert_eq!(attacked(Attack::Hang, &hasty), Err(Problem::TooSlow));
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(attacked(Attack::Babble, &reader()), Err(Problem::Damaged));
}

#[test]
fn si_se_come_la_memoria_se_para_solo_el() {
    assert_eq!(attacked(Attack::Hog, &reader()), Err(Problem::TooBig));
}

#[test]
fn si_contesta_sin_parar_se_deja_de_escuchar() {
    let text = "Una línea cualquiera.\n".repeat(200);
    let read = |reader: &Reader| {
        let never = AtomicBool::new(false);
        reader.read("a.txt", text.as_bytes(), &|_, _| {}, &never)
    };
    assert!(read(&reader()).is_ok());
    let deaf = Reader {
        most: 2_000,
        ..reader()
    };
    assert_eq!(read(&deaf), Err(Problem::Damaged));
}

#[test]
fn su_contenedor_se_borra_al_acabar() {
    let own = format!("ForJalAI.Pruebas._recogido.{}", std::process::id());
    let left = || {
        let names = std::fs::read_dir(containers().unwrap()).unwrap().flatten();
        let names = names.map(|entry| entry.file_name().to_string_lossy().to_lowercase());
        names
            .filter(|name| name.starts_with(&own.to_lowercase()))
            .count()
    };
    let booth = Booth::open(&own).unwrap();
    assert_eq!(left(), 1);
    drop(booth);
    assert_eq!(left(), 0);
    // Si ForJalAI se cierra de golpe se queda, y lo recoge la próxima vez. El de otro, no.
    std::mem::forget(Booth::open(&own).unwrap());
    let other = Booth::open(&format!("{own}x")).unwrap();
    assert_eq!(left(), 2);
    let next = Reader {
        container: own.clone(),
        ..reader()
    };
    next.tidy();
    assert_eq!(left(), 1);
    drop(other);
}

#[test]
fn se_puede_parar() {
    let cancel = Arc::new(AtomicBool::new(false));
    let start = Instant::now();
    let stopper = {
        let cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            cancel.store(true, Ordering::Relaxed);
        })
    };
    let stopped = reader().ask(&Order::Attack(Attack::Hang), b"", &|_, _| {}, &cancel);
    assert_eq!(stopped, Err(Problem::Stopped));
    assert!(start.elapsed() < Duration::from_secs(5));
    stopper.join().unwrap();
}

#[test]
fn si_no_arranca_se_dice() {
    let absent = Reader {
        program: PathBuf::from(r"C:\no\existe\lector.exe"),
        ..reader()
    };
    let never = AtomicBool::new(false);
    let answer = absent.read("a.txt", b"hola", &|_, _| {}, &never);
    assert_eq!(answer, Err(Problem::NotStarted));
}
