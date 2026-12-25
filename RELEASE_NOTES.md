# littera 0.1.2

Windows experience, shell integration and packaging release.

![littera terminal window](https://raw.githubusercontent.com/somossoftgrama/littera/main/docs/images/hero.png)

## Download

| Platform | File | Requires |
|---|---|---|
| Linux x86_64 | `littera-0.1.2-x86_64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40...) |
| Linux aarch64 | `littera-0.1.2-aarch64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer |
| Windows 10/11 | `littera-0.1.2-x86_64-pc-windows-msvc.zip` | DirectX 12 or OpenGL (GLES) |

Every release includes `SHA256SUMS` to verify the archives. Unpack and run `./littera` (or `littera.exe`). Each archive includes `README.md`, `LICENSE`, an English cross-platform `config.toml` example, and shell integration scripts under `contrib/shell-integration/`.

## What is new in 0.1.2

- **Clean Windows window titles:** raw executable paths emitted by PowerShell or cmd via OSC 0/2 (such as `C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe`) are shortened to `Littera: PowerShell`, `Littera: Command Prompt`, or the active subprocess (`ssh`, `git`, `python`).
- **Native Windows fonts by default:** `Cascadia Mono` and `Cascadia Code` are now the default font fallback on Windows.
- **Windows 11 DWM visual polish:** native dark titlebar via `DwmSetWindowAttribute`, plus optional `[window].backdrop` (`"none"`, `"mica"`, `"acrylic"`, `"tabbed"`) with hot reload.
- **Explorer context menu & `--cwd`:** run `littera.exe --register-context-menu` to add **Open in Littera** to Windows Explorer's right-click menu (current user, no admin required), and `--unregister-context-menu` to remove it. Added `--cwd PATH` on all platforms.
- **Shell integration scripts (`contrib/shell-integration/`):** ready-to-source snippets for PowerShell (`littera.ps1`), Bash (`littera.bash`) and Zsh (`littera.zsh`) emitting OSC 7 (working directory for new tabs) and OSC 133 (prompt jump marks).
- **Cross-platform English config example:** `crates/littera-config/examples/config.toml` is now in English with `shell` commented out for automatic platform detection.
- **WinGet manifest:** `packaging/winget/Softgrama.Littera/` ready for `winget install Softgrama.Littera`.

## Verification

- 483 automated tests on Linux CI (~476 on Windows), `cargo fmt`, `cargo clippy`, and 25 screen comparisons against tmux.
- MIT licensed. Built by [Softgrama](https://softgrama.com).
