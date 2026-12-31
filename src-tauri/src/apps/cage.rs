//! El encierro de una aplicación (T9, fase 2a): un contenedor de Windows (AppContainer).
//!
//! Un programa que nace dentro no ve nada del usuario ni sale a Internet. Solo llega a
//! lo que se le permita, y quien lo hace cumplir es Windows, no la palabra del programa:
//! - **una carpeta**, con una entrada en sus permisos (Propiedades › Seguridad), para
//!   leer o también para cambiar. Ni los archivos ni sus fechas cambian;
//! - **Internet**, con una capacidad. Con ella alcanza también los aparatos de la red
//!   de casa. A este equipo (127.0.0.1) no llega nunca: ni al motor ni a otro programa.
//!
//! No hace falta ser administrador. Cada aplicación tiene el suyo: el permiso de una no
//! vale para otra, y quitárselo a una no se lo quita a las demás.

use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, GetSecurityInfo, SE_FILE_OBJECT, SET_ACCESS, SetEntriesInAclW,
    SetSecurityInfo, TRUSTEE_IS_SID, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_REVISION, AddAccessAllowedAceEx, AddAce,
    CONTAINER_INHERIT_ACE, CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, FreeSid,
    GetAce, GetFileSecurityW, GetLengthSid, GetSecurityDescriptorControl,
    GetSecurityDescriptorDacl, INHERIT_ONLY_ACE, InitializeAcl, InitializeSecurityDescriptor,
    OBJECT_INHERIT_ACE, PSID, SE_DACL_PROTECTED, SECURITY_DESCRIPTOR,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, SetKernelObjectSecurity, SetSecurityDescriptorDacl,
    UNPROTECTED_DACL_SECURITY_INFORMATION, WELL_KNOWN_SID_TYPE, WinBuiltinAnyPackageSid,
    WinCapabilityInternetClientSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetVolumeInformationByHandleW, READ_CONTROL, WRITE_DAC,
};

use crate::processes::{Container, Sid};
use crate::projects::disk::{Refusal, Root, raw, wide};
use crate::projects::names::RelPath;

/// Lo que contesta Windows si el contenedor ya estaba creado
/// (`HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)`).
const ALREADY_THERE: i32 = (0x8007_0000 | ERROR_ALREADY_EXISTS) as i32;
/// Leer y ejecutar: listar, abrir y atravesar una carpeta. Lo que se ejecute desde ahí
/// nace en el mismo encierro.
const READ: u32 = 0x0012_00A9;
/// Además, escribir, crear y borrar lo de dentro. No cambiar los permisos.
const CHANGE: u32 = 0x0013_01FF;
/// Leer, y crear archivos y carpetas. No borrar ni cambiar lo que ya hay.
const ADD: u32 = READ | 0x0002 | 0x0004;
/// `FILE_PERSISTENT_ACLS`: el disco guarda permisos por archivo.
const KEEPS_PERMISSIONS: u32 = 0x8;
/// Nombres que se enseñan de lo que no se va a ver.
const MAX_UNSEEN: usize = 5;

/// Lo que puede hacer una aplicación con una carpeta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Access {
    Read,
    Change,
}

/// Por qué no se ha podido encerrar, o dejarle una carpeta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CageProblem {
    /// Windows no ha creado el contenedor.
    Container(u32),
    /// La carpeta ya no está, o en su sitio hay otra cosa.
    Gone,
    /// Windows no deja al usuario cambiar sus permisos: no es suya.
    NotYours,
    /// El disco no guarda permisos por archivo, como una memoria USB.
    NoPermissions,
    Failed(u32),
}

/// El contenedor de una aplicación.
pub(crate) struct Cage {
    sid: Sid,
}

/// Lo que da Windows con `LocalAlloc`: se devuelve al soltarlo.
struct Local(*mut core::ffi::c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: lo reservó Windows para nosotros y solo se suelta aquí, una vez.
        // Con un puntero nulo no hace nada.
        unsafe { LocalFree(self.0) };
    }
}

fn text(text: &str) -> Vec<u16> {
    wide(std::ffi::OsStr::new(text))
}

