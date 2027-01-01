//! Rules for context/input/output limits on explicitly configured Ollama
//! models. The native window and the allocated runtime context are treated as
//! distinct facts.

use serde_json::json;

use crate::diagnose::evidence::{
    ContextEvidence, find_installed, find_running, make_limit_fix, sent_model_name,
};
use crate::model::{Finding, LimitField, Severity};
use crate::ollama::types::OllamaReport;
use crate::opencode::config::ModelInfo;

/// Run all limit rules for one configured model.
pub fn check_model_limits(
    provider_id: &str,
    model: &ModelInfo,
    ollama: &OllamaReport,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    let sent = sent_model_name(model);
    let installed = find_installed(ollama, sent);
    let running = find_running(ollama, sent);
    let evidence = ContextEvidence::gather(installed, running);

    let oc_ctx = model.context_limit;
    let oc_input = model.input_limit;
    let oc_output = model.output_limit;

    let evidence_json = json!({
        "configured_model_key": model.key,
        "sent_model_name": sent,
        "opencode_context": oc_ctx,
        "opencode_input": oc_input,
        "opencode_output": oc_output,
        "native_context": evidence.native,
        "modelfile_num_ctx": evidence.modelfile_num_ctx,
        "running_allocated_context": evidence.running_ctx,
        "running_context_source": running.map(|r| r.context_source.clone()),
    });

    // ---- Context -------------------------------------------------------
    let mut context_fix: Option<crate::model::FixProposal> = None;
    // The context value the paired fix would set, used to keep derived input
    // limits consistent with the corrected (not the broken) context.
    let mut context_correction: Option<u64> = None;

    match oc_ctx {
        None => {
            let mut f = Finding::new(
                "CTX_LIMIT_MISSING",
                Severity::Medium,
                "No context limit configured for Ollama model",
                format!(
                    "Model '{}' has no limit.context in OpenCode. OpenCode then relies on its \
                     model catalog or provider defaults, which are often wrong for local, \
                     custom-tagged Ollama models.",
                    model.key
                ),
            )
            .with_evidence(evidence_json.clone())
            .remediation_step(format!(
                "Set provider model '{}' -> limit.context to the value Ollama actually allocates \
                 (see running_allocated_context / modelfile_num_ctx in evidence).",
                model.key
            ));
            if let Some((value, basis, caveat)) = evidence.proposed_value() {
                context_correction = Some(value);
                context_fix = Some(make_limit_fix(
                    "CTX_LIMIT_MISSING",
                    model,
                    provider_id,
                    LimitField::Context,
                    value,
                    basis,
                    caveat,
                ));
                f = f.remediation_step(format!(
                    "AgentFit can set limit.context to {value} ({}) after your review.",
                    basis.as_str()
                ));
            } else {
                f = f.remediation_step(
                    "AgentFit has no observed context value for this model (Ollama unreachable or \
                     /api/show unavailable); run `ollama show <model>` and set the value manually.",
                );
            }
            findings.push(f);
        }
        Some(ctx) => {
            // Most dangerous: OpenCode assumes more than Ollama allocated.
            if let Some(run_ctx) = evidence.running_ctx {
                if ctx > run_ctx {
                    let f = Finding::new(
                        "CTX_EXCEEDS_RUNNING",
                        Severity::High,
                        "OpenCode context exceeds the running Ollama allocation",
                        format!(
                            "OpenCode limit.context is {ctx}, but the running model '{}' is \
                             allocated only {run_ctx} tokens (per /api/ps). OpenCode may send more \
                             context than Ollama's num_ctx allows, causing truncation, lost early \
                             messages or request failures.",
                            sent
                        ),
                    )
                    .with_evidence(evidence_json.clone())
                    .remediation_step(format!(
                        "Lower limit.context to {run_ctx} (the observed allocation), or increase \
                         Ollama's num_ctx for this model and restart/reload it."
                    ));
                    findings.push(f);
                    context_correction = Some(run_ctx);
                    context_fix = Some(make_limit_fix(
                        "CTX_EXCEEDS_RUNNING",
                        model,
                        provider_id,
                        LimitField::Context,
                        run_ctx,
                        crate::model::ValueBasis::RunningContext,
                        None,
                    ));
                }
            }

            // Exceeds the model's native window.
            if let Some(native) = evidence.native {
                if ctx > native {
                    let f = Finding::new(
                        "CTX_EXCEEDS_NATIVE",
                        Severity::High,
                        "Configured context exceeds the model's native window",
                        format!(
                            "OpenCode limit.context is {ctx}, but /api/show reports a native \
                             context window of {native} for '{sent}'. No runtime configuration can \
                             exceed the model architecture's trained window."
                        ),
                    )
                    .with_evidence(evidence_json.clone())
                    .remediation_step(format!(
                        "Set limit.context to at most {native} (or the smaller running allocation)."
                    ));
                    findings.push(f);
                    if context_fix.is_none() {
                        if let Some((value, basis, caveat)) = evidence.proposed_value() {
                            context_correction = Some(value);
                            context_fix = Some(make_limit_fix(
                                "CTX_EXCEEDS_NATIVE",
                                model,
                                provider_id,
                                LimitField::Context,
                                value,
                                basis,
                                caveat,
                            ));
                        }
                    }
                }
            }

            // Exceeds Modelfile num_ctx when the running value is unknown.
            if evidence.running_ctx.is_none() {
                if let Some(mf_ctx) = evidence.modelfile_num_ctx {
                    if ctx > mf_ctx {
                        let f = Finding::new(
                            "CTX_EXCEEDS_MODELFILENUMCTX",
                            Severity::Medium,
                            "Configured context exceeds the model's Modelfile num_ctx",
                            format!(
                                "OpenCode limit.context is {ctx}, while the Modelfile/parameters \
                                 declare num_ctx {mf_ctx} for '{sent}'. The live allocation was not \
                                 visible via /api/ps (older Ollama or model not loaded), so verify \
                                 the running value."
                            ),
                        )
                        .with_evidence(evidence_json.clone())
                        .remediation_step(format!(
                            "Either lower limit.context to {mf_ctx}, or raise num_ctx in the \
                             Modelfile and recreate/reload the model."
                        ));
                        findings.push(f);
                        if context_fix.is_none() {
                            context_correction = Some(mf_ctx);
                            context_fix = Some(make_limit_fix(
                                "CTX_EXCEEDS_MODELFILENUMCTX",
                                model,
                                provider_id,
                                LimitField::Context,
                                mf_ctx,
                                crate::model::ValueBasis::ModelfileNumCtx,
                                None,
                            ));
                        }
                    }
                }
            }

            // Under-utilization (safe direction).
            if let Some(run_ctx) = evidence.running_ctx {
                if ctx < run_ctx {
                    findings.push(
                        Finding::new(
                            "CTX_UNDERUTILIZED",
                            Severity::Low,
                            "OpenCode context is smaller than the Ollama allocation",
                            format!(
                                "OpenCode limit.context is {ctx} while Ollama has {run_ctx} \
                                 tokens allocated for '{sent}'. This is safe but leaves context \
                                 unused; raise the OpenCode limit if you need longer sessions."
                            ),
                        )
                        .with_evidence(evidence_json.clone())
                        .remediation_step(
                            "If longer context is desired, raise limit.context up to the running \
                             allocation (and the native window).",
                        ),
                    );
                }
            }

            // Small-context heuristic for agentic/tool workflows.
            if ctx <= 8192
                && (model.tools_declared == Some(true)
                    || installed
                        .map(|m| m.capabilities.iter().any(|c| c == "tools"))
                        .unwrap_or(false))
            {
                findings.push(
                    Finding::new(
                        "CTX_SMALL_FOR_AGENTIC",
                        Severity::Low,
                        "Small context budget for an agentic coding workflow",
                        format!(
                            "limit.context is only {ctx} for a tool-capable model. Coding agents \
                             accumulate file contents, tool output and conversation history \
                             quickly; aggressive auto-compaction or early truncation is likely. \
                             This is a heuristic, not a model limit."
                        ),
                    )
                    .with_evidence(evidence_json.clone())
                    .remediation_step(
                        "Check actual memory/VRAM headroom and the model's native window, then \
                         consider a larger num_ctx and matching limit.context if the hardware \
                         supports it.",
                    ),
                );
            }
        }
    }

    // Attach the single context fix to the most actionable context finding.
    if let Some(fix) = context_fix {
        let preferred = [
            "CTX_EXCEEDS_RUNNING",
            "CTX_LIMIT_MISSING",
            "CTX_EXCEEDS_NATIVE",
            "CTX_EXCEEDS_MODELFILENUMCTX",
        ];
        let target_id = preferred
            .iter()
            .copied()
            .find(|id| findings.iter().any(|f| f.id == *id));
        if let Some(id) = target_id {
            if let Some(finding) = findings.iter_mut().find(|f| f.id == id) {
                finding.fixes.push(fix);
            }
        }
    }

    // ---- Input limit --------------------------------------------------
    match oc_input {
        None => {
            let mut f = Finding::new(
                "INPUT_LIMIT_MISSING",
                Severity::Low,
                "No explicit input token limit",
                format!(
                    "Model '{}' has no limit.input. OpenCode derives the usable input budget \
                     from context/output and compaction settings, but an explicit value avoids \
                     ambiguity across versions.",
                    model.key
                ),
            )
            .with_evidence(evidence_json.clone())
            .remediation_step(
                "Set limit.input to the maximum prompt tokens you want OpenCode to plan for \
                 (context minus reserved output is a conservative choice).",
            );
            // Derive from the corrected context when a context fix is also
            // proposed, so applying all fixes together stays internally
            // consistent.
            let derivation_ctx = context_correction.or(oc_ctx);
            if let (Some(ctx), Some(out)) = (derivation_ctx, oc_output) {
                if ctx > out {
                    let input = ctx - out;
                    f = f.with_fix(make_limit_fix(
                        "INPUT_LIMIT_MISSING",
                        model,
                        provider_id,
                        LimitField::Input,
                        input,
                        crate::model::ValueBasis::DerivedFromLimits,
                        Some(
                            "Derived as context - output using the effective (possibly \
                             corrected) context value; adjust if the provider documents a \
                             separate input maximum."
                                .to_string(),
                        ),
                    ));
                }
            }
            findings.push(f);
        }
        Some(input) => {
            if let Some(ctx) = oc_ctx {
                if input > ctx {
                    findings.push(
                        Finding::new(
                            "INPUT_EXCEEDS_CONTEXT",
                            Severity::High,
                            "limit.input exceeds limit.context",
                            format!(
                                "limit.input ({input}) is larger than limit.context ({ctx}); the \
                                 input budget cannot exceed the total window."
                            ),
                        )
                        .with_evidence(evidence_json.clone())
                        .remediation_step(
                            "Set limit.input to a value below limit.context, reserving room for \
                             output (e.g. context - output).",
                        ),
                    );
                } else if let Some(out) = oc_output {
                    if input.saturating_add(out) > ctx {
                        findings.push(
                            Finding::new(
                                "LIMITS_INCONSISTENT",
                                Severity::Medium,
                                "input + output exceed context",
                                format!(
                                    "limit.input ({input}) + limit.output ({out}) = {} exceeds \
                                     limit.context ({ctx}). Requests may overflow once the model \
                                     generates its full output budget.",
                                    input + out
                                ),
                            )
                            .with_evidence(evidence_json.clone())
                            .remediation_step(
                                "Reduce input or output so their sum stays below context, or \
                                 raise context if the model and Ollama allocation allow it.",
                            ),
                        );
                    }
                }
            }
        }
    }

    // ---- Output limit -------------------------------------------------
    if let Some(out) = oc_output {
        if let Some(ctx) = oc_ctx {
            if out >= ctx {
                findings.push(
                    Finding::new(
                        "OUTPUT_INVALID",
                        Severity::High,
                        "Output limit is not smaller than context",
                        format!(
                            "limit.output ({out}) must be strictly smaller than limit.context \
                             ({ctx}); otherwise no room remains for input."
                        ),
                    )
                    .with_evidence(evidence_json.clone())
                    .remediation_step(
                        "Set limit.output to a value well below limit.context (e.g. 2048-8192 for \
                         coding agents).",
                    ),
                );
            }
        }
    } else {
        findings.push(
            Finding::new(
                "OUTPUT_LIMIT_MISSING",
                Severity::Low,
                "No explicit output token limit",
                format!(
                    "Model '{}' has no limit.output. OpenCode will use catalog/provider defaults; \
                     setting an explicit value prevents unexpectedly large generations from \
                     consuming the context window.",
                    model.key
                ),
            )
            .with_evidence(evidence_json)
            .remediation_step(
                "Set limit.output to a safe generation budget (commonly 2048-8192 for coding \
                 agents), respecting the model's documented maximum.",
            ),
        );
    }

    findings
}
