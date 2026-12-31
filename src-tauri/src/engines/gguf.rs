//! Cabecera de un archivo GGUF (T7, fase 2a): qué modelo es, cuánto contexto
//! admite y si tiene expertos.
//!
//! Solo lectura y acotada: lee los pares clave-valor del principio del
//! archivo y nunca los pesos. El archivo es un dato ajeno, así que cada
//! longitud que declara se comprueba antes de usarla.
//!
//! Formato: `docs/gguf.md` de ggml (versiones 2 y 3, little-endian).

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Tope de la cabecera. La mayor parte es la lista de palabras del modelo
/// (unos pocos MB).
const MAX_HEADER_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PAIRS: u64 = 65_536;
const MAX_KEY_BYTES: u64 = 64 * 1024;
/// Textos que sí se leen (nombre, arquitectura). Los demás se saltan.
const MAX_TEXT_BYTES: u64 = 4 * 1024;
/// Tope de partes de un modelo dividido.
const MAX_SHARDS: u32 = 1_000;
/// Tope de tensores que se miran para saber cuánto pesa cada capa.
const MAX_TENSORS: u64 = 65_536;

/// Lo que dice la cabecera. `None` = no lo dice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GgufInfo {
    pub architecture: String,
    pub name: Option<String>,
    /// Contexto con el que se entrenó.
    pub context_length: Option<u32>,
    /// Número de capas.
    pub block_count: Option<u32>,
    /// Número de expertos (`None` = modelo sin expertos).
    pub expert_count: Option<u32>,
    /// Lo que ocupa en el disco, con todas sus partes.
    pub size_bytes: u64,
    /// Formato de los pesos («Q4_K_M»), si la cabecera dice uno conocido.
    #[serde(skip)]
    pub quantization: Option<&'static str>,
    /// Trae su propia pieza para adelantar palabras (MTP), con sus pesos. En
    /// un modelo dividido no se sabe y se dice que no.
    #[serde(skip)]
    pub own_draft: bool,
    /// La misma pieza, en un archivo aparte que está junto al modelo (T12). La
    /// cabecera no la nombra: lo pone quien sabe cuál es ([`super::llama`]).
    #[serde(skip)]
    pub draft_file: Option<PathBuf>,
    /// Qué pesa cada parte. `None` = dividido en archivos, o no se entiende.
    #[serde(skip)]
    pub weights: Option<GgufWeights>,
    /// Bytes por token y capa de la conversación, a 16 bits, como si todas
    /// las capas la guardaran entera (cota superior, decisión 109).
    #[serde(skip)]
    pub conversation_bytes: Option<u64>,
}

/// Lo que pesa cada capa, según las posiciones de sus tensores.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GgufWeights {
    pub layers: Vec<LayerWeights>,
    /// La salida, que llama.cpp trata como una capa más.
    pub output: u64,
    /// La tabla de entrada: se queda siempre en la RAM.
    pub input: u64,
    /// ¿Están los pesos de la pieza que adelanta palabras?
    pub draft: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayerWeights {
    pub experts: u64,
    pub rest: u64,
}

