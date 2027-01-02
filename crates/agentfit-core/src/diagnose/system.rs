//! Environment, installation, connectivity, memory and compaction rules.

use serde_json::json;

use crate::model::{EnvironmentInfo, Finding, Severity};
use crate::ollama::types::{OllamaReport, ToolTestReport};
use crate::opencode::config::OpenCodeAnalysis;

/// OpenCode installation + configuration-file validity rules.
pub fn check_installation(config: &OpenCodeAnalysis) -> Vec<Finding> {
    let mut findings = Vec::new();

    if !config.installed {
        findings.push(
            Finding::new(
                "OC_NOT_INSTALLED",
                Severity::Medium,
                "OpenCode installation not detected",
                "No `opencode` binary was found on PATH or in ~/.opencode/bin, and no \
                 OpenCode config directory exists. AgentFit can still inspect Ollama, but \
                 OpenCode-specific checks are limited."
                    .to_string(),
            )
            .remediation_step(
                "Install OpenCode from https://opencode.ai and re-run `agentfit doctor`.",
            ),
        );
    }

    let mut parse_errors = 0usize;
    for error in &config.parse_errors {
        if error.message == "file not found" {
            findings.push(
                Finding::new(
                    "OC_CONFIG_MISSING",
                    Severity::High,
                    "Specified OpenCode config file does not exist",
                    format!("The config file {} was not found.", error.file.display()),
                )
                .remediation_step(
                    "Check the --config/OPENCODE_CONFIG path, or remove the override to use \
                     standard discovery.",
                ),
            );
        } else if error.line > 0 {
            parse_errors += 1;
            findings.push(
                Finding::new(
                    "OC_CONFIG_INVALID",
                    Severity::High,
                    "OpenCode config has a syntax error",
                    format!(
                        "{} is not valid JSONC (line {}, column {}): {}",
                        error.file.display(),
                        error.line,
                        error.column,
                        error.message
                    ),
                )
                .with_evidence(json!({
                    "file": error.file,
                    "line": error.line,
                    "column": error.column,
                }))
                .remediation_step(
                    "Fix the syntax error at the reported line/column. AgentFit never rewrites a \
                     file it cannot parse.",
                ),
            );
        } else {
            findings.push(
                Finding::new(
                    "OC_CONFIG_UNREADABLE",
                    Severity::High,
                    "OpenCode config file cannot be read",
                    format!("{}: {}", error.file.display(), error.message),
                )
                .remediation_step("Check file permissions and that the path is a regular file."),
            );
        }
    }

    if config.files.is_empty() && parse_errors == 0 {
        findings.push(
            Finding::new(
                "OC_NO_CONFIG",
                Severity::Medium,
                "No OpenCode configuration files found",
                format!(
                    "No opencode.json/opencode.jsonc was found in the global directory ({}) or \
                     the current project tree. OpenCode still works with built-in defaults, but \
                     local Ollama models usually need explicit limits.",
                    config.config_dir.display()
                ),
            )
            .remediation_steps(&[
                "Create ~/.config/opencode/opencode.jsonc",
                "Add a provider block for Ollama with the model and explicit limit.context/output",
                "Re-run `agentfit doctor`",
            ]),
        );
    }

    findings
}

