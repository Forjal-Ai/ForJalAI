//! Hechos del sistema de este equipo (T1.4A + sondeo real de T1.4B).
//!
//! El evaluador de requisitos ([`super::requirements`]) necesita saber qué
//! puede afirmar este equipo. Este módulo es la fuente ÚNICA de los TIPOS de
//! hechos (el contrato que consumen el evaluador y el frontend); las fuentes
//! de datos son dos:
//!
//! 1. **Compilación** ([`current`], T1.4A): SO (`cfg!`), arquitectura
//!    (`std::env::consts::ARCH`) y extensiones de CPU
//!    (`std::is_x86_feature_detected!`, detección definitiva SOLO en x86).
//!    Sin dependencias nuevas.
//! 2. **Sondeo bajo demanda** (T1.4B, módulo [`crate::system`]): nombre y
//!    versión de SO, modelo de CPU, núcleos, RAM, disco libre y GPUs —vía
//!    NVML (carga dinámica) en Windows/Linux, sysfs en Linux y arquitectura
//!    en macOS—. El sondeo vive DETRÁS del trait
//!    [`crate::system::probe::SystemProbe`]: aquí se define el contrato de
//!    datos, no cómo se obtienen.
//!
//! Reglas de honestidad (T1.4A, vigentes):
//! - Todo campo `None`/vacío es desconocido declarado: nunca se rellena con
//!   suposiciones.
//! - Un fallo parcial del sondeo (p. ej. NVML ausente) produce hechos
//!   parciales: los campos afectados quedan desconocidos con su motivo
//!   ([`GpuFacts::unknown_reason`], [`SystemFacts::probe_notes`],
//!   [`SystemFacts::nvidia_detection_conclusive`]), NUNCA un error global.
//! - Privacidad: los hechos NO incluyen UUID ni números de serie de GPU
//!   (NVML los tiene y NO se leen), ni hostname, ni identificadores del
//!   equipo; los datos del equipo no salen de la máquina.
//! - Límite de T1.4A conservado: en objetivos no x86 las extensiones del
//!   catálogo no aplican (lista vacía, nunca «no las tiene»).

use serde::Serialize;

use crate::system::ram_slots::RamSlots;
use crate::ui_text::UiText;

use super::manifest::{Arch, CpuExtension, Os};

/// Vendor de una GPU detectada por el sondeo (T1.4B). Catálogo cerrado: los
/// vendors con GPU del manifiesto ([`super::manifest::Vendor`] sin la
/// variante `Cpu`, que no es un vendor de GPU) + `Other` para un vendor fuera
/// del catálogo (se declara, nunca se fuerza a uno del catálogo).
///
/// Las NVIDIA las da NVML; las demás, Windows (`system::adapters`, T11), sysfs en
/// Linux y la arquitectura en macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    #[allow(dead_code)] // se construye solo en la rama macOS.
    Apple,
    Other,
}

/// Tipo de memoria de una GPU detectada (T1.4B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuMemoryKind {
    /// VRAM dedicada (lo que reportan NVML, Windows o sysfs).
    Vram,
    /// Memoria unificada (Apple Silicon y las que van en el procesador): la GPU
    /// comparte la RAM del sistema. NO es VRAM dedicada y el evaluador no la
    /// trata como tal.
    Unified,
}

