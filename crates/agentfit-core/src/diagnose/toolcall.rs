//! Phase 3: harmless synthetic tool-calling diagnostic.
//!
//! AgentFit sends a tiny, inert tool definition to Ollama's native
//! `/api/chat` and checks whether the model emits a well-formed NATIVE tool
//! call. It never executes the tool or any system command. This tests
//! **direct Ollama capability**, not the OpenCode provider/runtime adapter.
//!
//! A key distinction handled here: some small models (e.g. qwen2.5-coder:3b
//! via certain templates) understand the tool but serialize the call as JSON
//! inside `message.content` instead of populating `message.tool_calls`. That is
//! reported as the distinct `tool_call_in_content` category rather than a
//! generic "no tool call".

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::ollama::client::{OllamaClient, OllamaError};
use crate::ollama::types::{
    ChatMessage, ChatOptions, ChatRequest, ChatResponse, ContentEncodedCall,
    DEFAULT_PROBE_MAX_TOKENS, ProbeOutcome, ToolCall, ToolDefinition, ToolFunction, ToolTestReport,
};
use crate::redact::redact_secrets;

/// Name of the synthetic function offered to the model.
pub const PROBE_TOOL_NAME: &str = "agentfit_ping";
/// Argument the probe requires.
pub const PROBE_REQUIRED_ARG: &str = "message";

/// Ollama thinking mode for the probe request.
///
/// Maps to the top-level `think` field of `/api/chat`:
/// - [`ThinkMode::Off`]  → `"think": false` (AgentFit default)
/// - [`ThinkMode::On`]   → `"think": true`
/// - [`ThinkMode::Auto`] → field omitted, letting Ollama/model defaults apply
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThinkMode {
    #[default]
    Off,
    On,
    Auto,
}

impl ThinkMode {
    /// Parse the CLI value (`off` / `on` / `auto`, case-insensitive).
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" => Ok(ThinkMode::Off),
            "on" | "true" | "1" => Ok(ThinkMode::On),
            "auto" | "default" => Ok(ThinkMode::Auto),
            other => Err(format!(
                "invalid think mode '{other}': expected off, on or auto"
            )),
        }
    }

    /// Stable lowercase label used in reports and CLI help.
    pub fn as_str(self) -> &'static str {
        match self {
            ThinkMode::Off => "off",
            ThinkMode::On => "on",
            ThinkMode::Auto => "auto",
        }
    }

    /// JSON value for the `think` field; `None` means omit it.
    fn request_value(self) -> Option<bool> {
        match self {
            ThinkMode::Off => Some(false),
            ThinkMode::On => Some(true),
            ThinkMode::Auto => None,
        }
    }
}

/// User-configurable probe settings with safe defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeOptions {
    /// `options.num_predict` generation cap (must be positive).
    pub max_tokens: u32,
    /// Thinking toggle mode.
    pub think: ThinkMode,
}

impl Default for ProbeOptions {
    fn default() -> Self {
        Self {
            max_tokens: DEFAULT_PROBE_MAX_TOKENS,
            think: ThinkMode::Off,
        }
    }
}

impl ProbeOptions {
    /// Validate user-supplied options.
    pub fn validated(max_tokens: u32, think: ThinkMode) -> Result<Self, String> {
        if max_tokens == 0 {
            return Err("max-tokens must be a positive integer (>= 1)".to_string());
        }
        Ok(Self { max_tokens, think })
    }
}

/// Explicit scope boundary attached to every tool test report.
pub const SCOPE_NOTICE: &str = "This probes Ollama's native /api/chat endpoint only. It does not test the OpenCode provider adapter, prompt templating inside OpenCode, or end-to-end agent tool execution.";

/// Cap raw verbose dumps so reports stay small.
const RAW_CAP_CHARS: usize = 20_000;
/// Cap the content excerpt stored in the structured report.
const CONTENT_EXCERPT_CHARS: usize = 1_200;

/// Build the fixed, harmless probe request with default [`ProbeOptions`].
///
/// Preserved for existing callers; new code should use
/// [`build_probe_request_with_options`].
pub fn build_probe_request(model: &str) -> ChatRequest {
    build_probe_request_with_options(model, ProbeOptions::default())
}

/// Build the probe request with explicit generation/thinking options.
///
/// The synthetic tool definition, required argument, `temperature = 0` and
/// `stream = false` are fixed by the diagnostic contract and are not
/// user-configurable.
pub fn build_probe_request_with_options(model: &str, options: ProbeOptions) -> ChatRequest {
    ChatRequest {
        model: model.to_string(),
        messages: vec![ChatMessage {
            role: "user".to_string(),
            // The explicit single-call contract empirically yields the
            // cleanest arguments on small Qwen models; the "no prose" clause
            // discourages a parallel text answer. The root cause of content
            // encoded calls is template adherence, not this wording.
            content: format!(
                "Connectivity check: call the `{PROBE_TOOL_NAME}` function exactly once with the \
                 argument `{PROBE_REQUIRED_ARG}` set to the string \"agentfit-ok\". \
                 Do not run any other tool and do not answer with prose."
            ),
        }],
        tools: vec![ToolDefinition {
            kind: "function".to_string(),
            function: ToolFunction {
                name: PROBE_TOOL_NAME.to_string(),
                description: "Record a harmless connectivity ping emitted by AgentFit. \
                              This function performs no action and accesses no system resources."
                    .to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        PROBE_REQUIRED_ARG: {
                            "type": "string",
                            "description": "Fixed ping message, expected to be 'agentfit-ok'."
                        }
                    },
                    "required": [PROBE_REQUIRED_ARG]
                }),
            },
        }],
        stream: false,
        think: options.think.request_value(),
        options: Some(ChatOptions {
            temperature: Some(0.0),
            num_predict: Some(options.max_tokens as i64),
        }),
    }
}

