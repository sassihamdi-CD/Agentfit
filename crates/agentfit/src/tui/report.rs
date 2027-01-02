//! Plain-English report presentation.
//!
//! This is presentation only: every fact comes from the existing
//! [`agentfit_core::DoctorReport`]. It deliberately avoids raw JSON / debug
//! output in the interactive report; technical identifiers are shown as small
//! muted labels. The same block model renders to the TUI and to Markdown.

use agentfit_core::env_detect::format_bytes;
use agentfit_core::{DoctorReport, Finding, Severity};

/// Semantic tone used by renderers to pick a color / label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Muted,
    Good,
    Warn,
    Bad,
    Info,
}

#[derive(Debug, Clone)]
pub struct PLine {
    pub text: String,
    pub tone: Tone,
    pub indent: u8,
}

impl PLine {
    fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Normal,
            indent: 0,
        }
    }
    fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    fn indent(mut self, n: u8) -> Self {
        self.indent = n;
        self
    }
}

#[derive(Debug, Clone)]
pub enum PBlock {
    Title(String),
    H2(String),
    H3(String),
    Line(PLine),
    Blank,
}

impl PBlock {
    pub fn line(text: impl Into<String>) -> Self {
        PBlock::Line(PLine::new(text))
    }
    pub fn styled(text: impl Into<String>, tone: Tone) -> Self {
        PBlock::Line(PLine::new(text).tone(tone))
    }
}

/// Build the complete readable report as ordered blocks.
pub fn build_blocks(r: &DoctorReport) -> Vec<PBlock> {
    let mut b: Vec<PBlock> = Vec::new();

    b.push(PBlock::Title("AGENTFIT DIAGNOSTIC REPORT".into()));
    b.push(PBlock::styled(
        format!(
            "AgentFit {} · generated {} · schema {}",
            r.agentfit_version, r.generated_at, r.schema_version
        ),
        Tone::Muted,
    ));
    b.push(PBlock::Blank);

    overall(&mut b, r);
    system(&mut b, r);
    ai_environment(&mut b, r);
    models(&mut b, r);
    opencode_config(&mut b, r);
    problems(&mut b, r);
    repairs(&mut b, r);
    limitations(&mut b, r);

    b
}

fn overall(b: &mut Vec<PBlock>, r: &DoctorReport) {
    b.push(PBlock::H2("Overall assessment".into()));
    let s = &r.summary;
    let (tone, headline) = if s.critical > 0 || s.high > 0 {
        (
            Tone::Bad,
            format!(
                "{} critical and {} high-priority problem(s) need attention.",
                s.critical, s.high
            ),
        )
    } else if s.medium > 0 || s.low > 0 {
        (
            Tone::Warn,
            format!(
                "No critical failures, but {} warning(s) and {} suggestion(s) were found.",
                s.medium, s.low
            ),
        )
    } else {
        (
            Tone::Good,
            "No problems detected by the available checks.".into(),
        )
    };
    b.push(PBlock::styled(headline, tone));
    b.push(PBlock::line(format!(
        "{} critical · {} high · {} medium · {} low · {} info · {} safe fix(es) available",
        s.critical, s.high, s.medium, s.low, s.info, s.fixable_findings
    )));
    b.push(PBlock::line(format!(
        "Overall status: {}",
        s.status.to_uppercase()
    )));
    b.push(PBlock::Blank);
}

fn system(b: &mut Vec<PBlock>, r: &DoctorReport) {
    let e = &r.environment;
    b.push(PBlock::H2("System information".into()));
    b.push(PBlock::line(format!(
        "Operating system: {} {} ({})",
        e.os,
        e.os_version.as_deref().unwrap_or("version unknown"),
        e.arch
    )));
    let cores = match e.physical_cpu_cores {
        Some(p) => format!("{} logical / {} physical", e.logical_cpu_cores, p),
        None => format!("{} logical", e.logical_cpu_cores),
    };
    b.push(PBlock::line(format!("CPU cores: {cores}")));
    b.push(PBlock::line(format!(
        "Memory: {} total · {} available",
        format_bytes(e.total_memory_bytes),
        format_bytes(e.available_memory_bytes)
    )));
    b.push(PBlock::Blank);
}

