#!/bin/bash
# Default: App-equivalent bounded queue and detailed phase timings.
set -euo pipefail
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"
exec python3 "$ROOT/tools/backend_check.py" "$@"
