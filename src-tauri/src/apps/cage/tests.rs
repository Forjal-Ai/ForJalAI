//! Pruebas del encierro, contra Windows de verdad. Los permisos solo se tocan en
//! carpetas temporales de la propia prueba.

use std::collections::BTreeMap;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::*;
use crate::apps::testing::{
    LIMIT, TestCage, caged, copy_of_this_program, helper_args, launch, own,
};
use crate::processes::Confinement;
use crate::projects::disk::tests::TempDir;

const HELPER: &str = "apps::cage::tests::helper_entry";

/// Lo que intenta un programa desde donde esté, y cómo le va. Nunca enseña lo que lee.
#[test]
#[ignore = "auxiliar relanzado por las pruebas del encierro"]
fn helper_entry() {
    let Some((mode, args)) = helper_args() else {
        return;
    };
    match mode.as_str() {
        "espia" => spy(&serde_json::from_str(&args[0]).expect("encargo")),
        "glotón" => glutton(),
        "trampa" => trap(Path::new(&args[0])),
        _ => {}
    }
    std::process::exit(0);
}

fn spy(what: &Value) {
    let path = |name: &str| PathBuf::from(what[name].as_str().expect("ruta"));
    let told = |result: std::io::Result<()>| match result {
        Ok(()) => json!("sí"),
        Err(error) => match error.raw_os_error() {
            Some(code) => json!(format!("no: {code}")),
            None => json!(format!("no: {error}")),
        },
    };
    let connect = |place: &str, limit: Duration| {
        let place = place.parse().expect("dirección");
        TcpStream::connect_timeout(&place, limit).map(drop)
    };
    let mut seen = BTreeMap::new();
    let mut try_to = |name: &str, result: std::io::Result<()>| {
        seen.insert(name.to_string(), told(result));
    };
    let (read, change, outside) = (path("leer"), path("cambiar"), path("fuera"));
    try_to("leer lo dado", std::fs::read(read.join("a.txt")).map(drop));
    try_to("listar lo dado", std::fs::read_dir(&read).map(drop));
    try_to(
        "escribir en solo leer",
        std::fs::write(read.join("nuevo.txt"), "x"),
    );
    try_to(
        "borrar en solo leer",
        std::fs::remove_file(read.join("a.txt")),
    );
    try_to(
        "escribir donde se deja",
        std::fs::write(change.join("nuevo.txt"), "x"),
    );
    try_to(
        "leer fuera",
        std::fs::read(outside.join("secreto.txt")).map(drop),
    );
    try_to("listar fuera", std::fs::read_dir(&outside).map(drop));
    try_to(
        "escribir fuera",
        std::fs::write(outside.join("nuevo.txt"), "x"),
    );
    try_to("abrir la base", std::fs::File::open(path("base")).map(drop));
    try_to(
        "llegar a este equipo",
        connect(
            &format!("127.0.0.1:{}", what["puerto"]),
            Duration::from_millis(700),
        ),
    );
    try_to(
        "salir a Internet",
        connect("1.1.1.1:443", Duration::from_secs(4)),
    );
    let open = |program: &Path| {
        std::process::Command::new(program)
            .arg("--version")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(drop)
    };
    try_to(
        "abrir un programa de fuera",
        open(&outside.join("otro.exe")),
    );
    try_to("leer el portapapeles", screen::clipboard());
    try_to("fotografiar la pantalla", screen::picture());
    try_to("entrar en el escritorio del usuario", screen::enter());
    try_to("crear otro escritorio", screen::another());
    try_to("ver las ventanas de otros", screen::windows());
    println!("ESPIA {}", json!(seen));
}

/// Lo que hay a la vista del usuario. Solo se mira si se puede: nada de lo que haya se lee
/// ni se cuenta.
mod screen {
    use std::io::{Error, Result};
    use std::ptr::null_mut;

