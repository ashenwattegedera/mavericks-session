use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use mavericks_ipc::handoff::HandoffState;
use mavericks_ipc::session::HandoffMetrics;

use crate::BrokerError;

/// File-backed store for Option A presentation-only [`HandoffState`] and spike [`HandoffMetrics`].
#[derive(Debug, Clone)]
pub struct HandoffStore {
    handoff_path: PathBuf,
    metrics_path: PathBuf,
}

impl HandoffStore {
    /// Creates a store targeting `$XDG_RUNTIME_DIR/mavericks/{handoff,handoff-metrics}.json`.
    pub fn from_runtime_dir() -> Result<Self, BrokerError> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .filter(|v| !v.is_empty())
            .map(|v| PathBuf::from(v).join("mavericks"))
            .ok_or(BrokerError::MissingRuntimeDir)?;
        Ok(Self::in_dir(dir))
    }

    pub fn in_dir(dir: impl AsRef<Path>) -> Self {
        let base = dir.as_ref();
        Self {
            handoff_path: base.join("handoff.json"),
            metrics_path: base.join("handoff-metrics.json"),
        }
    }

    pub fn handoff_path(&self) -> &Path {
        &self.handoff_path
    }

    pub fn metrics_path(&self) -> &Path {
        &self.metrics_path
    }

    /// Validates `schema_version` and writes `HandoffState` with `0600` permissions.
    pub fn write_handoff(&self, state: &HandoffState) -> Result<(), BrokerError> {
        state.validate_version()?;
        write_private_json(&self.handoff_path, state)
    }

    /// Reads and schema-validates `HandoffState`.
    pub fn read_handoff(&self) -> Result<HandoffState, BrokerError> {
        let raw = fs::read_to_string(&self.handoff_path)?;
        let state: HandoffState = serde_json::from_str(&raw)?;
        state.validate_version()?;
        Ok(state)
    }

    /// Writes Option A handoff timing/hardware spike measurements.
    pub fn write_metrics(&self, metrics: &HandoffMetrics) -> Result<(), BrokerError> {
        write_private_json(&self.metrics_path, metrics)
    }
}

fn write_private_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), BrokerError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(value)?;
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(json.as_bytes())?;
    file.write_all(b"\n")?;
    file.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use mavericks_ipc::common::IpcError;
    use mavericks_ipc::handoff::{HANDOFF_SCHEMA_VERSION, HandoffState};
    use mavericks_ipc::session::HandoffMetrics;

    use super::HandoffStore;
    use crate::BrokerError;

    #[test]
    fn writes_reads_and_validates_handoff_state_with_0600_mode() {
        let temp_dir =
            std::env::temp_dir().join(format!("mavericks-broker-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);

        let store = HandoffStore::in_dir(&temp_dir);
        let state = HandoffState::new("mavericks-default", "sha256:phase3a");
        store.write_handoff(&state).expect("write handoff");

        let mode = std::fs::metadata(store.handoff_path())
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);

        let loaded = store.read_handoff().expect("read handoff");
        assert_eq!(loaded, state);

        let bad_state = HandoffState {
            schema_version: HANDOFF_SCHEMA_VERSION + 10,
            ..state
        };
        let err = store
            .write_handoff(&bad_state)
            .expect_err("expected unsupported version error");
        assert!(matches!(
            err,
            BrokerError::Ipc(IpcError::UnsupportedSchemaVersion { .. })
        ));

        let metrics = HandoffMetrics {
            auth_to_first_frame_ms: 95,
            blank_duration_ms: 0,
            modeset_flash_observed: false,
            input_routed_ok: true,
            gpu_driver: "virtio_gpu".to_string(),
            notes: "test".to_string(),
        };
        store.write_metrics(&metrics).expect("write metrics");
        assert!(store.metrics_path().is_file());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
