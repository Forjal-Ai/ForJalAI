//! Familias de modelo documentadas por Basalt 0.7.2 (T1.6B).
//!
//! # Qué es
//!
//! Una tabla DECLARATIVA (embebida, versionada, con fuente por fila) de
//! **paquetes documentados → familia**, más los **hechos de memoria por
//! familia** que la documentación empaquetada permite usar. La documentación
//! se lee de SOLO LECTURA de la instalación de Basalt 0.7.2 (nunca se ejecuta
//! el binario): `docs/models/index.md`, `docs/models/*.md`,
//! `docs/models/models.json`, `docs/configuration/index.md` y las guías por
//! modelo. Ver la decisión 71 de `docs/ARCHITECTURE.md`.
//!
//! # Identificación (solo con evidencia)
//!
//! La familia se reconoce por **coincidencia EXACTA** (byte a byte; sin
//! parecido: Windows no distingue casing en disco, pero la documentación
//! nombra los paquetes con su casing exacto y «documentado» solo se afirma
//! con la coincidencia literal) del nombre del archivo del modelo SIN
//! extensión con el nombre de un paquete documentado ([`DOCUMENTED_PACKS`]).
//! Sin coincidencia: comportamiento prudente (el de T1.6); nunca se adivina
//! una familia.
//!
//! # Criterio de inclusión de paquetes (declarado en la decisión 71)
//!
//! Se incluye todo nombre de paquete que la documentación nombra como paquete
//! del modelo: la fila «Packs» de `docs/models/index.md` (incluidos los dos
//! de GLM-5.3-Flash, que la propia fila declara «no published pack: converted
//! from Unsloth's GGUFs») y los paquetes adicionales que las guías por modelo
//! sitúan en un repositorio de descarga explícito (`Qwen4-35B-A3B-MXFP8` en el
//! MISMO repositorio oficial, `DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS` en el
//! repositorio HF del paquete y `Inkling-2-Mini-NVFP4-DQ8`, «Either loads»).
//! QUEDAN FUERA (declarado): los packs que solo existen como objetivo de
//! comandos de conversión o son de comunidad sin publicación explícita (STQ
//! de DeepSeek, EXL3, conversiones propias): reconocerlos exigiría parses
//! frágiles de comandos y la documentación no los presenta como paquetes
//! descargables.
//!
//! # Cifras: solo documentadas, CON SU UNIDAD EXPLÍCITA (corrección T1.6B)
//!
//! Cada cifra de la tabla lleva su fuente. Una cifra NO documentada NO se usa
//! (p. ej. los bytes por celda del KV fp16 de la familia `qwen4exp` no están
//! documentados —solo se derivarían de porcentajes—, así que NO figuran). Las
//! cifras con unidad KiB/KB se convierten a bytes de forma exacta según el
//! cruce que la propia guía hace con ellas (declarado fila a fila y en la
//! decisión 71: el «KB» de ERNIE-5.5-Flash se trata como KiB —su cruce
//! «~1.13 GiB at 262,144» solo cuadra con ×1024— y el «KB» de Hy4-flash como
//! decimal —su cruce «14.3 GiB» a 1M con 14.6 KB solo cuadra con ×1000—); el
//! número original documentado se conserva en [`KvCellBytes::documented_as`]
//! para la evidencia. Todas las cifras del plan son ESTIMACIONES declaradas:
//! ninguna es una medida.
//!
//! ## Unidad: CELDA ≠ POSICIÓN (el fallo que esta corrección arregla)
//!
//! Una cifra «bytes per cell» cubre UNA CAPA DE ATENCIÓN en una posición
//! (Flash-Next y Qwen4-35B-A3B documentan así su KV: p. ej. int8 1.056 B por
//! celda); una cifra «per position»/«per token» ya cubre TODAS las capas de
//! atención de una posición (Qwen3.8-27B, Qwen3.6-35B-A3B, DeepSeek, Inkling,
//! ERNIE y Hy4-flash documentan así). Tratar una cifra por celda como por
//! posición subestima el KV ≈ N veces (N = capas de atención): la propuesta
//! previa estimaba 1.056 × 1.048.576 ≈ 1,03 GiB para Qwen4 en vez de ~10,3
//! GiB (¡10 veces menos!). Por eso cada cifra lleva su [`KvBytesUnit`]
//! explícita y las familias por celda llevan además el número de capas de
//! atención DOCUMENTADO ([`ModelFamily::attention_layers`] con su fuente):
//! bytes por posición = celda × capas. Si una familia da cifras por celda y
//! la documentación NO documenta sus capas de atención, esas cifras NO se
//! usan (modo prudente declarado). Nada se deriva de porcentajes ni de cifras
//! de OTRA familia (Flash-Next y Qwen4 comparten arquitectura `qwen4exp` pero
//! SON DISTINTAS: 12 y 10 capas de atención documentadas respectivamente).
//!
//! ## KV del borrador (decodificación especulativa)
//!
//! Cuando la guía de una familia documenta el presupuesto del KV del
//! borrador ([`DraftKvBytes`]; p. ej. Qwen4-35B-A3B §Drafting: «budget about
//! 1.2 kB per configured cell»), se SUMA al KV por posición solo cuando el KV
//! propuesto coincide con el tipo documentado.

use super::config::KvCache;
use super::system_facts::ModelSection;
use crate::ui_text::Cite;
#[cfg(test)]
use crate::ui_text::UiCode;

/// Versión de la tabla: documentación de la que se construyó (Basalt 0.7.2,
/// leída de solo lectura de la instalación). Versionada para que un cambio de
/// documentación futuro sea visible.
pub const TABLE_VERSION: &str = "basalt-0.7.2";

/// UNIDAD de una cifra de KV: QUÉ cubre la cifra documentada. Distinguir la
/// unidad es imprescindible (corrección T1.6B): una cifra «per cell» cubre UNA
/// CAPA DE ATENCIÓN en una posición (Flash-Next y Qwen4-35B-A3B documentan
/// «bytes per cell»: p. ej. int8 1.056 B); una cifra «per position» ya cubre
/// TODAS las capas de atención de una posición (Qwen3.8-27B, Qwen3.6,
/// Inkling, DeepSeek y ERNIE documentan «per position»/«per token»). Tratar
/// una cifra por celda como por posición subestima el KV ~N veces (N = capas
/// de atención): el cálculo se hace SIEMPRE por posición (celda × capas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KvBytesUnit {
    /// Bytes por CELDA (una capa de atención × una posición). Por posición =
    /// celda × [`ModelFamily::attention_layers`] (documentadas).
    PerCell,
    /// Bytes por POSICIÓN (token): ya cubren todas las capas de atención.
    PerPosition,
}

/// Bytes por celda/posición del KV: cifra documentada + su unidad + su forma
/// original. (Solo `PartialEq`: `bytes` es `f64`.)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KvCellBytes {
    /// Tipo de KV al que pertenece la cifra, TAL COMO LO NOMBRA la
    /// documentación (literal de flag: «fp16», «int8», «k8v5»…). Es un texto
    /// porque la documentación documenta cifras de tipos que el perfil no
    /// tiene (p. ej. `k8v5`, experimental): la evidencia se conserva sin
    /// ampliar el esquema del perfil.
    pub kv: &'static str,
    /// UNIDAD de la cifra (celda vs posición): ver [`KvBytesUnit`].
    pub unit: KvBytesUnit,
    /// Bytes en NÚMEROS TAL COMO LOS DOCUMENTA la fuente (conversión exacta
    /// de la unidad documentada: KiB×1024; «KB» tratado como KiB, declarado;
    /// «kB» decimal ×1000, declarado). Estimación de la documentación, no una
    /// medida.
    pub bytes: f64,
    /// La cifra TAL COMO LA DOCUMENTA la fuente (evidencia).
    pub documented_as: &'static str,
}

/// Presupuesto del KV del BORRADOR (decodificación especulativa) documentado
/// por la guía de una familia (corrección T1.6B): la guía de Qwen4-35B-A3B
/// §Drafting documenta «budget about 1.2 kB per configured cell (about
/// 1.16 GiB at 1,048,576 cells)» cuando el KV completo del borrador en int8
/// queda respaldado. Solo se suma cuando la guía lo indica para ESTA familia
/// y el KV propuesto coincide con el tipo documentado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DraftKvBytes {
    /// Tipo de KV para el que la guía documenta el presupuesto del borrador.
    pub kv: KvCache,
    /// Bytes por posición en NÚMEROS («1.2 kB» decimal = 1200 B; el cruce de
    /// la guía —«about 1.16 GiB at 1,048,576 cells»— solo cuadra con ×1000,
    /// declarado). Estimación de la documentación, no una medida.
    pub bytes: f64,
    /// La cifra TAL COMO LA DOCUMENTA la fuente (evidencia).
    pub documented_as: &'static str,
    /// Fuente de la documentación.
    pub source: &'static str,
}

