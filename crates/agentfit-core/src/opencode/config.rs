//! Loading, merging and typed extraction of OpenCode configuration.
//!
//! Supports both configuration generations found in the wild:
//! - legacy: top-level `provider`, `npm`, `options`, model `tool_call`/`tools`
//! - current: top-level `providers`, `package`, `settings`,
//!   model `capabilities.tools` and `limit.{context,input,output}`
//!
//! Every extracted value keeps a source file + pointer so fixes can target
//! the exact file that defines it. Raw configuration values (which may contain
//! API keys) are never serialized into reports.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::jsonc::parse_jsonc;
use super::paths::{ConfigCandidate, ConfigLayer, OpenCodeInstall};
use crate::model::pointer_string;

/// A parse/IO error tied to a file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigParseError {
    pub file: PathBuf,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Serializable per-file status (never contains file contents).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigFileReport {
    pub path: PathBuf,
    pub layer: ConfigLayer,
    pub precedence: u16,
    pub exists: bool,
    /// `json`, `jsonc` or `unknown`.
    pub format: String,
    pub bytes: u64,
    pub parsed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ConfigParseError>,
}

/// A loaded file with its parsed value retained for merging.
pub struct LoadedConfigFile {
    pub report: ConfigFileReport,
    pub value: Option<Value>,
}

/// Where an effective value came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValueSource {
    pub file: PathBuf,
    pub pointer: String,
}

/// Confidence in the effective configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

impl Confidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Confidence::High => "high",
            Confidence::Medium => "medium",
            Confidence::Low => "low",
        }
    }
}

/// Parsed default model reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRefInfo {
    pub raw: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ValueSource>,
}

/// Effective compaction settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CompactionInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buffer_raw: Option<String>,
    /// Buffer as a fraction of the context window (0.25 = 25%).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buffer_fraction: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ValueSource>,
}

/// Which config generation a provider block uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderGeneration {
    Legacy,
    V2,
    /// Same provider id defined in both `provider` and `providers`.
    Mixed,
}

/// How a provider talks to models, as far as AgentFit can determine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderRuntime {
    /// Built-in `ollama` provider (native discovery/chat).
    OllamaBuiltin,
    /// An OpenAI-compatible/custom provider pointed at an Ollama server.
    OllamaCompatible,
    /// A generic OpenAI-compatible endpoint.
    OpenAiCompatible,
    /// A known built-in non-Ollama provider.
    Builtin,
    Other,
}

impl ProviderRuntime {
    pub fn talks_to_ollama(self) -> bool {
        matches!(
            self,
            ProviderRuntime::OllamaBuiltin | ProviderRuntime::OllamaCompatible
        )
    }
}

/// One model entry inside a provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Map key in the provider's `models` object.
    pub key: String,
    /// Explicit `modelID`/`id` override sent to the provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_limit: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_limit: Option<u64>,
    /// Declared tool support, regardless of which generation key held it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools_declared: Option<bool>,
    /// The config key that supplied `tools_declared`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools_key: Option<String>,
    /// Source of the model object itself.
    pub source: ValueSource,
    /// Sources of individual limit leaves (`context`, `input`, `output`).
    pub leaf_sources: BTreeMap<String, ValueSource>,
    /// Keys not recognized by the schema generation in use.
    pub unknown_keys: Vec<String>,
}

/// One provider entry in the effective configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub id: String,
    pub generation: ProviderGeneration,
    pub runtime: ProviderRuntime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// `literal`, `env_substituted`, `unresolved`, `defaulted`.
    pub base_url_resolution: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url_source: Option<ValueSource>,
    pub models: Vec<ModelInfo>,
    /// Source of the provider object in the highest-precedence defining file.
    pub source: ValueSource,
}

/// Effective configuration extracted from all layers.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EffectiveConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model: Option<ModelRefInfo>,
    pub compaction: CompactionInfo,
    pub providers: Vec<ProviderInfo>,
}

/// Full OpenCode analysis embedded in the doctor report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenCodeAnalysis {
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub config_dir: PathBuf,
    pub config_dir_exists: bool,
    pub files: Vec<ConfigFileReport>,
    pub effective: EffectiveConfig,
    pub confidence: Confidence,
    pub limitations: Vec<String>,
    pub parse_errors: Vec<ConfigParseError>,
}

