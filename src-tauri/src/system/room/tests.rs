//! La regla de qué se puede cerrar, con listas de procesos inventadas; y la petición, con un
//! programa de verdad que abren las pruebas (`ventana_de_mentira`).

use std::cell::{Cell, RefCell};

use super::*;

const MIB: u64 = 1024 * 1024;
/// ForJalAI, en las listas inventadas.
const ME: u32 = 100;
const DESKTOP: u32 = 10;

fn folders() -> Folders {
    Folders {
        windows: PathBuf::from(r"C:\WINDOWS"),
        programs: vec![
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"C:\Program Files (x86)"),
        ],
        data: Some(PathBuf::from(r"C:\ProgramData")),
    }
}

/// Un proceso del usuario, de 300 MB, abierto desde el escritorio.
fn open(pid: u32, exe: &str) -> Process {
    Process {
        pid,
        parent: Some(DESKTOP),
        born: u64::from(pid),
        mine: true,
        exe: Some(PathBuf::from(exe)),
        ram: 300 * MIB,
        loaded: 350 * MIB,
        ..Process::default()
    }
}

fn with_window(mut process: Process) -> Process {
    process.windows.push(Window {
        pid: process.pid,
        handle: process.pid as isize,
    });
    process
}

fn child(parent: u32, mut process: Process) -> Process {
    process.parent = Some(parent);
    process
}

/// Con el escritorio y ForJalAI ya puestos.
fn desk(mut processes: Vec<Process>) -> Vec<Process> {
    processes.push(with_window(open(DESKTOP, r"C:\Windows\explorer.exe")));
    processes.push(with_window(open(
        ME,
        r"C:\Program Files\ForJalAI\ForJalAI.exe",
    )));
    processes
}

fn programs(processes: Vec<Process>) -> Vec<Program> {
    Everything::new(&desk(processes), &folders(), ME).programs()
}

/// «archivo ventanas MB», en orden.
fn listed(processes: Vec<Process>) -> Vec<String> {
    let text = |one: &Program| {
        let file = one.exe.file_name().unwrap().to_string_lossy().into_owned();
        format!("{file} {} {}", one.windows.len(), one.ram / MIB)
    };
    programs(processes).iter().map(text).collect()
}

// ---------------------------------------------------------------------------
// Nada de Windows
// ---------------------------------------------------------------------------

#[test]
fn nada_de_windows_ni_un_servicio_sale_en_la_lista() {
    let theirs = [
        r"C:\Windows\System32\cmd.exe",
        r"c:\windows\system32\Taskmgr.exe",
        r"C:\WINDOWS\SystemApps\Microsoft.Windows.Search\SearchHost.exe",
        r"\\?\C:\Windows\ImmersiveControlPanel\SystemSettings.exe",
        r"C:/Windows/regedit.exe",
        r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.24_x64__8wekyb3d8bbwe\WindowsTerminal.exe",
        r"C:\Program Files\WindowsApps\MicrosoftWindows.Client.WebExperience_1_x64__cw5n1h2txyewy\Widgets.exe",
        r"C:\Program Files\WindowsApps\Microsoft.SecHealthUI_1000_x64__8wekyb3d8bbwe\SecHealthUI.exe",
        r"C:\Program Files\Windows Defender\MSASCuiL.exe",
        r"C:\Program Files (x86)\Windows Media Player\wmplayer.exe",
        r"C:\Program Files\WindowsPowerShell\algo.exe",
        r"C:\Program Files\Internet Explorer\iexplore.exe",
        r"C:\Program Files\Common Files\microsoft shared\ink\TabTip.exe",
        r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe",
    ];
    let mut all = Vec::new();
    for (pid, exe) in (200..).zip(theirs) {
        all.push(with_window(open(pid, exe)));
        assert!(comes_with_windows(Path::new(exe), &folders()), "{exe}");
    }
    // Un servicio, otra cuenta u otra sesión: aunque el archivo sea de un programa y tenga ventana.
    let mut service = with_window(open(300, r"C:\Program Files\Razer\RazerService.exe"));
    service.mine = false;
    // Y de lo que no se sabe qué es, tampoco se fía.
    let mut unknown = with_window(open(301, "x"));
    unknown.exe = None;
    let relative = with_window(open(302, r"raro\programa.exe"));
    all.extend([service, unknown, relative]);
    assert_eq!(listed(all.clone()), Vec::<String>::new());

    // Ni pidiéndolo por su identificador se llega a su ventana.
    let fake = FakeDesk::new(all);
    for exe in theirs {
        let id = Program {
            exe: PathBuf::from(exe),
            own: vec![],
            ram: 0,
            card: None,
            windows: vec![],
            shared: 0,
        }
        .id();
        assert_eq!(close(&fake, &id).unwrap_err().code, "room.error.gone");
    }
    assert_eq!(fake.asked.into_inner(), Vec::<Window>::new());
}

