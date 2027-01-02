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
    /// Ollama thinking toggle. `Some(false/true)` serializes as a JSON bool;
    /// `None` omits the field entirely (auto / server default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub think: Option<bool>,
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

/// Default generation token budget for the tool-call probe.
///
/// Empirically 256 tokens can truncate thinking-capable models before they
/// emit the native call; 1024 gives the response room while staying cheap.
pub const DEFAULT_PROBE_MAX_TOKENS: u32 = 1024;

fn default_probe_max_tokens() -> u32 {
    DEFAULT_PROBE_MAX_TOKENS
}

fn default_think_mode() -> String {
    "off".to_string()
}

/// Three-state probe verdict.
///
/// Truncation (`done_reason = "length"` without a complete valid native call)
/// is [`ProbeOutcome::Inconclusive`], not evidence that the model lacks
/// tool-calling support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProbeOutcome {
    Pass,
    /// Default for reports that predate the explicit `outcome` field; the
    /// authoritative classification is recomputed from `ok`/`error_kind`.
    #[default]
    Fail,
    Inconclusive,
}

impl ProbeOutcome {
    /// Canonical classification from the authoritative report fields.
    ///
    /// `ok` means a complete valid native call; `truncated` is the stable
    /// error category preserved for compatibility.
    pub fn derive(ok: bool, error_kind: Option<&str>) -> Self {
        if ok {
            ProbeOutcome::Pass
        } else if error_kind == Some("truncated") {
            ProbeOutcome::Inconclusive
        } else {
            ProbeOutcome::Fail
        }
    }

    /// Upper-case label used by text/CLI/TUI output.
    pub fn label(self) -> &'static str {
        match self {
            ProbeOutcome::Pass => "PASS",
            ProbeOutcome::Fail => "FAIL",
            ProbeOutcome::Inconclusive => "INCONCLUSIVE",
        }
    }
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
    /// Ollama's stop reason: `stop`, `length`, `tool_calls`, ...
    #[serde(default)]
    pub done_reason: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    /// Prompt tokens evaluated (context actually consumed by the prompt).
    #[serde(default)]
    pub prompt_eval_count: Option<u64>,
    /// Tokens generated by the model.
    #[serde(default)]
    pub eval_count: Option<u64>,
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

/// Architecture parameters relevant to KV-cache memory estimation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelArch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attention_heads: Option<u64>,
    /// Key/value heads (GQA); equals attention heads when not grouped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kv_heads: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding_length: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_dim: Option<u64>,
}

/// Memory facts used to reason about a larger context allocation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContextMemory {
    /// Model weights size from /api/tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_size_bytes: Option<u64>,
    /// VRAM resident size from /api/ps (0 when fully CPU-offloaded).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_vram_bytes: Option<u64>,
    pub system_total_memory_bytes: u64,
    pub system_available_memory_bytes: u64,
    /// True when /api/ps reports the model fully on CPU (size_vram == 0).
    pub fully_cpu: bool,
}

/// How safe a context increase appears from available evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextIncreaseAssessment {
    /// Already at/above the native window; no increase possible.
    NotApplicable,
    /// Enough headroom for the estimated extra KV cache.
    ProbablySafe,
    /// Headroom uncertain (e.g. GPU VRAM free space not observable).
    Uncertain,
    /// Estimated extra memory exceeds conservative headroom.
    MemoryConstrained,
}

/// Evidence-based explanation of the context allocation and increase safety.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextFacts {
    /// Native architecture maximum (model_info.*.context_length).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub native_context: Option<u64>,
    /// Explicit num_ctx from Modelfile/parameters, if set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modelfile_num_ctx: Option<u64>,
    /// Actual allocated context from /api/ps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running_context: Option<u64>,
    /// Ollama's built-in default num_ctx applied when no override exists.
    pub ollama_default_num_ctx: u64,
    /// Where the effective allocation was determined:
    /// `modelfile_num_ctx`, `ollama_default_confirmed_by_ps`,
    /// `running_only`, `unknown`.
    pub allocation_source: String,
    /// Human explanation of why the running context has its current value.
    pub explanation: String,
    /// Estimated KV-cache bytes per token in fp16 (upper bound).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kv_bytes_per_token_fp16: Option<u64>,
    /// Estimated KV bytes at the native window (fp16 upper bound).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kv_bytes_native_fp16: Option<u64>,
    /// Estimated KV bytes at the running window (fp16 upper bound).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kv_bytes_running_fp16: Option<u64>,
    /// Estimated extra KV bytes to reach the native window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_kv_bytes_to_native_fp16: Option<u64>,
    pub memory: ContextMemory,
    pub increase_assessment: ContextIncreaseAssessment,
    pub increase_reasons: Vec<String>,
    /// Always-present caveat: the KV figure is a heuristic upper bound, the
    /// native window is a ceiling not a recommendation, and "probably safe"
    /// is not a guarantee.
    pub estimate_disclaimer: String,
    /// Manual remediation; AgentFit never changes Ollama settings.
    pub recommended_action: String,
}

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
    /// Architecture parameters used for KV estimation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<ModelArch>,
    /// Evidence-based allocation/memory explanation (enriched by the engine).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextFacts>,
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