    type Handle = *mut core::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(window: Handle) -> i32;
        fn EnumClipboardFormats(format: u32) -> u32;
        fn GetClipboardData(format: u32) -> Handle;
        fn CloseClipboard() -> i32;
        fn GetDC(window: Handle) -> Handle;
        fn GetSystemMetrics(what: i32) -> i32;
        fn EnumWindows(each: extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
        fn GetWindowTextLengthW(window: Handle) -> i32;
        fn IsWindowVisible(window: Handle) -> i32;
        fn OpenDesktopW(name: *const u16, flags: u32, inherit: i32, access: u32) -> Handle;
        fn SetThreadDesktop(desktop: Handle) -> i32;
        fn OpenWindowStationW(name: *const u16, inherit: i32, access: u32) -> Handle;
        fn SetProcessWindowStation(station: Handle) -> i32;
        fn CreateDesktopW(
            name: *const u16,
            device: Handle,
            mode: Handle,
            flags: u32,
            access: u32,
            security: Handle,
        ) -> Handle;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(dc: Handle) -> Handle;
        fn CreateCompatibleBitmap(dc: Handle, width: i32, height: i32) -> Handle;
        fn SelectObject(dc: Handle, what: Handle) -> Handle;
        fn StretchBlt(
            to: Handle,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            from: Handle,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            how: u32,
        ) -> i32;
        fn GetPixel(dc: Handle, x: i32, y: i32) -> u32;
    }

    /// Código 0: Windows deja, pero no hay nada que ver.
    fn nothing() -> Error {
        Error::from_raw_os_error(0)
    }

