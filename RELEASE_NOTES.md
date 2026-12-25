# littera 0.2.0

Color emoji RGBA atlas and Kitty Graphics Protocol release.

![littera terminal window](https://raw.githubusercontent.com/somossoftgrama/littera/main/docs/images/hero.png)

## Download

| Platform | File | Requires |
|---|---|---|
| Linux x86_64 | `littera-0.2.0-x86_64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40...) |
| Linux aarch64 | `littera-0.2.0-aarch64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer |
| Windows 10/11 | `littera-0.2.0-x86_64-pc-windows-msvc.zip` | DirectX 12 or OpenGL (GLES) |

Every release includes `SHA256SUMS` to verify the archives. Unpack and run `./littera` (or `littera.exe`). Each archive includes `README.md`, `LICENSE`, an English cross-platform `config.toml` example, and shell integration scripts under `contrib/shell-integration/`.

## What is new in 0.2.0

- **Full-color emoji (RGBA glyph atlas):** dedicated `Rgba8UnormSrgb` GPU atlas and `fs_color` fragment pipeline alongside the R8 monochrome text atlas, rendering color emoji fonts (`Segoe UI Emoji`, `Noto Color Emoji`, `Apple Color Emoji`) in full color with zero overhead for monochrome text.
- **Kitty Graphics Protocol (`APC G ... ST`):**
  - Direct transmissions (`t=d`) in RGBA (`f=32`), RGB (`f=24`) and PNG (`f=100`), with optional zlib decompression (`o=z`) and multi-chunk transfers (`m=1`/`m=0`).
  - Actions: transmit (`a=t`), transmit and display (`a=T`), place (`a=p`) and delete (`a=d` with `a`/`A`/`i`/`I`/`c`/`C`), quiet response modes (`q=0|1|2`), and `C=1` cursor preservation.
  - GPU texture caching and scrollback-anchored image placements that scroll cleanly with terminal history, with strict memory caps (64 images, 16 MiB max decoded image).

## Verification

- 488 automated tests on Linux CI (~481 on Windows), including GPU offscreen pixel verification for Kitty Graphics, `cargo fmt`, `cargo clippy`, and 25 screen comparisons against tmux.
- MIT licensed. Built by [Softgrama](https://softgrama.com).
