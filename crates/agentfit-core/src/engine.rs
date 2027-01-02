//! Top-level orchestration: detect → collect → analyze → diagnose → report.

use std::path::PathBuf;
use std::time::Duration;

use chrono::Utc;

use crate::diagnose::context::enrich_report_context;
use crate::diagnose::evidence::sent_model_name;
use crate::diagnose::run_rules;
use crate::diagnose::toolcall::run_tool_test;
use crate::env_detect::detect_environment;
use crate::model::{DoctorReport, SCHEMA_VERSION};
use crate::ollama::client::{OllamaClient, normalize_base_url, resolve_base_url};
use crate::ollama::inventory::collect_report_with_progress;
use crate::ollama::types::ToolTestReport;
use crate::opencode::config::{analyze_loaded, load_configuration};
use crate::opencode::paths::detect_installation;

/// Fatal engine setup error (diagnostic findings are NOT errors).
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("invalid Ollama URL: {0}")]
    InvalidUrl(String),
    #[error("could not determine home directory")]
    NoHome,
}

/// Inputs for a doctor run.
pub struct DoctorRequest {
    pub config_path: Option<PathBuf>,
    pub ollama_url: Option<String>,
    pub test_tools: bool,
    pub test_model: Option<String>,
    pub request_timeout_secs: u64,
    pub tool_timeout_secs: u64,
    /// Include redacted raw request/response in the tool probe report.
    pub verbose: bool,
    pub cwd: PathBuf,
    pub home: PathBuf,
    pub config_dir: Option<PathBuf>,
    pub system_dir: Option<PathBuf>,
    /// OpenCode's own `OPENCODE_CONFIG` file, layered between global/project.
    pub opencode_config: Option<PathBuf>,
}

impl DoctorRequest {
    /// Build a request using the real process environment.
    pub fn from_env() -> Result<Self, EngineError> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .or_else(dirs_lite_home)
            .ok_or(EngineError::NoHome)?;
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        // AgentFit's own explicit override short-circuits discovery.
        let config_path = std::env::var_os("AGENTFIT_CONFIG").map(PathBuf::from);
        // OpenCode's OPENCODE_CONFIG is an extra merged layer, not an override.
        let opencode_config = std::env::var_os("OPENCODE_CONFIG").map(PathBuf::from);
        let config_dir = std::env::var_os("OPENCODE_CONFIG_DIR").map(PathBuf::from);
        // URL resolution (including AGENTFIT_OLLAMA_URL/OLLAMA_HOST) is handled
        // by `choose_ollama_url` so its source label stays accurate.
        let ollama_url = None;
        Ok(Self {
            config_path,
            ollama_url,
            test_tools: false,
            test_model: None,
            request_timeout_secs: 10,
            tool_timeout_secs: 120,
            verbose: false,
            cwd,
            home,
            config_dir,
            system_dir: None,
            opencode_config,
        })
    }
}

/// Minimal home fallback without adding a `dirs` dependency.
fn dirs_lite_home() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

/// Choose the Ollama endpoint: explicit flag/env wins, then config, then default.
fn choose_ollama_url(
    explicit: Option<&str>,
    config: &crate::opencode::config::OpenCodeAnalysis,
) -> Result<(String, String), EngineError> {
    // Explicit --ollama-url.
    if let Some(url) = explicit {
        return normalize_base_url(url)
            .map(|u| (u, "explicit --ollama-url".to_string()))
            .map_err(|e| EngineError::InvalidUrl(e.to_string()));
    }
    // Environment variables (AGENTFIT_OLLAMA_URL / OLLAMA_HOST).
    if std::env::var("AGENTFIT_OLLAMA_URL").is_ok() || std::env::var("OLLAMA_HOST").is_ok() {
        return resolve_base_url(None)
            .map(|u| {
                (
                    u,
                    "environment (AGENTFIT_OLLAMA_URL/OLLAMA_HOST)".to_string(),
                )
            })
            .map_err(|e| EngineError::InvalidUrl(e.to_string()));
    }
    // Config-derived endpoint. Prefer the provider literally named ollama.
    let mut ollama_providers: Vec<_> = config
        .effective
        .providers
        .iter()
        .filter(|p| p.runtime.talks_to_ollama() && p.base_url.is_some())
        .collect();
    ollama_providers.sort_by_key(|p| if p.id == "ollama" { 0 } else { 1 });
    if let Some(provider) = ollama_providers.first() {
        if provider.base_url_resolution != "unresolved" {
            if let Some(raw) = &provider.base_url {
                if let Ok(normalized) = normalize_base_url(raw) {
                    return Ok((
                        normalized,
                        format!("provider '{}' baseURL in OpenCode config", provider.id),
                    ));
                }
            }
        }
    }
    resolve_base_url(None)
        .map(|u| (u, "built-in default".to_string()))
        .map_err(|e| EngineError::InvalidUrl(e.to_string()))
}

