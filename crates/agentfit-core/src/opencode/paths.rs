//! OpenCode installation and configuration-file discovery.
//!
//! Default file precedence, lowest → highest (matching the documented order
//! at <https://opencode.ai/docs/config/#locations> and OpenCode v2.6.7
//! `opencode debug config` source ordering):
//!
//! 1. global user config (`~/.config/opencode/opencode.json(c)`),
//! 2. the `OPENCODE_CONFIG` file (an extra layer between global and project;
//!    its rank is inferred from the v2.6.7 source order, not documented),
//! 3. direct project configs from the farthest ancestor to the current dir,
//! 4. `.opencode/opencode.json(c)` configs farthest → closest — every
//!    `.opencode` file overrides every direct file,
//! 5. system managed config (`/etc/opencode/opencode.json(c)`), highest among
//!    discovered layers.
//!
//! AgentFit's own `--config` / `AGENTFIT_CONFIG` is different: it is an
//! explicit-only mode that bypasses all discovery (see [`ConfigLayer::Explicit`]).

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
    /// The `OPENCODE_CONFIG` environment file, layered between global and
    /// project config (OpenCode's own env var).
    OpenCodeEnv,
    /// An AgentFit-only path supplied via `--config` / `AGENTFIT_CONFIG`;
    /// short-circuits discovery.
    Explicit,
}

