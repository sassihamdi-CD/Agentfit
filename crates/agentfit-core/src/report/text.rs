//! Plain-text report rendering for terminals and example output files.

use crate::diagnose::evidence::{find_installed, find_running, sent_model_name};
use crate::env_detect::format_bytes;
use crate::fix::{ApplyReport, FixPlan};
use crate::model::{DoctorReport, Finding, Severity};
use crate::ollama::types::ToolTestReport;

const RULE: &str = "────────────────────────────────────────────────────────────────────────";

/// Word-wrap `text` to `width` columns. The first output line uses
/// `first_indent`; every continuation line uses `cont_indent`.
fn wrap(text: &str, width: usize, first_indent: &str, cont_indent: &str) -> String {
    let indent_width = first_indent.len().max(cont_indent.len());
    let content_width = width.saturating_sub(indent_width).max(20);

    let mut content_lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.len() + 1 + word.len() > content_width {
            content_lines.push(std::mem::take(&mut current));
            current.push_str(word);
        } else {
            current.push(' ');
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        content_lines.push(current);
    }

    let mut out = String::new();
    for (i, line) in content_lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(if i == 0 { first_indent } else { cont_indent });
        out.push_str(line);
    }
    out
}

fn opt_u64(value: Option<u64>) -> String {
    value
        .map(|v| v.to_string())
        .unwrap_or_else(|| "—".to_string())
}

/// Render the full doctor report as text.
pub fn render_doctor_text(report: &DoctorReport) -> String {
    let mut o = String::new();

    o.push_str(&format!(
        "AgentFit v{} — local agent configuration doctor\n",
        report.agentfit_version
    ));
    o.push_str(&format!("Generated: {}\n", report.generated_at));
    o.push_str(RULE);
    o.push('\n');

    render_environment(&mut o, report);
    render_opencode(&mut o, report);
    render_context_table(&mut o, report);
    render_ollama(&mut o, report);
    if let Some(test) = &report.tool_test {
        render_tool_test(&mut o, test);
    }
    render_findings(&mut o, &report.findings);
    render_notices(&mut o, &report.notices);
    render_summary(&mut o, report);

    o
}

fn section(o: &mut String, title: &str) {
    o.push('\n');
    o.push_str(&format!("== {title} ==\n"));
}

fn render_environment(o: &mut String, r: &DoctorReport) {
    section(o, "Environment");
    let e = &r.environment;
    let os_version = e.os_version.as_deref().unwrap_or("unknown version");
    o.push_str(&format!("OS:       {} {} ({})\n", e.os, os_version, e.arch));
    o.push_str(&format!(
        "CPU:      {} logical cores{}",
        e.logical_cpu_cores,
        e.physical_cpu_cores
            .map(|p| format!(", {p} physical"))
            .unwrap_or_default()
    ));
    o.push('\n');
    o.push_str(&format!(
        "Memory:   {} total, {} available\n",
        format_bytes(e.total_memory_bytes),
        format_bytes(e.available_memory_bytes)
    ));
}

