//! Mock-HTTP tests for the Ollama client, inventory and tool probe.
//! No real Ollama server or model download is required.

use std::path::PathBuf;
use std::time::Duration;

use agentfit_core::diagnose::toolcall::{PROBE_REQUIRED_ARG, PROBE_TOOL_NAME, run_tool_test};
use agentfit_core::ollama::client::OllamaClient;
use agentfit_core::ollama::inventory::collect_report;
use agentfit_core::testing::{ChatBehavior, MockOllamaServer};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("ollama")
}

async fn setup(chat: ChatBehavior) -> (MockOllamaServer, OllamaClient) {
    let server = MockOllamaServer::start(fixtures_dir(), chat).await;
    let client = OllamaClient::new(&server.url(), Duration::from_secs(5)).unwrap();
    (server, client)
}

#[tokio::test]
async fn inventory_merges_tags_ps_and_show() {
    let (_server, client) = setup(ChatBehavior::ToolCall).await;
    let report = collect_report(&client, Duration::from_secs(5), Duration::from_secs(5)).await;

    assert!(report.reachable, "errors: {:?}", report.errors);
    assert_eq!(report.version.as_deref(), Some("0.40.26-agentfit-fixture"));
    assert_eq!(report.models.len(), 2);
    assert_eq!(report.running.len(), 2);

    let coder = report
        .models
        .iter()
        .find(|m| m.name == "demo-coder:7b")
        .expect("coder model");
    assert_eq!(coder.native_context, Some(32768));
    assert_eq!(coder.modelfile_num_ctx, Some(8192));
    assert!(coder.capabilities.contains(&"tools".to_string()));
    assert!(coder.details_available);

    let small = report
        .models
        .iter()
        .find(|m| m.name == "demo-small:latest")
        .unwrap();
    assert_eq!(small.native_context, Some(8192));
    assert_eq!(small.modelfile_num_ctx, Some(4096));
    assert!(!small.capabilities.contains(&"tools".to_string()));

    let running_coder = report
        .running
        .iter()
        .find(|m| m.name == "demo-coder:7b")
        .unwrap();
    assert_eq!(running_coder.allocated_context, Some(8192));
    assert_eq!(running_coder.context_source, "api_ps_context_length");

    // The mock really received all three GET endpoints plus two shows.
    assert!(_server.count_path("/api/tags") >= 1);
    assert!(_server.count_path("/api/ps") >= 1);
    assert!(_server.count_path("/api/show") >= 2);
}