/// Un SID que Windows conoce por su nombre.
fn known(which: WELL_KNOWN_SID_TYPE) -> Result<Sid, CageProblem> {
    // `SECURITY_MAX_SID_SIZE` son 68 bytes.
    let mut buffer = [0u32; 17];
    let mut size = size_of_val(&buffer) as u32;
    let sid: PSID = buffer.as_mut_ptr().cast();
    // SAFETY: la memoria es propia y `size` es su tamaño; si sale bien, dentro queda un
    // SID válido, que se copia antes de soltarla.
    unsafe {
        if CreateWellKnownSid(which, null_mut(), sid, &mut size) == 0 {
            return Err(last());
        }
        Sid::copy(sid).ok_or_else(last)
    }
}

fn last() -> CageProblem {
    // SAFETY: solo lee el último error de este hilo.
    CageProblem::Failed(unsafe { windows_sys::Win32::Foundation::GetLastError() })
}

impl Cage {
    /// El contenedor con ese nombre. Si no está, lo crea.
    pub(crate) fn open(name: &str) -> Result<Self, CageProblem> {
        let wide = text(name);
        let mut raw: PSID = null_mut();
        // SAFETY: las cadenas acaban en NUL y viven durante las llamadas; sin
        // capacidades, el puntero nulo con cuenta cero es lo que pide la función.
        let mut result = unsafe {
            CreateAppContainerProfile(
                wide.as_ptr(),
                wide.as_ptr(),
                wide.as_ptr(),
                null(),
                0,
                &mut raw,
            )
        };
        if result == ALREADY_THERE {
            // SAFETY: como arriba.
            result = unsafe { DeriveAppContainerSidFromAppContainerName(wide.as_ptr(), &mut raw) };
        }
        if result < 0 || raw.is_null() {
            return Err(CageProblem::Container(result.cast_unsigned()));
        }
        // SAFETY: Windows acaba de dar ese SID; se copia y se le devuelve.
        let sid = unsafe {
            let sid = Sid::copy(raw);
            FreeSid(raw);
            sid
        };
        Ok(Self {
            sid: sid.ok_or_else(last)?,
        })
    }

    /// El que tendría ese nombre, sin crearlo: basta para darle permisos.
    pub(crate) fn named(name: &str) -> Result<Self, CageProblem> {
        let wide = text(name);
        let mut raw: PSID = null_mut();
        // SAFETY: la cadena acaba en NUL y vive durante la llamada. Windows da el SID, que se
        // copia y se le devuelve.
        unsafe {
            let result = DeriveAppContainerSidFromAppContainerName(wide.as_ptr(), &mut raw);
            if result < 0 || raw.is_null() {
                return Err(CageProblem::Container(result.cast_unsigned()));
            }
            let sid = Sid::copy(raw);
            FreeSid(raw);
            Ok(Self {
                sid: sid.ok_or_else(last)?,
            })
        }
    }

    /// Lo borra, con la carpeta que Windows le reserva. Si no estaba, no pasa nada.
    pub(crate) fn delete(name: &str) {
        // SAFETY: la cadena acaba en NUL y vive durante la llamada.
        unsafe { DeleteAppContainerProfile(text(name).as_ptr()) };
    }

    /// Para nacer dentro de él.
    pub(crate) fn container(&self, internet: bool) -> Result<Container, CageProblem> {
        Ok(Container {
            sid: self.sid.clone(),
            capabilities: if internet {
                vec![known(WinCapabilityInternetClientSid)?]
            } else {
                Vec::new()
            },
        })
    }

    /// Le deja una carpeta con todo lo que hay dentro. Si ya la tenía, queda como se
    /// pide ahora.
    pub(crate) fn allow(&self, folder: &Root, access: Access) -> Result<(), CageProblem> {
        set_entry(folder, &self.sid, Some(access))
    }

    /// Le deja crear cosas en esa carpeta y hacer con ellas lo que quiera, pero no tocar lo
    /// que ya hay (T10, fase 2). Vale solo para esa carpeta: no pasa a lo de dentro, y por eso
    /// se da cuando ya está llena.
    pub(crate) fn allow_new(&self, folder: &Root) -> Result<(), CageProblem> {
        let rights = Rights::read(Path::new(&folder.path())).ok_or_else(last)?;
        let old = rights.list().ok_or(CageProblem::NoPermissions)?;
        put(folder, &with_new(old, &self.sid)?)
    }