fn render_opencode(o: &mut String, r: &DoctorReport) {
    section(o, "OpenCode");
    let oc = &r.opencode;
    if oc.installed {
        let version = oc.version.as_deref().unwrap_or("version unknown");
        let bin = oc
            .binary_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "PATH".to_string());
        o.push_str(&format!("Installed: {version} ({bin})\n"));
    } else {
        o.push_str("Installed: not detected\n");
    }
    o.push_str(&format!(
        "Config dir: {} ({})\n",
        oc.config_dir.display(),
        if oc.config_dir_exists {
            "exists"
        } else {
            "missing"
        }
    ));

    if oc.files.is_empty() {
        o.push_str("Config files: none discovered\n");
    } else {
        o.push_str("Config files (merge order, low → high precedence):\n");
        for (i, f) in oc.files.iter().enumerate() {
            let status = if !f.exists {
                "missing"
            } else if f.parsed {
                "parsed"
            } else {
                "PARSE ERROR"
            };
            o.push_str(&format!(
                "  {}. [{}] {} ({}, {}, {} bytes)\n",
                i + 1,
                f.layer.as_str(),
                f.path.display(),
                f.format,
                status,
                f.bytes
            ));
            if let Some(err) = &f.error {
                if err.line > 0 {
                    o.push_str(&format!(
                        "       └─ line {}, col {}: {}\n",
                        err.line, err.column, err.message
                    ));
                } else {
                    o.push_str(&format!("       └─ {}\n", err.message));
                }
            }
        }
    }

    o.push_str(&format!(
        "Effective config confidence: {}\n",
        oc.confidence.as_str()
    ));
    for limitation in &oc.limitations {
        o.push_str(&format!("  • limitation: {limitation}\n"));
    }

    let eff = &oc.effective;
    match &eff.default_model {
        Some(m) => {
            let src = m
                .source
                .as_ref()
                .map(|s| format!(" ({} {})", s.file.display(), s.pointer))
                .unwrap_or_default();
            o.push_str(&format!("Default model: {}{src}\n", m.raw));
        }
        None => o.push_str("Default model: not set\n"),
    }

    let c = &eff.compaction;
    if c.auto.is_some() || c.keep_tokens.is_some() || c.buffer_raw.is_some() {
        o.push_str("Compaction:");
        if let Some(auto) = c.auto {
            o.push_str(&format!(" auto={auto}"));
        }
        if let Some(keep) = c.keep_tokens {
            o.push_str(&format!(" keep.tokens={keep}"));
        }
        if let Some(buf) = &c.buffer_raw {
            o.push_str(&format!(" buffer={buf}"));
        }
        if let Some(frac) = c.buffer_fraction {
            o.push_str(&format!(
                " (~{}% of context)",
                (frac * 100.0).round() as i64
            ));
        }
        o.push('\n');
    }

    if eff.providers.is_empty() {
        o.push_str("Providers: none configured\n");
    } else {
        o.push_str("Providers:\n");
        for p in &eff.providers {
            o.push_str(&format!(
                "  • {} [{:?}/{:?}] {}\n",
                p.id,
                p.generation,
                p.runtime,
                p.base_url.as_deref().unwrap_or("(no baseURL)")
            ));
            for m in &p.models {
                let tools = match m.tools_declared {
                    Some(v) => format!(
                        " tools={v}{}",
                        m.tools_key
                            .as_ref()
                            .map(|k| format!(" via {k}"))
                            .unwrap_or_default()
                    ),
                    None => String::new(),
                };
                o.push_str(&format!(
                    "      - {} → sent '{}': context={} input={} output={}{}\n",
                    m.key,
                    sent_model_name(m),
                    opt_u64(m.context_limit),
                    opt_u64(m.input_limit),
                    opt_u64(m.output_limit),
                    tools
                ));
            }
        }
    }
}

struct CtxRow {
    label: String,
    oc_ctx: String,
    oc_in: String,
    oc_out: String,
    native: String,
    mf: String,
    running: String,
    verdict: String,
}

