#!/usr/bin/env bash
# Scene: a terminal writing Rust code (diff-style). Used for the landing showcase.
ESC=$'\033'
R="${ESC}[0m"; B="${ESC}[1m"; D="${ESC}[2m"
MINT="${ESC}[38;2;120;230;170m"; BONE="${ESC}[38;2;238;233;222m"
AMBER="${ESC}[38;2;255;190;110m"; BLUE="${ESC}[38;2;140;180;255m"
VIOLET="${ESC}[38;2;200;160;255m"; CYAN="${ESC}[38;2;120;220;220m"
RED="${ESC}[38;2;255;130;130m"; GREY="${ESC}[38;2;120;130;150m"
GREENBG="${ESC}[48;2;24;52;38m"; DIMBG="${ESC}[48;2;22;24;30m"

p() { printf '%s\n' "$*"; }
ln() { printf '%s%3s %s' "${GREY}" "$1" "${R}"; }
add() { printf '%s%3s +%s%s%s\n' "${GREENBG}${GREY}" "$1" "${R}" "${GREENBG}" "$2"; }

p "${DIMBG}${GREY} littera${R}  ${MINT}●${R} ${BONE}src/grid.rs${R}  ${AMBER}✎ editing${R}  ${GREY}rust${R}"
ln 1;  p "${VIOLET}pub struct${R} ${BONE}Grid${R} ${GREY}{${R}"
ln 2;  p "    ${BONE}rows${R}${GREY}:${R} ${BLUE}Vec${R}${GREY}<${R}${BLUE}Row${R}${GREY}>,${R}"
ln 3;  p "    ${BONE}history${R}${GREY}:${R} ${BLUE}VecDeque${R}${GREY}<${R}${BLUE}Row${R}${GREY}>,${R}"
ln 4;  p "    ${BONE}limit${R}${GREY}:${R} ${MINT}usize${R}${GREY},${R}"
ln 5;  p "${GREY}}${R}"
ln 6;  p ""
ln 7;  p "${VIOLET}impl${R} ${BONE}Grid${R} ${GREY}{${R}"
ln 8;  p "    ${VIOLET}pub fn${R} ${AMBER}scroll_up${R}${GREY}(${R}${BONE}&mut self${R}${GREY}, ${R}${BONE}n${R}${GREY}: ${R}${MINT}usize${R}${GREY})${R} ${GREY}->${R} ${MINT}usize${R} ${GREY}{${R}"
add 9  "        ${VIOLET}let${R}${GREENBG} ${BONE}top${R}${GREENBG}${GREY}: ${R}${GREENBG}${BLUE}Vec${R}${GREENBG}${GREY}<${R}${GREENBG}${BLUE}Row${R}${GREENBG}${GREY}> = ${R}${GREENBG}${BONE}self${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}rows${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}drain${R}${GREENBG}${GREY}(${R}${GREENBG}${BONE}0${R}${GREENBG}${GREY}..${R}${GREENBG}${BONE}n${R}${GREENBG}${GREY}).${R}${GREENBG}${BONE}collect${R}${GREENBG}${GREY}();${R}"
add 10 "        ${VIOLET}if${R}${GREENBG} ${BONE}self${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}limit${R}${GREENBG} ${GREY}>${R}${GREENBG} ${BONE}0${R}${GREENBG} ${GREY}{${R}"
add 11 "            ${BONE}self${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}history${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}extend${R}${GREENBG}${GREY}(${R}${GREENBG}${BONE}top${R}${GREENBG}${GREY});${R}"
add 12 "            ${VIOLET}while${R}${GREENBG} ${BONE}self${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}history${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}len${R}${GREENBG}${GREY}() > ${R}${GREENBG}${BONE}self${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}limit${R}${GREENBG} ${GREY}{${R}"
add 13 "                ${BONE}self${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}history${R}${GREENBG}${GREY}.${R}${GREENBG}${BONE}pop_front${R}${GREENBG}${GREY}();${R}"
add 14 "            ${GREY}}${R}"
add 15 "        ${GREY}}${R}"
add 16 "        ${BONE}n${R}"
ln 17; p "    ${GREY}}${R}"
ln 18; p "${GREY}}${R}"
p ""
p "${GREY}  ✎ 8 insertions    ${MINT}●${R} ${BONE}compact${R}   ${GREY}Ln 16, Col 9${R}"
p ""
p "${MINT}${B}  ➜${R} ${BLUE}~/projects/littera${R} ${GREY}(main)${R} ${BONE}cargo test${R} ${MINT}✔${R}"
p "  ${GREY}   Compiling${R} littera-vt v0.2.0 ${GREY}(5 crates)${R}"
p "  ${MINT}${B}  Finished${R} ${BONE}test [unoptimized]${R} in ${AMBER}0.42s${R}"
p "  ${MINT}${B}  test result: ok.${R} ${BONE}488 passed; 0 failed; 0 ignored${R}"