fn ai_environment(b: &mut Vec<PBlock>, r: &DoctorReport) {
    b.push(PBlock::H2("AI environment".into()));
    let o = &r.ollama;
    if o.reachable {
        b.push(PBlock::styled(
            format!(
                "Ollama: reachable{} at {}",
                o.version
                    .as_ref()
                    .map(|v| format!(" (version {v})"))
                    .unwrap_or_default(),
                o.base_url
            ),
            Tone::Good,
        ));
    } else {
        b.push(PBlock::styled(
            format!("Ollama: unreachable at {}", o.base_url),
            Tone::Bad,
        ));
        b.push(PBlock::styled(
            "Context/model checks that need the server were skipped. Start it with `ollama serve`.",
            Tone::Muted,
        ));
    }

    let oc = &r.opencode;
    if oc.installed {
        b.push(PBlock::styled(
            format!(
                "OpenCode: {} ({})",
                oc.version.as_deref().unwrap_or("installed"),
                oc.binary_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "PATH".into())
            ),
            Tone::Good,
        ));
    } else {
        b.push(PBlock::styled(
            "OpenCode: installation not detected",
            Tone::Warn,
        ));
    }
    b.push(PBlock::line(format!(
        "Config directory: {} ({})",
        oc.config_dir.display(),
        if oc.config_dir_exists {
            "exists"
        } else {
            "missing"
        }
    )));
    b.push(PBlock::line(format!(
        "Effective config confidence: {}",
        oc.confidence.as_str()
    )));
    b.push(PBlock::Blank);
}

fn models(b: &mut Vec<PBlock>, r: &DoctorReport) {
    b.push(PBlock::H2("Installed and running models".into()));
    let o = &r.ollama;
    if !o.reachable {
        b.push(PBlock::styled(
            "No live model inventory (Ollama unavailable).",
            Tone::Muted,
        ));
        b.push(PBlock::Blank);
        return;
    }
    if o.models.is_empty() {
        b.push(PBlock::styled("No models installed in Ollama.", Tone::Warn));
    }
    for m in &o.models {
        let size = m
            .size_bytes
            .map(format_bytes)
            .unwrap_or_else(|| "size unknown".into());
        let kind = [m.parameter_size.clone(), m.quantization.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        b.push(PBlock::H3(format!("{}  ({}, {})", m.name, size, kind)));
        b.push(PBlock::line(format!(
            "Native context: {} · Modelfile num_ctx: {} · Capabilities: {}",
            m.native_context
                .map(|n| n.to_string())
                .unwrap_or_else(|| "unknown".into()),
            m.modelfile_num_ctx
                .map(|n| n.to_string())
                .unwrap_or_else(|| "not set".into()),
            if m.capabilities.is_empty() {
                "unknown".to_string()
            } else {
                m.capabilities.join(", ")
            }
        )));
        if let Some(ctx) = &m.context {
            let running = ctx
                .running_context
                .map(|n| n.to_string())
                .unwrap_or_else(|| "not loaded".into());
            b.push(PBlock::line(format!(
                "Running allocation: {} tokens [{}] · increase assessment: {}",
                running,
                ctx.allocation_source,
                assessment_text(ctx.increase_assessment)
            )));
        }
    }
    if !o.running.is_empty() {
        b.push(PBlock::H3("Currently loaded".into()));
        for rm in &o.running {
            b.push(PBlock::line(format!(
                "{} · context {} · VRAM {}",
                rm.name,
                rm.allocated_context
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "unknown".into()),
                rm.size_vram_bytes
                    .map(format_bytes)
                    .unwrap_or_else(|| "unknown".into())
            )));
        }
    }
    b.push(PBlock::Blank);
}

fn assessment_text(a: agentfit_core::ollama::types::ContextIncreaseAssessment) -> &'static str {
    use agentfit_core::ollama::types::ContextIncreaseAssessment::*;
    match a {
        ProbablySafe => "heuristic: likely RAM headroom, not guaranteed",
        Uncertain => "uncertain (GPU/VRAM or missing evidence)",
        MemoryConstrained => "likely memory constrained",
        NotApplicable => "already at native window",
    }
}

