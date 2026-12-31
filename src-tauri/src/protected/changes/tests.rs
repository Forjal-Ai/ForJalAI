//! De la propuesta al disco y vuelta, con la base y las copias de verdad.

use super::*;
use crate::engines::chat_ipc::InferenceManager;
use crate::projects::diff::tests::Dice;
use crate::projects::disk::Places;
use crate::projects::disk::tests::{TempDir, junction};
use crate::projects::draft::Draft;
use crate::projects::open::{OpenProject, open};
use crate::storage::ipc::{NewConversationInputDto, NewMessageInputDto};
use crate::storage::{MessageRole, MessageStatus, ProjectKind, ProjectRecord, StorageState};

struct Bench {
    dir: TempDir,
    runtime: ProtectedWorkspace,
    session: SessionId,
    projects: Projects,
    desk: Desk,
}

const ANSWER: &str = "r";

impl Bench {
    fn new(tag: &str) -> Self {
        let dir = TempDir::new(tag);
        std::fs::create_dir_all(dir.0.join("p")).unwrap();
        let db = dir.0.join("conversations.sqlite3");
        let runtime = ProtectedWorkspace::new(
            true,
            Arc::new(InferenceManager::new()),
            Arc::new(StorageState::open(&db)),
            db,
        );
        let session = runtime.session().unwrap();
        let bench = Self {
            desk: Desk::new(Copies::new(dir.0.join("copias"))),
            dir,
            runtime,
            session,
            projects: Projects::default(),
        };
        bench.open(ProjectKind::Folder, "p");
        let guarded = bench.runtime.guarded();
        guarded
            .conversation_create_in(
                &bench.session,
                "p",
                NewConversationInputDto {
                    id: "c".to_string(),
                    title: "x".to_string(),
                    system_prompt: None,
                    profile_id: None,
                    model_id: None,
                    created_at_ms: 1,
                    updated_at_ms: 1,
                },
            )
            .unwrap();
        for (id, role, status) in [
            ("q", MessageRole::User, None),
            (
                ANSWER,
                MessageRole::Assistant,
                Some(MessageStatus::Submitting),
            ),
        ] {
            guarded
                .message_append(
                    &bench.session,
                    "c",
                    NewMessageInputDto {
                        id: id.to_string(),
                        role,
                        content: "x".to_string(),
                        status,
                        created_at_ms: 1,
                        ..Default::default()
                    },
                )
                .unwrap();
        }
        bench
    }

    /// Abre (o vuelve a abrir, como tras reiniciar) el proyecto.
    fn open(&self, kind: ProjectKind, name: &str) {
        let opened = open(&self.dir.0.join(name), kind, &Places::default()).unwrap();
        let record = ProjectRecord {
            id: "p".to_string(),
            name: opened.name,
            kind,
            path: opened.path,
            created_at_ms: 1,
            opened_at_ms: 1,
        };
        let record = self
            .runtime
            .guarded()
            .project_opened(&self.session, record)
            .unwrap();
        self.projects.replace(Some(OpenProject {
            record,
            project: Arc::new(opened.project),
        }));
    }

    fn real(&self, name: &str) -> std::path::PathBuf {
        self.dir.0.join("p").join(name)
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.real(name)).unwrap()
    }

    /// El modelo propone eso y se guarda. Devuelve lo que ve el usuario.
    fn propose(&self, work: impl FnOnce(&Draft) -> Proposal) -> StoredChange {
        let project = self.projects.get("p").unwrap().project;
        let change = proposed(&work(&Draft::new(project)));
        self.runtime
            .guarded()
            .change_save(&self.session, ANSWER, &change)
            .unwrap();
        change
    }

    fn edit(&self, path: &str, old: &str, new: &str) -> StoredChange {
        self.propose(|draft| {
            draft
                .change(&rel(path), old, new, false, &AtomicBool::new(false))
                .unwrap()
        })
    }

    fn create(&self, path: &str, content: &str) -> StoredChange {
        self.propose(|draft| draft.create(&rel(path), content).unwrap())
    }

    fn decide(&self, decision: Decision) -> Result<AppliedDto, UiText> {
        decide(
            &self.runtime,
            &self.session,
            &self.projects,
            &self.desk,
            ANSWER,
            1,
            decision,
        )
    }

    fn apply(&self, seen: &StoredChange) -> Result<AppliedDto, UiText> {
        self.decide(Decision::Apply {
            seen: seen.result.clone(),
        })
    }

    fn undo(&self) -> Result<ChangeDto, UiText> {
        self.decide(Decision::Undo).map(|done| done.change)
    }

    fn check(&self) -> ChangeDto {
        let conversation = self.runtime.storage().conversation_get("c").unwrap();
        let changes = conversation.unwrap().changes;
        let mut seen = check(
            &self.runtime,
            &self.session,
            &self.projects,
            &self.desk,
            ANSWER,
            &changes[ANSWER],
        );
        assert_eq!(seen.len(), 1);
        seen.remove(0)
    }
}

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap()
}

