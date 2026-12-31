//! Evidence-based explanation of Ollama context allocation.
//!
//! Answers, per installed model:
//! - the native architecture window,
//! - any explicit Modelfile `num_ctx`,
//! - the actual running allocation (`/api/ps`),
//! - why the running value is what it is (Ollama's default is 4096 when no
//!   override exists),
//! - a rough fp16 KV-cache memory estimate,
//! - whether raising the allocation looks safe, uncertain or constrained.
//!
//! AgentFit never changes Ollama settings; this module only produces facts
//! and manual instructions.

use serde_json::json;

use crate::identity::ollama_names_match;
use crate::model::EnvironmentInfo;
use crate::model::{Finding, Severity};
use crate::ollama::types::{
    ContextFacts, ContextIncreaseAssessment, ContextMemory, ModelArch, OllamaModelReport,
    OllamaReport, OllamaRunningReport,
};
/// Ollama's historical built-in default `num_ctx` when neither the Modelfile
/// nor the request sets one. The authoritative *effective* value is always the
/// observed `/api/ps` `context_length`; this constant only explains the common
/// 4096 case.
pub const OLLAMA_DEFAULT_NUM_CTX: u64 = 4096;

/// Standard caveat attached to every context/memory estimate.
pub const ESTIMATE_DISCLAIMER: &str = "Heuristic estimate, not a guarantee. The native context \
     window is a hard architecture ceiling, NOT a recommended or automatically achievable setting; \
     whether a larger num_ctx is stable depends on KV-cache quantization, GPU/CPU memory bandwidth, \
     compute speed and model behavior. The fp16 KV figure is an upper bound, and 'probably safe' \
     refers only to rough memory headroom.";

/// Estimated fp16 KV-cache bytes per token for a transformer architecture.
///
/// Formula: `2 (K and V) × layers × kv_heads × head_dim × 2 bytes`.
/// GQA models use the (smaller) KV head count. This is an upper-bound
/// estimate: Ollama/llama.cpp may use KV quantization or other reductions.
pub fn kv_bytes_per_token(arch: &ModelArch) -> Option<u64> {
    let layers = arch.block_count?;
    let kv_heads = arch.kv_heads?;
    let head_dim = arch.head_dim?;
    Some(
        2u64.saturating_mul(layers)
            .saturating_mul(kv_heads)
            .saturating_mul(head_dim)
            .saturating_mul(2),
    )
}

fn find_running<'a>(
    running: &'a [OllamaRunningReport],
    name: &str,
) -> Option<&'a OllamaRunningReport> {
    running.iter().find(|r| ollama_names_match(&r.name, name))
}

/// Build the context facts for one installed model.
pub fn build_context_facts(
    model: &OllamaModelReport,
    running: Option<&OllamaRunningReport>,
    env: &EnvironmentInfo,
) -> ContextFacts {
    let native = model.native_context;
    let modelfile_num_ctx = model.modelfile_num_ctx;
    let running_context = running.and_then(|r| r.allocated_context);
    let size_vram = running.and_then(|r| r.size_vram_bytes);
    let fully_cpu = size_vram == Some(0);

    // Determine why the current allocation has its value.
    let (allocation_source, effective_configured) = if modelfile_num_ctx.is_some() {
        ("modelfile_num_ctx".to_string(), modelfile_num_ctx)
    } else if let Some(run_ctx) = running_context {
        if run_ctx == OLLAMA_DEFAULT_NUM_CTX {
            (
                "ollama_default_confirmed_by_ps".to_string(),
                Some(OLLAMA_DEFAULT_NUM_CTX),
            )
        } else {
            // A non-default running value without a Modelfile entry usually
            // means a per-request options.num_ctx or a server default change.
            ("running_only".to_string(), Some(run_ctx))
        }
    } else {
        ("unknown".to_string(), None)
    };

    let kv_per_token = model.arch.as_ref().and_then(kv_bytes_per_token);
    let kv_native = match (kv_per_token, native) {
        (Some(per), Some(ctx)) => Some(per.saturating_mul(ctx)),
        _ => None,
    };
    let kv_running = match (kv_per_token, running_context) {
        (Some(per), Some(ctx)) => Some(per.saturating_mul(ctx)),
        _ => None,
    };

    // The context we would advise reaching: the native window.
    let target = native;
    let baseline = running_context
        .or(modelfile_num_ctx)
        .or(effective_configured);
    let delta = match (target, baseline) {
        (Some(t), Some(b)) if t > b => Some(t - b),
        _ => None,
    };
    let extra_kv = match (kv_per_token, delta) {
        (Some(per), Some(d)) => Some(per.saturating_mul(d)),
        _ => None,
    };

    let memory = ContextMemory {
        model_size_bytes: model.size_bytes,
        size_vram_bytes: size_vram,
        system_total_memory_bytes: env.total_memory_bytes,
        system_available_memory_bytes: env.available_memory_bytes,
        fully_cpu,
    };

    let mut reasons = Vec::new();
    let assessment = assess(
        native,
        baseline,
        kv_per_token,
        extra_kv,
        fully_cpu,
        size_vram,
        env.available_memory_bytes,
        &mut reasons,
    );

    let explanation = build_explanation(
        model,
        native,
        modelfile_num_ctx,
        running_context,
        &allocation_source,
        kv_per_token,
    );

    let recommended_action = "AgentFit does not change Ollama settings. To raise the \
         allocation durably, create a custom Modelfile with `PARAMETER num_ctx <tokens>` and \
         `ollama create`, or pass `options.num_ctx` per request; then restart/reload the model. \
         Re-run `agentfit doctor` to confirm the new /api/ps context."
        .to_string();

    ContextFacts {
        native_context: native,
        modelfile_num_ctx,
        running_context,
        ollama_default_num_ctx: OLLAMA_DEFAULT_NUM_CTX,
        allocation_source,
        explanation,
        kv_bytes_per_token_fp16: kv_per_token,
        kv_bytes_native_fp16: kv_native,
        kv_bytes_running_fp16: kv_running,
        extra_kv_bytes_to_native_fp16: extra_kv,
        memory,
        increase_assessment: assessment,
        increase_reasons: reasons,
        estimate_disclaimer: ESTIMATE_DISCLAIMER.to_string(),
        recommended_action,
    }
}