fn opencode_config(b: &mut Vec<PBlock>, r: &DoctorReport) {
    b.push(PBlock::H2("OpenCode configuration".into()));
    let eff = &r.opencode.effective;
    match &eff.default_model {
        Some(m) => b.push(PBlock::line(format!("Default model: {}", m.raw))),
        None => b.push(PBlock::styled("Default model: not set", Tone::Muted)),
    }
    let c = &eff.compaction;
    if c.auto.is_some() || c.keep_tokens.is_some() || c.buffer_raw.is_some() {
        b.push(PBlock::line(format!(
            "Compaction: auto={} keep_tokens={} buffer={}",
            c.auto
                .map(|v| v.to_string())
                .unwrap_or_else(|| "default".into()),
            c.keep_tokens
                .map(|n| n.to_string())
                .unwrap_or_else(|| "default".into()),
            c.buffer_raw.clone().unwrap_or_else(|| "default".into())
        )));
    }
    b.push(PBlock::line(format!(
        "Configuration files merged ({}):",
        r.opencode.files.len()
    )));
    for f in &r.opencode.files {
        let status = if !f.exists {
            "missing"
        } else if f.parsed {
            "ok"
        } else {
            "PARSE ERROR"
        };
        b.push(PBlock::Line(
            PLine::new(format!(
                "  [{}] {} — {} ({})",
                f.layer.as_str(),
                f.path.display(),
                status,
                f.format
            ))
            .tone(if f.parsed { Tone::Muted } else { Tone::Bad }),
        ));
    }
    for p in &eff.providers {
        b.push(PBlock::H3(format!(
            "Provider {} ({:?}/{:?})",
            p.id, p.generation, p.runtime
        )));
        if let Some(url) = &p.base_url {
            b.push(PBlock::line(format!("Endpoint: {url}")));
        }
        for m in &p.models {
            b.push(PBlock::line(format!(
                "  {} → {} · ctx {} · in {} · out {}",
                m.key,
                m.model_id.as_deref().unwrap_or(&m.key),
                m.context_limit
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".into()),
                m.input_limit
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".into()),
                m.output_limit
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".into()),
            )));
        }
    }
    b.push(PBlock::Blank);
}

fn problems(b: &mut Vec<PBlock>, r: &DoctorReport) {
    b.push(PBlock::H2("Detected problems".into()));
    if r.findings.is_empty() {
        b.push(PBlock::styled("No findings.", Tone::Good));
        b.push(PBlock::Blank);
        return;
    }
    for (i, f) in r.findings.iter().enumerate() {
        // 1. Human-readable title first.
        b.push(PBlock::H3(format!("{}. {}", i + 1, f.title)));
        // 2. What happened.
        b.push(PBlock::Line(
            PLine::new(format!("What happened: {}", f.message)).indent(1),
        ));
        // 3. Why it matters.
        b.push(PBlock::Line(
            PLine::new(format!("Why it matters: {}", why_matters(&f.id)))
                .tone(Tone::Muted)
                .indent(1),
        ));
        // 4. Recommended action.
        if f.remediation.is_empty() {
            b.push(PBlock::Line(
                PLine::new(
                    "Recommended action: review the details and re-run diagnosis after changes.",
                )
                .indent(1),
            ));
        } else {
            b.push(PBlock::Line(
                PLine::new("Recommended action:").indent(1).tone(Tone::Info),
            ));
            for (j, step) in f.remediation.iter().enumerate() {
                b.push(PBlock::Line(
                    PLine::new(format!("{}. {}", j + 1, step)).indent(2),
                ));
            }
        }
        // 5. Severity + diagnostic id + location as secondary metadata.
        let mut meta = format!("Severity: {}  ·  ID: {}", f.severity.label(), f.id);
        if let Some(t) = &f.target {
            meta.push_str(&format!(
                "  ·  Location: {} {}",
                t.file.display(),
                t.pointer
            ));
        }
        b.push(PBlock::Line(PLine::new(meta).tone(Tone::Muted).indent(1)));
        b.push(PBlock::Blank);
    }
}

fn repairs(b: &mut Vec<PBlock>, r: &DoctorReport) {
    b.push(PBlock::H2("Configuration repair recommendations".into()));
    let fixable: Vec<&Finding> = r.findings.iter().filter(|f| !f.fixes.is_empty()).collect();
    if fixable.is_empty() {
        b.push(PBlock::styled(
            "No automatic numeric fixes are available for the current findings.",
            Tone::Muted,
        ));
        b.push(PBlock::Blank);
        return;
    }
    for f in fixable {
        for fx in &f.fixes {
            b.push(PBlock::Line(
                PLine::new(format!(
                    "{}: set {} = {} (basis: {}) in {}",
                    f.id,
                    fx.path.join("/"),
                    fx.value,
                    fx.basis.as_str(),
                    fx.file.display()
                ))
                .tone(Tone::Good),
            ));
            if let Some(c) = &fx.caveat {
                b.push(PBlock::Line(
                    PLine::new(format!("Note: {c}")).tone(Tone::Warn).indent(1),
                ));
            }
        }
    }
    b.push(PBlock::Line(
        PLine::new("Open the Fixes screen to preview the exact diff, back up the file, and apply with confirmation.")
            .tone(Tone::Info),
    ));
    b.push(PBlock::Blank);
}