#[test]
fn los_programas_del_usuario_si_salen_aunque_se_llamen_parecido() {
    let mine = [
        r"C:\WindowsNo\juego.exe",
        r"C:\Users\Ana\AppData\Local\Programs\Editor\editor.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files\WindowsApps\Estudio_1.2.3_x64__0a1b2c3d4e5f6\app\estudio.exe",
        r"C:\Program Files\WindowsApps\MSTeams_25_x64__8wekyb3d8bbwe\ms-teams.exe",
        r"D:\Juegos\Windows\juego.exe",
        r"C:\ProgramData\Editor\otro.exe",
    ];
    for exe in mine {
        assert!(!comes_with_windows(Path::new(exe), &folders()), "{exe}");
        assert_eq!(listed(vec![with_window(open(200, exe))]).len(), 1, "{exe}");
    }
}

#[test]
fn forjal_y_lo_que_ha_abierto_no_se_ofrecen() {
    let engine = child(ME, with_window(open(200, r"C:\motores\llama-server.exe")));
    let helper = child(200, open(201, r"C:\motores\otro.exe"));
    // Otra ventana de ForJalAI, abierta aparte.
    let twin = with_window(open(202, r"C:\Program Files\forjalai\FORJALAI.exe"));
    assert_eq!(listed(vec![engine, helper, twin]), Vec::<String>::new());
}

// ---------------------------------------------------------------------------
// De quién es cada proceso
// ---------------------------------------------------------------------------

#[test]
fn un_programa_cuenta_con_todos_sus_procesos() {
    const APP: &str = r"C:\Apps\Estudio\estudio.exe";
    let all = vec![
        with_window(open(200, APP)),
        child(200, open(201, APP)),
        child(201, open(202, r"C:\Apps\Estudio\node.exe")),
        // Una consola suya, y lo que corre dentro: se cierran con él.
        child(200, open(203, r"C:\Windows\System32\cmd.exe")),
        child(203, open(204, r"C:\Python\python.exe")),
        child(200, open(205, r"C:\Edge\msedgewebview2.exe")),
        // Uno que abrió él pero tiene su propia ventana es otro programa.
        child(200, with_window(open(206, r"C:\Apps\navegador.exe"))),
        child(206, open(207, r"C:\Apps\navegador.exe")),
    ];
    // Cada uno, 300 suyos; y los 50 que comparten, una sola vez por programa.
    assert_eq!(listed(all), ["estudio.exe 1 1850", "navegador.exe 1 650"]);
}

#[test]
fn sin_ventana_sale_pero_no_se_puede_cerrar() {
    let all = vec![
        open(200, r"C:\Razer\engine.exe"),
        child(200, open(201, r"C:\Razer\helper.exe")),
    ];
    assert_eq!(listed(all.clone()), ["engine.exe 0 650"]);
    let fake = FakeDesk::new(all);
    let id = fake.programs(&fake.processes).unwrap()[0].id();
    assert_eq!(close(&fake, &id).unwrap_err().code, "room.error.gone");
    assert!(fake.asked.into_inner().is_empty());
}

#[test]
fn lo_que_abre_windows_por_su_cuenta_es_de_windows() {
    let all = vec![
        open(200, r"C:\Windows\SystemApps\Search\SearchHost.exe"),
        child(200, open(201, r"C:\Edge\msedgewebview2.exe")),
        child(200, open(202, r"C:\Apps\buscador.exe")),
        // Una consola abierta a mano, con un servidor dentro.
        with_window(open(203, r"C:\Windows\System32\cmd.exe")),
        child(203, open(204, r"C:\node\node.exe")),
        // Lo que muestra páginas dentro de otros nunca es un programa por sí mismo.
        with_window(open(205, r"C:\Edge\msedgewebview2.exe")),
    ];
    assert_eq!(listed(all), Vec::<String>::new());
}