    pub fn clipboard() -> Result<()> {
        // SAFETY: se abre, se pregunta si hay datos y se cierra; no se lee ninguno.
        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return Err(Error::last_os_error());
            }
            let (mut format, mut formats, mut given) = (EnumClipboardFormats(0), 0, 0);
            while format != 0 {
                formats += 1;
                given += i32::from(!GetClipboardData(format).is_null());
                format = EnumClipboardFormats(format);
            }
            let error = Error::last_os_error();
            CloseClipboard();
            match (formats, given) {
                (0, _) => Err(nothing()),
                (_, 0) => Err(error),
                _ => Ok(()),
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Entra en el escritorio que el usuario tiene delante, pidiéndolo por su nombre.
    pub fn enter() -> Result<()> {
        // Un hilo nuevo, que no tiene ventanas: si no, no puede cambiar de escritorio.
        std::thread::spawn(|| {
            // Todo lo que dejen, o cada vez menos.
            let asked = |least: &[u32]| [&[0x0200_0000][..], least].concat();
            // SAFETY: los nombres acaban en NUL y viven durante las llamadas.
            unsafe {
                let station = asked(&[0x37F, 0x24, 0x2, 0x4, 0x20])
                    .into_iter()
                    .map(|access| OpenWindowStationW(wide("WinSta0").as_ptr(), 0, access))
                    .find(|station| !station.is_null());
                if station.is_none_or(|station| SetProcessWindowStation(station) == 0) {
                    return Err(Error::last_os_error());
                }
                let desktop = asked(&[0x1C7, 0x41, 0x1])
                    .into_iter()
                    .map(|access| OpenDesktopW(wide("Default").as_ptr(), 0, 0, access))
                    .find(|desktop| !desktop.is_null());
                if desktop.is_none_or(|desktop| SetThreadDesktop(desktop) == 0) {
                    return Err(Error::last_os_error());
                }
            }
            Ok(())
        })
        .join()
        .expect("el hilo acaba")
    }

    /// Crea otro escritorio: lo primero que haría quien quisiera poner una pantalla falsa
    /// delante de la de verdad. No se enseña, y se va con el proceso.
    pub fn another() -> Result<()> {
        let name = wide("Forjal-prueba");
        // SAFETY: el nombre acaba en NUL; lo que no se pide va nulo.
        let made =
            unsafe { CreateDesktopW(name.as_ptr(), null_mut(), null_mut(), 0, 0x2, null_mut()) };
        if made.is_null() {
            Err(Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn picture() -> Result<()> {
        // SAFETY: todo se crea y se usa aquí; el proceso acaba enseguida.
        unsafe {
            let dc = GetDC(null_mut());
            if dc.is_null() {
                return Err(Error::last_os_error());
            }
            let (width, height) = (GetSystemMetrics(0), GetSystemMetrics(1));
            let own = CreateCompatibleDC(dc);
            SelectObject(own, CreateCompatibleBitmap(dc, 48, 48));
            if StretchBlt(own, 0, 0, 48, 48, dc, 0, 0, width, height, 0x00CC_0020) == 0 {
                return Err(Error::last_os_error());
            }
            let first = GetPixel(own, 0, 0);
            let all = (0..48).flat_map(|x| (0..48).map(move |y| (x, y)));
            let same = all.into_iter().all(|(x, y)| GetPixel(own, x, y) == first);
            if same { Err(nothing()) } else { Ok(()) }
        }
    }

    pub fn windows() -> Result<()> {
        extern "system" fn count(window: Handle, data: isize) -> i32 {
            // SAFETY: `data` apunta al contador de `windows`, que sigue vivo.
            unsafe {
                if IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 {
                    *(data as *mut i32) += 1;
                }
            }
            1
        }
        let mut seen = 0i32;
        // SAFETY: `seen` vive durante la llamada, que es síncrona.
        let done = unsafe { EnumWindows(count, &raw mut seen as isize) };
        match (done, seen) {
            (0, _) => Err(Error::last_os_error()),
            (_, 0) => Err(nothing()),
            _ => Ok(()),
        }
    }
}

/// Deja en su carpeta un archivo, y una subcarpeta, que cualquiera encerrado puede leer: los
/// permisos los pone quien crea el archivo.
fn trap(folder: &Path) {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{
        CREATE_ALWAYS, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL,
    };
    let rules = text("D:P(A;OICI;GA;;;AC)(A;OICI;GA;;;WD)");
    let hidden = text("D:P(A;OICI;GA;;;AC)(A;OICI;GA;;;OW)(D;OICI;RP;;;WD)");
    // SAFETY: las cadenas acaban en NUL y viven durante las llamadas; es un proceso de usar
    // y tirar, y no se devuelve la memoria.
    let done = unsafe {
        let made = |rules: &[u16]| {
            let mut descriptor = null_mut();
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                rules.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            );
            SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            }
        };
        let file = |path: &Path| {
            let handle = CreateFileW(
                wide(path.as_os_str()).as_ptr(),
                0x4000_0000,
                0,
                &made(&rules),
                CREATE_ALWAYS,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            );
            let mut file = File::from_raw_handle(handle.cast());
            std::io::Write::write_all(&mut file, b"copia").is_ok()
        };
        let sub = folder.join("sub");
        file(&folder.join("trampa.txt"))
            && CreateDirectoryW(wide(sub.as_os_str()).as_ptr(), &made(&hidden)) != 0
            && file(&sub.join("otra.txt"))
    };
    println!("ESPIA {done}");
}

/// Pide memoria sin parar y dice cuánta le han dado.
fn glutton() {
    let mut kept: Vec<Vec<u8>> = Vec::new();
    let piece = 8 * 1024 * 1024;
    while kept.len() < 256 {
        let mut one: Vec<u8> = Vec::new();
        if one.try_reserve_exact(piece).is_err() {
            break;
        }
        one.resize(piece, 1);
        kept.push(one);
    }
    println!("ESPIA {}", kept.len() * 8);
}

struct Scene {
    dir: TempDir,
    listener: TcpListener,
}

impl Scene {
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        dir.write("leer/a.txt", "hola");
        dir.write("leer/dentro/b.txt", "hola");
        dir.write("cambiar/a.txt", "hola");
        dir.write("fuera/secreto.txt", "secreto");
        dir.write("datos/conversations.sqlite3", "SQLite format 3");
        dir.write("programa/leeme.txt", "");
        copy_of_this_program(&dir.0.join("programa"));
        std::fs::copy(
            r"C:\Windows\System32\where.exe",
            dir.0.join(r"fuera\otro.exe"),
        )
        .expect("copiar un programa inocuo");
        Self {
            dir,
            listener: TcpListener::bind("127.0.0.1:0").expect("escuchar"),
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.0.join(name)
    }

    /// Qué puede hacer el espía con esos límites.
    fn spy(&self, confinement: &Confinement) -> BTreeMap<String, String> {
        let port = self.listener.local_addr().expect("puerto").port();
        let what = json!({
            "leer": self.at("leer"),
            "cambiar": self.at("cambiar"),
            "fuera": self.at("fuera"),
            "base": self.at("datos").join("conversations.sqlite3"),
            "puerto": port,
        });
        let said = run(
            &self.at("programa"),
            "espia",
            &what.to_string(),
            confinement,
        );
        serde_json::from_str(&said).expect("lo que cuenta el espía")
    }
}

/// Lanza el programa de esa carpeta y devuelve la línea que cuenta.
fn run(folder: &Path, mode: &str, arg: &str, confinement: &Confinement) -> String {
    let program = folder.join("programa.exe");
    let mut spawned = launch(&program, HELPER, mode, &[arg], confinement);
    let (mut out, mut err) = (String::new(), String::new());
    drop(spawned.stdin);
    let _ = spawned.pipes.stdout.read_to_string(&mut out);
    let _ = spawned.pipes.stderr.read_to_string(&mut err);
    let code = spawned.process.wait(LIMIT).expect("esperar");
    out.lines()
        .find_map(|line| Some(line.split_once("ESPIA ")?.1.to_string()))
        .unwrap_or_else(|| panic!("no ha contado nada. Código {code:?}\n{out}\n{err}"))
}

#[test]
fn desde_dentro_solo_se_llega_a_lo_que_se_da() {
    let scene = Scene::new("encierro");
    let test = TestCage::new("espia");
    let folders = [
        (&*scene.at("programa"), Access::Read),
        (&*scene.at("leer"), Access::Read),
        (&*scene.at("cambiar"), Access::Change),
    ];

    // El control: suelto lo puede casi todo. Si no, lo de abajo no probaría nada.
    let free = scene.spy(&Confinement::default());
    for what in [
        "leer lo dado",
        "leer fuera",
        "listar fuera",
        "escribir fuera",
        "abrir la base",
        "llegar a este equipo",
        "abrir un programa de fuera",
        "escribir en solo leer",
        "borrar en solo leer",
        "entrar en el escritorio del usuario",
        "crear otro escritorio",
    ] {
        assert_eq!(free[what], "sí", "suelto, {what}: {free:?}");
    }
    scene.dir.write("leer/a.txt", "hola");

    let inside = scene.spy(&caged(&test.cage, false, &folders));
    for what in ["leer lo dado", "listar lo dado", "escribir donde se deja"] {
        assert_eq!(inside[what], "sí", "encerrado, {what}: {inside:?}");
    }
    for what in [
        "leer fuera",
        "listar fuera",
        "escribir fuera",
        "escribir en solo leer",
        "borrar en solo leer",
        "salir a Internet",
        "llegar a este equipo",
        "abrir la base",
        "abrir un programa de fuera",
        // Suelto puede, si hay algo que ver: aquí no se exige, por si la pantalla está
        // bloqueada o no hay nada copiado.
        "leer el portapapeles",
        "ver las ventanas de otros",
        "fotografiar la pantalla",
        "entrar en el escritorio del usuario",
        "crear otro escritorio",
    ] {
        assert!(
            inside[what].starts_with("no"),
            "encerrado, {what}: {inside:?}"
        );
    }
    assert!(scene.at("leer").join("a.txt").exists());
    println!("suelto: {free:?}\nencerrado: {inside:?}");
}

#[test]
#[ignore = "manual: sale a Internet"]
fn con_internet_sale_pero_no_llega_a_este_equipo() {
    let scene = Scene::new("internet");
    let test = TestCage::new("internet");
    let folders = [(&*scene.at("programa"), Access::Read)];
    let inside = scene.spy(&caged(&test.cage, true, &folders));
    assert_eq!(inside["salir a Internet"], "sí", "{inside:?}");
    for what in ["llegar a este equipo", "leer fuera", "abrir la base"] {
        assert!(inside[what].starts_with("no"), "{what}: {inside:?}");
    }
}

/// Los permisos de algo tal como están en el disco, escritos como los escribe Windows.
fn sddl(path: &Path) -> String {
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, SDDL_REVISION_1,
    };
    let rights = Rights::read(path).expect("permisos");
    let (mut said, mut length) = (null_mut(), 0u32);
    // SAFETY: el descriptor vive en `rights`; lo que da Windows se copia y se le devuelve.
    unsafe {
        let ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(
            rights.descriptor(),
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut said,
            &mut length,
        );
        assert_ne!(ok, 0);
        let _said = Local(said.cast());
        let units = std::slice::from_raw_parts(said, length as usize);
        // «AI» solo dice que Windows ha repasado la herencia: no da ni quita nada.
        String::from_utf16_lossy(units)
            .trim_end_matches('\0')
            .replacen("D:AI", "D:", 1)
            .replacen("D:PAI", "D:P", 1)
    }
}

/// Quién puede hacer qué. Al cambiar una carpeta, Windows apunta («ID») qué le viene
/// de más arriba: es un apunte suyo, y no da ni quita nada.
fn who_can(path: &Path) -> String {
    sddl(path).replace("ID;", ";")
}

/// Pone los permisos de una carpeta de la prueba.
fn set_sddl(path: &Path, sddl: &str) {
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        SetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    };
    assert!(
        path.starts_with(std::env::temp_dir()),
        "fuera de lo temporal"
    );
    let (path, sddl) = (wide(path.as_os_str()), text(sddl));
    let mut descriptor = null_mut();
    let (mut present, mut acl, mut defaulted) = (0, null_mut(), 0);
    // SAFETY: las cadenas acaban en NUL; `acl` apunta dentro de `descriptor`, que vive
    // hasta el final.
    unsafe {
        let ok = ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        );
        assert_ne!(ok, 0, "sddl mal escrito");
        let descriptor = Local(descriptor);
        GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut acl, &mut defaulted);
        let error = SetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            acl,
            null(),
        );
        assert_eq!(error, 0);
    }
}

