//! Secondary screens: model inspection/testing, OpenCode config viewer and
//! the repair workflow (list → preview → confirm → result).

use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use super::app::{App, Job};
use super::widgets::{centered_rect, scroll_view};

// ---------------------------------------------------------------------------
// Ollama models + runtime
// ---------------------------------------------------------------------------

pub fn render_models(f: &mut Frame, area: Rect, app: &App) {
    let Some(report) = &app.report else {
        super::widgets::render_message(
            f,
            area,
            &app.theme,
            "Ollama models",
            "Run a diagnosis first.",
        );
        return;
    };
    let models = &report.ollama.models;

    // Build the selected model's detail lines (wrapped after layout, since the
    // detail pane width depends on the chosen responsive arrangement).
    let mut detail_lines: Vec<Line> = Vec::new();
    if let Some(m) = models.get(app.model_index) {
        let running = report.ollama.running.iter().find(|r| r.name == m.name);
        detail_lines.push(Line::from(format!(
            "Size: {} · Quant: {} · Family: {}",
            m.size_bytes
                .map(agentfit_core::env_detect::format_bytes)
                .unwrap_or_else(|| "?".into()),
            m.quantization.as_deref().unwrap_or("?"),
            m.family.as_deref().unwrap_or("?")
        )));
        detail_lines.push(Line::from(format!(
            "Native context: {} · Modelfile num_ctx: {}",
            m.native_context
                .map(|n| n.to_string())
                .unwrap_or_else(|| "unknown".into()),
            m.modelfile_num_ctx
                .map(|n| n.to_string())
                .unwrap_or_else(|| "not set".into())
        )));
        if let Some(r) = running {
            detail_lines.push(Line::from(format!(
                "Loaded: context {} · VRAM {} · expires {}",
                r.allocated_context
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "unknown".into()),
                r.size_vram_bytes
                    .map(agentfit_core::env_detect::format_bytes)
                    .unwrap_or_else(|| "unknown".into()),
                r.expires_at.as_deref().unwrap_or("?")
            )));
        }
        if let Some(ctx) = &m.context {
            detail_lines.push(Line::from(""));
            detail_lines.push(Line::from(Span::styled(
                "Context advice",
                app.theme.bold(app.theme.accent),
            )));
            detail_lines.push(Line::from(Span::styled(
                ctx.increase_reasons.join(" "),
                app.theme.text_style(),
            )));
        }
    }

    // Wide terminals: master list (left) + runtime detail (right).
    // Narrow terminals: list on top, compact detail strip below.
    let wide = area.width >= 92;
    let (list_area, detail_area): (Rect, Rect) = if wide {
        let cols = Layout::horizontal([Constraint::Length(48), Constraint::Min(24)]).split(area);
        (cols[0], cols[1])
    } else {
        let wrap_width = area.width.saturating_sub(4) as usize;
        let wrapped = super::widgets::wrap_lines(detail_lines.clone(), wrap_width);
        let detail_height = (wrapped.len() as u16 + 2).clamp(5, 12);
        let rows =
            Layout::vertical([Constraint::Min(6), Constraint::Length(detail_height)]).split(area);
        (rows[0], rows[1])
    };

    let list_block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(
            format!(" Ollama models ({}) ", models.len()),
            app.theme.title_style(),
        ));
    let list_inner = list_block.inner(list_area);
    f.render_widget(list_block, list_area);

    if models.is_empty() {
        f.render_widget(
            Paragraph::new(if report.ollama.reachable {
                "No models installed. Pull one with `ollama pull <model>`."
            } else {
                "Ollama is unreachable; start it with `ollama serve` and re-run diagnosis."
            })
            .wrap(Wrap { trim: false })
            .style(app.theme.styled(app.theme.warn)),
            list_inner,
        );
    } else {
        let row_width = list_inner.width.saturating_sub(2) as usize;
        let items: Vec<ListItem> = models
            .iter()
            .map(|m| {
                let running = report.ollama.running.iter().find(|r| r.name == m.name);
                let run_ctx = running
                    .and_then(|r| r.allocated_context)
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "not loaded".into());
                let native = m
                    .native_context
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".into());
                let meta = format!(
                    "{} · native {} · running {} · {}",
                    m.parameter_size.as_deref().unwrap_or("?"),
                    native,
                    run_ctx,
                    m.capabilities.join(", ")
                );
                let mut rows: Vec<Line> = super::widgets::wrap_words(&m.name, row_width)
                    .into_iter()
                    .map(|s| {
                        Line::from(Span::styled(
                            format!(" {s}"),
                            app.theme.bold(app.theme.text),
                        ))
                    })
                    .collect();
                for seg in super::widgets::wrap_words(&meta, row_width.saturating_sub(2)) {
                    rows.push(Line::from(Span::styled(
                        format!("   {seg}"),
                        app.theme.muted_style(),
                    )));
                }
                rows.push(Line::from(""));
                ListItem::new(rows)
            })
            .collect();
        let list = List::new(items)
            .highlight_style(app.theme.selection())
            .highlight_symbol(app.theme.symbols.selected);
        let mut state = ListState::default();
        state.select(Some(app.model_index.min(models.len() - 1)));
        f.render_stateful_widget(list, list_inner, &mut state);
    }

    // Runtime detail pane.
    let detail_block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(" Runtime detail ", app.theme.title_style()));
    let detail_inner = detail_block.inner(detail_area);
    f.render_widget(detail_block, detail_area);
    let detail_wrap_width = detail_inner.width.saturating_sub(1) as usize;
    let detail_wrapped = super::widgets::wrap_lines(detail_lines, detail_wrap_width);
    f.render_widget(
        Paragraph::new(detail_wrapped).wrap(Wrap { trim: false }),
        detail_inner,
    );
}

