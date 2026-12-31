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
    ChatMessage, ChatOptions, ChatRequest, ChatResponse, ContentEncodedCall, ToolCall,
    ToolDefinition, ToolFunction, ToolTestReport,
};
use crate::redact::redact_secrets;

/// Name of the synthetic function offered to the model.
pub const PROBE_TOOL_NAME: &str = "agentfit_ping";
/// Argument the probe requires.
pub const PROBE_REQUIRED_ARG: &str = "message";

/// Explicit scope boundary attached to every tool test report.
pub const SCOPE_NOTICE: &str = "This probes Ollama's native /api/chat endpoint only. It does not test the OpenCode provider adapter, prompt templating inside OpenCode, or end-to-end agent tool execution.";

/// Cap raw verbose dumps so reports stay small.
const RAW_CAP_CHARS: usize = 20_000;
/// Cap the content excerpt stored in the structured report.
const CONTENT_EXCERPT_CHARS: usize = 1_200;

/// Build the fixed, harmless probe request.
pub fn build_probe_request(model: &str) -> ChatRequest {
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
        options: Some(ChatOptions {
            temperature: Some(0.0),
            num_predict: Some(256),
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
    let error_kind = if ok {
        None
    } else if !arguments_valid_json {
        Some("bad_arguments".to_string())
    } else if !name_matches {
        Some("wrong_function_name".to_string())
    } else {
        Some("missing_required_arguments".to_string())
    };

    let detail = if ok {
        None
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
            Some("Generation stopped at the token limit before emitting a tool call.".into()),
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
) -> ToolTestReport {
    ToolTestReport {
        model: model.to_string(),
        endpoint: endpoint.to_string(),
        ok: false,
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

/// Run the full probe against a live client and build the report.
///
/// When `verbose` is true the (redacted) exact request and raw response bodies
/// are embedded in the report for offline investigation.
pub async fn run_tool_test(
    client: &OllamaClient,
    model: &str,
    timeout: Duration,
    show_timeout: Duration,
    verbose: bool,
) -> ToolTestReport {
    let endpoint = format!("{}/api/chat", client.base_url());
    let required = vec![PROBE_REQUIRED_ARG];

    // Supporting evidence: does /api/show advertise tools?
    let capabilities = match client.show(model, show_timeout).await {
        Ok(show) => show.capabilities.unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    let request = build_probe_request(model);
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
                let mut report = skeleton(model, &endpoint, duration_ms, capabilities);
                report.error_kind = Some("api_error".to_string());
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

            ToolTestReport {
                model: model.to_string(),
                endpoint,
                ok: validation.ok,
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
            let mut report = skeleton(model, &endpoint, duration_ms, capabilities);
            report.reachable = reachable;
            report.timed_out = timed_out;
            report.error_kind = Some(error.kind().to_string());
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
}
