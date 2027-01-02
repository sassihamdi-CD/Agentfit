//! CLI subprocess tests. The agentfit binary is built by cargo and exercised
//! against the in-process mock Ollama server.

use std::path::PathBuf;
use std::process::Command;

use agentfit_core::testing::{ChatBehavior, MockOllamaServer};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_agentfit")
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
}

/// A hermetic-ish command: no real OpenCode/Ollama env leakage.
fn base_command() -> Command {
    let mut cmd = Command::new(bin());
    cmd.env_remove("OPENCODE_CONFIG")
        .env_remove("OPENCODE_CONFIG_DIR")
        .env_remove("AGENTFIT_CONFIG")
        .env_remove("AGENTFIT_OLLAMA_URL")
        .env_remove("OLLAMA_HOST")
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", std::env::temp_dir());
    cmd
}

fn copy_fixture(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join(name);
    std::fs::copy(fixtures().join("opencode").join(name), &dest).unwrap();
    (dir, dest)
}

#[test]
fn help_lists_commands() {
    let output = base_command().arg("--help").output().unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("doctor"));
    assert!(stdout.contains("test"));
    assert!(stdout.contains("fix"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn doctor_json_reports_mismatch_and_exit_code_two() {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let (_dir, config) = copy_fixture("legacy-mismatch.jsonc");

    let output = base_command()
        .args([
            "doctor",
            "--config",
            config.to_str().unwrap(),
            "--ollama-url",
            &server.url(),
            "--json",
            "--timeout",
            "5",
        ])
        .output()
        .unwrap();

    assert_eq!(
        output.status.code(),
        Some(2),
        "stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("stdout must be JSON");
    assert_eq!(json["schema_version"], "1.0.0");
    assert!(json["summary"]["high"].as_u64().unwrap() >= 2);
    let ids: Vec<&str> = json["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"CTX_EXCEEDS_RUNNING"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn doctor_text_healthy_exits_zero() {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let (_dir, config) = copy_fixture("legacy-healthy.jsonc");

    let output = base_command()
        .args([
            "doctor",
            "--config",
            config.to_str().unwrap(),
            "--ollama-url",
            &server.url(),
            "--timeout",
            "5",
        ])
        .output()
        .unwrap();

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("AgentFit"));
    assert!(stdout.contains("Context comparison"));
    assert!(stdout.contains("demo-coder:7b"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_command_passes_and_fails() {
    // Success scenario.
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let output = base_command()
        .args([
            "test",
            "demo-coder:7b",
            "--ollama-url",
            &server.url(),
            "--json",
            "--timeout",
            "30",
        ])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["function_name_actual"], "agentfit_ping");

    // Failure scenario (text-only model).
    let failing = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::NoTool).await;
    let output = base_command()
        .args([
            "test",
            "demo-small:latest",
            "--ollama-url",
            &failing.url(),
            "--timeout",
            "30",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("FAIL"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_command_accepts_probe_options_and_rejects_bad_values() {
    // Help documents the new flags and defaults.
    let help = base_command().args(["test", "--help"]).output().unwrap();
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("--max-tokens"));
    assert!(help_text.contains("--think"));
    assert!(help_text.contains("1024"));

    // Zero / non-numeric token budgets are rejected by the CLI parser.
    for bad in ["0", "-5", "abc"] {
        let out = base_command()
            .args(["test", "m", "--max-tokens", bad])
            .output()
            .unwrap();
        assert!(!out.status.success(), "max-tokens={bad} must be rejected");
    }

    // Invalid think mode is rejected.
    let out = base_command()
        .args(["test", "m", "--think", "maybe"])
        .output()
        .unwrap();
    assert!(!out.status.success());

    // Valid options flow through to the JSON report configuration.
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let output = base_command()
        .args([
            "test",
            "demo-coder:7b",
            "--ollama-url",
            &server.url(),
            "--json",
            "--timeout",
            "30",
            "--max-tokens",
            "512",
            "--think",
            "on",
        ])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["max_tokens"], 512);
    assert_eq!(json["think_mode"], "on");
    assert_eq!(json["outcome"], "pass");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_command_truncation_uses_inconclusive_exit_code_three() {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::Length).await;
    let output = base_command()
        .args([
            "test",
            "demo-coder:7b",
            "--ollama-url",
            &server.url(),
            "--timeout",
            "30",
        ])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(3),
        "truncated probes must use the distinct inconclusive exit code"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("INCONCLUSIVE"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn fix_dry_run_does_not_write_then_apply_creates_backup() {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let (_dir, config) = copy_fixture("legacy-mismatch.jsonc");
    let original = std::fs::read_to_string(&config).unwrap();

    // Dry run.
    let dry = base_command()
        .args([
            "fix",
            "--dry-run",
            "--config",
            config.to_str().unwrap(),
            "--ollama-url",
            &server.url(),
            "--timeout",
            "5",
        ])
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_text = String::from_utf8_lossy(&dry.stdout);
    assert!(dry_text.contains("Dry run"));
    assert!(dry_text.contains("CTX_EXCEEDS_RUNNING") || dry_text.contains("limit/context"));
    assert_eq!(std::fs::read_to_string(&config).unwrap(), original);

    // Apply with --yes.
    let apply = base_command()
        .args([
            "fix",
            "--apply",
            "--yes",
            "--config",
            config.to_str().unwrap(),
            "--ollama-url",
            &server.url(),
            "--timeout",
            "5",
        ])
        .output()
        .unwrap();
    assert_eq!(
        apply.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&apply.stdout),
        String::from_utf8_lossy(&apply.stderr)
    );
    let apply_text = String::from_utf8_lossy(&apply.stdout);
    assert!(apply_text.contains("backup"));

    let after = std::fs::read_to_string(&config).unwrap();
    assert_ne!(after, original);
    assert!(after.contains("\"context\": 4096"));

    // A timestamped backup exists next to the config.
    let parent = config.parent().unwrap();
    let backups: Vec<_> = std::fs::read_dir(parent)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.contains(".bak-agentfit-"))
        .collect();
    assert_eq!(backups.len(), 1, "backups: {backups:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn doctor_unreachable_ollama_exits_two() {
    let (_dir, config) = copy_fixture("minimal.json");
    let output = base_command()
        .args([
            "doctor",
            "--config",
            config.to_str().unwrap(),
            "--ollama-url",
            "http://127.0.0.1:1",
            "--json",
            "--timeout",
            "2",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let ids: Vec<&str> = json["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"OLLAMA_UNREACHABLE"));
    // An unreachable server must NOT be interpreted as "model not installed".
    assert!(!ids.contains(&"MODEL_NOT_INSTALLED"));
    assert!(!ids.contains(&"DEFAULT_OLLAMA_MODEL_NOT_INSTALLED"));
    assert_eq!(json["ollama"]["tags_available"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_command_classifies_content_encoded_call() {
    let server =
        MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ContentToolCall).await;
    let output = base_command()
        .args([
            "test",
            "qwen2.5-coder:3b",
            "--ollama-url",
            &server.url(),
            "--json",
            "--timeout",
            "30",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["ok"], false);
    assert_eq!(json["error_kind"], "tool_call_in_content");
    assert_eq!(json["content_encoded_call"]["detected"], true);
    assert_eq!(
        json["content_encoded_call"]["name"], "agentfit_ping",
        "the model understood the tool even though the channel was wrong"
    );
}

#[test]
fn no_subcommand_non_tty_prints_help_without_alt_screen() {
    // Command::output captures pipes, so stdin/stdout are not a TTY: the TUI
    // must never launch and the process must stay automation-friendly.
    let output = base_command().output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("doctor"),
        "help should list doctor: {stdout}"
    );
    assert!(stdout.contains("fix"), "help should list fix");
    assert!(
        !stdout.contains("\u{1b}[?1049h"),
        "must not enter the alternate screen"
    );
    assert!(
        !stdout.contains("AGENTFIT LOCAL AI"),
        "interactive banner must not render in non-TTY help"
    );
}