fn code<T: std::fmt::Debug>(result: Result<T, UiText>) -> String {
    result.unwrap_err().code.to_string()
}

#[test]
fn aplicar_escribe_y_deshacer_lo_devuelve_byte_a_byte() {
    let bench = Bench::new("cambio");
    let before = b"uno\r\ndos\ntres\r\n\xF1";
    std::fs::write(bench.real("a.txt"), before).unwrap();
    let change = bench.edit("a.txt", "dos", "2\ny pico");
    assert_eq!(bench.read("a.txt"), before);

    let done = bench.apply(&change).unwrap();
    assert!(done.written);
    assert_eq!(done.change.change.state, ChangeState::Applied);
    assert_eq!(done.change.problem, None);
    assert_eq!(bench.read("a.txt"), b"uno\r\n2\ny pico\ntres\r\n\xF1");
    // Otra vez no hace nada más.
    assert!(bench.apply(&change).unwrap().written);

    // También tras reiniciar: todo sale de la base y de las copias.
    bench.open(ProjectKind::Folder, "p");
    let undone = bench.undo().unwrap();
    assert_eq!(undone.change.state, ChangeState::Undone);
    assert_eq!(bench.read("a.txt"), before);
    // Y se puede volver a aplicar.
    assert!(bench.apply(&undone.change).unwrap().written);
}

#[test]
fn un_archivo_nuevo_se_crea_con_sus_carpetas_y_al_deshacer_se_va() {
    let bench = Bench::new("cambio-nuevo");
    let change = bench.create("src/util/b.js", "hola\n");
    assert!(!bench.real("src").exists());
    assert!(bench.apply(&change).unwrap().written);
    assert_eq!(bench.read("src/util/b.js"), b"hola\n");
    bench.undo().unwrap();
    assert!(!bench.real("src").exists());

    // Si alguien lo ha tocado, no se borra.
    bench.apply(&change).unwrap();
    std::fs::write(bench.real("src/util/b.js"), "mío").unwrap();
    assert_eq!(code(bench.undo()), "change.refused.changed");
    assert_eq!(bench.read("src/util/b.js"), "mío".as_bytes());
    let seen = bench.check();
    assert_eq!(seen.problem.unwrap().code, "change.refused.changed");
    assert!(!seen.copy_left);
}

#[test]
fn si_el_archivo_ha_cambiado_no_se_escribe_y_se_ensena_lo_que_saldria() {
    let bench = Bench::new("cambio-movido");
    bench.dir.write("p/a.txt", "uno\ndos\n");
    let change = bench.edit("a.txt", "dos", "2");
    bench.dir.write("p/a.txt", "mío\nuno\ndos\n");

    let answer = bench.apply(&change).unwrap();
    assert!(!answer.written);
    assert_eq!(bench.read("a.txt"), "mío\nuno\ndos\n".as_bytes());
    let fresh = answer.change.change;
    assert!(fresh.moved);
    assert_eq!(fresh.state, ChangeState::Proposed);
    assert_ne!(
        (&fresh.result, &fresh.hunks),
        (&change.result, &change.hunks)
    );
    // Ya lo ha visto: ahora sí.
    assert!(bench.apply(&fresh).unwrap().written);
    assert_eq!(bench.read("a.txt"), "mío\nuno\n2\n".as_bytes());
    bench.undo().unwrap();
    assert_eq!(bench.read("a.txt"), "mío\nuno\ndos\n".as_bytes());
}