// ---------------------------------------------------------------------------
// Test model picker
// ---------------------------------------------------------------------------

pub fn render_test_picker(f: &mut Frame, area: Rect, app: &App) {
    let Some(report) = &app.report else {
        super::widgets::render_message(f, area, &app.theme, "Test model", "Run a diagnosis first.");
        return;
    };
    let models = &report.ollama.models;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(
            " Select a model for the harmless tool-call probe ",
            app.theme.title_style(),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if models.is_empty() {
        f.render_widget(
            Paragraph::new("No installed Ollama models found. Start Ollama and run diagnosis.")
                .style(app.theme.styled(app.theme.warn)),
            inner,
        );
        return;
    }
    let row_width = inner.width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = models
        .iter()
        .map(|m| {
            let ctx = format!(
                "native ctx {}",
                m.native_context
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".into())
            );
            let mut rows: Vec<Line> = super::widgets::wrap_words(&m.name, row_width)
                .into_iter()
                .map(|s| {
                    Line::from(Span::styled(
                        format!(" {s}"),
                        app.theme.bold(app.theme.text),
                    ))
                })
                .collect();
            rows.push(Line::from(Span::styled(
                format!("   {ctx}"),
                app.theme.muted_style(),
            )));
            ListItem::new(rows)
        })
        .collect();
    let list = List::new(items)
        .highlight_style(app.theme.selection())
        .highlight_symbol(app.theme.symbols.selected);
    let mut state = ListState::default();
    state.select(Some(app.model_index.min(models.len() - 1)));
    f.render_stateful_widget(list, inner, &mut state);
}

// ---------------------------------------------------------------------------
// Test running
// ---------------------------------------------------------------------------

pub fn render_test_running(f: &mut Frame, area: Rect, app: &App) {
    let text = vec![
        Line::from(""),
        Line::from(""),
        Line::from(Span::styled(
            format!("{}  Running tool-call probe…", app.spinner_frame()),
            app.theme.bold(app.theme.warn),
        )),
        Line::from(""),
        Line::from(format!(
            "Model: {}",
            app.test_model.as_deref().unwrap_or("?")
        )),
        Line::from(Span::styled(
            "Sending a harmless synthetic function to Ollama /api/chat.",
            app.theme.muted_style(),
        )),
        Line::from(Span::styled(
            "The model may need to load; this can take a while on CPU.",
            app.theme.muted_style(),
        )),
    ];
    let paragraph = Paragraph::new(text).wrap(Wrap { trim: false }).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(app.theme.styled(app.theme.border))
            .title(Span::styled(" Tool test ", app.theme.title_style())),
    );
    f.render_widget(paragraph, area);
}

// ---------------------------------------------------------------------------
// Test result
// ---------------------------------------------------------------------------