#[tokio::test]
async fn tool_probe_passes_on_valid_call() {
    let (_server, client) = setup(ChatBehavior::ToolCall).await;
    let test = run_tool_test(
        &client,
        "demo-coder:7b",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;

    assert!(test.ok, "{}", test.error_message.unwrap_or_default());
    assert!(test.tool_call_produced);
    assert!(test.name_matches);
    assert_eq!(test.function_name_actual.as_deref(), Some(PROBE_TOOL_NAME));
    assert!(test.arguments_valid_json);
    assert!(test.required_arguments_present);
    assert_eq!(
        test.arguments
            .as_ref()
            .and_then(|a| a.get(PROBE_REQUIRED_ARG))
            .and_then(|v| v.as_str()),
        Some("agentfit-ok")
    );
    assert!(test.capabilities_from_show.contains(&"tools".to_string()));
    assert!(test.scope_notice.contains("native /api/chat"));
}

#[tokio::test]
async fn tool_probe_classifies_prose_decline() {
    let (_server, client) = setup(ChatBehavior::NoTool).await;
    let test = run_tool_test(
        &client,
        "demo-small:latest",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert!(!test.ok);
    assert!(!test.tool_call_produced);
    assert_eq!(test.error_kind.as_deref(), Some("model_declined"));
    assert!(test.message_content.is_some());
}

#[tokio::test]
async fn tool_probe_classifies_content_encoded_call() {
    let (_server, client) = setup(ChatBehavior::ContentToolCall).await;
    let test = run_tool_test(
        &client,
        "qwen2.5-coder:3b",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert!(!test.ok, "strict native contract must fail");
    assert!(!test.tool_call_produced, "no native tool_calls entry");
    assert_eq!(test.error_kind.as_deref(), Some("tool_call_in_content"));
    let cc = test
        .content_encoded_call
        .as_ref()
        .expect("content call evidence");
    assert_eq!(cc.name.as_deref(), Some("agentfit_ping"));
    assert!(cc.name_matches);
    assert!(cc.required_arguments_present);
    assert_eq!(test.done_reason.as_deref(), Some("stop"));
}

#[tokio::test]
async fn tool_probe_classifies_empty_response() {
    let (_server, client) = setup(ChatBehavior::Empty).await;
    let test = run_tool_test(
        &client,
        "demo-small:latest",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert_eq!(test.error_kind.as_deref(), Some("empty_response"));
}

#[tokio::test]
async fn tool_probe_classifies_truncation() {
    let (_server, client) = setup(ChatBehavior::Length).await;
    let test = run_tool_test(
        &client,
        "demo-coder:7b",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert_eq!(test.error_kind.as_deref(), Some("truncated"));
    assert_eq!(test.done_reason.as_deref(), Some("length"));
    // Truncation is an explicit INCONCLUSIVE verdict, not a model FAIL.
    assert_eq!(
        test.outcome,
        Some(agentfit_core::ProbeOutcome::Inconclusive)
    );
    assert_eq!(test.verdict(), agentfit_core::ProbeOutcome::Inconclusive);
    // Default probe configuration is recorded in the report.
    assert_eq!(test.max_tokens, 1024);
    assert_eq!(test.think_mode, "off");
    // Doctor classification uses the dedicated inconclusive rule ID.
    let finding = agentfit_core::diagnose::system::tool_test_finding(&test);
    assert_eq!(finding.id, "TOOLCALL_INCONCLUSIVE");
}

#[tokio::test]
async fn definitive_failure_uses_failed_rule_id() {
    // Content-encoded call is a definitive channel failure, not truncation.
    let (_server, client) = setup(ChatBehavior::ContentToolCall).await;
    let test = run_tool_test(
        &client,
        "qwen2.5-coder:3b",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert_eq!(test.error_kind.as_deref(), Some("tool_call_in_content"));
    let finding = agentfit_core::diagnose::system::tool_test_finding(&test);
    assert_eq!(finding.id, "TOOLCALL_FAILED");
}

#[tokio::test]
async fn tool_probe_verbose_includes_redacted_raw_exchange() {
    let (_server, client) = setup(ChatBehavior::ContentToolCall).await;
    let test = run_tool_test(
        &client,
        "qwen2.5-coder:3b",
        Duration::from_secs(10),
        Duration::from_secs(5),
        true,
    )
    .await;
    let req = test.raw_request.expect("raw request in verbose");
    let resp = test.raw_response.expect("raw response in verbose");
    assert!(req.contains("agentfit_ping"));
    assert!(resp.contains("agentfit_ping"));
}

#[tokio::test]
async fn tool_probe_reports_wrong_function_name() {
    let (_server, client) = setup(ChatBehavior::WrongName).await;
    let test = run_tool_test(
        &client,
        "demo-coder:7b",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert!(!test.ok);
    assert!(test.tool_call_produced);
    assert!(!test.name_matches);
    assert_eq!(test.error_kind.as_deref(), Some("wrong_function_name"));
}

#[tokio::test]
async fn tool_probe_reports_malformed_arguments() {
    let (_server, client) = setup(ChatBehavior::MalformedArguments).await;
    let test = run_tool_test(
        &client,
        "demo-coder:7b",
        Duration::from_secs(10),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert!(!test.ok);
    assert!(test.tool_call_produced);
    assert!(!test.arguments_valid_json);
    assert_eq!(test.error_kind.as_deref(), Some("bad_arguments"));
    assert!(test.error_message.is_some());
}

#[tokio::test]
async fn tool_probe_classifies_timeout() {
    let (_server, client) = setup(ChatBehavior::Delay(Duration::from_secs(2))).await;
    let test = run_tool_test(
        &client,
        "demo-coder:7b",
        Duration::from_millis(300),
        Duration::from_secs(5),
        false,
    )
    .await;
    assert!(!test.ok);
    assert!(test.timed_out);
    assert_eq!(test.error_kind.as_deref(), Some("timeout"));
}

#[tokio::test]
async fn unreachable_server_is_reported_not_panicked() {
    // Nothing listening on this port (port 1 typically refused).
    let client = OllamaClient::new("http://127.0.0.1:1", Duration::from_millis(500)).unwrap();
    let report = collect_report(
        &client,
        Duration::from_millis(800),
        Duration::from_millis(800),
    )
    .await;
    assert!(!report.reachable);
    assert!(!report.errors.is_empty());
}