#[test]
fn si_ya_no_encaja_se_dice_y_no_se_toca() {
    let bench = Bench::new("cambio-no-encaja");
    bench.dir.write("p/a.txt", "uno\ndos\n");
    let change = bench.edit("a.txt", "dos", "2");
    for now in ["uno\n", "dos\ndos\n"] {
        bench.dir.write("p/a.txt", now);
        assert_eq!(code(bench.apply(&change)), "change.refused.unfit");
        assert_eq!(bench.read("a.txt"), now.as_bytes());
        assert_eq!(bench.check().problem.unwrap().code, "change.refused.unfit");
    }
    std::fs::remove_file(bench.real("a.txt")).unwrap();
    assert_eq!(code(bench.apply(&change)), "change.refused.missing");
    // Vuelve a estar como lo leyó el modelo: se puede.
    bench.dir.write("p/a.txt", "uno\ndos\n");
    assert_eq!(bench.check().problem, None);
}

#[test]
fn uno_nuevo_no_pisa_el_que_haya_puesto_el_usuario() {
    let bench = Bench::new("cambio-pisa");
    let change = bench.create("b.js", "hola\n");
    bench.dir.write("p/b.js", "mío");
    assert_eq!(code(bench.apply(&change)), "change.refused.exists");
    assert_eq!(bench.read("b.js"), "mío".as_bytes());
}

#[test]
fn deshacer_no_pisa_lo_que_se_haya_escrito_despues() {
    let bench = Bench::new("cambio-despues");
    bench.dir.write("p/a.txt", "uno\ndos\n");
    let change = bench.edit("a.txt", "dos", "2");
    bench.apply(&change).unwrap();
    bench.dir.write("p/a.txt", "uno\n2\ny más\n");
    assert_eq!(code(bench.undo()), "change.refused.changed");
    assert_eq!(bench.read("a.txt"), "uno\n2\ny más\n".as_bytes());
    // Queda la copia, para guardarla en otro sitio.
    assert!(bench.check().copy_left);
    let (name, copy) = copy_of(&bench.runtime, &bench.desk, ANSWER, 1).unwrap();
    assert_eq!(
        (name.as_str(), copy.as_slice()),
        ("a.txt", &b"uno\ndos\n"[..])
    );
}

#[test]
fn sin_copia_no_se_puede_deshacer_y_se_dice_antes() {
    let bench = Bench::new("cambio-sin-copia");
    bench.dir.write("p/a.txt", "uno\n");
    let change = bench.edit("a.txt", "uno", "1");
    bench.apply(&change).unwrap();
    std::fs::remove_dir_all(bench.dir.0.join("copias")).unwrap();
    assert_eq!(bench.check().problem.unwrap().code, "change.refused.noCopy");
    assert_eq!(code(bench.undo()), "change.refused.noCopy");
    assert_eq!(bench.read("a.txt"), b"1\n");
}

#[test]
fn si_no_se_puede_guardar_la_copia_no_se_escribe() {
    let bench = Bench::new("cambio-copia-falla");
    bench.dir.write("p/a.txt", "uno\n");
    let change = bench.edit("a.txt", "uno", "1");
    // Donde irían las copias hay un archivo.
    bench.dir.write("copias", "estorbo");
    assert_eq!(code(bench.apply(&change)), "change.error.copy");
    assert_eq!(bench.read("a.txt"), b"uno\n");
    assert_eq!(bench.check().change.state, ChangeState::Proposed);
}

#[test]
fn no_se_quiere_y_despues_si() {
    let bench = Bench::new("cambio-no");
    bench.dir.write("p/a.txt", "uno\n");
    let change = bench.edit("a.txt", "uno", "1");
    let no = bench.decide(Decision::Reject).unwrap().change;
    assert_eq!(no.change.state, ChangeState::Rejected);
    assert_eq!(bench.read("a.txt"), b"uno\n");
    assert!(bench.apply(&change).unwrap().written);
    // Uno aplicado no se puede dar por no querido: hay que deshacerlo.
    let still = bench.decide(Decision::Reject).unwrap().change;
    assert_eq!(still.change.state, ChangeState::Applied);
}

#[test]
fn lo_que_se_oculta_despues_de_proponerlo_no_se_toca() {
    let bench = Bench::new("cambio-oculto");
    bench.dir.write("p/.env", "CLAVE=1\n");
    let project = bench.projects.get("p").unwrap().project;
    project.show(&rel(".env")).unwrap();
    let change = bench.edit(".env", "1", "2");
    // Al volver a abrir el proyecto, lo enseñado se olvida.
    bench.open(ProjectKind::Folder, "p");
    assert_eq!(code(bench.apply(&change)), "change.refused.hidden");
    assert_eq!(bench.read(".env"), b"CLAVE=1\n");
    // Ni se deshace uno aplicado mientras se enseñaba.
    let show = || {
        let project = bench.projects.get("p").unwrap().project;
        project.show(&rel(".env")).unwrap();
    };
    show();
    bench.apply(&change).unwrap();
    bench.open(ProjectKind::Folder, "p");
    assert_eq!(code(bench.undo()), "change.refused.hidden");
    assert_eq!(bench.read(".env"), b"CLAVE=2\n");
    show();
    bench.undo().unwrap();
    assert_eq!(bench.read(".env"), b"CLAVE=1\n");
}

