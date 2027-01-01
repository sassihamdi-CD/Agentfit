//! Reusable terminal chrome and rendering helpers.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use super::app::{App, Screen};
use super::report::{PBlock, Tone};
use super::theme::Theme;

/// Fit `text` on a single line, truncating with an ellipsis when too long.
/// The full text remains available in the detail/report views.
pub fn fit_line(text: &str, width: usize) -> String {
    let width = width.max(4);
    let count = text.chars().count();
    if count <= width {
        return text.to_string();
    }
    let keep = width.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

/// Word-wrap `text` to at most `width` columns (ASCII-safe, counts chars).
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let width = width.max(12);
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if line.is_empty() {
                line.push_str(word);
            } else if line.chars().count() + 1 + word.chars().count() > width {
                out.push(std::mem::take(&mut line));
                line.push_str(word);
            } else {
                line.push(' ');
                line.push_str(word);
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn tone_style(theme: &Theme, tone: Tone) -> Style {
    match tone {
        Tone::Normal => theme.text_style(),
        Tone::Muted => theme.muted_style(),
        Tone::Good => theme.bold(theme.ok),
        Tone::Warn => theme.bold(theme.warn),
        Tone::Bad => theme.bold(theme.error),
        Tone::Info => theme.styled(theme.info),
    }
}

/// Convert the plain report blocks into wrapped Ratatui lines for a width.
pub fn plain_lines(blocks: &[PBlock], theme: &Theme, width: u16) -> Vec<Line<'static>> {
    let wrap_width = width.saturating_sub(2) as usize;
    let mut lines: Vec<Line<'static>> = Vec::new();
    for block in blocks {
        match block {
            PBlock::Title(t) => {
                lines.push(Line::from(Span::styled(t.clone(), theme.bold(theme.title))));
                lines.push(Line::from(""));
            }
            PBlock::H2(t) => {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    t.clone(),
                    theme.bold(theme.accent),
                )));
                lines.push(Line::from(Span::styled(
                    "─".repeat(t.chars().count().min(wrap_width)),
                    theme.styled(theme.border),
                )));
            }
            PBlock::H3(t) => {
                lines.push(Line::from(Span::styled(t.clone(), theme.bold(theme.text))));
            }
            PBlock::Blank => lines.push(Line::from("")),
            PBlock::Line(pl) => {
                let indent = "  ".repeat(pl.indent as usize);
                let content_width = wrap_width.saturating_sub(indent.len()).max(12);
                let wrapped = wrap_words(&pl.text, content_width);
                for segment in &wrapped {
                    lines.push(Line::from(Span::styled(
                        format!("{indent}{segment}"),
                        tone_style(theme, pl.tone),
                    )));
                }
            }
        }
    }
    lines
}

/// Wrap already-styled lines while preserving each line's base style and any
/// leading indentation. Used by detail views so semantic colors survive wrap.
pub fn wrap_lines(lines: Vec<Line<'static>>, width: usize) -> Vec<Line<'static>> {
    let wrap_width = width.max(12);
    let mut out: Vec<Line<'static>> = Vec::new();
    for line in lines {
        let style = line.spans.first().map(|s| s.style).unwrap_or_default();
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        if text.is_empty() {
            out.push(Line::from(""));
            continue;
        }
        let indent_len = text.chars().take_while(|c| *c == ' ').count();
        let indent: String = text.chars().take(indent_len).collect();
        let content = text.trim_start_matches(' ');
        let content_width = wrap_width.saturating_sub(indent_len).max(12);
        for segment in wrap_words(content, content_width) {
            out.push(Line::from(Span::styled(
                format!("{indent}{segment}"),
                style,
            )));
        }
    }
    out
}

/// Render a titled, bordered, vertically scrollable list of lines.
pub fn scroll_view(
    f: &mut Frame,
    area: Rect,
    title: &str,
    lines: Vec<Line<'static>>,
    scroll: usize,
    theme: &Theme,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.styled(theme.border))
        .title(Span::styled(format!(" {title} "), theme.bold(theme.title)));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let max_scroll = lines.len().saturating_sub(inner.height as usize);
    let offset = scroll.min(max_scroll) as u16;
    let paragraph = Paragraph::new(lines).scroll((offset, 0));
    f.render_widget(paragraph, inner);
}

/// Compose a left brand cluster and a right status cluster on one row.
fn brand_line(width: u16, left: Vec<Span<'static>>, right: Vec<Span<'static>>) -> Line<'static> {
    let left_width: usize = left.iter().map(|s| s.content.chars().count()).sum();
    let right_width: usize = right.iter().map(|s| s.content.chars().count()).sum();
    let gap = (width as usize)
        .saturating_sub(left_width + right_width + 2)
        .max(1);
    let mut spans = vec![Span::raw(" ")];
    spans.extend(left);
    spans.push(Span::raw(" ".repeat(gap)));
    spans.extend(right);
    Line::from(spans)
}

