//! Primary screens: menu, diagnosis progress, dashboard, finding detail,
//! report viewer, about and the export prompt.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use agentfit_core::Severity;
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

    // Reserve a dedicated one-row toast bar so transient messages never
    // overlap or garble list/report content.
    let (content, toast_area) = if app.toast.is_some() {
        let rows = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).split(chrome[1]);
        (rows[0], Some(rows[1]))
    } else {
        (chrome[1], None)
    };

    match app.screen {
        Screen::Welcome => render_welcome(f, content, app),
        Screen::Menu => render_menu(f, content, app),
        Screen::Progress => render_progress(f, content, app),
        Screen::Dashboard => render_dashboard(f, content, app),
        Screen::FindingDetail => render_finding_detail(f, content, app),
        Screen::Report => render_report(f, content, app),
        Screen::ExportPrompt => {
            render_report(f, content, app);
            render_export_modal(f, content, app);
        }
        Screen::ExportConfirm => {
            render_report(f, content, app);
            render_export_confirm_modal(f, content, app);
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
    if let Some(area) = toast_area {
        render_toast_bar(f, area, app);
    }
}

/// Dedicated full-width toast bar with a solid reversed style.
fn render_toast_bar(f: &mut Frame, area: Rect, app: &App) {
    let Some(toast) = &app.toast else { return };
    let glyph = if toast.error {
        app.theme.symbols.error
    } else {
        app.theme.symbols.ok
    };
    let width = area.width as usize;
    let message = widgets::fit_line(
        &format!(" {glyph} {} ", toast.message),
        width.saturating_sub(1),
    );
    // Pad to the full row so the reversed highlight forms a continuous bar.
    let mut text = message;
    if text.chars().count() < width {
        text.push_str(&" ".repeat(width - text.chars().count()));
    }
    f.render_widget(Paragraph::new(text).style(app.theme.selection()), area);
}

// ---------------------------------------------------------------------------
// Menu
// ---------------------------------------------------------------------------

/// Branded first-launch welcome. Discovery starts automatically from the event
/// loop; this view only explains what is about to happen and shows liveness.
fn render_welcome(f: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;

    let width = area.width.saturating_sub(2).min(78);
    let height = area.height.saturating_sub(0).min(22);
    let v = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(height),
        Constraint::Min(0),
    ])
    .split(area);
    let h = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(width),
        Constraint::Min(0),
    ])
    .split(v[1]);
    let rect = h[1];

    let status = if app.progress.detail.is_empty() {
        format!(
            "{}  Starting automatic read-only check…",
            app.spinner_frame()
        )
    } else {
        format!("{}  {}", app.spinner_frame(), app.progress.detail)
    };

    let mut lines: Vec<Line> = vec![
        Line::from(""),
        Line::from(Span::styled("A G E N T F I T", theme.wordmark())),
        Line::from(Span::styled(
            "Local AI Coding Environment Doctor",
            theme.bold(theme.accent),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "Welcome. AgentFit inspects this machine's local AI coding setup and \
             explains what needs attention — without changing anything.",
            theme.text_style(),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "This read-only check will:",
            theme.bold(theme.title),
        )),
        Line::from("  - detect the system and local Ollama runtime"),
        Line::from("  - list installed models and their context limits"),
        Line::from("  - inspect running model memory allocation"),
        Line::from("  - parse OpenCode configuration layers"),
        Line::from("  - compare configured and native context"),
        Line::from(""),
        Line::from(Span::styled(
            format!(
                "{} No downloads, no config changes, no telemetry.",
                theme.symbols.ok
            ),
            theme.bold(theme.ok),
        )),
        Line::from(""),
        Line::from(Span::styled(status, theme.bold(theme.warn))),
        Line::from(Span::styled(
            "Enter: watch detailed progress   ·   Esc: skip to menu",
            theme.muted_style(),
        )),
    ];
    // Wrap the prose lines to the modal width so narrow terminals stay tidy.
    let inner_width = width.saturating_sub(4) as usize;
    let mut wrapped: Vec<Line> = Vec::new();
    for line in lines.drain(..) {
        let text = line.to_string();
        if text.is_empty() {
            wrapped.push(Line::from(""));
            continue;
        }
        // Preserve the style of the first span for the wrapped segments.
        let style = line.spans.first().map(|s| s.style).unwrap_or_default();
        for seg in widgets::wrap_words(&text, inner_width) {
            wrapped.push(Line::from(Span::styled(seg, style)));
        }
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.styled(theme.border))
        .title(Span::styled(" Welcome ", theme.title_style()));
    f.render_widget(Paragraph::new(wrapped).block(block), rect);
}

