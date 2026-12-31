//! Real progress events for interactive front-ends.
//!
//! The diagnostic engine performs the same work regardless of whether a
//! [`Progress`] sink is attached. The TUI uses these events to show honest
//! stage transitions; it never re-implements diagnostics.

/// The nine user-visible diagnosis stages, in execution order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Detect operating system and hardware.
    Environment,
    /// Detect Ollama reachability and version.
    OllamaVersion,
    /// Discover locally installed Ollama models.
    InstalledModels,
    /// Inspect running model context allocation.
    RunningContext,
    /// Discover the OpenCode installation.
    OpenCodeInstall,
    /// Resolve and merge configuration layers.
    ConfigLayers,
    /// Analyze model/provider compatibility.
    Compatibility,
    /// Run diagnostic rules and detect problems.
    Problems,
    /// Assemble the final report.
    Report,
}

impl Stage {
    /// Stable ordered list of all stages.
    pub const ALL: [Stage; 9] = [
        Stage::Environment,
        Stage::OllamaVersion,
        Stage::InstalledModels,
        Stage::RunningContext,
        Stage::OpenCodeInstall,
        Stage::ConfigLayers,
        Stage::Compatibility,
        Stage::Problems,
        Stage::Report,
    ];

    /// Human-readable stage label used by text and TUI progress views.
    pub fn label(self) -> &'static str {
        match self {
            Stage::Environment => "Detect operating system and hardware",
            Stage::OllamaVersion => "Detect Ollama installation and version",
            Stage::InstalledModels => "Discover installed models",
            Stage::RunningContext => "Inspect running model context allocation",
            Stage::OpenCodeInstall => "Discover OpenCode installation",
            Stage::ConfigLayers => "Resolve configuration layers",
            Stage::Compatibility => "Analyze model and provider compatibility",
            Stage::Problems => "Detect configuration problems",
            Stage::Report => "Generate final diagnosis",
        }
    }

    /// Zero-based position in [`Stage::ALL`].
    pub fn index(self) -> usize {
        Stage::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// Receives stage transitions and optional detail lines.
///
/// Implementations must be cheap and non-blocking (e.g. send on a channel).
pub trait Progress: Send + Sync {
    /// A stage became active/completed. Front-ends treat each emitted stage as
    /// the currently running step; completion is implied by the next stage or
    /// by the finished report.
    fn stage(&self, stage: Stage);

    /// Optional free-form progress detail (e.g. "Inspecting model …").
    fn detail(&self, _message: String) {}
}

/// No-op sink used by non-interactive callers.
pub struct NoopProgress;

impl Progress for NoopProgress {
    fn stage(&self, _stage: Stage) {}
}