    /// ¿La tiene ya, y para eso mismo? Rápido: no mira lo de dentro.
    pub(crate) fn has(&self, folder: &Root, access: Access) -> bool {
        let rights = match access {
            Access::Read => READ,
            Access::Change => CHANGE,
        };
        Rights::read(Path::new(&folder.path()))
            .and_then(|own| own.of(&self.sid))
            .is_some_and(|given| given == Some(rights))
    }

    /// ¿Puede cambiar ese archivo?
    #[cfg(test)]
    pub(crate) fn can_change(&self, file: &Path) -> bool {
        Rights::read(file).and_then(|own| own.of(&self.sid)) == Some(Some(CHANGE))
    }

    /// Se la quita. Deja de verla en el acto, aunque esté en marcha.
    ///
    /// Quien crea un archivo le pone los permisos que quiera: una aplicación puede dejar
    /// copias abiertas a cualquiera que vaya encerrado, y seguir leyéndolas después. Eso
    /// vuelve a tener los permisos de su carpeta.
    pub(crate) fn withdraw(&self, folder: &Root) -> Result<(), CageProblem> {
        set_entry(folder, &self.sid, None)?;
        let any = known(WinBuiltinAnyPackageSid)?;
        // Si la carpeta ya era así, como las de Archivos de programa, lo ha querido otro.
        let was_open =
            Rights::read(Path::new(&folder.path())).is_some_and(|rights| rights.opens_to_all(&any));
        // Lo que se le dejó suelto ([`Cage::mend`]) no se va con la carpeta.
        walk(folder, None, |path, full| {
            let rights = Rights::read(full);
            if !was_open
                && rights
                    .as_ref()
                    .is_some_and(|rights| rights.opens_to_all(&any))
            {
                let _ = inherit(folder, path);
                return true;
            }
            if matches!(
                rights.as_ref().and_then(|rights| rights.of(&self.sid)),
                Some(Some(_))
            ) {
                let _ = rights.map(|rights| rights.set(folder, path, &self.sid, None));
            }
            true
        });
        Ok(())
    }

    /// Le deja ver también lo que se ha traído a una carpeta suya después de dársela, y
    /// dice qué no va a ver.
    ///
    /// Al mover un archivo dentro del mismo disco, Windows le deja los permisos que
    /// tenía donde estaba: sin esto, un documento arrastrado a la carpeta no existiría
    /// para la aplicación. Se le añade a ese archivo solo la entrada suya. Una
    /// subcarpeta a la que alguien ha puesto permisos propios se respeta.
    ///
    /// Va de lo de fuera a lo de dentro y mira durante `limit` como mucho.
    pub(crate) fn mend(&self, folder: &Root, access: Access, limit: Duration) -> Unseen {
        let mut unseen = Unseen::default();
        let done = walk(folder, Some(Instant::now() + limit), |path, full| {
            let seen = Rights::read(full).is_none_or(|rights| match rights.of(&self.sid) {
                Some(None) if rights.are_closed() => false,
                Some(None) => rights.set(folder, path, &self.sid, Some(access)).is_ok(),
                _ => true,
            });
            if !seen {
                unseen.count += 1;
                if unseen.names.len() < MAX_UNSEEN {
                    unseen.names.push(path.to_string().replace('/', "\\"));
                }
            }
            seen
        });
        unseen.unfinished = !done;
        unseen
    }
}

/// Pasa por lo que hay en una carpeta, primero lo de más arriba. No sigue los enlaces:
/// llevan a otra parte. `visit` dice si se entra en lo que acaba de ver; devuelve si ha
/// dado tiempo a verlo todo.
fn walk(
    folder: &Root,
    end: Option<Instant>,
    mut visit: impl FnMut(&RelPath, &Path) -> bool,
) -> bool {
    let base = PathBuf::from(folder.path());
    let mut pending: VecDeque<Vec<String>> = VecDeque::from([Vec::new()]);
    while let Some(place) = pending.pop_front() {
        let full = place
            .iter()
            .fold(base.clone(), |full, part| full.join(part));
        for entry in std::fs::read_dir(&full).into_iter().flatten().flatten() {
            if end.is_some_and(|end| Instant::now() >= end) {
                return false;
            }
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let mut parts = place.clone();
            parts.push(name);
            let path = RelPath::from_parts(parts.clone());
            if visit(&path, &entry.path()) && kind.is_dir() {
                pending.push_back(parts);
            }
        }
    }
    true
}

