#!/usr/bin/env bash
# Package a release build of littera for one target triple.
#
# Archive layout:
#   littera-<version>-<triple>/littera[.exe]
#   littera-<version>-<triple>/README.md
#   littera-<version>-<triple>/LICENSE
#   littera-<version>-<triple>/crates/littera-config/examples/config.toml (if present)
#
# Linux/Unix triples produce dist/littera-<version>-<triple>.tar.gz; Windows
# triples produce .zip (pwsh Compress-Archive, or zip when available).
# Re-running replaces the previous archive, so the script is idempotent.
#
# Usage: scripts/package.sh [target-triple]
# Environment:
#   LITTERA  override the binary path (default: target/release/littera[.exe])
#   VERSION  override the version read from [workspace.package] in Cargo.toml

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST="$ROOT/dist"

die() {
  printf 'package.sh: %s\n' "$*" >&2
  exit 1
}

TRIPLE="${1:-}"
if [[ -z "$TRIPLE" ]]; then
  command -v rustc >/dev/null 2>&1 || die "no target triple given and rustc is not available to deduce it"
  TRIPLE="$(rustc -vV | awk '/^host: / { print $2 }')"
  if [[ -z "$TRIPLE" ]]; then
    die "could not deduce the target triple from rustc -vV"
  fi
fi
[[ "$TRIPLE" =~ ^[A-Za-z0-9._-]+$ ]] || die "invalid target triple: '$TRIPLE'"

VERSION="${VERSION:-$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$ROOT/Cargo.toml" | head -n 1)}"
VERSION="${VERSION:-0.1.0}"
[[ "$VERSION" =~ ^[A-Za-z0-9._+-]+$ ]] || die "invalid version: '$VERSION'"

IS_WINDOWS=0
case "$TRIPLE" in
  *windows*) IS_WINDOWS=1 ;;
esac

EXE=""
if (( IS_WINDOWS )); then
  EXE=".exe"
fi

BIN="${LITTERA:-$ROOT/target/release/littera$EXE}"
if [[ ! -f "$BIN" ]]; then
  die "release binary not found: $BIN (build it with: cargo build --release --bin littera)"
fi

for required in README.md LICENSE; do
  [[ -f "$ROOT/$required" ]] || die "missing required file: $required"
done

NAME="littera-${VERSION}-${TRIPLE}"
STAGE="$DIST/stage"
STAGE_DIR="$STAGE/$NAME"

cleanup() {
  rm -rf "$STAGE"
}
trap cleanup EXIT

rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR"

cp "$BIN" "$STAGE_DIR/littera$EXE"
cp "$ROOT/README.md" "$STAGE_DIR/README.md"
cp "$ROOT/LICENSE" "$STAGE_DIR/LICENSE"

CONFIG_EXAMPLE="$ROOT/crates/littera-config/examples/config.toml"
if [[ -f "$CONFIG_EXAMPLE" ]]; then
  mkdir -p "$STAGE_DIR/crates/littera-config/examples"
  cp "$CONFIG_EXAMPLE" "$STAGE_DIR/crates/littera-config/examples/config.toml"
else
  echo "package.sh: note: $CONFIG_EXAMPLE not found, skipping example config"
fi

if [[ -d "$ROOT/contrib/shell-integration" ]]; then
  mkdir -p "$STAGE_DIR/contrib"
  cp -r "$ROOT/contrib/shell-integration" "$STAGE_DIR/contrib/"
fi

# Translate a POSIX path to a Windows path when running under Git Bash.
to_win() {
  if command -v cygpath >/dev/null 2>&1; then
    cygpath -w "$1"
  else
    printf '%s\n' "$1"
  fi
}

mkdir -p "$DIST"

if (( IS_WINDOWS )); then
  ARCHIVE="$DIST/$NAME.zip"
  rm -f "$ARCHIVE"
  if command -v pwsh >/dev/null 2>&1; then
    win_stage="$(to_win "$STAGE_DIR")"
    win_archive="$(to_win "$ARCHIVE")"
    win_stage="${win_stage//\'/\'\'}"
    win_archive="${win_archive//\'/\'\'}"
    pwsh -NoProfile -NonInteractive -Command \
      "Compress-Archive -Path '$win_stage' -DestinationPath '$win_archive' -Force"
  elif command -v zip >/dev/null 2>&1; then
    (cd "$STAGE" && zip -qr "$ARCHIVE" "$NAME")
  else
    die "cannot create $ARCHIVE: neither pwsh nor zip is available"
  fi
else
  ARCHIVE="$DIST/$NAME.tar.gz"
  rm -f "$ARCHIVE"
  tar -czf "$ARCHIVE" -C "$STAGE" "$NAME"
fi

if [[ ! -f "$ARCHIVE" ]]; then
  die "archive was not created: $ARCHIVE"
fi

REL="${ARCHIVE#"$ROOT"/}"
SIZE="$(wc -c < "$ARCHIVE" | tr -d '[:space:]')"
printf 'package: %s\n' "$REL"
printf 'size: %s bytes\n' "$SIZE"