fn render_menu(f: &mut Frame, area: Rect, app: &App) {
    // On narrow terminals stack the menu above the details panel.
    if area.width >= 84 {
        let cols = Layout::horizontal([Constraint::Min(34), Constraint::Min(28)]).split(area);
        render_menu_list(f, cols[0], app);
        render_menu_details(f, cols[1], app);
    } else {
        // Compact (narrow) layout: keep all eight menu rows visible by giving
        // the list its exact 8 items + 2 border rows, and use the remaining
        // space for a short selected-item description strip.
        let desc_h = area.height.saturating_sub(10).clamp(2, 8);
        let rows = Layout::vertical([Constraint::Min(10), Constraint::Length(desc_h)]).split(area);
        render_menu_list(f, rows[0], app);
        render_menu_compact(f, rows[1], app);
    }
}

/// One-to-few-line selected-item description for narrow/short terminals.
fn render_menu_compact(f: &mut Frame, area: Rect, app: &App) {
    let (title, description) = MENU_ITEMS[app.menu_index];
    let width = area.width as usize;
    let body_rows = area.height.saturating_sub(1) as usize;

    let mut lines: Vec<Line> = vec![Line::from(Span::styled(
        format!(" {title}"),
        app.theme.bold(app.theme.accent),
    ))];

    let segments = widgets::wrap_words(description, width.saturating_sub(2));
    let visible = segments.len().min(body_rows);
    for seg in segments.iter().take(visible) {
        lines.push(Line::from(Span::styled(
            format!(" {seg}"),
            app.theme.text_style(),
        )));
    }
    if segments.len() > visible {
        // Signal that more explanatory text exists after opening the item.
        if let Some(last) = lines.last_mut() {
            last.spans.push(Span::styled(" …", app.theme.muted_style()));
        }
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn render_menu_list(f: &mut Frame, area: Rect, app: &App) {
    // Plain items: Ratatui paints the selected row with highlight_style,
    // giving a full-width reversed bar unmistakable on any terminal theme.
    let items: Vec<ListItem> = MENU_ITEMS
        .iter()
        .map(|(label, _)| {
            ListItem::new(Line::from(Span::styled(
                format!(" {label}"),
                app.theme.text_style(),
            )))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(app.theme.styled(app.theme.border))
                .title(Span::styled(" Menu ", app.theme.title_style())),
        )
        .highlight_style(app.theme.selection())
        .highlight_symbol(app.theme.symbols.selected);
    let mut state = ListState::default();
    state.select(Some(app.menu_index));
    f.render_stateful_widget(list, area, &mut state);
}

fn render_menu_details(f: &mut Frame, area: Rect, app: &App) {
    let (title, description) = MENU_ITEMS[app.menu_index];
    let mut lines = vec![
        Line::from(Span::styled(
            "Understand your local AI setup.",
            app.theme.bold(app.theme.title),
        )),
        Line::from(Span::styled(
            "Detect problems · verify tool calling · fix configuration safely.",
            app.theme.muted_style(),
        )),
        Line::from(""),
        Line::from(Span::styled(title, app.theme.bold(app.theme.accent))),
        Line::from(Span::styled(description, app.theme.text_style())),
        Line::from(""),
    ];

    if let Some(report) = &app.report {
        let s = &report.summary;
        lines.push(Line::from(Span::styled(
            "Last diagnosis",
            app.theme.bold(app.theme.accent),
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "  {} findings · {} safe fix(es)",
                s.critical + s.high + s.medium + s.low + s.info,
                s.fixable_findings
            ),
            app.theme.text_style(),
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "  Ollama: {}",
                if report.ollama.reachable {
                    "reachable"
                } else {
                    "unreachable"
                }
            ),
            if report.ollama.reachable {
                app.theme.bold(app.theme.ok)
            } else {
                app.theme.bold(app.theme.error)
            },
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "  OpenCode: {}",
                if report.opencode.installed {
                    "installed"
                } else {
                    "not detected"
                }
            ),
            if report.opencode.installed {
                app.theme.bold(app.theme.ok)
            } else {
                app.theme.bold(app.theme.warn)
            },
        )));
    } else {
        lines.push(Line::from(Span::styled(
            "No diagnosis yet.",
            app.theme.text_style(),
        )));
        lines.push(Line::from(Span::styled(
            "Choose “Run full diagnosis” to begin.",
            app.theme.muted_style(),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(
            "{} Local-only · no telemetry · no uploads",
            app.theme.symbols.ok
        ),
        app.theme.bold(app.theme.ok),
    )));

    let panel = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(app.theme.styled(app.theme.border))
            .title(Span::styled(" Details ", app.theme.title_style())),
    );
    f.render_widget(panel, area);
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
            StageStatus::Pending => (" ", app.theme.muted_style()),
        };
        let label_style = if status == StageStatus::Pending {
            app.theme.muted_style()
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
            app.theme.muted_style(),
        )));
    } else if app.job == super::app::Job::Diagnosis {
        detail.push(Line::from(Span::styled(
            "Contacting local services with bounded timeouts…",
            app.theme.muted_style(),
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

    let layout = Layout::vertical([
        Constraint::Length(4),
        Constraint::Length(5),
        Constraint::Min(0),
    ])
    .split(area);

    let s = &report.summary;

    // Concise overall assessment + the single most important next action.
    render_assessment_banner(f, layout[0], app, report);

    // Summary cards.
    let cards = Layout::horizontal([
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
    ])
    .split(layout[1]);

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

    // Findings list. Title carries the count; shortcuts live in the footer.
    let findings_title = if area.width >= 96 {
        format!(
            " Findings ({}) — Enter details · r report · f fixes ",
            report.findings.len()
        )
    } else {
        format!(" Findings ({}) · Enter ", report.findings.len())
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(findings_title, app.theme.title_style()));
    let inner = block.inner(layout[2]);
    f.render_widget(block, layout[2]);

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

    let title_width = inner.width.saturating_sub(16) as usize;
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
            let title_segments = widgets::wrap_words(&finding.title, title_width.max(12));
            let mut rows: Vec<Line> = Vec::new();
            for (i, segment) in title_segments.iter().enumerate() {
                if i == 0 {
                    rows.push(Line::from(vec![
                        Span::styled(format!(" {glyph} "), app.theme.bold(color)),
                        Span::styled(
                            format!("[{}] ", finding.severity.label()),
                            app.theme.bold(color),
                        ),
                        Span::styled(segment.clone(), app.theme.text_style()),
                    ]));
                } else {
                    rows.push(Line::from(Span::styled(
                        format!("      {segment}"),
                        app.theme.text_style(),
                    )));
                }
            }
            rows.push(Line::from(Span::styled(
                format!("        {}", finding.id),
                app.theme.muted_style(),
            )));
            ListItem::new(rows)
        })
        .collect();

    let list = List::new(items)
        .highlight_style(app.theme.selection())
        .highlight_symbol(app.theme.symbols.selected);
    let mut state = ListState::default();
    state.select(Some(app.selected_finding.min(report.findings.len() - 1)));
    f.render_stateful_widget(list, inner, &mut state);
}

/// Top-of-dashboard plain-language verdict, top issue and next action.
fn render_assessment_banner(
    f: &mut Frame,
    area: Rect,
    app: &App,
    report: &agentfit_core::DoctorReport,
) {
    let theme = &app.theme;
    let s = &report.summary;

    // Highest-priority finding, independent of list ordering.
    let top = report
        .findings
        .iter()
        .find(|x| matches!(x.severity, Severity::Critical))
        .or_else(|| {
            report
                .findings
                .iter()
                .find(|x| matches!(x.severity, Severity::High))
        })
        .or_else(|| {
            report
                .findings
                .iter()
                .find(|x| matches!(x.severity, Severity::Medium | Severity::Low))
        });

    let (glyph, color, verdict) = if s.critical > 0 {
        (
            theme.symbols.error,
            theme.error,
            format!(
                "{} critical · {} high — fix the top item first.",
                s.critical, s.high
            ),
        )
    } else if s.high > 0 {
        (
            theme.symbols.warn,
            theme.warn,
            format!("{} high-priority issue(s) need attention.", s.high),
        )
    } else if s.medium + s.low > 0 {
        (
            theme.symbols.warn,
            theme.warn,
            format!(
                "Setup is usable; {} warning(s), {} suggestion(s).",
                s.medium, s.low
            ),
        )
    } else {
        (
            theme.symbols.ok,
            theme.ok,
            "All available checks passed — no action required.".to_string(),
        )
    };

    let width = area.width as usize;
    let mut lines: Vec<Line> = Vec::new();

    // 1. Concise overall verdict with consistent semantic color.
    lines.push(Line::from(Span::styled(
        widgets::fit_line(&format!(" {glyph} {verdict}"), width.saturating_sub(1)),
        theme.bold(color),
    )));

    // 2. The single most important problem (full list is right below).
    if let Some(t) = top {
        lines.push(Line::from(vec![
            Span::styled("  Top: ", theme.bold(theme.accent)),
            Span::styled(
                widgets::fit_line(&t.title, width.saturating_sub(8)),
                theme.text_style(),
            ),
        ]));
    }

    // 3. One clear next action.
    let next = if report.findings.is_empty() {
        "Next: open Models to verify tool calling, or Review report.".to_string()
    } else if top.map(|t| !t.fixes.is_empty()).unwrap_or(false) {
        "Next: Enter what/why/fix · f preview safe repair · r report.".to_string()
    } else {
        "Next: Enter for what happened, why it matters and the steps.".to_string()
    };
    lines.push(Line::from(Span::styled(
        widgets::fit_line(&next, width.saturating_sub(1)),
        theme.muted_style(),
    )));

    // Detected integrations at a glance (versions, counts, reachability).
    let ollama = if report.ollama.reachable {
        format!(
            "{} Ollama {} · {} model(s) · {} loaded",
            theme.symbols.ok,
            report.ollama.version.as_deref().unwrap_or("version?"),
            report.ollama.models.len(),
            report.ollama.running.len()
        )
    } else {
        format!("{} Ollama unreachable", theme.symbols.error)
    };
    let opencode = if report.opencode.installed {
        format!(
            "{} OpenCode {} · {} config file(s)",
            theme.symbols.ok,
            report.opencode.version.as_deref().unwrap_or("version?"),
            report.opencode.files.len()
        )
    } else {
        format!("{} OpenCode not detected", theme.symbols.warn)
    };
    let integrations =
        widgets::fit_line(&format!("{ollama}    {opencode}"), width.saturating_sub(1));
    lines.push(Line::from(Span::styled(integrations, theme.muted_style())));

    f.render_widget(Paragraph::new(lines), area);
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
        Line::from(Span::styled(title, theme.muted_style())),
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
    let severity_color = match tone {
        Tone::Bad => app.theme.error,
        Tone::Warn => app.theme.warn,
        Tone::Good => app.theme.ok,
        _ => app.theme.info,
    };
    // 1. Human-readable title first.
    let mut lines: Vec<Line> = vec![
        Line::from(Span::styled(
            finding.title.clone(),
            app.theme.bold(severity_color),
        )),
        Line::from(""),
    ];

    // 2. What happened.
    lines.push(Line::from(Span::styled(
        "What happened",
        app.theme.bold(app.theme.accent),
    )));
    lines.push(Line::from(finding.message.clone()));
    lines.push(Line::from(""));

    // 3. Why it matters.
    lines.push(Line::from(Span::styled(
        "Why it matters",
        app.theme.bold(app.theme.accent),
    )));
    lines.push(Line::from(why_matters(&finding.id)));
    lines.push(Line::from(""));

    // 4. Recommended action.
    lines.push(Line::from(Span::styled(
        "Recommended action",
        app.theme.bold(app.theme.accent),
    )));
    if finding.remediation.is_empty() {
        lines.push(Line::from(
            "Review the details above and re-run the diagnosis after making changes.",
        ));
    }
    for (i, step) in finding.remediation.iter().enumerate() {
        lines.push(Line::from(format!("  {}. {step}", i + 1)));
    }
    if !finding.fixes.is_empty() {
        lines.push(Line::from(Span::styled(
            "  A safe automatic fix is available — open Fixes (f) to preview the diff.",
            app.theme.bold(app.theme.ok),
        )));
    }

    // 5. Severity + diagnostic id + location as secondary metadata.
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(
            "Severity: {}   ·   ID: {}",
            finding.severity.label(),
            finding.id
        ),
        app.theme.muted_style(),
    )));
    if let Some(target) = &finding.target {
        lines.push(Line::from(Span::styled(
            format!("Location: {}  {}", target.file.display(), target.pointer),
            app.theme.muted_style(),
        )));
    }

    let width = area.width.saturating_sub(4);
    let wrapped_lines = widgets::wrap_lines(lines, width as usize);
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
        " Diagnostic report ",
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
    let width = area.width.saturating_sub(4) as usize;
    let wrapped = widgets::wrap_lines(text, width);
    scroll_view(f, area, " About ", wrapped, app.about_scroll, &app.theme);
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

    let rows = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(2),
        Constraint::Min(0),
    ])
    .split(inner);
    // Keep the tail (where typing happens) visible for long paths.
    let input_width = rows[0].width.saturating_sub(2) as usize;
    let h_scroll = app.export_input.chars().count().saturating_sub(input_width);
    let input = Paragraph::new(app.export_input.as_str())
        .style(app.theme.text_style())
        .scroll((0, h_scroll as u16))
        .block(Block::default().borders(Borders::ALL).title(" File path "));
    f.render_widget(input, rows[0]);

    let destination = if app.export_input.trim().is_empty() {
        "Destination: (enter a file name or absolute path)".to_string()
    } else {
        format!("Destination: {}", app.export_input.trim())
    };
    let dest_lines = widgets::wrap_lines(
        vec![Line::from(Span::styled(
            destination,
            app.theme.muted_style(),
        ))],
        rows[1].width as usize,
    );
    f.render_widget(Paragraph::new(dest_lines), rows[1]);

    f.render_widget(
        Paragraph::new("Enter saves a readable .md report. Esc cancels.")
            .style(app.theme.muted_style()),
        rows[2],
    );
}

/// Modal shown when the chosen export path already exists.
fn render_export_confirm_modal(f: &mut Frame, area: Rect, app: &App) {
    let rect = centered_rect(66, 46, area);
    f.render_widget(ratatui::widgets::Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.bold(app.theme.warn))
        .title(Span::styled(
            " Overwrite existing file? ",
            app.theme.title_style(),
        ));
    let inner = block.inner(rect);
    f.render_widget(block, rect);

    let path = app
        .export_pending
        .clone()
        .unwrap_or_else(|| app.export_input.trim().to_string());
    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "A file already exists at:",
            app.theme.text_style(),
        )),
        Line::from(Span::styled(
            widgets::fit_line(&path, inner.width.saturating_sub(2) as usize),
            app.theme.bold(app.theme.warn),
        )),
        Line::from(""),
        Line::from("Overwrite it with the new Markdown report?"),
        Line::from(""),
        Line::from(Span::styled(
            "  [y / Enter] Overwrite     [n / Esc] Cancel",
            app.theme.bold(app.theme.ok),
        )),
    ];
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}
