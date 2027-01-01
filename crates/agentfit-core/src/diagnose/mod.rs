//! Diagnostic rule engine.
//!
//! Rules are pure-ish functions over collected facts. They never mutate
//! configuration; repair planning lives in [`crate::fix`].

pub mod context;
pub mod evidence;
pub mod limits;
pub mod provider;
pub mod system;
pub mod toolcall;

use crate::model::EnvironmentInfo;
use crate::model::{Finding, Severity};
use crate::ollama::types::{OllamaReport, ToolTestReport};
use crate::opencode::config::OpenCodeAnalysis;

/// Run every diagnostic rule and return findings sorted by severity.
pub fn run_rules(
    env: &EnvironmentInfo,
    config: &OpenCodeAnalysis,
    ollama: &OllamaReport,
    tool_test: Option<&ToolTestReport>,
) -> Vec<Finding> {
    let mut findings = Vec::new();

    findings.extend(system::check_installation(config));
    findings.extend(system::check_ollama(ollama));
    findings.extend(context::context_allocation_findings(ollama));
    findings.extend(system::check_memory(env, ollama));
    findings.extend(provider::check_providers(config, ollama));
    findings.extend(system::check_compaction(config, ollama));

    if let Some(test) = tool_test {
        findings.push(system::tool_test_finding(test));
    }

    dedupe_and_sort(&mut findings);
    findings
}

/// Remove exact duplicates and sort by severity (high first), then id/target.
pub fn dedupe_and_sort(findings: &mut Vec<Finding>) {
    findings.sort_by(|a, b| {
        b.severity
            .rank()
            .cmp(&a.severity.rank())
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| {
                let at = a.target.as_ref().map(|t| t.pointer.as_str()).unwrap_or("");
                let bt = b.target.as_ref().map(|t| t.pointer.as_str()).unwrap_or("");
                at.cmp(bt)
            })
    });

    let mut seen = std::collections::HashSet::new();
    findings.retain(|f| {
        let key = format!(
            "{}|{}|{}|{}",
            f.id,
            f.message,
            f.target
                .as_ref()
                .map(|t| t.file.display().to_string())
                .unwrap_or_default(),
            f.target
                .as_ref()
                .map(|t| t.pointer.clone())
                .unwrap_or_default()
        );
        seen.insert(key)
    });
}

/// Count findings at or above a severity (used for exit codes).
pub fn count_at_least(findings: &[Finding], threshold: Severity) -> usize {
    findings
        .iter()
        .filter(|f| f.severity.rank() >= threshold.rank())
        .count()
}