#[allow(clippy::too_many_arguments)]
fn assess(
    native: Option<u64>,
    baseline: Option<u64>,
    kv_per_token: Option<u64>,
    extra_kv: Option<u64>,
    fully_cpu: bool,
    size_vram: Option<u64>,
    available_ram: u64,
    reasons: &mut Vec<String>,
) -> ContextIncreaseAssessment {
    let (Some(native), Some(baseline)) = (native, baseline) else {
        reasons.push(
            "Native context or current allocation is unknown; cannot assess memory safety."
                .to_string(),
        );
        return ContextIncreaseAssessment::Uncertain;
    };
    if baseline >= native {
        reasons.push("Current allocation already reaches the native window.".to_string());
        return ContextIncreaseAssessment::NotApplicable;
    }
    let (Some(_per), Some(extra)) = (kv_per_token, extra_kv) else {
        reasons.push(
            "Architecture KV parameters are incomplete; memory cost cannot be estimated."
                .to_string(),
        );
        return ContextIncreaseAssessment::Uncertain;
    };

    let gib = |b: u64| format!("{:.2} GiB", b as f64 / (1024.0 * 1024.0 * 1024.0));

    if fully_cpu {
        reasons.push(format!(
            "Model is 100% CPU-offloaded (size_vram=0); the ~{} extra KV cache comes from system RAM.",
            gib(extra)
        ));
        // Conservative: keep extra KV under half of currently available RAM.
        if extra.saturating_mul(2) <= available_ram {
            reasons.push(format!(
                "Heuristic memory estimate: ~{} extra KV fits within available RAM (~{}); this is \
                 rough headroom only, not a guarantee of stability or speed.",
                gib(extra),
                gib(available_ram)
            ));
            reasons.push(
                "CPU inference at larger context is slower; verify latency and model quality in a \
                 real session before raising num_ctx."
                    .to_string(),
            );
            ContextIncreaseAssessment::ProbablySafe
        } else if extra <= available_ram.saturating_mul(9) / 10 {
            reasons.push(format!(
                "Extra KV ({}) is close to available RAM ({}); possible with swap but may be slow.",
                gib(extra),
                gib(available_ram)
            ));
            ContextIncreaseAssessment::Uncertain
        } else {
            reasons.push(format!(
                "Extra KV ({}) exceeds conservative headroom over available RAM ({}).",
                gib(extra),
                gib(available_ram)
            ));
            ContextIncreaseAssessment::MemoryConstrained
        }
    } else {
        reasons.push(format!(
            "Model has VRAM residency (size_vram={:?}); Ollama places KV cache on the GPU, but \
             free VRAM is not exposed via /api/ps, so GPU headroom cannot be verified.",
            size_vram
        ));
        reasons.push(format!(
            "Estimated extra fp16 KV to native window: {}; confirm with GPU memory tools and `ollama ps`.",
            gib(extra)
        ));
        ContextIncreaseAssessment::Uncertain
    }
}

