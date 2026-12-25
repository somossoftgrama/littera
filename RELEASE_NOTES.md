# littera 0.1.0

A terminal emulator written in Rust: small, fast, GPU-rendered, and built around
the features a power user actually reaches for.

This is the first public release. It runs on Linux (X11 and Wayland) and on
Windows 10/11, from a single binary of about 4 MB.

## Download

| Platform | File | Requires |
|---|---|---|
| Linux x86_64 | `littera-0.1.0-x86_64-unknown-linux-gnu.tar.gz` | glibc 2.39+ (Ubuntu 24.04, Debian 13, Fedora 40 or newer) |
| Linux aarch64 | `littera-0.1.0-aarch64-unknown-linux-gnu.tar.gz` | glibc 2.39+ |
| Windows 10/11 x86_64 | `littera-0.1.0-x86_64-pc-windows-msvc.zip` | DX12 or Vulkan (tested on a GeForce GT 730) |

Each archive holds the binary, this repository's README and plan, and an example
configuration. Unpack it and run `./littera` (or `littera.exe`).

Graphics go through wgpu: Vulkan on Linux, DX12 on Windows. Machines without a
GPU can use Mesa's software Vulkan (lavapipe); it works, it is just slow.

## What it does

**Daily driving**

- Tabs: new, close, switch, click to select, close button, rename with F2,
  reorder with Ctrl+Shift+Alt+Left/Right.
- Scrollback view with search: Ctrl+Shift+F (`/`) forward, Ctrl+Shift+B (`?`)
  backward, a live footer with the match counter, every match highlighted and
  the focused one in the cursor color.
- Copy and paste, optional copy-on-select, bracketed paste, and Shift always
  bypasses mouse reporting so you can select text even when an app grabs the
  mouse.
- 24-bit and 256 colors, OSC 4/104 palette overrides, bold-as-bright, cursor
  shapes, IME input, wide characters and grapheme clusters.
- Font zoom (Ctrl+= / Ctrl+- / Ctrl+0), configuration hot reload, `import` of
  other config files, and keybindings with per-mode filters
  (`"Vi|~Search:Ctrl+Shift+F"`).

**For power users**

- Vi mode (Ctrl+Shift+Space): motions, `v` / `V` / Ctrl+v selection, `/` and `?`
  search, `y` to copy, Enter to open the URL under the cursor.
- Hints (Ctrl+Shift+O): labels over URLs, file paths, git hashes and IPv4
  addresses, so they can be copied or opened without touching the mouse.
- Box drawing, block elements, sextants and Powerline glyphs are drawn as
  geometry: crisp borders, no gaps between cells, and Powerline prompts without
  a Nerd Font.
- Shell integration: OSC 133 prompt marks with Ctrl+Shift+Up/Down to jump,
  OSC 7 (new tabs open in the current directory), OSC 8 hyperlinks (Ctrl+click),
  OSC 9/777 notifications (footer, window attention, optional `bell.command`),
  and an OSC 52 clipboard policy.
- Modern protocol bits: kitty keyboard protocol (disambiguate, report events,
  alternate keys, associated text), synchronized output (2026), SGR mouse
  (1006 and 1016 pixel), mode 1007 alternate scroll, DECRQM, the title stack
  (CSI 22/23 t), DEC special graphics charset and REP.
- `--hold` keeps the window open after a command exits; `--screenshot` renders
  offscreen to a PNG with no display (used by CI and for headless checks).

## Configuration

The config file is `$LITTERA_CONFIG`, `$XDG_CONFIG_HOME/littera/config.toml` or
`~/.config/littera/config.toml`. Start from
`crates/littera-config/examples/config.toml`: fonts, colors, window, cursor,
scrollback, shell, bell, mouse, selection, hints, OSC 52 policy and keys.
Unknown keys are reported as warnings instead of failing the whole file.

## Build from source

    cargo build --release --bin littera

Rust 1.99 or newer. On Linux, install `lld` and build with
`bash scripts/build-release.sh` to get the trimmed 4 MB binary.

## Numbers (release build)

- Binary: 4,051,016 bytes (3.75 MB with the X11-only feature set).
- 200,000 lines through the pty and parser: 0.10 s.
- Startup: 111 ms from launch to window on Windows; 0.16-0.27 s to first
  headless frame with software Vulkan.
- Memory: about 100 MB RSS on Linux with the software Vulkan driver (75 MB of
  that is the driver itself); 152 MB working set on Windows with DX12.
- 462 tests green in CI on Linux and Windows, plus a 25-case screen comparison
  against tmux.

## Known limits

- No sixel or kitty graphics protocol yet, no bidirectional text, no full
  grapheme-width mode 2027.
- Ligatures are not shaped yet.
- Wayland windows have no client-side decorations.
- The Linux binary is non-PIE and has no unwind tables: no backtraces, panics
  abort.
- The Linux builds need glibc 2.39 or newer.

## Credits

Built on the work of others: wgpu, winit, cosmic-text, vte, portable-pty,
arboard, swash and unicode-width. MIT licensed.