fn render_context_table(o: &mut String, r: &DoctorReport) {
    section(
        o,
        "Context comparison (native window vs allocated vs OpenCode)",
    );
    let mut rows: Vec<CtxRow> = Vec::new();

    for p in &r.opencode.effective.providers {
        if !p.runtime.talks_to_ollama() {
            continue;
        }
        for m in &p.models {
            let sent = sent_model_name(m);
            let installed = find_installed(&r.ollama, sent);
            let running = find_running(&r.ollama, sent);
            let native = installed.and_then(|i| i.native_context);
            let mf = installed.and_then(|i| i.modelfile_num_ctx);
            let run = running.and_then(|x| x.allocated_context);

            let mut verdict = if !r.ollama.tags_available {
                "Ollama unavailable".to_string()
            } else if installed.is_none() {
                "model not installed".to_string()
            } else {
                "aligned".to_string()
            };
            if m.context_limit.is_none() {
                verdict = "OC context unset".to_string();
            } else if let (Some(oc), Some(run_ctx)) = (m.context_limit, run) {
                if oc > run_ctx {
                    verdict = "OC > running allocation".to_string();
                }
            }
            if let (Some(oc), Some(nat)) = (m.context_limit, native) {
                if oc > nat {
                    verdict = "OC > native window".to_string();
                }
            }

            rows.push(CtxRow {
                label: format!("{}/{}", p.id, m.key),
                oc_ctx: opt_u64(m.context_limit),
                oc_in: opt_u64(m.input_limit),
                oc_out: opt_u64(m.output_limit),
                native: opt_u64(native),
                mf: opt_u64(mf),
                running: run
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "unknown".to_string()),
                verdict,
            });
        }
    }

    if rows.is_empty() {
        o.push_str("  No explicitly configured Ollama provider models to compare.\n");
        o.push_str("  (Built-in Ollama auto-discovery models are listed in the Ollama section.)\n");
        return;
    }

    let headers = [
        "Provider/Model",
        "OC ctx",
        "OC in",
        "OC out",
        "Native",
        "Modelfile",
        "Running",
        "Verdict",
    ];
    let mut data: Vec<[String; 8]> = rows
        .iter()
        .map(|r| {
            [
                r.label.clone(),
                r.oc_ctx.clone(),
                r.oc_in.clone(),
                r.oc_out.clone(),
                r.native.clone(),
                r.mf.clone(),
                r.running.clone(),
                r.verdict.clone(),
            ]
        })
        .collect();

    // Truncate long labels.
    for row in data.iter_mut() {
        if row[0].chars().count() > 42 {
            let truncated: String = row[0].chars().take(41).collect();
            row[0] = format!("{truncated}…");
        }
    }

    let mut widths: [usize; 8] = headers.map(|h| h.len());
    for row in &data {
        for (i, cell) in row.iter().enumerate() {
            widths[i] = widths[i].max(cell.len());
        }
    }

    let print_row = |o: &mut String, cells: &[String; 8]| {
        o.push_str("  ");
        for (i, cell) in cells.iter().enumerate() {
            if i == 7 {
                o.push_str(cell);
            } else {
                o.push_str(&format!("{:<width$}  ", cell, width = widths[i]));
            }
        }
        o.push('\n');
    };

    let header_cells: [String; 8] = headers.map(|h| h.to_string());
    print_row(o, &header_cells);
    o.push_str("  ");
    for (i, w) in widths.iter().enumerate() {
        o.push_str(&"-".repeat(*w));
        if i < widths.len() - 1 {
            o.push_str("  ");
        }
    }
    o.push('\n');
    for row in &data {
        print_row(o, row);
    }
    o.push_str("  Note: Native = model architecture maximum from /api/show; Running = actual\n");
    o.push_str("  allocated num_ctx from /api/ps (when exposed). They are different facts.\n");
}