/// Ollama reachability and inventory-level rules.
pub fn check_ollama(ollama: &OllamaReport) -> Vec<Finding> {
    let mut findings = Vec::new();

    if !ollama.reachable {
        findings.push(
            Finding::new(
                "OLLAMA_UNREACHABLE",
                Severity::High,
                "Cannot reach the Ollama server",
                format!(
                    "AgentFit could not query {} (version/tags/ps failed). Context and model \
                     identity checks that depend on Ollama were skipped.",
                    ollama.base_url
                ),
            )
            .with_evidence(json!({ "base_url": ollama.base_url, "errors": ollama.errors }))
            .remediation_steps(&[
                "Start Ollama: `ollama serve` (or `systemctl --user start ollama` / `systemctl start ollama`)",
                "Verify with `curl http://127.0.0.1:11434/api/version`",
                "If Ollama runs elsewhere, pass --ollama-url or set OLLAMA_HOST / AGENTFIT_OLLAMA_URL",
                "For a remote server, ensure it listens on 0.0.0.0 and OLLAMA_ORIGINS/firewall allow access",
            ]),
        );
        findings.push(Finding::new(
            "OLLAMA_EVIDENCE_UNAVAILABLE",
            Severity::Info,
            "Ollama-dependent checks skipped",
            "Native context windows, running allocations and tool capability could not be \
                 verified until Ollama is reachable. Configuration-only checks still ran."
                .to_string(),
        ));
        return findings;
    }

    if ollama.tags_available && ollama.models.is_empty() {
        findings.push(
            Finding::new(
                "OLLAMA_NO_MODELS",
                Severity::Medium,
                "Ollama is running but no models are installed",
                "GET /api/tags returned an empty model list. OpenCode will have no local \
                 completion models to use.",
            )
            .remediation_step(
                "Pull a model, e.g. `ollama pull qwen2.5-coder:7b`, then re-run doctor.",
            ),
        );
    }

    let show_failures: Vec<&str> = ollama
        .models
        .iter()
        .filter(|m| m.show_error.is_some())
        .map(|m| m.name.as_str())
        .collect();
    if !show_failures.is_empty() {
        findings.push(
            Finding::new(
                "OLLAMA_METADATA_UNAVAILABLE",
                Severity::Low,
                "Detailed metadata unavailable for some models",
                format!(
                    "/api/show failed for: {}. Native context and capability evidence for these \
                     models is missing; other checks still ran.",
                    show_failures.join(", ")
                ),
            )
            .with_evidence(json!({ "errors": ollama.errors }))
            .remediation_step(
                "Check the Ollama server logs; the model may be mid-pull or corrupted.",
            ),
        );
    }

    findings
}

/// Compare model disk size with total system memory (a weak, explicit signal).
pub fn check_memory(env: &EnvironmentInfo, ollama: &OllamaReport) -> Vec<Finding> {
    let mut findings = Vec::new();
    if !ollama.reachable {
        return findings;
    }
    for model in &ollama.models {
        if let Some(size) = model.size_bytes {
            if size > env.total_memory_bytes {
                findings.push(
                    Finding::new(
                        "HOST_MEMORY_TIGHT",
                        Severity::Medium,
                        "Model file is larger than total system RAM",
                        format!(
                            "{} is ~{} bytes on disk but the host reports {} bytes total RAM. \
                             CPU-only loading is unlikely without heavy swapping; a discrete GPU \
                             with VRAM may still run it. AgentFit cannot read VRAM usage.",
                            model.name, size, env.total_memory_bytes
                        ),
                    )
                    .with_evidence(json!({
                        "model_size_bytes": size,
                        "total_memory_bytes": env.total_memory_bytes,
                    }))
                    .remediation_step(
                        "Use a smaller quantization/tag, or verify GPU VRAM and Ollama offload \
                         logs (`ollama ps` shows processor placement).",
                    ),
                );
            }
        }
    }
    findings
}