#[test]
fn una_carpeta_cambiada_por_un_enlace_entre_la_propuesta_y_el_clic() {
    let bench = Bench::new("cambio-enlace");
    bench.dir.write("p/src/a.txt", "uno\n");
    bench.dir.write("fuera/a.txt", "uno\n");
    let change = bench.edit("src/a.txt", "uno", "1");
    std::fs::remove_dir_all(bench.real("src")).unwrap();
    junction(&bench.real("src"), &bench.dir.0.join("fuera"));
    assert_eq!(code(bench.apply(&change)), "change.refused.link");
    assert_eq!(
        std::fs::read(bench.dir.0.join("fuera/a.txt")).unwrap(),
        b"uno\n"
    );
}

#[test]
fn si_se_escribio_y_no_dio_tiempo_a_apuntarlo_se_da_por_aplicado() {
    let bench = Bench::new("cambio-cortado");
    bench.dir.write("p/a.txt", "uno\n");
    let change = bench.edit("a.txt", "uno", "1");
    // Lo que deja un cierre justo después de escribir: la copia y el archivo.
    bench.desk.copies.save(b"uno\n").unwrap();
    bench.dir.write("p/a.txt", "1\n");
    let seen = bench.check();
    assert_eq!(
        (seen.change.state, seen.problem),
        (ChangeState::Applied, None)
    );
    bench.undo().unwrap();
    assert_eq!(bench.read("a.txt"), b"uno\n");
    drop(change);

    let bench = Bench::new("cambio-cortado-nuevo");
    bench.create("b.txt", "hola");
    bench.dir.write("p/b.txt", "hola");
    assert_eq!(bench.check().change.state, ChangeState::Applied);
}