// ---------------------------------------------------------------------------
// Loading + merging
// ---------------------------------------------------------------------------

/// Read and parse every candidate file.
pub fn load_files(candidates: &[ConfigCandidate]) -> Vec<LoadedConfigFile> {
    let mut files = Vec::new();
    for candidate in candidates {
        let format = detect_format(&candidate.path);
        if !candidate.exists {
            let error = ConfigParseError {
                file: candidate.path.clone(),
                line: 0,
                column: 0,
                message: "file not found".to_string(),
            };
            files.push(LoadedConfigFile {
                report: ConfigFileReport {
                    path: candidate.path.clone(),
                    layer: candidate.layer,
                    precedence: candidate.precedence,
                    exists: false,
                    format,
                    bytes: 0,
                    parsed: false,
                    error: Some(error.clone()),
                },
                value: None,
            });
            continue;
        }

        let raw = match crate::fsutil::read_to_string_bounded(
            &candidate.path,
            crate::fsutil::MAX_CONFIG_BYTES,
        ) {
            Ok(text) => text,
            Err(e) => {
                let error = ConfigParseError {
                    file: candidate.path.clone(),
                    line: 0,
                    column: 0,
                    message: format!("could not read file: {e}"),
                };
                files.push(LoadedConfigFile {
                    report: ConfigFileReport {
                        path: candidate.path.clone(),
                        layer: candidate.layer,
                        precedence: candidate.precedence,
                        exists: true,
                        format,
                        bytes: 0,
                        parsed: false,
                        error: Some(error),
                    },
                    value: None,
                });
                continue;
            }
        };

        let bytes = raw.len() as u64;
        match parse_jsonc(&raw) {
            Ok(value) => files.push(LoadedConfigFile {
                report: ConfigFileReport {
                    path: candidate.path.clone(),
                    layer: candidate.layer,
                    precedence: candidate.precedence,
                    exists: true,
                    format,
                    bytes,
                    parsed: true,
                    error: None,
                },
                value: Some(value),
            }),
            Err(e) => {
                let error = ConfigParseError {
                    file: candidate.path.clone(),
                    line: e.line,
                    column: e.column,
                    message: e.message,
                };
                files.push(LoadedConfigFile {
                    report: ConfigFileReport {
                        path: candidate.path.clone(),
                        layer: candidate.layer,
                        precedence: candidate.precedence,
                        exists: true,
                        format,
                        bytes,
                        parsed: false,
                        error: Some(error),
                    },
                    value: None,
                });
            }
        }
    }
    files
}

fn detect_format(path: &Path) -> String {
    match path.extension().and_then(|e| e.to_str()) {
        Some("jsonc") => "jsonc".to_string(),
        Some("json") => "json".to_string(),
        _ => "unknown".to_string(),
    }
}

/// Deep-merge parsed files in precedence order (low → high). Objects merge
/// recursively; arrays and scalars are replaced by the higher-precedence value.
pub fn merge_files(files: &[LoadedConfigFile]) -> Value {
    let mut merged = Value::Object(serde_json::Map::new());
    for file in files {
        if let Some(value) = &file.value {
            deep_merge(&mut merged, value);
        }
    }
    merged
}

fn deep_merge(base: &mut Value, overlay: &Value) {
    match (base, overlay) {
        (Value::Object(base_map), Value::Object(overlay_map)) => {
            for (key, overlay_value) in overlay_map {
                match base_map.get_mut(key) {
                    Some(base_value) if base_value.is_object() && overlay_value.is_object() => {
                        deep_merge(base_value, overlay_value);
                    }
                    _ => {
                        base_map.insert(key.clone(), overlay_value.clone());
                    }
                }
            }
        }
        (base_slot, overlay_value) => *base_slot = overlay_value.clone(),
    }
}

// ---------------------------------------------------------------------------
// Path helpers
// ---------------------------------------------------------------------------

fn value_at_path<'a>(root: &'a Value, path: &[String]) -> Option<&'a Value> {
    let mut current = root;
    for segment in path {
        current = current.as_object()?.get(segment)?;
    }
    Some(current)
}

