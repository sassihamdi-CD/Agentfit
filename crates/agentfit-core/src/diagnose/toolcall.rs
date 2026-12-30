//! Phase 3: harmless synthetic tool-calling diagnostic.
//!
//! AgentFit sends a tiny, inert tool definition to Ollama's native
//! `/api/chat` and checks whether the model emits a well-formed call. It never
//! executes the tool or any system command. This tests **direct Ollama
//! capability**, not the OpenCode provider/runtime adapter.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::ollama::client::{OllamaClient, OllamaError};
use crate::ollama::types::{
    ChatMessage, ChatOptions, ChatRequest, ChatResponse, ToolCall, ToolDefinition, ToolFunction,
    ToolTestReport,
};

/// Name of the synthetic function offered to the model.
pub const PROBE_TOOL_NAME: &str = "agentfit_ping";
/// Argument the probe requires.
pub const PROBE_REQUIRED_ARG: &str = "message";

/// Explicit scope boundary attached to every tool test report.
pub const SCOPE_NOTICE: &str = "This probes Ollama's native /api/chat endpoint only. It does not test the OpenCode provider adapter, prompt templating inside OpenCode, or end-to-end agent tool execution.";

/// Build the fixed, harmless probe request.
pub fn build_probe_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_string(),
        messages: vec![ChatMessage {
            role: "user".to_string(),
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

/// Result of validating the model's response against the probe contract.
#[derive(Debug, Clone)]
pub struct ToolCallValidation {
    pub produced: bool,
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
}

/// Validate an Ollama chat response against the synthetic tool contract.
pub fn validate_response(response: &ChatResponse, required: &[&str]) -> ToolCallValidation {
    let call: Option<&ToolCall> = response
        .message
        .as_ref()
        .and_then(|m| m.tool_calls.as_ref())
        .and_then(|calls| calls.first());

    let Some(call) = call else {
        return ToolCallValidation {
            produced: false,
            actual_name: None,
            name_matches: false,
            arguments_present: false,
            arguments_valid_json: false,
            arguments: None,
            missing_arguments: required.iter().map(|s| s.to_string()).collect(),
            required_present: false,
            ok: false,
            error_kind: Some("no_tool_call".to_string()),
            detail: None,
        };
    };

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
    }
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

/// Run the full probe against a live client and build the report.
pub async fn run_tool_test(
    client: &OllamaClient,
    model: &str,
    timeout: Duration,
    show_timeout: Duration,
) -> ToolTestReport {
    let started = Instant::now();
    let endpoint = format!("{}/api/chat", client.base_url());
    let required = vec![PROBE_REQUIRED_ARG];

    // Supporting evidence: does /api/show advertise tools?
    let capabilities = match client.show(model, show_timeout).await {
        Ok(show) => show.capabilities.unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    let request = build_probe_request(model);
    let chat_result = client.chat(&request, timeout).await;
    let duration_ms = started.elapsed().as_millis() as u64;

    match chat_result {
        Ok(response) => {
            // Ollama can return 200 with an `error` field in some versions.
            if let Some(api_error) = response.error.as_ref().filter(|e| !e.is_empty()) {
                return ToolTestReport {
                    model: model.to_string(),
                    endpoint,
                    ok: false,
                    reachable: true,
                    tool_call_produced: false,
                    function_name_expected: PROBE_TOOL_NAME.to_string(),
                    function_name_actual: None,
                    name_matches: false,
                    arguments_present: false,
                    arguments_valid_json: false,
                    arguments: None,
                    required_arguments: required.iter().map(|s| s.to_string()).collect(),
                    missing_arguments: required.iter().map(|s| s.to_string()).collect(),
                    required_arguments_present: false,
                    timed_out: false,
                    error_kind: Some("api_error".to_string()),
                    error_message: Some(api_error.clone()),
                    duration_ms,
                    capabilities_from_show: capabilities,
                    scope_notice: SCOPE_NOTICE.to_string(),
                };
            }

            let validation = validate_response(&response, &required);
            ToolTestReport {
                model: model.to_string(),
                endpoint,
                ok: validation.ok,
                reachable: true,
                tool_call_produced: validation.produced,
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
                scope_notice: SCOPE_NOTICE.to_string(),
            }
        }
        Err(error) => {
            let timed_out = matches!(&error, OllamaError::Http(e) if e.is_timeout())
                || error.kind() == "timeout";
            let reachable = error.kind() != "connect" && error.kind() != "timeout";
            ToolTestReport {
                model: model.to_string(),
                endpoint,
                ok: false,
                reachable,
                tool_call_produced: false,
                function_name_expected: PROBE_TOOL_NAME.to_string(),
                function_name_actual: None,
                name_matches: false,
                arguments_present: false,
                arguments_valid_json: false,
                arguments: None,
                required_arguments: required.iter().map(|s| s.to_string()).collect(),
                missing_arguments: required.iter().map(|s| s.to_string()).collect(),
                required_arguments_present: false,
                timed_out,
                error_kind: Some(error.kind().to_string()),
                error_message: Some(error.to_string()),
                duration_ms,
                capabilities_from_show: capabilities,
                scope_notice: SCOPE_NOTICE.to_string(),
            }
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
    fn reports_no_tool_call() {
        let resp = ChatResponse {
            model: None,
            message: Some(ChatResponseMessage {
                role: Some("assistant".into()),
                content: Some("I cannot call tools".into()),
                tool_calls: None,
            }),
            done: Some(true),
            error: None,
        };
        let v = validate_response(&resp, &[PROBE_REQUIRED_ARG]);
        assert!(!v.produced);
        assert_eq!(v.error_kind.as_deref(), Some("no_tool_call"));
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
}
