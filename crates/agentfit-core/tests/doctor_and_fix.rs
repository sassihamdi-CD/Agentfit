//! End-to-end engine tests: fixture configs + mock Ollama server.
//! These never touch the real ~/.config/opencode or a real Ollama server.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use agentfit_core::fix::{apply_plan, build_plan};
use agentfit_core::opencode::jsonc::parse_jsonc;
use agentfit_core::testing::{ChatBehavior, MockOllamaServer};
use agentfit_core::{DoctorReport, DoctorRequest, run_doctor};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
}

async fn mock() -> (MockOllamaServer, String) {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let url = server.url();
    (server, url)
}

fn copy_config(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join(name);
    std::fs::copy(fixtures().join("opencode").join(name), &dest).unwrap();
    (dir, dest)
}

async fn doctor_for(config: &Path, url: &str) -> DoctorReport {
    let home = config.parent().unwrap().to_path_buf();
    let req = DoctorRequest {
        config_path: Some(config.to_path_buf()),
        ollama_url: Some(url.to_string()),
        test_tools: false,
        test_model: None,
        request_timeout_secs: 5,
        tool_timeout_secs: 30,
        verbose: false,
        cwd: home.clone(),
        home: home.clone(),
        config_dir: Some(home.join("opencode-config")),
        system_dir: Some(home.join("system-opencode")),
        opencode_config: None,
    };
    run_doctor(req).await.expect("doctor run")
}

fn ids(report: &DoctorReport) -> HashSet<&str> {
    report.findings.iter().map(|f| f.id.as_str()).collect()
}

#[tokio::test]
async fn mismatch_fixture_produces_expected_findings() {
    let (_server, url) = mock().await;
    let (_dir, config) = copy_config("legacy-mismatch.jsonc");
    let report = doctor_for(&config, &url).await;
    let ids = ids(&report);

    for expected in [
        "MODEL_NOT_INSTALLED",
        "CTX_EXCEEDS_RUNNING",
        "CTX_EXCEEDS_NATIVE",
        "INPUT_LIMIT_MISSING",
        "COMPACTION_KEEP_TOO_LARGE",
        "TOOLS_KEY_UNRECOGNIZED",
        "OLLAMA_COMPAT_TRANSPORT",
    ] {
        assert!(
            ids.contains(expected),
            "missing finding {expected}; have {ids:?}"
        );
    }

    // High severity drives the exit-code policy.
    assert!(report.summary.high >= 2, "summary: {:?}", report.summary);
    assert_eq!(report.schema_version, agentfit_core::SCHEMA_VERSION);

    // JSON schema round-trips through serde.
    let value = serde_json::to_value(&report).unwrap();
    let back: DoctorReport = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(back.schema_version, "1.0.0");
    assert!(value["environment"]["logical_cpu_cores"].as_u64().unwrap() >= 1);
    assert_eq!(value["ollama"]["reachable"], true);
}

#[tokio::test]
async fn healthy_fixture_has_no_high_findings() {
    let (_server, url) = mock().await;
    let (_dir, config) = copy_config("legacy-healthy.jsonc");
    let report = doctor_for(&config, &url).await;

    let high: Vec<_> = report
        .findings
        .iter()
        .filter(|f| {
            matches!(
                f.severity,
                agentfit_core::Severity::High | agentfit_core::Severity::Critical
            )
        })
        .map(|f| &f.id)
        .collect();
    assert!(high.is_empty(), "unexpected high findings: {high:?}");

    // Context values were joined correctly.
    let provider = &report.opencode.effective.providers[0];
    let model = &provider.models[0];
    assert_eq!(model.context_limit, Some(8192));
    assert_eq!(model.input_limit, Some(6144));
}

#[tokio::test]
async fn v2_providers_shape_is_parsed() {
    let (_server, url) = mock().await;
    let (_dir, config) = copy_config("v2-providers.jsonc");
    let report = doctor_for(&config, &url).await;

    assert!(report.opencode.parse_errors.is_empty());
    let provider = &report.opencode.effective.providers[0];
    assert_eq!(provider.id, "ollama");
    assert_eq!(
        provider.generation,
        agentfit_core::opencode::config::ProviderGeneration::V2
    );
    let model = &provider.models[0];
    assert_eq!(model.input_limit, Some(6000));
    assert_eq!(model.tools_key.as_deref(), Some("capabilities.tools"));
    assert!(!ids(&report).contains("CTX_EXCEEDS_RUNNING"));
}