fn first_present<'a>(root: &'a Value, candidates: &[Vec<String>]) -> Option<&'a Value> {
    candidates.iter().find_map(|p| value_at_path(root, p))
}

/// Find the highest-precedence file defining any of `candidates`, returning
/// the source with the exact pointer that matched.
fn find_source(files: &[LoadedConfigFile], candidates: &[Vec<String>]) -> Option<ValueSource> {
    for file in files.iter().rev() {
        let Some(value) = &file.value else { continue };
        for path in candidates {
            if value_at_path(value, path).is_some() {
                return Some(ValueSource {
                    file: file.report.path.clone(),
                    pointer: pointer_string(path),
                });
            }
        }
    }
    None
}

fn s(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| (*p).to_string()).collect()
}

fn provider_candidate_roots(id: &str) -> [Vec<String>; 2] {
    [s(&["providers", id]), s(&["provider", id])]
}

fn model_candidate_paths(id: &str, key: &str) -> Vec<Vec<String>> {
    vec![
        s(&["providers", id, "models", key]),
        s(&["provider", id, "models", key]),
    ]
}

fn leaf_candidate_paths(id: &str, key: &str, leaf: &[&str]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for root in ["providers", "provider"] {
        let mut path = vec![
            root.to_string(),
            id.to_string(),
            "models".to_string(),
            key.to_string(),
        ];
        path.extend(leaf.iter().map(|l| l.to_string()));
        out.push(path);
    }
    out
}

// ---------------------------------------------------------------------------
// Variable substitution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UrlResolution {
    Literal,
    EnvSubstituted,
    Unresolved,
}

/// Resolve `{env:VAR}` substitutions inside a base URL. `{file:...}` is not
/// read (base URLs do not use it in practice) and yields `unresolved`.
fn resolve_base_url(raw: &str) -> (String, UrlResolution) {
    if raw.contains("{file:") {
        return (raw.to_string(), UrlResolution::Unresolved);
    }
    if !raw.contains("{env:") {
        return (raw.to_string(), UrlResolution::Literal);
    }
    let mut result = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut substituted = false;
    let mut missing = false;
    while let Some(start) = rest.find("{env:") {
        result.push_str(&rest[..start]);
        let after = &rest[start + "{env:".len()..];
        let Some(end) = after.find('}') else {
            result.push_str(rest);
            return (raw.to_string(), UrlResolution::Unresolved);
        };
        let var_name = &after[..end];
        match std::env::var(var_name) {
            Ok(value) if !value.is_empty() => {
                result.push_str(&value);
                substituted = true;
            }
            _ => {
                missing = true;
                result.push_str(&format!("{{env:{var_name}}}"));
            }
        }
        rest = &after[end + 1..];
    }
    result.push_str(rest);
    if missing {
        (result, UrlResolution::Unresolved)
    } else if substituted {
        (result, UrlResolution::EnvSubstituted)
    } else {
        (result, UrlResolution::Literal)
    }
}

// ---------------------------------------------------------------------------
// Provider classification
// ---------------------------------------------------------------------------

fn classify_runtime(id: &str, package: Option<&str>, base_url: Option<&str>) -> ProviderRuntime {
    let points_ollama = base_url
        .map(|u| {
            let lower = u.to_ascii_lowercase();
            lower.contains(":11434") || lower.contains("ollama") || {
                url::Url::parse(&lower)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| h == "ollama"))
                    .unwrap_or(false)
            }
        })
        .unwrap_or(false);
    let package_ollama = package
        .map(|p| p.to_ascii_lowercase().contains("ollama"))
        .unwrap_or(false);
    let is_ollama_id = id.eq_ignore_ascii_case("ollama");

    if is_ollama_id && package.is_none() {
        return ProviderRuntime::OllamaBuiltin;
    }
    if points_ollama || package_ollama || is_ollama_id {
        // Explicit openai-compatible package/options means the compatibility
        // transport rather than the built-in native provider.
        if package
            .map(|p| p.contains("openai-compatible") || p.contains("openai_compatible"))
            .unwrap_or(false)
        {
            return ProviderRuntime::OllamaCompatible;
        }
        return ProviderRuntime::OllamaBuiltin;
    }
    if package
        .map(|p| p.contains("openai-compatible") || p.contains("openai_compatible"))
        .unwrap_or(false)
    {
        return ProviderRuntime::OpenAiCompatible;
    }
    if matches!(
        id.to_ascii_lowercase().as_str(),
        "openai"
            | "anthropic"
            | "google"
            | "gemini"
            | "azure"
            | "bedrock"
            | "vertex"
            | "openrouter"
            | "xai"
            | "groq"
            | "mistral"
            | "deepseek"
    ) {
        return ProviderRuntime::Builtin;
    }
    ProviderRuntime::Other
}

