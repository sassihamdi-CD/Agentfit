//! Ollama HTTP API wire types and AgentFit's Ollama report types.
//!
//! Wire structs use permissive defaults because Ollama adds fields across
//! versions. We never treat a missing optional field as proof of a capability.

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------- GET /api/version ----------

#[derive(Debug, Clone, Deserialize)]
pub struct VersionResponse {
    #[serde(default)]
    pub version: String,
}

// ---------- GET /api/tags ----------

#[derive(Debug, Clone, Deserialize)]
pub struct TagsResponse {
    #[serde(default)]
    pub models: Vec<TagModel>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagModel {
    pub name: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub details: Option<ModelDetails>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ModelDetails {
    #[serde(default)]
    pub parent_model: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub family: Option<String>,
    #[serde(default)]
    pub families: Option<Vec<String>>,
    #[serde(default)]
    pub parameter_size: Option<String>,
    #[serde(default)]
    pub quantization_level: Option<String>,
}

// ---------- GET /api/ps ----------

#[derive(Debug, Clone, Deserialize)]
pub struct PsResponse {
    #[serde(default)]
    pub models: Vec<PsModel>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PsModel {
    pub name: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub size_vram: Option<u64>,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub details: Option<ModelDetails>,
    /// Newer Ollama servers expose the allocated context length per running
    /// model. Absent on older versions — never confuse this with the native
    /// training window from `/api/show`.
    #[serde(default)]
    pub context_length: Option<u64>,
}

// ---------- POST /api/show ----------

#[derive(Debug, Clone, Deserialize)]
pub struct ShowResponse {
    #[serde(default)]
    pub modelfile: Option<String>,
    #[serde(default)]
    pub parameters: Option<String>,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub details: Option<ModelDetails>,
    #[serde(default)]
    pub model_info: Option<serde_json::Map<String, Value>>,
    #[serde(default)]
    pub capabilities: Option<Vec<String>>,
}

// ---------- POST /api/chat (tool test) ----------

#[derive(Debug, Clone, Serialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolDefinition>,
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<ChatOptions>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_predict: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolDefinition {
    #[serde(rename = "type")]
    pub kind: String,
    pub function: ToolFunction,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolFunction {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatResponse {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub message: Option<ChatResponseMessage>,
    #[serde(default)]
    pub done: Option<bool>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatResponseMessage {
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub tool_calls: Option<Vec<ToolCall>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToolCall {
    #[serde(default)]
    pub function: Option<ToolCallFunction>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToolCallFunction {
    #[serde(default)]
    pub name: Option<String>,
    /// Ollama normally returns an object; tolerate a JSON-encoded string.
    #[serde(default)]
    pub arguments: Option<Value>,
}

// ---------- AgentFit report types ----------

/// One locally installed model with merged tag + show metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaModelReport {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameter_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quantization: Option<String>,
    /// Capabilities reported by `/api/show` (e.g. `tools`, `completion`).
    pub capabilities: Vec<String>,
    /// Native architecture context window from `model_info.*.context_length`.
    /// This is the model's trained maximum, NOT the currently allocated size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_context: Option<u64>,
    /// `num_ctx` declared in the model's Modelfile/parameters, if present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modelfile_num_ctx: Option<u64>,
    /// False when `/api/show` failed for this model.
    pub details_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_error: Option<String>,
}

/// A model currently loaded in Ollama memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaRunningReport {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_vram_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// Actual allocated context when `/api/ps` exposes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allocated_context: Option<u64>,
    /// Where `allocated_context` came from: `api_ps_context_length` or
    /// `unavailable`.
    pub context_source: String,
}

/// Snapshot of Ollama reachability and inventory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaReport {
    pub reachable: bool,
    /// Whether GET /api/tags succeeded. Model-identity checks are only valid
    /// when this is true; an empty tag list during an outage is not evidence
    /// that a model is absent.
    pub tags_available: bool,
    /// Normalized native API root (no trailing `/`, no `/v1` suffix).
    pub base_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub models: Vec<OllamaModelReport>,
    pub running: Vec<OllamaRunningReport>,
    /// Non-fatal collection errors (e.g. one `/api/show` failure).
    pub errors: Vec<String>,
}

/// Outcome of the harmless synthetic tool-call probe (`agentfit test`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolTestReport {
    pub model: String,
    pub endpoint: String,
    /// True only when the expected tool was called with valid arguments.
    pub ok: bool,
    pub reachable: bool,
    pub tool_call_produced: bool,
    pub function_name_expected: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function_name_actual: Option<String>,
    pub name_matches: bool,
    pub arguments_present: bool,
    pub arguments_valid_json: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
    pub required_arguments: Vec<String>,
    pub missing_arguments: Vec<String>,
    pub required_arguments_present: bool,
    pub timed_out: bool,
    /// Stable error kind: `connect`, `timeout`, `http_status`, `api_error`,
    /// `decode`, `no_tool_call`, `bad_arguments`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    pub duration_ms: u64,
    /// Capabilities from `/api/show`, fetched as supporting evidence.
    pub capabilities_from_show: Vec<String>,
    /// Explicit scope boundary: this tests Ollama's native `/api/chat`, not
    /// OpenCode's runtime/provider adapter.
    pub scope_notice: String,
}