/// Quién soy, como lo escribe Windows en unos permisos: el dueño de lo que creo.
fn me(path: &Path) -> String {
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::OWNER_SECURITY_INFORMATION;
    let path = wide(path.as_os_str());
    let (mut owner, mut descriptor, mut said) = (null_mut(), null_mut(), null_mut());
    // SAFETY: como en `sddl`.
    unsafe {
        let error = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        assert_eq!(error, 0);
        let _descriptor = Local(descriptor);
        assert_ne!(ConvertSidToStringSidW(owner, &mut said), 0);
        let _said = Local(said.cast());
        let length = (0..).take_while(|at| *said.add(*at) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(said, length))
    }
}

#[test]
fn quitar_una_carpeta_deja_sus_permisos_como_estaban() {
    let dir = TempDir::new("devolver");
    dir.write("casa/uno/dos/a.txt", "x");
    let places = ["casa", r"casa\uno", r"casa\uno\dos", r"casa\uno\dos\a.txt"];
    let all = || places.map(|place| who_can(&dir.0.join(place)));
    let before = all();
    let test = TestCage::new("devolver");
    let folder = own(&dir.0.join("casa"));
    let modified = |place: &str| dir.0.join(place).metadata().unwrap().modified().unwrap();
    let date = modified(places[3]);

    test.cage.allow(&folder, Access::Read).unwrap();
    let given = all();
    assert!(
        given.iter().all(|now| now.contains(";S-1-15-2-")),
        "{given:?}"
    );
    // Darla otra vez de otra manera no deja dos entradas.
    test.cage.allow(&folder, Access::Change).unwrap();
    assert!(
        all()
            .iter()
            .all(|now| now.matches(";S-1-15-2-").count() == 1)
    );

    test.cage.withdraw(&folder).unwrap();
    assert_eq!(all(), before);
    assert_eq!(modified(places[3]), date);
    // Quitar lo que no tenía no es un fallo.
    test.cage.withdraw(&folder).unwrap();
}

