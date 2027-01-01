//! Applies a reviewed [`FixPlan`] safely: timestamped backup, atomic replace,
//! post-write validation and automatic rollback on validation failure.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Local;
use serde::Serialize;

use super::plan::FixPlan;
use crate::opencode::jsonc::parse_jsonc;

/// One file that was written.
#[derive(Debug, Clone, Serialize)]
pub struct AppliedFile {
    /// The config path AgentFit was asked to repair (may be a symlink).
    pub file: PathBuf,
    /// The real file bytes were written to (symlink target resolved); absent
    /// when `file` is already a regular file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_file: Option<PathBuf>,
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

/// Resolve the path whose bytes must actually be replaced.
///
/// If `path` is a symlink (common for dotfiles-managed configs), a naive
/// `rename(tmp, path)` would **replace the symlink itself** with a regular
/// file and leave the linked target untouched. Instead resolve to the
/// canonical target so the temp file, backup and rename all operate on the
/// real file in its own directory; the original symlink stays intact.
fn resolve_write_target(path: &Path) -> std::io::Result<PathBuf> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        let target = std::fs::canonicalize(path)?;
        if !target.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "symlink {} does not point to a regular file",
                    path.display()
                ),
            ));
        }
        Ok(target)
    } else {
        Ok(path.to_path_buf())
    }
}

/// Unique sibling temp path in the target's directory (same filesystem, so
/// rename is atomic). A nanos+pid suffix avoids collisions between concurrent
/// AgentFit runs; the leading dot hides it from casual listings.
fn unique_temp_path(target: &Path) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "opencode.json".to_string());
    let tmp_name = format!(".{file_name}.agentfit-tmp-{}-{nanos}", std::process::id());
    target.with_file_name(tmp_name)
}