/// Formatos de `general.file_type` (`include/llama.h` de la b13368).
fn quantization_name(file_type: u64) -> Option<&'static str> {
    Some(match file_type {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        36 => "TQ1_0",
        37 => "TQ2_0",
        38 => "MXFP4",
        39 => "NVFP4",
        40 => "Q1_0",
        41 => "Q2_0",
        42 => "F8_E4M3",
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GgufProblem {
    /// No se puede abrir o leer.
    Unreadable,
    /// No es un GGUF, o su cabecera está dañada.
    NotGguf,
    /// Es un complemento (visión, adaptador…), no un modelo que conversa.
    NotAModel,
    /// No es la primera parte de un modelo dividido.
    NotFirstShard,
    /// Falta alguna parte de un modelo dividido.
    MissingShard(String),
}

/// Lee la cabecera de `path`, y mide todas sus partes si está dividido.
pub fn read(path: &Path) -> Result<GgufInfo, GgufProblem> {
    let size_bytes = total_size(path)?;
    let file = File::open(path).map_err(|_| GgufProblem::Unreadable)?;
    // En un modelo dividido los tensores de las otras partes no están aquí.
    let whole = shard_of(path).is_none().then_some(size_bytes);
    let mut info = parse(BufReader::with_capacity(1024 * 1024, file), whole)?;
    info.size_bytes = size_bytes;
    Ok(info)
}

/// Partes de un modelo dividido: `…-00001-of-00004.gguf`.
fn shard_of(path: &Path) -> Option<(String, u32, u32)> {
    let stem = path.file_name()?.to_str()?.strip_suffix(".gguf")?;
    let (rest, total) = stem.rsplit_once("-of-")?;
    let (base, index) = rest.rsplit_once('-')?;
    let number = |text: &str| {
        (text.len() == 5 && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    Some((base.to_string(), number(index)?, number(total)?))
}

fn total_size(path: &Path) -> Result<u64, GgufProblem> {
    let size = |path: &Path| {
        std::fs::metadata(path)
            .ok()
            .filter(|metadata| metadata.is_file())
            .map(|metadata| metadata.len())
    };
    let Some((base, index, total)) = shard_of(path) else {
        return size(path).ok_or(GgufProblem::Unreadable);
    };
    if index != 1 {
        return Err(GgufProblem::NotFirstShard);
    }
    if total > MAX_SHARDS {
        return Err(GgufProblem::NotGguf);
    }
    let mut sum = 0u64;
    for part in 1..=total {
        let name = format!("{base}-{part:05}-of-{total:05}.gguf");
        let shard: PathBuf = path.with_file_name(&name);
        sum = sum.saturating_add(size(&shard).ok_or(GgufProblem::MissingShard(name))?);
    }
    Ok(sum)
}

/// Un valor que interesa; el resto se salta.
enum Value {
    Number(u64),
    Text(String),
    Other,
}

struct Header<R> {
    reader: R,
    /// Bytes que quedan del tope de la cabecera.
    left: u64,
}

impl<R: Read + Seek> Header<R> {
    fn spend(&mut self, bytes: u64) -> Result<(), GgufProblem> {
        self.left = self.left.checked_sub(bytes).ok_or(GgufProblem::NotGguf)?;
        Ok(())
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], GgufProblem> {
        self.spend(N as u64)?;
        let mut buffer = [0u8; N];
        self.reader
            .read_exact(&mut buffer)
            .map_err(|_| GgufProblem::NotGguf)?;
        Ok(buffer)
    }

    fn u32(&mut self) -> Result<u32, GgufProblem> {
        Ok(u32::from_le_bytes(self.bytes()?))
    }

    fn u64(&mut self) -> Result<u64, GgufProblem> {
        Ok(u64::from_le_bytes(self.bytes()?))
    }

    fn skip(&mut self, bytes: u64) -> Result<(), GgufProblem> {
        self.spend(bytes)?;
        // `spend` acota `bytes` al tope de la cabecera: cabe en un i64.
        let step = i64::try_from(bytes).map_err(|_| GgufProblem::NotGguf)?;
        self.reader
            .seek(SeekFrom::Current(step))
            .map(|_| ())
            .map_err(|_| GgufProblem::Unreadable)
    }

    /// Texto de hasta `max` bytes; uno más largo se salta (`None`).
    fn text(&mut self, max: u64) -> Result<Option<String>, GgufProblem> {
        let length = self.u64()?;
        if length > max {
            self.skip(length)?;
            return Ok(None);
        }
        self.spend(length)?;
        let mut buffer = vec![0u8; length as usize];
        self.reader
            .read_exact(&mut buffer)
            .map_err(|_| GgufProblem::NotGguf)?;
        Ok(String::from_utf8(buffer).ok())
    }

    fn value(&mut self, kind: u32) -> Result<Value, GgufProblem> {
        Ok(match kind {
            0 | 1 | 7 => {
                self.skip(1)?;
                Value::Other
            }
            2 => Value::Number(u16::from_le_bytes(self.bytes()?).into()),
            4 => Value::Number(self.u32()?.into()),
            5 => i32::from_le_bytes(self.bytes()?)
                .try_into()
                .map_or(Value::Other, Value::Number),
            10 => Value::Number(self.u64()?),
            3 | 6 | 11 | 12 => {
                self.skip(fixed_size(kind).ok_or(GgufProblem::NotGguf)?)?;
                Value::Other
            }
            8 => self.text(MAX_TEXT_BYTES)?.map_or(Value::Other, Value::Text),
            9 => {
                self.array()?;
                Value::Other
            }
            _ => return Err(GgufProblem::NotGguf),
        })
    }

    fn array(&mut self) -> Result<(), GgufProblem> {
        let kind = self.u32()?;
        let length = self.u64()?;
        if let Some(size) = fixed_size(kind) {
            return self.skip(length.checked_mul(size).ok_or(GgufProblem::NotGguf)?);
        }
        // Lista de textos. Las listas dentro de listas no se usan.
        if kind != 8 {
            return Err(GgufProblem::NotGguf);
        }
        for _ in 0..length {
            let bytes = self.u64()?;
            self.skip_buffered(bytes)?;
        }
        Ok(())
    }

    /// Salto corto sin vaciar el búfer: la lista de palabras son cientos de
    /// miles de textos de pocos bytes.
    fn skip_buffered(&mut self, bytes: u64) -> Result<(), GgufProblem> {
        self.spend(bytes)?;
        let copied = std::io::copy(&mut (&mut self.reader).take(bytes), &mut std::io::sink())
            .map_err(|_| GgufProblem::Unreadable)?;
        if copied == bytes {
            Ok(())
        } else {
            Err(GgufProblem::NotGguf)
        }
    }
}

/// ¿Es el tensor de los expertos de una capa? Los mismos nombres que busca
/// llama.cpp con `--cpu-moe` (`LLM_FFN_EXPS_REGEX`).
fn is_experts(name: &str) -> bool {
    ["up", "down", "gate", "gate_up"].iter().any(|part| {
        ["exps", "chexps"]
            .iter()
            .any(|kind| name.contains(&format!(".ffn_{part}_{kind}")))
    })
}

/// Lee la lista de tensores (nombre y posición, nunca los pesos). El tamaño
/// de cada uno es la distancia hasta el siguiente.
fn weights<R: Read + Seek>(
    header: &mut Header<R>,
    tensors: u64,
    file_bytes: u64,
) -> Result<GgufWeights, GgufProblem> {
    if tensors == 0 || tensors > MAX_TENSORS {
        return Err(GgufProblem::NotGguf);
    }
    let mut found: Vec<(u64, String)> = Vec::new();
    for _ in 0..tensors {
        let name = header.text(MAX_KEY_BYTES)?.ok_or(GgufProblem::NotGguf)?;
        let dimensions = u64::from(header.u32()?);
        // Las dimensiones y el tipo.
        header.skip(dimensions.saturating_mul(8).saturating_add(4))?;
        found.push((header.u64()?, name));
    }
    let data_bytes = file_bytes
        .checked_sub(MAX_HEADER_BYTES - header.left)
        .ok_or(GgufProblem::NotGguf)?;
    found.sort_unstable();
    let ends: Vec<u64> = found
        .iter()
        .skip(1)
        .map(|(offset, _)| *offset)
        .chain([data_bytes])
        .collect();
    let mut out = GgufWeights {
        draft: found.iter().any(|(_, name)| name.contains(".nextn.")),
        ..GgufWeights::default()
    };
    for ((start, name), end) in found.iter().zip(ends) {
        let bytes = end.checked_sub(*start).ok_or(GgufProblem::NotGguf)?;
        let layer = name
            .strip_prefix("blk.")
            .and_then(|rest| rest.split_once('.'))
            .and_then(|(number, _)| number.parse::<usize>().ok());
        match layer {
            Some(layer) if layer as u64 >= MAX_TENSORS => return Err(GgufProblem::NotGguf),
            Some(layer) => {
                if out.layers.len() <= layer {
                    out.layers.resize(layer + 1, LayerWeights::default());
                }
                let weights = &mut out.layers[layer];
                if is_experts(name) {
                    weights.experts += bytes;
                } else {
                    weights.rest += bytes;
                }
            }
            None if name.starts_with("token_embd") => out.input += bytes,
            None => out.output += bytes,
        }
    }
    Ok(out)
}

/// Bytes de un valor de tamaño fijo.
fn fixed_size(kind: u32) -> Option<u64> {
    match kind {
        0 | 1 | 7 => Some(1),
        2 | 3 => Some(2),
        4..=6 => Some(4),
        10..=12 => Some(8),
        _ => None,
    }
}

/// `file_bytes`: lo que mide el archivo, si es el modelo entero.
fn parse(reader: impl Read + Seek, file_bytes: Option<u64>) -> Result<GgufInfo, GgufProblem> {
    let mut header = Header {
        reader,
        left: MAX_HEADER_BYTES,
    };
    if &header.bytes::<4>()? != b"GGUF" || !(2..=3).contains(&header.u32()?) {
        return Err(GgufProblem::NotGguf);
    }
    let tensors = header.u64()?;
    let pairs = header.u64()?;
    if pairs > MAX_PAIRS {
        return Err(GgufProblem::NotGguf);
    }
    let mut architecture = None;
    let mut name = None;
    let mut kind = None;
    let mut file_type = None;
    // Las cifras van con la arquitectura delante (`qwen3moe.expert_count`),
    // que puede no haberse leído aún.
    let mut numbers: Vec<(String, u64)> = Vec::new();
    for _ in 0..pairs {
        let key = header.text(MAX_KEY_BYTES)?.ok_or(GgufProblem::NotGguf)?;
        let value_kind = header.u32()?;
        match (key.as_str(), header.value(value_kind)?) {
            ("general.architecture", Value::Text(text)) => architecture = Some(text),
            ("general.name", Value::Text(text)) => name = Some(text),
            ("general.type", Value::Text(text)) => kind = Some(text),
            ("general.file_type", Value::Number(number)) => file_type = Some(number),
            (_, Value::Number(number)) => {
                if [
                    ".context_length",
                    ".block_count",
                    ".expert_count",
                    ".embedding_length",
                    ".attention.head_count",
                    ".attention.head_count_kv",
                    ".attention.key_length",
                    ".attention.value_length",
                    ".nextn_predict_layers",
                ]
                .iter()
                .any(|suffix| key.ends_with(suffix))
                {
                    numbers.push((key, number));
                }
            }
            _ => {}
        }
    }
    let architecture = architecture.ok_or(GgufProblem::NotGguf)?;
    // El que adelanta palabras a Gemma 4 dice ser un modelo (`general.type`), y no lo es (T12).
    let complement = architecture == "clip" || architecture.ends_with("-assistant");
    if kind.is_some_and(|kind| kind != "model") || complement {
        return Err(GgufProblem::NotAModel);
    }
    let number = |field: &str| {
        let wanted = format!("{architecture}.{field}");
        numbers
            .iter()
            .find(|(key, _)| *key == wanted)
            .and_then(|(_, number)| u32::try_from(*number).ok())
            .filter(|number| *number > 0)
    };
    let heads = number("attention.head_count");
    let head_size =
        |field: &str| number(field).or_else(|| number("embedding_length")?.checked_div(heads?));
    let conversation_bytes = (|| {
        let kv_heads = u64::from(number("attention.head_count_kv").or(heads)?);
        let sizes = u64::from(head_size("attention.key_length")?)
            + u64::from(head_size("attention.value_length")?);
        // Dos bytes por número.
        kv_heads.checked_mul(sizes)?.checked_mul(2)
    })();
    // Es información de más: si no se entiende, el modelo sirve igual.
    let weights = file_bytes.and_then(|bytes| weights(&mut header, tensors, bytes).ok());
    Ok(GgufInfo {
        quantization: file_type.and_then(quantization_name),
        // Hay archivos que declaran la pieza y no la llevan.
        own_draft: number("nextn_predict_layers").is_some()
            && weights.as_ref().is_some_and(|weights| weights.draft),
        draft_file: None,
        weights,
        conversation_bytes,
        context_length: number("context_length"),
        block_count: number("block_count"),
        expert_count: number("expert_count"),
        name: name.filter(|name| !name.trim().is_empty()),
        architecture,
        size_bytes: 0,
    })
}

/// GGUF mínimos para las pruebas de este módulo y de quien lo usa.
#[cfg(test)]
pub(crate) mod fixture {
    fn text(out: &mut Vec<u8>, value: &str) {
        out.extend((value.len() as u64).to_le_bytes());
        out.extend(value.as_bytes());
    }

    pub enum Pair<'a> {
        Text(&'a str, &'a str),
        Number(&'a str, u32),
        Words(&'a str, &'a [&'a str]),
        Floats(&'a str, usize),
    }

    pub fn gguf(pairs: &[Pair<'_>]) -> Vec<u8> {
        gguf_with(pairs, &[])
    }

    /// Con sus tensores (nombre y lo que mide), en ese orden en el archivo.
    /// Los pesos no se escriben: quien lo use dice cuánto mediría.
    pub fn gguf_with(pairs: &[Pair<'_>], tensors: &[(&str, u64)]) -> Vec<u8> {
        let mut out = b"GGUF".to_vec();
        out.extend(3u32.to_le_bytes());
        out.extend((tensors.len() as u64).to_le_bytes());
        out.extend((pairs.len() as u64).to_le_bytes());
        for pair in pairs {
            match pair {
                Pair::Text(key, value) => {
                    text(&mut out, key);
                    out.extend(8u32.to_le_bytes());
                    text(&mut out, value);
                }
                Pair::Number(key, value) => {
                    text(&mut out, key);
                    out.extend(4u32.to_le_bytes());
                    out.extend(value.to_le_bytes());
                }
                Pair::Words(key, words) => {
                    text(&mut out, key);
                    out.extend(9u32.to_le_bytes());
                    out.extend(8u32.to_le_bytes());
                    out.extend((words.len() as u64).to_le_bytes());
                    for word in *words {
                        text(&mut out, word);
                    }
                }
                Pair::Floats(key, count) => {
                    text(&mut out, key);
                    out.extend(9u32.to_le_bytes());
                    out.extend(6u32.to_le_bytes());
                    out.extend((*count as u64).to_le_bytes());
                    out.extend(std::iter::repeat_n(0u8, count * 4));
                }
            }
        }
        let mut offset = 0u64;
        for (name, bytes) in tensors {
            text(&mut out, name);
            out.extend(2u32.to_le_bytes());
            out.extend([1u64, 1].iter().flat_map(|size| size.to_le_bytes()));
            out.extend(0u32.to_le_bytes());
            out.extend(offset.to_le_bytes());
            offset += bytes;
        }
        out
    }

    /// Un modelo con o sin expertos.
    pub fn model(experts: bool) -> Vec<u8> {
        let mut pairs = vec![
            Pair::Words("tokenizer.ggml.tokens", &["<s>", "hola", ""]),
            Pair::Floats("tokenizer.ggml.scores", 3),
            Pair::Text("general.architecture", "qwen3moe"),
            Pair::Text("general.name", "Modelo de prueba"),
            Pair::Number("qwen3moe.context_length", 40_960),
            Pair::Number("qwen3moe.block_count", 48),
        ];
        if experts {
            pairs.push(Pair::Number("qwen3moe.expert_count", 128));
        }
        gguf(&pairs)
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{Pair, gguf, gguf_with, model};
    use super::*;
    use std::io::Cursor;

    fn parse_bytes(bytes: Vec<u8>) -> Result<GgufInfo, GgufProblem> {
        let length = bytes.len() as u64;
        parse(Cursor::new(bytes), Some(length))
    }

    #[test]
    fn dice_cuanto_pesa_cada_capa_y_sus_expertos() {
        let pairs = [
            Pair::Text("general.architecture", "gpt-oss"),
            Pair::Number("general.file_type", 38),
            Pair::Number("gpt-oss.block_count", 2),
            Pair::Number("gpt-oss.embedding_length", 2_880),
            Pair::Number("gpt-oss.attention.head_count", 64),
            Pair::Number("gpt-oss.attention.head_count_kv", 8),
            Pair::Number("gpt-oss.attention.key_length", 64),
        ];
        // Fuera de orden, como puede venir en el archivo.
        let tensors = [
            ("output.weight", 700),
            ("blk.1.ffn_gate_exps.weight", 5_000),
            ("token_embd.weight", 900),
            ("blk.0.attn_q.weight", 100),
            ("blk.0.ffn_down_exps.weight", 4_000),
            ("blk.0.ffn_norm.weight", 10),
        ];
        let bytes = gguf_with(&pairs, &tensors);
        let whole = bytes.len() as u64 + tensors.iter().map(|(_, size)| size).sum::<u64>();
        let info = parse(Cursor::new(bytes.clone()), Some(whole)).expect("válido");
        assert_eq!(info.quantization, Some("MXFP4"));
        // 8 cabezas × (64 de clave + 2880/64 de valor) × 2 bytes.
        assert_eq!(info.conversation_bytes, Some(8 * (64 + 45) * 2));
        let weights = info.weights.expect("capas");
        assert_eq!((weights.output, weights.input), (700, 900));
        let layer = |experts, rest| LayerWeights { experts, rest };
        assert_eq!(weights.layers, [layer(4_000, 110), layer(5_000, 0)]);
        // Una parte de un modelo dividido, o una lista cortada: no se sabe,
        // pero el modelo sirve igual.
        assert_eq!(
            parse(Cursor::new(bytes.clone()), None).unwrap().weights,
            None
        );
        let cut = bytes[..bytes.len() - 4].to_vec();
        assert_eq!(parse_bytes(cut).expect("cabecera entera").weights, None);
    }

    #[test]
    fn dice_si_el_modelo_trae_la_pieza_que_adelanta_palabras() {
        let declared = [
            Pair::Text("general.architecture", "qwen35"),
            Pair::Number("qwen35.nextn_predict_layers", 1),
        ];
        let head = ("blk.1.nextn.eh_proj.weight", 0);
        let has = |pairs: &[Pair<'_>], tensors: &[(&str, u64)]| {
            parse_bytes(gguf_with(pairs, tensors))
                .expect("válido")
                .own_draft
        };
        assert!(has(&declared, &[("blk.0.attn_q.weight", 0), head]));
        // La declara, pero sus pesos no están; o están y no la declara.
        assert!(!has(&declared, &[("blk.0.attn_q.weight", 0)]));
        assert!(!has(&declared[..1], &[head]));
        // Una parte de un modelo dividido: no se sabe.
        let bytes = gguf_with(&declared, &[head]);
        assert!(!parse(Cursor::new(bytes), None).expect("válido").own_draft);
    }

    #[test]
    fn lee_lo_que_hace_falta_aunque_la_arquitectura_venga_despues() {
        let info = parse_bytes(model(true)).expect("GGUF válido");
        assert_eq!(info.architecture, "qwen3moe");
        assert_eq!(info.name.as_deref(), Some("Modelo de prueba"));
        assert_eq!(info.context_length, Some(40_960));
        assert_eq!(info.block_count, Some(48));
        assert_eq!(info.expert_count, Some(128));
        assert_eq!(parse_bytes(model(false)).unwrap().expert_count, None);
    }

    #[test]
    fn un_archivo_que_no_es_gguf_o_esta_cortado_se_rechaza() {
        assert_eq!(
            parse_bytes(b"PK\x03\x04".to_vec()),
            Err(GgufProblem::NotGguf)
        );
        assert_eq!(parse_bytes(Vec::new()), Err(GgufProblem::NotGguf));
        let whole = model(true);
        for cut in [8, 30, whole.len() / 2, whole.len() - 1] {
            assert_eq!(
                parse_bytes(whole[..cut].to_vec()),
                Err(GgufProblem::NotGguf),
                "cortado en {cut}"
            );
        }
    }

    #[test]
    fn las_longitudes_disparatadas_no_reservan_memoria_ni_bloquean() {
        // Un texto y una lista que dicen medir casi 2^64.
        for kind in [8u32, 9] {
            let mut bytes = b"GGUF".to_vec();
            bytes.extend(3u32.to_le_bytes());
            bytes.extend(0u64.to_le_bytes());
            bytes.extend(1u64.to_le_bytes());
            bytes.extend(1u64.to_le_bytes());
            bytes.extend(b"k");
            bytes.extend(kind.to_le_bytes());
            if kind == 9 {
                bytes.extend(6u32.to_le_bytes());
            }
            bytes.extend(u64::MAX.to_le_bytes());
            assert_eq!(parse_bytes(bytes), Err(GgufProblem::NotGguf), "tipo {kind}");
        }
    }

    #[test]
    fn un_complemento_no_es_un_modelo() {
        let vision = gguf(&[
            Pair::Text("general.architecture", "clip"),
            Pair::Text("general.type", "mmproj"),
        ]);
        assert_eq!(parse_bytes(vision), Err(GgufProblem::NotAModel));
        let adapter = gguf(&[
            Pair::Text("general.architecture", "llama"),
            Pair::Text("general.type", "adapter"),
        ]);
        assert_eq!(parse_bytes(adapter), Err(GgufProblem::NotAModel));
        // El acelerador de Gemma 4, que va en un archivo suelto (T12).
        let assistant = gguf(&[
            Pair::Text("general.architecture", "gemma4-assistant"),
            Pair::Text("general.type", "model"),
        ]);
        assert_eq!(parse_bytes(assistant), Err(GgufProblem::NotAModel));
    }

    #[test]
    fn un_modelo_dividido_suma_sus_partes_y_dice_cual_falta() {
        let dir = std::env::temp_dir().join(format!("forjal-gguf-{:x}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("m-00001-of-00002.gguf");
        let second = dir.join("m-00002-of-00002.gguf");
        let bytes = model(true);
        std::fs::write(&first, &bytes).unwrap();
        assert_eq!(
            read(&first),
            Err(GgufProblem::MissingShard("m-00002-of-00002.gguf".into()))
        );
        std::fs::write(&second, b"1234").unwrap();
        assert_eq!(read(&first).unwrap().size_bytes, bytes.len() as u64 + 4);
        assert_eq!(read(&second), Err(GgufProblem::NotFirstShard));
        assert_eq!(read(&dir.join("no.gguf")), Err(GgufProblem::Unreadable));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