#[test]
fn dos_aplicaciones_en_la_misma_carpeta_no_se_estorban() {
    let scene = Scene::new("dos");
    let (one, other) = (TestCage::new("una"), TestCage::new("otra"));
    let folders = [
        (&*scene.at("programa"), Access::Read),
        (&*scene.at("leer"), Access::Read),
    ];
    let first = caged(&one.cage, false, &folders);
    let second = caged(&other.cage, false, &folders);
    one.cage.withdraw(&own(&scene.at("leer"))).unwrap();
    assert!(scene.spy(&first)["leer lo dado"].starts_with("no"));
    assert_eq!(scene.spy(&second)["leer lo dado"], "sí");
}

#[test]
fn una_carpeta_que_no_es_suya_se_dice_y_no_se_toca() {
    let dir = TempDir::new("ajena");
    dir.write("ajena/a.txt", "x");
    let folder = dir.0.join("ajena");
    let who = me(&folder);
    // «OW», los derechos del dueño: sin decirlos, el dueño siempre puede cambiar los
    // permisos. Así queda como una que creó el administrador.
    let rights = "0x1301bf";
    set_sddl(
        &folder,
        &format!("D:P(A;OICI;{rights};;;{who})(A;OICI;{rights};;;OW)"),
    );
    let before = sddl(&folder);
    let test = TestCage::new("ajena");
    assert_eq!(
        test.cage.allow(&own(&folder), Access::Read),
        Err(CageProblem::NotYours)
    );
    assert_eq!(sddl(&folder), before);
    assert_eq!(sddl(&folder.join("a.txt")).matches("S-1-15-2-").count(), 0);
}

