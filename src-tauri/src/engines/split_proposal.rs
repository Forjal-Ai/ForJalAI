//! «Reparto propuesto» de un perfil de llama.cpp (T7, fase 3b; decisión 112).
//!
//! # De dónde salen las cifras
//! Las calcula el propio motor: junto a `llama-server.exe` viene
//! `llama-fit-params.exe`, que hace la misma cuenta que el reparto automático
//! con la memoria libre de ese momento, sin cargar los pesos
//! (`tools/fit-params/README.md` y `common/fit.cpp` de la b13368). ForJalAI solo
//! le pasa los ajustes del perfil y lee dos respuestas:
//! - sin más: los argumentos del reparto que cabe (`-c … -ngl … -ot "…"`);
//! - con `--fit-print on`: los MiB de pesos, conversación y trabajo en cada
//!   tarjeta y en la RAM.
//!
//! La memoria libre la lee ForJalAI en ese mismo momento.
//!
//! # Qué se propone
//! El reparto automático dejando libre en la tarjeta
//! [`Backend::proposed_reserve_mib`] en vez de los 1024 del motor. No se proponen cifras fijas de capas: el automático
//! reparte hasta partes de una capa y se rehace en cada arranque, así que unas
//! cifras fijas como mucho lo igualan. Si el usuario eligió cuánta memoria
//! dejar libre, se respeta.
//!
//! Solo se propone si saca peso de la RAM. No dice a qué velocidad irá: eso se
//! mide ([`super::speed_test`]). Nada se guarda aquí.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::State;

use super::gguf::GgufInfo;
use super::llama::{self, Backend};
use super::speed_test::{SpeedTestStatusDto, SpeedTests};
use super::system_facts::SystemFacts;
use super::tuning::{self, Tuning};
use crate::processes::diagnostics::card_not_responding;
use crate::processes::ipc::{SupervisorCommandError, run_blocking};
use crate::processes::supervisor::{Supervisor, SupervisorState};
use crate::processes::{SpawnOptions, TaskRequest, run_task_process};
use crate::system::cache::SystemFactsCache;
use crate::ui_text::UiText;
#[cfg(test)]
use crate::ui_text::{ParamKind, UiCode};

const TOOL: &str = "llama-fit-params.exe";
const MIB: u64 = 1 << 20;
/// Lo que tiene que salir de la RAM para proponer un cambio. Criterio propio:
/// la herramienta redondea a 1 MiB cada parte.
const MIN_MOVED_BYTES: u64 = 64 * MIB;
/// En este equipo tarda unos 3 segundos.
const TOOL_TIMEOUT: Duration = Duration::from_secs(60);

/// Lo que ocupa el modelo en un sitio, y si cabe en lo que hay libre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceDto {
    pub weights_bytes: u64,
    pub conversation_bytes: u64,
    /// Memoria de trabajo del motor.
    pub working_bytes: u64,
    /// Lo que quedaría libre.
    pub left_bytes: u64,
    /// Lo que no cabe.
    pub missing_bytes: u64,
}

impl PlaceDto {
    fn total(&self) -> u64 {
        self.weights_bytes + self.conversation_bytes + self.working_bytes
    }

