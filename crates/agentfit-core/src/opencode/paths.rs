//! OpenCode installation and configuration-file discovery.
//!
//! Precedence follows the documented order (lowest → highest):
//! system managed config, global user config, direct project configs from
//! farthest ancestor to closest, then `.opencode/` configs in the same order.
//! See <https://opencode.ai/docs/config/#locations>.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// A configuration layer. Ordering variants reflects typical precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigLayer {
    /// `/etc/opencode` (Linux) or platform managed directory.
    System,
    /// `~/.config/opencode/opencode.json(c)`.
    Global,
    /// `<dir>/opencode.json(c)` found while walking to the filesystem root.
    ProjectDirect,
    /// `<dir>/.opencode/opencode.json(c)`.
    ProjectDotOpencode,
    /// A path supplied via `--config` / `OPENCODE_CONFIG`.
    Explicit,
}

impl ConfigLayer {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfigLayer::System => "system",
            ConfigLayer::Global => "global",
            ConfigLayer::ProjectDirect => "project_direct",
            ConfigLayer::ProjectDotOpencode => "project_dot_opencode",
            ConfigLayer::Explicit => "explicit",
        }
    }
}

/// One discovered (or explicitly requested) configuration file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConfigCandidate {
    pub path: PathBuf,
    pub layer: ConfigLayer,
    /// Higher number = higher merge precedence.
    pub precedence: u16,
    pub exists: bool,
}

/// Facts about the local OpenCode installation.
#[derive(Debug, Clone, Serialize)]
pub struct OpenCodeInstall {
    pub binary_path: Option<PathBuf>,
    pub version: Option<String>,
    pub config_dir: PathBuf,
    pub config_dir_exists: bool,
    pub candidates: Vec<ConfigCandidate>,
}

const CONFIG_BASENAMES: [&str; 2] = ["opencode.json", "opencode.jsonc"];

/// Platform default system (managed) configuration directory.
pub fn default_system_dir() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        PathBuf::from("/etc/opencode")
    }
    #[cfg(target_os = "macos")]
    {
        PathBuf::from("/Library/Application Support/opencode")
    }
    #[cfg(target_os = "windows")]
    {
        PathBuf::from(
            std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string()),
        )
        .join("opencode")
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        PathBuf::from("/etc/opencode")
    }
}

/// Default per-user configuration directory, honoring `XDG_CONFIG_HOME`.
pub fn default_config_dir(home: &Path) -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("opencode");
        }
    }
    home.join(".config").join("opencode")
}

/// Resolve the config directory honoring `OPENCODE_CONFIG_DIR` (if set).
pub fn resolve_config_dir(home: &Path, env_config_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = env_config_dir {
        return dir.to_path_buf();
    }
    default_config_dir(home)
}

/// Find an executable on `PATH` (and a couple of conventional locations).
pub fn find_opencode_binary(home: &Path) -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(opencode_exe_name());
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    [
        home.join(".opencode").join("bin").join(opencode_exe_name()),
        home.join(".local").join("bin").join(opencode_exe_name()),
    ]
    .into_iter()
    .find(|extra| is_executable(extra))
}

fn opencode_exe_name() -> &'static str {
    if cfg!(windows) {
        "opencode.exe"
    } else {
        "opencode"
    }
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Ask the installed binary for its version. Never returns an error: a
/// missing/failing version probe is reported as `None`.
pub async fn probe_version(binary: &Path) -> Option<String> {
    let output = tokio::time::timeout(
        Duration::from_secs(8),
        tokio::process::Command::new(binary)
            .arg("--version")
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        None
    } else {
        Some(line.to_string())
    }
}

/// Discover every configuration file AgentFit should merge, in precedence
/// order from lowest to highest.
///
/// `explicit` is an `--config`/`OPENCODE_CONFIG` file and short-circuits
/// discovery when provided. `system_dir` and `config_dir` are injectable for
/// tests; pass [`None`] for platform defaults.
pub fn discover_candidates(
    explicit: Option<&Path>,
    cwd: &Path,
    config_dir: &Path,
    system_dir: Option<&Path>,
) -> Vec<ConfigCandidate> {
    if let Some(file) = explicit {
        return vec![ConfigCandidate {
            path: file.to_path_buf(),
            layer: ConfigLayer::Explicit,
            precedence: 1000,
            exists: file.exists(),
        }];
    }

    let mut out: Vec<ConfigCandidate> = Vec::new();

    // 1. System managed config (highest precedence among discovered layers).
    let system = system_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(default_system_dir);
    push_dir_files(&mut out, &system, ConfigLayer::System, 900);

    // 2. Global user config.
    push_dir_files(&mut out, config_dir, ConfigLayer::Global, 100);

    // 3 + 4. Project walk. Collect ancestor directories cwd -> root, then
    // reverse so farthest is processed first.
    let mut ancestors: Vec<PathBuf> = Vec::new();
    let mut current = Some(cwd.to_path_buf());
    while let Some(dir) = current {
        ancestors.push(dir.clone());
        current = dir.parent().map(Path::to_path_buf);
    }
    ancestors.reverse();

    // Direct opencode.json(c), farthest -> closest.
    for (idx, dir) in ancestors.iter().enumerate() {
        push_dir_files(&mut out, dir, ConfigLayer::ProjectDirect, 200 + idx as u16);
    }
    // Then .opencode/opencode.json(c), farthest -> closest. These override
    // every direct project config per the documented merge order.
    for (idx, dir) in ancestors.iter().enumerate() {
        push_dir_files(
            &mut out,
            &dir.join(".opencode"),
            ConfigLayer::ProjectDotOpencode,
            500 + idx as u16,
        );
    }

    // Stable sort by precedence while preserving insertion order for ties
    // (e.g. .json before .jsonc in the same directory).
    out.sort_by_key(|c| c.precedence);
    out
}

