//! Deterministic TUI state + rendering tests using the Ratatui TestBackend.
//! No real Ollama server or TTY is required.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use agentfit_core::DoctorReport;
use agentfit_core::fix::{AppliedFile, ApplyReport};

use crate::tui::app::{Action, App, Job, Screen};
use crate::tui::worker::WorkerMsg;
use agentfit_core::progress::Stage;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn sample_report() -> DoctorReport {
    let raw = include_str!("../../testdata/sample-report.json");
    serde_json::from_str(raw).expect("sample report must deserialize")
}

/// Feed a completed diagnosis through the real worker-message path.
fn load_sample(app: &mut App) {
    app.handle_worker(WorkerMsg::Diagnosis(Ok(sample_report())));
    // Screenshots and most assertions target the stable screen, not the
    // transient completion toast (toast behavior is covered separately).
    app.toast = None;
}

/// Build a sample report whose fix `file` targets point at a real temp copy of
/// the mismatch fixture (the committed example uses repo-relative paths).
fn report_with_writable_fix_targets() -> (tempfile::TempDir, DoctorReport) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("opencode.jsonc");
    std::fs::copy("../../fixtures/opencode/legacy-mismatch.jsonc", &cfg)
        .expect("fixture copy from crate test cwd");

    let raw = include_str!("../../testdata/sample-report.json");
    let mut value: serde_json::Value = serde_json::from_str(raw).unwrap();
    if let Some(findings) = value.get_mut("findings").and_then(|f| f.as_array_mut()) {
        for finding in findings {
            if let Some(fixes) = finding.get_mut("fixes").and_then(|x| x.as_array_mut()) {
                for fix in fixes {
                    fix["file"] = serde_json::Value::String(cfg.display().to_string());
                }
            }
        }
    }
    let report = serde_json::from_value(value).expect("rewritten report deserializes");
    (dir, report)
}

fn load_writable_sample(app: &mut App) -> tempfile::TempDir {
    let (dir, report) = report_with_writable_fix_targets();
    app.handle_worker(WorkerMsg::Diagnosis(Ok(report)));
    app.toast = None;
    dir
}

fn render(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("terminal");
    terminal
        .draw(|f| crate::tui::render::draw(f, app))
        .expect("draw");
    let buffer = terminal.backend().buffer().clone();
    buffer.content.iter().map(|cell| cell.symbol()).collect()
}

// --- Menu navigation -------------------------------------------------------

#[test]
fn menu_navigation_wraps_and_activates_about() {
    let mut app = App::new();
    assert_eq!(app.screen, Screen::Menu);
    assert_eq!(app.menu_index, 0);

    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.menu_index, 1);
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.menu_index, 0);
    // Wrap from top to bottom.
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.menu_index, app.menu_len() - 1);

    // Go to About (index 6).
    app.menu_index = 6;
    let action = app.handle_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::None));
    assert_eq!(app.screen, Screen::About);

    // Esc returns to the menu.
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.screen, Screen::Menu);
}

#[test]
fn exit_item_requests_quit() {
    let mut app = App::new();
    app.menu_index = 7;
    let action = app.handle_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::Quit));
    assert!(app.should_quit);
}

#[test]
fn ctrl_c_quits_from_any_screen() {
    let mut app = App::new();
    app.screen = Screen::Report;
    let action = app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(matches!(action, Action::Quit));
    assert!(app.should_quit);
}

// --- Diagnosis gating + screen transitions --------------------------------

#[test]
fn report_menu_item_runs_diagnosis_then_opens_report() {
    let mut app = App::new();
    app.menu_index = 4; // Review diagnostic report, no report yet.
    let action = app.handle_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::StartDiagnosis));
    assert_eq!(app.screen, Screen::Progress);

    // Completion routes to the remembered destination.
    load_sample(&mut app);
    assert_eq!(app.screen, Screen::Report);
    assert!(app.report.is_some());
}

#[test]
fn full_diagnosis_completion_opens_dashboard_and_builds_fixes() {
    let mut app = App::new();
    let action = app.handle_key(key(KeyCode::Enter)); // index 0
    assert!(matches!(action, Action::StartDiagnosis));
    assert_eq!(app.screen, Screen::Progress);

    let _dir = load_writable_sample(&mut app);
    assert_eq!(app.screen, Screen::Dashboard);
    assert!(app.report.is_some());
    // Sample mismatch fixture contains fixable limit proposals.
    assert!(!app.fix_items.is_empty(), "fix items should be flattened");
}