/// Papel de una sección del pack para el reparto de memoria (CORRECCIÓN 2 de
/// T1.6B). La clasificación de cada sección sale de la documentación de su
/// familia (guía del modelo + página de su pack en `docs/model-file/*.md`);
/// una sección SIN papel documentado es [`SectionRole::Unclassified`] (se
/// cuenta prudentemente en tarjetas y se declara).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionRole {
    /// Núcleo: lo leen las rutas de prompt/decode → SIEMPRE en tarjetas.
    Core,
    /// Expertos enrutados: tarjetas → RAM (si la familia documenta el nivel
    /// de expertos en RAM; si no, tarjetas).
    Experts,
    /// Tabla n-gram (PLE): se lee del SSD con `ple-io direct` (o de RAM con
    /// `ple-io ram`); NO ocupa VRAM residente.
    NgramTable,
    /// Borrador (MTP/DFlash/DSpark): la decodificación especulativa corre en
    /// tarjetas (la guía lo documenta por familia).
    Drafter,
    /// Torre de visión: apagada por defecto (solo se carga con `--vision
    /// dynamic`); el plan por defecto NO la coloca.
    Vision,
    /// Sin papel documentado para esta familia: se cuenta prudentemente en
    /// tarjetas y se DECLARA (nunca se adivina un papel).
    Unclassified,
}

/// Regla de clasificación de secciones de una familia: `pattern` casa por
/// COINCIDENCIA EXACTA o por PREFIJO terminado en `/` (p. ej. `tokenizer/`
/// cubre `tokenizer/chat_template`; `mtp/` cubre `mtp/dense`, `mtp/experts` y
/// `mtp/draft_vocab`). La coincidencia exacta tiene preferencia sobre el
/// prefijo (p. ej. `dense` no confunde con `dense.index` ni `dense_i8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectionRoleRule {
    pub pattern: &'static str,
    pub role: SectionRole,
    /// Fuente del papel (documentación empaquetada de la familia).
    pub source: &'static str,
}

/// Clasifica una sección de un pack según las reglas documentadas de su
/// familia (CORRECCIÓN 2 de T1.6B): exacta primero, después prefijo `/` (el
/// más largo gana). Sin regla → [`SectionRole::Unclassified`].
pub fn classify_section(rules: &[SectionRoleRule], name: &str) -> SectionRole {
    if let Some(rule) = rules.iter().find(|r| r.pattern == name) {
        return rule.role;
    }
    rules
        .iter()
        .filter(|r| r.pattern.ends_with('/'))
        .filter(|r| name.starts_with(r.pattern))
        .max_by_key(|r| r.pattern.len())
        .map(|r| r.role)
        .unwrap_or(SectionRole::Unclassified)
}

/// Un paquete documentado → familia (fila de la tabla empotrada).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentedPack {
    /// Nombre del archivo del paquete SIN extensión. La coincidencia con el
    /// nombre del archivo elegido es EXACTA (byte a byte).
    pub file_stem: &'static str,
    /// Familia reconocida (id de la fila del modelo en la documentación).
    pub family: &'static str,
    /// Fuente de la fila (documento empaquetado de Basalt 0.7.2).
    pub source: &'static str,
}

/// Hechos de memoria de una familia reconocida (SOLO cifras documentadas).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelFamily {
    /// Id de la familia (el `id` del modelo en `docs/models/models.json`).
    pub id: &'static str,
    /// Nombre del modelo tal como lo llama su guía.
    pub model: &'static str,
    /// Id de arquitectura documentado (`docs/models/index.md` §Architecture
    /// id; dos guías distintas comparten arquitectura: `qwen4exp` la corre
    /// Flash-Next y Qwen4-35B-A3B).
    pub architecture: &'static str,
    /// Fuente de la fila de la familia (guía del modelo).
    pub source: Cite,
    /// KV por defecto documentado (`docs/configuration/index.md` §Context and
    /// KV cache, columna Default).
    pub default_kv: KvCache,
    /// KV que la guía RECOMIENDA explícitamente; `None` = sin recomendación
    /// documentada (se usa el defecto documentado).
    pub recommended_kv: Option<KvCache>,
    /// Bytes por celda/posición del KV por tipo DOCUMENTADO. Un tipo sin
    /// cifra documentada NO figura (nunca se deriva de porcentajes). Cada
    /// cifra lleva su UNIDAD explícita (corrección T1.6B): ver
    /// [`KvBytesUnit`] — celda (una capa de atención × una posición) vs
    /// posición (todas las capas).
    pub kv_cell_bytes: &'static [KvCellBytes],
    /// Número de CAPAS DE ATENCIÓN documentado de la familia (fuente en
    /// [`Self::attention_layers_source`]). Necesario SOLO para convertir
    /// cifras [`KvBytesUnit::PerCell`] a por posición (cifra × capas); las
    /// cifras [`KvBytesUnit::PerPosition`] ya cubren todas las capas de una
    /// posición. `None` = no documentado: una familia con cifras por celda y
    /// SIN capas documentadas no puede convertirlas → esas cifras NO se usan
    /// (modo prudente declarado; ver [`Self::kv_bytes_per_token`]).
    pub attention_layers: Option<u32>,
    /// Fuente del número de capas de atención (vacía si `None`).
    pub attention_layers_source: &'static str,
    /// Presupuesto del KV del BORRADOR (decodificación especulativa)
    /// documentado por la guía de esta familia, por tipo de KV (vacío = la
    /// guía no lo documenta). Se suma al KV por posición SOLO cuando el KV
    /// propuesto coincide con el tipo documentado (corrección T1.6B).
    pub draft_kv: &'static [DraftKvBytes],
    /// Contexto máximo documentado del modelo.
    pub max_context: u32,
    /// Fuente del contexto máximo.
    pub context_source: Cite,
    /// ¿La familia documenta `kv-resident`? (fila de
    /// `docs/configuration/index.md` §Context and KV cache).
    pub kv_resident_applies: bool,
    /// Mínimo de celdas de `kv-resident` distinto de 0 documentado; `None` =
    /// sin mínimo documentado (solo cabe el valor 0 sin cifra).
    pub kv_resident_min: Option<u32>,
    /// ¿La familia documenta `ple-io` (tabla n-gram del disco/RAM)?
    /// `docs/configuration/index.md` §Expert cache and memory.
    pub ple_io: bool,
    /// ¿La familia documenta un nivel de expertos en RAM («expertos que no
    /// caben en tarjetas»)? Guía §Memory y `models.json` (`expertsInRam`).
    pub experts_in_ram: bool,
    /// ¿La familia documenta LECTURA desde el disco (tabla n-gram vía
    /// `ple-io direct` y/o expertos que se leen del archivo)? El nivel SSD del
    /// plan solo existe si la documentación lo dice.
    pub reads_from_disk: bool,
    /// Fuente de la lectura desde disco (evidencia del nivel SSD).
    pub disk_read_source: Cite,
    /// Roles de las secciones del pack SEGÚN la documentación de la familia
    /// (CORRECCIÓN 2 de T1.6B): vacío = la documentación verificada de esta
    /// familia NO fija roles por sección → los tamaños de sección NO se
    /// clasifican (se declara y rige la estimación por tamaño de archivo; los
    /// tamaños leídos son hechos del equipo pero su papel no está documentado).
    pub section_roles: &'static [SectionRoleRule],
}

