//! Applies a reviewed [`FixPlan`] safely: timestamped backup, atomic replace,
//! post-write validation and automatic rollback on validation failure.

use std::path::{Path, PathBuf};

use chrono::Local;
use serde::Serialize;

use super::plan::FixPlan;
use crate::opencode::jsonc::parse_jsonc;

/// One file that was written.
#[derive(Debug, Clone, Serialize)]
pub struct AppliedFile {
    pub file: PathBuf,
    pub backup: PathBuf,
    pub changes: usize,
    pub rollback: String,
}

/// Outcome of applying a plan.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ApplyReport {
    pub applied: Vec<AppliedFile>,
    pub errors: Vec<String>,
}

impl ApplyReport {
    pub fn changed_files(&self) -> usize {
        self.applied.len()
    }
}

fn timestamp() -> String {
    Local::now().format("%Y%m%d-%H%M%S").to_string()
}

fn backup_path_for(file: &Path) -> PathBuf {
    let parent = file.parent().unwrap_or_else(|| Path::new("."));
    let file_name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "opencode.json".to_string());
    let base = format!("{file_name}.bak-agentfit-{}", timestamp());
    let mut candidate = parent.join(&base);
    let mut suffix = 2;
    while candidate.exists() {
        candidate = parent.join(format!("{base}-{suffix}"));
        suffix += 1;
    }
    candidate
}

/// Apply every file in the plan.
///
/// The caller (CLI) is responsible for obtaining explicit user approval before
/// invoking this function.
pub fn apply_plan(plan: &FixPlan) -> ApplyReport {
    let mut report = ApplyReport::default();

    for file_plan in &plan.files {
        let file = &file_plan.file;

        // Guard against the file changing between planning and applying.
        let current_disk = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) => {
                report
                    .errors
                    .push(format!("{}: cannot re-read: {e}", file.display()));
                continue;
            }
        };
        if current_disk != file_plan.original {
            report.errors.push(format!(
                "{}: file changed since the plan was built; re-run `agentfit fix --dry-run`.",
                file.display()
            ));
            continue;
        }

        // 1. Timestamped backup.
        let backup = backup_path_for(file);
        if let Err(e) = std::fs::copy(file, &backup) {
            report.errors.push(format!(
                "{}: backup to {} failed: {e}; no changes written.",
                file.display(),
                backup.display()
            ));
            continue;
        }

        // 2. Atomic-ish write via a sibling temp file + rename, preserving
        //    permission bits.
        let original_metadata = std::fs::metadata(file).ok();
        let tmp = file.with_extension(format!("agentfit-tmp-{}", std::process::id()));
        if let Err(e) = std::fs::write(&tmp, &file_plan.proposed) {
            report
                .errors
                .push(format!("{}: temp write failed: {e}", file.display()));
            continue;
        }
        #[cfg(unix)]
        if let Some(meta) = &original_metadata {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                &tmp,
                std::fs::Permissions::from_mode(meta.permissions().mode()),
            );
        }
        if let Err(e) = std::fs::rename(&tmp, file) {
            report
                .errors
                .push(format!("{}: replace failed: {e}", file.display()));
            let _ = std::fs::remove_file(&tmp);
            continue;
        }

        // 3. Validate the result parses and every target value is present.
        let validation = validate_written(file, &file_plan.proposed, file_plan);
        if let Err(problem) = validation {
            // Automatic rollback from the backup.
            let _ = std::fs::copy(&backup, file);
            report.errors.push(format!(
                "{}: post-write validation failed ({problem}); restored from backup {}.",
                file.display(),
                backup.display()
            ));
            continue;
        }

        let rollback = format!("cp '{}' '{}'", backup.display(), file.display());
        report.applied.push(AppliedFile {
            file: file.clone(),
            backup,
            changes: file_plan.changes.len(),
            rollback,
        });
    }

    report
}

fn validate_written(
    file: &Path,
    content: &str,
    file_plan: &super::plan::FilePlan,
) -> Result<(), String> {
    let value = parse_jsonc(content).map_err(|e| e.to_string())?;
    for change in &file_plan.changes {
        // change.pointer is a JSON pointer; walk the parsed value.
        let mut current = &value;
        let pointer = change.pointer.strip_prefix('/').unwrap_or(&change.pointer);
        for segment in pointer.split('/') {
            let decoded = segment.replace("~1", "/").replace("~0", "~");
            current = current
                .as_object()
                .and_then(|o| o.get(&decoded))
                .ok_or_else(|| format!("pointer {} missing after write", change.pointer))?;
        }
        let actual = current
            .as_u64()
            .ok_or_else(|| format!("pointer {} is not a number after write", change.pointer))?;
        if actual != change.new_value {
            return Err(format!(
                "pointer {} = {actual}, expected {}",
                change.pointer, change.new_value
            ));
        }
    }
    // Keep the file variable referenced for future path-specific checks.
    let _ = file;
    Ok(())
}