// ---------------------------------------------------------------------------
// Extraction
// ---------------------------------------------------------------------------

const LEGACY_MODEL_KEYS: &[&str] = &[
    "id",
    "name",
    "family",
    "release_date",
    "attachment",
    "reasoning",
    "temperature",
    "tool_call",
    "interleaved",
    "cost",
    "limit",
    "modalities",
    "experimental",
    "status",
    "provider",
    "options",
    "headers",
    "variants",
];

const V2_MODEL_KEYS: &[&str] = &[
    "modelid",
    "type",
    "family",
    "name",
    "releasedate",
    "compatibility",
    "package",
    "realtime",
    "settings",
    "headers",
    "body",
    "capabilities",
    "variants",
    "cost",
    "disabled",
    "limit",
];

/// Configuration layers after reading and deep-merging every candidate file.
pub struct LoadedConfiguration {
    pub files: Vec<LoadedConfigFile>,
    pub merged: Value,
}

/// Read and merge every candidate file (the "resolve configuration layers" step).
pub fn load_configuration(install: &OpenCodeInstall) -> LoadedConfiguration {
    let files = load_files(&install.candidates);
    let merged = merge_files(&files);
    LoadedConfiguration { files, merged }
}

/// Analyze an already-loaded/merged configuration (compatibility extraction).
pub fn analyze_loaded(install: &OpenCodeInstall, loaded: LoadedConfiguration) -> OpenCodeAnalysis {
    let LoadedConfiguration { files, merged } = loaded;

    let mut limitations = Vec::new();
    let parse_errors: Vec<ConfigParseError> = files
        .iter()
        .filter_map(|f| f.report.error.clone())
        .collect();

    if install.candidates.len() == 1 && install.candidates[0].layer == ConfigLayer::Explicit {
        limitations.push(
            "Using the explicitly supplied config file only; global/project layers were not merged."
                .to_string(),
        );
    }

    if install
        .candidates
        .iter()
        .any(|c| c.layer == ConfigLayer::OpenCodeEnv)
    {
        limitations.push(
            "OPENCODE_CONFIG is merged as an extra layer between the global and project files. \
             OpenCode's official docs do not specify this environment variable's precedence; \
             AgentFit's rank is inferred from OpenCode v2.6.7 `opencode debug config` source ordering."
                .to_string(),
        );
    }

    // Both .json and .jsonc in the same directory?
    let mut dirs_with_ext: BTreeMap<PathBuf, Vec<&str>> = BTreeMap::new();
    for f in &files {
        if f.report.exists {
            if let Some(parent) = f.report.path.parent() {
                let ext = f.report.format.as_str();
                dirs_with_ext
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(ext);
            }
        }
    }
    for (dir, exts) in &dirs_with_ext {
        if exts.contains(&"json") && exts.contains(&"jsonc") {
            limitations.push(format!(
                "Both opencode.json and opencode.jsonc exist in {}; AgentFit merges both, but OpenCode may load only one. Verify which file is active.",
                dir.display()
            ));
        }
    }

    let effective = extract_effective(&merged, &files, &mut limitations);

    if files.iter().all(|f| f.value.is_none()) {
        limitations.push(
            "No parseable OpenCode configuration found; built-in provider defaults and models.dev catalog limits are not visible to AgentFit."
                .to_string(),
        );
    }

    let confidence = if parse_errors
        .iter()
        .any(|e| e.line > 0 || e.message != "file not found")
        && files.iter().any(|f| f.report.parsed)
    {
        Confidence::Medium
    } else if parse_errors.iter().any(|e| e.line > 0) {
        Confidence::Low
    } else if limitations.iter().any(|l| l.contains("Both opencode.json")) {
        Confidence::Medium
    } else {
        Confidence::High
    };

    OpenCodeAnalysis {
        installed: install.binary_path.is_some() || install.config_dir_exists,
        binary_path: install.binary_path.clone(),
        version: install.version.clone(),
        config_dir: install.config_dir.clone(),
        config_dir_exists: install.config_dir_exists,
        files: files.iter().map(|f| f.report.clone()).collect(),
        effective,
        confidence,
        limitations,
        parse_errors,
    }
}

