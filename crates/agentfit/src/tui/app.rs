//! Application state, navigation and keyboard state-machine.
//!
//! This module is intentionally side-effect free: key handling mutates state
//! and returns an [`Action`] that the event loop executes (spawning workers or
//! writing exports). Rendering lives in [`super::render`].

use std::path::PathBuf;
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use agentfit_core::DoctorReport;
use agentfit_core::fix::{ApplyReport, FixPlan, PlannedChange, build_plan};
use agentfit_core::ollama::types::ToolTestReport;
use agentfit_core::progress::Stage;

use super::theme::Theme;
use super::worker::WorkerMsg;

/// Screens in the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Branded first-launch welcome; automatic read-only discovery starts here.
    Welcome,
    Menu,
    Progress,
    Dashboard,
    FindingDetail,
    Report,
    ExportPrompt,
    /// Overwrite confirmation for an export path that already exists.
    ExportConfirm,
    Models,
    TestPicker,
    TestRunning,
    TestResult,
    OpenCode,
    Fixes,
    FixPreview,
    ConfirmApply,
    ApplyResult,
    About,
}

/// Background job kind (prevents duplicate workers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Job {
    #[default]
    Idle,
    Diagnosis,
    Test,
    Apply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageStatus {
    Pending,
    Active,
    Done,
}

#[derive(Debug, Clone)]
pub struct ProgressState {
    pub stages: [StageStatus; Stage::ALL.len()],
    pub detail: String,
    pub error: Option<String>,
}

impl Default for ProgressState {
    fn default() -> Self {
        Self {
            stages: [StageStatus::Pending; Stage::ALL.len()],
            detail: String::new(),
            error: None,
        }
    }
}

impl ProgressState {
    fn on_stage(&mut self, stage: Stage) {
        let idx = stage.index();
        for (i, s) in self.stages.iter_mut().enumerate() {
            if i < idx {
                *s = StageStatus::Done;
            } else if i == idx {
                *s = StageStatus::Active;
            }
        }
        self.detail = stage.label().to_string();
    }
    fn finish(&mut self) {
        for s in self.stages.iter_mut() {
            *s = StageStatus::Done;
        }
    }
}

/// A flattened, reviewable repair recommendation.
#[derive(Debug, Clone)]
pub struct FixItem {
    pub file: PathBuf,
    pub change: PlannedChange,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub message: String,
    pub error: bool,
}

/// Side effects the event loop must perform after a key.
#[derive(Debug, Clone)]
pub enum Action {
    None,
    Quit,
    StartDiagnosis,
    StartTest(String),
    ApplyFixes,
    /// User requested export to this path (overwrite checked by the loop).
    ExportReport(String),
    /// User confirmed overwriting the pending export path.
    ConfirmExport,
}

/// Main application state.
pub struct App {
    pub screen: Screen,
    history: Vec<Screen>,
    pub should_quit: bool,
    pub theme: Theme,
    pub tick: usize,

    pub menu_index: usize,
    pub report: Option<Arc<DoctorReport>>,
    pub pending_destination: Option<Screen>,

    pub progress: ProgressState,
    pub job: Job,

    pub selected_finding: usize,
    pub report_scroll: usize,
    pub detail_scroll: usize,

    pub model_index: usize,
    pub test_model: Option<String>,
    pub test: Option<ToolTestReport>,
    pub test_error: Option<String>,
    pub test_scroll: usize,

    pub opencode_scroll: usize,
    pub about_scroll: usize,

    pub fix_plan: Option<FixPlan>,
    pub fix_items: Vec<FixItem>,
    pub selected_fix: usize,
    pub fix_scroll: usize,
    pub fix_h_scroll: usize,
    pub apply_result: Option<ApplyReport>,
    pub apply_error: Option<String>,

    pub export_input: String,
    /// Path awaiting overwrite confirmation in [`Screen::ExportConfirm`].
    pub export_pending: Option<String>,
    pub toast: Option<Toast>,
}