/// A tool call the model serialized into message content instead of the
/// native `message.tool_calls` channel (a template/parser mismatch).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentEncodedCall {
    /// Always true when this struct is present.
    pub detected: bool,
    /// `bare_json`, `tool_call_tags`, `json_fence` or `openai_envelope`.
    pub format: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
    pub arguments_valid_json: bool,
    pub name_matches: bool,
    pub required_arguments_present: bool,
    pub missing_arguments: Vec<String>,
    /// Why this matters: Ollama/OpenCode only recognize native tool_calls.
    pub explanation: String,
}

/// Outcome of the harmless synthetic tool-call probe (`agentfit test`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolTestReport {
    pub model: String,
    pub endpoint: String,
    /// True only when the expected tool was called through the native channel
    /// with valid arguments.
    pub ok: bool,
    /// Explicit tri-state verdict (`pass` / `fail` / `inconclusive`) populated
    /// by current runtime probes. `None` when deserializing a legacy report
    /// that predates this field; consumers should use
    /// [`ToolTestReport::verdict`], which stays authoritative from
    /// `ok`/`error_kind`.
    #[serde(default)]
    pub outcome: Option<ProbeOutcome>,
    pub reachable: bool,
    /// True when exactly one valid NATIVE message.tool_calls entry was produced.
    pub tool_call_produced: bool,
    /// Number of native `message.tool_calls` entries returned (0, 1 or more).
    pub native_tool_call_count: usize,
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
    /// Stable failure category. In addition to transport kinds
    /// (`connect`, `timeout`, `http_status`, `api_error`, `decode`), the
    /// no-native-call family is split into `tool_call_in_content`,
    /// `model_declined`, `empty_response`, `truncated`, plus
    /// `wrong_function_name`, `bad_arguments`, `missing_required_arguments`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// Effective `options.num_predict` used for this probe.
    #[serde(default = "default_probe_max_tokens")]
    pub max_tokens: u32,
    /// Effective thinking mode: `"off"`, `"on"` or `"auto"` (field omitted
    /// from the request for `auto`).
    #[serde(default = "default_think_mode")]
    pub think_mode: String,
    pub duration_ms: u64,
    /// Capabilities from `/api/show`, fetched as supporting evidence.
    pub capabilities_from_show: Vec<String>,
    /// Ollama `done_reason` (`stop`, `length`, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done_reason: Option<String>,
    /// Generated token count (`eval_count`), useful for truncation evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completion_tokens: Option<u64>,
    /// The returned assistant message content, capped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_content: Option<String>,
    /// Present when the model embedded a call inside content text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_encoded_call: Option<ContentEncodedCall>,
    /// Exact request body (verbose mode only, redacted).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_request: Option<String>,
    /// Exact raw response body (verbose mode only, redacted, capped).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_response: Option<String>,
    /// Explicit scope boundary: this tests Ollama's native `/api/chat`, not
    /// OpenCode's runtime/provider adapter.
    pub scope_notice: String,
}

impl ToolTestReport {
    /// Canonical PASS / FAIL / INCONCLUSIVE classification.
    ///
    /// Derived from the authoritative `ok` and `error_kind` fields so reports
    /// deserialized from older JSON (without the explicit `outcome` field)
    /// still classify correctly.
    pub fn verdict(&self) -> ProbeOutcome {
        ProbeOutcome::derive(self.ok, self.error_kind.as_deref())
    }
}