fn render_ollama(o: &mut String, r: &DoctorReport) {
    section(o, "Ollama");
    let ol = &r.ollama;
    if ol.reachable {
        o.push_str(&format!(
            "Status: reachable{} at {}\n",
            ol.version
                .as_ref()
                .map(|v| format!(" (version {v})"))
                .unwrap_or_default(),
            ol.base_url
        ));
    } else {
        o.push_str(&format!("Status: UNREACHABLE at {}\n", ol.base_url));
        for err in &ol.errors {
            o.push_str(&format!("  error: {err}\n"));
        }
        return;
    }

    o.push_str(&format!("Installed models ({}):\n", ol.models.len()));
    if ol.models.is_empty() {
        o.push_str("  (none)\n");
    }
    for m in &ol.models {
        let details = [
            m.parameter_size.clone(),
            m.quantization.clone(),
            m.family.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let caps = if m.capabilities.is_empty() {
            String::new()
        } else {
            format!(" caps=[{}]", m.capabilities.join(","))
        };
        o.push_str(&format!(
            "  • {}{}  native_ctx={} num_ctx={}\n",
            m.name,
            if details.is_empty() {
                String::new()
            } else {
                format!("  ({details})")
            },
            opt_u64(m.native_context),
            opt_u64(m.modelfile_num_ctx),
        ));
        if !caps.is_empty() {
            o.push_str(&format!("     {}\n", caps.trim_start()));
        }
        if let Some(ctx) = &m.context {
            let running = ctx
                .running_context
                .map(|v| v.to_string())
                .unwrap_or_else(|| "not loaded".to_string());
            let assessment = match ctx.increase_assessment {
                crate::ollama::types::ContextIncreaseAssessment::ProbablySafe => {
                    "heuristic: likely RAM headroom, NOT a guarantee"
                }
                crate::ollama::types::ContextIncreaseAssessment::Uncertain => {
                    "increase safety uncertain (GPU/VRAM or evidence gap)"
                }
                crate::ollama::types::ContextIncreaseAssessment::MemoryConstrained => {
                    "increase likely memory constrained"
                }
                crate::ollama::types::ContextIncreaseAssessment::NotApplicable => {
                    "already at native window"
                }
            };
            o.push_str(&format!(
                "     context: native={} modelfile_num_ctx={} running={} [{}]\n",
                opt_u64(ctx.native_context),
                opt_u64(ctx.modelfile_num_ctx),
                running,
                ctx.allocation_source
            ));
            if let Some(extra) = ctx.extra_kv_bytes_to_native_fp16 {
                o.push_str(&format!(
                    "     KV cache: ~{} B/token fp16 upper bound; extra ~{} to native — {assessment}\n",
                    ctx.kv_bytes_per_token_fp16.unwrap_or(0),
                    format_bytes(extra)
                ));
            }
            o.push_str(&format!("     note: {}\n", ctx.estimate_disclaimer));
        }
        if let Some(err) = &m.show_error {
            o.push_str(&format!("     /api/show error: {err}\n"));
        }
    }

    o.push_str(&format!("Running models ({}):\n", ol.running.len()));
    if ol.running.is_empty() {
        o.push_str("  (none currently loaded)\n");
    }
    for m in &ol.running {
        o.push_str(&format!(
            "  • {}  allocated_ctx={} ({}) vram={}\n",
            m.name,
            m.allocated_context
                .map(|c| c.to_string())
                .unwrap_or_else(|| "unknown".to_string()),
            m.context_source,
            m.size_vram_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "unknown".to_string())
        ));
    }
    if !ol.errors.is_empty() {
        o.push_str("Collection warnings:\n");
        for err in &ol.errors {
            o.push_str(&format!("  ! {err}\n"));
        }
    }
}