impl ModelFamily {
    /// Entrada documentada (cifra + unidad + forma original) para un tipo de
    /// KV; `None` = la documentación no da cifra para ese tipo (no se usa
    /// ninguna cifra).
    pub fn kv_cell_entry(&self, kv: KvCache) -> Option<&'static KvCellBytes> {
        let literal = match kv {
            KvCache::Fp16 => "fp16",
            KvCache::Int8 => "int8",
            KvCache::Q4_0 => "q4_0",
            KvCache::K8V4 => "k8v4",
            KvCache::Fp8 => "fp8",
            KvCache::Nvfp4 => "nvfp4",
        };
        self.kv_cell_bytes.iter().find(|entry| entry.kv == literal)
    }

    /// Bytes del KV OBJETIVO por POSICIÓN (token):
    /// - [`KvBytesUnit::PerPosition`]: la cifra documentada (ya cubre todas
    ///   las capas de atención de una posición).
    /// - [`KvBytesUnit::PerCell`]: cifra × [`Self::attention_layers`] (capas
    ///   de atención DOCUMENTADAS). Sin capas documentadas: `None` — la
    ///   cifra por celda NO se usa como posición (modo prudente declarado).
    ///
    /// Nunca se deriva de porcentajes ni de cifras de OTRA familia (compartir
    /// arquitectura NO permite prestar capas de atención).
    pub fn kv_bytes_per_token(&self, kv: KvCache) -> Option<f64> {
        let entry = self.kv_cell_entry(kv)?;
        match entry.unit {
            KvBytesUnit::PerPosition => Some(entry.bytes),
            KvBytesUnit::PerCell => self
                .attention_layers
                .map(|layers| entry.bytes * f64::from(layers)),
        }
    }

    /// Bytes del KV del BORRADOR documentados por posición para el tipo dado
    /// (`None` = la guía de la familia no lo documenta para ESE tipo).
    pub fn draft_bytes_per_token(&self, kv: KvCache) -> Option<f64> {
        self.draft_kv
            .iter()
            .find(|draft| draft.kv == kv)
            .map(|draft| draft.bytes)
    }

    /// Bytes de caché de conversación por POSICIÓN (token) para el plan: KV
    /// objetivo + borrador documentado (si la guía lo indica para el tipo
    /// propuesto). `None` = sin cifra documentada para el tipo (modo
    /// prudente; el contexto se queda en el defecto declarado).
    pub fn kv_total_bytes_per_token(&self, kv: KvCache) -> Option<f64> {
        let target = self.kv_bytes_per_token(kv)?;
        Some(target + self.draft_bytes_per_token(kv).unwrap_or(0.0))
    }

    /// KV propuesto: el RECOMENDADO por la guía si lo hay; si no, el defecto
    /// documentado. (Ambos son valores documentados: la recomendación solo se
    /// emite cuando la documentación la da.)
    pub fn proposed_kv(&self) -> KvCache {
        self.recommended_kv.unwrap_or(self.default_kv)
    }

    /// Suma los tamaños de las secciones por su papel documentado (CORRECCIÓN
    /// 2 de T1.6B). Núcleo PURO: la clasificación usa solo las reglas
    /// documentadas de la familia; toda sección sin papel documentado suma en
    /// [`SectionTotals::unclassified`] (se cuenta prudentemente en tarjetas y
    /// se declara). [`SectionTotals::vision`] se suma pero el plan por defecto
    /// NO la coloca (visión apagada por defecto).
    pub fn section_totals(&self, sections: &[ModelSection]) -> SectionTotals {
        let mut totals = SectionTotals::default();
        for section in sections {
            match classify_section(self.section_roles, &section.name) {
                SectionRole::Core => totals.core += section.size_bytes,
                SectionRole::Experts => totals.experts += section.size_bytes,
                SectionRole::NgramTable => totals.ngram_table += section.size_bytes,
                SectionRole::Drafter => totals.drafter += section.size_bytes,
                SectionRole::Vision => totals.vision += section.size_bytes,
                SectionRole::Unclassified => totals.unclassified += section.size_bytes,
            }
        }
        totals
    }
}

/// Totales de tamaños de secciones por papel documentado (CORRECCIÓN 2 de
/// T1.6B). Hechos del equipo (tamaños leídos de la cabecera documentada) +
/// clasificación documentada de la familia; el reparto que se hace con ellos
/// es una ESTIMACIÓN declarada.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SectionTotals {
    /// Núcleo (siempre en tarjetas).
    pub core: u64,
    /// Expertos enrutados (tarjetas → RAM si la familia lo documenta).
    pub experts: u64,
    /// Tabla n-gram/PLE (SSD con `ple-io direct`; RAM con `ple-io ram`).
    pub ngram_table: u64,
    /// Borradores (MTP/DFlash/DSpark): en tarjetas.
    pub drafter: u64,
    /// Torre de visión: apagada por defecto, el plan no la coloca.
    pub vision: u64,
    /// Sin papel documentado: prudente en tarjetas + declarado.
    pub unclassified: u64,
}

/// Tabla empotrada de paquetes documentados → familia (una fila por paquete,
/// con fuente). Orden: el de la fila «Packs» de `docs/models/index.md`; los
/// adicionales de las guías van tras su modelo.
pub const DOCUMENTED_PACKS: &[DocumentedPack] = &[
    // ── Fila «Packs» de docs/models/index.md ──
    DocumentedPack {
        file_stem: "Qwen3.8-FN-NVFP4-DQ6_K",
        family: "qwen38-flash-next",
        source: "docs/models/index.md §Packs (paquete por defecto de Qwen3.8-Flash-Next)",
    },
    DocumentedPack {
        file_stem: "DeepSeek-V4.1-Flash-1017-UD-IQ1_M",
        family: "deepseek41",
        source: "docs/models/index.md §Packs (paquete por defecto de DeepSeek-V4.1-Flash)",
    },
    DocumentedPack {
        file_stem: "Qwen3.8-27B-QUASAR-NVFP4",
        family: "qwen38-27b",
        source: "docs/models/index.md §Packs (paquete de Qwen3.8-27B)",
    },
    DocumentedPack {
        file_stem: "Qwen4-35B-A3B-NVFP4",
        family: "qwen4-35b-a3b",
        source: "docs/models/index.md §Packs (paquete de Qwen4-35B-A3B)",
    },
    DocumentedPack {
        file_stem: "Qwen3.6-35B-A3B-NVFP4",
        family: "qwen36-35b-a3b",
        source: "docs/models/index.md §Packs (paquete de Qwen3.6-35B-A3B)",
    },
    DocumentedPack {
        file_stem: "Hy4-flash-NVFP4",
        family: "hy4-flash",
        source: "docs/models/index.md §Packs (paquete de Hy4-flash)",
    },
    DocumentedPack {
        file_stem: "Inkling-2-Mini-NVFP4-MX8",
        family: "inkling2",
        source: "docs/models/index.md §Packs (paquete de Inkling 2 Mini)",
    },
    DocumentedPack {
        file_stem: "ERNIE-5.5-Flash-Preview-MXFP4",
        family: "ernie55",
        source: "docs/models/index.md §Packs (paquete de ERNIE-5.5-Flash)",
    },
    DocumentedPack {
        file_stem: "Gemma-4-26B-A4B-it-NVFP4-F8",
        family: "gemma4-26b-a4b",
        source: "docs/models/index.md §Packs (paquete de Gemma 4 26B A4B)",
    },
    DocumentedPack {
        file_stem: "Gemma-4-31B-it-NVFP4-F8",
        family: "gemma4-31b",
        source: "docs/models/index.md §Packs (paquete de Gemma 4 31B, MLP NVFP4)",
    },
    DocumentedPack {
        file_stem: "Gemma-4-12B-it-F8",
        family: "gemma4-12b",
        source: "docs/models/index.md §Packs (paquete de Gemma 4 12B)",
    },
    DocumentedPack {
        file_stem: "GLM5.3-Flash-UD-IQ1_S",
        family: "glm5next",
        source: "docs/models/index.md §Packs («no published pack: GLM5.3-Flash-UD-IQ1_S … converted from Unsloth's GGUFs»)",
    },
    DocumentedPack {
        file_stem: "GLM5.3-Flash-UD-IQ2_XXS",
        family: "glm5next",
        source: "docs/models/index.md §Packs («no published pack: … -IQ2_XXS, converted from Unsloth's GGUFs»)",
    },
    // ── Paquetes adicionales que las guías sitúan en repositorio explícito ──
    DocumentedPack {
        file_stem: "Qwen4-35B-A3B-MXFP8",
        family: "qwen4-35b-a3b",
        source: "docs/models/qwen4-35b-a3b.md §Pack («Qwen4-35B-A3B-MXFP8.basalt in the same repository»)",
    },
    DocumentedPack {
        file_stem: "DeepSeek-V4.1-Flash-1017-UD-IQ2_XXS",
        family: "deepseek41",
        source: "docs/models/deepseek41.md §Pack («-UD-IQ2_XXS (about 285 GB…)» en el repositorio HF del paquete)",
    },
    DocumentedPack {
        file_stem: "Inkling-2-Mini-NVFP4-DQ8",
        family: "inkling2",
        source: "docs/models/inkling2.md §Pack («Inkling-2-Mini-NVFP4-DQ8.basalt … Either loads»)",
    },
];

