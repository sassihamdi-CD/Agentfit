//! Primary screens: menu, diagnosis progress, dashboard, finding detail,
//! report viewer, about and the export prompt.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use agentfit_core::progress::Stage;

use super::app::{App, MENU_ITEMS, Screen, StageStatus};
use super::report::{Tone, build_blocks, severity_tone, why_matters};
use super::widgets::{centered_rect, render_footer, render_header, render_message, scroll_view};
use super::{render_flows, widgets};

/// Root draw call.
pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let chrome = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .split(area);

    render_header(f, chrome[0], app);
    let content = chrome[1];

    match app.screen {
        Screen::Menu => render_menu(f, content, app),
        Screen::Progress => render_progress(f, content, app),
        Screen::Dashboard => render_dashboard(f, content, app),
        Screen::FindingDetail => render_finding_detail(f, content, app),
        Screen::Report => render_report(f, content, app),
        Screen::ExportPrompt => {
            render_report(f, content, app);
            render_export_modal(f, content, app);
        }
        Screen::About => render_about(f, content, app),
        Screen::Models => render_flows::render_models(f, content, app),
        Screen::TestPicker => render_flows::render_test_picker(f, content, app),
        Screen::TestRunning => render_flows::render_test_running(f, content, app),
        Screen::TestResult => render_flows::render_test_result(f, content, app),
        Screen::OpenCode => render_flows::render_opencode(f, content, app),
        Screen::Fixes => render_flows::render_fixes(f, content, app),
        Screen::FixPreview => render_flows::render_fix_preview(f, content, app),
        Screen::ConfirmApply => {
            render_flows::render_fix_preview(f, content, app);
            render_flows::render_confirm_modal(f, content, app);
        }
        Screen::ApplyResult => render_flows::render_apply_result(f, content, app),
    }

    render_footer(f, chrome[2], app);
    render_toast(f, content, app);
}

fn render_toast(f: &mut Frame, area: Rect, app: &App) {
    let Some(toast) = &app.toast else { return };
    let width = (area.width.saturating_sub(4)).min(100);
    let rect = Rect {
        x: area.x + 1,
        y: area.bottom().saturating_sub(2),
        width,
        height: 1,
    };
    let style = if toast.error {
        app.theme.bold(app.theme.error)
    } else {
        app.theme.bold(app.theme.ok)
    };
    let text = format!(" {} ", toast.message);
    let text: String = text.chars().take(width as usize).collect();
    f.render_widget(Paragraph::new(text).style(style), rect);
}

// ---------------------------------------------------------------------------
// Menu
// ---------------------------------------------------------------------------

fn render_menu(f: &mut Frame, area: Rect, app: &App) {
    let cols = Layout::horizontal([Constraint::Min(26), Constraint::Min(24)]).split(area);

    let items: Vec<ListItem> = MENU_ITEMS
        .iter()
        .enumerate()
        .map(|(i, (label, _))| {
            let marker = if i == app.menu_index {
                app.theme.symbols.selected
            } else {
                " "
            };
            let style = if i == app.menu_index {
                app.theme.bold(app.theme.accent)
            } else {
                app.theme.styled(app.theme.text)
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {marker} "), style),
                Span::styled(*label, style),
            ]))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(app.theme.styled(app.theme.border))
                .title(Span::styled(" AgentFit ", app.theme.title_style())),
        )
        .highlight_style(app.theme.bold(app.theme.accent));
    let mut state = ListState::default();
    state.select(Some(app.menu_index));
    f.render_stateful_widget(list, cols[0], &mut state);

    // Right-hand detail / status panel.
    let (_, description) = MENU_ITEMS[app.menu_index];
    let mut lines = vec![
        Line::from(Span::styled(
            MENU_ITEMS[app.menu_index].0,
            app.theme.bold(app.theme.title),
        )),
        Line::from(""),
        Line::from(Span::styled(description, app.theme.styled(app.theme.text))),
        Line::from(""),
    ];

    if let Some(report) = &app.report {
        let s = &report.summary;
        lines.push(Line::from(Span::styled(
            "Last diagnosis",
            app.theme.bold(app.theme.accent),
        )));
        lines.push(Line::from(format!(
            "  {} findings · {} fixable",
            s.critical + s.high + s.medium + s.low + s.info,
            s.fixable_findings
        )));
        lines.push(Line::from(format!(
            "  Ollama: {}",
            if report.ollama.reachable {
                "reachable"
            } else {
                "unreachable"
            }
        )));
        lines.push(Line::from(format!(
            "  OpenCode: {}",
            if report.opencode.installed {
                "installed"
            } else {
                "not detected"
            }
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "No diagnosis yet.",
            app.theme.styled(app.theme.muted),
        )));
        lines.push(Line::from(Span::styled(
            "Choose “Run full diagnosis” to begin.",
            app.theme.styled(app.theme.muted),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Everything runs locally. No telemetry.",
        app.theme.styled(app.theme.muted),
    )));

    let panel = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(app.theme.styled(app.theme.border))
            .title(Span::styled(" Details ", app.theme.title_style())),
    );
    f.render_widget(panel, cols[1]);
}

