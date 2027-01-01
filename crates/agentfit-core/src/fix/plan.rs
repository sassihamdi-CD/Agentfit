//! Builds a safe, reviewable repair plan from a doctor report's fix proposals.
//!
//! The planner never writes. It reads the current files, replays each leaf
//! edit sequentially, validates the result parses, and produces a unified diff.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use super::diff::unified_diff;
use super::edit::{apply_edits, plan_leaf_edit};
use crate::model::{DoctorReport, FixProposal};
use crate::opencode::jsonc::parse_jsonc;

/// One concrete leaf change within a file.
#[derive(Debug, Clone, Serialize)]
pub struct PlannedChange {
    pub rule_id: String,
    pub pointer: String,
    pub field: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_value: Option<u64>,
    pub new_value: u64,
    pub basis: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caveat: Option<String>,
}

/// All planned changes for one file.
#[derive(Debug, Clone, Serialize)]
pub struct FilePlan {
    pub file: PathBuf,
    pub original: String,
    pub proposed: String,
    pub changes: Vec<PlannedChange>,
    pub diff: String,
}

/// Why a file or proposal was skipped.
#[derive(Debug, Clone, Serialize)]
pub struct SkippedItem {
    pub file: Option<PathBuf>,
    pub reason: String,
}

/// The complete repair plan.
#[derive(Debug, Clone, Default, Serialize)]
pub struct FixPlan {
    pub files: Vec<FilePlan>,
    pub skipped: Vec<SkippedItem>,
    pub total_changes: usize,
}

impl FixPlan {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// Read a u64 value at an object-key path, if present.
fn existing_u64(root: &Value, path: &[String]) -> Option<u64> {
    let mut current = root;
    for segment in path {
        current = current.as_object()?.get(segment)?;
    }
    current.as_u64()
}

/// Group and build the plan from a doctor report.
pub fn build_plan(report: &DoctorReport) -> FixPlan {
    let mut plan = FixPlan::default();

    // Surface unparseable/missing configs as skipped even when they produce no
    // fix proposals, so `fix` never silently ignores a broken file.
    for error in &report.opencode.parse_errors {
        plan.skipped.push(SkippedItem {
            file: Some(error.file.clone()),
            reason: format!(
                "not eligible for automatic repair: {} (line {}, col {})",
                error.message, error.line, error.column
            ),
        });
    }

    // file -> proposals (dedup by path, deterministic order).
    let mut grouped: BTreeMap<PathBuf, BTreeMap<Vec<String>, FixProposal>> = BTreeMap::new();
    for finding in &report.findings {
        for fix in &finding.fixes {
            grouped
                .entry(fix.file.clone())
                .or_default()
                .entry(fix.path.clone())
                .or_insert_with(|| fix.clone());
        }
    }

    for (file, by_path) in grouped {
        let proposals: Vec<FixProposal> = by_path.into_values().collect();

        let original = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) => {
                plan.skipped.push(SkippedItem {
                    file: Some(file),
                    reason: format!("could not read file: {e}"),
                });
                continue;
            }
        };

        // Never rewrite a file we cannot parse.
        if let Err(e) = parse_jsonc(&original) {
            plan.skipped.push(SkippedItem {
                file: Some(file),
                reason: format!("refusing to edit unparseable JSONC: {e}"),
            });
            continue;
        }

        let mut current = original.clone();
        let mut changes = Vec::new();
        let mut file_failed = false;

        for proposal in proposals {
            let old_value = parse_jsonc(&current)
                .ok()
                .and_then(|v| existing_u64(&v, &proposal.path));

            let edit = match plan_leaf_edit(&current, &proposal.path, &proposal.value.to_string()) {
                Ok(edit) => edit,
                Err(e) => {
                    plan.skipped.push(SkippedItem {
                        file: Some(file.clone()),
                        reason: format!(
                            "could not plan edit at {}: {e}",
                            crate::model::pointer_string(&proposal.path)
                        ),
                    });
                    file_failed = true;
                    break;
                }
            };
            current = apply_edits(&current, &[edit]);

            changes.push(PlannedChange {
                rule_id: proposal.rule_id.clone(),
                pointer: crate::model::pointer_string(&proposal.path),
                field: proposal.field.as_str().to_string(),
                old_value,
                new_value: proposal.value,
                basis: proposal.basis.as_str().to_string(),
                caveat: proposal.caveat.clone(),
            });
        }

        if file_failed {
            continue;
        }

        // Validate the resulting document.
        if let Err(e) = parse_jsonc(&current) {
            plan.skipped.push(SkippedItem {
                file: Some(file.clone()),
                reason: format!("planned result did not parse, discarding edits: {e}"),
            });
            continue;
        }

        let diff = unified_diff(&original, &current, 3);
        plan.total_changes += changes.len();
        plan.files.push(FilePlan {
            file,
            original,
            proposed: current,
            changes,
            diff,
        });
    }

    plan
}

/// Render a short human summary of one file's changes.
pub fn describe_change(file: &Path, change: &PlannedChange) -> String {
    let old = change
        .old_value
        .map(|v| v.to_string())
        .unwrap_or_else(|| "<unset>".to_string());
    format!(
        "{}: {} {} -> {} ({})",
        file.display(),
        change.pointer,
        old,
        change.new_value,
        change.basis
    )
}