/// GPU detectada por el sondeo de T1.4B. Cada campo `Option` es
/// «no disponible»; el motivo de lo que falta se declara en
/// [`unknown_reason`](Self::unknown_reason) (la interfaz lo muestra como
/// «no disponible» con su motivo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuFacts {
    /// Índice nativo de la fuente del sondeo (índice NVML en Windows/Linux,
    /// número de tarjeta DRM en Linux, 0 para la GPU integrada de macOS). Las que
    /// da Windows siguen la cuenta de NVML. NO es una identidad estable entre
    /// reinicios (NVML lo declara): es un identificador de esta detección.
    pub index: u32,
    pub vendor: GpuVendor,
    /// Nombre comercial (p. ej. «NVIDIA GeForce RTX 5060 Ti»); `None` =
    /// no legible en esta fuente.
    pub name: Option<String>,
    pub memory_kind: GpuMemoryKind,
    /// Memoria total: VRAM dedicada o memoria unificada (= RAM del
    /// sistema, según [`memory_kind`](Self::memory_kind)), en bytes.
    pub memory_total_bytes: Option<u64>,
    /// Memoria libre en bytes; `None` cuando la fuente no la reporta.
    pub memory_free_bytes: Option<u64>,
    /// Compute capability CUDA en forma «M.m» (p. ej. «12.0»), tal cual la
    /// reporta NVML. Solo tiene sentido en GPUs NVIDIA: en las demás queda
    /// `None` (no aplicable, declarado en [`unknown_reason`](Self::unknown_reason)).
    pub compute_capability: Option<String>,
    /// Arquitectura de las AMD, como la nombra ROCm (p. ej. «gfx1032»): los
    /// motores para ellas se compilan para unas concretas. `None` en las demás, o
    /// si no se sabe (T11).
    pub architecture: Option<String>,
    /// Versión del driver que sirve esta GPU (texto tal cual lo reporta
    /// NVML; NO es un número de driver como cifra de compatibilidad).
    pub driver_version: Option<String>,
    /// Versión MAYOR de la API CUDA que soporta el driver (el mismo
    /// concepto que `minCudaDriverApi` del manifiesto), NUNCA un número de
    /// driver.
    pub cuda_driver_api: Option<u32>,
    /// Identificador PCI (bus/domínio/device tal cual lo reporta la fuente;
    /// p. ej. «0000:01:00.0»). NO es un UUID ni un número de serie.
    pub pci_bus: Option<String>,
    /// Motivo declarado de los campos desconocidos de ESTA GPU (lecturas
    /// que fallaron, valores no plausibles, concepts de GPU NVIDIA que no
    /// aplican…). `None` = nada que declarar.
    pub unknown_reason: Option<UiText>,
}

/// Hechos de dependencias del EQUIPO (T1.4C): Python base candidato y
/// candidatos excluidos con su motivo declarado. Todo es lectura de archivos
/// y del entorno: NUNCA se ejecuta ningún intérprete ni programa.
///
/// Origen de un candidato de Python base: el PATH del sistema (nombre
/// directo de ejecutable, como el descubrimiento de T1.2) o los directorios
/// de instalación conocidos derivados del entorno (Windows:
/// `%LOCALAPPDATA%\Programs\Python\Python3XY\` y `%PROGRAMFILES%\Python3XY\`).
// camelCase (NO lowercase): la variante `KnownDirectory` es multilocura y el
// contrato IPC usa camelCase en todos los enums multilocura (`vram`,
// `knownDirectory`…). En minúsculas se serializaría «knowndirectory» y la
// guarda TS (que espera «knownDirectory») rechazaría la serialización REAL:
// fallo de la validación manual de T1.4C, fijado por el golden file
// `engine_compatibility.golden.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PythonBaseSource {
    Path,
    KnownDirectory,
}

/// Candidato de Python BASE del equipo encontrado por el sondeo (T1.4C). La
/// versión solo se afirma CON EVIDENCIA DE ARCHIVO: en Windows, la DLL
/// `python3XY.dll` junto al ejecutable; en Unix, el nombre `python3.X` del
/// ejecutable. Sin evidencia, la versión queda `None` (desconocida, nunca
/// se ejecuta el intérprete para averiguarla).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PythonBaseCandidate {
    /// Ruta del ejecutable candidato (tal cual se localizó).
    pub exe_path: String,
    /// Procedencia del candidato (PATH o directorio de instalación conocido).
    pub source: PythonBaseSource,
    /// Versión del intérprete en forma «3.XY»; `None` = sin evidencia de
    /// archivo (desconocida, declarada por ausencia).
    pub version: Option<String>,
    /// Descripción de la evidencia de archivo de la versión (p. ej.
    /// «python312.dll junto al ejecutable»); `None` si no hay versión.
    pub version_evidence: Option<UiText>,
}

/// Candidato de Python base EXCLUIDO del sondeo, con el motivo declarado
/// (T1.4C): los alias de la Microsoft Store (`WindowsApps\python.exe`), los
/// puntos de reanálisis y los archivos de 0 bytes no son intérpretes reales:
/// se excluyen y se DECLARAN (nunca se ocultan en silencio).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedPythonCandidate {
    /// Ruta del candidato excluido.
    pub exe_path: String,
    /// Motivo de la exclusión (legible en español).
    pub reason: UiText,
}