#[test]
fn diagnosis_worker_failure_records_error() {
    let mut app = App::new();
    app.screen = Screen::Progress;
    app.handle_worker(WorkerMsg::Diagnosis(Err("connection refused".into())));
    assert!(
        app.progress
            .error
            .as_deref()
            .unwrap_or("")
            .contains("connection refused")
    );
    let text = render(&app, 100, 30);
    assert!(text.contains("connection refused"));
}

// --- Dashboard / findings --------------------------------------------------

#[test]
fn dashboard_opens_finding_detail_and_back() {
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Dashboard;
    app.selected_finding = 0;
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::FindingDetail);
    let text = render(&app, 100, 30);
    // Priority order: title, what, why, action, then secondary metadata.
    assert!(text.contains("What happened"));
    assert!(text.contains("Why it matters"));
    assert!(text.contains("Recommended action"));
    assert!(text.contains("Severity:"));
    assert!(text.contains("ID:"));
    // Old internal-style heading must not return.
    assert!(!text.contains("What was detected"));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.screen, Screen::Dashboard);
}

// --- Model test flow + failure classification ------------------------------

#[test]
fn model_test_flow_handles_connection_failure() {
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Dashboard;
    app.handle_key(key(KeyCode::Char('t')));
    assert_eq!(app.screen, Screen::TestPicker);

    let action = app.handle_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::StartTest(_)));
    assert_eq!(app.screen, Screen::TestRunning);

    app.handle_worker(WorkerMsg::Test(Err("error sending request".into())));
    assert_eq!(app.screen, Screen::TestResult);
    assert!(app.test_error.is_some());
    let text = render(&app, 100, 30);
    assert!(text.contains("could not run"));
    assert!(text.contains("error sending request"));
}

// --- Repair confirmation + failure handling --------------------------------

#[test]
fn repair_confirm_cancel_then_apply_failure_renders() {
    let mut app = App::new();
    let _dir = load_writable_sample(&mut app);
    app.screen = Screen::Dashboard;
    app.handle_key(key(KeyCode::Char('f')));
    assert_eq!(app.screen, Screen::Fixes);
    assert!(!app.fix_items.is_empty());

    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::FixPreview);

    // 'a' opens confirmation; 'n' cancels back to preview.
    app.handle_key(key(KeyCode::Char('a')));
    assert_eq!(app.screen, Screen::ConfirmApply);
    app.handle_key(key(KeyCode::Char('n')));
    assert_eq!(app.screen, Screen::FixPreview);

    // Confirm with 'y' -> applying result + ApplyFixes action.
    app.handle_key(key(KeyCode::Char('a')));
    assert_eq!(app.screen, Screen::ConfirmApply);
    let action = app.handle_key(key(KeyCode::Char('y')));
    assert!(matches!(action, Action::ApplyFixes));
    assert_eq!(app.screen, Screen::ApplyResult);

    // Engine reports a per-file failure.
    let mut result = ApplyReport::default();
    result
        .errors
        .push("backup failed: permission denied".into());
    app.handle_worker(WorkerMsg::Apply(Ok(result)));
    let text = render(&app, 100, 30);
    assert!(text.contains("permission denied"));
}

#[test]
fn repair_worker_hard_error_is_recorded() {
    let mut app = App::new();
    app.screen = Screen::ApplyResult;
    app.handle_worker(WorkerMsg::Apply(Err("disk full".into())));
    assert_eq!(app.apply_error.as_deref(), Some("disk full"));
    let text = render(&app, 100, 24);
    assert!(text.contains("disk full"));
}

#[test]
fn successful_apply_lists_backup_and_rollback() {
    let mut app = App::new();
    app.screen = Screen::ApplyResult;
    let applied = AppliedFile {
        file: "/tmp/opencode.json".into(),
        resolved_file: None,
        backup: "/tmp/opencode.json.bak-agentfit-x".into(),
        changes: 3,
        rollback: "cp /tmp/opencode.json.bak-agentfit-x /tmp/opencode.json".into(),
    };
    let mut result = ApplyReport::default();
    result.applied.push(applied);
    app.handle_worker(WorkerMsg::Apply(Ok(result)));
    let text = render(&app, 120, 30);
    assert!(text.contains("Updated"));
    assert!(text.contains("rollback"));
}

// --- Empty / missing data rendering never panics ---------------------------

