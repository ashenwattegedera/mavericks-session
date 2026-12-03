#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SESSION_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
ENV_FILE="/tmp/mavericks-lab.env"
PID_FILE="/tmp/mavericks-lab.pid"
export PATH="$HOME/.cargo/bin:$PATH"

if [[ ! -s "$ENV_FILE" ]]; then
  echo "ERROR: Nested labwc is not running ($ENV_FILE missing). Run 'make lab' first." >&2
  exit 1
fi

if [[ -f "$PID_FILE" ]] && ! kill -0 "$(cat "$PID_FILE")" 2>/dev/null; then
  echo "ERROR: Nested labwc PID $(cat "$PID_FILE") is no longer running." >&2
  exit 1
fi

HOST_DISPLAY="${WAYLAND_DISPLAY:-}"
# shellcheck disable=SC1090
source "$ENV_FILE"
NESTED_DISPLAY="${WAYLAND_DISPLAY:-}"

if [[ -z "$NESTED_DISPLAY" ]] || [[ -n "$HOST_DISPLAY" && "$NESTED_DISPLAY" == "$HOST_DISPLAY" ]]; then
  echo "ERROR: Refusing to launch greeter preview against host display ($HOST_DISPLAY)." >&2
  exit 1
fi

cd "$SESSION_ROOT"
echo "==> Building mavericks-auth and mavericks-greeter"
cargo build -p mavericks-auth -p mavericks-greeter

export WAYLAND_DISPLAY="$NESTED_DISPLAY"
export GDK_BACKEND=wayland
export MAVERICKS_AUTH_BIN="$SESSION_ROOT/target/debug/mavericks-auth"

echo "==> Launching mavericks-greeter (--windowed preview) on $WAYLAND_DISPLAY"
exec "$SESSION_ROOT/target/debug/mavericks-greeter" --windowed