/// Main menu definition: (label, one-line description).
pub const MENU_ITEMS: &[(&str, &str)] = &[
    (
        "Run full diagnosis",
        "Environment, Ollama, OpenCode and findings",
    ),
    ("Test model tool-calling", "Probe an installed Ollama model"),
    (
        "Inspect Ollama models and runtime",
        "Installed/running models and context",
    ),
    (
        "Inspect OpenCode configuration",
        "Files, layers and effective limits",
    ),
    ("Review diagnostic report", "Plain-English full report"),
    (
        "Review and apply recommended fixes",
        "Preview diffs, back up, apply safely",
    ),
    ("About AgentFit", "Version, scope and privacy"),
    ("Exit", "Leave AgentFit"),
];

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        Self {
            screen: Screen::Menu,
            history: Vec::new(),
            should_quit: false,
            theme: Theme::detect(),
            tick: 0,
            menu_index: 0,
            report: None,
            pending_destination: None,
            progress: ProgressState::default(),
            job: Job::Idle,
            selected_finding: 0,
            report_scroll: 0,
            detail_scroll: 0,
            model_index: 0,
            test_model: None,
            test: None,
            test_error: None,
            test_scroll: 0,
            opencode_scroll: 0,
            about_scroll: 0,
            fix_plan: None,
            fix_items: Vec::new(),
            selected_fix: 0,
            fix_scroll: 0,
            fix_h_scroll: 0,
            apply_result: None,
            apply_error: None,
            export_input: "agentfit-report.md".to_string(),
            export_pending: None,
            toast: None,
        }
    }

    pub fn menu_len(&self) -> usize {
        MENU_ITEMS.len()
    }

    pub fn spinner_frame(&self) -> &'static str {
        let frames = self.theme.symbols.spinner;
        frames[self.tick % frames.len()]
    }

    pub fn tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
    }

    pub fn set_toast(&mut self, message: impl Into<String>, error: bool) {
        self.toast = Some(Toast {
            message: message.into(),
            error,
        });
    }

    fn clear_toast(&mut self) {
        self.toast = None;
    }

    /// Push current screen onto history and navigate.
    pub fn navigate(&mut self, next: Screen) {
        if self.screen != next {
            self.history.push(self.screen);
        }
        self.clear_toast();
        self.screen = next;
    }

    /// Replace the current screen without changing history.
    pub fn replace(&mut self, next: Screen) {
        self.clear_toast();
        self.screen = next;
    }

    /// Return to the previous screen, or the menu at the root.
    pub fn back(&mut self) {
        self.clear_toast();
        match self.history.pop() {
            Some(prev) => self.screen = prev,
            None => self.screen = Screen::Menu,
        }
    }

    fn move_selection(index: &mut usize, len: usize, delta: i32) {
        if len == 0 {
            *index = 0;
            return;
        }
        if delta > 0 {
            *index = (*index + 1) % len;
        } else if *index == 0 {
            *index = len - 1;
        } else {
            *index -= 1;
        }
    }

    fn scroll(scroll: &mut usize, delta: i32) {
        if delta > 0 {
            *scroll = scroll.saturating_add(delta as usize);
        } else {
            *scroll = scroll.saturating_sub((-delta) as usize);
        }
    }

    fn start_diagnosis(&mut self) -> Action {
        if self.job != Job::Idle {
            self.set_toast("A background task is already running.", false);
            return Action::None;
        }
        self.progress = ProgressState::default();
        self.job = Job::Diagnosis;
        self.navigate(Screen::Progress);
        Action::StartDiagnosis
    }

    /// Menu items that need a report call this; if no report exists, run one
    /// first and remember the destination.
    fn require_report_or(&mut self, destination: Screen) -> Action {
        if self.report.is_some() {
            self.navigate(destination);
            Action::None
        } else if self.job == Job::Idle {
            self.pending_destination = Some(destination);
            self.start_diagnosis()
        } else {
            self.set_toast("Diagnosis is already running.", false);
            Action::None
        }
    }

    /// Configure the automatic read-only discovery shown on the first
    /// interactive launch.
    ///
    /// This performs no writes: it uses the same diagnosis action as menu
    /// item 1 with default/environment discovery. The event loop executes the
    /// returned [`Action::StartDiagnosis`].
    pub fn begin_first_launch(&mut self) -> Action {
        self.progress = ProgressState::default();
        self.job = Job::Diagnosis;
        self.screen = Screen::Welcome;
        Action::StartDiagnosis
    }

    /// Move from the export path prompt to the overwrite confirmation.
    pub fn begin_export_confirm(&mut self, path: String) {
        self.export_pending = Some(path);
        self.navigate(Screen::ExportConfirm);
    }

    /// Finish a successful export and return to the report viewer, removing
    /// both export screens from the back stack.
    pub fn finish_export(&mut self) {
        self.export_pending = None;
        while matches!(
            self.history.last(),
            Some(Screen::ExportPrompt | Screen::ExportConfirm)
        ) {
            self.history.pop();
        }
        self.screen = Screen::Report;
    }

    /// Handle one key press. Pure state transition + returned side effect.
    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        // Global Ctrl+C always requests a clean quit.
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return Action::Quit;
        }

        // Text entry for the export path.
        if self.screen == Screen::ExportPrompt {
            return self.handle_export_key(key);
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                if self.screen == Screen::Menu {
                    self.should_quit = true;
                    Action::Quit
                } else {
                    self.back();
                    Action::None
                }
            }
            KeyCode::Esc => {
                if self.screen == Screen::Menu {
                    self.should_quit = true;
                    Action::Quit
                } else {
                    self.back();
                    Action::None
                }
            }
            _ => self.handle_screen_key(key),
        }
    }

    fn handle_export_key(&mut self, key: KeyEvent) -> Action {
        match key.code {
            KeyCode::Enter => {
                let path = self.export_input.trim().to_string();
                if path.is_empty() {
                    self.set_toast("Please enter a file path.", true);
                    Action::None
                } else {
                    Action::ExportReport(path)
                }
            }
            KeyCode::Esc => {
                self.back();
                Action::None
            }
            KeyCode::Backspace => {
                self.export_input.pop();
                Action::None
            }
            KeyCode::Char(c) => {
                if !key.modifiers.contains(KeyModifiers::CONTROL) {
                    self.export_input.push(c);
                }
                Action::None
            }
            _ => Action::None,
        }
    }

    fn handle_screen_key(&mut self, key: KeyEvent) -> Action {
        let code = key.code;
        let down = matches!(code, KeyCode::Down | KeyCode::Char('j'));
        let up = matches!(code, KeyCode::Up | KeyCode::Char('k'));
        let page_down = matches!(code, KeyCode::PageDown);
        let page_up = matches!(code, KeyCode::PageUp);
        let left = matches!(code, KeyCode::Left | KeyCode::Char('h'));
        let right = matches!(code, KeyCode::Right | KeyCode::Char('l'));
        let enter = matches!(code, KeyCode::Enter);

        match self.screen {
            Screen::Welcome => {
                // Enter watches the live progress; Esc/q are handled globally
                // and skip to the menu while the worker continues.
                if enter {
                    self.replace(Screen::Progress);
                }
                Action::None
            }

            Screen::Menu => {
                if down {
                    let len = self.menu_len();
                    Self::move_selection(&mut self.menu_index, len, 1);
                } else if up {
                    let len = self.menu_len();
                    Self::move_selection(&mut self.menu_index, len, -1);
                } else if enter {
                    return self.activate_menu();
                }
                Action::None
            }

            Screen::Progress => {
                // Progress is mostly passive; allow scrolling detail and Esc.
                if down {
                    Self::scroll(&mut self.detail_scroll, 1);
                } else if up {
                    Self::scroll(&mut self.detail_scroll, -1);
                }
                Action::None
            }

            Screen::Dashboard => {
                let len = self.report.as_ref().map(|r| r.findings.len()).unwrap_or(0);
                if down {
                    Self::move_selection(&mut self.selected_finding, len, 1);
                } else if up {
                    Self::move_selection(&mut self.selected_finding, len, -1);
                } else if enter && len > 0 {
                    self.detail_scroll = 0;
                    self.navigate(Screen::FindingDetail);
                } else if matches!(code, KeyCode::Char('r') | KeyCode::Char('R')) {
                    self.report_scroll = 0;
                    self.navigate(Screen::Report);
                } else if matches!(code, KeyCode::Char('f') | KeyCode::Char('F')) {
                    return self.require_report_or(Screen::Fixes);
                } else if matches!(code, KeyCode::Char('m') | KeyCode::Char('M')) {
                    return self.require_report_or(Screen::Models);
                } else if matches!(code, KeyCode::Char('t') | KeyCode::Char('T')) {
                    return self.require_report_or(Screen::TestPicker);
                } else if matches!(code, KeyCode::Char('o') | KeyCode::Char('O')) {
                    return self.require_report_or(Screen::OpenCode);
                }
                Action::None
            }

            Screen::FindingDetail => {
                if down {
                    Self::scroll(&mut self.detail_scroll, 1);
                } else if up {
                    Self::scroll(&mut self.detail_scroll, -1);
                } else if page_down {
                    Self::scroll(&mut self.detail_scroll, 12);
                } else if page_up {
                    Self::scroll(&mut self.detail_scroll, -12);
                }
                Action::None
            }

            Screen::Report => {
                if down {
                    Self::scroll(&mut self.report_scroll, 1);
                } else if up {
                    Self::scroll(&mut self.report_scroll, -1);
                } else if page_down {
                    Self::scroll(&mut self.report_scroll, 14);
                } else if page_up {
                    Self::scroll(&mut self.report_scroll, -14);
                } else if matches!(code, KeyCode::Char('e') | KeyCode::Char('E')) {
                    self.export_input = "agentfit-report.md".to_string();
                    self.navigate(Screen::ExportPrompt);
                }
                Action::None
            }

            Screen::Models => {
                let len = self
                    .report
                    .as_ref()
                    .map(|r| r.ollama.models.len())
                    .unwrap_or(0);
                if down {
                    Self::move_selection(&mut self.model_index, len, 1);
                } else if up {
                    Self::move_selection(&mut self.model_index, len, -1);
                } else if enter || matches!(code, KeyCode::Char('t') | KeyCode::Char('T')) {
                    if let Some(name) = self.selected_model_name() {
                        return self.begin_test(name);
                    }
                    self.set_toast("No installed Ollama model selected.", true);
                }
                Action::None
            }

            Screen::TestPicker => {
                let len = self
                    .report
                    .as_ref()
                    .map(|r| r.ollama.models.len())
                    .unwrap_or(0);
                if down {
                    Self::move_selection(&mut self.model_index, len, 1);
                } else if up {
                    Self::move_selection(&mut self.model_index, len, -1);
                } else if enter {
                    if let Some(name) = self.selected_model_name() {
                        return self.begin_test(name);
                    }
                    self.set_toast("No installed Ollama model to test.", true);
                }
                Action::None
            }

            Screen::TestRunning => Action::None,

            Screen::TestResult => {
                if down {
                    Self::scroll(&mut self.test_scroll, 1);
                } else if up {
                    Self::scroll(&mut self.test_scroll, -1);
                } else if page_down {
                    Self::scroll(&mut self.test_scroll, 12);
                } else if page_up {
                    Self::scroll(&mut self.test_scroll, -12);
                }
                Action::None
            }

            Screen::OpenCode => {
                if down {
                    Self::scroll(&mut self.opencode_scroll, 1);
                } else if up {
                    Self::scroll(&mut self.opencode_scroll, -1);
                } else if page_down {
                    Self::scroll(&mut self.opencode_scroll, 14);
                } else if page_up {
                    Self::scroll(&mut self.opencode_scroll, -14);
                }
                Action::None
            }

            Screen::Fixes => {
                let len = self.fix_items.len();
                if down {
                    Self::move_selection(&mut self.selected_fix, len, 1);
                } else if up {
                    Self::move_selection(&mut self.selected_fix, len, -1);
                } else if enter && len > 0 {
                    self.fix_scroll = 0;
                    self.fix_h_scroll = 0;
                    self.navigate(Screen::FixPreview);
                }
                Action::None
            }

            Screen::FixPreview => {
                if down {
                    Self::scroll(&mut self.fix_scroll, 1);
                } else if up {
                    Self::scroll(&mut self.fix_scroll, -1);
                } else if page_down {
                    Self::scroll(&mut self.fix_scroll, 12);
                } else if page_up {
                    Self::scroll(&mut self.fix_scroll, -12);
                } else if left {
                    Self::scroll(&mut self.fix_h_scroll, -8);
                } else if right {
                    Self::scroll(&mut self.fix_h_scroll, 8);
                } else if matches!(code, KeyCode::Char('a') | KeyCode::Char('A'))
                    && self.fix_plan.is_some()
                    && self.job == Job::Idle
                {
                    self.navigate(Screen::ConfirmApply);
                }
                Action::None
            }

            Screen::ConfirmApply => {
                if matches!(
                    code,
                    KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter
                ) {
                    if self.job == Job::Idle {
                        self.apply_result = None;
                        self.apply_error = None;
                        self.job = Job::Apply;
                        self.replace(Screen::ApplyResult);
                        return Action::ApplyFixes;
                    }
                } else if matches!(code, KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc) {
                    self.back();
                }
                Action::None
            }

            Screen::ApplyResult => {
                if self.job == Job::Idle && enter {
                    self.back();
                }
                Action::None
            }

            Screen::About => {
                if down {
                    Self::scroll(&mut self.about_scroll, 1);
                } else if up {
                    Self::scroll(&mut self.about_scroll, -1);
                } else if page_down {
                    Self::scroll(&mut self.about_scroll, 10);
                } else if page_up {
                    Self::scroll(&mut self.about_scroll, -10);
                } else if enter {
                    self.back();
                }
                Action::None
            }

            Screen::ExportPrompt => Action::None, // handled earlier

            Screen::ExportConfirm => {
                if matches!(code, KeyCode::Char('y') | KeyCode::Char('Y')) || enter {
                    if self.export_pending.is_some() {
                        Action::ConfirmExport
                    } else {
                        // Defensive: nothing pending, return to the prompt.
                        self.back();
                        Action::None
                    }
                } else if matches!(code, KeyCode::Char('n') | KeyCode::Char('N')) {
                    self.export_pending = None;
                    self.back();
                    Action::None
                } else {
                    Action::None
                }
            }
        }
    }

    fn activate_menu(&mut self) -> Action {
        match self.menu_index {
            0 => self.start_diagnosis(),
            1 => self.require_report_or(Screen::TestPicker),
            2 => self.require_report_or(Screen::Models),
            3 => self.require_report_or(Screen::OpenCode),
            4 => self.require_report_or(Screen::Report),
            5 => self.require_report_or(Screen::Fixes),
            6 => {
                self.navigate(Screen::About);
                Action::None
            }
            7 => {
                self.should_quit = true;
                Action::Quit
            }
            _ => Action::None,
        }
    }

    fn selected_model_name(&self) -> Option<String> {
        let models = &self.report.as_ref()?.ollama.models;
        models.get(self.model_index).map(|m| m.name.clone())
    }

    fn begin_test(&mut self, model: String) -> Action {
        if self.job != Job::Idle {
            self.set_toast("A background task is already running.", false);
            return Action::None;
        }
        self.test_model = Some(model.clone());
        self.test = None;
        self.test_error = None;
        self.test_scroll = 0;
        self.job = Job::Test;
        self.navigate(Screen::TestRunning);
        Action::StartTest(model)
    }

    /// Consume a worker message and update state.
    pub fn handle_worker(&mut self, msg: WorkerMsg) {
        match msg {
            WorkerMsg::Stage(stage) => {
                // First real stage event moves the branded welcome to the
                // nine-stage progress view.
                if self.screen == Screen::Welcome {
                    self.replace(Screen::Progress);
                }
                self.progress.on_stage(stage);
            }
            WorkerMsg::Detail(detail) => {
                self.progress.detail = detail;
            }
            WorkerMsg::Diagnosis(result) => {
                self.job = Job::Idle;
                match result {
                    Ok(report) => {
                        let report = Arc::new(report);
                        self.selected_finding = 0;
                        self.model_index = 0;
                        self.selected_fix = 0;
                        self.fix_scroll = 0;
                        self.fix_items.clear();
                        let plan = build_plan(&report);
                        for file in &plan.files {
                            for change in &file.changes {
                                self.fix_items.push(FixItem {
                                    file: file.file.clone(),
                                    change: change.clone(),
                                });
                            }
                        }
                        self.fix_plan = Some(plan);
                        self.report = Some(report);
                        self.progress.finish();
                        if matches!(self.screen, Screen::Progress | Screen::Welcome) {
                            if let Some(dest) = self.pending_destination.take() {
                                self.replace(dest);
                            } else {
                                self.replace(Screen::Dashboard);
                            }
                        } else {
                            self.pending_destination = None;
                            self.set_toast(
                                "Diagnosis complete. Open Review diagnostic report.",
                                false,
                            );
                        }
                    }
                    Err(e) => {
                        self.progress.error = Some(e.clone());
                        // If the failure arrives while still on the welcome
                        // screen, reveal the recoverable progress/error view.
                        if self.screen == Screen::Welcome {
                            self.replace(Screen::Progress);
                        }
                        if self.screen != Screen::Progress {
                            self.set_toast(format!("Diagnosis failed: {e}"), true);
                        }
                    }
                }
            }
            WorkerMsg::Test(result) => {
                self.job = Job::Idle;
                match result {
                    Ok(test) => {
                        self.test = Some(test);
                        self.test_error = None;
                        self.test_scroll = 0;
                        if self.screen == Screen::TestRunning {
                            self.replace(Screen::TestResult);
                        } else {
                            self.set_toast("Tool test complete.", false);
                        }
                    }
                    Err(e) => {
                        self.test = None;
                        self.test_error = Some(e);
                        if self.screen == Screen::TestRunning {
                            self.replace(Screen::TestResult);
                        }
                    }
                }
            }
            WorkerMsg::Apply(result) => {
                self.job = Job::Idle;
                match result {
                    Ok(apply) => {
                        let failed = !apply.errors.is_empty();
                        self.apply_result = Some(apply);
                        self.apply_error = None;
                        if failed {
                            self.set_toast("Some files could not be applied; see details.", true);
                        }
                    }
                    Err(e) => {
                        self.apply_result = None;
                        self.apply_error = Some(e);
                    }
                }
                if self.screen != Screen::ApplyResult {
                    self.replace(Screen::ApplyResult);
                }
            }
        }
    }
}