#[test]
fn un_numero_reutilizado_no_da_un_padre_falso() {
    let mut old = open(200, r"C:\Apps\viejo.exe");
    old.parent = Some(300);
    old.born = 5;
    // El 300 de ahora empezó después: no lo abrió él.
    let newer = with_window(open(300, r"C:\Apps\nuevo.exe"));
    assert_eq!(
        listed(vec![old, newer]),
        ["nuevo.exe 1 350", "viejo.exe 0 350"]
    );
    // Un círculo imposible no la deja colgada.
    let mut a = open(200, r"C:\Apps\a.exe");
    let mut b = open(201, r"C:\Apps\b.exe");
    (a.parent, b.parent, a.born, b.born) = (Some(201), Some(200), 1, 1);
    assert_eq!(programs(vec![a, b]).len(), 2);
}

// ---------------------------------------------------------------------------
// Lo que se enseña
// ---------------------------------------------------------------------------

#[test]
fn una_lista_corta_de_los_que_mas_ocupan() {
    let mut all: Vec<Process> = (0..9)
        .map(|n| {
            let mut one = with_window(open(200 + n, &format!(r"C:\Apps\app{n}.exe")));
            one.ram = u64::from(n + 1) * 100 * MIB;
            one.loaded = one.ram;
            one
        })
        .collect();
    // La tarjeta también cuenta: el de 100 MB de RAM y 5 GB de tarjeta va el primero.
    all[0].card = Some(5_000 * MIB);
    let all = desk(all);
    let folders = folders();
    let everything = Everything::new(&all, &folders, ME);
    let total = 32_000 * MIB;
    let named = |exe: &Path| (plain(exe) == r"c:\apps\app8.exe").then(|| " Mi\tapp \n".to_string());
    let room = summary(&everything, Some((20_000 * MIB, total)), named);
    let names: Vec<&str> = room.programs.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(names, ["app0", "Miapp", "app7", "app6", "app5", "app4"]);
    assert_eq!(
        (room.programs[0].card_bytes, room.programs[1].card_bytes),
        (Some(5_000 * MIB), None)
    );
    assert_eq!(room.free_ram_bytes, Some(20_000 * MIB));
    // Los 12.000 MB en uso menos los nueve programas y ForJalAI, con lo que comparte.
    assert_eq!(room.system_ram_bytes, Some((12_000 - 4_500 - 350) * MIB));
    // Ni rutas ni títulos.
    let sent = serde_json::to_string(&room).unwrap();
    assert!(!sent.contains(r"\\") && !sent.contains(".exe"), "{sent}");
    // Los pequeños no compensan.
    let small = |ram: u64| {
        let mut one = with_window(open(200, r"C:\Apps\nota.exe"));
        (one.ram, one.loaded) = (ram * MIB, ram * MIB);
        let all = desk(vec![one]);
        summary(&Everything::new(&all, &folders, ME), None, |_| None)
            .programs
            .len()
    };
    assert_eq!((small(199), small(200)), (0, 1));
}

#[test]
fn sin_lectura_de_la_memoria_no_se_inventa_nada() {
    let all = desk(vec![]);
    let room = summary(&Everything::new(&all, &folders(), ME), None, |_| None);
    assert_eq!((room.free_ram_bytes, room.system_ram_bytes), (None, None));
    // Lo que se ha leído a destiempo no da una cifra absurda.
    assert_eq!(Everything::new(&all, &folders(), ME).system_ram(10), 0);
}

/// Lo leen `room.golden.test.ts` y las pruebas de «Hacer sitio».
#[test]
fn golden_de_hacer_sitio() {
    let mut studio = with_window(open(200, r"C:\Apps\estudio.exe"));
    (studio.ram, studio.loaded, studio.card) = (2_300 * MIB, 2_400 * MIB, Some(310 * MIB));
    let mut two = with_window(with_window(open(201, r"C:\Apps\navegador.exe")));
    two.ram = 1_900 * MIB;
    let mut tray = open(202, r"C:\Razer\engine.exe");
    tray.ram = 1_600 * MIB;
    let all = desk(vec![studio, two, tray]);
    let folders = folders();
    let everything = Everything::new(&all, &folders, ME);
    let named = |exe: &Path| {
        let names = [("estudio", "Estudio"), ("engine", "Razer Synapse")];
        let (_, name) = names
            .iter()
            .find(|(file, _)| exe.to_string_lossy().contains(file))?;
        Some(name.to_string())
    };
    let room = summary(&everything, Some((21_000 * MIB, 32_000 * MIB)), named);
    let outcomes = [
        CloseOutcome::Closed,
        CloseOutcome::Asking,
        CloseOutcome::Background,
        CloseOutcome::Refused,
    ]
    .map(|outcome| CloseDto {
        outcome,
        free_ram_bytes: Some(23_400 * MIB),
    });
    let value = serde_json::json!({ "room": room, "closed": outcomes });
    crate::engines::golden::assert_golden("room", &value);
}