    fn within(mut self, free: u64) -> Self {
        self.left_bytes = free.saturating_sub(self.total());
        self.missing_bytes = self.total().saturating_sub(free);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitDto {
    /// `None` = no se sabe con cuánto contexto arrancará.
    pub context_tokens: Option<u32>,
    /// Todas las tarjetas juntas.
    pub card: PlaceDto,
    pub ram: PlaceDto,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedDto {
    /// Los ajustes del perfil con el reparto propuesto.
    pub tuning: Tuning,
    pub reserve_mib: u64,
    pub split: SplitDto,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitProposalDto {
    /// Libre al hacer la cuenta.
    pub free_card_bytes: u64,
    pub free_ram_bytes: u64,
    /// Lo que se lee del disco al arrancar: el modelo entero.
    pub read_at_start_bytes: u64,
    /// El reparto con los ajustes que hay puestos.
    pub now: SplitDto,
    /// `None` = no hay nada mejor que proponer.
    pub proposed: Option<ProposedDto>,
}

fn failed(code: &str, message: UiText) -> SupervisorCommandError {
    SupervisorCommandError::new(code, message, Vec::new())
}

/// La herramienta: argumentos → lo que escribe. `Ok(None)` = dice que no puede
/// repartirlo así.
type Tool<'a> = &'a dyn Fn(Vec<String>) -> Result<Option<String>, SupervisorCommandError>;

/// Reparto que da la herramienta, en argumentos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Fitted {
    context_tokens: Option<u32>,
    args: Vec<String>,
}

/// `-c 32768 -ngl 25 -ot "blk\.19\.…=CPU,…"`. Cualquier otra cosa no se
/// entiende.
fn parse_fitted(output: &str) -> Option<Fitted> {
    let line = output
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())?;
    let mut words = line.split_whitespace();
    let mut fitted = Fitted::default();
    while let Some(flag) = words.next() {
        let value = words.next()?.trim_matches('"');
        match flag {
            "-c" => fitted.context_tokens = Some(value.parse().ok()?),
            "-ngl" => {
                value.parse::<i32>().ok()?;
            }
            "-ts" | "-ot" => {}
            _ => return None,
        }
        fitted.args.extend([flag.to_string(), value.to_string()]);
    }
    fitted.context_tokens?;
    Some(fitted)
}

/// Una línea por tarjeta y la de la RAM al final: nombre, pesos, conversación
/// y trabajo, en MiB.
fn parse_places(output: &str) -> Option<(PlaceDto, PlaceDto)> {
    let mut places = Vec::new();
    for line in output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let mut parts = line.rsplitn(4, char::is_whitespace);
        let mut amount = || parts.next()?.parse::<u64>().ok()?.checked_mul(MIB);
        let (working_bytes, conversation_bytes, weights_bytes) = (amount()?, amount()?, amount()?);
        let place = PlaceDto {
            weights_bytes,
            conversation_bytes,
            working_bytes,
            ..PlaceDto::default()
        };
        places.push((parts.next()?.trim(), place));
    }
    let (name, ram) = places.pop()?;
    if name != "Host" || places.is_empty() {
        return None;
    }
    let card = places
        .iter()
        .fold(PlaceDto::default(), |sum, (_, place)| PlaceDto {
            weights_bytes: sum.weights_bytes + place.weights_bytes,
            conversation_bytes: sum.conversation_bytes + place.conversation_bytes,
            working_bytes: sum.working_bytes + place.working_bytes,
            ..sum
        });
    Some((card, ram))
}

/// Quita de unos argumentos los que la herramienta ya da resueltos.
fn without_split(args: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cpu-moe" => {}
            "--ctx-size" | "--gpu-layers" | "--n-cpu-moe" => {
                args.next();
            }
            _ => kept.push(arg.clone()),
        }
    }
    kept
}

/// Con qué se cuenta: el motor, y el equipo en este momento.
#[derive(Clone, Copy)]
struct Machine<'a> {
    backend: Backend,
    /// El motor lo instaló ForJalAI, que al arrancarlo lo prepara para la tarjeta.
    own: bool,
    facts: &'a SystemFacts,
}

/// Cómo quedaría repartido el modelo con unos ajustes.
fn split(
    model: &GgufInfo,
    model_path: &str,
    tuning: &Tuning,
    machine: Machine<'_>,
    tool: Tool<'_>,
) -> Result<SplitDto, SupervisorCommandError> {
    let free = free_memory(machine)?;
    let unreadable = || {
        failed(
            "splitTool",
            UiText::new("splitProposal.error.toolUnreadable"),
        )
    };
    let base = vec![
        "--offline".to_string(),
        "--model".to_string(),
        model_path.to_string(),
    ];
    let mut wanted = tuning::llama_memory_args(model, tuning);
    if machine.own {
        machine.backend.adapt(&mut wanted, tuning, machine.facts);
    }
    // Si no lo puede ajustar (capas elegidas a mano que no caben), el motor
    // arranca con lo pedido: se cuenta eso.
    let (context_tokens, settled) = match tool([base.clone(), wanted.clone()].concat())? {
        Some(output) => {
            let fitted = parse_fitted(&output).ok_or_else(unreadable)?;
            let args = [without_split(&wanted), fitted.args].concat();
            (fitted.context_tokens, args)
        }
        None => (tuning::llama_context(tuning), wanted),
    };
    let print = ["--fit-print", "on"].map(str::to_string).to_vec();
    let output = tool([base, settled, print].concat())?.ok_or_else(unreadable)?;
    let (card, ram) = parse_places(&output).ok_or_else(unreadable)?;
    Ok(SplitDto {
        context_tokens,
        card: card.within(free.0),
        ram: ram.within(free.1),
    })
}