/// Analyze discovered installation + candidates (load layers then analyze).
pub fn analyze(install: &OpenCodeInstall) -> OpenCodeAnalysis {
    analyze_loaded(install, load_configuration(install))
}

fn extract_effective(
    merged: &Value,
    files: &[LoadedConfigFile],
    limitations: &mut Vec<String>,
) -> EffectiveConfig {
    // Default model.
    let default_model = extract_default_model(merged, files);

    // Compaction.
    let compaction = extract_compaction(merged, files);

    // Providers from both generations.
    let mut provider_ids: Vec<String> = Vec::new();
    for root in ["providers", "provider"] {
        if let Some(map) = merged.get(root).and_then(Value::as_object) {
            for id in map.keys() {
                if !provider_ids.contains(id) {
                    provider_ids.push(id.clone());
                }
            }
        }
    }
    provider_ids.sort();

    let mut providers = Vec::new();
    for id in provider_ids {
        if let Some(p) = extract_provider(&id, merged, files, limitations) {
            providers.push(p);
        }
    }

    EffectiveConfig {
        default_model,
        compaction,
        providers,
    }
}

fn extract_default_model(merged: &Value, files: &[LoadedConfigFile]) -> Option<ModelRefInfo> {
    let model_value = merged.get("model")?;
    let source = find_source(files, &[s(&["model"])]);
    match model_value {
        Value::String(raw) => {
            let (provider, model) = crate::identity::split_provider_model(raw);
            Some(ModelRefInfo {
                raw: raw.clone(),
                provider: provider.map(str::to_string),
                model: model.to_string(),
                variant: None,
                source,
            })
        }
        Value::Object(obj) => {
            let provider = obj
                .get("providerID")
                .and_then(Value::as_str)
                .map(str::to_string);
            let model = obj
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let variant = obj
                .get("variant")
                .and_then(Value::as_str)
                .map(str::to_string);
            let raw = match &provider {
                Some(p) => format!("{p}/{model}"),
                None => model.clone(),
            };
            Some(ModelRefInfo {
                raw,
                provider,
                model,
                variant,
                source,
            })
        }
        _ => None,
    }
}

fn extract_compaction(merged: &Value, files: &[LoadedConfigFile]) -> CompactionInfo {
    let Some(comp) = merged.get("compaction") else {
        return CompactionInfo::default();
    };
    let source = find_source(files, &[s(&["compaction"])]);
    let auto = comp.get("auto").and_then(Value::as_bool);
    let keep_tokens = comp
        .get("keep")
        .and_then(|k| k.get("tokens"))
        .and_then(Value::as_u64);
    let buffer_raw = comp.get("buffer").map(|v| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    });
    let buffer_fraction = comp.get("buffer").and_then(parse_buffer);
    CompactionInfo {
        auto,
        keep_tokens,
        buffer_raw,
        buffer_fraction,
        source,
    }
}

/// Parse `"25%"`, `0.25`, or `25` into a fraction.
fn parse_buffer(value: &Value) -> Option<f64> {
    match value {
        Value::String(text) => {
            let t = text.trim();
            let num = t.trim_end_matches('%').trim().parse::<f64>().ok()?;
            if t.ends_with('%') || num > 1.0 {
                Some(num / 100.0)
            } else {
                Some(num)
            }
        }
        Value::Number(n) => {
            let num = n.as_f64()?;
            if num > 1.0 {
                Some(num / 100.0)
            } else {
                Some(num)
            }
        }
        _ => None,
    }
}

