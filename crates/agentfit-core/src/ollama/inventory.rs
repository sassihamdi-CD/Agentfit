//! Collects the full Ollama inventory (version, tags, running models and
//! per-model metadata) and extracts context facts without conflating the
//! native window with the allocated runtime context.

use std::time::Duration;

use serde_json::{Map, Value};

use super::client::OllamaClient;
use super::types::{ModelArch, OllamaModelReport, OllamaReport, OllamaRunningReport};

/// Collect a complete [`OllamaReport`]. Collection errors are captured in the
/// report instead of aborting the doctor run.
pub async fn collect_report(
    client: &OllamaClient,
    request_timeout: Duration,
    show_timeout: Duration,
) -> OllamaReport {
    collect_report_with_progress(client, request_timeout, show_timeout, None).await
}

/// Progress-aware variant used by interactive front-ends.
pub async fn collect_report_with_progress(
    client: &OllamaClient,
    request_timeout: Duration,
    show_timeout: Duration,
    progress: Option<&dyn crate::progress::Progress>,
) -> OllamaReport {
    use crate::progress::Stage;
    let emit = |stage: Stage| {
        if let Some(p) = progress {
            p.stage(stage);
        }
    };

    let base_url = client.base_url().to_string();
    let mut errors = Vec::new();
    let mut answered = false;

    // Version is the lightest reachability probe.
    emit(Stage::OllamaVersion);
    let version = match client.version(request_timeout).await {
        Ok(v) => {
            answered = true;
            Some(v.version)
        }
        Err(e) => {
            errors.push(format!("/api/version: {} ({})", e, e.kind()));
            None
        }
    };

    // Installed model list.
    emit(Stage::InstalledModels);
    let mut tags_available = false;
    let tags = match client.tags(request_timeout).await {
        Ok(t) => {
            answered = true;
            tags_available = true;
            t.models
        }
        Err(e) => {
            errors.push(format!("/api/tags: {} ({})", e, e.kind()));
            Vec::new()
        }
    };

    // Per-model metadata (native context, capabilities, Modelfile num_ctx).
    let mut models = Vec::with_capacity(tags.len());
    for tag in tags {
        if let Some(p) = progress {
            p.detail(format!("Inspecting {} metadata", tag.name));
        }
        let mut report = OllamaModelReport {
            name: tag.name.clone(),
            digest: tag.digest,
            size_bytes: tag.size,
            family: tag.details.as_ref().and_then(|d| d.family.clone()),
            parameter_size: tag.details.as_ref().and_then(|d| d.parameter_size.clone()),
            quantization: tag
                .details
                .as_ref()
                .and_then(|d| d.quantization_level.clone()),
            capabilities: Vec::new(),
            native_context: None,
            modelfile_num_ctx: None,
            arch: None,
            context: None,
            details_available: false,
            show_error: None,
        };

        match client.show(&tag.name, show_timeout).await {
            Ok(show) => {
                report.details_available = true;
                report.capabilities = show.capabilities.clone().unwrap_or_default();
                let arch_name = show
                    .model_info
                    .as_ref()
                    .and_then(|info| info.get("general.architecture"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Some(info) = show.model_info.as_ref() {
                    report.native_context = extract_native_context(info, arch_name.as_deref());
                    report.arch = Some(extract_arch(info, arch_name.as_deref()));
                }
                report.modelfile_num_ctx =
                    extract_num_ctx(show.modelfile.as_deref(), show.parameters.as_deref());
            }
            Err(e) => {
                report.show_error = Some(format!("{} ({})", e, e.kind()));
                errors.push(format!("/api/show {}: {} ({})", tag.name, e, e.kind()));
            }
        }
        models.push(report);
    }

    // Running models and their allocated context.
    emit(Stage::RunningContext);
    let running = match client.ps(request_timeout).await {
        Ok(p) => {
            answered = true;
            p.models
                .into_iter()
                .map(|m| OllamaRunningReport {
                    name: m.name,
                    size_vram_bytes: m.size_vram,
                    expires_at: m.expires_at,
                    allocated_context: m.context_length,
                    context_source: if m.context_length.is_some() {
                        "api_ps_context_length".to_string()
                    } else {
                        "unavailable".to_string()
                    },
                })
                .collect()
        }
        Err(e) => {
            errors.push(format!("/api/ps: {} ({})", e, e.kind()));
            Vec::new()
        }
    };

    // A server that answers with an HTTP error still counts as reachable;
    // only connect/timeout failures on every endpoint leave it false.
    let reachable = answered
        || errors
            .iter()
            .any(|e| e.contains("http_status") || e.contains("api_error") || e.contains("decode"));

    OllamaReport {
        reachable,
        tags_available,
        base_url,
        version,
        models,
        running,
        errors,
    }
}

/// Extract the model's *native* context window from `/api/show` model_info.
///
/// Preference order:
/// 1. `{architecture}.context_length` (e.g. `llama.context_length`)
/// 2. any key ending in `.context_length`
/// 3. a bare `context_length`
pub fn extract_native_context(
    info: &Map<String, Value>,
    architecture: Option<&str>,
) -> Option<u64> {
    let positive_u64 = |v: &Value| v.as_u64().filter(|n| *n > 0);

    if let Some(arch) = architecture {
        if let Some(v) = info.get(&format!("{arch}.context_length")) {
            if let Some(n) = positive_u64(v) {
                return Some(n);
            }
        }
    }

    let mut fallback: Option<u64> = None;
    for (key, value) in info {
        if key.ends_with(".context_length") {
            if let Some(n) = positive_u64(value) {
                // Prefer the architecture-prefixed entry if present; otherwise
                // remember the first candidate.
                if key.starts_with("general.") {
                    continue;
                }
                return Some(n);
            }
        }
        if key == "context_length" {
            fallback = positive_u64(value);
        }
    }
    fallback
}

/// Extract architecture parameters used for KV-cache size estimation.
/// Missing fields stay `None`; callers must not invent them.
pub fn extract_arch(info: &Map<String, Value>, architecture: Option<&str>) -> ModelArch {
    let prefixed = |field: &str| -> Option<u64> {
        let arch = architecture?;
        info.get(&format!("{arch}.{field}"))?.as_u64()
    };
    let any_suffix = |suffix: &str| -> Option<u64> {
        for (key, value) in info {
            if key.ends_with(suffix) {
                if let Some(n) = value.as_u64() {
                    return Some(n);
                }
            }
        }
        None
    };

    let architecture = architecture.map(str::to_string).or_else(|| {
        info.get("general.architecture")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    let block_count = prefixed("block_count").or_else(|| any_suffix(".block_count"));
    let attention_heads =
        prefixed("attention.head_count").or_else(|| any_suffix(".attention.head_count"));
    let kv_heads = prefixed("attention.head_count_kv")
        .or_else(|| any_suffix(".attention.head_count_kv"))
        .or(attention_heads);
    let embedding_length = prefixed("embedding_length").or_else(|| any_suffix(".embedding_length"));
    let explicit_head_dim =
        prefixed("attention.key_length").or_else(|| any_suffix(".attention.key_length"));
    let head_dim = explicit_head_dim.or_else(|| match (embedding_length, attention_heads) {
        (Some(emb), Some(heads)) if heads > 0 => Some(emb / heads),
        _ => None,
    });

    ModelArch {
        architecture,
        block_count,
        attention_heads,
        kv_heads,
        embedding_length,
        head_dim,
    }
}

/// Parse `num_ctx` from a Modelfile (`PARAMETER num_ctx 8192`) or from the
/// formatted `parameters` field (`num_ctx    8192`).
pub fn extract_num_ctx(modelfile: Option<&str>, parameters: Option<&str>) -> Option<u64> {
    for source in [parameters, modelfile].into_iter().flatten() {
        if let Some(n) = parse_num_ctx_text(source) {
            return Some(n);
        }
    }
    None
}

fn parse_num_ctx_text(text: &str) -> Option<u64> {
    for raw_line in text.lines() {
        let mut line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Case-insensitive `PARAMETER` prefix used in Modelfiles.
        if line
            .get(.."PARAMETER".len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("PARAMETER"))
        {
            line = line["PARAMETER".len()..].trim_start();
        }

        // Accept `num_ctx 8192`, `num_ctx=8192`, with optional inline comment.
        let lower = line.to_ascii_lowercase();
        if !lower.starts_with("num_ctx") {
            continue;
        }
        let after = &line["num_ctx".len()..];
        let after = after.trim_start_matches([' ', '\t', '=', ':']);
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u64>() {
            if n > 0 {
                return Some(n);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_context_prefers_architecture_key() {
        let info = serde_json::from_value(json!({
            "general.architecture": "llama",
            "llama.context_length": 8192,
            "qwen2.context_length": 32768
        }))
        .unwrap();
        assert_eq!(extract_native_context(&info, Some("llama")), Some(8192));
    }

    #[test]
    fn native_context_falls_back_to_any_prefixed_key() {
        let info = serde_json::from_value(json!({
            "gemma3.context_length": 131072
        }))
        .unwrap();
        assert_eq!(extract_native_context(&info, None), Some(131072));
    }

    #[test]
    fn native_context_ignores_zero_and_general() {
        let info = serde_json::from_value(json!({
            "general.context_length": 0,
            "context_length": 4096
        }))
        .unwrap();
        assert_eq!(extract_native_context(&info, Some("general")), Some(4096));
    }

    #[test]
    fn parses_num_ctx_from_modelfile() {
        let mf = "FROM /blob\nPARAMETER num_ctx 16384\nPARAMETER stop \"x\"\n";
        assert_eq!(extract_num_ctx(Some(mf), None), Some(16384));
    }

    #[test]
    fn parses_num_ctx_from_parameters_column_format() {
        let params = "num_ctx                       8192\nstop                          \"</s>\"\n";
        assert_eq!(extract_num_ctx(None, Some(params)), Some(8192));
    }

    #[test]
    fn parameters_field_wins_over_modelfile_when_first() {
        let params = "num_ctx 4096\n";
        let mf = "PARAMETER num_ctx 9999\n";
        assert_eq!(extract_num_ctx(Some(mf), Some(params)), Some(4096));
    }

    #[test]
    fn parses_equals_form() {
        assert_eq!(parse_num_ctx_text("num_ctx=32768"), Some(32768));
    }
}