/// Hechos de memoria por familia reconocida (SOLO cifras documentadas; cada
/// fila con su fuente en sus campos). Orden = el de las guías en
/// `docs/models/index.md`.
pub const MODEL_FAMILIES: &[ModelFamily] = &[
    // docs/models/qwen38-flash-next.md §Memory + docs/configuration/index.md
    // §Context and KV cache + docs/models/models.json.
    ModelFamily {
        id: "qwen38-flash-next",
        // Roles de sección (CORRECCIÓN 2 de T1.6B): NO verificados en la
        // documentación de esta familia → los tamaños leídos no se clasifican
        // (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Qwen3.8-Flash-Next",
        architecture: "qwen4exp",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/qwen38-flash-next.md §Memory")],
        ),
        default_kv: KvCache::Fp16,
        // La guía documenta «int8 (half the VRAM)» pero NO lo recomienda: el
        // defecto documentado es fp16 y no se emite recomendación alguna.
        recommended_kv: None,
        // int8 = 1.056 y k8v4 = 816: frase «Flash-Next and Qwen4-35B-A3B» de
        // docs/configuration/index.md §kv. k8v5 = 928: la guía («928 bytes per
        // cell against int8's 1,056 and k8v4's 816») y docs/configuration/
        // index.md («Flash-Next 928 bytes per cell»). El fp16 NO tiene cifra
        // documentada (solo se derivaría de «45.3% of fp16»): NO se usa.
        // UNIDAD: todas son «per cell» (una capa de atención × una posición);
        // por posición = celda × capas de atención documentadas abajo.
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "int8",
                unit: KvBytesUnit::PerCell,
                bytes: 1056.0,
                documented_as: "1.056 bytes per cell",
            },
            KvCellBytes {
                kv: "k8v4",
                unit: KvBytesUnit::PerCell,
                bytes: 816.0,
                documented_as: "816 bytes per cell",
            },
            KvCellBytes {
                kv: "k8v5",
                unit: KvBytesUnit::PerCell,
                bytes: 928.0,
                documented_as: "928 bytes per cell",
            },
        ],
        // CAPAS DE ATENCIÓN documentadas: la guía de la familia NO fija el
        // número; lo documenta docs/models/index.md §Layers, experts («48
        // (36 GDN, 12 QSA)»): 12 capas QSA de atención. NO se prestan las 10
        // de Qwen4-35B-A3B por compartir arquitectura `qwen4exp` (son filas
        // distintas con cifras propias).
        attention_layers: Some(12),
        attention_layers_source: "docs/models/index.md §Layers, experts («48 (36 GDN, 12 QSA)»); la guía de la familia no fija el número de capas",
        // La guía §Drafting documenta el drafter MTP pero NO un presupuesto
        // de bytes del KV del borrador: sin cifra documentada, no se suma
        // nada (nunca se deriva de porcentajes).
        draft_kv: &[],
        max_context: 262_144,
        context_source: Cite::new("cite.basalt.contextNoMaximum"),
        kv_resident_applies: true,
        kv_resident_min: Some(20_480),
        // La fila `ple-io` de docs/configuration/index.md nombra Qwen4-35B-A3B,
        // DeepSeek y Hy4-flash: Flash-Next NO figura.
        ple_io: false,
        // «the main card's cache holds the most routed ones, system RAM the
        // rest» (guía §Memory) + models.json expertsInRam: true.
        experts_in_ram: true,
        // «RAM floor X GiB of N GiB free when experts stay on the SSD» (guía
        // §Memory) y docs/running.md §Memory floors («When some experts stay
        // in the file…»).
        reads_from_disk: true,
        disk_read_source: Cite::new("cite.basalt.diskQwen38"),
    },
    // docs/models/deepseek41.md §Memory + docs/configuration/index.md.
    ModelFamily {
        id: "deepseek41",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "DeepSeek-V4.1-Flash",
        architecture: "deepseek41",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/deepseek41.md §Memory")],
        ),
        // Defecto documentado: fp8 («DeepSeek fp8» en la columna Default de
        // docs/configuration/index.md; la guía: «--kv fp8 (default)»).
        default_kv: KvCache::Fp8,
        recommended_kv: None,
        // «fp8 … 920 bytes per position; fp16 … 3,200 bytes per position»
        // (guía §Memory «Cache precision» y docs/configuration/index.md §kv).
        // UNIDAD: «per position» — ya cubren todas las capas; la propia guía
        // lo cruza («a 1M context about 3.2 GiB» con fp16 ×1.048.576 ≈ 3,1
        // GiB).
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "fp8",
                unit: KvBytesUnit::PerPosition,
                bytes: 920.0,
                documented_as: "920 bytes per position",
            },
            KvCellBytes {
                kv: "fp16",
                unit: KvBytesUnit::PerPosition,
                bytes: 3200.0,
                documented_as: "3,200 bytes per position",
            },
        ],
        // docs/models/index.md §Layers, experts («40; 384 per layer, top-6,
        // plus one shared»): total de capas SIN desglose de atención → no
        // documentado (las cifras ya son por posición; no se necesitan).
        attention_layers: None,
        attention_layers_source: "",
        // La guía documenta el drafter DSpark pero ningún presupuesto de bytes
        // del KV del borrador por posición: sin cifra documentada.
        draft_kv: &[],
        max_context: 1_048_576,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/deepseek41.md §Memory («from 1,024 up to the pack's 1,048,576»)",
            )],
        ),
        // La fila `kv-resident` de docs/configuration/index.md nombra
        // Flash-Next, Qwen4-35B-A3B y Qwen3.8-27B: DeepSeek NO figura.
        kv_resident_applies: false,
        kv_resident_min: None,
        // Fila `ple-io`: «Qwen4-35B-A3B, DeepSeek and Hy4-flash».
        ple_io: true,
        // «then RAM, most routed first; the rest are read from the pack by the
        // CPU» (guía §Memory) + models.json expertsInRam: true.
        experts_in_ram: true,
        // Tabla Engram «read by row from the pack by default (--ple-io
        // direct)» y «Experts in the file» (guía §Memory).
        reads_from_disk: true,
        disk_read_source: Cite::new("cite.basalt.diskDeepseek"),
    },
    // docs/models/qwen38-27b.md §Memory + docs/configuration/index.md.
    ModelFamily {
        id: "qwen38-27b",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Qwen3.8-27B",
        architecture: "qwen35",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/qwen38-27b.md §Memory")],
        ),
        default_kv: KvCache::Fp16,
        // «int8 takes about half of fp16's memory per position»: documentado
        // pero NO recomendado (la guía no lo recomienda).
        recommended_kv: None,
        // «--kv fp16 (default) takes 64 KiB per position over the 16 attention
        // layers, --kv int8 33 KiB…, --kv nvfp4 18 KiB… and the experimental
        // --kv k8v5 29 KiB» (guía §Memory). UNIDAD: «per position» — ya
        // cubren las 16 capas de atención de una posición.
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "fp16",
                unit: KvBytesUnit::PerPosition,
                bytes: 65536.0,
                documented_as: "64 KiB per position",
            },
            KvCellBytes {
                kv: "int8",
                unit: KvBytesUnit::PerPosition,
                bytes: 33792.0,
                documented_as: "33 KiB per position",
            },
            KvCellBytes {
                kv: "nvfp4",
                unit: KvBytesUnit::PerPosition,
                bytes: 18432.0,
                documented_as: "18 KiB per position",
            },
            KvCellBytes {
                kv: "k8v5",
                unit: KvBytesUnit::PerPosition,
                bytes: 29696.0,
                documented_as: "29 KiB per position",
            },
        ],
        // CAPAS DE ATENCIÓN documentadas (16 gated attention): la guía §Memory
        // («per position over the 16 attention layers») y docs/models/index.md
        // §Layers, experts («64 (48 GDN, 16 gated attention)»).
        attention_layers: Some(16),
        attention_layers_source: "docs/models/qwen38-27b.md §Memory («per position over the 16 attention layers»); docs/models/index.md §Layers, experts («64 (48 GDN, 16 gated attention)»)",
        // La guía documenta que el kv-resident conserva la caché del drafter
        // MTP en la tarjeta, pero NO da bytes del KV del borrador por
        // posición: sin cifra documentada.
        draft_kv: &[],
        max_context: 262_144,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/qwen38-27b.md §Memory («up to the model's 262,144»)",
            )],
        ),
        // La fila `kv-resident` nombra a Qwen3.8-27B pero SIN mínimo
        // documentado («min 20,480» es solo de Flash-Next y Qwen4-35B-A3B).
        kv_resident_applies: true,
        kv_resident_min: None,
        ple_io: false,
        // DENSO: sin expertos que alojar en RAM (models.json expertsInRam:
        // false; la guía no documenta nivel de expertos en RAM).
        experts_in_ram: false,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
    // docs/models/qwen4-35b-a3b.md §Memory and cards +
    // docs/configuration/index.md + docs/models/models.json.
    ModelFamily {
        id: "qwen4-35b-a3b",
        // Roles de sección (CORRECCIÓN 2 de T1.6B): VERIFICADOS en la
        // documentación de esta familia — docs/model-file/qwen4-35b-a3b.md
        // §Sections (qué contiene cada sección) + docs/models/qwen4-35b-a3b.md
        // §Pack/§Memory and cards/§Drafting/§Images and video (qué papel
        // juega). Exacta primero; prefijo `/` después (tokenizer/, mtp/,
        // vision/).
        section_roles: &[
            SectionRoleRule {
                pattern: "dense_i8",
                role: SectionRole::Core,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the prompt and decode paths read it»)",
            },
            SectionRoleRule {
                pattern: "hc_fp8",
                role: SectionRole::Core,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the prompt and decode paths read it»)",
            },
            SectionRoleRule {
                pattern: "head_i8",
                role: SectionRole::Core,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the output head … its only copy»)",
            },
            SectionRoleRule {
                pattern: "dense",
                role: SectionRole::Core,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the small tensors the decode path reads … their only copy»)",
            },
            SectionRoleRule {
                pattern: "dense.index",
                role: SectionRole::Core,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the small tensors the decode path reads … their only copy»)",
            },
            SectionRoleRule {
                pattern: "meta",
                role: SectionRole::Core,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the checkpoint's geometry and the Apache License 2.0»)",
            },
            SectionRoleRule {
                pattern: "tokenizer/",
                role: SectionRole::Core,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the tokenizer and chat protocol»)",
            },
            SectionRoleRule {
                pattern: "experts",
                role: SectionRole::Experts,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («256 routed experts per layer»); docs/models/qwen4-35b-a3b.md §Memory and cards («the experts that do not fit stay in RAM in the shared expert tier»)",
            },
            SectionRoleRule {
                pattern: "experts.layout",
                role: SectionRole::Experts,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections (disposición de los expertos enrutados del pack)",
            },
            SectionRoleRule {
                pattern: "gguf",
                role: SectionRole::NgramTable,
                source: "docs/models/qwen4-35b-a3b.md §Pack («the n-gram table is IQ4_NL, which is most of the file and is read from the SSD (or from RAM with --ple-io ram)»); DECLARADO: la sección contiene TAMBIÉN el token embedding (Q8_0) (docs/model-file/qwen4-35b-a3b.md §Sections), cuya residencia la documentación no separa",
            },
            SectionRoleRule {
                pattern: "mtp/",
                role: SectionRole::Drafter,
                source: "docs/model-file/qwen4-35b-a3b.md §Sections («the model's MTP layer (Q8_0 and BF16 dense, Q2_0 experts) and its draft vocabulary»)",
            },
            SectionRoleRule {
                pattern: "dflash2",
                role: SectionRole::Drafter,
                source: "docs/models/qwen4-35b-a3b.md §Drafting («joins a pack as its dflash2 section and is then the default drafter on one card»)",
            },
            SectionRoleRule {
                pattern: "vision/",
                role: SectionRole::Vision,
                source: "docs/models/qwen4-35b-a3b.md §Images and video («Images need --vision dynamic (basalt serve starts with vision off)»)",
            },
        ],
        model: "Qwen4-35B-A3B",
        architecture: "qwen4exp",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/qwen4-35b-a3b.md §Memory and cards")],
        ),
        default_kv: KvCache::Fp16,
        // «--kv int8 (recommended)» (guía §Settings y §Memory and cards;
        // docs/configuration/index.md: «recommended for Qwen4-35B-A3B»).
        recommended_kv: Some(KvCache::Int8),
        // int8 = 1.056 y k8v4 = 816: frase «Flash-Next and Qwen4-35B-A3B» de
        // docs/configuration/index.md §kv («816 bytes per cell against int8's
        // 1,056»). El fp16 NO tiene cifra documentada y la cifra 928 de k8v5
        // está etiquetada «Flash-Next» (no se atribuye a este modelo: la guía
        // dice que k8v5 «are accepted as on Flash-Next and are not measured
        // on this model»). UNIDAD: «per cell» (una capa de atención × una
        // posición); por posición = celda × 10 capas de atención documentadas
        // abajo. Cruce documentado: Qwen3.6-35B-A3B (10 capas de atención,
        // misma anchura de KV) documenta int8 «10.3 KiB per position» ≈
        // 1.056 × 10 = 10.560 B (prueba de coherencia en este módulo).
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "int8",
                unit: KvBytesUnit::PerCell,
                bytes: 1056.0,
                documented_as: "1.056 bytes per cell",
            },
            KvCellBytes {
                kv: "k8v4",
                unit: KvBytesUnit::PerCell,
                bytes: 816.0,
                documented_as: "816 bytes per cell",
            },
        ],
        // CAPAS DE ATENCIÓN documentadas: 10 QSA sparse attention (la guía
        // §Architecture: «40 layers (30 gated delta-net, 10 QSA sparse
        // attention with an indexer)», «2 KV heads of 256»; y docs/models/
        // index.md §Layers, experts: «40 (30 GDN, 10 QSA)»).
        attention_layers: Some(10),
        attention_layers_source: "docs/models/qwen4-35b-a3b.md §Architecture («40 layers (30 gated delta-net, 10 QSA sparse attention with an indexer)», «2 KV heads of 256»); docs/models/index.md §Layers, experts («40 (30 GDN, 10 QSA)»)",
        // KV del borrador documentado (§Drafting): «When the full int8 draft
        // KV is backed, budget about 1.2 kB per configured cell (about
        // 1.16 GiB at 1,048,576 cells)». «Per configured cell» = por POSICIÓN
        // del contexto configurado (el cruce de la guía —1.048.576 celdas = el
        // contexto completo— lo confirma); «kB» decimal ×1000 (el cruce
        // «about 1.16 GiB» solo cuadra con ×1000: 1.200 × 1.048.576 ≈ 1,17
        // GiB; declarado en la decisión 71). Se suma SOLO cuando el KV
        // propuesto es int8 (el tipo para el que la guía documenta el
        // presupuesto con el KV completo respaldado).
        draft_kv: &[DraftKvBytes {
            kv: KvCache::Int8,
            bytes: 1200.0,
            documented_as: "about 1.2 kB per configured cell (about 1.16 GiB at 1,048,576 cells)",
            source: "docs/models/qwen4-35b-a3b.md §Drafting",
        }],
        max_context: 1_048_576,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/qwen4-35b-a3b.md §Settings («Default 8,192, up to 1,048,576»)",
            )],
        ),
        kv_resident_applies: true,
        kv_resident_min: Some(20_480),
        // Fila `ple-io`: «Qwen4-35B-A3B, DeepSeek and Hy4-flash»; la guía
        // §Settings: «A rotational disk needs ram».
        ple_io: true,
        // «the experts that do not fit stay in RAM in the shared expert tier»
        // (guía §Memory and cards) + models.json expertsInRam: true.
        experts_in_ram: true,
        // «the n-gram table is IQ4_NL, which is most of the file and is read
        // from the SSD (or from RAM with --ple-io ram)» (guía §Pack).
        reads_from_disk: true,
        disk_read_source: Cite::new("cite.basalt.diskQwen4"),
    },
    // docs/models/qwen36-35b-a3b.md §Memory and cards +
    // docs/configuration/index.md.
    ModelFamily {
        id: "qwen36-35b-a3b",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Qwen3.6-35B-A3B",
        architecture: "qwen35moe",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/qwen36-35b-a3b.md §Memory and cards")],
        ),
        default_kv: KvCache::Fp16,
        recommended_kv: None,
        // «the experimental --kv k8v5 (9.1 KiB per position over the 10
        // attention layers against int8's 10.3)» (guía §Memory and cards;
        // docs/configuration/index.md: «Qwen3.6-35B-A3B 9.1 KiB against
        // 10.3»). UNIDAD: «per position» — ya cubren las 10 capas de
        // atención. El fp16 NO tiene cifra documentada: NO se usa.
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "int8",
                unit: KvBytesUnit::PerPosition,
                bytes: 10547.2,
                documented_as: "10.3 KiB per position",
            },
            KvCellBytes {
                kv: "k8v5",
                unit: KvBytesUnit::PerPosition,
                bytes: 9318.4,
                documented_as: "9.1 KiB per position",
            },
        ],
        // CAPAS DE ATENCIÓN documentadas: 10 gated attention (guía §Architecture
        // «40 layers (30 gated delta-net, 10 gated attention)»; la propia guía
        // las cruza: «per position over the 10 attention layers»).
        attention_layers: Some(10),
        attention_layers_source: "docs/models/qwen36-35b-a3b.md §Architecture («40 layers (30 gated delta-net, 10 gated attention)»); la guía las cruza en §Memory and cards («per position over the 10 attention layers»)",
        // La guía documenta el drafter MTP del pack pero ningún presupuesto de
        // bytes del KV del borrador por posición: sin cifra documentada.
        draft_kv: &[],
        max_context: 262_144,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/qwen36-35b-a3b.md §Memory and cards («up to 262,144»)",
            )],
        ),
        // La fila `kv-resident` de docs/configuration/index.md no nombra a
        // Qwen3.6-35B-A3B (la guía solo lo menciona para decir que k8v5 no
        // corre con él): sin mínimo documentado.
        kv_resident_applies: false,
        kv_resident_min: None,
        ple_io: false,
        // «Single card only: All weights and routed experts stay resident on
        // the main Blackwell GPU (21.1 GiB)» (guía) + models.json
        // expertsInRam: false.
        experts_in_ram: false,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
    // docs/models/hy4-flash.md §Memory + docs/configuration/index.md.
    ModelFamily {
        id: "hy4-flash",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Hy4-flash",
        architecture: "hy4flash",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/hy4-flash.md §Memory")],
        ),
        default_kv: KvCache::Fp16,
        recommended_kv: None,
        // La guía §Memory (§Cache precision) SÍ documenta cifras por posición
        // (tabla «Per position»: «With the pooled indexer keys, a position
        // takes: --kv fp16 | 14.6 KB; --kv fp8 | 8.6 KB»). UNIDAD: «per
        // position» y «KB» DECIMAL ×1000: el cruce que la propia guía hace con
        // la tabla solo cuadra con ×1000 (14,6 KB × 1.048.576 ≈ 14,3 GiB a 1M;
        // 8,6 KB × 1.048.576 ≈ 8,4 GiB a 1M). Declarado en la decisión 71
        // (distinto del «KB» de ERNIE, que su cruce trata como KiB).
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "fp16",
                unit: KvBytesUnit::PerPosition,
                bytes: 14600.0,
                documented_as: "14.6 KB per position",
            },
            KvCellBytes {
                kv: "fp8",
                unit: KvBytesUnit::PerPosition,
                bytes: 8600.0,
                documented_as: "8.6 KB per position",
            },
        ],
        // Capas: 12 sparse MLA (conservan la fila de cada posición) + 30
        // sliding-window (anillos fijos que no crecen) — docs/models/index.md
        // §Layers, experts y guía §Attention. Las cifras YA son por posición
        // (cubren la posición completa), no hace falta multiplicar; no se
        // fija un «número de capas de atención» único (son dos tipos).
        attention_layers: None,
        attention_layers_source: "",
        // La guía documenta el drafter DFly2 pero ningún presupuesto de bytes
        // del KV del borrador por posición: sin cifra documentada.
        draft_kv: &[],
        max_context: 1_048_576,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/hy4-flash.md §Memory («from 1,024 up to 1,048,576»)",
            )],
        ),
        kv_resident_applies: false,
        kv_resident_min: None,
        // Fila `ple-io`: «Qwen4-35B-A3B, DeepSeek and Hy4-flash»; la guía
        // §Memory documenta la tabla Engram con ple-io direct/ram.
        ple_io: true,
        // «system RAM holds the rest (the routed experts are 77.8 GiB)» (guía
        // §Memory) + models.json expertsInRam: true.
        experts_in_ram: true,
        // «when RAM cannot take every expert (the start warns N experts on
        // SSD)» (guía §Memory) y tabla Engram leída del pack.
        reads_from_disk: true,
        disk_read_source: Cite::new("cite.basalt.diskHy4"),
    },
    // docs/models/inkling2.md §Memory + docs/configuration/index.md.
    ModelFamily {
        id: "inkling2",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Inkling 2 Mini",
        architecture: "inkling2",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/inkling2.md §Memory")],
        ),
        default_kv: KvCache::Fp16,
        recommended_kv: None,
        // «the 8 full-attention visits keep every position, 32 KiB with
        // --kv fp16, 18 KiB with --kv int8, 16 KiB with --kv fp8, or 10 KiB
        // with --kv nvfp4» (guía §Memory; docs/configuration/index.md §kv
        // confirma 18 KiB int8 y 10 KiB nvfp4). UNIDAD: «per position» — ya
        // cubren todas las visitas de atención de una posición.
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "fp16",
                unit: KvBytesUnit::PerPosition,
                bytes: 32768.0,
                documented_as: "32 KiB per position",
            },
            KvCellBytes {
                kv: "int8",
                unit: KvBytesUnit::PerPosition,
                bytes: 18432.0,
                documented_as: "18 KiB per position",
            },
            KvCellBytes {
                kv: "fp8",
                unit: KvBytesUnit::PerPosition,
                bytes: 16384.0,
                documented_as: "16 KiB per position",
            },
            KvCellBytes {
                kv: "nvfp4",
                unit: KvBytesUnit::PerPosition,
                bytes: 10240.0,
                documented_as: "10 KiB per position",
            },
        ],
        // La guía describe las capas como «24 visited 48 times a token (a core
        // of 12 run three times; 4 full attention, 20 sliding-window)»
        // (docs/models/index.md §Layers, experts): no hay un «número de capas
        // de atención» único documentado. Las cifras ya son por posición (las
        // 8 visitas de atención completa), no hace falta multiplicar.
        attention_layers: None,
        attention_layers_source: "",
        // KV del borrador documentado (guía §Memory): las cifras por posición
        // llevan «plus the drafter's full layer (4 KiB fp16, 2.06 KiB int8
        // with --kv int8)». Solo se documentan para fp16 e int8: para fp8 y
        // nvfp4 NO hay cifra → no se suma nada (nunca se deriva).
        draft_kv: &[
            DraftKvBytes {
                kv: KvCache::Fp16,
                bytes: 4096.0,
                documented_as: "4 KiB per position (the drafter's full layer)",
                source: "docs/models/inkling2.md §Memory («plus the drafter's full layer (4 KiB fp16…)»)",
            },
            DraftKvBytes {
                kv: KvCache::Int8,
                bytes: 2109.44,
                documented_as: "2.06 KiB per position (the drafter's full layer with --kv int8)",
                source: "docs/models/inkling2.md §Memory («plus the drafter's full layer (…2.06 KiB int8 with --kv int8)»)",
            },
        ],
        max_context: 1_048_576,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/inkling2.md §Memory («from 1,024 to 1,048,576»)",
            )],
        ),
        kv_resident_applies: false,
        kv_resident_min: None,
        ple_io: false,
        // «Experts in RAM when the context needs the room» (guía) +
        // models.json expertsInRam: true.
        experts_in_ram: true,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
    // docs/models/ernie55.md §Memory + docs/configuration/index.md.
    ModelFamily {
        id: "ernie55",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "ERNIE-5.5-Flash",
        architecture: "ernie55",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/ernie55.md §Memory")],
        ),
        // Defecto documentado: fp8 («ERNIE-5.5-Flash fp8» en la columna
        // Default de docs/configuration/index.md; la guía: «fp8 (default)»).
        default_kv: KvCache::Fp8,
        recommended_kv: None,
        // «fp8 (default): ~4.5 KB / token … fp16: ~8.7 KB / token» (guía
        // §Memory; docs/configuration/index.md: «~4.5 KB per position vs.
        // ~8.7 KB in fp16»). UNIDAD: «per position». CIFRAS APROXIMADAS de la
        // documentación (~) y con unidad «KB»: se tratan como KiB (la propia
        // guía las cruza con «~1.13 GiB at 262,144 context», que solo cuadra
        // con ×1024). Se usan SOLO como estimación declarada.
        kv_cell_bytes: &[
            KvCellBytes {
                kv: "fp8",
                unit: KvBytesUnit::PerPosition,
                bytes: 4608.0,
                documented_as: "~4.5 KB per position (aproximada)",
            },
            KvCellBytes {
                kv: "fp16",
                unit: KvBytesUnit::PerPosition,
                bytes: 8908.8,
                documented_as: "~8.7 KB per position (aproximada)",
            },
        ],
        // docs/models/index.md §Layers, experts («43 (37 HCA, 6 sparse MLA-DSA
        // with an indexer)»): las cifras ya son por posición; no se fija un
        // número único de capas de atención.
        attention_layers: None,
        attention_layers_source: "",
        // La guía documenta el drafter DSpark (10,28 GiB de pesos) pero ningún
        // presupuesto de bytes del KV del borrador por posición: sin cifra
        // documentada.
        draft_kv: &[],
        max_context: 1_048_576,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/ernie55.md §Memory («1,024 to 1,048,576»)",
            )],
        ),
        kv_resident_applies: false,
        kv_resident_min: None,
        ple_io: false,
        // «the remaining experts live in page-locked RAM and run on the CPU
        // pool» (guía §Cards) + models.json expertsInRam: true.
        experts_in_ram: true,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
    // docs/models/gemma4.md §Memory + docs/configuration/index.md +
    // docs/models/models.json (las tres variantes comparten guía).
    ModelFamily {
        id: "gemma4-26b-a4b",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Gemma 4 26B A4B",
        architecture: "gemma4",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/gemma4.md §Memory")],
        ),
        default_kv: KvCache::Fp16,
        recommended_kv: None,
        // La guía da CAPACIDADES por tarjeta (§Memory: tabla de contextos que
        // caben con GiB libres), NO bytes por posición: ninguna cifra por
        // celda documentada.
        kv_cell_bytes: &[],
        // Capas de atención y KV del borrador: la guía (§Memory) documenta
        // «30 (25 sliding-window, 5 full attention)» (docs/models/index.md)
        // pero sin cifras por posición que multiplicar ni presupuesto del KV
        // del borrador: nada que sumar.
        attention_layers: None,
        attention_layers_source: "",
        draft_kv: &[],
        max_context: 262_144,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/gemma4.md §Memory («up to the models' 262,144»)",
            )],
        ),
        kv_resident_applies: false,
        kv_resident_min: None,
        ple_io: false,
        // «the rest, the least routed first…, are homes in page-locked RAM»
        // (guía §Memory) + models.json expertsInRam: true.
        experts_in_ram: true,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
    ModelFamily {
        id: "gemma4-31b",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Gemma 4 31B",
        architecture: "gemma4",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/gemma4.md §Memory")],
        ),
        default_kv: KvCache::Fp16,
        recommended_kv: None,
        kv_cell_bytes: &[],
        // Sin cifras por posición documentadas (ver gemma4-26b-a4b) ni
        // presupuesto del KV del borrador: nada que sumar.
        attention_layers: None,
        attention_layers_source: "",
        draft_kv: &[],
        max_context: 262_144,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/gemma4.md §Memory («up to the models' 262,144»)",
            )],
        ),
        kv_resident_applies: false,
        kv_resident_min: None,
        ple_io: false,
        // DENSO («31B: 60 (50, 10); dense», docs/models/index.md; models.json
        // expertsInRam: false).
        experts_in_ram: false,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
    ModelFamily {
        id: "gemma4-12b",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "Gemma 4 12B",
        architecture: "gemma4",
        source: Cite::with(
            "common.data.literal",
            &[("text", "docs/models/gemma4.md §Memory")],
        ),
        default_kv: KvCache::Fp16,
        recommended_kv: None,
        kv_cell_bytes: &[],
        // Sin cifras por posición documentadas (ver gemma4-26b-a4b) ni
        // presupuesto del KV del borrador: nada que sumar.
        attention_layers: None,
        attention_layers_source: "",
        draft_kv: &[],
        max_context: 262_144,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/gemma4.md §Memory («up to the models' 262,144»)",
            )],
        ),
        kv_resident_applies: false,
        kv_resident_min: None,
        ple_io: false,
        // DENSO («12B: 48 (40, 8); dense», docs/models/index.md; models.json
        // expertsInRam: false).
        experts_in_ram: false,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
    // docs/models/glm-5-3-flash.md §Memory and the expert tier +
    // docs/models/index.md + docs/models/models.json.
    ModelFamily {
        id: "glm5next",
        // Roles de sección: NO verificados en la documentación de esta
        // familia (declarado; rige la estimación por tamaño de archivo).
        section_roles: &[],
        model: "GLM-5.3-Flash",
        architecture: "glm5next",
        source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/glm-5-3-flash.md §Memory and the expert tier",
            )],
        ),
        // «fp16; alternatives not measured» (tabla «--kv» de
        // docs/models/index.md).
        default_kv: KvCache::Fp16,
        recommended_kv: None,
        // La guía documenta el nivel de expertos pero NO bytes por posición
        // del KV: ninguna cifra por celda documentada.
        kv_cell_bytes: &[],
        // Capas de atención y KV del borrador sin cifras documentadas
        // (la guía §Pack documenta los expertos, no bytes de KV por posición):
        // nada que sumar.
        attention_layers: None,
        attention_layers_source: "",
        draft_kv: &[],
        // models.json (maxContext 1048576); la guía y el índice dicen «the
        // pack's own context_length»: el máximo REAL varía con el pack
        // (declarado en la decisión 71).
        max_context: 1_048_576,
        context_source: Cite::with(
            "common.data.literal",
            &[(
                "text",
                "docs/models/models.json (maxContext 1048576; docs/models/index.md: «the pack's own context_length»)",
            )],
        ),
        kv_resident_applies: false,
        kv_resident_min: None,
        ple_io: false,
        // «the routed experts are 78.0 GiB (about 6 MiB each) and live in
        // RAM» (guía §Pack) + models.json expertsInRam: true.
        experts_in_ram: true,
        reads_from_disk: false,
        disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
    },
];

