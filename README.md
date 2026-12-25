# littera

Terminal emulator written in Rust: multi-platform, low footprint, and only the
features a power user actually uses.

Status: **0.1.0** — phases 0-2 complete: window, GPU renderer, pty, keyboard,
selection, clipboard, tabs, scrollback with search, vi mode, hints, box-drawing
geometry, config hot reload. See [docs/plan.md](docs/plan.md) for the backlog and
[RELEASE_NOTES.md](RELEASE_NOTES.md) for the release summary.

## Download

Prebuilt binaries for Linux (x86_64, aarch64) and Windows (x86_64) are on the
[releases page](../../releases). Linux needs glibc 2.39 or newer; Windows needs
DX12 or Vulkan.

## Layout

| Crate | Role |
|---|---|
| `crates/littera-vt` | ANSI/VT parser handler, grid, scrollback, reflow, responses. No GUI. |
| `crates/littera-pty` | Pty session (ConPTY on Windows, `openpty` on Unix) on top of `portable-pty`. |
| `crates/littera-input` | Key and mouse encoding: legacy, app cursor keys, kitty keyboard, SGR/X10 mouse. |
| `crates/littera-config` | TOML config with defaults, warnings for unknown keys, clamping, hex colors. |
| `crates/littera-select` | Selection model (linear, block, word, line) and scrollback search. |
| `crates/littera-vi` | Vi mode state machine: motions, selections, search, open URL. |
| `crates/littera-hints` | Keyboard hints: URLs, paths, hashes and IPv4 in the visible rows. |
| `crates/littera-render` | wgpu renderer: cosmic-text shaping, R8 glyph atlas, quads, cursor, selection. |
| `crates/littera-app` | winit window, event loop, tabs, clipboard, `--screenshot` and `--window-smoke`. |
| `crates/littera-dump` | `vt-dump`: runs a command in a pty (or replays bytes) and prints the screen. |

## Run it

```sh
cargo build --release --bin littera
./target/release/littera                          # your shell
./target/release/littera -- sh -c 'ls --color'    # a specific command
./target/release/littera --screenshot shot.png    # offscreen PNG, no display needed
./target/release/littera --window-smoke           # open, draw, exit (CI)
bash scripts/build-release.sh                     # trimmed Linux binary (4.05 MB, Wayland + X11)
bash scripts/build-release.sh -p littera-app --no-default-features   # 3.75 MB, X11 only
```

Config lives in `$LITTERA_CONFIG`, `$XDG_CONFIG_HOME/littera/config.toml` or
`~/.config/littera/config.toml` (see `crates/littera-config/examples/config.toml`).

Default keys (all rebindable in `[keys]`):

| Action | Keys |
|---|---|
| New tab, close tab | `Ctrl+Shift+T`, `Ctrl+Shift+W` |
| Switch tabs | `Ctrl+PageUp`, `Ctrl+PageDown` |
| Copy, paste | `Ctrl+Shift+C`, `Ctrl+Shift+V` |
| Search forward, backward | `Ctrl+Shift+F`, `Ctrl+Shift+B` |
| Scroll page, half page, top, bottom | `Shift+PageUp/Down`, `Ctrl+Shift+PageUp/Down`, `Ctrl+Shift+Home/End` |
| Previous, next prompt (OSC 133) | `Ctrl+Shift+Up`, `Ctrl+Shift+Down` |
| Font size, reset | `Ctrl+=`, `Ctrl+-`, `Ctrl+0` |
| Vi mode, hints | `Ctrl+Shift+Space`, `Ctrl+Shift+O` |
| Rename tab, move tab | `F2`, `Ctrl+Shift+Alt+Left/Right` |
| Clear scrollback, fullscreen, quit | `Ctrl+Shift+K`, `F11`, `Ctrl+Shift+Q` |

Mouse: drag to select, double click for a word, triple click for a line,
Alt+drag for a block, Ctrl+click to open a hyperlink, wheel to scroll (Shift+wheel
always scrolls, even when the app captures the mouse).

## Verification

```sh
cargo test --workspace              # 462 tests
./scripts/difftest.sh               # 25 cases compared against tmux capture-pane
./scripts/screenshot.sh             # offscreen PNG via llvmpipe (no display)
./scripts/window-smoke.sh           # real window under xvfb-run
./scripts/window-capture.sh out.png # grab the real window with ffmpeg x11grab
```

`scripts/difftest.sh` runs the same shell command under `tmux` and under
`vt-dump`, then diffs the screens. Current state: 23 identical, 2 known
differences where tmux departs from the standard:

- DEC special graphics charset: tmux `capture-pane` returns the raw bytes
  (`lqqk`) instead of the box-drawing glyphs. We translate them, like xterm.
- `REP`: tmux forgets the last character after a cursor move. ECMA-48 repeats
  the preceding graphic character in the data stream, which is what we do.

## Measured (aarch64, release, LTO, `opt-level = "z"`)

| Item | Value |
|---|---|
| `littera` binary | 4,051,016 bytes (4.05 MB, 3.86 MiB) |
| `littera` binary, X11 only (`--no-default-features`) | 3,746,136 bytes (3.75 MB, 3.57 MiB) |
| Release archive (tar.gz) | 2.28 MB |
| `vt-dump` binary | 529 KB |
| 200k lines through pty + parser | 0.10 s, ~5 MB RSS |
| RSS, real window under Xvfb (llvmpipe) | 106 MB max (75 MB is the software Vulkan driver floor) |
| Windows 11, GT 730 (DX12): window handle / working set | 111 ms / 152 MB |
| Startup to first screenshot frame | 0.16–0.27 s (0.07 s is adapter+device init on llvmpipe) |
| Offscreen screenshot 900x520, 104x28 grid | 2912 cells, valid PNG, no display |
| Window smoke under Xvfb (llvmpipe Vulkan) | 72 frames in 1.5 s, 3224 cells |
| 462 tests | ~3 s once compiled |
| Cold release build of the workspace | ~4 min on 2 vCPU |

Size history: 5.84 MB at the end of phase 1, 4.00 MB after the trim pass.

| Trim | Saved |
|---|---|
| wgpu: only the native backend per OS (Vulkan / DX12 / Metal), no GLSL output | ~450 KB |
| winit without `wayland-csd-adwaita` (no client-side decorations on Wayland) | ~250 KB |
| cosmic-text without `fontconfig` (fontdb scans the standard dirs) | ~60 KB |
| non-PIE link (no `.rela.dyn`), lld `--icf=all`, packed segments | ~440 KB |
| `.eh_frame` / `.eh_frame_hdr` removed after link (`objcopy`), panic=abort | ~680 KB |
| LLVM machine outliner (aarch64 only) | ~30 KB |
| hand-written PNG container instead of the `png` crate | ~20 KB |

Trade-offs taken: the Linux binary is non-PIE (fixed load address, no ASLR for
it), has no unwind tables (no backtraces; panics abort), and Wayland windows
have no client-side title bar unless the compositor draws one.

## Environment notes

- Linux builds need `lld` (`apt-get install lld`); `.cargo/config.toml` selects
  it, and `scripts/build-release.sh` runs the post-link trim. Plain
  `cargo build --release` gives a working 4.7 MB binary; the script gives 4.0 MB.
- X11 needs `libxkbcommon-x11` (winit requirement). Installed on the VPS.
- GPU-less machines work through Mesa lavapipe (Vulkan software): set
  `WGPU_BACKEND=vulkan` and `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`.
- Windows was verified on real hardware (Windows 11, GeForce GT 730, DX12):
  window, CJK text, emoji, no console window. macOS is wired in code but not tested.
- CI runs on GitHub Actions: tests on Linux and Windows, difftest against tmux,
  offscreen screenshot through lavapipe, and release archives for three targets.

## Features

Tabs, scrollback view with search (footer, match counter, highlighted matches),
vi mode (motions, visual selection, search, open URL), keyboard hints for URLs,
paths, hashes and IPs, box drawing and powerline drawn as geometry, config hot
reload with `import`, keybindings with per-mode filters, OSC 52 clipboard
policy, bell command and visual bell, OSC 4/104 palette, DECRQM, title stack,
mode 1007, Shift bypassing mouse reporting, font zoom, copy on select, confirm
on exit with running children, `--hold`.

## Core facts worth knowing

- Cells are 24 bytes: `char`, packed `Attrs` (16 B), cluster id. Wide chars use
  a continuation cell (`'\0'`); combining marks intern into a small string pool.
- Rows store only up to their last non-blank cell, which keeps scrollback cheap.
- Cursor keeps a `pending_wrap` flag (last column is written but the wrap has
  not happened yet); autowrap off leaves no pending wrap.
- Erase operations use background color erase (BCE): the pen's bg only.
- Resize reflows the primary screen and scrollback (soft wraps are rebuilt from
  `Row::wrapped`); the alternate screen truncates and pads.
- Emoji render as monochrome masks for now (the atlas is R8 coverage).
- Not in the core yet: sixel and kitty graphics, OSC 1337, DCS passthrough,
  bidi, mode 2027 grapheme widths. Tracked in docs/plan.md.
