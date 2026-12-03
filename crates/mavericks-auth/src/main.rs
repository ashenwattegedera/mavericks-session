mod pam;

use std::io::{self, BufRead, Write};

use mavericks_auth::validate_request;
use mavericks_ipc::session::{AuthRequest, AuthResponse};

fn main() {
    let response = handle_stdin();
    let json = serde_json::to_string(&response).unwrap_or_else(|_| {
        r#"{"authenticated":false,"message":"serialization error"}"#.to_string()
    });
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(json.as_bytes());
    let _ = stdout.write_all(b"\n");
    let _ = stdout.flush();

    if !response.authenticated {
        std::process::exit(1);
    }
}

fn handle_stdin() -> AuthResponse {
    let mut line = String::new();
    if let Err(err) = io::stdin().lock().read_line(&mut line) {
        return AuthResponse {
            authenticated: false,
            message: format!("failed to read request: {err}"),
        };
    }

    let mut req: AuthRequest = match serde_json::from_str(line.trim()) {
        Ok(r) => r,
        Err(err) => {
            return AuthResponse {
                authenticated: false,
                message: format!("invalid auth request: {err}"),
            };
        }
    };

    let result = if let Err(msg) = validate_request(&req) {
        Err(msg)
    } else if let Ok(mock_pass) = std::env::var("MAVERICKS_DEV_MOCK_PASSWORD") {
        if req.password == mock_pass {
            Ok(())
        } else {
            Err("Invalid password (dev mock)".to_string())
        }
    } else {
        pam::authenticate_pam(&req.service, &req.username, &req.password)
    };

    // Zeroize password bytes immediately after authentication attempt.
    unsafe {
        for b in req.password.as_bytes_mut() {
            std::ptr::write_volatile(b, 0);
        }
    }
    req.password.clear();

    match result {
        Ok(()) => AuthResponse {
            authenticated: true,
            message: "authenticated".to_string(),
        },
        Err(message) => AuthResponse {
            authenticated: false,
            message,
        },
    }
}
