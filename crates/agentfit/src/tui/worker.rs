//! Background operations.
//!
//! The UI thread owns the event loop and never blocks on the network or file
//! IO. Each operation runs on a short-lived worker thread with its own
//! current-thread Tokio runtime for the async core API. Results return over a
//! channel as [`WorkerMsg`]. No diagnostic logic lives here — this only calls
//! the existing `agentfit_core` functions.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use agentfit_core::fix::{ApplyReport, FixPlan, apply_plan};
use agentfit_core::ollama::types::ToolTestReport;
use agentfit_core::progress::{Progress, Stage};
use agentfit_core::{DoctorReport, DoctorRequest, run_doctor_with_progress, run_test_command};

/// Messages sent from workers to the UI.
// The report variants are large but only one is in flight per user action and
// the channel is bounded by request/response, so boxing adds noise without
// meaningful memory benefit.
#[allow(clippy::large_enum_variant)]
pub enum WorkerMsg {
    Stage(Stage),
    Detail(String),
    Diagnosis(Result<DoctorReport, String>),
    Test(Result<ToolTestReport, String>),
    Apply(Result<ApplyReport, String>),
}

struct ChannelProgress {
    tx: Sender<WorkerMsg>,
}

impl Progress for ChannelProgress {
    fn stage(&self, stage: Stage) {
        let _ = self.tx.send(WorkerMsg::Stage(stage));
    }
    fn detail(&self, message: String) {
        let _ = self.tx.send(WorkerMsg::Detail(message));
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("worker tokio runtime")
}

/// Run the full diagnosis with real stage events.
pub fn spawn_diagnosis(tx: Sender<WorkerMsg>, request: DoctorRequest) {
    std::thread::spawn(move || {
        let rt = runtime();
        let progress: Arc<dyn Progress> = Arc::new(ChannelProgress { tx: tx.clone() });
        let result = rt.block_on(run_doctor_with_progress(request, progress));
        let _ = tx.send(WorkerMsg::Diagnosis(result.map_err(|e| e.to_string())));
    });
}

/// Run the native tool-call probe for one model.
pub fn spawn_test(tx: Sender<WorkerMsg>, model: String) {
    std::thread::spawn(move || {
        let rt = runtime();
        let result = rt.block_on(run_test_command(&model, None, 120, false));
        let _ = tx.send(WorkerMsg::Test(result.map_err(|e| e.to_string())));
    });
}

/// Apply an already-reviewed fix plan (backup/validate/rollback are in core).
pub fn spawn_apply(tx: Sender<WorkerMsg>, plan: FixPlan) {
    std::thread::spawn(move || {
        let result = apply_plan(&plan);
        let _ = tx.send(WorkerMsg::Apply(Ok(result)));
    });
}