/// ¿Saca `next` peso de la RAM, o arregla un reparto que no cabe en la
/// tarjeta?
fn improves(now: &SplitDto, next: &SplitDto) -> bool {
    let in_ram = |split: &SplitDto| split.ram.weights_bytes + split.ram.conversation_bytes;
    next.card.missing_bytes == 0
        && (now.card.missing_bytes > 0 || in_ram(now) >= in_ram(next) + MIN_MOVED_BYTES)
}

/// Memoria libre en la tarjeta y en la RAM.
fn free_memory(
    Machine { backend, facts, .. }: Machine<'_>,
) -> Result<(u64, u64), SupervisorCommandError> {
    // Con un motor que no usa ninguna, todo va a la RAM: no hay nada que repartir.
    if backend.sum_cards(facts, |_| Some(0)).is_none() {
        return Err(failed(
            "splitCard",
            UiText::new("splitProposal.error.noCard"),
        ));
    }
    match (backend.free_memory(facts), facts.ram_available_bytes) {
        (Some(card), Some(ram)) => Ok((card, ram)),
        _ => Err(failed(
            "splitMemory",
            UiText::new("splitProposal.error.memoryUnknown"),
        )),
    }
}

/// La cuenta entera. `facts` tiene que ser de ahora mismo.
fn propose(
    model: &GgufInfo,
    model_path: &str,
    tuning: &Tuning,
    machine: Machine<'_>,
    tool: Tool<'_>,
) -> Result<SplitProposalDto, SupervisorCommandError> {
    let (free_card, free_ram) = free_memory(machine)?;
    let now = split(model, model_path, tuning, machine, tool)?;
    let reserve_mib = machine.backend.proposed_reserve_mib();
    let candidate = tuning::llama_proposed(tuning, reserve_mib);
    let proposed = if candidate == *tuning {
        None
    } else {
        let next = split(model, model_path, &candidate, machine, tool)?;
        let wanted = tuning::llama_reserve(&candidate).unwrap_or(u64::from(reserve_mib));
        improves(&now, &next).then(|| ProposedDto {
            reserve_mib: machine.backend.kept_mib(Some(wanted), machine.own),
            tuning: candidate,
            split: next,
        })
    };
    Ok(SplitProposalDto {
        free_card_bytes: free_card,
        free_ram_bytes: free_ram,
        read_at_start_bytes: model.size_bytes,
        now,
        proposed,
    })
}

/// Contextos que se prueban para programar, de mayor a menor. Más de 32.768 no
/// hace falta: buscar en un proyecto de 668 archivos ocupó 13.765 (medido con
/// gpt-oss 20B el 2026-12-23).
const CONTEXTS: [u32; 3] = [32_768, 24_576, 16_384];
/// Lo que se admite pasar a la RAM a cambio de más contexto: más capas en ella
/// escriben más despacio. Criterio propio.
const MAX_MOVED_BYTES: u64 = 1024 * MIB;

/// Más contexto para un perfil (T8, fase 2c).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextProposalDto {
    pub now: SplitDto,
    /// `None` = no cabe más.
    pub proposed: Option<LargerContextDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LargerContextDto {
    /// Los ajustes del perfil con ese contexto.
    pub tuning: Tuning,
    pub context_tokens: u32,
    /// Para que quepa, la conversación pasa a guardarse en 8 bits.
    pub eight_bits: bool,
    pub split: SplitDto,
}

