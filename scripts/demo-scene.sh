#!/usr/bin/env bash
# Prints a colorful demo scene. Used to generate docs/images/*.png with
# ./target/release/littera --screenshot ... -- bash scripts/demo-scene.sh

ESC=$'\033'
RESET="${ESC}[0m"
BOLD="${ESC}[1m"
DIM="${ESC}[2m"
MINT="${ESC}[38;2;87;215;160m"
BONE="${ESC}[38;2;244;238;225m"
AMBER="${ESC}[38;2;255;184;108m"
BLUE="${ESC}[38;2;130;170;255m"
VIOLET="${ESC}[38;2;190;150;255m"
RED="${ESC}[38;2;255;120;120m"
GREY="${ESC}[38;2;120;130;150m"

line() { printf '%s\n' "$*"; }

# Banner
line "${MINT}${BOLD}  littera${RESET}${BONE}  ·  a terminal written in Rust${RESET}"
line "${GREY}  ────────────────────────────────────────────────────────────${RESET}"
line ""

# Prompt + command
line "${MINT}${BOLD}  ➜${RESET} ${BLUE}~/projects/demo${RESET} ${GREY}(main)${RESET}  ${BONE}git log --oneline -3${RESET}"
line "  ${AMBER}3f2a9c1${RESET} draw box characters with geometry, not font glyphs"
line "  ${AMBER}8b1d4e0${RESET} search the scrollback with a live match counter"
line "  ${AMBER}5c7f2a3${RESET} keyboard hints for links, paths and hashes"
line ""

# Box-drawn table
line "  ${BLUE}┌──────────────┬──────────────────┬──────────┐${RESET}"
line "  ${BLUE}│${RESET} ${BONE}${BOLD}feature      ${RESET}${BLUE}│${RESET} ${BONE}${BOLD}keys             ${RESET}${BLUE}│${RESET} ${BONE}${BOLD}status   ${RESET}${BLUE}│${RESET}"
line "  ${BLUE}├──────────────┼──────────────────┼──────────┤${RESET}"
line "  ${BLUE}│${RESET} search       ${BLUE}│${RESET} Ctrl+Shift+F     ${BLUE}│${RESET} ${MINT}● ready${RESET}  ${BLUE}│${RESET}"
line "  ${BLUE}│${RESET} vi mode      ${BLUE}│${RESET} Ctrl+Shift+Space ${BLUE}│${RESET} ${MINT}● ready${RESET}  ${BLUE}│${RESET}"
line "  ${BLUE}│${RESET} hints        ${BLUE}│${RESET} Ctrl+Shift+O     ${BLUE}│${RESET} ${MINT}● ready${RESET}  ${BLUE}│${RESET}"
line "  ${BLUE}└──────────────┴──────────────────┴──────────┘${RESET}"
line ""

# Truecolor gradient bar
bar=""
for i in $(seq 0 46); do
    r=$((40 + i * 4)); g=$((190 - i * 2)); b=$((140 + i * 2))
    bar+="${ESC}[48;2;${r};${g};${b}m ${RESET}"
done
line "  ${bar}"
line ""

# Colors, CJK, emoji
line "  ${MINT}rust${RESET}  ${AMBER}wgpu${RESET}  ${VIOLET}wgpu-core${RESET}  ${RED}winit${RESET}  ${BLUE}cosmic-text${RESET}  ${GREY}vte${RESET}"
line "  ${BONE}中文 · 日本語 · 한국어 · 🚀 · ✔${RESET}"
line ""
line "${MINT}${BOLD}  ➜${RESET} ${BLUE}~/projects/demo${RESET} "
