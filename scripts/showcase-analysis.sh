#!/usr/bin/env bash
# Scene: a terminal analyzing logs with the search bar. Used for the landing showcase.
ESC=$'\033'
R="${ESC}[0m"; B="${ESC}[1m"; D="${ESC}[2m"
MINT="${ESC}[38;2;120;230;170m"; BONE="${ESC}[38;2;238;233;222m"
AMBER="${ESC}[38;2;255;190;110m"; BLUE="${ESC}[38;2;140;180;255m"
VIOLET="${ESC}[38;2;200;160;255m"; RED="${ESC}[38;2;255;130;130m"
GREY="${ESC}[38;2;120;130;150m"

p() { printf '%s\n' "$*"; }

p "${MINT}${B}  ➜${R} ${BLUE}~/var/log${R} ${BONE}tail -f api.log${R}"
p ""
p "${GREY}12:04:11${R} ${MINT}INFO${R}  ${BONE}api${R}      ${GREY}POST${R} ${BLUE}/v1/render${R}   ${GREY}200${R}  ${AMBER}84ms${R}  ${GREY}req=8f1c ${GREY}node=api-2${R}"
p "${GREY}12:04:12${R} ${MINT}INFO${R}  ${BONE}api${R}      ${GREY}GET${R}  ${BLUE}/v1/health${R}   ${GREY}200${R}  ${AMBER}2ms${R}   ${GREY}req=2b90 ${GREY}node=api-2${R}"
p "${GREY}12:04:14${R} ${AMBER}WARN${R}  ${BONE}worker${R}   ${BONE}queue depth 128${R} on ${VIOLET}render-pool${R} ${GREY}req=9c02 ${GREY}node=worker-1${R}"
p "${GREY}12:04:15${R} ${RED}ERROR${R} ${BONE}worker${R}   ${RED}upstream timeout${R} after ${AMBER}3000ms${R} ${GREY}req=41d7 ${GREY}node=worker-1${R}"
p "${GREY}12:04:15${R} ${AMBER}WARN${R}  ${BONE}worker${R}   ${AMBER}retrying req=41d7${R} (${BONE}attempt 2/3${R}) ${GREY}node=worker-1${R}"
p "${GREY}12:04:16${R} ${MINT}INFO${R}  ${BONE}worker${R}   ${MINT}retry ok${R} in ${AMBER}412ms${R} ${GREY}req=41d7 ${GREY}node=worker-1${R}"
p "${GREY}12:04:18${R} ${MINT}INFO${R}  ${BONE}api${R}      ${GREY}POST${R} ${BLUE}/v1/render${R}   ${GREY}200${R}  ${AMBER}91ms${R}  ${GREY}req=55a1 ${GREY}node=api-1${R}"
p "${GREY}12:04:21${R} ${RED}ERROR${R} ${BONE}worker${R}   ${RED}upstream timeout${R} after ${AMBER}3000ms${R} ${GREY}req=7e3b ${GREY}node=worker-2${R}"
p "${GREY}12:04:22${R} ${AMBER}WARN${R}  ${BONE}worker${R}   ${AMBER}queue depth 140${R} on ${VIOLET}render-pool${R} ${GREY}req=0a18 ${GREY}node=worker-2${R}"
p "${GREY}12:04:24${R} ${MINT}INFO${R}  ${BONE}api${R}      ${GREY}GET${R}  ${BLUE}/v1/health${R}   ${GREY}200${R}  ${AMBER}3ms${R}   ${GREY}req=6c44 ${GREY}node=api-1${R}"
p ""
p "${MINT}${B}  ➜${R} ${BLUE}~/var/log${R} ${BONE}grep -c ${R}${AMBER}timeout${R}${BONE} api.log${R}   ${MINT}${B}2${R}"
p ""