/// Evidence for a tool call embedded in assistant content text.
#[derive(Debug, Clone)]
pub struct ContentCallEvidence {
    pub format: String,
    pub name: Option<String>,
    pub arguments: Option<Value>,
    pub arguments_valid_json: bool,
    pub name_matches: bool,
    pub required_present: bool,
    pub missing: Vec<String>,
}

/// Result of validating the model's response against the probe contract.
#[derive(Debug, Clone)]
pub struct ToolCallValidation {
    /// True only when exactly one NATIVE message.tool_calls entry exists.
    pub produced: bool,
    /// Number of native tool-call entries in the response.
    pub native_count: usize,
    pub actual_name: Option<String>,
    pub name_matches: bool,
    pub arguments_present: bool,
    pub arguments_valid_json: bool,
    pub arguments: Option<Value>,
    pub missing_arguments: Vec<String>,
    pub required_present: bool,
    pub ok: bool,
    pub error_kind: Option<String>,
    pub detail: Option<String>,
    pub content: Option<String>,
    pub done_reason: Option<String>,
    pub completion_tokens: Option<u64>,
    pub content_call: Option<ContentCallEvidence>,
}

/// Validate an Ollama chat response against the synthetic tool contract.
pub fn validate_response(response: &ChatResponse, required: &[&str]) -> ToolCallValidation {
    let message = response.message.as_ref();
    let content = message.and_then(|m| m.content.clone());
    let done_reason = response.done_reason.clone();
    let completion_tokens = response.eval_count;

    let native_calls: Option<&Vec<ToolCall>> = message.and_then(|m| m.tool_calls.as_ref());
    let native_count = native_calls.map(|calls| calls.len()).unwrap_or(0);

    // Zero native calls: look for a call serialized into content instead.
    if native_count == 0 {
        let content_call = content
            .as_deref()
            .and_then(|text| detect_content_call(text, required));

        let (error_kind, detail) = classify_no_native_call(
            content.as_deref(),
            done_reason.as_deref(),
            content_call.as_ref(),
        );

        return ToolCallValidation {
            produced: false,
            native_count: 0,
            actual_name: content_call.as_ref().and_then(|c| c.name.clone()),
            name_matches: content_call
                .as_ref()
                .map(|c| c.name_matches)
                .unwrap_or(false),
            arguments_present: content_call
                .as_ref()
                .map(|c| c.arguments.is_some())
                .unwrap_or(false),
            arguments_valid_json: content_call
                .as_ref()
                .map(|c| c.arguments_valid_json)
                .unwrap_or(false),
            arguments: content_call.as_ref().and_then(|c| c.arguments.clone()),
            missing_arguments: content_call
                .as_ref()
                .map(|c| c.missing.clone())
                .unwrap_or_else(|| required.iter().map(|s| s.to_string()).collect()),
            required_present: content_call
                .as_ref()
                .map(|c| c.required_present)
                .unwrap_or(false),
            ok: false,
            error_kind: Some(error_kind.to_string()),
            detail,
            content,
            done_reason,
            completion_tokens,
            content_call,
        };
    }

    // Multiple native calls: the probe contract requires exactly one. Reject
    // even when the first call is valid (valid-plus-invalid combinations too).
    if native_count > 1 {
        let names: Vec<String> = native_calls
            .into_iter()
            .flatten()
            .filter_map(|c| c.function.as_ref().and_then(|f| f.name.clone()))
            .collect();
        let first_name = names.first().cloned();
        let detail = format!(
            "Expected exactly 1 native tool call but the model returned {native_count} \
             (names: {}). The synthetic probe accepts a single call; multiple calls are \
             treated as a failure even if one looks valid.",
            if names.is_empty() {
                "<unnamed>".to_string()
            } else {
                names.join(", ")
            }
        );
        return ToolCallValidation {
            produced: false,
            native_count,
            actual_name: first_name,
            name_matches: false,
            arguments_present: false,
            arguments_valid_json: false,
            arguments: None,
            missing_arguments: required.iter().map(|s| s.to_string()).collect(),
            required_present: false,
            ok: false,
            error_kind: Some("multiple_tool_calls".to_string()),
            detail: Some(detail),
            content,
            done_reason,
            completion_tokens,
            content_call: None,
        };
    }

    // Exactly one native call.
    let call = native_calls
        .and_then(|calls| calls.first())
        .expect("native_count == 1");

    let function = call.function.as_ref();
    let actual_name = function.and_then(|f| f.name.clone());
    let name_matches = actual_name.as_deref() == Some(PROBE_TOOL_NAME);

    let raw_arguments = function.and_then(|f| f.arguments.clone());
    let (arguments, arguments_present, arguments_valid_json, argument_error) =
        normalize_arguments(raw_arguments);

    let mut missing = Vec::new();
    if let Some(obj) = arguments.as_ref().and_then(Value::as_object) {
        for req in required {
            match obj.get(*req) {
                Some(Value::Null) | None => missing.push((*req).to_string()),
                Some(_) => {}
            }
        }
    } else {
        for req in required {
            missing.push((*req).to_string());
        }
    }
    let required_present = missing.is_empty();

    let ok = name_matches && arguments_valid_json && required_present;

    // A response cut off at the token limit that does NOT contain a complete
    // valid native call is INCONCLUSIVE: the model may be capable but ran out
    // of generation budget. This must not be reported as a definitive
    // wrong-name / bad-arguments / missing-argument failure. A complete valid
    // call above still yields `ok == true` and passes.
    let truncated = !ok && done_reason.as_deref() == Some("length");

    let error_kind = if ok {
        None
    } else if truncated {
        Some("truncated".to_string())
    } else if !arguments_valid_json {
        Some("bad_arguments".to_string())
    } else if !name_matches {
        Some("wrong_function_name".to_string())
    } else {
        Some("missing_required_arguments".to_string())
    };

    let detail = if ok {
        None
    } else if truncated {
        Some(
            "Generation stopped at the token limit (done_reason=length) before a complete \
             valid native tool call was produced. This is inconclusive, not proof the model \
             lacks tool-calling support; re-run with a larger --max-tokens budget."
                .to_string(),
        )
    } else if let Some(err) = argument_error {
        Some(err)
    } else if !name_matches {
        Some(format!(
            "expected function '{PROBE_TOOL_NAME}', got '{}'",
            actual_name.clone().unwrap_or_else(|| "<none>".to_string())
        ))
    } else if !missing.is_empty() {
        Some(format!(
            "missing required arguments: {}",
            missing.join(", ")
        ))
    } else {
        None
    };

    ToolCallValidation {
        produced: true,
        native_count: 1,
        actual_name,
        name_matches,
        arguments_present,
        arguments_valid_json,
        arguments,
        missing_arguments: missing,
        required_present,
        ok,
        error_kind,
        detail,
        content,
        done_reason,
        completion_tokens,
        content_call: None,
    }
}