#[test]
fn empty_state_screens_render_without_data() {
    let app = App::new();
    // Menu at standard and narrow widths.
    assert!(render(&app, 100, 30).replace(' ', "").contains("AGENTFIT"));
    assert!(render(&app, 44, 16).replace(' ', "").contains("AGENTFIT"));

    for screen in [
        Screen::Dashboard,
        Screen::Report,
        Screen::Models,
        Screen::TestPicker,
        Screen::OpenCode,
        Screen::Fixes,
        Screen::About,
    ] {
        let mut a = App::new();
        a.screen = screen;
        let out = render(&a, 80, 24);
        assert!(!out.is_empty(), "screen {screen:?} rendered empty");
    }
}

// --- Deterministic data renders at multiple sizes (resize / long report) --

#[test]
fn data_screens_render_at_wide_and_narrow_sizes() {
    let mut app = App::new();
    load_sample(&mut app);

    for screen in [
        Screen::Dashboard,
        Screen::Report,
        Screen::Models,
        Screen::OpenCode,
        Screen::Fixes,
        Screen::About,
    ] {
        app.screen = screen;
        let wide = render(&app, 140, 44);
        let narrow = render(&app, 42, 12);
        assert!(
            wide.replace(' ', "").contains("AGENTFIT"),
            "wide {screen:?}"
        );
        assert!(
            narrow.replace(' ', "").contains("AGENTFIT"),
            "narrow {screen:?}"
        );
    }

    // Long report scrolled far down still renders (clamped, no panic).
    app.screen = Screen::Report;
    app.report_scroll = 10_000;
    let scrolled = render(&app, 100, 24);
    assert!(scrolled.replace(' ', "").contains("AGENTFIT"));
}

#[test]
fn progress_screen_renders_all_nine_stages() {
    let mut app = App::new();
    app.screen = Screen::Progress;
    let out = render(&app, 100, 30);
    assert!(out.contains("Detect operating system"));
    assert!(out.contains("Generate final diagnosis"));
}

#[test]
fn export_modal_accepts_path_and_esc_cancels() {
    let mut app = App::new();
    app.screen = Screen::Report;
    app.navigate(Screen::ExportPrompt);
    app.export_input.clear();
    for c in "my-report.md".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    assert_eq!(app.export_input, "my-report.md");
    let action = app.handle_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::ExportReport(p) if p == "my-report.md"));

    // Esc path.
    app.screen = Screen::ExportPrompt;
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.screen, Screen::Report);
}

#[test]
fn theme_ascii_fallback_uses_text_glyphs() {
    let theme = crate::tui::theme::ASCII;
    assert_eq!(theme.ok, "[OK]");
    assert_eq!(theme.error, "[X]");
    let wrapped = crate::tui::widgets::wrap_words("one two three four", 9);
    assert!(wrapped.len() >= 2);
}

// Keep Arc import used if future tests need shared reports.
#[allow(dead_code)]
fn _arc_marker(r: Arc<DoctorReport>) -> Arc<DoctorReport> {
    r
}

// --- Horizontal diff scrolling --------------------------------------------

#[test]
fn fix_preview_supports_horizontal_scroll_keys() {
    let mut app = App::new();
    let _dir = load_writable_sample(&mut app);
    app.screen = Screen::Dashboard;
    app.handle_key(key(KeyCode::Char('f')));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::FixPreview);
    assert_eq!(app.fix_h_scroll, 0);
    app.handle_key(key(KeyCode::Right));
    assert!(app.fix_h_scroll >= 8, "h-scroll should advance");
    app.handle_key(key(KeyCode::Left));
    assert_eq!(app.fix_h_scroll, 0, "h-scroll should clamp at zero");
}

// --- Tool-test result categories -------------------------------------------

fn tool_fixture(name: &str) -> agentfit_core::ollama::types::ToolTestReport {
    let raw = match name {
        "success" => include_str!("../../testdata/tool-success.json"),
        "content" => include_str!("../../testdata/tool-content-call.json"),
        "timeout" => include_str!("../../testdata/tool-timeout.json"),
        "truncated" => include_str!("../../testdata/tool-truncated.json"),
        _ => panic!("unknown fixture"),
    };
    serde_json::from_str(raw).expect("tool fixture deserializes")
}