/// Compaction consistency checks.
pub fn check_compaction(config: &OpenCodeAnalysis, ollama: &OllamaReport) -> Vec<Finding> {
    let mut findings = Vec::new();
    let comp = &config.effective.compaction;

    if comp.auto == Some(false) {
        findings.push(
            Finding::new(
                "COMPACTION_DISABLED",
                Severity::Info,
                "Automatic compaction is disabled",
                "compaction.auto is false. Long agent sessions will grow until they hit the \
                 context limit, then requests may fail instead of compacting.",
            )
            .remediation_step("Re-enable automatic compaction unless you manage context manually."),
        );
    }

    if let Some(fraction) = comp.buffer_fraction {
        if !(0.0..1.0).contains(&fraction) {
            findings.push(
                Finding::new(
                    "COMPACTION_BUFFER_INVALID",
                    Severity::Medium,
                    "Compaction buffer is outside the valid range",
                    format!(
                        "compaction.buffer resolved to {fraction} (raw {:?}); it should be a \
                         percentage between 0% and 100%.",
                        comp.buffer_raw
                    ),
                )
                .remediation_step("Use a value like \"15%\" or \"25%\"."),
            );
        }
    }

    // Choose a reference context: default model's explicit limit, else the
    // largest explicit Ollama context.
    let default_ref = config.effective.default_model.as_ref().and_then(|d| {
        d.provider.as_ref().and_then(|pid| {
            config
                .effective
                .providers
                .iter()
                .find(|p| &p.id == pid)
                .and_then(|p| {
                    p.models
                        .iter()
                        .find(|m| {
                            m.key == d.model || m.model_id.as_deref() == Some(d.model.as_str())
                        })
                        .and_then(|m| m.context_limit)
                })
        })
    });
    let max_ollama_ctx = config
        .effective
        .providers
        .iter()
        .filter(|p| p.runtime.talks_to_ollama())
        .flat_map(|p| p.models.iter().filter_map(|m| m.context_limit))
        .max();
    let reference_ctx = default_ref.or(max_ollama_ctx);

    if let (Some(keep), Some(ctx)) = (comp.keep_tokens, reference_ctx) {
        if keep >= ctx {
            findings.push(
                Finding::new(
                    "COMPACTION_KEEP_TOO_LARGE",
                    Severity::High,
                    "compaction.keep.tokens is >= the configured context",
                    format!(
                        "compaction.keep.tokens is {keep}, but the reference limit.context is \
                         {ctx}. The retained tail alone would fill the window, leaving no room \
                         for new turns or the compaction request itself."
                    ),
                )
                .remediation_step(format!(
                    "Reduce compaction.keep.tokens well below {ctx} (the OpenCode docs example \
                     uses 15000 tokens; scale the value to your context size)."
                )),
            );
        } else if (keep as f64 / ctx as f64) > 0.75 {
            findings.push(
                Finding::new(
                    "COMPACTION_KEEP_LARGE",
                    Severity::Low,
                    "compaction.keep.tokens consumes most of the context",
                    format!(
                        "compaction.keep.tokens ({keep}) is over 75% of limit.context ({ctx}); \
                         little room remains for new work after compaction."
                    ),
                )
                .remediation_step("Consider lowering keep.tokens or raising context if supported."),
            );
        }
    }

    // If the default model is Ollama and running allocation is smaller than
    // the context used for compaction math, the running rule already fires;
    // add a cross-note only when compaction is configured but no context is.
    if comp.keep_tokens.is_some() && reference_ctx.is_none() && ollama.reachable {
        findings.push(
            Finding::new(
                "COMPACTION_CONTEXT_UNKNOWN",
                Severity::Low,
                "Compaction keep is set but no explicit context limit is known",
                "AgentFit cannot validate compaction.keep.tokens against a context window \
                 because the relevant model has no explicit limit.context. OpenCode may use \
                 catalog-discovered limits.",
            )
            .remediation_step("Set explicit limit.context for the model to enable this check."),
        );
    }

    if comp.auto.is_none() && comp.keep_tokens.is_none() && comp.buffer_raw.is_none() {
        findings.push(
            Finding::new(
                "COMPACTION_DEFAULTS",
                Severity::Info,
                "Using OpenCode default compaction settings",
                "No compaction block is present; OpenCode's version-specific defaults apply. \
                 AgentFit does not assume their exact values.",
            )
            .remediation_step(
                "Add an explicit compaction block if you want reproducible behavior across \
                 machines.",
            ),
        );
    }

    findings
}

