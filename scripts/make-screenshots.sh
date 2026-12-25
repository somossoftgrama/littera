#!/usr/bin/env bash
# Regenerate the screenshots in docs/images with the offscreen renderer.
# Needs a built release binary (bash scripts/build-release.sh) and no display.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/target/release/littera"
OUT="$ROOT/docs/images"
mkdir -p "$OUT"

shoot() {
    local name="$1"; shift
    echo "== $name"
    "$BIN" --screenshot "$OUT/$name" "$@" 2>&1 | tail -1
}

shoot hero.png --width 1100 --height 620 --delay 900 -- bash "$ROOT/scripts/demo-scene.sh"
shoot search.png --width 1100 --height 620 --delay 900 --scroll 40 --search 42 -- sh -c 'seq 1 200'
shoot powerline.png --width 1100 --height 170 --delay 900 -- bash "$ROOT/scripts/powerline-scene.sh"