#[test]
fn tool_result_renders_success_and_categories() {
    let mut app = App::new();
    app.screen = Screen::TestResult;
    app.test = Some(tool_fixture("success"));
    let out = render(&app, 110, 30);
    assert!(out.contains("PASS"));
    assert!(out.contains("count 1"));

    app.test = Some(tool_fixture("content"));
    let out = render(&app, 110, 30);
    assert!(out.contains("tool_call_in_content"));
    assert!(out.contains("ordinary content"));

    app.test = Some(tool_fixture("timeout"));
    let out = render(&app, 110, 30);
    assert!(out.contains("Category: timeout"));
    assert!(out.contains("connectivity/server issue"));

    // Truncation renders as a distinct INCONCLUSIVE state, not a FAIL.
    app.test = Some(tool_fixture("truncated"));
    let out = render(&app, 110, 32);
    assert!(out.contains("INCONCLUSIVE"));
    assert!(out.contains("Category: truncated"));
    assert!(out.contains("max_tokens=1024"));
    assert!(out.contains("think=off"));
    assert!(
        out.contains("not prove") || out.contains("not proof"),
        "must explain truncation is not model incompatibility"
    );
    assert!(
        !out.contains("FAIL — no valid native tool call"),
        "inconclusive must not use the FAIL headline"
    );

    // Every validation category the core can emit has an explicit explanation.
    let mut missing = tool_fixture("success");
    missing.ok = false;
    missing.error_kind = Some("missing_required_arguments".to_string());
    app.test = Some(missing);
    let out = render(&app, 110, 30);
    assert!(out.contains("Category: missing_required_arguments"));
    assert!(out.contains("omitted one or more required arguments"));
}

// --- First-launch welcome + automatic discovery ---------------------------

#[test]
fn first_launch_starts_welcome_and_routes_to_dashboard() {
    let mut app = App::new();
    let action = app.begin_first_launch();
    assert!(matches!(action, Action::StartDiagnosis));
    assert_eq!(app.screen, Screen::Welcome);
    assert_eq!(app.job, Job::Diagnosis);

    // First real stage event reveals the nine-stage progress view.
    app.handle_worker(WorkerMsg::Stage(Stage::Environment));
    assert_eq!(app.screen, Screen::Progress);

    // Completion lands on the dashboard with a real report.
    app.handle_worker(WorkerMsg::Diagnosis(Ok(sample_report())));
    assert_eq!(app.screen, Screen::Dashboard);
    assert!(app.report.is_some());
}

#[test]
fn welcome_keys_skip_or_watch() {
    let mut app = App::new();
    app.begin_first_launch();
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::Progress);

    let mut app = App::new();
    app.begin_first_launch();
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.screen, Screen::Menu);
    assert!(!app.should_quit, "Esc from welcome backs out, not quits");
}

#[test]
fn welcome_renders_branding_and_read_only_notice() {
    let mut app = App::new();
    app.begin_first_launch();
    let out = render(&app, 100, 28);
    let flat = out.replace(' ', "");
    assert!(flat.contains("AGENTFIT"));
    assert!(out.contains("read-only") || out.contains("Read-only"));
    assert!(out.contains("No downloads"));
}

// --- Export overwrite confirmation ----------------------------------------

#[test]
fn export_overwrite_confirmation_flow() {
    let mut app = App::new();
    app.report = Some(Arc::new(sample_report()));
    app.screen = Screen::Report;
    app.navigate(Screen::ExportPrompt);

    // The event loop asks for confirmation when the path exists.
    app.begin_export_confirm("/tmp/existing-report.md".to_string());
    assert_eq!(app.screen, Screen::ExportConfirm);

    // "n" cancels back to the path prompt without confirming.
    app.handle_key(key(KeyCode::Char('n')));
    assert_eq!(app.screen, Screen::ExportPrompt);
    assert!(app.export_pending.is_none());

    // Re-open and confirm with "y".
    app.begin_export_confirm("/tmp/existing-report.md".to_string());
    let action = app.handle_key(key(KeyCode::Char('y')));
    assert!(matches!(action, Action::ConfirmExport));

    // After a successful write the flow returns to the report viewer.
    app.finish_export();
    assert_eq!(app.screen, Screen::Report);
    assert!(app.export_pending.is_none());
}

#[test]
fn export_confirm_enter_also_confirms() {
    let mut app = App::new();
    app.begin_export_confirm("/tmp/x.md".to_string());
    let action = app.handle_key(key(KeyCode::Enter));
    assert!(matches!(action, Action::ConfirmExport));
}