/// El mayor contexto que cabe, con la misma cuenta que [`propose`]. Primero con
/// la precisión que ya tiene; si así no cabe, en 8 bits.
fn propose_context(
    model: &GgufInfo,
    model_path: &str,
    tuning: &Tuning,
    machine: Machine<'_>,
    tool: Tool<'_>,
) -> Result<ContextProposalDto, SupervisorCommandError> {
    let now = split(model, model_path, tuning, machine, tool)?;
    let current = now.context_tokens.or(tuning::llama_context(tuning));
    let longest = model.context_length.unwrap_or(u32::MAX);
    let ram = |split: &SplitDto| split.ram.total();
    for tokens in CONTEXTS {
        if tokens > longest || current.is_some_and(|current| tokens <= current) {
            continue;
        }
        for eight_bits in [false, true] {
            if eight_bits && !tuning::llama_full_precision(tuning) {
                continue;
            }
            let candidate = tuning::llama_with_context(tuning, tokens, eight_bits);
            let next = split(model, model_path, &candidate, machine, tool)?;
            let fits = next.context_tokens == Some(tokens)
                && next.card.missing_bytes == 0
                && next.ram.missing_bytes == 0
                && ram(&next) <= ram(&now) + MAX_MOVED_BYTES;
            if fits {
                return Ok(ContextProposalDto {
                    now,
                    proposed: Some(LargerContextDto {
                        tuning: candidate,
                        context_tokens: tokens,
                        eight_bits,
                        split: next,
                    }),
                });
            }
        }
    }
    Ok(ContextProposalDto {
        now,
        proposed: None,
    })
}

/// Lanza la herramienta y espera a que acabe. No abre ningún puerto ni carga
/// pesos; muere con la app o al agotar el plazo.
fn run_tool(tool: &Path, args: Vec<String>) -> Result<Option<String>, SupervisorCommandError> {
    let result = run_task_process(TaskRequest {
        timeout: Some(TOOL_TIMEOUT),
        ..TaskRequest::new(SpawnOptions {
            args,
            working_dir: tool.parent().map(Path::to_path_buf),
            program: tool.to_path_buf(),
            hide_window: true,
            env: Some(llama::launch_environment(tool)),
        })
    })
    .map_err(|error| tool_failed(error.to_string()))?;
    if result.succeeded() && !result.stdout_truncated {
        return Ok(Some(result.stdout));
    }
    // 1 = no ha podido ajustarlo (`fit-params.cpp`).
    if result.exit_code == Some(1) {
        return Ok(None);
    }
    Err(why_it_failed(&result.stderr, result.timed_out))
}

/// Lo que ha pasado, según lo que ha dejado escrito.
fn why_it_failed(stderr: &str, timed_out: bool) -> SupervisorCommandError {
    // Con el controlador colgado tarda, y al final se rinde (T11).
    if card_not_responding(stderr) {
        return failed(
            "splitCard",
            UiText::new("splitProposal.error.cardNotResponding"),
        );
    }
    // Si se corta a media línea, de la última solo queda la hora.
    let last = stderr
        .lines()
        .rfind(|line| line.split_whitespace().nth(1).is_some());
    match (timed_out, last) {
        (true, _) => failed("splitTool", UiText::new("splitProposal.error.toolTimeout")),
        (false, Some(line)) => tool_failed(line.trim().chars().take(300).collect::<String>()),
        (false, None) => failed(
            "splitTool",
            UiText::new("splitProposal.error.toolUnreadable"),
        ),
    }
}

fn tool_failed(detail: String) -> SupervisorCommandError {
    failed(
        "splitTool",
        UiText::new("splitProposal.error.toolFailed").text("detail", detail),
    )
}

/// La herramienta del mismo motor: la de otra versión haría otra cuenta.
fn tool_of(exe_path: &str) -> Option<PathBuf> {
    let tool = Path::new(exe_path).parent()?.join(TOOL);
    tool.is_file().then_some(tool)
}

/// Lo que se puede comprobar sin ejecutar nada.
fn preflight(
    exe_path: &str,
    model_path: &str,
    tuning: &Tuning,
    own: bool,
) -> Result<(PathBuf, GgufInfo), SupervisorCommandError> {
    let check = llama::check_files(exe_path, model_path, tuning);
    let (None, Some(model)) = (check.issues.first(), check.model) else {
        let first = check.issues.first().map_or_else(
            || UiText::new("strataProfile.issue.notValid"),
            |issue| issue.message.clone(),
        );
        return Err(failed(
            "invalidProfile",
            UiText::new("splitProposal.error.invalid").ui("reason", first),
        ));
    };
    let tool = tool_of(exe_path)
        .ok_or_else(|| failed("splitTool", UiText::new("splitProposal.error.toolMissing")))?;
    #[cfg(windows)]
    if own {
        super::vc_runtime::lend(&tool);
    }
    Ok((tool, model))
}