/// Hechos del sistema de ESTE equipo que la evaluación de requisitos puede
/// usar. Todo campo `None`/vacío es desconocido declarado: nunca se rellena
/// con suposiciones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemFacts {
    // --- Hechos de compilación (T1.4A) ---
    /// SO de este equipo; `None` = fuera del catálogo (desconocido).
    pub os: Option<Os>,
    /// Versión del SO en forma comparable; `None` = desconocida (el motivo
    /// se declara en [`probe_notes`](Self::probe_notes) cuando el sondeo la
    /// intentó). Desde T1.4B la obtiene el sondeo (sysinfo); ver la política
    /// por plataforma en [`crate::system::real`].
    pub os_version: Option<String>,
    /// Arquitectura de este equipo; `None` = fuera del catálogo.
    pub arch: Option<Arch>,
    /// Extensiones de CPU detectadas (detección definitiva en x86; vacía en
    /// objetivos no x86, donde las extensiones del catálogo no aplican).
    pub cpu_extensions: Vec<CpuExtension>,
    // --- Hechos del sondeo bajo demanda (T1.4B) ---
    /// Nombre del SO tal cual lo reporta el sistema (p. ej. «Windows»,
    /// «Ubuntu», «Darwin»); `None` = no reportado.
    pub os_name: Option<String>,
    /// Modelo de la CPU (p. ej. «AMD Ryzen 9 7900X 12-Core Processor»);
    /// `None` = no legible.
    pub cpu_model: Option<String>,
    /// Núcleos físicos de la CPU; `None` = no determinable.
    pub physical_cores: Option<u32>,
    /// Núcleos lógicos de la CPU; `None` = no determinable.
    pub logical_cores: Option<u32>,
    /// De los físicos, los rápidos, si hay de dos clases; `None` = son iguales o no
    /// se sabe. Solo lo usa «Afinar» (T12): no viaja a la interfaz.
    #[serde(skip)]
    pub fast_cores: Option<u32>,
    /// RAM total en bytes; `None` = no legible.
    pub ram_total_bytes: Option<u64>,
    /// RAM disponible en bytes en el momento del sondeo; `None` = no
    /// legible. Es un valor instantáneo (bajo demanda), no una métrica.
    pub ram_available_bytes: Option<u64>,
    /// RAM que usan en ese momento Windows, sus servicios y los controladores: sin contar los
    /// programas del usuario ni ForJalAI (T12). `None` = no se ha podido medir. No viaja a la
    /// interfaz: los consejos ya dicen de dónde sale su cifra.
    #[serde(skip)]
    pub system_ram_bytes: Option<u64>,
    /// Módulos de RAM y ranuras libres, según la placa (T12). `None` = no se sabe.
    pub ram_slots: Option<RamSlots>,
    /// Espacio libre en bytes del volumen de la carpeta de datos de la app
    /// (donde T1.5 instalará los motores); `None` = no determinable (el
    /// motivo se declara en [`probe_notes`](Self::probe_notes)).
    pub disk_free_bytes: Option<u64>,
    /// GPUs detectadas por el sondeo (T1.4B), en el orden de enumeración de
    /// sus fuentes. Vacía = ninguna detectada: si
    /// [`nvidia_detection_conclusive`](Self::nvidia_detection_conclusive) es
    /// `false`, esa vacedad NO prueba que no haya GPUs NVIDIA.
    pub gpus: Vec<GpuFacts>,
    /// Avisos del sondeo: limitaciones y fallos parciales declarados (p. ej.
    /// «NVML no disponible», «detección de GPU no NVIDIA en Windows
    /// pendiente»). Vacío = sondeo completo sin limitaciones declaradas.
    pub probe_notes: Vec<UiText>,
    /// ¿La detección de GPUs NVIDIA de este equipo CONCLUYÓ? `true`: NVML
    /// respondió a la enumeración, así que las GPUs NVIDIA del equipo son
    /// exactamente las de [`gpus`](Self::gpus) con
    /// `vendor: nvidia` (una lista vacía es, entonces, «no hay GPUs
    /// NVIDIA»: hecho definitivo para el evaluador). `false`: no se pudo
    /// sondear NVML (ausente o fallo) —la ausencia de GPUs NVIDIA en
    /// `gpus` NO prueba que no existan y el evaluador lo trata como
    /// desconocido, nunca como rechazo—.
    pub nvidia_detection_conclusive: bool,
    // --- Hechos de dependencias del equipo (T1.4C, sondeo bajo demanda) ---
    /// Candidatos de Python BASE del equipo encontrados por el sondeo (PATH +
    /// directorios de instalación conocidos derivados del entorno). Vacío =
    /// ninguno encontrado en las ubicaciones buscadas (el motivo de lo que
    /// falte se declara en [`probe_notes`](Self::probe_notes) cuando hubo
    /// fallo). La versión de cada candidato solo se afirma con evidencia de
    /// archivo (ver [`PythonBaseCandidate`]).
    pub python_base: Vec<PythonBaseCandidate>,
    /// Candidatos de Python base EXCLUIDOS con su motivo declarado (alias de
    /// la Microsoft Store, puntos de reanálisis, archivos de 0 bytes).
    pub python_base_excluded: Vec<ExcludedPythonCandidate>,
    /// Directorios de búsqueda de bibliotecas compartidas del equipo (T1.4C):
    /// en Windows, los directorios del PATH + `%CUDA_PATH%\bin` +
    /// `%CUDA_PATH%\bin\x64`; en Linux, `LD_LIBRARY_PATH` +
    /// `/usr/local/cuda/lib64`. Vacío en macOS (sin rutas de biblioteca
    /// conocidas declaradas: las comprobaciones de bibliotecas compartidas
    /// informan dónde buscaron). Son RUTAS string (información del equipo,
    /// no secretos: son directorios de búsqueda ya públicos en el entorno).
    pub library_search_directories: Vec<String>,
}