pub fn render_test_result(f: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();

    if let Some(err) = &app.test_error {
        lines.push(Line::from(Span::styled(
            "Test could not run",
            app.theme.bold(app.theme.error),
        )));
        lines.push(Line::from(err.clone()));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Check that Ollama is reachable and the model exists, then retry.",
            app.theme.muted_style(),
        )));
    } else if let Some(t) = &app.test {
        let verdict = t.verdict();
        let (headline, color) = match verdict {
            agentfit_core::ProbeOutcome::Pass => ("PASS — valid native tool call", app.theme.ok),
            agentfit_core::ProbeOutcome::Inconclusive => (
                "INCONCLUSIVE — generation truncated; capability not proven or disproven",
                app.theme.warn,
            ),
            agentfit_core::ProbeOutcome::Fail => {
                ("FAIL — no valid native tool call", app.theme.error)
            }
        };
        lines.push(Line::from(Span::styled(headline, app.theme.bold(color))));
        lines.push(Line::from(format!(
            "Model: {} · {} ms · done_reason: {}",
            t.model,
            t.duration_ms,
            t.done_reason.as_deref().unwrap_or("?")
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "Probe config: max_tokens={} · think={}",
                t.max_tokens, t.think_mode
            ),
            app.theme.muted_style(),
        )));
        lines.push(Line::from(format!(
            "native tool_calls: {} (count {}) · name match: {} · valid JSON args: {} · required args: {}",
            t.tool_call_produced,
            t.native_tool_call_count,
            t.name_matches,
            t.arguments_valid_json,
            t.required_arguments_present
        )));
        lines.push(Line::from(""));

        if let Some(cc) = &t.content_encoded_call {
            lines.push(Line::from(Span::styled(
                "Tool call found inside ordinary content",
                app.theme.bold(app.theme.warn),
            )));
            lines.push(Line::from(format!(
                "Format: {} · name: {} · args valid: {}",
                cc.format,
                cc.name.as_deref().unwrap_or("?"),
                cc.arguments_valid_json
            )));
            lines.push(Line::from(cc.explanation.clone()));
            lines.push(Line::from(""));
        }

        let kind =
            t.error_kind
                .as_deref()
                .unwrap_or(if t.ok { "native_success" } else { "unknown" });
        // Infrastructure failures must not be labelled as model incompatibility.
        let infrastructure = matches!(
            kind,
            "connect" | "timeout" | "http_status" | "api_error" | "decode"
        );
        let classification = match kind {
            "tool_call_in_content" => {
                "The model understood the tool but serialized the call as ordinary content instead of the native tool_calls channel."
            }
            "model_declined" => "The model declined the tool and answered with prose.",
            "empty_response" => "The model returned an empty message with no tool call.",
            "truncated" => {
                "Generation stopped at the token limit before a complete valid call was produced."
            }
            "multiple_tool_calls" => {
                "The model returned multiple native calls; the probe requires exactly one."
            }
            "bad_arguments" => {
                "The call was present but its arguments were malformed JSON or missed required fields."
            }
            "missing_required_arguments" => {
                "The native call used the right function but omitted one or more required arguments."
            }
            "wrong_function_name" => {
                "The model called a different function than the probe requested."
            }
            "timeout" => "The request timed out; the model may still be loading on CPU.",
            "connect" => "Could not connect to Ollama at the configured address.",
            "http_status" | "api_error" => "The Ollama server returned an error response.",
            "decode" => "The Ollama response could not be decoded.",
            "native_success" => "The model produced the expected native tool call.",
            _ => "No valid native tool call was produced.",
        };
        lines.push(Line::from(Span::styled(
            "What this means",
            app.theme.bold(app.theme.accent),
        )));
        lines.push(Line::from(classification));
        lines.push(Line::from(""));

        // Exact category + safe server/transport detail as secondary metadata.
        lines.push(Line::from(Span::styled(
            format!("Category: {kind}"),
            app.theme.muted_style(),
        )));
        if infrastructure {
            lines.push(Line::from(Span::styled(
                "This is a connectivity/server issue, not evidence of model incompatibility.",
                app.theme.bold(app.theme.warn),
            )));
        }
        if verdict == agentfit_core::ProbeOutcome::Inconclusive {
            lines.push(Line::from(Span::styled(
                "Truncation is INCONCLUSIVE: it does not prove the model cannot call tools. \
                 Re-run the CLI with a larger --max-tokens (e.g. 1024) and --think off.",
                app.theme.bold(app.theme.warn),
            )));
        }
        if let Some(message) = &t.error_message {
            if !message.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("Detail: {message}"),
                    app.theme.muted_style(),
                )));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Scope: direct Ollama /api/chat only. A pass does NOT guarantee OpenCode end-to-end compatibility.",
            app.theme.muted_style(),
        )));
    } else {
        lines.push(Line::from("No test result yet."));
    }

    let width = area.width.saturating_sub(4) as usize;
    let wrapped = super::widgets::wrap_lines(lines, width);
    scroll_view(
        f,
        area,
        " Tool-call result ",
        wrapped,
        app.test_scroll,
        &app.theme,
    );
}