/// Lo que una aplicación no puede ver de una carpeta que se le ha dado.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Unseen {
    pub count: usize,
    /// Los primeros, por su ruta dentro de la carpeta.
    pub names: Vec<String>,
    /// Hay más de lo que ha dado tiempo a mirar.
    pub unfinished: bool,
}

/// Deja leer una carpeta a cualquier programa encerrado: la de Node o la de Python, que
/// comparten las aplicaciones y no tienen nada del usuario.
pub(crate) fn share_with_caged(folder: &Root) -> Result<(), CageProblem> {
    set_entry(folder, &known(WinBuiltinAnyPackageSid)?, Some(Access::Read))
}

/// Algo de una carpeta, abierto para cambiarle los permisos. Se trabaja sobre lo ya
/// abierto y comprobado, como al leer un proyecto (decisión 124): si alguien lo cambia
/// por un enlace, no se toca lo de detrás.
fn open(folder: &Root, path: &RelPath) -> Result<File, CageProblem> {
    folder
        .reopen(path, READ_CONTROL | WRITE_DAC)
        .map_err(|refusal| match refusal {
            Refusal::Denied => CageProblem::NotYours,
            _ => CageProblem::Gone,
        })
}

/// Una lista de permisos igual que `old`, con la entrada de un contenedor puesta; con
/// `None`, sin ninguna suya. Las de los demás se quedan como están.
fn changed(old: *const ACL, sid: &Sid, access: Option<Access>) -> Result<Vec<u64>, CageProblem> {
    match access {
        Some(access) => with_entry(old, sid, access),
        None => without(old, sid),
    }
}

/// Lo que ocupa una lista. SAFETY: la da Windows, o la acaba de escribir.
unsafe fn size_of_list(list: *const ACL) -> usize {
    usize::from(unsafe { (*list).AclSize })
}

/// Lo que una entrada deja hacer a ese SID, si es suya. SAFETY: `entry` sale de `GetAce`.
/// Todas las que permiten empiezan igual: cabecera, permisos y el SID.
unsafe fn allows(entry: *mut core::ffi::c_void, sid: &Sid) -> Option<u32> {
    let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
    unsafe {
        ((*entry).Header.AceType == ALLOWED
            && EqualSid((&raw mut (*entry).SidStart).cast(), sid.as_ptr()) != 0)
            .then(|| (*entry).Mask)
    }
}

/// Quita también las que Windows da por heredadas, que son las que él se deja
/// (`REVOKE_ACCESS`): con una de esas, un archivo traído de fuera seguía a la vista de la
/// aplicación después de quitarle la carpeta.
fn without(old: *const ACL, sid: &Sid) -> Result<Vec<u64>, CageProblem> {
    // SAFETY: `old` es una lista válida de quien llama. `new` ocupa lo mismo, y dentro van
    // sus mismas entradas o menos: caben.
    unsafe {
        let size = size_of_list(old);
        let mut new = vec![0u64; size.div_ceil(8)];
        let list: *mut ACL = new.as_mut_ptr().cast();
        let revision = u32::from((*old).AclRevision);
        if InitializeAcl(list, size as u32, revision) == 0 {
            return Err(last());
        }
        for at in 0..u32::from((*old).AceCount) {
            let mut entry = null_mut();
            if GetAce(old, at, &mut entry) == 0 {
                return Err(last());
            }
            if allows(entry, sid).is_some() {
                continue;
            }
            let length = u32::from((*entry.cast::<ACE_HEADER>()).AceSize);
            if AddAce(list, revision, u32::MAX, entry, length) == 0 {
                return Err(last());
            }
        }
        Ok(new)
    }
}