/// Tipo del volumen (unidad de disco) donde vive un archivo (T1.6B). Catálogo
/// cerrado: lo que la fuente del sondeo no pueda afirmar queda `None`
/// (desconocido declarado), nunca se fuerza un tipo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VolumeKind {
    /// Disco de estado sólido.
    Ssd,
    /// Disco mecánico (rotacional).
    Hdd,
}

/// Hechos del volumen donde vive un archivo (T1.6B): tipo y espacio libre.
/// Todo campo `None` es desconocido declarado con su motivo en [`note`](Self::note)
/// (nunca se rellena con suposiciones). Lo produce el sondeo
/// ([`crate::system::real::probe_volume_at`], sysinfo: la enumeración de discos
/// ya existe desde T1.4B); el núcleo puro de la configuración guiada solo
/// consume estos hechos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeFacts {
    /// Tipo del volumen; `None` = no determinable (la fuente no lo reporta o
    /// la ruta no cae en ningún volumen montado).
    pub kind: Option<VolumeKind>,
    /// Espacio libre del volumen en bytes; `None` = no determinable.
    pub free_bytes: Option<u64>,
    /// Motivo declarado de lo que falta (p. ej. «ningún volumen montado
    /// contiene la ruta»). `None` = nada que declarar.
    pub note: Option<UiText>,
}

/// Resultado de leer la CABECERA de un archivo `.basalt` (T1.6B): evidencia
/// adicional de que el archivo es un paquete Basalt de la versión que el motor
/// lee. La documentación del formato (`docs/model-file.md`: «a 64 KiB header
/// (magic `BASALTMF`, version 2…)`» y `docs/basalt-file-changelog.md`: «The
/// version is the `u32` after the magic in the file's header») documenta una
/// cabecera legible SIN ejecutar nada: la lectura es acotada (a lo más los
/// 64 KiB de la cabecera documentada) y nunca interpreta el resto del archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ModelHeaderCheck {
    /// Cabecera verificada: magia `BASALTMF` + versión 2 (la que lee el motor).
    Verified,
    /// Archivo más pequeño que la cabecera documentada: truncado.
    Truncated,
    /// Cabecera ilegible: los bytes no son la magia documentada, o la versión
    /// no es la 2 (el motor lee solo la versión 2).
    Unrecognized,
    /// La comprobación no se realizó (p. ej. el archivo no se pudo abrir):
    /// desconocido declarado, nunca se afirma verificada.
    NotChecked,
}

