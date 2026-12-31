//! Deterministic TUI state + rendering tests using the Ratatui TestBackend.
//! No real Ollama server or TTY is required.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use agentfit_core::DoctorReport;
use agentfit_core::fix::{AppliedFile, ApplyReport};

use crate::tui::app::{Action, App, Screen};
use crate::tui::worker::WorkerMsg;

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
    assert!(text.contains("What was detected"));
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
    assert!(render(&app, 100, 30).contains("AGENTFIT"));
    assert!(render(&app, 44, 16).contains("AGENTFIT"));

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
        assert!(wide.contains("AGENTFIT"), "wide {screen:?}");
        assert!(narrow.contains("AGENTFIT"), "narrow {screen:?}");
    }

    // Long report scrolled far down still renders (clamped, no panic).
    app.screen = Screen::Report;
    app.report_scroll = 10_000;
    let scrolled = render(&app, 100, 24);
    assert!(scrolled.contains("AGENTFIT"));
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