/// Convert a tool-test result into a doctor finding.
pub fn tool_test_finding(test: &ToolTestReport) -> Finding {
    if test.ok {
        return Finding::new(
            "TOOLCALL_OK",
            Severity::Info,
            "Synthetic tool call succeeded",
            format!(
                "Model '{}' called '{}' with valid required arguments in {} ms. {}",
                test.model, test.function_name_expected, test.duration_ms, test.scope_notice
            ),
        )
        .with_evidence(serde_json::to_value(test).unwrap_or_default());
    }

    let severity = match test.error_kind.as_deref() {
        Some("connect") | Some("timeout") => Severity::High,
        _ => Severity::Medium,
    };
    let truncated = test.error_kind.as_deref() == Some("truncated");
    let (title, message) = if truncated {
        (
            "Tool-call probe was inconclusive (generation truncated)",
            format!(
                "Model '{}' was cut off by the token limit before a complete valid native tool \
                 call (done_reason=length). This is not proof the model lacks tool-calling \
                 support. {}",
                test.model, test.scope_notice
            ),
        )
    } else {
        (
            "Synthetic tool-calling test did not pass",
            format!(
                "Model '{}' failed the harmless tool probe (kind: {}). {}",
                test.model,
                test.error_kind.as_deref().unwrap_or("unknown"),
                test.scope_notice
            ),
        )
    };
    // Truncation is an inconclusive probe, not a definitive model failure, so
    // it gets its own stable rule ID for consumers/reporting.
    let rule_id = if truncated {
        "TOOLCALL_INCONCLUSIVE"
    } else {
        "TOOLCALL_FAILED"
    };
    let mut f = Finding::new(rule_id, severity, title, message)
        .with_evidence(serde_json::to_value(test).unwrap_or_default());

    if test.timed_out {
        f = f.remediation_step(
            "The request timed out; the model may still be loading. Retry with a larger timeout \
             (--timeout) or preload the model (`ollama run <model>`).",
        );
    } else if test.error_kind.as_deref() == Some("tool_call_in_content") {
        f = f.remediation_step(
            "The model understood the tool but serialized the call into message.content instead \
             of the native tool_calls field (often a chat-template/parser adherence issue on \
             small or community tags). Ollama and OpenCode only execute native tool_calls, so \
             treat this tag as unreliable for agentic tool use; try an official tool-tuned tag \
             (e.g. a non-coder instruct variant) and re-run `agentfit test`.",
        );
        f = f.remediation_step(
            "Do NOT rely on /api/show `tools` capability alone: metadata advertises template \
             support, but the live probe is the authoritative check. Run with --verbose to \
             inspect the exact request and raw response.",
        );
    } else if test.error_kind.as_deref() == Some("model_declined") {
        f = f.remediation_step(
            "The model replied with prose and ignored the tool. Use a tool-tuned model/tag and \
             verify its template; re-run `agentfit test --verbose` for the raw exchange.",
        );
    } else if test.error_kind.as_deref() == Some("multiple_tool_calls") {
        f = f.remediation_step(
            "The model returned more than one native tool call, but the probe requires exactly \
             one. This is a model/protocol behavior issue rather than an AgentFit parsing error; \
             try a tool-tuned tag and inspect the raw response with --verbose.",
        );
    } else if truncated {
        f = f.remediation_step(
            "Re-run `agentfit test <model> --max-tokens 1024 --think off` (or a larger budget) \
             so the response is not cut off; a complete native call then proves capability.",
        );
        f = f.remediation_step(
            "Do not treat truncation as a model/tool-template failure: the stable category is \
             `truncated` and the probe outcome is `inconclusive`.",
        );
    } else if !test.tool_call_produced {
        f = f.remediation_step(
            "The model returned no native tool call. Use a tool-capable model/tag and verify its \
             Ollama template supports tools; this does not prove OpenCode runtime compatibility.",
        );
    } else if !test.name_matches {
        f = f.remediation_step(
            "The model called an unexpected function name; inspect the evidence.",
        );
    } else if !test.required_arguments_present || !test.arguments_valid_json {
        f = f.remediation_step(
            "The tool call arguments were malformed or incomplete; inspect the evidence.",
        );
    } else if let Some(msg) = &test.error_message {
        f = f.remediation_step(format!("Ollama error: {msg}"));
    }
    f
}