/// Una sección del archivo `.basalt` con su tamaño en bytes (CORRECCIÓN 2 de
/// T1.6B). Los tamaños salen de la tabla de secciones de la cabecera (formato
/// en bytes documentado: `docs/model-file.md` delega el detalle en
/// `model_format.hpp` —no empaquetado— y el paquete lo implementa en su
/// lector `tools/model_file.py`: entradas de 128 bytes con nombre de 64,
/// offset `u64`, tamaño `u64` y SHA-256 de 32). NUNCA se calcula el SHA ni se
/// lee más allá de los 64 KiB de cabecera: solo el nombre y el tamaño.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSection {
    pub name: String,
    pub size_bytes: u64,
}

/// Evidencia de la cabecera + tabla de secciones de un archivo `.basalt`
/// (CORRECCIÓN 2 de T1.6B), leída de solo lectura con límite acotado (a lo
/// más 64 KiB). La capa de E/S la produce ([`super::guided::read_model_header`]);
/// el núcleo puro solo la consume.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelHeaderEvidence {
    /// Comprobación de magia + versión (la de siempre; no cambia de semántica).
    pub check: ModelHeaderCheck,
    /// Tamaños por sección leídos de la tabla documentada; `None` = sin
    /// tamaños (cualquier fallo se declara en [`Self::sections_note`] y el
    /// plan NO afirma tamaños que no pudo leer).
    pub sections: Option<Vec<ModelSection>>,
    /// Motivo declarado de la ausencia de tamaños (solo cuando `sections` es
    /// `None` y la cabecera era legible: tabla inválida, fuera de límites o
    /// archivo truncado respecto a lo que la cabecera declara).
    pub sections_note: Option<UiText>,
}

/// Hechos del sistema de ESTA ejecución que se conocen SIN sondeo
/// (compilación): SO, arquitectura y extensiones de CPU (T1.4A). Los campos
/// del sondeo (T1.4B) quedan como desconocidos declarados; los completa
/// [`crate::system::probe::SystemProbe`], no esta función.
pub fn current() -> SystemFacts {
    SystemFacts {
        os: current_os(),
        // La versión de SO la obtiene el sondeo (T1.4B, sysinfo); en los
        // hechos de compilación se declara desconocida.
        os_version: None,
        arch: arch_from_const(std::env::consts::ARCH),
        cpu_extensions: detected_cpu_extensions(),
        os_name: None,
        cpu_model: None,
        physical_cores: None,
        logical_cores: None,
        fast_cores: None,
        ram_total_bytes: None,
        ram_available_bytes: None,
        system_ram_bytes: None,
        ram_slots: None,
        disk_free_bytes: None,
        gpus: Vec::new(),
        // Ninguna limitación que declarar: «sin sondeo» NO es un fallo del
        // sondeo; los campos de sondeo son desconocidos declarados.
        probe_notes: Vec::new(),
        // Sin NVML sondeado, la detección NVIDIA NO concluyó (no se afirma
        // ni «hay» ni «no hay» GPUs NVIDIA).
        nvidia_detection_conclusive: false,
        // Hechos de dependencias del equipo (T1.4C): los completa el sondeo
        // bajo demanda (`crate::system::dependencies`), no la compilación.
        // Vacío = sin sondeo (desconocido declarado, nunca «no hay»).
        python_base: Vec::new(),
        python_base_excluded: Vec::new(),
        library_search_directories: Vec::new(),
    }
}

/// SO deducido de la compilación (`cfg`). Catálogo cerrado del producto;
/// cualquier otro objetivo queda `None` (desconocido, nunca se afirma
/// plataforma fuera del catálogo).
fn current_os() -> Option<Os> {
    if cfg!(windows) {
        Some(Os::Windows)
    } else if cfg!(target_os = "linux") {
        Some(Os::Linux)
    } else if cfg!(target_os = "macos") {
        Some(Os::MacOS)
    } else {
        None
    }
}

/// Arquitectura deducida de `std::env::consts::ARCH` (constante de
/// compilación). Solo las arquitecturas del catálogo; el resto `None`.
fn arch_from_const(arch: &str) -> Option<Arch> {
    match arch {
        "x86_64" => Some(Arch::X64),
        "aarch64" => Some(Arch::Arm64),
        _ => None,
    }
}