/// Pick the model to probe: explicit override, else the default Ollama model.
fn choose_tool_model(
    config: &crate::opencode::config::OpenCodeAnalysis,
    override_model: Option<&str>,
) -> Option<String> {
    if let Some(model) = override_model {
        return Some(model.to_string());
    }
    let default = config.effective.default_model.as_ref()?;
    let provider_id = default.provider.as_ref()?;
    let provider = config
        .effective
        .providers
        .iter()
        .find(|p| &p.id == provider_id)?;
    if !provider.runtime.talks_to_ollama() {
        return None;
    }
    // Prefer the exact sent name from a matching explicit model entry.
    if let Some(m) = provider
        .models
        .iter()
        .find(|m| m.key == default.model || m.model_id.as_deref() == Some(default.model.as_str()))
    {
        return Some(sent_model_name(m).to_string());
    }
    Some(default.model.clone())
}

/// Run the full doctor flow without progress events (CLI/automation).
pub async fn run_doctor(request: DoctorRequest) -> Result<DoctorReport, EngineError> {
    run_doctor_inner(request, None).await
}

/// Run the doctor flow while emitting real stage transitions to a sink (TUI).
pub async fn run_doctor_with_progress(
    request: DoctorRequest,
    progress: std::sync::Arc<dyn crate::progress::Progress>,
) -> Result<DoctorReport, EngineError> {
    run_doctor_inner(request, Some(progress)).await
}

async fn run_doctor_inner(
    request: DoctorRequest,
    progress: Option<std::sync::Arc<dyn crate::progress::Progress>>,
) -> Result<DoctorReport, EngineError> {
    use crate::progress::Stage;
    let emit = |stage: Stage| {
        if let Some(p) = &progress {
            p.stage(stage);
        }
    };

    emit(Stage::Environment);
    let environment = detect_environment();

    emit(Stage::OpenCodeInstall);
    let install = detect_installation(
        &request.home,
        &request.cwd,
        request.config_path.as_deref(),
        request.config_dir.as_deref(),
        request.system_dir.as_deref(),
        request.opencode_config.as_deref(),
    )
    .await;

    emit(Stage::ConfigLayers);
    let loaded = load_configuration(&install);
    emit(Stage::Compatibility);
    let opencode = analyze_loaded(&install, loaded);

    let (ollama_url, url_source) = choose_ollama_url(request.ollama_url.as_deref(), &opencode)?;
    let client = OllamaClient::new(&ollama_url, Duration::from_secs(5))
        .map_err(|e| EngineError::InvalidUrl(e.to_string()))?;

    // Version / installed models / running-context stages are emitted from the
    // collector itself so they reflect real network phases.
    let mut ollama = collect_report_with_progress(
        &client,
        Duration::from_secs(request.request_timeout_secs),
        Duration::from_secs(request.request_timeout_secs.max(20)),
        progress.as_deref(),
    )
    .await;
    enrich_report_context(&mut ollama, &environment);

    let mut notices = vec![
        "All diagnostics run locally; AgentFit sends no telemetry and uploads no data.".to_string(),
        format!("Ollama endpoint: {ollama_url} (source: {url_source})."),
    ];

    let tool_test = if request.test_tools || request.test_model.is_some() {
        match choose_tool_model(&opencode, request.test_model.as_deref()) {
            Some(model) => Some(
                run_tool_test(
                    &client,
                    &model,
                    Duration::from_secs(request.tool_timeout_secs),
                    Duration::from_secs(request.request_timeout_secs.max(20)),
                    request.verbose,
                )
                .await,
            ),
            None => {
                notices.push(
                    "Tool test skipped: no Ollama-routed default model could be determined; \
                     pass --test-model <model>."
                        .to_string(),
                );
                None
            }
        }
    } else {
        None
    };

    emit(Stage::Problems);
    let findings = run_rules(&environment, &opencode, &ollama, tool_test.as_ref());
    let summary = DoctorReport::summarize(&findings);

    emit(Stage::Report);
    Ok(DoctorReport {
        schema_version: SCHEMA_VERSION.to_string(),
        agentfit_version: env!("CARGO_PKG_VERSION").to_string(),
        generated_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        command: "doctor".to_string(),
        environment,
        opencode,
        ollama,
        tool_test,
        findings,
        notices,
        summary,
    })
}

/// Run only the tool-call probe for `agentfit test <model>` with default
/// probe options. Preserved for existing callers.
pub async fn run_test_command(
    model: &str,
    ollama_url: Option<&str>,
    timeout_secs: u64,
    verbose: bool,
) -> Result<ToolTestReport, EngineError> {
    run_test_command_with_options(
        model,
        ollama_url,
        timeout_secs,
        verbose,
        crate::diagnose::toolcall::ProbeOptions::default(),
    )
    .await
}

/// Run the tool-call probe with explicit [`ProbeOptions`].
pub async fn run_test_command_with_options(
    model: &str,
    ollama_url: Option<&str>,
    timeout_secs: u64,
    verbose: bool,
    options: crate::diagnose::toolcall::ProbeOptions,
) -> Result<ToolTestReport, EngineError> {
    let url = resolve_base_url(ollama_url).map_err(|e| EngineError::InvalidUrl(e.to_string()))?;
    let client = OllamaClient::new(&url, Duration::from_secs(5))
        .map_err(|e| EngineError::InvalidUrl(e.to_string()))?;
    Ok(crate::diagnose::toolcall::run_tool_test_with_options(
        &client,
        model,
        Duration::from_secs(timeout_secs),
        Duration::from_secs(20),
        verbose,
        options,
    )
    .await)
}