fn render_tool_test(o: &mut String, t: &ToolTestReport) {
    section(o, "Tool-calling probe (synthetic, harmless)");
    o.push_str(&format!("Model:    {}\n", t.model));
    o.push_str(&format!("Endpoint: {}\n", t.endpoint));
    o.push_str(&format!(
        "Probe:    max_tokens={} · think={}\n",
        t.max_tokens, t.think_mode
    ));
    let verdict = t.verdict();
    let result_label = match verdict {
        crate::ollama::types::ProbeOutcome::Pass => "PASS (native tool_calls)",
        crate::ollama::types::ProbeOutcome::Inconclusive => "INCONCLUSIVE (generation truncated)",
        crate::ollama::types::ProbeOutcome::Fail => "FAIL",
    };
    o.push_str(&format!("Result:   {result_label}\n"));
    o.push_str(&format!(
        "Native tool_calls: {} (count: {}); name matches: {}; arguments valid JSON: {}; required args present: {}\n",
        t.tool_call_produced,
        t.native_tool_call_count,
        t.name_matches,
        t.arguments_valid_json,
        t.required_arguments_present
    ));
    if let Some(reason) = &t.done_reason {
        o.push_str(&format!("Ollama done_reason: {reason}\n"));
    }
    if let Some(tokens) = t.completion_tokens {
        o.push_str(&format!("Completion tokens: {tokens}\n"));
    }
    if let Some(name) = &t.function_name_actual {
        o.push_str(&format!(
            "Function name returned: {name} (expected {})\n",
            t.function_name_expected
        ));
    }
    if let Some(args) = &t.arguments {
        o.push_str(&format!("Arguments: {args}\n"));
    }
    if !t.missing_arguments.is_empty() {
        o.push_str(&format!(
            "Missing arguments: {}\n",
            t.missing_arguments.join(", ")
        ));
    }

    if let Some(cc) = &t.content_encoded_call {
        o.push_str(&format!(
            "Content-encoded call: DETECTED in message.content (format: {})\n",
            cc.format
        ));
        if let Some(name) = &cc.name {
            o.push_str(&format!("  embedded name: {name}\n"));
        }
        if let Some(args) = &cc.arguments {
            o.push_str(&format!("  embedded arguments: {args}\n"));
        }
        o.push_str(&format!("  {}\n", cc.explanation));
    } else if let Some(content) = &t.message_content {
        let single: String = content.chars().take(300).collect();
        if !single.trim().is_empty() {
            o.push_str(&format!("Assistant content: {single:?}\n"));
        }
    }

    if t.timed_out {
        o.push_str("Timed out.\n");
    }
    if let Some(kind) = &t.error_kind {
        o.push_str(&format!("Classification: {kind}\n"));
    }
    if let Some(err) = &t.error_message {
        o.push_str(&wrap(err, 96, "  ", "  "));
        o.push('\n');
    }
    o.push_str(&format!("Duration: {} ms\n", t.duration_ms));
    o.push_str(&format!("Scope: {}\n", t.scope_notice));

    if t.raw_request.is_some() || t.raw_response.is_some() {
        o.push_str("\n--- verbose raw exchange (best-effort redacted) ---\n");
        o.push_str(crate::redact::VERBOSE_WARNING);
        o.push('\n');
    }
    if let Some(req) = &t.raw_request {
        o.push_str("\n--- raw request ---\n");
        o.push_str(req);
        o.push('\n');
    }
    if let Some(resp) = &t.raw_response {
        o.push_str("\n--- raw response ---\n");
        o.push_str(resp);
        o.push('\n');
    }
}

fn severity_tag(s: Severity) -> &'static str {
    match s {
        Severity::Critical => "CRITICAL",
        Severity::High => "HIGH",
        Severity::Medium => "MEDIUM",
        Severity::Low => "LOW",
        Severity::Info => "INFO",
    }
}

fn render_findings(o: &mut String, findings: &[Finding]) {
    section(o, &format!("Findings ({})", findings.len()));
    if findings.is_empty() {
        o.push_str("  No issues detected.\n");
        return;
    }
    for f in findings {
        o.push_str(&format!(
            "\n[{}] {} — {}\n",
            severity_tag(f.severity),
            f.id,
            f.title
        ));
        o.push_str(&wrap(&f.message, 96, "  ", "  "));
        o.push('\n');
        if let Some(target) = &f.target {
            o.push_str(&format!(
                "  at: {} {}\n",
                target.file.display(),
                target.pointer
            ));
        }
        if let Some(evidence) = &f.evidence {
            o.push_str("  evidence:\n");
            let pretty = serde_json::to_string_pretty(evidence).unwrap_or_default();
            let truncated = pretty.len() > 2400;
            let body = if truncated { &pretty[..2400] } else { &pretty };
            for line in body.lines() {
                o.push_str("    ");
                o.push_str(line);
                o.push('\n');
            }
            if truncated {
                o.push_str("    … [evidence truncated; see --json for full data]\n");
            }
        }
        if !f.remediation.is_empty() {
            o.push_str("  remediation:\n");
            for (i, step) in f.remediation.iter().enumerate() {
                let first = format!("    {}. ", i + 1);
                let cont = "       ";
                o.push_str(&wrap(step, 96, &first, cont));
                o.push('\n');
            }
        }
        for fix in &f.fixes {
            o.push_str(&format!(
                "  safe fix: set {} = {} [basis: {}] in {}\n",
                fix.field.as_str(),
                fix.value,
                fix.basis.as_str(),
                fix.file.display()
            ));
            if let Some(caveat) = &fix.caveat {
                o.push_str(&format!("    caveat: {caveat}\n"));
            }
        }
    }
}

fn render_notices(o: &mut String, notices: &[String]) {
    if notices.is_empty() {
        return;
    }
    section(o, "Notices");
    for n in notices {
        o.push_str(&format!("  • {n}\n"));
    }
}