fn with_entry(old: *const ACL, sid: &Sid, access: Access) -> Result<Vec<u64>, CageProblem> {
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: match access {
            Access::Read => READ,
            Access::Change => CHANGE,
        },
        grfAccessMode: SET_ACCESS,
        grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            ptstrName: sid.as_ptr().cast(),
            ..TRUSTEE_W::default()
        },
    };
    let mut made: *mut ACL = null_mut();
    // SAFETY: `entry` y el SID al que apunta viven durante la llamada, y `old` es una
    // lista válida de quien llama.
    let error = unsafe { SetEntriesInAclW(1, &entry, old, &mut made) };
    let _made = Local(made.cast());
    if error != 0 {
        return Err(CageProblem::Failed(error));
    }
    // SAFETY: `made` es la lista recién hecha, que vive hasta el final. `new` tiene sitio
    // para toda ella.
    unsafe {
        let size = size_of_list(made);
        let mut new = vec![0u64; size.div_ceil(8)];
        std::ptr::copy_nonoverlapping(made.cast::<u8>(), new.as_mut_ptr().cast(), size);
        Ok(new)
    }
}

/// Le pone a una carpeta los permisos de otra, y nada más: lo de dentro se queda como está.
pub(crate) fn like(folder: &Root, sample: &Path) -> Result<(), CageProblem> {
    let rights = Rights::read(sample).ok_or_else(last)?;
    let list = rights.list().ok_or(CageProblem::NoPermissions)?;
    // SAFETY: `list` es una lista válida dentro de `rights`, que sigue vivo; se copia entera.
    let copy = unsafe {
        let size = size_of_list(list);
        let mut copy = vec![0u64; size.div_ceil(8)];
        std::ptr::copy_nonoverlapping(list.cast::<u8>(), copy.as_mut_ptr().cast(), size);
        copy
    };
    put(folder, &copy)
}

/// La lista de una carpeta en la que ese contenedor puede crear lo suyo. Delante, dos
/// entradas: la de la carpeta, y la que heredará lo que se cree.
fn with_new(old: *const ACL, sid: &Sid) -> Result<Vec<u64>, CageProblem> {
    let rest = without(old, sid)?;
    let entries = [
        (ADD, 0),
        (
            CHANGE,
            OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE | INHERIT_ONLY_ACE,
        ),
    ];
    // SAFETY: `rest` es una lista válida, y `new` tiene sitio para ella y las dos nuevas.
    unsafe {
        let rest: *const ACL = rest.as_ptr().cast();
        let one = size_of::<ACCESS_ALLOWED_ACE>() + GetLengthSid(sid.as_ptr()) as usize;
        let size = size_of_list(rest) + entries.len() * one;
        let mut new = vec![0u64; size.div_ceil(8)];
        let list: *mut ACL = new.as_mut_ptr().cast();
        let revision = u32::from((*old).AclRevision);
        if InitializeAcl(list, size.next_multiple_of(4) as u32, revision) == 0 {
            return Err(last());
        }
        for (mask, flags) in entries {
            if AddAccessAllowedAceEx(list, revision, flags, mask, sid.as_ptr()) == 0 {
                return Err(last());
            }
        }
        for at in 0..u32::from((*rest).AceCount) {
            let mut entry = null_mut();
            if GetAce(rest, at, &mut entry) == 0 {
                return Err(last());
            }
            let length = u32::from((*entry.cast::<ACE_HEADER>()).AceSize);
            if AddAce(list, revision, u32::MAX, entry, length) == 0 {
                return Err(last());
            }
        }
        Ok(new)
    }
}

/// Escribe esa lista en una carpeta, sin pasarla a lo de dentro.
fn put(folder: &Root, list: &[u64]) -> Result<(), CageProblem> {
    write_list(&open(folder, &RelPath::default())?, list)
}