impl ConfigLayer {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfigLayer::System => "system",
            ConfigLayer::Global => "global",
            ConfigLayer::ProjectDirect => "project_direct",
            ConfigLayer::ProjectDotOpencode => "project_dot_opencode",
            ConfigLayer::OpenCodeEnv => "opencode_env",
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
/// `explicit` is an AgentFit-only `--config` / `AGENTFIT_CONFIG` file and
/// short-circuits discovery when provided. `env_config` is OpenCode's own
/// `OPENCODE_CONFIG` file, which OpenCode loads as an extra layer between the
/// global and project files (verified against v2.6.7 `debug config` source
/// ordering); pass [`None`] when unset. `system_dir` and `config_dir` are
/// injectable for tests; pass [`None`] for platform defaults.
///
/// The returned vector is already in merge order; each candidate's
/// `precedence` is its 1-based position (monotonic, depth-independent).
pub fn discover_candidates(
    explicit: Option<&Path>,
    cwd: &Path,
    config_dir: &Path,
    system_dir: Option<&Path>,
    env_config: Option<&Path>,
) -> Vec<ConfigCandidate> {
    if let Some(file) = explicit {
        return vec![ConfigCandidate {
            path: file.to_path_buf(),
            layer: ConfigLayer::Explicit,
            precedence: 1,
            exists: file.exists(),
        }];
    }

    let mut out: Vec<ConfigCandidate> = Vec::new();

    // 1. Global user config (lowest precedence discovered layer).
    push_dir_files(&mut out, config_dir, ConfigLayer::Global);

    // 2. OPENCODE_CONFIG extra layer (between global and project).
    if let Some(file) = env_config {
        out.push(ConfigCandidate {
            path: file.to_path_buf(),
            layer: ConfigLayer::OpenCodeEnv,
            precedence: 0,
            exists: file.exists(),
        });
    }

    // Project walk: collect cwd -> root, reverse so farthest is first.
    let mut ancestors: Vec<PathBuf> = Vec::new();
    let mut current = Some(cwd.to_path_buf());
    while let Some(dir) = current {
        ancestors.push(dir.clone());
        current = dir.parent().map(Path::to_path_buf);
    }
    ancestors.reverse();

    // 3. Direct opencode.json(c), farthest -> closest.
    for dir in &ancestors {
        push_dir_files(&mut out, dir, ConfigLayer::ProjectDirect);
    }
    // 4. .opencode/opencode.json(c), farthest -> closest. These override every
    //    direct project config per the documented two-pass merge.
    for dir in &ancestors {
        push_dir_files(
            &mut out,
            &dir.join(".opencode"),
            ConfigLayer::ProjectDotOpencode,
        );
    }

    // 5. System managed config (highest precedence among discovered layers).
    let system = system_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(default_system_dir);
    push_dir_files(&mut out, &system, ConfigLayer::System);

    // Assign monotonic precedence in assembly order. Within one directory
    // opencode.json is pushed before opencode.jsonc, so the JSONC file wins
    // ties — an AgentFit assumption (OpenCode documents the `json(c)` pair but
    // not the precedence when both exist).
    for (index, candidate) in out.iter_mut().enumerate() {
        candidate.precedence = (index + 1) as u16;
    }
    out
}

fn push_dir_files(out: &mut Vec<ConfigCandidate>, dir: &Path, layer: ConfigLayer) {
    for name in CONFIG_BASENAMES {
        let path = dir.join(name);
        // Only existing files are included (explicit paths are handled by the
        // caller even when missing, so the missing-file error can be reported).
        if path.exists() {
            out.push(ConfigCandidate {
                path,
                layer,
                precedence: 0,
                exists: true,
            });
        }
    }
}

/// Full installation + candidate discovery used by the engine.
#[allow(clippy::too_many_arguments)]
pub async fn detect_installation(
    home: &Path,
    cwd: &Path,
    explicit: Option<&Path>,
    config_dir_override: Option<&Path>,
    system_dir: Option<&Path>,
    env_config: Option<&Path>,
) -> OpenCodeInstall {
    let config_dir = resolve_config_dir(home, config_dir_override);
    let binary = find_opencode_binary(home);
    let version = match &binary {
        Some(path) => probe_version(path).await,
        None => None,
    };
    let candidates = discover_candidates(explicit, cwd, &config_dir, system_dir, env_config);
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
        let cands = discover_candidates(
            Some(&custom),
            dir.path(),
            &dir.path().join("cfg"),
            None,
            None,
        );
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
        let cands = discover_candidates(None, &cwd, &global, Some(&system), None);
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
        let cands = discover_candidates(None, root.path(), &cfg, Some(&no_sys), None);
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].layer, ConfigLayer::Global);
    }

    #[test]
    fn config_dir_honors_override() {
        let home = Path::new("/home/tester");
        let dir = resolve_config_dir(home, Some(Path::new("/tmp/custom-oc")));
        assert_eq!(dir, PathBuf::from("/tmp/custom-oc"));
    }

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn full_precedence_layer_sequence_matches_documented_order() {
        let root = tempdir().unwrap();
        let r = root.path();

        let global = r.join("global");
        let system = r.join("system");
        let project_root = r.join("proj");
        let nested = project_root.join("packages").join("web");
        let env_file = r.join("env").join("opencode-env.json");

        write(&global.join("opencode.json"), "{}");
        write(&system.join("opencode.json"), "{}");
        write(&project_root.join("opencode.json"), "{}");
        write(&nested.join("opencode.json"), "{}");
        write(&project_root.join(".opencode").join("opencode.json"), "{}");
        write(&nested.join(".opencode").join("opencode.json"), "{}");
        write(&env_file, "{}");

        let cands = discover_candidates(None, &nested, &global, Some(&system), Some(&env_file));

        let layers: Vec<ConfigLayer> = cands.iter().map(|c| c.layer).collect();
        assert_eq!(
            layers,
            vec![
                ConfigLayer::Global,
                ConfigLayer::OpenCodeEnv,
                ConfigLayer::ProjectDirect, // proj/opencode.json (farthest)
                ConfigLayer::ProjectDirect, // packages/web/opencode.json (closest)
                ConfigLayer::ProjectDotOpencode, // proj/.opencode
                ConfigLayer::ProjectDotOpencode, // web/.opencode
                ConfigLayer::System,
            ]
        );

        // Monotonic precedence, independent of directory depth.
        for w in cands.windows(2) {
            assert!(w[0].precedence < w[1].precedence, "{:?}", cands);
        }

        // Every .opencode file outranks every direct file.
        let last_direct = cands
            .iter()
            .rposition(|c| c.layer == ConfigLayer::ProjectDirect)
            .unwrap();
        let first_dot = cands
            .iter()
            .position(|c| c.layer == ConfigLayer::ProjectDotOpencode)
            .unwrap();
        assert!(last_direct < first_dot);

        // System outranks the closest project file.
        assert_eq!(*layers.last().unwrap(), ConfigLayer::System);
    }

    #[test]
    fn open_code_env_layer_sits_between_global_and_project() {
        let root = tempdir().unwrap();
        let global = root.path().join("global");
        let project = root.path().join("proj");
        let env_file = root.path().join("env.json");
        write(&global.join("opencode.json"), "{}");
        write(&project.join("opencode.json"), "{}");
        write(&env_file, "{}");

        let cands = discover_candidates(
            None,
            &project,
            &global,
            Some(&root.path().join("no-system")),
            Some(&env_file),
        );
        let layers: Vec<ConfigLayer> = cands.iter().map(|c| c.layer).collect();
        assert_eq!(
            layers,
            vec![
                ConfigLayer::Global,
                ConfigLayer::OpenCodeEnv,
                ConfigLayer::ProjectDirect,
            ]
        );
    }

    #[test]
    fn jsonc_outranks_json_when_both_exist_in_one_directory() {
        let root = tempdir().unwrap();
        let global = root.path().join("global");
        write(&global.join("opencode.json"), "{\"a\": 1}");
        write(&global.join("opencode.jsonc"), "{\"a\": 2}");

        let cands = discover_candidates(
            None,
            root.path(),
            &global,
            Some(&root.path().join("no-system")),
            None,
        );
        assert_eq!(cands.len(), 2);
        assert!(cands[0].path.ends_with("opencode.json"));
        assert!(cands[1].path.ends_with("opencode.jsonc"));
        assert!(cands[1].precedence > cands[0].precedence);
    }
}
