# littera 0.1.1

This is a security, input and stability release following a full code and site audit of 0.1.0.

![littera terminal window](https://raw.githubusercontent.com/somossoftgrama/littera/main/docs/images/hero.png)

## Download

| Platform | File | Requires |
|---|---|---|
| Linux x86_64 | `littera-0.1.1-x86_64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40...) |
| Linux aarch64 | `littera-0.1.1-aarch64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer |
| Windows 10/11 | `littera-0.1.1-x86_64-pc-windows-msvc.zip` | DirectX 12 or OpenGL (GLES) |

Every release includes `SHA256SUMS` to verify the archives. Unpack the archive and run `./littera` (or `littera.exe`). Inside you will also find the README, the MIT license and an example configuration file.

## What changed in 0.1.1

### Security
- **Windows link opening:** uses `ShellExecuteW` directly instead of `cmd /C start`, preventing command injection and preserving `&` in URLs.
- **URL scheme allowlist:** only `http://`, `https://` and `mailto:` open immediately; `file://`, UNC paths, local hint paths and custom schemes show the real target and ask for `(y/N)` confirmation.
- **Safer pasting:** strips `ESC`, C1 controls and dangerous C0 controls (keeping tab and newlines) so clipboard text cannot break out of bracketed paste, and asks for confirmation before pasting multiple lines without bracketed paste.
- **Safer tab close (Unix):** sends `SIGHUP` to the child process group and reaps it before releasing the PTY writer so closing a tab never executes a half-typed command.
- **OSC 7 hardening:** accepts only empty or local hosts and rejects `//` and `\\` (UNC) paths.

### Input, mouse and tabs
- Bare modifiers (`Shift`, `Ctrl`, `AltGr`, `CapsLock`, `Super`), dead keys and media keys no longer send `ESC` or dismiss overlays.
- Unified tab bar layout and pointer hit-testing so clicks and close buttons match what is drawn.
- Ignoring zero-sized resizes prevents minimizing on Windows from reflowing the grid to 1x1 and trimming scrollback.
- Reflow resize preserves a trailing blank cursor row when scrollback exists (e.g. `tail -f`).
- Full mouse reporting: right and middle buttons, drag motion in mode 1002, and Shift always bypassing mouse reporting for selection.
- Fixed Linux `Ctrl+Alt+letter` chords (AltGr fallback is now Windows-only), Spanish layout zoom (`Ctrl++` and `Ctrl+Shift+=`), uniform-length hint labels, `n`/`N` cursor movement in vi mode, `Esc` restoring scroll position in search, trailing spaces preserved when copying wrapped lines, and Kitty flag 8 functional key codes.

### Lifecycle, rendering and VT emulation
- Moved PTY writes to a dedicated thread with a bounded queue and bounded the PTY reader channel.
- Tabs close on shell `exit` / EOF unless `--hold` is passed (and `-- cmd` no longer exits the whole app if another tab was opened).
- Glyph atlas resets and redraws cleanly when full; search highlights only scan visible rows; shared clipboard handle keeps X11 copies alive; cursor blinking and `Lost`/`Outdated` surface redraws fixed; bell command is rate-limited.
- VT fixes: reject unexpected CSI intermediates (`CSI >4;2m`), LF outside scroll region, per-screen DECSC/DECRC with charset and resize clamping, clear `wrapped` on EL(0), ED 3 shifts prompt marks and resets `display_offset`, OSC rejoins `;` parameters and ignores `9;4` progress, scroll/IL/DL fill with current background, bounded combining clusters and OSC 8 links.
- CLI and quality: added `-V`/`--version`, `--screenshot=PATH`, safe handling of non-UTF-8 args, fallback to defaults on invalid config, `selection.semantic_escape_chars` wired to double-click, English UI status messages, and `cargo fmt` + `cargo clippy` checks in CI.

## The numbers

- Binary size: 4-5 MB (4.06 MB Linux ARM64, 4.47 MB Windows, 5.03 MB Linux x86_64; 3.75 MB ARM64 X11-only).
- 481 automated tests on Linux CI (~474 on Windows), plus 25 screen comparisons against tmux.
- MIT licensed. Built by [Softgrama](https://softgrama.com).