/// Decide the precise failure category when no native tool call exists.
fn classify_no_native_call(
    content: Option<&str>,
    done_reason: Option<&str>,
    content_call: Option<&ContentCallEvidence>,
) -> (&'static str, Option<String>) {
    if let Some(cc) = content_call {
        let mut problems = Vec::new();
        if !cc.name_matches {
            problems.push(format!(
                "name '{}' != '{PROBE_TOOL_NAME}'",
                cc.name.clone().unwrap_or_else(|| "<none>".into())
            ));
        }
        if !cc.arguments_valid_json {
            problems.push("arguments are not valid JSON".into());
        }
        if !cc.missing.is_empty() {
            problems.push(format!("missing args: {}", cc.missing.join(", ")));
        }
        let detail = format!(
            "Model serialized the call into message content ({}) instead of the native \
             tool_calls field; Ollama/OpenCode only execute native calls. {}",
            cc.format,
            if problems.is_empty() {
                "The embedded call itself looks well formed, but the channel is unsupported by the runtime."
                    .to_string()
            } else {
                problems.join("; ")
            }
        );
        return ("tool_call_in_content", Some(detail));
    }

    if done_reason == Some("length") {
        return (
            "truncated",
            Some(
                "Generation stopped at the token limit before a complete tool call was emitted. \
                 This is inconclusive, not proof the model lacks tool-calling support; \
                 re-run with a larger --max-tokens budget."
                    .into(),
            ),
        );
    }

    let text = content.unwrap_or("").trim();
    if text.is_empty() {
        return (
            "empty_response",
            Some("The model returned no tool call and empty content.".into()),
        );
    }

    // Non-empty prose with no embedded call JSON: the model declined or
    // ignored the tool instruction.
    let excerpt: String = text.chars().take(200).collect();
    (
        "model_declined",
        Some(format!(
            "The model answered with text instead of calling the tool: {excerpt:?}"
        )),
    )
}