/// Consistent branded header: prominent wordmark, tagline, privacy badge.
pub fn render_header(f: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let cols = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);

    let wordmark = Span::styled("A G E N T F I T", theme.wordmark());
    let local = Span::styled(
        format!("{} LOCAL-ONLY", theme.symbols.ok),
        theme.bold(theme.ok),
    );
    let version = Span::styled(
        format!("  v{} ", env!("CARGO_PKG_VERSION")),
        theme.muted_style(),
    );
    f.render_widget(
        Paragraph::new(brand_line(
            cols[0].width,
            vec![wordmark],
            vec![local, version],
        )),
        cols[0],
    );

    let tagline = Line::from(Span::styled(
        "  LOCAL AI CODING ENVIRONMENT DOCTOR",
        theme.muted_style(),
    ));
    f.render_widget(Paragraph::new(tagline), cols[1]);

    let rule = "─".repeat(cols[2].width as usize);
    f.render_widget(
        Paragraph::new(Line::from(Span::styled(rule, theme.styled(theme.border)))),
        cols[2],
    );
}

/// Footer key hints, truncated to fit narrow terminals.
pub fn render_footer(f: &mut Frame, area: Rect, app: &App) {
    let hints = hints_for(app.screen);
    let mut text = String::from(" ");
    for (key, action) in hints {
        text.push_str(key);
        text.push(' ');
        text.push_str(action);
        text.push_str("   ");
    }
    let max = area.width as usize;
    if text.chars().count() > max {
        let mut truncated: String = text.chars().take(max.saturating_sub(1)).collect();
        truncated.push('…');
        text = truncated;
    }
    let style = app.theme.muted_style();
    f.render_widget(Paragraph::new(Line::from(Span::styled(text, style))), area);
}

/// Context-sensitive footer hints.
pub fn hints_for(screen: Screen) -> Vec<(&'static str, &'static str)> {
    match screen {
        Screen::Welcome => vec![
            ("auto", "read-only check starting"),
            ("Enter", "watch progress"),
            ("Esc", "skip to menu"),
        ],
        Screen::Menu => vec![("↑↓/jk", "move"), ("Enter", "select"), ("q", "quit")],
        Screen::Progress => vec![("Esc", "background · back")],
        Screen::Dashboard => vec![
            ("↑↓", "findings"),
            ("Enter", "details"),
            ("r", "report"),
            ("f", "fixes"),
            ("m", "models"),
            ("t", "test"),
            ("o", "opencode"),
            ("Esc", "menu"),
        ],
        Screen::FindingDetail => vec![("↑↓/PgUp/PgDn", "scroll"), ("Esc", "back")],
        Screen::Report => vec![
            ("↑↓/PgUp/PgDn", "scroll"),
            ("e", "export .md"),
            ("Esc", "back"),
        ],
        Screen::ExportPrompt => vec![("Enter", "save"), ("Esc", "cancel")],
        Screen::ExportConfirm => vec![("y/Enter", "overwrite"), ("n/Esc", "cancel")],
        Screen::Models => vec![("↑↓", "select"), ("Enter/t", "test model"), ("Esc", "back")],
        Screen::TestPicker => vec![("↑↓", "select"), ("Enter", "run probe"), ("Esc", "back")],
        Screen::TestRunning => vec![("please wait", "probe in progress")],
        Screen::TestResult => vec![("↑↓", "scroll"), ("Esc", "back")],
        Screen::OpenCode => vec![("↑↓/PgUp/PgDn", "scroll"), ("Esc", "back")],
        Screen::Fixes => vec![("↑↓", "select"), ("Enter", "preview"), ("Esc", "back")],
        Screen::FixPreview => vec![
            ("↑↓", "vertical"),
            ("←→/hl", "horizontal"),
            ("a", "apply…"),
            ("Esc", "back"),
        ],
        Screen::ConfirmApply => vec![("y/Enter", "confirm apply"), ("n/Esc", "cancel")],
        Screen::ApplyResult => vec![("Enter/Esc", "back")],
        Screen::About => vec![("↑↓", "scroll"), ("Enter/Esc", "back")],
    }
}

/// Centered rectangle for modals, clamped to the available area.
pub fn centered_rect(percent_width: u16, min_width: u16, r: Rect) -> Rect {
    let max_w = r.width.saturating_sub(2);
    let lower_w = min_width.min(max_w);
    let width = r
        .width
        .saturating_mul(percent_width.min(100))
        .saturating_div(100)
        .clamp(lower_w, max_w);
    // Prefer a 10-row modal, but never exceed a very short terminal.
    let height = if r.height >= 9 {
        10u16.min(r.height.saturating_sub(1))
    } else {
        r.height
    };
    let x = r.x + (r.width.saturating_sub(width)) / 2;
    let y = r.y + (r.height.saturating_sub(height)) / 2;
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// Render a simple bordered paragraph block (used by empty states).
pub fn render_message(f: &mut Frame, area: Rect, theme: &Theme, title: &str, message: &str) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.styled(theme.border))
        .title(Span::styled(format!(" {title} "), theme.bold(theme.title)));
    let paragraph = Paragraph::new(message)
        .wrap(Wrap { trim: false })
        .style(theme.styled(theme.text))
        .block(block);
    f.render_widget(paragraph, area);
}
