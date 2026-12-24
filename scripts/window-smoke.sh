#!/usr/bin/env bash
# Window smoke test for littera.
#
# Opens the real window with `littera --window-smoke`; the binary is expected
# to close the window by itself in about 1.5 s. When DISPLAY is unset the
# command runs under Xvfb (xvfb-run) and is killed after TIMEOUT seconds.
#
# Environment:
#   LITTERA  binary path          (default: target/release/littera)
#   TIMEOUT  seconds before abort (default: 20)

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${LITTERA:-$ROOT/target/release/littera}"
TIMEOUT="${TIMEOUT:-20}"

die() {
  printf 'window-smoke.sh: %s\n' "$*" >&2
  exit 1
}

if ! [[ "$TIMEOUT" =~ ^[0-9]+$ ]] || (( TIMEOUT <= 0 )); then
  die "TIMEOUT must be a positive integer, got '$TIMEOUT'"
fi

if [[ ! -e "$BIN" ]]; then
  die "binary not found: $BIN (build it with: cargo build --release --bin littera)"
fi
if [[ ! -x "$BIN" ]]; then
  die "binary is not executable: $BIN"
fi

run=()
if [[ -z "${DISPLAY:-}" ]]; then
  command -v xvfb-run >/dev/null 2>&1 || die "DISPLAY is unset and xvfb-run is not installed (install the xvfb package)"
  run=(xvfb-run -a -s "-screen 0 1024x768x24")
  echo "window-smoke: DISPLAY is unset, running under xvfb-run"
fi
if command -v timeout >/dev/null 2>&1; then
  run+=(timeout "${TIMEOUT}s")
else
  echo "window-smoke: warning: timeout command not found, running without a time limit" >&2
fi
run+=("$BIN" --window-smoke)

log="$(mktemp "${TMPDIR:-/tmp}/littera-window-smoke.XXXXXX")"
trap 'rm -f "$log"' EXIT

set +e
"${run[@]}" 2>&1 | tee "$log"
status="${PIPESTATUS[0]}"
set -e

printf 'window-smoke: exit code %s\n' "$status"

case "$status" in
  0)
    echo "window-smoke: ok, the window opened and closed by itself"
    ;;
  124)
    printf 'window-smoke.sh: timed out after %ss (the window did not close by itself)\n' "$TIMEOUT" >&2
    exit "$status"
    ;;
  *)
    if grep -Eqi 'unexpected argument|unrecognized|unknown (option|argument)|usage:' "$log"; then
      printf 'window-smoke.sh: littera does not accept --window-smoke (exit code %s)\n' "$status" >&2
    else
      printf 'window-smoke.sh: littera --window-smoke failed with exit code %s\n' "$status" >&2
    fi
    exit "$status"
    ;;
esac