fn extract_provider(
    id: &str,
    merged: &Value,
    files: &[LoadedConfigFile],
    limitations: &mut Vec<String>,
) -> Option<ProviderInfo> {
    let v2 = merged.get("providers").and_then(|p| p.get(id));
    let legacy = merged.get("provider").and_then(|p| p.get(id));

    let generation = match (v2.is_some(), legacy.is_some()) {
        (true, true) => ProviderGeneration::Mixed,
        (true, false) => ProviderGeneration::V2,
        (false, true) => ProviderGeneration::Legacy,
        (false, false) => return None,
    };

    if generation == ProviderGeneration::Mixed {
        limitations.push(format!(
            "Provider '{id}' is defined under both 'providers' (current) and 'provider' (legacy); AgentFit merges both, but prefer one generation."
        ));
    }

    let package = v2
        .and_then(|p| p.get("package"))
        .and_then(Value::as_str)
        .or_else(|| legacy.and_then(|p| p.get("npm")).and_then(Value::as_str))
        .map(str::to_string);

    let raw_base_url = v2
        .and_then(|p| p.get("settings"))
        .and_then(|s| s.get("baseURL"))
        .and_then(Value::as_str)
        .or_else(|| {
            legacy
                .and_then(|p| p.get("options"))
                .and_then(|o| o.get("baseURL"))
                .and_then(Value::as_str)
        });

    let (base_url, resolution) = match raw_base_url {
        Some(raw) => {
            let (resolved, kind) = resolve_base_url(raw);
            let res = match kind {
                UrlResolution::Literal => "literal",
                UrlResolution::EnvSubstituted => "env_substituted",
                UrlResolution::Unresolved => "unresolved",
            };
            if kind == UrlResolution::Unresolved {
                limitations.push(format!(
                    "Provider '{id}' baseURL contains an unresolved variable/file reference; endpoint checks may be inaccurate."
                ));
            }
            (Some(resolved), res.to_string())
        }
        None => {
            if id.eq_ignore_ascii_case("ollama") {
                (
                    Some("http://127.0.0.1:11434".to_string()),
                    "defaulted".to_string(),
                )
            } else {
                (None, "literal".to_string())
            }
        }
    };

    let base_url_source = find_source(
        files,
        &[
            s(&["providers", id, "settings", "baseURL"]),
            s(&["provider", id, "options", "baseURL"]),
        ],
    );

    let source = find_source(files, &provider_candidate_roots(id))?;

    // Union of model keys across both generations.
    let mut model_keys: Vec<String> = Vec::new();
    for provider_value in [v2, legacy].into_iter().flatten() {
        if let Some(models) = provider_value.get("models").and_then(Value::as_object) {
            for key in models.keys() {
                if !model_keys.contains(key) {
                    model_keys.push(key.clone());
                }
            }
        }
    }
    model_keys.sort();

    let mut models = Vec::new();
    for key in model_keys {
        if let Some(model) = extract_model(id, &key, merged, files, generation) {
            models.push(model);
        }
    }

    let runtime = classify_runtime(id, package.as_deref(), base_url.as_deref());

    Some(ProviderInfo {
        id: id.to_string(),
        generation,
        runtime,
        package,
        base_url,
        base_url_resolution: resolution,
        base_url_source,
        models,
        source,
    })
}