/// Extensiones de CPU detectadas en la CPU actual. La detección
/// `is_x86_feature_detected!` solo existe en objetivos x86: en los demás,
/// lista vacía (las extensiones del catálogo no aplican —no se afirma que
/// falten—). `avx512f` es la base de AVX-512 (lo que la documentación de
/// Basalt denomina «AVX-512 used when present»).
fn detected_cpu_extensions() -> Vec<CpuExtension> {
    let mut extensions = Vec::new();
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::is_x86_feature_detected!("avx2") {
            extensions.push(CpuExtension::Avx2);
        }
        if std::is_x86_feature_detected!("avx512f") {
            extensions.push(CpuExtension::Avx512F);
        }
    }
    extensions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_hechos_de_este_equipo_son_coherentes_con_la_compilacion() {
        let facts = current();
        // En las plataformas objetivo del producto, el SO SIEMPRE se conoce.
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            assert!(
                facts.os.is_some(),
                "el SO de una plataforma objetivo se conoce: {:?}",
                facts.os
            );
        }
        // La versión de SO la obtiene el SONDEO (T1.4B), no la compilación:
        // los hechos de compilación la declaran desconocida.
        assert_eq!(facts.os_version, None);
        // La arquitectura del binario pertenece al catálogo (la app se
        // compila para x64 o arm64).
        assert!(
            facts.arch.is_some(),
            "la arquitectura del binario ({}) está en el catálogo",
            std::env::consts::ARCH
        );
    }

    #[test]
    fn los_hechos_de_compilacion_dejan_el_sondeo_como_desconocido() {
        // `current()` (T1.4A) no sondea: todos los campos del sondeo (T1.4B)
        // quedan como desconocidos declarados, la detección NVIDIA NO se
        // da por concluida (sin NVML no se afirma nada) y los hechos de
        // dependencias del equipo (T1.4C) tampoco se sondean.
        let facts = current();
        assert_eq!(facts.os_name, None);
        assert_eq!(facts.cpu_model, None);
        assert_eq!(facts.physical_cores, None);
        assert_eq!(facts.logical_cores, None);
        assert_eq!(facts.ram_total_bytes, None);
        assert_eq!(facts.ram_available_bytes, None);
        assert_eq!(facts.disk_free_bytes, None);
        assert!(facts.gpus.is_empty());
        assert!(facts.probe_notes.is_empty());
        assert!(!facts.nvidia_detection_conclusive);
        assert!(facts.python_base.is_empty());
        assert!(facts.python_base_excluded.is_empty());
        assert!(facts.library_search_directories.is_empty());
    }

    #[test]
    fn la_deteccion_de_extensiones_refleja_la_cpu_en_x86() {
        // En objetivos x86 la detección es definitiva: lo reportado debe
        // coincidir con la detección directa de std.
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        {
            let facts = current();
            assert_eq!(
                facts.cpu_extensions.contains(&CpuExtension::Avx2),
                std::is_x86_feature_detected!("avx2")
            );
            assert_eq!(
                facts.cpu_extensions.contains(&CpuExtension::Avx512F),
                std::is_x86_feature_detected!("avx512f")
            );
        }
        // En objetivos no x86 no se afirma ninguna extensión (no aplican).
        #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
        assert!(current().cpu_extensions.is_empty());
    }

    #[test]
    fn la_arquitectura_se_mapea_desde_la_constante_de_compilacion() {
        assert_eq!(arch_from_const("x86_64"), Some(Arch::X64));
        assert_eq!(arch_from_const("aarch64"), Some(Arch::Arm64));
        // Fuera del catálogo: desconocida, nunca se fuerza un mapeo.
        assert_eq!(arch_from_const("x86"), None);
        assert_eq!(arch_from_const("riscv64"), None);
        assert_eq!(arch_from_const(""), None);
    }

    #[test]
    fn el_so_se_deduce_de_la_compilacion() {
        let os = current_os();
        if cfg!(windows) {
            assert_eq!(os, Some(Os::Windows));
        } else if cfg!(target_os = "linux") {
            assert_eq!(os, Some(Os::Linux));
        } else if cfg!(target_os = "macos") {
            assert_eq!(os, Some(Os::MacOS));
        } else {
            assert_eq!(os, None);
        }
    }
}
