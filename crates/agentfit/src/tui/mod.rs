//! Interactive terminal application (Ratatui + Crossterm).
//!
//! Architecture:
//! - [`app`] holds all state, navigation and the pure key state-machine.
//! - [`render`] / [`render_flows`] draw that state (no diagnostics here).
//! - [`report`] presents the existing core report in plain language.
//! - [`worker`] runs existing `agentfit_core` operations off the UI thread.
//!
//! The diagnostic engine is never re-implemented in the TUI.

pub mod app;
pub mod render;
pub mod render_flows;
pub mod report;
pub mod theme;
pub mod widgets;
pub mod worker;

use std::io::{self, Stdout};
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use agentfit_core::DoctorRequest;

use app::{Action, App};
use worker::WorkerMsg;

#[cfg(test)]
mod tests;

/// True only when both stdin and stdout are real terminals.
pub fn is_interactive() -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// Install a panic hook that leaves the terminal in a usable state.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        previous(info);
    }));
}

/// Launch the interactive application. Returns after a clean exit.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    install_panic_hook();
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_loop(&mut terminal);

    // Always restore, even when the loop returned an error.
    disable_raw_mode().ok();
    execute!(terminal.backend_mut(), LeaveAlternateScreen).ok();
    terminal.show_cursor().ok();

    result
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();
    let (tx, rx) = mpsc::channel::<WorkerMsg>();

    loop {
        terminal.draw(|frame| render::draw(frame, &app))?;

        // Poll briefly so worker messages and the spinner stay responsive and
        // keyboard input is never blocked by a long diagnostic.
        if event::poll(Duration::from_millis(80))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    let action = app.handle_key(key);
                    execute_action(action, &mut app, &tx)?;
                }
            }
        }

        while let Ok(msg) = rx.try_recv() {
            app.handle_worker(msg);
        }
        app.tick();

        if app.should_quit {
            break;
        }
    }
    Ok(())
}

fn execute_action(
    action: Action,
    app: &mut App,
    tx: &Sender<WorkerMsg>,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        Action::None | Action::Quit => {}
        Action::StartDiagnosis => {
            let request = DoctorRequest::from_env().map_err(|e| e.to_string())?;
            worker::spawn_diagnosis(tx.clone(), request);
        }
        Action::StartTest(model) => {
            worker::spawn_test(tx.clone(), model);
        }
        Action::ApplyFixes => {
            if let Some(plan) = app.fix_plan.clone() {
                worker::spawn_apply(tx.clone(), plan);
            } else {
                app.set_toast("No fix plan available.", true);
            }
        }
        Action::ExportReport(path) => {
            if let Some(report) = &app.report {
                match report::export_markdown(report, Path::new(&path)) {
                    Ok(bytes) => {
                        app.set_toast(format!("Exported {bytes} bytes to {path}"), false);
                        app.back();
                    }
                    Err(e) => app.set_toast(format!("Export failed: {e}"), true),
                }
            }
        }
    }
    Ok(())
}
