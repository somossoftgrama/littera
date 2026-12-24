#!/usr/bin/env bash
# Capture the real window under Xvfb with ffmpeg x11grab.
# Needs: Xvfb, ffmpeg and, on X11, libxkbcommon-x11 (set XKB_LIB_DIR to a
# directory containing libxkbcommon-x11.so.0 if it is not installed system wide).
#
# usage: scripts/window-capture.sh OUT.png [WIDTH HEIGHT]

set -euo pipefail

OUT="${1:-/tmp/littera-window.png}"
W="${2:-900}"
H="${3:-560}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${BIN:-$ROOT/target/release/littera}"
DISPLAY_NUM="${DISPLAY_NUM:-77}"
ME="${BASH_SOURCE[0]}"

if [[ -n "${XKB_LIB_DIR:-}" ]]; then
  export LD_LIBRARY_PATH="$XKB_LIB_DIR${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi

if [[ ! -x "$BIN" ]]; then
  echo "window-capture: binary not found at $BIN (cargo build --release --bin littera)" >&2
  exit 1
fi

cleanup() {
  [[ -n "${XVFB_PID:-}" ]] && kill "$XVFB_PID" 2>/dev/null || true
  [[ -n "${APP_PID:-}" ]] && kill "$APP_PID" 2>/dev/null || true
}
trap cleanup EXIT

Xvfb ":$DISPLAY_NUM" -screen 0 "${W}x${H}x24" >/dev/null 2>&1 &
XVFB_PID=$!
sleep 1.2

# Run the app in a detached block so the capture can happen mid-run.
(
  DISPLAY=":$DISPLAY_NUM" "$BIN" --window-smoke --width "$W" --height "$H" -- \
    sh -c 'printf "\033[1;32muser@littera\033[0m:\033[1;34m~\033[0m$ echo hola\nhola\n\033[1;31mrojo\033[0m \033[1;32mverde\033[0m 中文测试 🚀\n"; seq 1 8' \
    >/tmp/littera-window.log 2>&1 &
  echo $! > /tmp/littera-window.pid
  wait
) &
APP_PID=$!
# Wait until the app reports its adapter (window created), then give the first
# frames time to hit the screen before grabbing.
for _ in $(seq 1 100); do
  grep -q "adapter=" /tmp/littera-window.log 2>/dev/null && break
  sleep 0.1
done
sleep 0.9

DISPLAY=":$DISPLAY_NUM" ffmpeg -loglevel error -y -f x11grab -video_size "${W}x${H}" \
  -i ":$DISPLAY_NUM" -frames:v 1 "$OUT"

wait "$APP_PID" 2>/dev/null || true
APP_RC=0
if [[ -f /tmp/littera-window.pid ]]; then
  APP_RC=$(grep -c "window-smoke: ok" /tmp/littera-window.log || true)
fi
echo "window-capture: wrote $OUT ($(stat -c %s "$OUT" 2>/dev/null || echo 0) bytes), smoke_ok=$APP_RC"
grep -E "window-smoke|littera: adapter" /tmp/littera-window.log | tail -3 || true