fn write_list(handle: &File, list: &[u64]) -> Result<(), CageProblem> {
    let mut descriptor = SECURITY_DESCRIPTOR::default();
    let to = (&raw mut descriptor).cast();
    // SAFETY: `descriptor` y `list` viven hasta el final, y el identificador está abierto con
    // permiso para cambiarlos. La revisión del formato es la 1.
    let done = unsafe {
        InitializeSecurityDescriptor(to, 1) != 0
            && SetSecurityDescriptorDacl(to, 1, list.as_ptr().cast(), 0) != 0
            && SetKernelObjectSecurity(raw(handle), DACL_SECURITY_INFORMATION, to) != 0
    };
    if done { Ok(()) } else { Err(last()) }
}

/// Pone o quita la entrada de un contenedor en una carpeta. Windows la pasa a todo lo
/// que hay dentro.
fn set_entry(folder: &Root, sid: &Sid, access: Option<Access>) -> Result<(), CageProblem> {
    let handle = open(folder, &RelPath::default())?;
    if !keeps_permissions(&handle) {
        return Err(CageProblem::NoPermissions);
    }
    let mut old: *mut ACL = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: el identificador está abierto con permiso para leerlos; lo que no se pide
    // va nulo, y `old` apunta dentro de `descriptor`, que vive hasta el final.
    let error = unsafe {
        GetSecurityInfo(
            raw(&handle),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut old,
            null_mut(),
            &mut descriptor,
        )
    };
    let _descriptor = Local(descriptor);
    if error != 0 {
        return Err(CageProblem::Failed(error));
    }
    // Sin lista, todo el mundo puede todo. Poner una con solo esta entrada se lo
    // quitaría a los demás: no se toca.
    if old.is_null() {
        return Err(CageProblem::NoPermissions);
    }
    let new = changed(old, sid, access)?;
    // SAFETY: el identificador permite cambiarlos y `new` es la lista recién hecha.
    let error = unsafe {
        SetSecurityInfo(
            raw(&handle),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            new.as_ptr().cast(),
            null(),
        )
    };
    match error {
        0 => Ok(()),
        ERROR_ACCESS_DENIED => Err(CageProblem::NotYours),
        error => Err(CageProblem::Failed(error)),
    }
}

/// Le quita a algo sus permisos propios: se queda con los que hereda de su carpeta.
fn inherit(folder: &Root, path: &RelPath) -> Result<(), CageProblem> {
    let handle = open(folder, path)?;
    let mut none = [0u64; 1];
    let list: *mut ACL = none.as_mut_ptr().cast();
    // SAFETY: `none` es memoria propia de ese tamaño, donde cabe una lista vacía, y vive
    // hasta el final; el identificador permite cambiar los permisos.
    let error = unsafe {
        if InitializeAcl(list, size_of_val(&none) as u32, ACL_REVISION) == 0 {
            return Err(last());
        }
        SetSecurityInfo(
            raw(&handle),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            list,
            null(),
        )
    };
    match error {
        0 => Ok(()),
        error => Err(CageProblem::Failed(error)),
    }
}

/// ¿Guarda permisos por archivo el disco donde está?
fn keeps_permissions(file: &File) -> bool {
    let mut flags = 0u32;
    // SAFETY: el archivo está abierto; de lo demás no se pide nada, y va nulo con
    // tamaño cero, como admite la función.
    let read = unsafe {
        GetVolumeInformationByHandleW(
            raw(file),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        )
    };
    read != 0 && flags & KEEPS_PERMISSIONS != 0
}

/// Los permisos de un archivo o una carpeta, tal como están en el disco.
///
/// `GetNamedSecurityInfoW` los compara además con los de su carpeta y, si no cuadran, los
/// da por propios; y `SetSecurityInfo` le recalcula lo que hereda. Con un archivo recién
/// traído de otro sitio, lo primero engaña y lo segundo se lo abriría a quien pueda ver
/// su nueva carpeta. Aquí se leen y se escriben sin tocar nada más.
struct Rights {
    /// En `u64`, por la alineación. Lo más que ocupan son 64 KB.
    buffer: Vec<u64>,
}

impl Rights {
    fn read(path: &Path) -> Option<Self> {
        let path = wide(path.as_os_str());
        let mut buffer = vec![0u64; 8 * 1024];
        let mut needed = 0u32;
        // SAFETY: la ruta acaba en NUL y `buffer` es memoria propia de ese tamaño.
        let read = unsafe {
            GetFileSecurityW(
                path.as_ptr(),
                DACL_SECURITY_INFORMATION,
                buffer.as_mut_ptr().cast(),
                size_of_val(buffer.as_slice()) as u32,
                &mut needed,
            )
        };
        (read != 0).then_some(Self { buffer })
    }