fn limitations(b: &mut Vec<PBlock>, r: &DoctorReport) {
    b.push(PBlock::H2("Remaining limitations".into()));
    for l in &r.opencode.limitations {
        b.push(PBlock::Line(PLine::new(format!("- {l}")).tone(Tone::Muted)));
    }
    b.push(PBlock::Line(PLine::new(
        "- AgentFit tests Ollama's native /api/chat tool calling; this does not guarantee OpenCode end-to-end compatibility.",
    ).tone(Tone::Muted)));
    b.push(PBlock::Line(PLine::new(
        "- Context memory estimates are heuristic upper bounds; native windows are ceilings, not guaranteed settings.",
    ).tone(Tone::Muted)));
    for e in r.ollama.errors.iter().take(5) {
        b.push(PBlock::Line(
            PLine::new(format!("- Ollama: {e}")).tone(Tone::Muted),
        ));
    }
}

pub fn severity_tone(s: Severity) -> Tone {
    match s {
        Severity::Critical | Severity::High => Tone::Bad,
        Severity::Medium => Tone::Warn,
        Severity::Low => Tone::Info,
        Severity::Info => Tone::Muted,
    }
}

/// Plain-English consequence for a rule id. Presentation text only.
pub fn why_matters(id: &str) -> &'static str {
    match id {
        "OLLAMA_UNREACHABLE" => {
            "Without the server, AgentFit cannot verify models, context or tool calling, and OpenCode will fail to reach local models."
        }
        "OLLAMA_NO_MODELS" => {
            "OpenCode has no local completion model to select until at least one model is pulled."
        }
        "OLLAMA_METADATA_UNAVAILABLE" => {
            "Missing /api/show data means context and capability checks for that model are incomplete."
        }
        "OC_NOT_INSTALLED" => {
            "The OpenCode CLI was not found, so its configuration cannot be located or validated automatically."
        }
        "OC_CONFIG_MISSING" => {
            "The explicitly requested config file does not exist; OpenCode will not load the intended settings."
        }
        "OC_CONFIG_INVALID" => {
            "A syntax error prevents OpenCode from loading the file; settings in it are ignored."
        }
        "OC_CONFIG_UNREADABLE" => {
            "Permissions or an I/O problem prevent reading the config, so its settings cannot take effect."
        }
        "OC_NO_CONFIG" => {
            "Without a config file, local Ollama models rely on defaults that often mismatch their real context limits."
        }
        "MODEL_NOT_INSTALLED"
        | "DEFAULT_MODEL_NOT_INSTALLED"
        | "DEFAULT_OLLAMA_MODEL_NOT_INSTALLED" => {
            "OpenCode references a model tag that Ollama does not have, so requests will fail or the model will be unavailable."
        }
        "MODEL_NOT_DECLARED_IN_PROVIDER" => {
            "A generic OpenAI-compatible provider may not discover undeclared models automatically, so the default can fail."
        }
        "PROVIDER_NOT_CONFIGURED" => {
            "The default model names a provider OpenCode has no configuration for, so it cannot route requests."
        }
        "PROVIDER_BASEURL_INVALID" => "A malformed endpoint makes every provider request fail.",
        "PROVIDER_BASEURL_UNRESOLVED" => {
            "An unresolved variable in the endpoint means OpenCode may target the wrong URL or fail to start the provider."
        }
        "OLLAMA_COMPAT_TRANSPORT" => {
            "The OpenAI-compatible adapter can behave differently from Ollama's native API, especially for tool calls and context options."
        }
        "CTX_EXCEEDS_RUNNING" => {
            "OpenCode may send more tokens than Ollama allocated, causing truncation, lost early context or request errors."
        }
        "CTX_EXCEEDS_NATIVE" => {
            "The configured context exceeds the model architecture's maximum, which no runtime setting can overcome."
        }
        "CTX_EXCEEDS_MODELFILENUMCTX" => {
            "The configured context exceeds the model's Modelfile default; the live allocation may be smaller than OpenCode assumes."
        }
        "CTX_UNDERUTILIZED" => {
            "OpenCode is configured below the available allocation; this is safe but leaves context unused."
        }
        "CTX_SMALL_FOR_AGENTIC" => {
            "Coding agents accumulate files and tool output quickly; a small window causes frequent compaction or early truncation."
        }
        "CTX_LIMIT_MISSING" => {
            "Without an explicit context limit OpenCode falls back to catalog/default values that are often wrong for custom local tags."
        }
        "INPUT_LIMIT_MISSING" => {
            "An explicit input budget avoids version-dependent derivation and helps OpenCode reserve room for output."
        }
        "INPUT_EXCEEDS_CONTEXT" => {
            "Input cannot be larger than the total context window; requests would overflow."
        }
        "LIMITS_INCONSISTENT" => {
            "Input plus output larger than context leaves no room for the model's response."
        }
        "OUTPUT_INVALID" => {
            "Output must be smaller than context or no room remains for the prompt."
        }
        "OUTPUT_LIMIT_MISSING" => {
            "Without an output cap, very large generations can consume the context window unexpectedly."
        }
        "TOOLS_KEY_UNRECOGNIZED" => {
            "The setting may be silently ignored by current OpenCode versions, leaving tool support at provider defaults."
        }
        "TOOLS_UNSUPPORTED_BY_OLLAMA" => {
            "The model metadata lacks tool support, so agent tool calls may be emitted as text or fail."
        }
        "TOOLS_DISABLED_IN_CONFIG" => {
            "Tool use is explicitly disabled even though the Ollama model advertises it."
        }
        "TOOLCALL_INCONCLUSIVE" => {
            "The probe was cut off by the token limit before a complete native call; this is inconclusive and does not prove the model cannot use tools. Re-run with a larger --max-tokens budget."
        }
        "TOOLCALL_FAILED" => {
            "The model did not complete the harmless tool-call probe, indicating a model/template/transport problem for agentic use."
        }
        "TOOLCALL_OK" => {
            "The model produced a valid native tool call, a good sign for agentic workflows (not an OpenCode guarantee)."
        }
        "COMPACTION_DISABLED" => {
            "Long sessions will grow until they hit the context limit and requests may fail instead of compacting."
        }
        "COMPACTION_BUFFER_INVALID" => {
            "An invalid buffer percentage can make compaction trigger too early, too late, or not at all."
        }
        "COMPACTION_KEEP_TOO_LARGE" => {
            "The retained tail alone can fill the window, leaving no room for new turns or the compaction request."
        }
        "COMPACTION_KEEP_LARGE" => {
            "Most of the context is reserved for retained history, leaving little room for new work."
        }
        "COMPACTION_CONTEXT_UNKNOWN" => {
            "Without a known context limit, the keep budget cannot be validated against the window."
        }
        "COMPACTION_DEFAULTS" => {
            "OpenCode's version-specific compaction defaults apply; explicit values make behavior reproducible."
        }
        "HOST_MEMORY_TIGHT" => {
            "The model file is larger than total RAM; CPU-only loading may swap heavily or fail (GPU VRAM not measured)."
        }
        "OLLAMA_CONTEXT_ALLOCATION" => {
            "The native window is the model maximum; the running allocation is what Ollama actually reserves, and raising it has memory and speed costs."
        }
        "DEFAULT_MODEL_UNSET" => {
            "Without a default model, OpenCode uses its own last selection/default and context checks cannot be tied to one model."
        }
        "DEFAULT_MODEL_NO_PROVIDER" => {
            "A model reference without a provider prefix is ambiguous and may not resolve."
        }
        "multiple_tool_calls" => {
            "The probe requires one call; multiple calls indicate protocol behavior the simple agent loop may not expect."
        }
        "tool_call_in_content" => {
            "The model put the call in ordinary text instead of the native channel, so runtimes that only read tool_calls will not execute it."
        }
        "model_declined" => "The model answered with prose and ignored the tool instruction.",
        "empty_response" => "The model returned no content and no tool call.",
        "truncated" => "Generation stopped at the token limit before the tool call was emitted.",
        _ => {
            "This mismatch can make local agent sessions unreliable; review the detected values and remediation steps."
        }
    }
}