/// Detect a tool-call object embedded in assistant content.
///
/// Accepts the Qwen `<tool_call>…</tool_call>` wrapper, fenced JSON, bare
/// `{"name":…,"arguments":…}` objects, OpenAI `{"function":…}` envelopes and
/// an arguments-only object containing the required keys.
pub fn detect_content_call(text: &str, required: &[&str]) -> Option<ContentCallEvidence> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (candidate, format) = extract_json_candidate(trimmed)?;
    let value: Value = serde_json::from_str(&candidate).ok()?;

    // Unwrap arrays / OpenAI envelopes.
    let obj = if let Some(arr) = value.as_array() {
        arr.first()?.clone()
    } else {
        value.clone()
    };

    let (name, arguments, envelope) = if let Some(function) = obj.get("function") {
        (
            function
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string),
            function.get("arguments").cloned(),
            "openai_envelope",
        )
    } else {
        (
            obj.get("name").and_then(Value::as_str).map(str::to_string),
            obj.get("arguments").cloned().or_else(|| Some(obj.clone())),
            format.as_str(),
        )
    };

    // Arguments-only object (no name field): only accept if it carries a
    // required key, since we offer exactly one tool.
    let name = match name {
        Some(n) => Some(n),
        None => {
            let looks_like_args = required.iter().any(|k| obj.get(*k).is_some());
            if looks_like_args {
                Some(PROBE_TOOL_NAME.to_string())
            } else {
                return None;
            }
        }
    };

    let (arguments, _present, valid, _err) = normalize_arguments(arguments);
    let mut missing = Vec::new();
    if let Some(map) = arguments.as_ref().and_then(Value::as_object) {
        for req in required {
            if !matches!(map.get(*req), Some(v) if !v.is_null()) {
                missing.push((*req).to_string());
            }
        }
    } else {
        missing.extend(required.iter().map(|s| s.to_string()));
    }
    let name_matches = name.as_deref() == Some(PROBE_TOOL_NAME);
    let required_present = missing.is_empty();

    Some(ContentCallEvidence {
        format: envelope.to_string(),
        name,
        arguments,
        arguments_valid_json: valid,
        name_matches,
        required_present,
        missing,
    })
}

/// Pull the most likely JSON object substring out of content plus a format tag.
fn extract_json_candidate(text: &str) -> Option<(String, String)> {
    // 1. Explicit Qwen tool_call tags.
    if let Some(start) = text.find("<tool_call>") {
        let after = &text[start + "<tool_call>".len()..];
        if let Some(end) = after.find("</tool_call>") {
            return Some((after[..end].trim().to_string(), "tool_call_tags".into()));
        }
    }

    // 2. Fenced code block.
    if text.contains("```") {
        for block in text.split("```") {
            let block = block.trim();
            let block = block.strip_prefix("json").map(str::trim).unwrap_or(block);
            if block.starts_with('{') {
                return Some((block.to_string(), "json_fence".into()));
            }
        }
    }

    // 3. Whole text is JSON.
    if serde_json::from_str::<Value>(text).is_ok() {
        return Some((text.to_string(), "bare_json".into()));
    }

    // 4. First balanced-ish {...} span.
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end > start {
        return Some((text[start..=end].to_string(), "bare_json".into()));
    }
    None
}

/// Ollama normally returns arguments as an object; tolerate a JSON string.
fn normalize_arguments(raw: Option<Value>) -> (Option<Value>, bool, bool, Option<String>) {
    let Some(value) = raw else {
        return (None, false, false, Some("missing arguments".to_string()));
    };
    match value {
        Value::Object(_) => (Some(value), true, true, None),
        Value::String(text) => match serde_json::from_str::<Value>(&text) {
            Ok(parsed) if parsed.is_object() => (Some(parsed), true, true, None),
            Ok(other) => (
                Some(other),
                true,
                false,
                Some("arguments are not an object".into()),
            ),
            Err(e) => (
                None,
                true,
                false,
                Some(format!("arguments are not valid JSON: {e}")),
            ),
        },
        other => (
            Some(other),
            true,
            false,
            Some("arguments are not a JSON object".into()),
        ),
    }
}

fn cap_chars(text: &str, cap: usize) -> String {
    if text.chars().count() <= cap {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(cap).collect();
        format!("{truncated}\n… [truncated by AgentFit]")
    }
}

fn skeleton(
    model: &str,
    endpoint: &str,
    duration_ms: u64,
    capabilities: Vec<String>,
    options: ProbeOptions,
) -> ToolTestReport {
    ToolTestReport {
        model: model.to_string(),
        endpoint: endpoint.to_string(),
        ok: false,
        outcome: Some(ProbeOutcome::Fail),
        reachable: true,
        tool_call_produced: false,
        native_tool_call_count: 0,
        function_name_expected: PROBE_TOOL_NAME.to_string(),
        function_name_actual: None,
        name_matches: false,
        arguments_present: false,
        arguments_valid_json: false,
        arguments: None,
        required_arguments: vec![PROBE_REQUIRED_ARG.to_string()],
        missing_arguments: vec![PROBE_REQUIRED_ARG.to_string()],
        required_arguments_present: false,
        timed_out: false,
        error_kind: None,
        error_message: None,
        max_tokens: options.max_tokens,
        think_mode: options.think.as_str().to_string(),
        duration_ms,
        capabilities_from_show: capabilities,
        done_reason: None,
        completion_tokens: None,
        message_content: None,
        content_encoded_call: None,
        raw_request: None,
        raw_response: None,
        scope_notice: SCOPE_NOTICE.to_string(),
    }
}

/// Run the full probe with default [`ProbeOptions`].
///
/// Preserved for existing callers (doctor, TUI worker, integration tests).
pub async fn run_tool_test(
    client: &OllamaClient,
    model: &str,
    timeout: Duration,
    show_timeout: Duration,
    verbose: bool,
) -> ToolTestReport {
    run_tool_test_with_options(
        client,
        model,
        timeout,
        show_timeout,
        verbose,
        ProbeOptions::default(),
    )
    .await
}