// ---------------------------------------------------------------------------
// Pedir que se cierre
// ---------------------------------------------------------------------------

/// Qué hace el programa inventado cuando se lo piden.
#[derive(Clone, Copy, PartialEq)]
enum Reaction {
    Closes,
    Asks,
    Hides,
    Refuses,
    /// Se cierra y se vuelve a abrir solo.
    Reopens,
}

struct FakeDesk {
    processes: Vec<Process>,
    reaction: Reaction,
    asked: RefCell<Vec<Window>>,
    waited: Cell<Duration>,
}

impl FakeDesk {
    fn new(processes: Vec<Process>) -> Self {
        Self {
            processes: desk(processes),
            reaction: Reaction::Closes,
            asked: RefCell::default(),
            waited: Cell::default(),
        }
    }

    fn reacting(reaction: Reaction) -> Self {
        let editor = with_window(with_window(open(200, r"C:\Apps\editor.exe")));
        let other = with_window(open(201, r"C:\Apps\otro.exe"));
        let launcher = with_window(open(150, r"C:\Apps\lanzador.exe"));
        // Algo suyo que se queda en marcha: el programa se ha cerrado igual.
        let updater = child(200, open(202, r"C:\Apps\actualizador.exe"));
        Self {
            reaction,
            ..Self::new(vec![editor, other, launcher, updater])
        }
    }

    fn outcome(&self) -> CloseOutcome {
        let all = self.programs(&self.processes).unwrap();
        let editor = all.into_iter().find(|one| one.own == [(200, 200)]);
        close(self, &editor.unwrap().id()).expect("se pide")
    }
}

impl Desk for FakeDesk {
    fn look(&self) -> Option<Vec<Process>> {
        let mut now = self.processes.clone();
        if !self.asked.borrow().is_empty() && self.waited.get() >= Duration::from_secs(1) {
            let at = now.iter().position(|one| one.pid == 200).unwrap();
            match self.reaction {
                Reaction::Closes => drop(now.remove(at)),
                // Como lo abrió otro programa, sin ventana cuenta como suyo; pero sigue ahí.
                Reaction::Hides => {
                    now[at].windows.clear();
                    now[at].parent = Some(150);
                }
                Reaction::Reopens => now[at].pid = 900,
                Reaction::Asks | Reaction::Refuses => {}
            }
        }
        Some(now)
    }

    fn programs(&self, processes: &[Process]) -> Option<Vec<Program>> {
        Some(Everything::new(processes, &folders(), ME).programs())
    }

    fn ask(&self, windows: &[Window]) -> bool {
        self.asked.borrow_mut().extend(windows);
        self.reaction != Reaction::Refuses
    }

    fn wait(&self, time: Duration) -> Duration {
        self.waited.set(self.waited.get() + time);
        self.waited.get()
    }
}

#[test]
fn se_pide_a_un_solo_programa_y_se_cuenta_lo_que_ha_pasado() {
    for (reaction, expected, waited) in [
        (Reaction::Closes, CloseOutcome::Closed, 1),
        (Reaction::Asks, CloseOutcome::Asking, 6),
        (Reaction::Hides, CloseOutcome::Background, 6),
        (Reaction::Refuses, CloseOutcome::Refused, 0),
        (Reaction::Reopens, CloseOutcome::Closed, 1),
    ] {
        let desk = FakeDesk::reacting(reaction);
        assert_eq!(desk.outcome(), expected);
        assert_eq!(desk.waited.get().as_secs(), waited, "{expected:?}");
        // A sus dos ventanas, una vez a cada una, y a las de nadie más.
        let asked: Vec<u32> = desk
            .asked
            .borrow()
            .iter()
            .map(|window| window.pid)
            .collect();
        assert_eq!(asked, [200, 200]);
    }
}

