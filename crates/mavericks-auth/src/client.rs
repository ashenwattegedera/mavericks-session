use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use mavericks_ipc::session::{AuthRequest, AuthResponse};

use crate::AuthError;

/// Subprocess client communicating with the isolated `mavericks-auth` helper binary
/// via piped `stdin`/`stdout` JSON.
#[derive(Debug, Clone)]
pub struct AuthClient {
    helper_bin: PathBuf,
}

impl AuthClient {
    /// Creates an [`AuthClient`] resolving `MAVERICKS_AUTH_BIN`, then a sibling
    /// `mavericks-auth` binary next to the current executable, then `mavericks-auth` in `PATH`.
    pub fn discover() -> Self {
        if let Some(env_bin) = std::env::var_os("MAVERICKS_AUTH_BIN")
            && !env_bin.is_empty()
        {
            return Self {
                helper_bin: PathBuf::from(env_bin),
            };
        }

        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let sibling = dir.join("mavericks-auth");
            if sibling.is_file() {
                return Self {
                    helper_bin: sibling,
                };
            }
        }

        Self {
            helper_bin: PathBuf::from("mavericks-auth"),
        }
    }

    pub fn with_helper_path(helper_bin: impl Into<PathBuf>) -> Self {
        Self {
            helper_bin: helper_bin.into(),
        }
    }

    /// Sends an [`AuthRequest`] to `mavericks-auth` and parses the JSON [`AuthResponse`].
    pub fn verify(
        &self,
        username: &str,
        password: &str,
        service: &str,
    ) -> Result<AuthResponse, AuthError> {
        let req = AuthRequest {
            username: username.to_string(),
            password: password.to_string(),
            service: service.to_string(),
        };

        let bin_display = self.helper_bin.display().to_string();
        let mut child = Command::new(&self.helper_bin)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| AuthError::Spawn {
                bin: bin_display,
                source,
            })?;

        if let Some(mut stdin) = child.stdin.take() {
            let payload = serde_json::to_string(&req)?;
            stdin.write_all(payload.as_bytes())?;
            stdin.write_all(b"\n")?;
            stdin.flush()?;
        }

        let output = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() && stdout.trim().is_empty() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(AuthError::HelperFailed(if stderr.is_empty() {
                format!("exit code {:?}", output.status.code())
            } else {
                stderr
            }));
        }

        let response: AuthResponse = serde_json::from_str(stdout.trim())?;
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::AuthClient;

    #[test]
    fn missing_helper_returns_spawn_error() {
        let client = AuthClient::with_helper_path("/nonexistent/mavericks-auth-missing");
        let err = client
            .verify("ashen", "pass", "system-auth")
            .expect_err("expected spawn error");
        assert!(err.to_string().contains("failed to spawn"));
    }
}