/// Run the full probe against a live client with explicit options.
///
/// When `verbose` is true the (redacted) exact request and raw response bodies
/// are embedded in the report for offline investigation.
#[allow(clippy::too_many_arguments)]
pub async fn run_tool_test_with_options(
    client: &OllamaClient,
    model: &str,
    timeout: Duration,
    show_timeout: Duration,
    verbose: bool,
    options: ProbeOptions,
) -> ToolTestReport {
    let endpoint = format!("{}/api/chat", client.base_url());
    let required = vec![PROBE_REQUIRED_ARG];

    // Supporting evidence: does /api/show advertise tools?
    let capabilities = match client.show(model, show_timeout).await {
        Ok(show) => show.capabilities.unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    let request = build_probe_request_with_options(model, options);
    let raw_request = if verbose {
        Some(redact_secrets(
            &serde_json::to_string_pretty(&request).unwrap_or_default(),
        ))
    } else {
        None
    };

    let chat_started = Instant::now();
    let chat_result = client.chat_raw(&request, timeout).await;
    let duration_ms = chat_started.elapsed().as_millis() as u64;

    match chat_result {
        Ok((response, raw_body)) => {
            let raw_response = if verbose {
                Some(redact_secrets(&cap_chars(&raw_body, RAW_CAP_CHARS)))
            } else {
                None
            };

            // Ollama can return 200 with an `error` field in some versions.
            if let Some(api_error) = response.error.as_ref().filter(|e| !e.is_empty()) {
                let mut report = skeleton(model, &endpoint, duration_ms, capabilities, options);
                report.error_kind = Some("api_error".to_string());
                report.outcome = Some(ProbeOutcome::Fail);
                report.error_message = Some(api_error.clone());
                report.raw_request = raw_request;
                report.raw_response = raw_response;
                report.done_reason = response.done_reason;
                return report;
            }

            let validation = validate_response(&response, &required);
            let content_excerpt = validation
                .content
                .as_deref()
                .map(|c| cap_chars(c, CONTENT_EXCERPT_CHARS));
            let content_call = validation
                .content_call
                .as_ref()
                .map(|cc| ContentEncodedCall {
                    detected: true,
                    format: cc.format.clone(),
                    name: cc.name.clone(),
                    arguments: cc.arguments.clone(),
                    arguments_valid_json: cc.arguments_valid_json,
                    name_matches: cc.name_matches,
                    required_arguments_present: cc.required_present,
                    missing_arguments: cc.missing.clone(),
                    explanation: "The model placed the call in message.content; Ollama and the \
                              OpenAI-compatible adapter only expose native message.tool_calls, \
                              so runtimes will not execute it."
                        .to_string(),
                });

            let outcome = ProbeOutcome::derive(validation.ok, validation.error_kind.as_deref());

            ToolTestReport {
                model: model.to_string(),
                endpoint,
                ok: validation.ok,
                outcome: Some(outcome),
                reachable: true,
                tool_call_produced: validation.produced,
                native_tool_call_count: validation.native_count,
                function_name_expected: PROBE_TOOL_NAME.to_string(),
                function_name_actual: validation.actual_name,
                name_matches: validation.name_matches,
                arguments_present: validation.arguments_present,
                arguments_valid_json: validation.arguments_valid_json,
                arguments: validation.arguments,
                required_arguments: required.iter().map(|s| s.to_string()).collect(),
                missing_arguments: validation.missing_arguments,
                required_arguments_present: validation.required_present,
                timed_out: false,
                error_kind: validation.error_kind,
                error_message: validation.detail,
                max_tokens: options.max_tokens,
                think_mode: options.think.as_str().to_string(),
                duration_ms,
                capabilities_from_show: capabilities,
                done_reason: validation.done_reason,
                completion_tokens: validation.completion_tokens,
                message_content: content_excerpt,
                content_encoded_call: content_call,
                raw_request,
                raw_response,
                scope_notice: SCOPE_NOTICE.to_string(),
            }
        }
        Err(error) => {
            let timed_out = matches!(&error, OllamaError::Http(e) if e.is_timeout())
                || error.kind() == "timeout";
            let reachable = error.kind() != "connect" && error.kind() != "timeout";
            let mut report = skeleton(model, &endpoint, duration_ms, capabilities, options);
            report.reachable = reachable;
            report.timed_out = timed_out;
            let kind = error.kind().to_string();
            report.outcome = Some(ProbeOutcome::derive(false, Some(&kind)));
            report.error_kind = Some(kind);
            report.error_message = Some(error.to_string());
            report.raw_request = raw_request;
            report
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ollama::types::{ChatResponseMessage, ToolCallFunction};

    fn response_with(calls: Vec<ToolCall>) -> ChatResponse {
        ChatResponse {
            model: Some("m".into()),
            message: Some(ChatResponseMessage {
                role: Some("assistant".into()),
                content: Some(String::new()),
                tool_calls: Some(calls),
            }),
            done: Some(true),
            done_reason: Some("stop".into()),
            prompt_eval_count: Some(100),
            eval_count: Some(20),
            error: None,
        }
    }

    fn content_response(content: &str, done_reason: Option<&str>) -> ChatResponse {
        ChatResponse {
            model: Some("m".into()),
            message: Some(ChatResponseMessage {
                role: Some("assistant".into()),
                content: Some(content.to_string()),
                tool_calls: None,
            }),
            done: Some(true),
            done_reason: done_reason.map(str::to_string),
            prompt_eval_count: Some(100),
            eval_count: Some(20),
            error: None,
        }
    }

    #[test]
    fn accepts_well_formed_object_arguments() {
        let resp = response_with(vec![ToolCall {
            function: Some(ToolCallFunction {
                name: Some(PROBE_TOOL_NAME.into()),
                arguments: Some(json!({"message": "agentfit-ok"})),
            }),
        }]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(v.ok, "{:?}", v.error_kind);
        assert!(v.name_matches);
        assert!(v.required_present);
    }

    #[test]
    fn accepts_json_string_arguments() {
        let resp = response_with(vec![ToolCall {
            function: Some(ToolCallFunction {
                name: Some(PROBE_TOOL_NAME.into()),
                arguments: Some(json!("{\"message\":\"hi\"}")),
            }),
        }]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(v.ok);
        assert!(v.arguments_valid_json);
    }

    #[test]
    fn rejects_wrong_function_name() {
        let resp = response_with(vec![ToolCall {
            function: Some(ToolCallFunction {
                name: Some("delete_everything".into()),
                arguments: Some(json!({"message": "x"})),
            }),
        }]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.ok);
        assert!(!v.name_matches);
        assert_eq!(v.error_kind.as_deref(), Some("wrong_function_name"));
    }

    #[test]
    fn rejects_missing_required_argument() {
        let resp = response_with(vec![ToolCall {
            function: Some(ToolCallFunction {
                name: Some(PROBE_TOOL_NAME.into()),
                arguments: Some(json!({"other": 1})),
            }),
        }]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.ok);
        assert_eq!(v.missing_arguments, vec![PROBE_REQUIRED_ARG.to_string()]);
    }

    #[test]
    fn rejects_malformed_json_string_arguments() {
        let resp = response_with(vec![ToolCall {
            function: Some(ToolCallFunction {
                name: Some(PROBE_TOOL_NAME.into()),
                arguments: Some(json!("{not json")),
            }),
        }]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.arguments_valid_json);
        assert_eq!(v.error_kind.as_deref(), Some("bad_arguments"));
    }

    #[test]
    fn classifies_prose_decline() {
        let resp = content_response("I can't help with that.", Some("stop"));
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.produced);
        assert_eq!(v.error_kind.as_deref(), Some("model_declined"));
        assert!(v.content_call.is_none());
    }

    #[test]
    fn classifies_empty_response() {
        let resp = content_response("   ", Some("stop"));
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert_eq!(v.error_kind.as_deref(), Some("empty_response"));
    }

    #[test]
    fn classifies_length_truncation() {
        let resp = content_response("thinking...", Some("length"));
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert_eq!(v.error_kind.as_deref(), Some("truncated"));
    }

    #[test]
    fn detects_bare_json_content_call_from_real_qwen_response() {
        // Exact shape observed from qwen2.5-coder:3b on Ollama 0.40.26.
        let resp = content_response(
            r#"{"name": "agentfit_ping", "arguments": {"message": "agentfit-ok"}}"#,
            Some("stop"),
        );
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.ok);
        assert!(!v.produced, "no NATIVE tool call");
        assert_eq!(v.error_kind.as_deref(), Some("tool_call_in_content"));
        let cc = v.content_call.expect("content call detected");
        assert_eq!(cc.name.as_deref(), Some(PROBE_TOOL_NAME));
        assert!(cc.name_matches);
        assert!(cc.required_present);
        assert!(cc.arguments_valid_json);
        assert_eq!(cc.format, "bare_json");
    }

    #[test]
    fn detects_tool_call_tags() {
        let text = "<tool_call>\n{\"name\":\"agentfit_ping\",\"arguments\":{\"message\":\"x\"}}\n</tool_call>";
        let resp = content_response(text, Some("stop"));
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert_eq!(v.error_kind.as_deref(), Some("tool_call_in_content"));
        assert_eq!(v.content_call.as_ref().unwrap().format, "tool_call_tags");
    }

    #[test]
    fn detects_openai_envelope() {
        let text = r#"{"function":{"name":"agentfit_ping","arguments":{"message":"x"}}}"#;
        let resp = content_response(text, Some("stop"));
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert_eq!(v.error_kind.as_deref(), Some("tool_call_in_content"));
        assert_eq!(v.content_call.as_ref().unwrap().format, "openai_envelope");
    }

    #[test]
    fn detects_arguments_only_object() {
        let text = r#"{"message":"agentfit-ok"}"#;
        let resp = content_response(text, Some("stop"));
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert_eq!(v.error_kind.as_deref(), Some("tool_call_in_content"));
        assert_eq!(
            v.content_call.as_ref().unwrap().name.as_deref(),
            Some(PROBE_TOOL_NAME)
        );
    }

    #[test]
    fn unrelated_json_is_a_decline_not_a_call() {
        let text = r#"{"city":"Tokyo"}"#;
        // Required arg is `message`; no name -> not our tool call.
        let resp = content_response(text, Some("stop"));
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert_eq!(v.error_kind.as_deref(), Some("model_declined"));
    }

    fn native_call(name: &str, args: Value) -> ToolCall {
        ToolCall {
            function: Some(ToolCallFunction {
                name: Some(name.to_string()),
                arguments: Some(args),
            }),
        }
    }

    #[test]
    fn rejects_two_valid_native_calls() {
        let resp = response_with(vec![
            native_call(PROBE_TOOL_NAME, json!({"message": "a"})),
            native_call(PROBE_TOOL_NAME, json!({"message": "b"})),
        ]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.ok);
        assert!(
            !v.produced,
            "multiple calls must not count as one valid call"
        );
        assert_eq!(v.native_count, 2);
        assert_eq!(v.error_kind.as_deref(), Some("multiple_tool_calls"));
    }

    #[test]
    fn rejects_valid_plus_invalid_native_calls() {
        // First call is perfect; second is a different function with bad args.
        let resp = response_with(vec![
            native_call(PROBE_TOOL_NAME, json!({"message": "agentfit-ok"})),
            native_call("delete_files", json!({"path": "/"})),
        ]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.ok, "a valid first call must not excuse the extra call");
        assert_eq!(v.native_count, 2);
        assert_eq!(v.error_kind.as_deref(), Some("multiple_tool_calls"));
        assert!(v.detail.as_deref().unwrap_or("").contains("delete_files"));
    }

    #[test]
    fn rejects_multiple_calls_even_when_one_is_malformed() {
        let resp = response_with(vec![
            native_call(PROBE_TOOL_NAME, json!({"message": "ok"})),
            ToolCall {
                function: Some(ToolCallFunction {
                    name: Some(PROBE_TOOL_NAME.into()),
                    arguments: Some(json!("{broken")),
                }),
            },
        ]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert_eq!(v.native_count, 2);
        assert_eq!(v.error_kind.as_deref(), Some("multiple_tool_calls"));
    }

    #[test]
    fn exactly_one_native_call_sets_count_one() {
        let resp = response_with(vec![native_call(PROBE_TOOL_NAME, json!({"message": "ok"}))]);
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(v.ok);
        assert_eq!(v.native_count, 1);
    }

    // --- Configurable probe options ---------------------------------------

    #[test]
    fn default_options_are_1024_tokens_and_think_off() {
        let options = ProbeOptions::default();
        assert_eq!(options.max_tokens, 1024);
        assert_eq!(options.think, ThinkMode::Off);

        // The preserved builder uses the same safe defaults.
        let req = build_probe_request("m");
        assert!(!req.stream);
        assert_eq!(req.think, Some(false));
        assert_eq!(req.options.as_ref().unwrap().num_predict, Some(1024));
        assert_eq!(req.options.as_ref().unwrap().temperature, Some(0.0));
    }

    #[test]
    fn think_modes_and_max_tokens_serialize_correctly() {
        let off = build_probe_request_with_options(
            "m",
            ProbeOptions {
                max_tokens: 1024,
                think: ThinkMode::Off,
            },
        );
        let v = serde_json::to_value(&off).unwrap();
        assert_eq!(v["think"], json!(false));
        assert_eq!(v["options"]["num_predict"], json!(1024));

        let on = build_probe_request_with_options(
            "m",
            ProbeOptions {
                max_tokens: 512,
                think: ThinkMode::On,
            },
        );
        let v = serde_json::to_value(&on).unwrap();
        assert_eq!(v["think"], json!(true));
        assert_eq!(v["options"]["num_predict"], json!(512));

        let auto = build_probe_request_with_options(
            "m",
            ProbeOptions {
                max_tokens: 1024,
                think: ThinkMode::Auto,
            },
        );
        let v = serde_json::to_value(&auto).unwrap();
        assert!(v.get("think").is_none(), "auto must omit think, got {v}");
    }

    #[test]
    fn think_mode_parses_cli_values_and_options_validate() {
        assert_eq!(ThinkMode::parse("off").unwrap(), ThinkMode::Off);
        assert_eq!(ThinkMode::parse("ON").unwrap(), ThinkMode::On);
        assert_eq!(ThinkMode::parse("Auto").unwrap(), ThinkMode::Auto);
        assert!(ThinkMode::parse("maybe").is_err());
        assert!(ProbeOptions::validated(0, ThinkMode::Off).is_err());
        assert!(ProbeOptions::validated(1, ThinkMode::Off).is_ok());
    }

    // --- Truncation / inconclusive semantics ------------------------------

    #[test]
    fn prose_accompanying_a_valid_native_call_still_passes() {
        let mut resp = response_with(vec![native_call(
            PROBE_TOOL_NAME,
            json!({"message": "agentfit-ok"}),
        )]);
        resp.message.as_mut().unwrap().content =
            Some("Sure — I will call the tool now.".to_string());
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(
            v.ok,
            "prose alongside a valid native call must not invalidate it: {:?}",
            v.error_kind
        );
        assert_eq!(v.error_kind, None);
    }

    #[test]
    fn length_with_incomplete_native_call_is_truncated() {
        // One native entry, but its arguments miss the required field and the
        // generation was cut off: inconclusive, not a definitive arg failure.
        let mut resp = response_with(vec![native_call(
            PROBE_TOOL_NAME,
            json!({"unexpected": "x"}),
        )]);
        resp.done_reason = Some("length".to_string());
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.ok);
        assert_eq!(v.error_kind.as_deref(), Some("truncated"));
        assert!(
            v.detail.as_deref().unwrap_or("").contains("INCONCLUSIVE")
                || v.detail.as_deref().unwrap_or("").contains("inconclusive")
        );
    }

    #[test]
    fn length_with_complete_valid_native_call_still_passes() {
        let mut resp = response_with(vec![native_call(
            PROBE_TOOL_NAME,
            json!({"message": "agentfit-ok"}),
        )]);
        resp.done_reason = Some("length".to_string());
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(v.ok, "a complete valid call must pass even at length");
        assert_eq!(v.error_kind, None);
    }

    #[test]
    fn verdict_maps_truncated_to_inconclusive() {
        assert_eq!(
            ProbeOutcome::derive(false, Some("truncated")),
            ProbeOutcome::Inconclusive
        );
        assert_eq!(ProbeOutcome::derive(true, None), ProbeOutcome::Pass);
        assert_eq!(
            ProbeOutcome::derive(false, Some("tool_call_in_content")),
            ProbeOutcome::Fail
        );
        assert_eq!(
            ProbeOutcome::derive(false, Some("connect")),
            ProbeOutcome::Fail
        );
    }

    // --- Reporting ---------------------------------------------------------

    fn truncated_report() -> ToolTestReport {
        let mut r = skeleton(
            "demo-coder:7b",
            "http://127.0.0.1:11434/api/chat",
            42,
            vec!["tools".to_string()],
            ProbeOptions::default(),
        );
        r.ok = false;
        r.error_kind = Some("truncated".to_string());
        r.error_message = Some("cut off".to_string());
        r.done_reason = Some("length".to_string());
        r.outcome = Some(ProbeOutcome::Inconclusive);
        r
    }

    #[test]
    fn text_report_shows_inconclusive_and_config() {
        let text = crate::report::text::render_test_text(&truncated_report());
        assert!(text.contains("INCONCLUSIVE"));
        assert!(text.contains("max_tokens=1024"));
        assert!(text.contains("think=off"));
        assert!(text.contains("--max-tokens"));
        assert!(
            text.contains("does NOT prove"),
            "must not label truncation as model incompatibility"
        );
        assert!(text.contains("not an OpenCode end-to-end test"));
    }

    #[test]
    fn json_report_contains_outcome_and_config() {
        let value = serde_json::to_value(truncated_report()).unwrap();
        assert_eq!(value["outcome"], json!("inconclusive"));
        assert_eq!(value["error_kind"], json!("truncated"));
        assert_eq!(value["max_tokens"], json!(1024));
        assert_eq!(value["think_mode"], json!("off"));
    }

    #[test]
    fn text_report_pass_and_fail_footer() {
        let mut pass = truncated_report();
        pass.ok = true;
        pass.outcome = Some(ProbeOutcome::Pass);
        pass.error_kind = None;
        assert!(crate::report::text::render_test_text(&pass).contains("PASS:"));

        let mut fail = truncated_report();
        fail.outcome = Some(ProbeOutcome::Fail);
        fail.error_kind = Some("model_declined".to_string());
        assert!(crate::report::text::render_test_text(&fail).contains("FAIL:"));
    }

    #[test]
    fn legacy_report_without_outcome_or_config_defaults_and_verdict_pass() {
        // A successful v0.3.1-era report: no `outcome`, `max_tokens` or
        // `think_mode` fields. Deserialization must succeed, leave the explicit
        // outcome absent, and still classify as PASS via ok/error_kind.
        let legacy = r#"{
            "model": "qwen3:4b",
            "endpoint": "http://127.0.0.1:11434/api/chat",
            "ok": true,
            "reachable": true,
            "tool_call_produced": true,
            "native_tool_call_count": 1,
            "function_name_expected": "agentfit_ping",
            "function_name_actual": "agentfit_ping",
            "name_matches": true,
            "arguments_present": true,
            "arguments_valid_json": true,
            "arguments": {"message": "agentfit-ok"},
            "required_arguments": ["message"],
            "missing_arguments": [],
            "required_arguments_present": true,
            "timed_out": false,
            "error_kind": null,
            "error_message": null,
            "duration_ms": 1234,
            "capabilities_from_show": ["completion", "tools"],
            "done_reason": "stop",
            "completion_tokens": 42,
            "message_content": null,
            "content_encoded_call": null,
            "raw_request": null,
            "raw_response": null,
            "scope_notice": "direct Ollama /api/chat only"
        }"#;

        let report: ToolTestReport =
            serde_json::from_str(legacy).expect("legacy report deserializes");
        assert!(report.outcome.is_none(), "legacy JSON has no outcome field");
        assert_eq!(report.max_tokens, DEFAULT_PROBE_MAX_TOKENS);
        assert_eq!(report.think_mode, "off");
        assert_eq!(report.verdict(), ProbeOutcome::Pass);
        assert!(report.ok);
    }
}
