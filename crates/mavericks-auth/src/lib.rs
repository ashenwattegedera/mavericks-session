//! Privilege-separated authentication protocol and subprocess client.
//!
//! Note: `libpam` FFI is compiled *strictly* into the `mavericks-auth` helper binary
//! (`src/main.rs` + `src/pam.rs`) so GTK UI crates depending on this library never
//! link against `libpam`.

pub mod client;

use mavericks_ipc::session::AuthRequest;
use thiserror::Error;

pub use client::AuthClient;

/// PAM service names permitted by `mavericks-auth`.
pub const ALLOWED_PAM_SERVICES: &[&str] = &["system-auth", "login", "password-auth"];

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("failed to spawn mavericks-auth helper ({bin}): {source}")]
    Spawn {
        bin: String,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to communicate with mavericks-auth helper: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid auth response JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("auth helper exited with non-zero status: {0}")]
    HelperFailed(String),
}

/// Returns `true` if `service` is in [`ALLOWED_PAM_SERVICES`].
pub fn is_allowed_service(service: &str) -> bool {
    ALLOWED_PAM_SERVICES.contains(&service)
}

/// Validates basic request fields before invoking PAM.
pub fn validate_request(req: &AuthRequest) -> Result<(), String> {
    if req.username.trim().is_empty() {
        return Err("username must not be empty".to_string());
    }
    if req.username.contains('\0') || req.password.contains('\0') || req.service.contains('\0') {
        return Err("invalid null byte in auth request".to_string());
    }
    if !is_allowed_service(&req.service) {
        return Err(format!("disallowed PAM service: {}", req.service));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use mavericks_ipc::session::AuthRequest;

    use super::{is_allowed_service, validate_request};

    #[test]
    fn enforces_pam_service_allowlist_and_input_validation() {
        assert!(is_allowed_service("system-auth"));
        assert!(is_allowed_service("login"));
        assert!(is_allowed_service("password-auth"));
        assert!(!is_allowed_service("sudo"));
        assert!(!is_allowed_service("../etc/passwd"));

        let ok = AuthRequest {
            username: "ashen".to_string(),
            password: "secret".to_string(),
            service: "system-auth".to_string(),
        };
        assert!(validate_request(&ok).is_ok());

        let empty_user = AuthRequest {
            username: "   ".to_string(),
            ..ok.clone()
        };
        assert!(validate_request(&empty_user).is_err());

        let bad_svc = AuthRequest {
            service: "su".to_string(),
            ..ok
        };
        assert!(validate_request(&bad_svc).is_err());
    }
}
