# mavericks-session Security & Architecture Notes

## Security Invariants

1. **PAM Privilege Separation:** GTK4 UI crates (`mavericks-lock`, `mavericks-greeter`) MUST NEVER link against `libpam`. All credential verification runs in the isolated `mavericks-auth` subprocess communicating via `stdin`/`stdout` JSON (`AuthRequest` / `AuthResponse`).
2. **Non-Sensitive Handoff State:** Option A `HandoffState` v1 (`mavericks-session-broker`) stores strictly presentation metadata (`wallpaper_id`, `wallpaper_hash`, `accent_color`, `theme`, `display_layout`, `transition_style`, `transition_duration_ms`). Passwords, PAM handles, cookies, and session tokens are forbidden.
3. **Compositor-Enforced Locking:** `mavericks-lock` binds `ext-session-lock-v1` via `gtk4-session-lock`. Normal session surfaces remain hidden until the compositor receives `unlock_and_destroy`.
4. **State Machine Guards:** `SessionStateMachine` blocks direct transitions from `Login -> Desktop` or `Locked -> Desktop`.