// ---------------------------------------------------------------------------
// OpenCode config inspector
// ---------------------------------------------------------------------------

pub fn render_opencode(f: &mut Frame, area: Rect, app: &App) {
    let Some(report) = &app.report else {
        super::widgets::render_message(f, area, &app.theme, "OpenCode", "Run a diagnosis first.");
        return;
    };
    let oc = &report.opencode;
    let mut lines: Vec<Line> = Vec::new();

    lines.push(Line::from(Span::styled(
        format!(
            "OpenCode {} · config confidence: {}",
            oc.version.as_deref().unwrap_or("(version unknown)"),
            oc.confidence.as_str()
        ),
        app.theme.bold(app.theme.title),
    )));
    lines.push(Line::from(format!(
        "Config directory: {}",
        oc.config_dir.display()
    )));
    if let Some(bin) = &oc.binary_path {
        lines.push(Line::from(format!("Binary: {}", bin.display())));
    }
    lines.push(Line::from(""));

    lines.push(Line::from(Span::styled(
        "Configuration files (merge order low → high)",
        app.theme.bold(app.theme.accent),
    )));
    for file in &oc.files {
        let mark = if file.parsed { "ok" } else { "ERROR" };
        lines.push(Line::from(format!(
            "  [{}] ({}) {} — {}",
            file.layer.as_str(),
            mark,
            file.path.display(),
            file.format
        )));
        if let Some(err) = &file.error {
            lines.push(Line::from(Span::styled(
                format!(
                    "      line {} col {}: {}",
                    err.line, err.column, err.message
                ),
                app.theme.bold(app.theme.error),
            )));
        }
    }
    lines.push(Line::from(""));

    if let Some(model) = &oc.effective.default_model {
        lines.push(Line::from(format!("Default model: {}", model.raw)));
    }
    let c = &oc.effective.compaction;
    lines.push(Line::from(format!(
        "Compaction: auto={} keep={} buffer={}",
        c.auto
            .map(|v| v.to_string())
            .unwrap_or_else(|| "default".into()),
        c.keep_tokens
            .map(|n| n.to_string())
            .unwrap_or_else(|| "default".into()),
        c.buffer_raw.clone().unwrap_or_else(|| "default".into())
    )));
    lines.push(Line::from(""));

    for p in &oc.effective.providers {
        lines.push(Line::from(Span::styled(
            format!("Provider {} [{:?}/{:?}]", p.id, p.generation, p.runtime),
            app.theme.bold(app.theme.accent),
        )));
        if let Some(url) = &p.base_url {
            lines.push(Line::from(format!(
                "  endpoint: {url} ({})",
                p.base_url_resolution
            )));
        }
        for m in &p.models {
            lines.push(Line::from(format!(
                "  {} → {}  ctx={} in={} out={} tools={}",
                m.key,
                m.model_id.as_deref().unwrap_or(&m.key),
                m.context_limit
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".into()),
                m.input_limit
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".into()),
                m.output_limit
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".into()),
                m.tools_declared
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into())
            )));
        }
    }

    if !oc.limitations.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Limitations",
            app.theme.bold(app.theme.warn),
        )));
        for l in &oc.limitations {
            lines.push(Line::from(format!("  - {l}")));
        }
    }

    let width = area.width.saturating_sub(4) as usize;
    let wrapped = super::widgets::wrap_lines(lines, width);
    scroll_view(
        f,
        area,
        " OpenCode configuration ",
        wrapped,
        app.opencode_scroll,
        &app.theme,
    );
}