// ---------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------

fn render_progress(f: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(" Running diagnosis ", app.theme.title_style()));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let rows = Layout::vertical([
        Constraint::Length(Stage::ALL.len() as u16 + 1),
        Constraint::Min(3),
    ])
    .split(inner);

    let mut lines: Vec<Line> = Vec::new();
    for (i, stage) in Stage::ALL.iter().enumerate() {
        let status = app.progress.stages[i];
        let (glyph, style) = match status {
            StageStatus::Done => (app.theme.symbols.ok, app.theme.bold(app.theme.ok)),
            StageStatus::Active => (app.spinner_frame(), app.theme.bold(app.theme.warn)),
            StageStatus::Pending => (" ", app.theme.styled(app.theme.muted)),
        };
        let label_style = if status == StageStatus::Pending {
            app.theme.styled(app.theme.muted)
        } else {
            app.theme.styled(app.theme.text)
        };
        lines.push(Line::from(vec![
            Span::styled(format!("  {glyph}  "), style),
            Span::styled(stage.label(), label_style),
        ]));
    }
    f.render_widget(Paragraph::new(lines), rows[0]);

    let mut detail = vec![Line::from(Span::styled(
        app.progress.detail.clone(),
        app.theme.styled(app.theme.info),
    ))];
    if let Some(err) = &app.progress.error {
        detail.push(Line::from(""));
        detail.push(Line::from(Span::styled(
            format!("Error: {err}"),
            app.theme.bold(app.theme.error),
        )));
        detail.push(Line::from(Span::styled(
            "Press Esc to return; the engine error is also available via `agentfit doctor`.",
            app.theme.styled(app.theme.muted),
        )));
    } else if app.job == super::app::Job::Diagnosis {
        detail.push(Line::from(Span::styled(
            "Contacting local services with bounded timeouts…",
            app.theme.styled(app.theme.muted),
        )));
    }
    f.render_widget(Paragraph::new(detail).wrap(Wrap { trim: false }), rows[1]);
}

// ---------------------------------------------------------------------------
// Dashboard
// ---------------------------------------------------------------------------

