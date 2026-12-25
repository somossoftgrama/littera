#!/usr/bin/env bash
# Powerline separators drawn by littera's geometry renderer (no Nerd Font).
# Used to generate docs/images/powerline.png.

ESC=$'\033'
RESET="${ESC}[0m"
SEP=$'\ue0b0'
BONE="${ESC}[38;2;244;238;225m"

printf '%s' "${ESC}[48;2;31;111;92m${BONE} ~/projects/demo "
printf '%s' "${ESC}[48;2;42;58;94m${ESC}[38;2;31;111;92m${SEP}"
printf '%s' "${BONE} main "
printf '%s' "${ESC}[48;2;120;80;40m${ESC}[38;2;42;58;94m${SEP}"
printf '%s' "${BONE} rust 1.99 "
printf '%s\n' "${RESET}${ESC}[38;2;120;80;40m${SEP}${RESET}"
printf '\n'
printf '  %scargo test%s\n' "$BONE" "$RESET"
printf '  \033[38;2;87;215;160m✔\033[0m 462 passed in 0.42s\n'
printf '  \033[38;2;255;184;108m◆\033[0m box drawing, blocks and powerline are drawn as geometry\n'
