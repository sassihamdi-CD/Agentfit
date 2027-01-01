//! Safe configuration repair: planning, diffing, backup and application.
//!
//! AgentFit only edits OpenCode configuration files. It never changes Ollama
//! service settings; Ollama-side remediation is printed as instructions.

pub mod apply;
pub mod diff;
pub mod edit;
pub mod plan;

pub use apply::{AppliedFile, ApplyReport, apply_plan};
pub use plan::{FilePlan, FixPlan, PlannedChange, build_plan};