// --- Deterministic screenshot generation (run explicitly) ------------------
//
// AGENTFIT_WRITE_SCREENSHOTS=1 cargo test -p agentfit --bin agentfit \
//   generate_screenshots -- --ignored --nocapture
//
// Writes the reviewed .txt captures into docs/screenshots using the real
// renderer on Ratatui's TestBackend with deterministic fixtures — no TTY or
// Ollama required.
#[test]
#[ignore = "writes documentation screenshots"]
fn generate_screenshots() {
    if std::env::var("AGENTFIT_WRITE_SCREENSHOTS").as_deref() != Ok("1") {
        eprintln!("set AGENTFIT_WRITE_SCREENSHOTS=1 to write screenshots");
        return;
    }
    // Canonical docs show the default Unicode/color theme even when the
    // developer shell exports NO_COLOR/TERM=dumb. The ASCII path is captured
    // separately below. This filtered test runs in its own process.
    // SAFETY: this filtered test runs as the only test in its process.
    unsafe {
        std::env::remove_var("NO_COLOR");
        std::env::remove_var("AGENTFIT_NO_COLOR");
        std::env::set_var("TERM", "xterm-256color");
    }

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots");
    std::fs::create_dir_all(&dir).unwrap();

    fn rows(app: &App, w: u16, h: u16) -> String {
        let backend = TestBackend::new(w, h);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| crate::tui::render::draw(f, app)).unwrap();
        let buf = term.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            let mut line = String::new();
            for x in 0..buf.area.width {
                line.push_str(buf[(x, y)].symbol());
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
    fn save(dir: &std::path::Path, name: &str, content: String) {
        let bytes = content.len();
        std::fs::write(dir.join(name), content).unwrap();
        println!("wrote {name} ({bytes} bytes)");
    }

    // 00 first-launch welcome (auto discovery starts from this screen).
    let mut welcome = App::new();
    welcome.begin_first_launch();
    save(&dir, "00-welcome.txt", rows(&welcome, 132, 44));

    // 01 main menu (fresh app, welcome/details panel).
    save(&dir, "01-menu.txt", rows(&App::new(), 132, 44));

    // 02 dashboard with assessment banner + cards + findings.
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Dashboard;
    save(&dir, "02-dashboard.txt", rows(&app, 132, 44));

    // 03 finding detail (what / why / action / metadata order).
    app.selected_finding = 0;
    app.handle_key(key(KeyCode::Enter));
    save(&dir, "03-finding-detail.txt", rows(&app, 132, 44));

    // 04 model inspector.
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Models;
    save(&dir, "04-models.txt", rows(&app, 132, 44));

    // 05 tool probe success.
    let mut app = App::new();
    app.screen = Screen::TestResult;
    app.test = Some(tool_fixture("success"));
    save(&dir, "05-tool-test-success.txt", rows(&app, 132, 44));

    // 06 tool probe failure: call encoded in content.
    let mut app = App::new();
    app.screen = Screen::TestResult;
    app.test = Some(tool_fixture("content"));
    save(&dir, "06-tool-test-failure.txt", rows(&app, 132, 44));

    // 07 report viewer.
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Report;
    app.report_scroll = 0;
    save(&dir, "07-report.txt", rows(&app, 132, 44));

    // 08 repair diff preview (writable temp targets; nothing applied).
    let mut app = App::new();
    let tmp = load_writable_sample(&mut app);
    app.screen = Screen::Dashboard;
    app.handle_key(key(KeyCode::Char('f')));
    app.handle_key(key(KeyCode::Enter));

    // The real temp directory is required for writable fix targets, but its
    // randomly generated name must not leak into the committed screenshot.
    let temp_path = tmp.path().display().to_string();
    let preview = rows(&app, 132, 44).replace(&temp_path, "<TEMP_DIR>");
    save(&dir, "08-fix-preview.txt", preview);

    // 08b export overwrite confirmation (report behind the modal).
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Report;
    app.export_pending = Some("/home/developer/agentfit-report.md".to_string());
    app.screen = Screen::ExportConfirm;
    save(&dir, "08b-export-confirm.txt", rows(&app, 132, 44));

    // 09 narrow menu.
    save(&dir, "09-narrow-menu.txt", rows(&App::new(), 42, 16));

    // 10 narrow dashboard (banner + wrapped finding rows).
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Dashboard;
    save(&dir, "10-narrow-dashboard.txt", rows(&app, 44, 22));

    // 11 narrow finding detail (long text wrapping).
    app.selected_finding = 0;
    app.handle_key(key(KeyCode::Enter));
    save(&dir, "11-narrow-finding.txt", rows(&app, 44, 24));

    // 12 narrow report viewer.
    let mut app = App::new();
    load_sample(&mut app);
    app.screen = Screen::Report;
    save(&dir, "12-narrow-report.txt", rows(&app, 48, 26));

    // 13 explicit ASCII / no-color fallback (forced, independent of env).
    let mut app = App::new();
    app.theme = crate::tui::theme::Theme {
        color: false,
        symbols: crate::tui::theme::ASCII,
        ..app.theme
    };
    save(&dir, "13-ascii-fallback.txt", rows(&app, 100, 24));

    eprintln!("screenshots written to {}", dir.display());
}