fn render_summary(o: &mut String, r: &DoctorReport) {
    section(o, "Summary");
    let s = &r.summary;
    o.push_str(&format!(
        "{} critical, {} high, {} medium, {} low, {} info; {} fixable finding(s); status: {}\n",
        s.critical, s.high, s.medium, s.low, s.info, s.fixable_findings, s.status
    ));
    if s.fixable_findings > 0 {
        o.push_str("Next: review exact changes with `agentfit fix --dry-run`.\n");
    }
    o.push_str("No configuration was modified by `doctor`.\n");
}

/// Render the standalone `test` command output.
pub fn render_test_text(t: &ToolTestReport) -> String {
    let mut o = String::new();
    o.push_str("AgentFit tool-calling probe\n");
    o.push_str(RULE);
    o.push('\n');
    render_tool_test(&mut o, t);
    o.push('\n');
    match t.verdict() {
        crate::ollama::types::ProbeOutcome::Pass => {
            o.push_str(
                "PASS: the model produced the expected valid tool call via native Ollama API.\n",
            );
        }
        crate::ollama::types::ProbeOutcome::Inconclusive => {
            o.push_str(
                "INCONCLUSIVE: the response was truncated before a complete valid tool call.\n\
                 This does NOT prove the model lacks tool-calling support. Re-run with a larger\n\
                 --max-tokens (and try --think off for thinking-capable models), e.g.:\n\
                 \n  agentfit test <model> --max-tokens 1024 --think off\n",
            );
        }
        crate::ollama::types::ProbeOutcome::Fail => {
            o.push_str("FAIL: see the details above. This is an Ollama-level probe only.\n");
        }
    }
    o.push_str("Scope: direct Ollama /api/chat only; this is not an OpenCode end-to-end test.\n");
    o
}

/// Render a fix plan (dry-run) or an apply result.
pub fn render_fix_text(plan: &FixPlan, applied: Option<&ApplyReport>) -> String {
    let mut o = String::new();
    o.push_str("AgentFit configuration repair\n");
    o.push_str(RULE);
    o.push('\n');

    if plan.is_empty() {
        o.push_str("No safe automatic fixes are available.\n");
        o.push_str("Review the findings above for manual remediation steps.\n");
    }

    for file_plan in &plan.files {
        o.push_str(&format!("\nFile: {}\n", file_plan.file.display()));
        for change in &file_plan.changes {
            let old = change
                .old_value
                .map(|v| v.to_string())
                .unwrap_or_else(|| "<unset>".to_string());
            o.push_str(&format!(
                "  {} {}: {} -> {} ({})\n",
                change.rule_id, change.pointer, old, change.new_value, change.basis
            ));
            if let Some(caveat) = &change.caveat {
                o.push_str(&format!("    caveat: {caveat}\n"));
            }
        }
        o.push_str("\n  --- diff ---\n");
        for line in file_plan.diff.lines() {
            o.push_str("  ");
            o.push_str(line);
            o.push('\n');
        }
    }

    for skipped in &plan.skipped {
        o.push_str(&format!(
            "\nSkipped{}: {}\n",
            skipped
                .file
                .as_ref()
                .map(|f| format!(" {}", f.display()))
                .unwrap_or_default(),
            skipped.reason
        ));
    }

    if let Some(result) = applied {
        o.push_str("\n== Apply result ==\n");
        for a in &result.applied {
            o.push_str(&format!(
                "Updated {} ({} change(s)).\n  backup: {}\n  rollback: {}\n",
                a.file.display(),
                a.changes,
                a.backup.display(),
                a.rollback
            ));
        }
        for err in &result.errors {
            o.push_str(&format!("ERROR: {err}\n"));
        }
    } else if !plan.is_empty() {
        o.push_str(&format!(
            "\nDry run only — {} change(s) across {} file(s) were NOT written.\n",
            plan.total_changes,
            plan.files.len()
        ));
        o.push_str("Apply with: agentfit fix --apply (you will be asked to confirm).\n");
    }

    o
}