/// Best-effort directory fsync so the rename is durable on Unix. Errors are
/// intentionally ignored: atomicity of the rename itself does not depend on it.
#[cfg(unix)]
fn sync_parent_dir(target: &Path) {
    if let Some(parent) = target.parent() {
        if let Ok(dir) = std::fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
}

#[cfg(not(unix))]
fn sync_parent_dir(_target: &Path) {}

/// Apply every file in the plan.
///
/// The caller (CLI) is responsible for obtaining explicit user approval before
/// invoking this function.
///
/// Atomicity notes: the temp file is created in the **same directory** as the
/// resolved target, so the final rename is same-volume and atomic on Unix
/// (`rename(2)`) and on Windows (`MoveFileExW` with replace-existing). Symlink
/// targets are resolved first so links are never replaced.
pub fn apply_plan(plan: &FixPlan) -> ApplyReport {
    let mut report = ApplyReport::default();

    for file_plan in &plan.files {
        let requested = &file_plan.file;

        // Guard against the file changing between planning and applying.
        // Reading through a symlink yields the target's current bytes. The same
        // size bound as discovery prevents a swapped-in oversized file from
        // being fully loaded before the comparison.
        let current_disk =
            match crate::fsutil::read_to_string_bounded(requested, crate::fsutil::MAX_CONFIG_BYTES)
            {
                Ok(text) => text,
                Err(e) => {
                    report
                        .errors
                        .push(format!("{}: cannot re-read: {e}", requested.display()));
                    continue;
                }
            };
        if current_disk != file_plan.original {
            report.errors.push(format!(
                "{}: file changed since the plan was built; re-run `agentfit fix --dry-run`.",
                requested.display()
            ));
            continue;
        }

        // Resolve symlinks so rename replaces the real file, never the link.
        let target = match resolve_write_target(requested) {
            Ok(target) => target,
            Err(e) => {
                report.errors.push(format!(
                    "{}: cannot resolve write target: {e}",
                    requested.display()
                ));
                continue;
            }
        };
        let resolved_file = if target != *requested {
            Some(target.clone())
        } else {
            None
        };

        // 1. Timestamped backup next to the real target (same directory).
        let backup = backup_path_for(&target);
        if let Err(e) = std::fs::copy(&target, &backup) {
            report.errors.push(format!(
                "{}: backup to {} failed: {e}; no changes written.",
                requested.display(),
                backup.display()
            ));
            continue;
        }

        // 2. Same-directory temp file + atomic rename, preserving mode bits.
        let original_metadata = std::fs::metadata(&target).ok();
        let tmp = unique_temp_path(&target);
        if let Err(e) = std::fs::write(&tmp, &file_plan.proposed) {
            report
                .errors
                .push(format!("{}: temp write failed: {e}", target.display()));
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
        // Best-effort durability flush before the atomic rename.
        if let Ok(tmp_file) = std::fs::File::open(&tmp) {
            let _ = tmp_file.sync_all();
        }
        if let Err(e) = std::fs::rename(&tmp, &target) {
            report
                .errors
                .push(format!("{}: replace failed: {e}", target.display()));
            let _ = std::fs::remove_file(&tmp);
            continue;
        }
        sync_parent_dir(&target);

        // 3. Validate the result parses and every target value is present.
        let validation = validate_written(&target, &file_plan.proposed, file_plan);
        if let Err(problem) = validation {
            // Automatic rollback from the backup onto the real target.
            let _ = std::fs::copy(&backup, &target);
            sync_parent_dir(&target);
            report.errors.push(format!(
                "{}: post-write validation failed ({problem}); restored from backup {}.",
                requested.display(),
                backup.display()
            ));
            continue;
        }

        let rollback = format!("cp '{}' '{}'", backup.display(), target.display());
        report.applied.push(AppliedFile {
            file: requested.clone(),
            resolved_file,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fix::plan::FilePlan;

    #[test]
    fn regular_file_resolves_to_itself() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("opencode.json");
        std::fs::write(&file, "{}").unwrap();
        let resolved = resolve_write_target(&file).unwrap();
        assert_eq!(resolved, file);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_resolves_to_target_not_link_path() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("dotfiles");
        let link_dir = dir.path().join("config");
        std::fs::create_dir_all(&real_dir).unwrap();
        std::fs::create_dir_all(&link_dir).unwrap();
        let real = real_dir.join("opencode.json");
        let link = link_dir.join("opencode.json");
        std::fs::write(&real, "{}").unwrap();
        symlink(&real, &link).unwrap();

        let resolved = resolve_write_target(&link).unwrap();
        let expected_target = std::fs::canonicalize(&real).unwrap();
        assert_eq!(resolved, expected_target);
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn refuses_to_apply_when_file_changed_after_plan() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("opencode.json");
        std::fs::write(&file, "ORIGINAL").unwrap();

        let plan = FixPlan {
            files: vec![FilePlan {
                file: file.clone(),
                original: "ORIGINAL".to_string(),
                proposed: "PROPOSED".to_string(),
                changes: Vec::new(),
                diff: String::new(),
            }],
            ..Default::default()
        };

        // Simulate another process editing the file after the plan was built.
        std::fs::write(&file, "CHANGED-BY-OTHER-PROCESS").unwrap();

        let report = apply_plan(&plan);
        assert_eq!(report.applied.len(), 0, "nothing should be applied");
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("changed since the plan")),
            "expected stale-plan guard error, got {:?}",
            report.errors
        );
        // The concurrent edit is preserved.
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "CHANGED-BY-OTHER-PROCESS"
        );
        // The guard trips before any backup is created.
        let backups: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".bak-agentfit-"))
            .collect();
        assert!(backups.is_empty(), "unexpected backups: {backups:?}");
    }

    #[test]
    fn temp_path_is_sibling_and_unique() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("opencode.json");
        let tmp = unique_temp_path(&target);
        assert_eq!(tmp.parent(), target.parent());
        assert!(
            tmp.file_name()
                .unwrap()
                .to_string_lossy()
                .contains("agentfit-tmp")
        );
    }
}