/// Busca el paquete documentado cuyo nombre de archivo (SIN extensión) coincide
/// EXACTAMENTE (byte a byte) con `file_stem`. Sin coincidencia: `None` (modo
/// prudente; nunca se adivina una familia por parecido).
pub fn recognize_pack(file_stem: &str) -> Option<&'static DocumentedPack> {
    DOCUMENTED_PACKS
        .iter()
        .find(|pack| pack.file_stem == file_stem)
}

/// Busca los hechos de memoria de una familia por su id.
pub fn family_by_id(id: &str) -> Option<&'static ModelFamily> {
    MODEL_FAMILIES.iter().find(|family| family.id == id)
}

/// Registro de los textos de este módulo (T3b, 4b-3 y 4b-4).
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("cite.basalt.contextNoMaximum", &[]),
    UiCode::new("cite.basalt.diskQwen38", &[]),
    UiCode::new("cite.basalt.diskDeepseek", &[]),
    UiCode::new("cite.basalt.diskQwen4", &[]),
    UiCode::new("cite.basalt.diskHy4", &[]),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Cifra cruda de la tabla (tal como la documenta la fuente, sin
    /// convertir a posición) para verificar la evidencia de cada fila.
    fn cell_bytes(family: &ModelFamily, kv: KvCache) -> Option<f64> {
        family.kv_cell_entry(kv).map(|entry| entry.bytes)
    }

    /// La tabla es COHERENTE: cada paquete apunta a una familia existente, no
    /// hay nombres de paquete duplicados (la coincidencia exacta sería
    /// ambigua) y cada familia documentada tiene al menos un paquete.
    #[test]
    fn la_tabla_de_paquetes_es_coherente_con_las_familias() {
        let mut stems: Vec<&str> = Vec::new();
        for pack in DOCUMENTED_PACKS {
            assert!(
                !stems.contains(&pack.file_stem),
                "nombre de paquete duplicado: {}",
                pack.file_stem
            );
            stems.push(pack.file_stem);
            assert!(
                family_by_id(pack.family).is_some(),
                "el paquete {} apunta a la familia inexistente {}",
                pack.file_stem,
                pack.family
            );
            assert!(!pack.source.is_empty(), "fuente vacía: {}", pack.file_stem);
        }
        for family in MODEL_FAMILIES {
            assert!(
                DOCUMENTED_PACKS.iter().any(|p| p.family == family.id),
                "la familia {} no tiene paquete documentado",
                family.id
            );
            assert!(!family.source.is_blank());
            assert!(!family.context_source.is_blank());
            assert!(
                family.max_context >= 8192,
                "{}: contexto máximo incongruente",
                family.id
            );
            // Una familia con lectura desde disco documenta su fuente.
            if family.reads_from_disk {
                assert!(
                    !family.disk_read_source.is_blank(),
                    "{}: lectura desde disco sin fuente",
                    family.id
                );
            }
            // kv_resident_min solo con kv-resident aplicable.
            if family.kv_resident_min.is_some() {
                assert!(
                    family.kv_resident_applies,
                    "{}: mínimo sin aplicabilidad",
                    family.id
                );
            }
            // CORRECCIÓN T1.6B (unidad): una cifra PorCell SOLO se puede
            // convertir a posición si la familia documenta sus capas de
            // atención (con fuente). Una familia por celda SIN capas
            // documentadas no puede usar sus cifras (modo prudente).
            for entry in family.kv_cell_bytes {
                match entry.unit {
                    KvBytesUnit::PerCell => assert!(
                        family.attention_layers.is_some()
                            && !family.attention_layers_source.is_empty(),
                        "{}: cifra por celda sin capas de atención documentadas",
                        family.id
                    ),
                    KvBytesUnit::PerPosition => {}
                }
                assert!(
                    !entry.documented_as.is_empty(),
                    "{}: cifra sin forma documentada",
                    family.id
                );
            }
            // El KV del borrador documentado indica su fuente y tipo.
            for draft in family.draft_kv {
                assert!(
                    !draft.source.is_empty() && !draft.documented_as.is_empty(),
                    "{}: KV del borrador sin fuente",
                    family.id
                );
            }
        }
    }

    /// El paquete de referencia de la tarea existe y reconoce su familia con
    /// coincidencia EXACTA; un parecido (casing distinto, sufijo) NO reconoce.
    #[test]
    fn el_reconocimiento_es_exacto_y_nunca_por_parecido() {
        let pack = recognize_pack("Qwen4-35B-A3B-NVFP4").expect("paquete documentado");
        assert_eq!(pack.family, "qwen4-35b-a3b");
        // Parelados: NO se reconocen (la coincidencia es exacta).
        assert!(recognize_pack("qwen4-35b-a3b-nvfp4").is_none());
        assert!(recognize_pack("Qwen4-35B-A3B-NVFP4-x").is_none());
        assert!(recognize_pack("Qwen4-35B-A3B").is_none());
        assert!(recognize_pack("").is_none());
        assert!(recognize_pack("modelo-cualquiera").is_none());
    }

    /// La familia de referencia propone el KV RECOMENDADO (int8, documentado)
    /// y tiene cifra por celda para él (1.056 bytes); el fp16 NO tiene cifra
    /// documentada (no se deriva de porcentajes).
    #[test]
    fn la_familia_qwen4_propone_el_kv_recomendado_con_su_cifra() {
        let family = family_by_id("qwen4-35b-a3b").expect("familia");
        assert_eq!(family.proposed_kv(), KvCache::Int8);
        assert_eq!(cell_bytes(family, KvCache::Int8), Some(1056.0));
        assert_eq!(
            cell_bytes(family, KvCache::Fp16),
            None,
            "fp16 sin cifra documentada"
        );
        assert_eq!(cell_bytes(family, KvCache::K8V4), Some(816.0));
        // La guía documenta hasta 1.048.576 y kv-resident mín. 20.480.
        assert_eq!(family.max_context, 1_048_576);
        assert_eq!(family.kv_resident_min, Some(20_480));
        assert!(family.ple_io && family.experts_in_ram && family.reads_from_disk);
    }

    /// CORRECCIÓN T1.6B (unidad celda ≠ posición): la cifra «1.056 bytes per
    /// cell» de Qwen4-35B-A3B es POR CELDA (una capa de atención × una
    /// posición); por posición = celda × 10 capas de atención documentadas =
    /// 10.560 B. La prueba FALLA si alguien vuelve a tratar celda como
    /// posición: (a) el por-posición deja de ser celda × capas, y (b) el
    /// cruce documentado con Qwen3.6-35B-A3B («int8 10.3 KiB per position»
    /// = 10.547,2 B, sobre SUS 10 capas de atención) se desvía > 5%: 1.056
    /// B (celda tratada como posición) se desvía ~90% de 10,3 KiB.
    #[test]
    fn la_unidad_por_celda_no_se_trata_como_por_posicion() {
        let qwen4 = family_by_id("qwen4-35b-a3b").expect("familia");
        let cell = cell_bytes(qwen4, KvCache::Int8).expect("cifra");
        assert_eq!(cell, 1056.0);
        assert_eq!(qwen4.attention_layers, Some(10), "capas documentadas");

        // Por posición = celda × capas de atención (10.560 B, NO 1.056).
        let per_token = qwen4.kv_bytes_per_token(KvCache::Int8).expect("cifra");
        assert_eq!(per_token, cell * 10.0);
        assert_eq!(per_token, 10_560.0);
        // Regresión directa: tratar la celda como posición daría 1.056 B por
        // token, que NO es lo calculado.
        assert_ne!(per_token, cell, "la celda NO es la posición");

        // Cruce documentado: Qwen3.6-35B-A3B (10 capas de atención, misma
        // anchura de KV: 2 KV heads de 256) documenta «10.3 KiB per
        // position». 10.560 B debe coincidir con 10,3 KiB (±5%).
        let qwen36 = family_by_id("qwen36-35b-a3b").expect("familia");
        let cross = cell_bytes(qwen36, KvCache::Int8).expect("cifra Qwen3.6");
        assert_eq!(cross, 10.3 * 1024.0, "10,3 KiB por posición documentados");
        let desviacion = (per_token - cross).abs() / cross;
        assert!(
            desviacion <= 0.05,
            "Qwen4 int8 por token ({per_token} B) debe coincidir (±5%) con \
             los 10,3 KiB documentados de Qwen3.6 ({cross} B): desviación {desviacion:.3}"
        );
        // Y la regresión: la cifra POR CELDA (1.056) desviada del cruce
        // supera el 5% — si alguien la tratara como posición, el cruce
        // fallaría (esta aserción lo deja por escrito).
        let desviacion_celda = (cell - cross).abs() / cross;
        assert!(
            desviacion_celda > 0.05,
            "1.056 B (celda) debe desviarse > 5% de 10,3 KiB: si no, la \
             prueba de regresión no discrimina"
        );
    }

    /// Flash-Next y Qwen4-35B-A3B comparten arquitectura (`qwen4exp`) pero son
    /// FILAS DISTINTAS: Flash-Next documenta 12 capas QSA (docs/models/index.md
    /// §Layers, experts: «48 (36 GDN, 12 QSA)») — NO se le prestan las 10 de
    /// Qwen4 por parecido de arquitectura. Su int8 por posición es
    /// 1.056 × 12 = 12.672 B.
    #[test]
    fn flash_next_usa_sus_capas_documentadas_no_las_de_qwen4() {
        let flash = family_by_id("qwen38-flash-next").expect("familia");
        assert_eq!(flash.attention_layers, Some(12));
        assert!(!flash.attention_layers_source.is_empty());
        let per_token = flash.kv_bytes_per_token(KvCache::Int8).expect("cifra");
        assert_eq!(per_token, 1056.0 * 12.0);
        assert_eq!(per_token, 12_672.0);
        // NO la cifra de Qwen4 (10 capas): parecidos de arquitectura no se
        // prestan cifras.
        assert_ne!(per_token, 10_560.0);
        // k8v4 también es por celda (816): por posición ×12. k8v5 NO existe
        // en el enum del perfil (experimental: solo se conserva la evidencia
        // en la tabla): se comprueba su entrada directa.
        assert_eq!(flash.kv_bytes_per_token(KvCache::K8V4), Some(816.0 * 12.0));
        let k8v5 = flash
            .kv_cell_bytes
            .iter()
            .find(|entry| entry.kv == "k8v5")
            .expect("entrada k8v5");
        assert_eq!(k8v5.unit, KvBytesUnit::PerCell);
        assert_eq!(k8v5.bytes, 928.0);
    }

    /// Una familia con cifras PorCell y SIN capas de atención documentadas NO
    /// puede convertirlas a posición: `kv_bytes_per_token` y
    /// `kv_total_bytes_per_token` dan `None` (el plan usa el modo prudente;
    /// nunca se adivinan capas). Con capas documentadas, la conversión es
    /// celda × capas.
    #[test]
    fn familia_por_celda_sin_capas_documentadas_no_da_cifra_por_posicion() {
        let mut familia = ModelFamily {
            id: "ficticia-prueba",
            model: "Ficticia",
            architecture: "ficticia",
            source: Cite::with("common.data.literal", &[("text", "prueba")]),
            default_kv: KvCache::Int8,
            recommended_kv: None,
            kv_cell_bytes: &[KvCellBytes {
                kv: "int8",
                unit: KvBytesUnit::PerCell,
                bytes: 1000.0,
                documented_as: "1.000 bytes per cell (ficticio)",
            }],
            attention_layers: None,
            attention_layers_source: "",
            draft_kv: &[],
            max_context: 8192,
            context_source: Cite::with("common.data.literal", &[("text", "prueba")]),
            kv_resident_applies: false,
            kv_resident_min: None,
            ple_io: false,
            experts_in_ram: false,
            reads_from_disk: false,
            disk_read_source: Cite::with("common.data.literal", &[("text", "")]),
            section_roles: &[],
        };
        // Sin capas documentadas: sin cifra por posición (aunque la tabla
        // tenga cifra por celda).
        assert_eq!(familia.kv_bytes_per_token(KvCache::Int8), None);
        assert_eq!(familia.kv_total_bytes_per_token(KvCache::Int8), None);
        // Con capas documentadas: celda × capas.
        familia.attention_layers = Some(3);
        familia.attention_layers_source = "prueba";
        assert_eq!(familia.kv_bytes_per_token(KvCache::Int8), Some(3000.0));
        // Una cifra PerPosition NO necesita capas (ya cubre todas).
        familia.kv_cell_bytes = &[KvCellBytes {
            kv: "int8",
            unit: KvBytesUnit::PerPosition,
            bytes: 2000.0,
            documented_as: "2.000 bytes per position (ficticio)",
        }];
        familia.attention_layers = None;
        assert_eq!(familia.kv_bytes_per_token(KvCache::Int8), Some(2000.0));
    }

    /// El KV del borrador se suma SOLO cuando la guía de la familia lo
    /// documenta para el tipo propuesto: Qwen4 int8 = 10.560 (objetivo, 10
    /// capas × 1.056) + 1.200 (borrador §Drafting) = 11.760 B por posición.
    /// Flash-Next NO documenta presupuesto del borrador. Inkling documenta la
    /// capa completa del drafter para fp16 (4 KiB) e int8 (2.06 KiB) pero NO
    /// para fp8/nvfp4 (sin cifra → no se suma).
    #[test]
    fn el_kv_del_borrador_se_suma_cuando_la_guia_lo_documenta() {
        let qwen4 = family_by_id("qwen4-35b-a3b").expect("familia");
        assert_eq!(qwen4.draft_bytes_per_token(KvCache::Int8), Some(1200.0));
        assert_eq!(qwen4.draft_bytes_per_token(KvCache::Fp16), None);
        assert_eq!(
            qwen4.kv_total_bytes_per_token(KvCache::Int8),
            Some(11_760.0)
        );
        // fp16 sin cifra objetivo: el total tampoco existe (modo prudente).
        assert_eq!(qwen4.kv_total_bytes_per_token(KvCache::Fp16), None);

        let flash = family_by_id("qwen38-flash-next").expect("familia");
        assert!(flash.draft_kv.is_empty());
        assert_eq!(
            flash.kv_total_bytes_per_token(KvCache::Int8),
            Some(12_672.0),
            "sin presupuesto de borrador documentado: solo el objetivo"
        );

        let inkling = family_by_id("inkling2").expect("familia");
        assert_eq!(
            inkling.kv_total_bytes_per_token(KvCache::Fp16),
            Some(32_768.0 + 4_096.0)
        );
        assert_eq!(
            inkling.kv_total_bytes_per_token(KvCache::Int8),
            Some(18_432.0 + 2_109.44)
        );
        assert_eq!(
            inkling.kv_total_bytes_per_token(KvCache::Fp8),
            Some(16_384.0),
            "fp8 sin cifra de borrador documentada: no se suma nada"
        );
    }

    /// Las cifras con unidad KiB se convierten de forma exacta y conservan la
    /// forma documentada (evidencia).
    #[test]
    fn las_cifras_kib_se_convierten_exactamente_y_conservan_su_forma() {
        let family = family_by_id("qwen38-27b").expect("familia");
        // 33 KiB = 33 × 1024 = 33.792 bytes.
        assert_eq!(cell_bytes(family, KvCache::Int8), Some(33792.0));
        let entry = family
            .kv_cell_bytes
            .iter()
            .find(|e| e.kv == "int8")
            .expect("int8");
        assert_eq!(entry.documented_as, "33 KiB per position");
        // DeepSeek: cifras enteras documentadas.
        let deepseek = family_by_id("deepseek41").expect("familia");
        assert_eq!(cell_bytes(deepseek, KvCache::Fp8), Some(920.0));
        assert_eq!(
            deepseek.proposed_kv(),
            KvCache::Fp8,
            "defecto documentado fp8"
        );
    }
}