// ---------------------------------------------------------------------------
// Fixes list
// ---------------------------------------------------------------------------

pub fn render_fixes(f: &mut Frame, area: Rect, app: &App) {
    if app.fix_items.is_empty() {
        super::widgets::render_message(
            f,
            area,
            &app.theme,
            "Recommended fixes",
            "No automatic numeric fixes are available.\n\nThe findings list contains manual remediation steps.\nRun a diagnosis with a reachable Ollama to enable evidence-based fixes.",
        );
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(
            format!(
                " Safe repair recommendations ({}) · Enter preview ",
                app.fix_items.len()
            ),
            app.theme.title_style(),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let wrap_width = inner.width.saturating_sub(2) as usize;
    let items: Vec<ListItem> = app
        .fix_items
        .iter()
        .map(|item| {
            let old = item
                .change
                .old_value
                .map(|n| n.to_string())
                .unwrap_or_else(|| "<unset>".into());
            // Header: rule id + JSON pointer (short identifiers).
            let mut rows: Vec<Line> = vec![Line::from(vec![
                Span::styled(
                    format!(" {} ", item.change.rule_id),
                    app.theme.bold(app.theme.ok),
                ),
                Span::styled(item.change.pointer.clone(), app.theme.text_style()),
            ])];
            // Detail line carries the full file path; wrap so it never hides.
            let detail = format!(
                "   {} → {}  ({})  in {}",
                old,
                item.change.new_value,
                item.change.basis,
                item.file.display()
            );
            for seg in super::widgets::wrap_words(&detail, wrap_width) {
                rows.push(Line::from(Span::styled(seg, app.theme.muted_style())));
            }
            rows.push(Line::from(""));
            ListItem::new(rows)
        })
        .collect();
    let list = List::new(items)
        .highlight_style(app.theme.selection())
        .highlight_symbol(app.theme.symbols.selected);
    let mut state = ListState::default();
    state.select(Some(app.selected_fix.min(app.fix_items.len() - 1)));
    f.render_stateful_widget(list, inner, &mut state);
}

// ---------------------------------------------------------------------------
// Fix preview (diff)
// ---------------------------------------------------------------------------

pub fn render_fix_preview(f: &mut Frame, area: Rect, app: &App) {
    let Some(item) = app.fix_items.get(app.selected_fix) else {
        super::widgets::render_message(
            f,
            area,
            &app.theme,
            "Fix preview",
            "Select a recommendation.",
        );
        return;
    };
    let Some(plan) = &app.fix_plan else {
        super::widgets::render_message(f, area, &app.theme, "Fix preview", "No fix plan.");
        return;
    };
    let Some(file_plan) = plan.files.iter().find(|fp| fp.file == item.file) else {
        super::widgets::render_message(f, area, &app.theme, "Fix preview", "Plan file missing.");
        return;
    };

    // Metadata is wrapped to the panel width; diff lines stay unwrapped so
    // horizontal scrolling preserves exact alignment.
    let width = area.width.saturating_sub(2) as usize;
    let mut meta: Vec<Line> = Vec::new();
    meta.push(Line::from(Span::styled(
        format!("{} — {}", item.change.rule_id, item.change.pointer),
        app.theme.bold(app.theme.title),
    )));
    meta.push(Line::from(format!(
        "{}: {} → {} (basis: {})",
        item.change.field,
        item.change
            .old_value
            .map(|n| n.to_string())
            .unwrap_or_else(|| "<unset>".into()),
        item.change.new_value,
        item.change.basis
    )));
    if let Some(caveat) = &item.change.caveat {
        meta.push(Line::from(Span::styled(
            format!("Note: {caveat}"),
            app.theme.bold(app.theme.warn),
        )));
    }
    meta.push(Line::from(format!("File: {}", file_plan.file.display())));
    meta.push(Line::from(""));
    meta.push(Line::from(Span::styled(
        "Exact diff (all changes for this file apply together; ←/→ scroll):",
        app.theme.bold(app.theme.accent),
    )));

    let mut lines: Vec<Line> = Vec::new();
    for line in meta {
        let text = line.to_string();
        for segment in super::widgets::wrap_words(&text, width.saturating_sub(2)) {
            lines.push(Line::from(segment));
        }
    }
    for diff_line in file_plan.diff.lines() {
        let style = if diff_line.starts_with('+') {
            app.theme.bold(app.theme.ok)
        } else if diff_line.starts_with('-') {
            app.theme.bold(app.theme.error)
        } else if diff_line.starts_with("@@") {
            app.theme.bold(app.theme.info)
        } else {
            app.theme.muted_style()
        };
        lines.push(Line::from(Span::styled(diff_line.to_string(), style)));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Press 'a' to review and apply all safe changes with an automatic timestamped backup.",
        app.theme.bold(app.theme.ok),
    )));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.styled(app.theme.border))
        .title(Span::styled(" Fix preview ", app.theme.title_style()));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let max_v = lines.len().saturating_sub(inner.height as usize);
    let max_h = lines
        .iter()
        .map(|l| l.width())
        .max()
        .unwrap_or(0)
        .saturating_sub(inner.width as usize);
    let v = app.fix_scroll.min(max_v) as u16;
    let h = app.fix_h_scroll.min(max_h) as u16;
    let paragraph = Paragraph::new(lines).scroll((v, h));
    f.render_widget(paragraph, inner);
}