#[tokio::test]
async fn broken_jsonc_is_reported_without_panicking() {
    let (_server, url) = mock().await;
    let (_dir, config) = copy_config("broken.jsonc");
    let report = doctor_for(&config, &url).await;
    assert!(ids(&report).contains("OC_CONFIG_INVALID"));
    assert!(!report.opencode.parse_errors.is_empty());
    // Ollama collection still happened.
    assert!(report.ollama.reachable);
}

#[tokio::test]
async fn minimal_config_uses_builtin_ollama_discovery() {
    let (_server, url) = mock().await;
    let (_dir, config) = copy_config("minimal.json");
    let report = doctor_for(&config, &url).await;
    let ids = ids(&report);
    // Default model is installed; built-in provider needs no models block.
    assert!(!ids.contains("DEFAULT_OLLAMA_MODEL_NOT_INSTALLED"));
    assert!(!ids.contains("MODEL_NOT_INSTALLED"));
    assert!(!ids.contains("CTX_LIMIT_MISSING"));
}

#[tokio::test]
async fn unknown_provider_is_not_flagged_as_missing_when_declared() {
    let (_server, url) = mock().await;
    let (_dir, config) = copy_config("unknown-provider.json");
    let report = doctor_for(&config, &url).await;
    assert!(!ids(&report).contains("PROVIDER_NOT_CONFIGURED"));
}

#[tokio::test]
async fn api_keys_never_appear_in_json_report() {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("secret.json");
    std::fs::write(
        &config,
        r#"{
          "model": "ollama/demo-coder:7b",
          "provider": { "ollama": { "options": { "apiKey": "sk-super-secret-key-1234567890", "baseURL": "http://127.0.0.1:11434" } } }
        }"#,
    )
    .unwrap();
    let report = doctor_for(&config, &server.url()).await;
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("sk-super-secret-key-1234567890"));
}

#[tokio::test]
async fn fix_plan_apply_revalidate_and_rollback() {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("opencode.jsonc");
    let original =
        std::fs::read_to_string(fixtures().join("opencode").join("legacy-mismatch.jsonc")).unwrap();
    std::fs::write(&config, &original).unwrap();

    // 1. Plan.
    let report = doctor_for(&config, &server.url()).await;
    let plan = build_plan(&report);
    assert!(!plan.files.is_empty(), "expected fixable changes");
    let file_plan = plan
        .files
        .iter()
        .find(|f| f.file == config)
        .expect("plan targets the temp config");

    let pointers: Vec<&str> = file_plan
        .changes
        .iter()
        .map(|c| c.pointer.as_str())
        .collect();
    assert!(
        pointers
            .iter()
            .any(|p| p.ends_with("demo-small:latest/limit/context")),
        "context fix missing: {pointers:?}"
    );
    assert!(
        pointers
            .iter()
            .any(|p| p.ends_with("demo-small:latest/limit/input")),
        "input fix missing: {pointers:?}"
    );
    // Diff is non-empty and contains +/- lines.
    assert!(file_plan.diff.lines().any(|l| l.starts_with('-')));
    assert!(file_plan.diff.lines().any(|l| l.starts_with('+')));

    // 2. Dry-run planning must not modify the file.
    let before_apply = std::fs::read_to_string(&config).unwrap();
    assert_eq!(before_apply, original);

    // 3. Apply.
    let result = apply_plan(&plan);
    assert!(
        result.errors.is_empty(),
        "apply errors: {:?}",
        result.errors
    );
    assert_eq!(result.applied.len(), 1);
    let backup = result.applied[0].backup.clone();
    assert!(backup.exists(), "backup must be created");

    let after = std::fs::read_to_string(&config).unwrap();
    assert_ne!(after, original);

    // 4. Result is valid JSONC with the expected, mutually consistent values.
    let value = parse_jsonc(&after).unwrap();
    let small_limit = &value["provider"]["ollama"]["models"]["demo-small:latest"]["limit"];
    assert_eq!(small_limit["context"], 4096);
    assert_eq!(small_limit["input"], 2048); // 4096 - 2048 output
    assert_eq!(small_limit["output"], 2048);
    let coder_limit = &value["provider"]["ollama"]["models"]["demo-coder:7b-instruct"]["limit"];
    assert_eq!(coder_limit["input"], 28672); // 32768 - 4096
    // Unrelated content preserved.
    assert!(after.contains("\"buffer\": \"25%\""));
    assert!(after.contains("\"keep\""));

    // 5. Re-run doctor: the running-context mismatch is resolved.
    let report2 = doctor_for(&config, &server.url()).await;
    let ids2 = ids(&report2);
    assert!(!ids2.contains("CTX_EXCEEDS_RUNNING"));
    assert!(!ids2.contains("CTX_EXCEEDS_NATIVE"));
    assert!(!ids2.contains("INPUT_LIMIT_MISSING"));
    // The wrong model tag and compaction issues remain (not auto-fixable).
    assert!(ids2.contains("MODEL_NOT_INSTALLED"));
    assert!(ids2.contains("COMPACTION_KEEP_TOO_LARGE"));

    // 6. Rollback restores byte-for-byte original.
    std::fs::copy(&backup, &config).unwrap();
    let restored = std::fs::read_to_string(&config).unwrap();
    assert_eq!(restored, original);
}

