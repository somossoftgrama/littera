#!/usr/bin/env bash
# Offscreen screenshot check for littera.
#
# Runs `littera --screenshot` without a window (works with no DISPLAY) and
# verifies the PNG it produced: signature, IHDR dimensions and byte size.
# Extra arguments are forwarded to littera after `--` (shell command to
# render); with no arguments the default shell command is used.
#
# Environment:
#   LITTERA  binary path          (default: target/release/littera)
#   OUT      output PNG path      (default: dist/screenshot.png)
#   WIDTH    canvas width in px   (default: 900)
#   HEIGHT   canvas height in px  (default: 520)
#   COLS     terminal columns     (default: 80)
#   ROWS     terminal rows        (default: 24)
#   TIMEOUT  seconds before abort (default: 60)

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${LITTERA:-$ROOT/target/release/littera}"
OUT="${OUT:-$ROOT/dist/screenshot.png}"
WIDTH="${WIDTH:-900}"
HEIGHT="${HEIGHT:-520}"
COLS="${COLS:-80}"
ROWS="${ROWS:-24}"
TIMEOUT="${TIMEOUT:-60}"

die() {
  printf 'screenshot.sh: %s\n' "$*" >&2
  exit 1
}

for pair in "WIDTH=$WIDTH" "HEIGHT=$HEIGHT" "COLS=$COLS" "ROWS=$ROWS" "TIMEOUT=$TIMEOUT"; do
  name="${pair%%=*}"
  value="${pair#*=}"
  if ! [[ "$value" =~ ^[0-9]+$ ]] || (( value <= 0 )); then
    die "$name must be a positive integer, got '$value'"
  fi
done

command -v python3 >/dev/null 2>&1 || die "python3 is required to validate the PNG header"

if [[ ! -e "$BIN" ]]; then
  die "binary not found: $BIN (build it with: cargo build --release --bin littera)"
fi
if [[ ! -x "$BIN" ]]; then
  die "binary is not executable: $BIN"
fi

mkdir -p "$(dirname "$OUT")"
rm -f "$OUT"

log="$(mktemp "${TMPDIR:-/tmp}/littera-screenshot.XXXXXX")"
trap 'rm -f "$log"' EXIT

run=()
if command -v timeout >/dev/null 2>&1; then
  run=(timeout "$TIMEOUT")
fi
run+=("$BIN" --screenshot "$OUT" --width "$WIDTH" --height "$HEIGHT" --cols "$COLS" --rows "$ROWS")
if [[ $# -gt 0 ]]; then
  run+=(-- "$@")
fi

set +e
"${run[@]}" >"$log" 2>&1
status=$?
set -e

if [[ $status -ne 0 ]]; then
  if [[ -s "$log" ]]; then
    sed 's/^/  | /' "$log" >&2
  fi
  if [[ $status -eq 124 ]]; then
    die "littera --screenshot timed out after ${TIMEOUT}s"
  fi
  if grep -Eqi 'unexpected argument|unrecognized|unknown (option|argument)|usage:' "$log"; then
    die "littera does not accept --screenshot (exit code $status); rebuild the binary with the screenshot CLI"
  fi
  die "littera --screenshot failed with exit code $status (expected: --screenshot <png> --width N --height N --cols N --rows N)"
fi

if [[ ! -f "$OUT" ]]; then
  die "littera exited 0 but did not write the PNG: $OUT"
fi

# Parse the IHDR chunk directly (8-byte signature, chunk length, "IHDR",
# then big-endian width and height) so no imaging library is needed.
dims="$(python3 - "$OUT" "$WIDTH" "$HEIGHT" <<'PY'
import struct
import sys

path = sys.argv[1]
want_w = int(sys.argv[2])
want_h = int(sys.argv[3])

try:
    with open(path, "rb") as fh:
        head = fh.read(24)
except OSError as exc:
    sys.exit(f"cannot read {path}: {exc}")

if len(head) < 24:
    sys.exit("file is too short to hold a PNG header")
if head[:8] != b"\x89PNG\r\n\x1a\n":
    sys.exit("bad PNG signature")
if head[12:16] != b"IHDR":
    sys.exit("first PNG chunk is not IHDR")
width, height = struct.unpack(">II", head[16:24])
if (width, height) != (want_w, want_h):
    sys.exit(f"dimensions are {width}x{height}, expected {want_w}x{want_h}")
print(f"{width}x{height}")
PY
)" || die "invalid PNG at $OUT"

size="$(wc -c < "$OUT" | tr -d '[:space:]')"
printf 'screenshot: %s\n' "$OUT"
printf 'size: %s bytes\n' "$size"
printf 'dimensions: %s\n' "$dims"