    fn descriptor(&self) -> *mut core::ffi::c_void {
        self.buffer.as_ptr().cast_mut().cast()
    }

    /// La lista, si la tiene. Apunta dentro de `buffer`.
    fn list(&self) -> Option<*mut ACL> {
        let (mut given, mut acl, mut by_default) = (0, null_mut::<ACL>(), 0);
        // SAFETY: el descriptor lo ha escrito Windows en `buffer`, que sigue vivo.
        let read = unsafe {
            GetSecurityDescriptorDacl(self.descriptor(), &mut given, &mut acl, &mut by_default)
        };
        (read != 0 && !acl.is_null()).then_some(acl)
    }

    /// Lo que se le deja hacer a ese SID; `Some(None)` si no tiene entrada, y `None` si no
    /// se puede saber.
    fn of(&self, sid: &Sid) -> Option<Option<u32>> {
        let acl = self.list()?;
        // SAFETY: `acl` es una lista válida dentro de `buffer`.
        let count = u32::from(unsafe { (*acl).AceCount });
        Some((0..count).find_map(|at| {
            let mut entry = null_mut();
            // SAFETY: `at` no pasa de la cuenta.
            unsafe {
                if GetAce(acl, at, &mut entry) == 0 {
                    return None;
                }
                allows(entry, sid)
            }
        }))
    }

    /// ¿Deja algo a cualquiera que vaya encerrado, con una entrada del tipo que sea? `any`
    /// es «TODOS LOS PAQUETES DE APLICACIONES».
    fn opens_to_all(&self, any: &Sid) -> bool {
        let Some(acl) = self.list() else {
            // Sin lista, todo el mundo puede todo.
            return true;
        };
        // SAFETY: `acl` es una lista válida dentro de `buffer`.
        let count = u32::from(unsafe { (*acl).AceCount });
        (0..count).any(|at| {
            let mut entry = null_mut();
            // SAFETY: `at` no pasa de la cuenta, y Windows no guarda una entrada que diga
            // medir más de lo que mide. Se lee solo dentro de ella.
            let bytes = unsafe {
                if GetAce(acl, at, &mut entry) == 0 {
                    return false;
                }
                let size = usize::from((*entry.cast::<ACE_HEADER>()).AceSize);
                std::slice::from_raw_parts(entry.cast::<u8>(), size)
            };
            // Cada tipo lo lleva en un sitio: se busca. El último número es el 1 (todos) o
            // el 2 (los de permisos reducidos).
            // SAFETY: es un SID válido, copiado de Windows, de 16 bytes.
            let sid = unsafe { std::slice::from_raw_parts(any.as_ptr().cast::<u8>(), 16) };
            bytes[4..]
                .windows(16)
                .any(|part| part[..12] == sid[..12] && matches!(part[12..], [1 | 2, 0, 0, 0]))
        })
    }

    /// Alguien le ha puesto permisos propios, que no cambian con los de su carpeta.
    fn are_closed(&self) -> bool {
        let (mut control, mut revision) = (0u16, 0u32);
        // SAFETY: el descriptor sigue vivo; lo demás es memoria propia.
        let read =
            unsafe { GetSecurityDescriptorControl(self.descriptor(), &mut control, &mut revision) };
        read == 0 || control & SE_DACL_PROTECTED != 0
    }

    /// Pone o quita la entrada de un contenedor solo en eso, y nada más.
    fn set(
        &self,
        folder: &Root,
        path: &RelPath,
        sid: &Sid,
        access: Option<Access>,
    ) -> Result<(), CageProblem> {
        let handle = open(folder, path)?;
        let old = self.list().ok_or(CageProblem::NoPermissions)?;
        write_list(&handle, &changed(old, sid, access)?)
    }
}

/// `ACCESS_ALLOWED_ACE_TYPE`: una entrada que permite.
const ALLOWED: u8 = 0;

#[cfg(test)]
mod tests;