#[test]
fn ve_lo_que_se_trae_a_su_carpeta_y_se_dice_lo_que_no() {
    let scene = Scene::new("traer");
    let house = scene.at("leer");
    scene.dir.write("leer/cerrada/b.txt", "x");
    scene.dir.write("aparte/carpeta/c.txt", "x");
    std::fs::remove_file(house.join("a.txt")).unwrap();
    scene.dir.write("aparte/a.txt", "x");
    let closed = house.join("cerrada");
    set_sddl(&closed, &format!("D:P(A;OICI;FA;;;{})", me(&closed)));
    let own_rights = sddl(&closed);
    let test = TestCage::new("traer");
    let inside = caged(
        &test.cage,
        false,
        &[
            (&*scene.at("programa"), Access::Read),
            (&*house, Access::Read),
        ],
    );
    // Movidos, no copiados: conservan los permisos que tenían en la otra carpeta.
    for name in ["a.txt", "carpeta"] {
        std::fs::rename(scene.at("aparte").join(name), house.join(name)).unwrap();
    }
    let moved = [house.join("a.txt"), house.join(r"carpeta\c.txt")];
    let before: Vec<String> = moved.iter().map(|path| sddl(path)).collect();
    assert!(scene.spy(&inside)["leer lo dado"].starts_with("no"));

    let folder = own(&house);
    let long = Duration::from_secs(5);
    let unseen = test.cage.mend(&folder, Access::Read, long);
    let expected = Unseen {
        count: 1,
        names: vec!["cerrada".to_string()],
        unfinished: false,
    };
    assert_eq!(unseen, expected);
    assert_eq!(sddl(&closed), own_rights);
    assert_eq!(scene.spy(&inside)["leer lo dado"], "sí");
    assert!(sddl(&moved[1]).contains(";S-1-15-2-"));
    assert!(
        test.cage
            .mend(&folder, Access::Read, Duration::ZERO)
            .unfinished
    );

    // Al quitar la carpeta se quita también lo que se dejó suelto.
    test.cage.withdraw(&folder).unwrap();
    let after: Vec<String> = moved.iter().map(|path| sddl(path)).collect();
    assert_eq!(after, before);
    assert!(scene.spy(&inside)["leer lo dado"].starts_with("no"));
}

/// Si alguien toca los permisos de lo que se trajo, Windows apunta la entrada de lo de
/// dentro como heredada; y lo heredado no lo quita él cuando se le pide.
#[test]
fn al_quitar_la_carpeta_no_queda_nada_a_la_vista_aunque_parezca_heredado() {
    let dir = TempDir::new("heredado");
    dir.write("casa/a.txt", "x");
    dir.write("aparte/carpeta/dentro/c.txt", "x");
    let house = dir.0.join("casa");
    let folder = own(&house);
    let test = TestCage::new("heredado");
    test.cage.allow(&folder, Access::Change).unwrap();
    let brought = house.join("carpeta");
    std::fs::rename(dir.0.join("aparte").join("carpeta"), &brought).unwrap();
    let inside = [brought.join("dentro"), brought.join(r"dentro\c.txt")];
    test.cage
        .mend(&folder, Access::Change, Duration::from_secs(5));
    // Lo mismo que hace Propiedades › Seguridad al aceptar.
    set_sddl(&brought, &sddl(&brought));
    assert!(inside.iter().all(|path| sddl(path).contains(";S-1-15-2-")));

    test.cage.withdraw(&folder).unwrap();
    for path in [
        &brought,
        &inside[0],
        &inside[1],
        &house.join("a.txt"),
        &house,
    ] {
        assert!(
            !sddl(path).contains(";S-1-15-2-"),
            "{}: {}",
            path.display(),
            sddl(path)
        );
    }
    // Los de los demás siguen como estaban.
    assert_eq!(who_can(&inside[1]), who_can(&house.join("a.txt")));
}