fn render_dashboard(f: &mut Frame, area: Rect, app: &App) {
    let Some(report) = &app.report else {
        render_message(
            f,
            area,
            &app.theme,
            "Dashboard",
            "No diagnosis available. Run “Run full diagnosis” from the menu.",
        );
        return;
    };

    let layout = Layout::vertical([Constraint::Length(5), Constraint::Min(0)]).split(area);

    // Summary cards.
    let s = &report.summary;
    let cards = Layout::horizontal([
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
    ])
    .split(layout[0]);

    f.render_widget(
        summary_card(&app.theme, "CRITICAL", s.critical.to_string(), Tone::Bad),
        cards[0],
    );
    f.render_widget(
        summary_card(&app.theme, "HIGH", s.high.to_string(), Tone::Bad),
        cards[1],
    );
    f.render_widget(
        summary_card(
            &app.theme,
            "WARNINGS",
            (s.medium + s.low).to_string(),
            Tone::Warn,
        ),
        cards[2],
    );
    f.render_widget(
        summary_card(
            &app.theme,
            "FIXABLE",
            s.fixable_findings.to_string(),
            Tone::Good,
        ),
        cards[3],
    );

    // Findings list.
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(
            format!(
                " Findings ({}) — Enter details · r report · f fixes ",
                report.findings.len()
            ),
            app.theme.title_style(),
        ));
    let inner = block.inner(layout[1]);
    f.render_widget(block, layout[1]);

    if report.findings.is_empty() {
        f.render_widget(
            Paragraph::new(Span::styled(
                "No problems detected by the available checks.",
                app.theme.bold(app.theme.ok),
            )),
            inner,
        );
        return;
    }

    let items: Vec<ListItem> = report
        .findings
        .iter()
        .map(|finding| {
            let tone = severity_tone(finding.severity);
            let (glyph, color) = match tone {
                Tone::Bad => (app.theme.symbols.error, app.theme.error),
                Tone::Warn => (app.theme.symbols.warn, app.theme.warn),
                Tone::Good => (app.theme.symbols.ok, app.theme.ok),
                Tone::Info => (app.theme.symbols.info, app.theme.info),
                _ => (app.theme.symbols.bullet, app.theme.muted),
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {glyph} "), app.theme.bold(color)),
                Span::styled(
                    format!("[{}] ", finding.severity.label()),
                    app.theme.bold(color),
                ),
                Span::styled(finding.title.clone(), app.theme.styled(app.theme.text)),
                Span::styled(
                    format!("  {}", finding.id),
                    app.theme.styled(app.theme.muted),
                ),
            ]))
        })
        .collect();

    let list = List::new(items)
        .highlight_style(app.theme.bold(app.theme.accent))
        .highlight_symbol(app.theme.symbols.selected);
    let mut state = ListState::default();
    state.select(Some(app.selected_finding.min(report.findings.len() - 1)));
    f.render_stateful_widget(list, inner, &mut state);
}

fn summary_card<'a>(
    theme: &super::theme::Theme,
    title: &'a str,
    value: String,
    tone: Tone,
) -> Paragraph<'a> {
    let value_style = match tone {
        Tone::Bad => theme.bold(theme.error),
        Tone::Warn => theme.bold(theme.warn),
        Tone::Good => theme.bold(theme.ok),
        _ => theme.bold(theme.title),
    };
    Paragraph::new(vec![
        Line::from(Span::styled(title, theme.styled(theme.muted))),
        Line::from(Span::styled(value, value_style)),
    ])
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(theme.styled(theme.border)),
    )
}

// ---------------------------------------------------------------------------
// Finding detail
// ---------------------------------------------------------------------------

fn render_finding_detail(f: &mut Frame, area: Rect, app: &App) {
    let Some(report) = &app.report else {
        render_message(f, area, &app.theme, "Finding", "No diagnosis available.");
        return;
    };
    let Some(finding) = report.findings.get(app.selected_finding) else {
        render_message(
            f,
            area,
            &app.theme,
            "Finding",
            "Select a finding from the dashboard.",
        );
        return;
    };

    let tone = severity_tone(finding.severity);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!("[{}] {}", finding.severity.label(), finding.title),
        app.theme.bold(match tone {
            Tone::Bad => app.theme.error,
            Tone::Warn => app.theme.warn,
            Tone::Good => app.theme.ok,
            _ => app.theme.info,
        }),
    )));
    lines.push(Line::from(Span::styled(
        finding.id.clone(),
        app.theme.styled(app.theme.muted),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "What was detected",
        app.theme.bold(app.theme.accent),
    )));
    lines.push(Line::from(finding.message.clone()));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Why it matters",
        app.theme.bold(app.theme.accent),
    )));
    lines.push(Line::from(why_matters(&finding.id)));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "What you can do next",
        app.theme.bold(app.theme.accent),
    )));
    for (i, step) in finding.remediation.iter().enumerate() {
        lines.push(Line::from(format!("  {}. {step}", i + 1)));
    }
    if let Some(target) = &finding.target {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Technical location",
            app.theme.bold(app.theme.accent),
        )));
        lines.push(Line::from(Span::styled(
            format!("{}  {}", target.file.display(), target.pointer),
            app.theme.styled(app.theme.muted),
        )));
    }
    if !finding.fixes.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Safe automatic fix available — open Fixes (f) to preview.",
            app.theme.bold(app.theme.ok),
        )));
    }

    let width = area.width.saturating_sub(4);
    let mut wrapped_lines: Vec<Line> = Vec::new();
    for line in lines {
        let text = line.to_string();
        for segment in widgets::wrap_words(&text, width as usize) {
            wrapped_lines.push(Line::from(segment));
        }
    }
    scroll_view(
        f,
        area,
        " Finding detail ",
        wrapped_lines,
        app.detail_scroll,
        &app.theme,
    );
}