/// Render blocks to a Markdown document.
pub fn to_markdown(r: &DoctorReport) -> String {
    let mut md = String::new();
    for block in build_blocks(r) {
        match block {
            PBlock::Title(t) => md.push_str(&format!("# {t}\n\n")),
            PBlock::H2(t) => md.push_str(&format!("\n## {t}\n\n")),
            PBlock::H3(t) => md.push_str(&format!("\n### {t}\n\n")),
            PBlock::Blank => md.push('\n'),
            PBlock::Line(l) => {
                let indent = "  ".repeat((l.indent / 2) as usize);
                let prefix = match l.tone {
                    Tone::Bad => "**ERROR** ",
                    Tone::Warn => "**WARNING** ",
                    Tone::Good => "",
                    Tone::Info => "",
                    Tone::Muted => "",
                    Tone::Normal => "",
                };
                md.push_str(&format!("{indent}{prefix}{}\n", l.text));
            }
        }
    }
    md.push_str("\n---\nGenerated locally by AgentFit. No data was uploaded.\n");
    md
}

/// Outcome of an export attempt with overwrite protection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportOutcome {
    /// The file did not exist (or overwrite was approved) and was written.
    Written(usize),
    /// The path already exists and overwrite was not approved; nothing written.
    AlreadyExists,
}