// ---------------------------------------------------------------------------
// Con Windows de verdad
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod real {
    use super::super::*;
    use crate::processes::native_tests::TestDir;

    const HOW: &str = "FORJAL_VENTANA";
    const WEIGHS: usize = 320;

    /// El programa de las pruebas: una ventana minimizada y 320 MB. Sin la variable no hace nada.
    #[test]
    fn ventana_de_mentira() {
        use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        if std::env::var_os(HOW).is_none() {
            return;
        }
        unsafe extern "system" fn react(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
            let how = std::env::var(HOW).unwrap_or_default();
            // SAFETY: son las llamadas normales de una ventana propia.
            unsafe {
                match (m, how.as_str()) {
                    (WM_CLOSE, "pregunta") => 0,
                    (WM_CLOSE, "bandeja") => {
                        ShowWindow(w, SW_HIDE);
                        0
                    }
                    (WM_DESTROY, _) => {
                        PostQuitMessage(0);
                        0
                    }
                    _ => DefWindowProcW(w, m, a, b),
                }
            }
        }
        let mib: usize = std::env::var("FORJAL_VENTANA_MB")
            .ok()
            .and_then(|it| it.parse().ok())
            .unwrap_or(WEIGHS);
        let weight = vec![1u8; mib * 1024 * 1024];
        let class: Vec<u16> = "ForjalPrueba\0".encode_utf16().collect();
        // SAFETY: clase y ventana propias; los textos acaban en nulo y viven hasta el final.
        unsafe {
            let registered = WNDCLASSW {
                lpfnWndProc: Some(react),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&registered);
            let none = std::ptr::null_mut();
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                300,
                200,
                none,
                none,
                none,
                std::ptr::null(),
            );
            assert!(!window.is_null());
            ShowWindow(window, SW_SHOWMINNOACTIVE);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, none, 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
        assert_eq!(weight[weight.len() - 1], 1);
    }

    struct Fake {
        child: std::process::Child,
        exe: PathBuf,
        _dir: TestDir,
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    /// Lo abre con otro nombre: así no se mezcla con lo que otras pruebas tengan en marcha.
    fn start(how: &str, mib: usize) -> Fake {
        let dir = TestDir::new(&format!("ventana-{how}"));
        let exe = dir.path().join("programa.exe");
        let me = std::env::current_exe().expect("este ejecutable");
        if std::fs::hard_link(&me, &exe).is_err() {
            std::fs::copy(&me, &exe).expect("copiar");
        }
        let child = std::process::Command::new(&exe)
            .args([
                "--exact",
                "system::room::tests::real::ventana_de_mentira",
                "--nocapture",
            ])
            .env(HOW, how)
            .env("FORJAL_VENTANA_MB", mib.to_string())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("abrir");
        Fake {
            child,
            exe,
            _dir: dir,
        }
    }

    impl Fake {
        /// Como lo ve ForJalAI. `me` no es este proceso: si lo fuera, sería cosa suya.
        fn seen(&self) -> Option<Program> {
            let same = |one: &Program| plain(&one.exe) == plain(&self.exe);
            let desk = desk();
            let now = desk.look().expect("se ve");
            desk.programs(&now).expect("se ve").into_iter().find(same)
        }

        fn windows(&self) -> usize {
            let now = desk().look().expect("se ve");
            let own = now.iter().filter(|it| it.pid == self.child.id());
            own.map(|it| it.windows.len()).sum()
        }

        fn ready(&self) -> Program {
            let from = Instant::now();
            loop {
                let seen = self
                    .seen()
                    .filter(|it| !it.windows.is_empty() && it.ram > 300 * 1024 * 1024);
                match seen {
                    Some(program) => return program,
                    None => assert!(from.elapsed() < Duration::from_secs(20), "no se abre"),
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    /// Un ForJalAI que no es este proceso, sino uno cualquiera del usuario: el que abrió las pruebas.
    fn desk() -> RealDesk {
        let mut system = sysinfo::System::new();
        system.refresh_processes();
        let me = sysinfo::Pid::from_u32(std::process::id());
        // Un hermano cualquiera no vale: tiene que estar en su sesión y no ser antepasado.
        let mine = system.process(me).and_then(|it| it.session_id());
        let above = {
            let mut line = vec![me];
            while let Some(parent) = system
                .process(line[line.len() - 1])
                .and_then(|it| it.parent())
            {
                if line.contains(&parent) {
                    break;
                }
                line.push(parent);
            }
            line
        };
        let other = system.processes().iter().find(|(pid, one)| {
            !above.contains(pid) && one.session_id() == mine && one.name() == "sihost.exe"
        });
        RealDesk {
            me: other
                .expect("sihost.exe está en todas las sesiones")
                .0
                .as_u32(),
            since: Instant::now(),
        }
    }

    #[test]
    fn se_ve_se_mide_y_se_le_pide_como_al_pulsar_su_x() {
        let _guard = crate::processes::native_tests::tree_guard();
        let started = [
            ("cierra", CloseOutcome::Closed),
            ("pregunta", CloseOutcome::Asking),
            ("bandeja", CloseOutcome::Background),
        ]
        .map(|(how, expected)| (start(how, WEIGHS), expected));
        for (fake, _) in &started {
            let seen = fake.ready();
            assert_eq!(seen.windows.len(), 1);
            let mib = seen.ram / (1024 * 1024);
            assert!(
                (WEIGHS as u64..WEIGHS as u64 + 80).contains(&mib),
                "{mib} MB"
            );
        }
        std::thread::scope(|scope| {
            for (fake, expected) in &started {
                scope.spawn(move || {
                    let id = fake.ready().id();
                    assert_eq!(close(&desk(), &id).expect("se pide"), *expected);
                });
            }
        });
        // El que preguntaba sigue ahí: nadie lo ha cerrado a la fuerza.
        assert_eq!(
            started.each_ref().map(|(fake, _)| fake.windows()),
            [0, 1, 0]
        );
        let alive = started.map(|(mut fake, _)| fake.child.try_wait().unwrap().is_none());
        assert_eq!(alive, [false, true, true]);
    }

    /// A mano (`--ignored --nocapture`): lo que sale en este equipo, lo que tarda en mirarse y si
    /// acierta con lo que se gana al cerrar un programa.
    #[test]
    #[ignore = "abre un programa de 1,5 GB y depende de lo que haya abierto"]
    fn hacer_sitio_de_verdad() {
        let from = Instant::now();
        let desk = desk();
        let (processes, folders) = see(desk.me, true).expect("se ve");
        let took = from.elapsed();
        let everything = Everything::new(&processes, &folders, desk.me);
        let room = summary(&everything, ram_now(), machine::name);
        println!(
            "se mira en {took:?}: {}",
            serde_json::to_string_pretty(&room).unwrap()
        );
        let gb = |bytes: u64| bytes as f64 / 1e9;
        for mib in [1_500, 1_500, 310, 310] {
            let fake = start("cierra", mib);
            std::thread::sleep(Duration::from_secs(3));
            let seen = fake.ready();
            println!("comparte {:.3} GB", gb(seen.shared));
            let before = ram_now().expect("memoria").0;
            assert_eq!(
                close(&super::real::desk(), &seen.id()).expect("se pide"),
                CloseOutcome::Closed
            );
            std::thread::sleep(Duration::from_secs(1));
            let gained = gb(ram_now().expect("memoria").0) - gb(before);
            let error = 100.0 * (gb(seen.ram) - gained) / gained;
            println!(
                "dice {:.3} GB, se ganan {gained:.3}: {error:+.1} %",
                gb(seen.ram)
            );
        }
    }

    #[test]
    fn con_este_equipo_nada_de_la_lista_es_de_windows() {
        let desk = desk();
        let (processes, folders) = see(desk.me, true).expect("se ve");
        assert!(folders.windows.join("explorer.exe").is_file());
        let everything = Everything::new(&processes, &folders, desk.me);
        for program in everything.programs() {
            assert!(
                !comes_with_windows(&program.exe, &folders),
                "{:?}",
                program.exe
            );
            assert!(
                program
                    .windows
                    .iter()
                    .all(|it| program.own.iter().any(|(pid, _)| *pid == it.pid))
            );
        }
        let (free, total) = ram_now().expect("memoria");
        let system = everything.system_ram(total - free);
        assert!(system > 0 && system < total);
        // Un nombre de verdad, del propio archivo.
        assert!(machine::name(&folders.windows.join("explorer.exe")).is_some());
        assert_eq!(machine::name(Path::new(r"C:\no\existe.exe")), None);
    }
}