/// Con un motor en marcha no se hace: la memoria libre sería la que deja él.
/// Tampoco durante una comparación, que entre sus dos medidas lo tiene parado:
/// la herramienta ocuparía memoria justo cuando arranca la segunda.
fn free_to_propose(
    state: SupervisorState,
    tests: &SpeedTestStatusDto,
) -> Result<(), SupervisorCommandError> {
    let stopped = matches!(state, SupervisorState::Stopped | SupervisorState::Error);
    if stopped && tests.running.is_none() {
        return Ok(());
    }
    Err(failed(
        "engineRunning",
        UiText::new("splitProposal.error.engineRunning"),
    ))
}

/// Propone un reparto para unos ajustes, guardados o no.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn llama_split_propose(
    app: tauri::AppHandle,
    supervisor: State<'_, Arc<Supervisor>>,
    tests: State<'_, Arc<SpeedTests>>,
    cache: State<'_, SystemFactsCache>,
    exe_path: String,
    model_path: String,
    tuning: Tuning,
) -> Result<SplitProposalDto, SupervisorCommandError> {
    free_to_propose(supervisor.status().state, &tests.status())?;
    let facts = crate::system::ipc::resolve_system_facts(&app, &cache, true)
        .await
        .map_err(|error| failed("splitMemory", error))?
        .facts;
    let own = llama::own_engine(&app, &exe_path);
    run_blocking(UiText::new("supervisor.work.checkLlama"), move || {
        let (tool, model) = preflight(&exe_path, &model_path, &tuning, own)?;
        let machine = Machine {
            backend: Backend::of(&tool),
            own,
            facts: &facts,
        };
        propose(&model, &model_path, &tuning, machine, &|args| {
            run_tool(&tool, args)
        })
    })
    .await
}

/// El mayor contexto que cabe en un perfil de llama.cpp. No guarda nada. Como
/// [`llama_split_propose`], con el motor parado: espera a que la tarjeta suelte lo
/// que tenía.
#[cfg_attr(feature = "experimental-ipc", allow(dead_code))]
#[tauri::command]
pub async fn llama_context_propose(
    app: tauri::AppHandle,
    supervisor: State<'_, Arc<Supervisor>>,
    tests: State<'_, Arc<SpeedTests>>,
    exe_path: String,
    model_path: String,
    tuning: Tuning,
) -> Result<ContextProposalDto, SupervisorCommandError> {
    free_to_propose(supervisor.status().state, &tests.status())?;
    let facts = super::free_memory::before_start(&app, supervisor.inner())
        .await
        .ok_or_else(|| {
            failed(
                "splitMemory",
                UiText::new("splitProposal.error.memoryUnknown"),
            )
        })?;
    let own = llama::own_engine(&app, &exe_path);
    run_blocking(UiText::new("supervisor.work.checkLlama"), move || {
        let (tool, model) = preflight(&exe_path, &model_path, &tuning, own)?;
        let machine = Machine {
            backend: Backend::of(&tool),
            own,
            facts: &facts,
        };
        propose_context(&model, &model_path, &tuning, machine, &|args| {
            run_tool(&tool, args)
        })
    })
    .await
}

/// Registro de los textos de este módulo.
#[cfg(test)]
pub const UI_CODES: &[UiCode] = &[
    UiCode::new("splitProposal.error.engineRunning", &[]),
    UiCode::new(
        "splitProposal.error.invalid",
        &[("reason", ParamKind::UiText)],
    ),
    UiCode::new("splitProposal.error.toolMissing", &[]),
    UiCode::new("splitProposal.error.toolTimeout", &[]),
    UiCode::new("splitProposal.error.toolUnreadable", &[]),
    UiCode::new(
        "splitProposal.error.toolFailed",
        &[("detail", ParamKind::Text)],
    ),
    UiCode::new("splitProposal.error.noCard", &[]),
    UiCode::new("splitProposal.error.cardNotResponding", &[]),
    UiCode::new("splitProposal.error.memoryUnknown", &[]),
];

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod tests;