fn push_dir_files(
    out: &mut Vec<ConfigCandidate>,
    dir: &Path,
    layer: ConfigLayer,
    base_precedence: u16,
) {
    for (offset, name) in CONFIG_BASENAMES.iter().enumerate() {
        let path = dir.join(name);
        let exists = path.exists();
        // Include non-existent global/system candidates? No: only existing
        // files, except explicit paths handled by the caller.
        if exists {
            out.push(ConfigCandidate {
                path,
                layer,
                // .jsonc sorts after .json within the same directory.
                precedence: base_precedence + offset as u16,
                exists,
            });
        }
    }
}

/// Full installation + candidate discovery used by the engine.
pub async fn detect_installation(
    home: &Path,
    cwd: &Path,
    explicit: Option<&Path>,
    config_dir_override: Option<&Path>,
    system_dir: Option<&Path>,
) -> OpenCodeInstall {
    let config_dir = resolve_config_dir(home, config_dir_override);
    let binary = find_opencode_binary(home);
    let version = match &binary {
        Some(path) => probe_version(path).await,
        None => None,
    };
    let candidates = discover_candidates(explicit, cwd, &config_dir, system_dir);
    OpenCodeInstall {
        binary_path: binary,
        version,
        config_dir_exists: config_dir.exists(),
        config_dir,
        candidates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn explicit_config_short_circuits() {
        let dir = tempdir().unwrap();
        let custom = dir.path().join("custom.jsonc");
        let cands = discover_candidates(Some(&custom), dir.path(), &dir.path().join("cfg"), None);
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].layer, ConfigLayer::Explicit);
        assert!(!cands[0].exists);
    }

    #[test]
    fn project_precedence_order_is_correct() {
        let root = tempdir().unwrap();
        let project = root.path().join("proj");
        let nested = project.join("packages").join("web");
        std::fs::create_dir_all(&nested).unwrap();
        // Direct configs at project root and nested cwd.
        std::fs::write(project.join("opencode.json"), "{}").unwrap();
        std::fs::write(nested.join("opencode.json"), "{}").unwrap();
        // .opencode config at project root.
        std::fs::create_dir_all(project.join(".opencode")).unwrap();
        std::fs::write(project.join(".opencode").join("opencode.jsonc"), "{}").unwrap();
        // Global + system.
        let global = root.path().join("global-opencode");
        std::fs::create_dir_all(&global).unwrap();
        std::fs::write(global.join("opencode.json"), "{}").unwrap();
        let system = root.path().join("system-opencode");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("opencode.json"), "{}").unwrap();

        let cwd = nested.clone();
        let cands = discover_candidates(None, &cwd, &global, Some(&system));
        let paths: Vec<&Path> = cands.iter().map(|c| c.path.as_path()).collect();

        // Lowest precedence first.
        assert!(paths[0].ends_with("global-opencode/opencode.json"));
        // Farthest direct (project root) before closest direct (web).
        let root_direct = paths
            .iter()
            .position(|p| p.ends_with("proj/opencode.json"))
            .unwrap();
        let web_direct = paths
            .iter()
            .position(|p| p.ends_with("web/opencode.json"))
            .unwrap();
        assert!(root_direct < web_direct);
        // Every .opencode config comes after every direct config.
        let dot = paths
            .iter()
            .position(|p| p.ends_with("proj/.opencode/opencode.jsonc"))
            .unwrap();
        assert!(web_direct < dot);
        // System wins over project.
        let sys = paths
            .iter()
            .position(|p| p.ends_with("system-opencode/opencode.json"))
            .unwrap();
        assert!(dot < sys);
        // Precedence values are strictly increasing after sort.
        for w in cands.windows(2) {
            assert!(w[0].precedence <= w[1].precedence);
        }
    }

    #[test]
    fn discovers_json_and_jsonc_in_global_dir() {
        let root = tempdir().unwrap();
        let cfg = root.path().join("opencode");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::write(cfg.join("opencode.jsonc"), "{}").unwrap();
        let no_sys = root.path().join("no-sys");
        let cands = discover_candidates(None, root.path(), &cfg, Some(&no_sys));
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].layer, ConfigLayer::Global);
    }

    #[test]
    fn config_dir_honors_override() {
        let home = Path::new("/home/tester");
        let dir = resolve_config_dir(home, Some(Path::new("/tmp/custom-oc")));
        assert_eq!(dir, PathBuf::from("/tmp/custom-oc"));
    }
}