fn build_explanation(
    model: &OllamaModelReport,
    native: Option<u64>,
    modelfile_num_ctx: Option<u64>,
    running_context: Option<u64>,
    source: &str,
    kv_per_token: Option<u64>,
) -> String {
    let mut parts = Vec::new();
    parts.push(format!(
        "{} reports a native context window of {} tokens.",
        model.name,
        native
            .map(|n| n.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    ));
    match modelfile_num_ctx {
        Some(n) => parts.push(format!("Its Modelfile/parameters set num_ctx={n}.")),
        None => parts.push(
            "Its Modelfile sets no num_ctx, so Ollama loads it with the server default \
             (typically 4096 tokens)."
                .to_string(),
        ),
    }
    if let Some(run) = running_context {
        parts.push(format!(
            "The live /api/ps allocation is {run} tokens (source: {source})."
        ));
    } else {
        parts.push("The model is not currently loaded, so the live allocation is unobserved; the default applies at load time.".to_string());
    }
    if let Some(per) = kv_per_token {
        parts.push(format!(
            "Estimated fp16 KV cache is ~{per} bytes/token for this architecture."
        ));
    }
    parts.join(" ")
}

/// Join running models and attach [`ContextFacts`] to every installed model.
pub fn enrich_report_context(report: &mut OllamaReport, env: &EnvironmentInfo) {
    for model in &mut report.models {
        let running = find_running(&report.running, &model.name);
        model.context = Some(build_context_facts(model, running, env));
    }
}

/// One explanatory finding per model whose live allocation is below its
/// native window. This explains the Ollama side; OpenCode limit mismatches are
/// reported separately by the limit rules.
pub fn context_allocation_findings(report: &OllamaReport) -> Vec<Finding> {
    let mut findings = Vec::new();
    for model in &report.models {
        let Some(facts) = model.context.as_ref() else {
            continue;
        };
        let (Some(native), Some(running)) = (facts.native_context, facts.running_context) else {
            continue;
        };
        if running >= native {
            continue;
        }

        let assessment = match facts.increase_assessment {
            ContextIncreaseAssessment::ProbablySafe => "probably safe with available RAM",
            ContextIncreaseAssessment::Uncertain => "uncertain (GPU/VRAM or evidence gap)",
            ContextIncreaseAssessment::MemoryConstrained => "memory constrained",
            ContextIncreaseAssessment::NotApplicable => "not applicable",
        };

        let mut finding = Finding::new(
            "OLLAMA_CONTEXT_ALLOCATION",
            Severity::Info,
            "Ollama allocates less context than the model's native window",
            format!(
                "{}: native {native} tokens but the live allocation is {running} tokens. {}",
                model.name, facts.explanation
            ),
        )
        .with_evidence(json!({
            "model": model.name,
            "native_context": native,
            "running_context": running,
            "modelfile_num_ctx": facts.modelfile_num_ctx,
            "allocation_source": facts.allocation_source,
            "kv_bytes_per_token_fp16": facts.kv_bytes_per_token_fp16,
            "extra_kv_bytes_to_native_fp16": facts.extra_kv_bytes_to_native_fp16,
            "increase_assessment": assessment,
            "increase_reasons": facts.increase_reasons,
            "size_vram_bytes": facts.memory.size_vram_bytes,
            "system_available_memory_bytes": facts.memory.system_available_memory_bytes,
        }))
        .remediation_step(facts.recommended_action.clone());

        for reason in &facts.increase_reasons {
            finding = finding.remediation_step(reason.clone());
        }
        findings.push(finding);
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ollama::types::OllamaRunningReport;

    fn env() -> EnvironmentInfo {
        EnvironmentInfo {
            os: "linux".into(),
            os_version: None,
            arch: "x86_64".into(),
            logical_cpu_cores: 12,
            physical_cpu_cores: Some(6),
            total_memory_bytes: 16 * 1024_u64.pow(3),
            available_memory_bytes: 5 * 1024_u64.pow(3),
        }
    }

    fn qwen_arch() -> ModelArch {
        ModelArch {
            architecture: Some("qwen2".into()),
            block_count: Some(36),
            attention_heads: Some(16),
            kv_heads: Some(2),
            embedding_length: Some(2048),
            head_dim: Some(128),
        }
    }

    fn model() -> OllamaModelReport {
        OllamaModelReport {
            name: "qwen2.5-coder:3b".into(),
            digest: None,
            size_bytes: Some(2_168_360_795),
            family: Some("qwen2".into()),
            parameter_size: Some("3.1B".into()),
            quantization: Some("Q4_K_M".into()),
            capabilities: vec!["completion".into(), "tools".into()],
            native_context: Some(32768),
            modelfile_num_ctx: None,
            arch: Some(qwen_arch()),
            context: None,
            details_available: true,
            show_error: None,
        }
    }

    fn running(ctx: u64, vram: u64) -> OllamaRunningReport {
        OllamaRunningReport {
            name: "qwen2.5-coder:3b".into(),
            size_vram_bytes: Some(vram),
            expires_at: None,
            allocated_context: Some(ctx),
            context_source: "api_ps_context_length".into(),
        }
    }

    #[test]
    fn kv_estimate_matches_qwen_architecture() {
        // 2*36*2*128*2 = 36864 bytes/token.
        assert_eq!(kv_bytes_per_token(&qwen_arch()), Some(36_864));
    }

    #[test]
    fn explains_default_4096_and_assesses_cpu_increase() {
        let m = model();
        let r = running(4096, 0);
        let facts = build_context_facts(&m, Some(&r), &env());
        assert_eq!(facts.allocation_source, "ollama_default_confirmed_by_ps");
        assert_eq!(facts.running_context, Some(4096));
        assert_eq!(facts.native_context, Some(32768));
        // delta 28672 * 36864 ≈ 1.056 GiB
        let extra = facts.extra_kv_bytes_to_native_fp16.unwrap();
        assert!(extra > 1_000_000_000 && extra < 1_200_000_000);
        // ~1 GiB extra vs 5 GiB available -> safe.
        assert_eq!(
            facts.increase_assessment,
            ContextIncreaseAssessment::ProbablySafe
        );
        assert!(facts.explanation.contains("4096"));
    }

    #[test]
    fn gpu_residency_is_uncertain() {
        let m = model();
        let r = running(4096, 3_000_000_000);
        let facts = build_context_facts(&m, Some(&r), &env());
        assert_eq!(
            facts.increase_assessment,
            ContextIncreaseAssessment::Uncertain
        );
    }

    #[test]
    fn tight_ram_is_constrained() {
        let mut e = env();
        e.available_memory_bytes = 400 * 1024 * 1024; // 400 MiB
        let m = model();
        let r = running(4096, 0);
        let facts = build_context_facts(&m, Some(&r), &e);
        assert_eq!(
            facts.increase_assessment,
            ContextIncreaseAssessment::MemoryConstrained
        );
    }

    #[test]
    fn modelfile_num_ctx_is_the_source_when_present() {
        let mut m = model();
        m.modelfile_num_ctx = Some(16384);
        let r = running(16384, 0);
        let facts = build_context_facts(&m, Some(&r), &env());
        assert_eq!(facts.allocation_source, "modelfile_num_ctx");
        assert_eq!(
            facts.increase_assessment,
            ContextIncreaseAssessment::ProbablySafe
        );
    }

    #[test]
    fn disclaimer_frames_estimate_as_heuristic_not_guarantee() {
        let m = model();
        let r = running(4096, 0);
        let facts = build_context_facts(&m, Some(&r), &env());
        let text = facts.estimate_disclaimer.to_ascii_lowercase();
        assert!(text.contains("heuristic"));
        assert!(text.contains("not a guarantee"));
        assert!(text.contains("ceiling"));
        // The assessment reason must not promise safety.
        let reasons = facts.increase_reasons.join(" ").to_ascii_lowercase();
        assert!(reasons.contains("heuristic"));
        assert!(!reasons.contains("guaranteed safe"));
    }

    #[test]
    fn missing_evidence_is_uncertain() {
        let mut m = model();
        m.native_context = None;
        let facts = build_context_facts(&m, None, &env());
        assert_eq!(
            facts.increase_assessment,
            ContextIncreaseAssessment::Uncertain
        );
        assert_eq!(facts.allocation_source, "unknown");
    }

    #[test]
    fn enrich_attaches_to_each_model() {
        let mut report = OllamaReport {
            reachable: true,
            tags_available: true,
            base_url: "http://x".into(),
            version: None,
            models: vec![model()],
            running: vec![running(4096, 0)],
            errors: vec![],
        };
        enrich_report_context(&mut report, &env());
        assert!(report.models[0].context.is_some());
    }
}
