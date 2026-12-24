#!/usr/bin/env bash
# Build the release binary and trim dead ELF sections on Linux.
#
# On Linux the precompiled std ships unwind tables that no longer have a user
# once the binary is panic=abort; objcopy removes them after linking (~700 KB).
# Everything else (no-pie, ICF, segment packing) comes from
# crates/littera-app/build.rs and .cargo/config.toml.

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

BIN="target/release/littera"
cargo build --release --bin littera "$@"

if [[ "$(uname -s)" == "Linux" ]] && command -v objcopy >/dev/null 2>&1; then
  objcopy --remove-section=.eh_frame --remove-section=.eh_frame_hdr "$BIN"
  echo "build-release: trimmed .eh_frame, $(stat -c %s "$BIN") bytes"
else
  echo "build-release: $(stat -c %s "$BIN" 2>/dev/null || stat -f %z "$BIN") bytes"
fi
