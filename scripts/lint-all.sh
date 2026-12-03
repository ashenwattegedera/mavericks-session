#!/usr/bin/env bash
set -euo pipefail

SESSION_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"

cd "$SESSION_DIR"
echo "==> Checking formatting in mavericks-session"
cargo fmt --all -- --check

echo "==> Running clippy in mavericks-session"
cargo clippy --workspace --all-targets -- -D warnings
