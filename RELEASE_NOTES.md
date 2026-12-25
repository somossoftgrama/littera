# littera 0.1.0

littera is a terminal emulator: the window where you type commands. This one is
written in Rust, draws with your graphics card, and weighs about 4 MB. It began
as a small experiment and this is its first public release.

If you have used a terminal before, you will feel at home in a minute. If you
live in one all day, littera has a few extras you may enjoy: searchable
scrollback, a keyboard mode like the one in vim, and shortcuts to open links or
copy paths without reaching for the mouse.

![littera terminal window](https://raw.githubusercontent.com/somossoftgrama/littera/main/docs/images/hero.png)

## Download

| Platform | File | Requires |
|---|---|---|
| Linux x86_64 | `littera-0.1.0-x86_64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer (Ubuntu 24.04, Debian 13, Fedora 40...) |
| Linux aarch64 | `littera-0.1.0-aarch64-unknown-linux-gnu.tar.gz` | glibc 2.39 or newer |
| Windows 10/11 | `littera-0.1.0-x86_64-pc-windows-msvc.zip` | DirectX 12 or Vulkan |

Unpack the archive and run `./littera` (or `littera.exe`). Inside you will also
find the README, the roadmap and an example configuration file.

- **Linux**: needs glibc 2.39 or newer, which covers Ubuntu 24.04, Debian 13,
  Fedora 40 and anything more recent. On an older distribution, build from
  source (see below); it takes a few minutes.
- **Windows**: it uses DirectX 12 (or Vulkan). It ran fine on an old GeForce
  GT 730, so most computers from the last decade should be able to run it.
- **No graphics card?** Mesa's software Vulkan (lavapipe) works; it is just
  slow.

## A first run

    ./littera                     # opens your shell
    ./littera -- htop             # or a specific program
    ./littera --hold -- make      # keep the window open when the command ends

Press `Ctrl+Shift+T` for a new tab, `Ctrl+Shift+F` to search the scrollback,
`Ctrl+Shift+Space` for vi-style keyboard navigation, or `F11` for fullscreen.
Every key can be changed in the configuration.

## What you get

**Tabs.** Open, close and switch tabs; click one to focus it, close it with its
small x, rename it with F2 and move it around with `Ctrl+Shift+Alt+Left/Right`.

**Searchable scrollback.** `Ctrl+Shift+F` opens a search bar at the bottom of
the window. Every match is highlighted, the focused match stands out, and the
bar shows where you are ("3 of 12"). `Enter` goes to the next match and `Esc`
returns you to the prompt.

**Copy and paste.** Select with the mouse, or from the keyboard. Double click
picks a word, triple click a whole line, `Alt+drag` selects a block. Shift
always lets you select text, even in programs that capture the mouse.

**Keyboard first.** Vi mode (`Ctrl+Shift+Space`) lets you move with `h j k l`,
select with `v`, copy with `y`, jump to a match with `/`, and open the link
under the cursor with `Enter`. Hints (`Ctrl+Shift+O`) puts a small label over
every URL, path, git hash or IP address on screen: type the label and it is
copied or opened.

**Sharp boxes, no special font needed.** Box-drawing characters, block symbols
and Powerline separators are drawn by littera itself instead of borrowing them
from the font. Tables, file managers and fancy prompts line up cleanly without
gaps, even if you have never installed a Nerd Font.

**Programs and the terminal, talking to each other.** Modern shells and tools
can tell the terminal which folder they are in (new tabs open there), where
each prompt starts (`Ctrl+Shift+Up/Down` jumps between prompts), show clickable
links (`Ctrl+click` opens them), send a notification when a long task finishes,
change the color palette, and copy to the clipboard. These are the OSC 7, 8,
133, 9/777, 4/104 and 52 conventions, and littera speaks them.

**Modern input.** The kitty keyboard protocol (used by neovim, helix, fzf and
others), SGR mouse reporting, pixel-precise mouse events, and wheel scrolling
that works inside full-screen programs like `less` or `man`.

**Small comforts.** Font zoom (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`), configuration
reloaded as soon as you save it, custom keybindings with per-mode rules,
copy-on-select, a warning before closing a window with commands still running,
a bell that can flash the screen or run your own notification command.

**For scripts and headless machines.** `--screenshot out.png` renders a frame
to a PNG without needing a display, and `--hold` keeps a window open after a
command finishes.

## Configuration

One TOML file, at `$LITTERA_CONFIG`, `$XDG_CONFIG_HOME/littera/config.toml` or
`~/.config/littera/config.toml`. Start from
`crates/littera-config/examples/config.toml`: fonts, colors, window, cursor,
scrollback, shell, bell, mouse, selection, hints, clipboard policy and keys.
If a key is misspelled you get a warning and the rest of the file still works.

## Build from source

    cargo build --release --bin littera

Rust 1.99 or newer. On Linux, install `lld` and use
`bash scripts/build-release.sh` to get the trimmed 4 MB binary.

## The numbers

- The program is 4 MB (3.75 MB with X11 only).
- 200,000 lines of output go through the parser in 0.10 seconds.
- A window appears 111 ms after launch on Windows; a headless frame takes
  0.16-0.27 s with software Vulkan.
- Memory: around 100 MB on Linux with software Vulkan (75 MB of that is the
  driver itself) and 152 MB on Windows with DirectX 12. The graphics driver
  does most of the heavy lifting here; this is not a 20 MB terminal.
- 462 automated tests run on Linux and Windows for each change, plus a
  side-by-side comparison of 25 screen cases against tmux.

## Known limits

- No image protocols yet (sixel, kitty graphics), no right-to-left text, and
  grapheme widths (mode 2027) are not fully implemented.
- Programming ligatures are not shaped yet.
- On Wayland the window has no title bar drawn by the application.
- The Linux binary is non-PIE and carries no unwind tables: crash reports have
  no backtraces.
- The prebuilt Linux binaries need glibc 2.39 or newer.

## Thanks

littera stands on the work of others: wgpu, winit, cosmic-text, vte,
portable-pty, arboard, swash and unicode-width, among others.

MIT licensed.
