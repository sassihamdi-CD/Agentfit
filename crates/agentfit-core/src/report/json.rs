//! Stable JSON rendering. The schema is documented in docs/JSON_SCHEMA.md.

use crate::fix::{ApplyReport, FixPlan};
use crate::model::DoctorReport;
use crate::ollama::types::ToolTestReport;

/// Pretty-print the doctor report.
pub fn render_doctor_json(report: &DoctorReport) -> String {
    serde_json::to_string_pretty(report)
        .unwrap_or_else(|e| format!(r#"{{"schema_version":"1.0.0","render_error":"{e}"}}"#))
}

/// Pretty-print a standalone tool test report.
pub fn render_test_json(report: &ToolTestReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|e| format!(r#"{{"render_error":"{e}"}}"#))
}

/// JSON representation of a fix plan.
pub fn render_fix_plan_json(plan: &FixPlan) -> String {
    serde_json::to_string_pretty(plan).unwrap_or_else(|e| format!(r#"{{"render_error":"{e}"}}"#))
}

/// JSON representation of an apply result.
pub fn render_apply_json(result: &ApplyReport) -> String {
    serde_json::to_string_pretty(result).unwrap_or_else(|e| format!(r#"{{"render_error":"{e}"}}"#))
}