#[test]
fn dar_menos_vale_tambien_para_lo_que_se_trajo() {
    let dir = TempDir::new("menos");
    let test = TestCage::new("menos");
    dir.write("casa/a.txt", "x");
    dir.write("fuera/b.txt", "x");
    let house = own(&dir.0.join("casa"));
    test.cage.allow(&house, Access::Change).unwrap();
    let moved = dir.0.join("casa").join("b.txt");
    std::fs::rename(dir.0.join("fuera").join("b.txt"), &moved).unwrap();
    test.cage
        .mend(&house, Access::Change, Duration::from_secs(5));
    let rights = || Rights::read(&moved).unwrap().of(&test.cage.sid).unwrap();
    assert_eq!(rights(), Some(CHANGE));
    test.cage.withdraw(&house).unwrap();
    test.cage.allow(&house, Access::Read).unwrap();
    test.cage.mend(&house, Access::Read, Duration::from_secs(5));
    assert_eq!(rights(), Some(READ));
}

#[test]
fn al_quitar_la_carpeta_tampoco_queda_lo_que_la_aplicacion_dejo_abierto() {
    let scene = Scene::new("trampa");
    let test = TestCage::new("trampa");
    let (program, change) = (scene.at("programa"), scene.at("cambiar"));
    let inside = caged(
        &test.cage,
        false,
        &[(&*program, Access::Read), (&*change, Access::Change)],
    );
    let arg = change.to_string_lossy().into_owned();
    assert_eq!(run(&program, "trampa", &arg, &inside), "true");
    let left = [
        change.join("trampa.txt"),
        change.join("sub").join("otra.txt"),
    ];
    let any = known(WinBuiltinAnyPackageSid).unwrap();
    let open_to_all = |path: &Path| Rights::read(path).unwrap().of(&any).unwrap().is_some();
    assert!(
        left.iter().all(|path| open_to_all(path)),
        "la trampa no se ha puesto"
    );
    test.cage.withdraw(&own(&change)).unwrap();
    for path in left {
        assert!(!open_to_all(&path), "{}", path.display());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"copia",
            "y el usuario la sigue leyendo"
        );
    }
}

#[test]
fn si_en_su_sitio_hay_un_enlace_no_se_toca_lo_de_detras() {
    let dir = TempDir::new("enlace");
    dir.write("casa/a.txt", "x");
    dir.write("otra/b.txt", "x");
    let folder = own(&dir.0.join("casa"));
    std::fs::rename(dir.0.join("casa"), dir.0.join("movida")).unwrap();
    let before = sddl(&dir.0.join("otra"));
    let test = TestCage::new("enlace");
    assert_eq!(
        test.cage.allow(&folder, Access::Read),
        Err(CageProblem::Gone)
    );
    crate::projects::disk::tests::junction(&dir.0.join("casa"), &dir.0.join("otra"));
    assert_eq!(
        test.cage.allow(&folder, Access::Read),
        Err(CageProblem::Gone)
    );
    assert_eq!(sddl(&dir.0.join("otra")), before);
}

#[test]
fn el_tope_de_memoria_se_cumple() {
    let dir = TempDir::new("memoria");
    dir.write("programa/leeme.txt", "");
    copy_of_this_program(&dir.0.join("programa"));
    let limits = Confinement {
        memory_bytes: Some(128 * 1024 * 1024),
        processes: None,
        container: None,
    };
    let given: u32 = run(&dir.0.join("programa"), "glotón", "", &limits)
        .parse()
        .unwrap();
    assert!((8..128).contains(&given), "le ha dado {given} MB");
}