#[test]
fn en_un_zip_no_se_escribe() {
    use std::io::Write;
    let bench = Bench::new("cambio-zip");
    let path = bench.dir.0.join("p.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    zip.start_file("a.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"uno\n").unwrap();
    zip.finish().unwrap();
    let before = std::fs::read(&path).unwrap();
    let opened = open(&path, ProjectKind::Zip, &Places::default()).unwrap();
    let record = bench.projects.get("p").unwrap().record;
    bench.projects.replace(Some(OpenProject {
        record,
        project: Arc::new(opened.project),
    }));
    let change = bench.edit("a.txt", "uno", "1");
    assert_eq!(bench.check().problem, None);
    assert_eq!(code(bench.apply(&change)), "change.refused.zip");
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

/// Al guardarlo en una carpeta sigue siendo el mismo proyecto, y el cambio que
/// estaba propuesto se puede aplicar.
#[test]
fn un_zip_se_guarda_en_una_carpeta_y_se_sigue_con_ella() {
    use std::io::Write;
    let bench = Bench::new("cambio-zip-carpeta");
    let path = bench.dir.0.join("mi-web.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, text) in [("src/a.txt", "uno\r\n"), (".env", "CLAVE=1")] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    let opened = open(&path, ProjectKind::Zip, &Places::default()).unwrap();
    let record = ProjectRecord {
        kind: ProjectKind::Zip,
        path: opened.path,
        ..bench.projects.get("p").unwrap().record
    };
    let guarded = bench.runtime.guarded();
    guarded.project_moved(&bench.session, &record).unwrap();
    bench.projects.replace(Some(OpenProject {
        record,
        project: Arc::new(opened.project),
    }));
    let change = bench.edit("src/a.txt", "uno", "1");

    let full = bench.dir.0.join("con-algo");
    bench.dir.write("con-algo/mio.txt", "mío");
    let folder = bench.dir.0.join("nueva");
    std::fs::create_dir(&folder).unwrap();
    let Bench {
        dir,
        runtime,
        session,
        projects,
        desk,
    } = bench;
    let work = Work {
        runtime: Arc::new(runtime),
        projects: Arc::new(projects),
        desk: Arc::new(desk),
        session,
    };
    let places = Places::default();
    assert_eq!(
        code(settle(&work, "p", &full, &places)),
        "project.unpack.notEmpty"
    );
    // Una carpeta que ya es de otro proyecto, aunque ahora esté vacía.
    let taken = dir.0.join("de-otro");
    std::fs::create_dir(&taken).unwrap();
    let other = ProjectRecord {
        id: "otro".to_string(),
        path: taken.to_string_lossy().to_uppercase(),
        ..work.projects.get("p").unwrap().record
    };
    let guarded = work.runtime.guarded();
    guarded.project_opened(&work.session, other).unwrap();
    assert_eq!(
        code(settle(&work, "p", &taken, &places)),
        "project.unpack.taken"
    );
    // Tampoco si se quitó de la lista: volvería al abrir su carpeta.
    guarded.project_unlist(&work.session, "otro").unwrap();
    assert_eq!(
        code(settle(&work, "p", &taken, &places)),
        "project.unpack.taken"
    );
    assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 0);

    let moved = settle(&work, "p", &folder, &places).unwrap();
    assert_eq!(moved.record.kind, ProjectKind::Folder);
    assert!(moved.record.path.ends_with("\\nueva"));
    assert_eq!(
        work.runtime.storage().projects_list().unwrap(),
        [moved.record]
    );
    assert_eq!(std::fs::read(folder.join(".env")).unwrap(), b"CLAVE=1");

    let seen = change.result.clone();
    let done = work.decide(ANSWER, 1, Decision::Apply { seen }).unwrap();
    assert!(done.written);
    assert_eq!(std::fs::read(folder.join("src/a.txt")).unwrap(), b"1\r\n");
    // Ya es una carpeta: no hay nada que guardar otra vez.
    assert!(settle(&work, "p", &folder, &places).is_err());
    drop(dir);
}

#[test]
fn con_el_proyecto_cerrado_no_se_hace_nada() {
    let bench = Bench::new("cambio-cerrado");
    bench.dir.write("p/a.txt", "uno\n");
    let change = bench.edit("a.txt", "uno", "1");
    bench.projects.replace(None);
    assert_eq!(code(bench.apply(&change)), "project.error.notOpen");
    assert_eq!(bench.check().problem.unwrap().code, "project.error.notOpen");
    assert_eq!(bench.read("a.txt"), b"uno\n");
}

/// Doscientas veces aplicar y deshacer, con todas las codificaciones y los saltos
/// de línea mezclados, comparando los bytes.
#[test]
fn doscientas_vueltas_al_azar_devuelven_los_mismos_bytes() {
    use crate::projects::text::{Encoding, encode};
    let bench = Bench::new("cambio-vueltas");
    let mut dice = Dice(112);
    let encodings = [
        Encoding::Utf8,
        Encoding::Utf8Mark,
        Encoding::Utf16Le,
        Encoding::Utf16Be,
        Encoding::Windows1252,
    ];
    for round in 0..200 {
        let mut text = String::new();
        for line in 0..1 + dice.below(30) {
            text.push_str(&format!("línea {line} ñ€ {}", dice.below(4)));
            text.push_str(["\n", "\r\n", "\n", "\r\n\r\n"][dice.below(4)]);
        }
        if dice.below(2) == 0 {
            text.push_str("sin salto");
        }
        let encoding = encodings[dice.below(encodings.len())];
        let before = encode(&text, encoding).unwrap();
        std::fs::write(bench.real("a.txt"), &before).unwrap();
        let old = format!("línea {} ñ€", dice.below(text.matches("línea").count()));
        let new = ["", "otra ñ", "dos\nlíneas €", "fin\n"][dice.below(4)];
        // «línea 1 ñ€» solo está una vez: el número lleva un espacio detrás.
        let change = bench.edit("a.txt", &old, new);
        let done = bench.apply(&change).unwrap();
        assert!(done.written, "vuelta {round}");
        let after = bench.read("a.txt");
        assert_ne!(after, before, "vuelta {round}");
        let expected = encode(&text.replacen(&old, new, 1), encoding).unwrap();
        // Los saltos de línea de lo nuevo son los de su alrededor; lo demás, exacto.
        let bare = |bytes: &[u8]| {
            let (text, encoding) = crate::projects::text::read(bytes).unwrap();
            (crate::projects::diff::plain(&text), encoding)
        };
        assert_eq!(bare(&after), bare(&expected), "vuelta {round}");
        bench.undo().unwrap();
        assert_eq!(bench.read("a.txt"), before, "vuelta {round}");
    }
}