fn extract_model(
    provider_id: &str,
    key: &str,
    merged: &Value,
    files: &[LoadedConfigFile],
    provider_generation: ProviderGeneration,
) -> Option<ModelInfo> {
    let model_paths = model_candidate_paths(provider_id, key);
    let model_value = first_present(merged, &model_paths)?;
    let source = find_source(files, &model_paths)?;

    let model_id = first_present(
        merged,
        &[
            s(&["providers", provider_id, "models", key, "modelID"]),
            s(&["provider", provider_id, "models", key, "id"]),
            s(&["providers", provider_id, "models", key, "id"]),
            s(&["provider", provider_id, "models", key, "modelID"]),
        ],
    )
    .and_then(Value::as_str)
    .map(str::to_string);

    let name = first_present(merged, &leaf_candidate_paths(provider_id, key, &["name"]))
        .and_then(Value::as_str)
        .map(str::to_string);

    let context = first_present(
        merged,
        &leaf_candidate_paths(provider_id, key, &["limit", "context"]),
    )
    .and_then(Value::as_u64);
    let input = first_present(
        merged,
        &leaf_candidate_paths(provider_id, key, &["limit", "input"]),
    )
    .and_then(Value::as_u64);
    let output = first_present(
        merged,
        &leaf_candidate_paths(provider_id, key, &["limit", "output"]),
    )
    .and_then(Value::as_u64);

    let mut leaf_sources = BTreeMap::new();
    for field in ["context", "input", "output"] {
        if let Some(src) = find_source(
            files,
            &leaf_candidate_paths(provider_id, key, &["limit", field]),
        ) {
            leaf_sources.insert(field.to_string(), src);
        }
    }

    // Tool declaration across all known spellings.
    let tool_candidates: Vec<(String, Vec<Vec<String>>)> = vec![
        (
            "capabilities.tools".to_string(),
            leaf_candidate_paths(provider_id, key, &["capabilities", "tools"]),
        ),
        (
            "tool_call".to_string(),
            leaf_candidate_paths(provider_id, key, &["tool_call"]),
        ),
        (
            "tools".to_string(),
            leaf_candidate_paths(provider_id, key, &["tools"]),
        ),
    ];
    let mut tools_declared = None;
    let mut tools_key = None;
    for (label, paths) in &tool_candidates {
        if let Some(v) = first_present(merged, paths) {
            if let Some(b) = v.as_bool() {
                tools_declared = Some(b);
                tools_key = Some(label.clone());
                break;
            }
        }
    }

    // Unknown keys for the generation that actually defines the model.
    let known: &[&str] = match provider_generation {
        ProviderGeneration::V2 => V2_MODEL_KEYS,
        ProviderGeneration::Legacy => LEGACY_MODEL_KEYS,
        ProviderGeneration::Mixed => {
            // When mixed, accept the union to avoid false positives.
            &[]
        }
    };
    let mut unknown_keys = Vec::new();
    if let Some(obj) = model_value.as_object() {
        if provider_generation == ProviderGeneration::Mixed {
            // Union check.
            for k in obj.keys() {
                let lower = k.to_ascii_lowercase();
                if !LEGACY_MODEL_KEYS.contains(&lower.as_str())
                    && !V2_MODEL_KEYS.contains(&lower.as_str())
                {
                    unknown_keys.push(k.clone());
                }
            }
        } else {
            for k in obj.keys() {
                if !known.contains(&k.to_ascii_lowercase().as_str()) {
                    unknown_keys.push(k.clone());
                }
            }
        }
    }

    Some(ModelInfo {
        key: key.to_string(),
        model_id,
        name,
        context_limit: context,
        input_limit: input,
        output_limit: output,
        tools_declared,
        tools_key,
        source,
        leaf_sources,
        unknown_keys,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opencode::paths::ConfigLayer;
    use std::io::Write;

    fn candidate(path: PathBuf, layer: ConfigLayer, precedence: u16) -> ConfigCandidate {
        ConfigCandidate {
            path,
            layer,
            precedence,
            exists: true,
        }
    }

    fn write_config(dir: &Path, name: &str, content: &str) -> PathBuf {
        let path = dir.join(name);
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(content.as_bytes()).unwrap();
        path
    }

    #[test]
    fn parses_legacy_provider_shape_with_comments() {
        let tmp = tempfile::tempdir().unwrap();
        let path = write_config(
            tmp.path(),
            "opencode.jsonc",
            r#"{
              // global default
              "model": "ollama/gpt-oss:20b",
              "provider": {
                "ollama": {
                  "npm": "@ai-sdk/openai-compatible",
                  "options": { "baseURL": "http://localhost:11434/v1" },
                  "models": {
                    "gpt-oss:20b": {
                      "name": "GPT-OSS",
                      "tools": true,
                      "limit": { "context": 8192, "output": 2048 }
                    }
                  }
                }
              }
            }"#,
        );
        let cand = candidate(path, ConfigLayer::Global, 100);
        let files = load_files(&[cand]);
        assert!(files[0].report.parsed, "{:?}", files[0].report.error);
        let merged = merge_files(&files);
        let mut lim = Vec::new();
        let eff = extract_effective(&merged, &files, &mut lim);
        assert_eq!(
            eff.default_model.as_ref().unwrap().provider.as_deref(),
            Some("ollama")
        );
        let prov = &eff.providers[0];
        assert_eq!(prov.id, "ollama");
        assert_eq!(prov.generation, ProviderGeneration::Legacy);
        assert_eq!(prov.runtime, ProviderRuntime::OllamaCompatible);
        // The configured value is retained verbatim (including /v1); the
        // Ollama client normalizes it when connecting.
        assert_eq!(prov.base_url.as_deref(), Some("http://localhost:11434/v1"));
        let model = &prov.models[0];
        assert_eq!(model.context_limit, Some(8192));
        assert_eq!(model.output_limit, Some(2048));
        assert_eq!(model.tools_declared, Some(true));
        assert_eq!(model.tools_key.as_deref(), Some("tools"));
        assert!(model.unknown_keys.contains(&"tools".to_string()));
        assert_eq!(
            model.leaf_sources["context"].pointer,
            "/provider/ollama/models/gpt-oss:20b/limit/context"
        );
    }

    #[test]
    fn parses_v2_providers_shape() {
        let tmp = tempfile::tempdir().unwrap();
        let path = write_config(
            tmp.path(),
            "opencode.json",
            r#"{
              "model": "ollama/qwen3:8b",
              "providers": {
                "ollama": {
                  "settings": { "baseURL": "http://127.0.0.1:11434/v1" },
                  "models": {
                    "qwen3:8b": {
                      "modelID": "qwen3:8b",
                      "capabilities": { "tools": true },
                      "limit": { "context": 32768, "input": 30000, "output": 2048 }
                    }
                  }
                }
              }
            }"#,
        );
        let files = load_files(&[candidate(path, ConfigLayer::Global, 100)]);
        let merged = merge_files(&files);
        let mut lim = Vec::new();
        let eff = extract_effective(&merged, &files, &mut lim);
        let model = &eff.providers[0].models[0];
        assert_eq!(model.context_limit, Some(32768));
        assert_eq!(model.input_limit, Some(30000));
        assert_eq!(model.tools_key.as_deref(), Some("capabilities.tools"));
        assert!(model.unknown_keys.is_empty());
    }

    #[test]
    fn higher_precedence_overrides_limit_and_source_moves() {
        let tmp = tempfile::tempdir().unwrap();
        let global = write_config(
            tmp.path(),
            "global.json",
            r#"{"provider":{"ollama":{"models":{"m":{"limit":{"context":4096}}}}}}"#,
        );
        let proj_dir = tmp.path().join("proj");
        std::fs::create_dir(&proj_dir).unwrap();
        let project = write_config(
            &proj_dir,
            "opencode.json",
            r#"{"provider":{"ollama":{"models":{"m":{"limit":{"context":16384}}}}}}"#,
        );
        let files = load_files(&[
            candidate(global, ConfigLayer::Global, 100),
            candidate(project.clone(), ConfigLayer::ProjectDirect, 200),
        ]);
        let merged = merge_files(&files);
        let mut lim = Vec::new();
        let eff = extract_effective(&merged, &files, &mut lim);
        let model = &eff.providers[0].models[0];
        assert_eq!(model.context_limit, Some(16384));
        assert_eq!(
            model.leaf_sources["context"].file, project,
            "source must point at the winning file"
        );
    }

    #[test]
    fn parses_buffer_percent_variants() {
        assert_eq!(parse_buffer(&Value::String("25%".into())), Some(0.25));
        assert_eq!(parse_buffer(&serde_json::json!(0.15)), Some(0.15));
        assert_eq!(parse_buffer(&serde_json::json!(25)), Some(0.25));
    }

    #[test]
    fn unresolved_env_substitution_marked() {
        let (_, resolution) = resolve_base_url("http://{env:AGENTFIT_TEST_DEFINITELY_UNSET}/v1");
        assert_eq!(resolution, UrlResolution::Unresolved);
    }
}
