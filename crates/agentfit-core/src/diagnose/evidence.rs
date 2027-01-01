//! Shared helpers that join OpenCode model entries to Ollama inventory and
//! locate the exact config leaf a fix should edit.

use std::path::PathBuf;

use crate::identity::ollama_names_match;
use crate::model::{FixProposal, LimitField, ValueBasis};
use crate::ollama::types::{OllamaModelReport, OllamaReport, OllamaRunningReport};
use crate::opencode::config::ModelInfo;

/// The model name actually sent to the provider: explicit `modelID`/`id`
/// override, otherwise the map key.
pub fn sent_model_name(model: &ModelInfo) -> &str {
    model.model_id.as_deref().unwrap_or(model.key.as_str())
}

/// Find an installed Ollama model matching a configured name.
pub fn find_installed<'a>(ollama: &'a OllamaReport, name: &str) -> Option<&'a OllamaModelReport> {
    ollama
        .models
        .iter()
        .find(|m| ollama_names_match(&m.name, name))
}

/// Find a running Ollama model matching a configured name.
pub fn find_running<'a>(ollama: &'a OllamaReport, name: &str) -> Option<&'a OllamaRunningReport> {
    ollama
        .running
        .iter()
        .find(|m| ollama_names_match(&m.name, name))
}

/// Decode a JSON-pointer-like string into path segments.
pub fn parse_pointer(pointer: &str) -> Vec<String> {
    let trimmed = pointer.strip_prefix('/').unwrap_or(pointer);
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split('/')
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"))
        .collect()
}

/// Resolve the file + key path for a limit leaf.
///
/// If the leaf already exists, its own source wins (it may live in a different
/// precedence file than the model object). Otherwise the path is built under
/// the model object's source so the editor can create the `limit` object.
pub fn limit_target(
    model: &ModelInfo,
    provider_id: &str,
    field: LimitField,
) -> (PathBuf, Vec<String>) {
    let field_name = field.as_str();
    if let Some(source) = model.leaf_sources.get(field_name) {
        return (source.file.clone(), parse_pointer(&source.pointer));
    }

    let model_path = parse_pointer(&model.source.pointer);
    // Defensive: if the pointer does not look like .../models/<key>, rebuild.
    let model_path = if model_path.len() >= 4
        && model_path[model_path.len() - 2] == "models"
        && model_path.last().map(String::as_str) == Some(model.key.as_str())
    {
        model_path
    } else {
        let root = if model.source.pointer.starts_with("/providers/") {
            "providers"
        } else {
            "provider"
        };
        vec![
            root.to_string(),
            provider_id.to_string(),
            "models".to_string(),
            model.key.clone(),
        ]
    };

    let mut path = model_path;
    path.push("limit".to_string());
    path.push(field_name.to_string());
    (model.source.file.clone(), path)
}

/// Build a fix proposal for one limit field.
pub fn make_limit_fix(
    rule_id: &str,
    model: &ModelInfo,
    provider_id: &str,
    field: LimitField,
    value: u64,
    basis: ValueBasis,
    caveat: Option<String>,
) -> FixProposal {
    let (file, path) = limit_target(model, provider_id, field);
    FixProposal {
        rule_id: rule_id.to_string(),
        file,
        path,
        field,
        value,
        basis,
        caveat,
    }
}

/// Context facts joined from `/api/show` and `/api/ps`.
#[derive(Debug, Clone, Default)]
pub struct ContextEvidence {
    pub native: Option<u64>,
    pub modelfile_num_ctx: Option<u64>,
    pub running_ctx: Option<u64>,
}

impl ContextEvidence {
    pub fn gather(
        installed: Option<&OllamaModelReport>,
        running: Option<&OllamaRunningReport>,
    ) -> Self {
        ContextEvidence {
            native: installed.and_then(|m| m.native_context),
            modelfile_num_ctx: installed.and_then(|m| m.modelfile_num_ctx),
            running_ctx: running.and_then(|r| r.allocated_context),
        }
    }

    /// Best conservative value AgentFit is willing to write into OpenCode:
    /// the actual allocation if known, else the Modelfile default, else the
    /// native window (with a caveat that Ollama must allocate it).
    pub fn proposed_value(&self) -> Option<(u64, ValueBasis, Option<String>)> {
        if let Some(ctx) = self.running_ctx {
            return Some((ctx, ValueBasis::RunningContext, None));
        }
        if let Some(ctx) = self.modelfile_num_ctx {
            return Some((ctx, ValueBasis::ModelfileNumCtx, None));
        }
        if let Some(ctx) = self.native {
            return Some((
                ctx,
                ValueBasis::NativeContext,
                Some(
                    "Value is the model's native window, but Ollama's runtime num_ctx was not \
                     observable. Raise Ollama's num_ctx (Modelfile PARAMETER num_ctx or request \
                     options) to at least this value; AgentFit never changes Ollama settings."
                        .to_string(),
                ),
            ));
        }
        None
    }
}