// ---------------------------------------------------------------------------
// Confirm modal
// ---------------------------------------------------------------------------

pub fn render_confirm_modal(f: &mut Frame, area: Rect, app: &App) {
    let count = app.fix_items.len();
    let rect = centered_rect(64, 40, area);
    f.render_widget(ratatui::widgets::Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.bold(app.theme.warn))
        .title(Span::styled(" Confirm repair ", app.theme.title_style()));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let text = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("Apply {count} safe configuration change(s)?"),
            app.theme.bold(app.theme.text),
        )),
        Line::from(""),
        Line::from("A timestamped backup is created first. The result is"),
        Line::from("validated and automatically rolled back on failure."),
        Line::from(""),
        Line::from(Span::styled(
            "  [y / Enter] Apply     [n / Esc] Cancel",
            app.theme.bold(app.theme.ok),
        )),
    ];
    f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
}

// ---------------------------------------------------------------------------
// Apply result
// ---------------------------------------------------------------------------

pub fn render_apply_result(f: &mut Frame, area: Rect, app: &App) {
    if app.job == Job::Apply {
        let text = vec![
            Line::from(""),
            Line::from(Span::styled(
                format!("{}  Applying fixes safely…", app.spinner_frame()),
                app.theme.bold(app.theme.warn),
            )),
            Line::from("Creating backup, writing and validating."),
        ];
        f.render_widget(
            Paragraph::new(text).wrap(Wrap { trim: false }).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(Span::styled(" Repair ", app.theme.title_style())),
            ),
            area,
        );
        return;
    }

    let mut lines: Vec<Line> = Vec::new();
    if let Some(err) = &app.apply_error {
        lines.push(Line::from(Span::styled(
            "Apply failed",
            app.theme.bold(app.theme.error),
        )));
        lines.push(Line::from(err.clone()));
    } else if let Some(result) = &app.apply_result {
        if result.applied.is_empty() && result.errors.is_empty() {
            lines.push(Line::from("No changes were applied."));
        }
        for applied in &result.applied {
            lines.push(Line::from(Span::styled(
                format!(
                    "Updated {} ({} change(s))",
                    applied.file.display(),
                    applied.changes
                ),
                app.theme.bold(app.theme.ok),
            )));
            lines.push(Line::from(format!(
                "  backup: {}",
                applied.backup.display()
            )));
            lines.push(Line::from(Span::styled(
                format!("  rollback: {}", applied.rollback),
                app.theme.muted_style(),
            )));
        }
        for err in &result.errors {
            lines.push(Line::from(Span::styled(
                format!("ERROR: {err}"),
                app.theme.bold(app.theme.error),
            )));
        }
        if !result.errors.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(
                "Some files failed; successful files above retain backups.",
            ));
        }
    } else {
        lines.push(Line::from("No apply result."));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Press Enter or Esc to return. Re-run diagnosis to refresh values.",
        app.theme.muted_style(),
    )));

    let width = area.width.saturating_sub(4) as usize;
    let wrapped = super::widgets::wrap_lines(lines, width);
    scroll_view(f, area, " Repair result ", wrapped, 0, &app.theme);
}
