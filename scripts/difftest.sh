#!/usr/bin/env bash
# Differential test: same shell command under tmux and vt-dump, compare screens.
# tmux is the oracle for grid semantics (scroll, wrap, wide chars, edits).

set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VT="${VT:-$ROOT/target/release/vt-dump}"
COLS="${COLS:-80}"
ROWS="${ROWS:-24}"
SOCK="littera-diff-$$"
TMP="${TMPDIR:-/tmp}"
TMUX_OUT="$TMP/littera-tmux.out"
VT_OUT="$TMP/littera-vt.out"
DIFF_OUT="$TMP/littera-diff.out"

pass=0
fail=0
known=0
failed_names=()

# Cases where tmux itself leaves the standard (verified against xterm/alacritty
# behaviour and covered by unit tests in littera-vt):
#   dec-line-drawing: tmux capture-pane returns the raw DEC charset bytes
#     instead of the box-drawing glyphs; we translate them like xterm does.
#   repeated-chars: tmux drops REP state after a cursor move; ECMA-48 says the
#     preceding graphic character in the data stream, which is what we repeat.
KNOWN_DIFF=" dec-line-drawing repeated-chars "

normalize() {
  # Strip trailing whitespace. tmux >= 3.6 capture-pane emits literal tabs for
  # tab cells, so tabs are expanded on an 8-column grid first: that matches the
  # spaces the rendered grid holds and keeps 3.4 and 3.6a comparable.
  expand -t 8 "$1" | sed -e 's/[[:space:]]*$//'
}

run_case() {
  local name="$1"
  local cmd="$2"

  tmux -L "$SOCK" kill-server 2>/dev/null
  # Keep the pane alive after the command so capture-pane can read it.
  tmux -L "$SOCK" new-session -d -s t -x "$COLS" -y "$ROWS" \
    "bash --norc --noprofile -c $(printf '%q' "$cmd"); sleep 30"

  # Wait until the command output settles: spinner-free, so two stable reads.
  local prev="" cur="" i
  for i in $(seq 1 40); do
    sleep 0.15
    cur=$(tmux -L "$SOCK" capture-pane -p -t t 2>/dev/null | normalize /dev/stdin)
    if [[ -n "$cur" && "$cur" == "$prev" ]]; then break; fi
    prev="$cur"
  done
  tmux -L "$SOCK" capture-pane -p -t t 2>/dev/null | normalize /dev/stdin > "$TMUX_OUT"
  tmux -L "$SOCK" kill-server 2>/dev/null

  "$VT" --cols "$COLS" --rows "$ROWS" --timeout 4000 -- \
    bash --norc --noprofile -c "$cmd" 2>"$TMP/littera-vt.err" | normalize /dev/stdin > "$VT_OUT"

  if diff -u "$TMUX_OUT" "$VT_OUT" > "$DIFF_OUT"; then
    pass=$((pass + 1))
    printf 'ok    %s\n' "$name"
  elif [[ "$KNOWN_DIFF" == *" $name "* ]]; then
    known=$((known + 1))
    printf 'known %s (tmux differs from the standard here)\n' "$name"
  else
    fail=$((fail + 1))
    failed_names+=("$name")
    printf 'FAIL  %s\n' "$name"
    sed -e 's/^/      /' "$DIFF_OUT" | head -40
  fi
}

run_case "seq-100" 'seq 1 100'
run_case "color-sgr" 'printf "a\tb\tc\n\033[1;31mred\033[0m \033[4;32mgreen\033[0m plain\n"'
run_case "wrap-long-line" 'printf "%0.sX" $(seq 1 250); echo'
run_case "exact-width" 'printf "%0.sY" $(seq 1 80); printf "Z\n"; printf "%0.sW" $(seq 1 160); echo end'
run_case "wide-chars" 'printf "中文测试 こんにちは 한글 emoji 🚀\n"; printf "%0.s中" $(seq 1 50); echo end'
run_case "cursor-moves" 'printf "\033[5;10Hhello\033[2;1Htop\033[24;1Hbottom"; echo'
run_case "erase-and-scroll" 'for i in $(seq 1 40); do echo "line $i"; done; printf "\033[2J\033[Hafter clear\n"'
run_case "clear-line-mid" 'for i in $(seq 1 30); do echo "line $i"; done; printf "\033[2K\rreplaced"; echo; printf "\033[A\033[2K\033[Gzero"'
run_case "tabs" 'printf "a\tb\tc\n12345678\tx\n\033[1;1H\t\tz\n"'
run_case "cr-progress" 'for i in 10 50 100; do printf "progress %s%%\r" "$i"; sleep 0.05; done; echo'
run_case "insert-delete-lines" 'seq 1 10; printf "\033[4;1H\033[2L\033[8;1H\033[3M\033[2;5H\033[2@"; printf "\033[6;1H\033[4X"'
run_case "insert-delete-chars" 'printf "abcdefghij\033[1;3H\033[2@\033[1;5H\033[3P\033[2;1Hxyz\033[2;2H\033[5X"'
run_case "scroll-region" 'seq 1 12; printf "\033[3;7r\033[7;1H\n\n\n\n\033[3;1H\n\n"; printf "\033[r\033[1;1Hdone"'
run_case "alt-screen" 'printf "primary line\n"; printf "\033[?1049h\033[H\033[2Jalt screen content\nline 2"; printf "\033[?1049l"; echo after'
run_case "sgr-color-text" 'printf "\033[38;5;196mred256\033[0m \033[38;2;0;255;0mrgb green\033[0m \033[7mreverse\033[0m\n"'
run_case "save-restore-cursor" 'printf "\033[5;5Hmark\0337\033[10;20H\0338X\033[1;1Hstart"'
run_case "dec-line-drawing" 'printf "\033(0lqqk\nx  x\nmqqj\033(B\n"'
run_case "box-unicode" 'printf "┌───────┐\n│ hola  │\n└───────┘\n"'
run_case "backspace-bell" 'printf "abc\b\bX\n"; printf "ding\a\n"'
run_case "origin-mode" 'printf "\033[4;9r\033[?6h\033[1;1Horigin\033[5;1Hclamped\033[?6l"'
run_case "long-scroll-then-up" 'for i in $(seq 1 200); do printf "row %03d\n" "$i"; done; printf "\033[5A\033[Gup5"'
run_case "erase-display-modes" 'seq 1 20; printf "\033[5;5H\033[0J"; echo; printf "\033[3;3H\033[1J"; printf "\033[H\033[2J\033[20;1Hbottom"'
run_case "repeated-chars" 'printf "a\033[20b\n"; printf "x\033[5b\033[3;10H\033[10b"'
run_case "utf8-accents" 'printf "acentuación: ñ é ü ç\ncombining: e\u0301 a\u0300\nzero width: a\u200bb\n"'
run_case "nul-and-controls" 'printf "a\000b\001c\n"'

tmux -L "$SOCK" kill-server 2>/dev/null

echo
echo "passed: $pass  known-diff: $known  failed: $fail"
if ((fail > 0)); then
  printf 'failed cases: %s\n' "${failed_names[*]}"
  exit 1
fi