#[tokio::test]
async fn fix_refuses_to_edit_broken_jsonc() {
    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("broken.jsonc");
    std::fs::copy(fixtures().join("opencode").join("broken.jsonc"), &config).unwrap();

    let report = doctor_for(&config, &server.url()).await;
    let plan = build_plan(&report);
    // No file plan may target an unparseable file.
    assert!(plan.files.iter().all(|f| f.file != config));
    assert!(
        plan.skipped
            .iter()
            .any(|s| s.file.as_deref() == Some(config.as_path()))
    );
}

#[cfg(unix)]
#[tokio::test]
async fn fix_preserves_symlink_and_writes_real_target() {
    use std::os::unix::fs::symlink;

    let server = MockOllamaServer::start(fixtures().join("ollama"), ChatBehavior::ToolCall).await;

    let root = tempfile::tempdir().unwrap();
    let real_dir = root.path().join("dotfiles");
    let link_dir = root.path().join("config");
    std::fs::create_dir_all(&real_dir).unwrap();
    std::fs::create_dir_all(&link_dir).unwrap();

    let real_file = real_dir.join("opencode.jsonc");
    let link_file = link_dir.join("opencode.jsonc");
    let fixture = fixtures().join("opencode").join("legacy-mismatch.jsonc");
    std::fs::copy(&fixture, &real_file).unwrap();
    symlink(&real_file, &link_file).unwrap();

    let report = doctor_for(&link_file, &server.url()).await;
    let plan = build_plan(&report);
    let file_plan = plan
        .files
        .iter()
        .find(|f| f.file == link_file)
        .expect("plan targets the symlink path");

    let result = apply_plan(&plan);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.applied.len(), 1);
    let applied = &result.applied[0];
    assert_eq!(applied.file, link_file);
    assert_eq!(
        applied.resolved_file.as_deref(),
        Some(real_file.canonicalize().unwrap()).as_deref()
    );

    // The symlink itself must survive and still point at the real file.
    let meta = std::fs::symlink_metadata(&link_file).unwrap();
    assert!(
        meta.file_type().is_symlink(),
        "config path is still a symlink"
    );
    assert_eq!(std::fs::read_link(&link_file).unwrap(), real_file);

    // Bytes changed in the REAL target, not a replacement link-path file.
    let after = std::fs::read_to_string(&real_file).unwrap();
    let value = parse_jsonc(&after).unwrap();
    assert_eq!(
        value["provider"]["ollama"]["models"]["demo-small:latest"]["limit"]["context"],
        4096
    );

    // Backup sits next to the canonical real target.
    assert!(applied.backup.exists());
    let canonical_real_dir = real_dir.canonicalize().unwrap();
    assert_eq!(
        applied.backup.parent(),
        Some(canonical_real_dir.as_path())
    );

    // Rollback restores the real target and the link keeps working.
    std::fs::copy(&applied.backup, &real_file).unwrap();
    let restored = std::fs::read_to_string(&link_file).unwrap();
    let original = std::fs::read_to_string(&fixture).unwrap();
    assert_eq!(restored, original);

    // The plan really had changes (guards against a vacuous test).
    assert!(!file_plan.changes.is_empty());
}
