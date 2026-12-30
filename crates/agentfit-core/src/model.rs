//! Stable report schema shared by the text and JSON renderers.
//!
//! The JSON output of `agentfit doctor --json` follows `SCHEMA_VERSION`.
//! Fields are additive within a major version; enum values are stable
//! snake_case strings.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ollama::types::{OllamaReport, ToolTestReport};
use crate::opencode::config::OpenCodeAnalysis;

/// Version of the machine-readable report schema.
pub const SCHEMA_VERSION: &str = "1.0.0";

/// Severity ordering used by renderers and exit-code policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

impl Severity {
    /// Numeric rank; higher means more severe.
    pub fn rank(self) -> u8 {
        match self {
            Severity::Info => 0,
            Severity::Low => 1,
            Severity::Medium => 2,
            Severity::High => 3,
            Severity::Critical => 4,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Critical => "critical",
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
            Severity::Info => "info",
        }
    }

    /// Upper-case label for the text renderer.
    pub fn label(self) -> &'static str {
        match self {
            Severity::Critical => "CRITICAL",
            Severity::High => "HIGH",
            Severity::Medium => "MEDIUM",
            Severity::Low => "LOW",
            Severity::Info => "INFO",
        }
    }
}

/// A precise location inside an OpenCode configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigTarget {
    pub file: PathBuf,
    /// JSON-pointer-like path, e.g. `/provider/ollama/models/foo/limit/context`.
    pub pointer: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub model: Option<String>,
}

/// Which token-limit field a fix proposal touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitField {
    Context,
    Input,
    Output,
}

impl LimitField {
    pub fn as_str(self) -> &'static str {
        match self {
            LimitField::Context => "context",
            LimitField::Input => "input",
            LimitField::Output => "output",
        }
    }
}

/// Where a proposed numeric value came from. We never invent capacities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueBasis {
    /// Observed in `/api/ps` `context_length` (actual allocation).
    RunningContext,
    /// Parsed from the model's Modelfile/parameters `num_ctx`.
    ModelfileNumCtx,
    /// Native architecture context from `/api/show` `model_info`.
    NativeContext,
    /// Derived arithmetically from the user's own configured limits.
    DerivedFromLimits,
}

impl ValueBasis {
    pub fn as_str(self) -> &'static str {
        match self {
            ValueBasis::RunningContext => "running context (/api/ps)",
            ValueBasis::ModelfileNumCtx => "Modelfile num_ctx",
            ValueBasis::NativeContext => "native model context (/api/show)",
            ValueBasis::DerivedFromLimits => "derived from existing limits",
        }
    }
}

/// A safe, reviewable configuration edit proposed by the diagnostic engine.
///
/// One proposal sets exactly one leaf value. The fix planner groups proposals
/// by file and turns them into surgical text edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixProposal {
    pub rule_id: String,
    pub file: PathBuf,
    /// Path of object keys from the config root to the target leaf.
    pub path: Vec<String>,
    pub field: LimitField,
    pub value: u64,
    pub basis: ValueBasis,
    /// Human-readable caveat shown in dry-run output (e.g. Ollama-side action).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub caveat: Option<String>,
}

/// One diagnostic finding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    /// Stable rule identifier, e.g. `CTX_EXCEEDS_RUNNING`.
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub message: String,
    /// Concrete, ordered remediation steps.
    pub remediation: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub evidence: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub target: Option<ConfigTarget>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub fixes: Vec<FixProposal>,
}

impl Finding {
    pub fn new(
        id: impl Into<String>,
        severity: Severity,
        title: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            severity,
            title: title.into(),
            message: message.into(),
            remediation: Vec::new(),
            evidence: None,
            target: None,
            fixes: Vec::new(),
        }
    }

    pub fn remediation_step(mut self, step: impl Into<String>) -> Self {
        self.remediation.push(step.into());
        self
    }

    pub fn remediation_steps(mut self, steps: &[impl AsRef<str>]) -> Self {
        self.remediation
            .extend(steps.iter().map(|s| s.as_ref().to_string()));
        self
    }

    pub fn with_evidence(mut self, evidence: serde_json::Value) -> Self {
        self.evidence = Some(evidence);
        self
    }

    pub fn with_target(mut self, target: ConfigTarget) -> Self {
        self.target = Some(target);
        self
    }

    pub fn with_fix(mut self, fix: FixProposal) -> Self {
        self.fixes.push(fix);
        self
    }

    pub fn with_fixes(mut self, fixes: Vec<FixProposal>) -> Self {
        self.fixes.extend(fixes);
        self
    }
}

/// Host environment facts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentInfo {
    pub os: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os_version: Option<String>,
    pub arch: String,
    pub logical_cpu_cores: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physical_cpu_cores: Option<usize>,
    pub total_memory_bytes: u64,
    pub available_memory_bytes: u64,
}

/// Aggregated counts and overall status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub info: usize,
    /// Number of findings carrying at least one safe fix proposal.
    pub fixable_findings: usize,
    /// `ok` when no high/critical findings, `problems` otherwise.
    pub status: String,
}

/// The complete doctor report. This is the stable JSON document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub schema_version: String,
    pub agentfit_version: String,
    /// UTC timestamp in RFC 3339 format.
    pub generated_at: String,
    pub command: String,
    pub environment: EnvironmentInfo,
    pub opencode: OpenCodeAnalysis,
    pub ollama: OllamaReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_test: Option<ToolTestReport>,
    pub findings: Vec<Finding>,
    pub notices: Vec<String>,
    pub summary: ReportSummary,
}

impl DoctorReport {
    /// Recompute the summary from the findings list.
    pub fn summarize(findings: &[Finding]) -> ReportSummary {
        let mut summary = ReportSummary {
            critical: 0,
            high: 0,
            medium: 0,
            low: 0,
            info: 0,
            fixable_findings: 0,
            status: "ok".to_string(),
        };
        for f in findings {
            match f.severity {
                Severity::Critical => summary.critical += 1,
                Severity::High => summary.high += 1,
                Severity::Medium => summary.medium += 1,
                Severity::Low => summary.low += 1,
                Severity::Info => summary.info += 1,
            }
            if !f.fixes.is_empty() {
                summary.fixable_findings += 1;
            }
        }
        if summary.critical > 0 || summary.high > 0 {
            summary.status = "problems".to_string();
        } else if summary.medium > 0 || summary.low > 0 {
            summary.status = "warnings".to_string();
        }
        summary
    }
}

/// Render a path vector as a JSON-pointer-like string.
pub fn pointer_string(path: &[String]) -> String {
    if path.is_empty() {
        return "/".to_string();
    }
    let mut out = String::new();
    for segment in path {
        out.push('/');
        for ch in segment.chars() {
            match ch {
                '~' => out.push_str("~0"),
                '/' => out.push_str("~1"),
                _ => out.push(ch),
            }
        }
    }
    out
}
