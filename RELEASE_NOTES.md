# littera 0.2.1

macOS Universal DMG, native keyboard shortcuts, and performance release.

![littera terminal window](https://raw.githubusercontent.com/somossoftgrama/littera/main/docs/images/hero.png)

## Download

| Platform | File | Requires |
|---|---|---|
| macOS (Universal) | `littera-0.2.1-universal-apple-darwin.dmg` | macOS 12 Monterey or newer (Apple Silicon M1-M4 + Intel x86_64) |
| Linux x86_64 | `littera-0.2.1-x86_64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40...) |
| Linux aarch64 | `littera-0.2.1-aarch64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer |
| Windows 10/11 | `littera-0.2.1-x86_64-pc-windows-msvc.zip` | DirectX 12 or OpenGL (GLES) |

Every release includes `SHA256SUMS` to verify the archives.
- On macOS, open `littera-0.2.1-universal-apple-darwin.dmg`, drag `Littera.app` into Applications, then right-click and select **Open** on first launch (ad-hoc code signature).
- On Linux and Windows, unpack and run `./littera` (or `littera.exe`).

## What is new in 0.2.1

- **macOS Universal DMG Support:** Universal binary packaging combining native Apple Silicon (`aarch64-apple-darwin`) and Intel 64-bit (`x86_64-apple-darwin`) architectures in a single drag-and-drop DMG installer.
- **macOS Native Keybindings:** Full support for `Cmd` shortcuts (`Cmd+C`, `Cmd+V`, `Cmd+T`, `Cmd+W`, `Cmd+F`, `Cmd++`, `Cmd+-`, `Cmd+0`) matching macOS HIG.
- **macOS System Integration:** Automatic fallback to SF Mono and Menlo system fonts, native Application Support configuration path (`~/Library/Application Support/littera/config.toml`), and proper windowing lifecycle.
- **PTY Drop Safety:** Hardened process cleanup with bounded non-blocking reap loops on macOS and Unix to prevent kernel waitpid hangs.

## Verification

- Automated tests on Linux, Windows, and macOS 15 (Apple Silicon), including GPU offscreen pixel verification, `cargo fmt`, `cargo clippy`, and screen comparisons.
- MIT licensed. Built by [Softgrama](https://softgrama.com).
