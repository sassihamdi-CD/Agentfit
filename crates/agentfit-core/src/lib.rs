//! AgentFit core: local Ollama + OpenCode configuration diagnostics.
//!
//! This crate contains all non-CLI logic: environment detection, Ollama API
//! access, OpenCode config parsing, diagnostic rules, safe repair planning and
//! report rendering. It performs no telemetry and contacts only local (or
//! explicitly configured) Ollama endpoints.

pub mod diagnose;
pub mod engine;
pub mod env_detect;
pub mod fix;
pub mod fsutil;
pub mod identity;
pub mod model;
pub mod ollama;
pub mod opencode;
pub mod progress;
pub mod redact;
pub mod report;
pub mod testing;

pub use diagnose::toolcall::{ProbeOptions, ThinkMode};
pub use engine::{
    DoctorRequest, EngineError, run_doctor, run_doctor_with_progress, run_test_command,
    run_test_command_with_options,
};
pub use model::{DoctorReport, Finding, SCHEMA_VERSION, Severity};
pub use ollama::types::ProbeOutcome;
pub use progress::{Progress, Stage};
