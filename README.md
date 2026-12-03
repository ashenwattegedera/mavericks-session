# mavericks-session

Privilege-separated authentication, `ext-session-lock-v1` lock screen, login greeter, and Option A session lifecycle broker for **Mavericks DE**.

> **Sibling Repository Requirement:** Requires `mavericks-core` checked out alongside this repository (`../mavericks-core`). Run `../bootstrap.sh` from the parent `Mavericks/` directory to verify setup.

## Crates

- `mavericks-auth` — Restricted `libpam` authentication helper binary and typed `AuthClient` subprocess bridge (`stdin`/`stdout` JSON).
- `mavericks-session-broker` — Explicit `DesktopState` lifecycle state machine and Option A `HandoffState` v1 runtime store (`$XDG_RUNTIME_DIR/mavericks/handoff.json`).
- `mavericks-lock` — Secure `ext-session-lock-v1` GTK4 lock screen (`gtk4-session-lock`) sharing Mavericks wallpaper, clock, spring feedback, and `mavericks-auth`.
- `mavericks-greeter` — Login greeter UI sharing Mavericks visual components and writing presentation-only `HandoffState` on login.

## Testing in Nested `labwc`

```bash
./scripts/test-all.sh
./scripts/lint-all.sh
./scripts/run-lock-lab.sh       # Test ext-session-lock-v1 lock screen inside nested labwc
./scripts/run-greeter-lab.sh    # Preview windowed greeter inside nested labwc
```