/// Write the Markdown report to `path`.
///
/// When `overwrite` is false and `path` already exists, this returns
/// [`ExportOutcome::AlreadyExists`] without touching the file, so an
/// accidental Enter cannot destroy an existing report or unrelated file.
pub fn export_report(
    r: &DoctorReport,
    path: &std::path::Path,
    overwrite: bool,
) -> std::io::Result<ExportOutcome> {
    if path.exists() && !overwrite {
        return Ok(ExportOutcome::AlreadyExists);
    }
    let md = to_markdown(r);
    std::fs::write(path, md.as_bytes())?;
    Ok(ExportOutcome::Written(md.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DoctorReport {
        let raw = include_str!("../../testdata/sample-report.json");
        serde_json::from_str(raw).expect("sample report must deserialize")
    }

    #[test]
    fn builds_non_empty_plain_report() {
        let r = sample();
        let blocks = build_blocks(&r);
        assert!(blocks.len() > 20);
        let text: String = blocks
            .iter()
            .filter_map(|b| match b {
                PBlock::Title(t) | PBlock::H2(t) | PBlock::H3(t) => Some(t.clone()),
                PBlock::Line(l) => Some(l.text.clone()),
                PBlock::Blank => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("AGENTFIT DIAGNOSTIC REPORT"));
        assert!(text.contains("Overall assessment"));
        assert!(text.contains("Detected problems"));
        // No raw JSON / Rust debug leakage in the plain report.
        assert!(!text.contains("DoctorReport {"));
        assert!(!text.contains("\"findings\": ["));
    }

    #[test]
    fn markdown_contains_headings_and_findings() {
        let r = sample();
        let md = to_markdown(&r);
        assert!(md.starts_with("# AGENTFIT DIAGNOSTIC REPORT"));
        assert!(md.contains("## Detected problems"));
        assert!(md.contains("## Remaining limitations"));
        assert!(md.contains("Generated locally by AgentFit"));
    }

    #[test]
    fn every_known_finding_has_a_plain_explanation() {
        let r = sample();
        for f in &r.findings {
            let why = why_matters(&f.id);
            assert!(!why.is_empty(), "missing explanation for {}", f.id);
        }
    }

    #[test]
    fn export_refuses_existing_file_until_overwrite_approved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.md");
        std::fs::write(&path, "original").unwrap();
        let r = sample();

        let blocked = export_report(&r, &path, false).unwrap();
        assert_eq!(blocked, ExportOutcome::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");

        let written = export_report(&r, &path, true).unwrap();
        assert!(matches!(written, ExportOutcome::Written(n) if n > 0));
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("AGENTFIT DIAGNOSTIC REPORT")
        );

        // A missing parent directory is an error, not a panic.
        let missing_parent = dir.path().join("nested").join("report.md");
        assert!(export_report(&r, &missing_parent, false).is_err());
    }

    #[test]
    fn export_creates_new_file_without_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new-report.md");
        let r = sample();
        let out = export_report(&r, &path, false).unwrap();
        assert!(matches!(out, ExportOutcome::Written(_)));
        assert!(path.exists());
    }
}