// ---------------------------------------------------------------------------
// Full report
// ---------------------------------------------------------------------------

fn render_report(f: &mut Frame, area: Rect, app: &App) {
    let Some(report) = &app.report else {
        render_message(
            f,
            area,
            &app.theme,
            "Report",
            "No diagnosis yet. Run “Run full diagnosis” first.",
        );
        return;
    };
    let blocks = build_blocks(report);
    let lines = super::widgets::plain_lines(&blocks, &app.theme, area.width.saturating_sub(2));
    scroll_view(
        f,
        area,
        " Diagnostic report · e export Markdown · Esc back ",
        lines,
        app.report_scroll,
        &app.theme,
    );
}

// ---------------------------------------------------------------------------
// About
// ---------------------------------------------------------------------------

fn render_about(f: &mut Frame, area: Rect, app: &App) {
    let text = vec![
        Line::from(Span::styled("AGENTFIT", app.theme.title_style())),
        Line::from(Span::styled(
            "Local AI Coding Environment Doctor",
            app.theme.bold(app.theme.accent),
        )),
        Line::from(""),
        Line::from(format!("Version: {}", env!("CARGO_PKG_VERSION"))),
        Line::from("Diagnoses local Ollama + OpenCode configuration and offers safe repairs."),
        Line::from(""),
        Line::from(Span::styled("Scope", app.theme.bold(app.theme.accent))),
        Line::from("- Native Ollama /api/chat tool-call probe (not an OpenCode E2E test)."),
        Line::from("- Context: native window vs Modelfile num_ctx vs live /api/ps allocation."),
        Line::from("- Repairs only numeric limit.* fields, with backup, validation and rollback."),
        Line::from(""),
        Line::from(Span::styled("Privacy", app.theme.bold(app.theme.ok))),
        Line::from("Everything runs locally. No telemetry, no uploads, no external LLM calls."),
        Line::from(""),
        Line::from(Span::styled("CLI", app.theme.bold(app.theme.accent))),
        Line::from(
            "agentfit doctor [--json] · agentfit test MODEL · agentfit fix --dry-run|--apply",
        ),
    ];
    let paragraph = Paragraph::new(text).wrap(Wrap { trim: false }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(app.theme.styled(app.theme.border))
            .title(Span::styled(" About ", app.theme.title_style())),
    );
    f.render_widget(paragraph, area);
}

// ---------------------------------------------------------------------------
// Export path modal
// ---------------------------------------------------------------------------

fn render_export_modal(f: &mut Frame, area: Rect, app: &App) {
    let rect = centered_rect(70, 44, area);
    f.render_widget(ratatui::widgets::Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.bold(app.theme.accent))
        .title(Span::styled(
            " Export Markdown report ",
            app.theme.title_style(),
        ));
    let inner = block.inner(rect);
    f.render_widget(block, rect);

    let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(inner);
    let input = Paragraph::new(app.export_input.as_str())
        .style(app.theme.styled(app.theme.text))
        .block(Block::default().borders(Borders::ALL).title(" File path "));
    f.render_widget(input, rows[0]);
    f.render_widget(
        Paragraph::new("Enter saves a readable .md report. Esc cancels.")
            .style(app.theme.styled(app.theme.muted)),
        rows[1],
    );
}
