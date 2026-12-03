//! Option A session lifecycle state machine and presentation-only `HandoffState` store.

pub mod handoff;
pub mod state_machine;

pub use handoff::HandoffStore;
pub use state_machine::{SessionStateMachine, StateTransition};

use mavericks_ipc::common::IpcError;
use mavericks_ipc::session::DesktopState;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BrokerError {
    #[error("forbidden session state transition: {from:?} -> {to:?}")]
    InvalidTransition {
        from: DesktopState,
        to: DesktopState,
    },

    #[error("handoff IPC validation error: {0}")]
    Ipc(#[from] IpcError),

    #[error("handoff I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("handoff JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("runtime directory not available (XDG_RUNTIME_DIR unset)")]
    MissingRuntimeDir,
}
