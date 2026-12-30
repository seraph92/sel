# sel — Shell Explorer & Launcher

**English** | [한국어](README.ko.md)

A fast, keyboard- and mouse-friendly dual-pane TUI file manager for Linux, macOS, and Windows x64 terminals, written in Rust.
Browse local directories, archives, and remote SFTP servers side by side, run shell commands with live ANSI output, and open a shell with `Ctrl+]` (persistent on Linux and macOS).

![sel screenshot](docs/assets/screenshot.png)

## Features

- **Navigation and file operations** — Quick View, panel tabs, directory history, bookmarks, bulk rename and a background transfer queue.
- **Comparison and inspection** — Use the palette for selective directory sync, file diffs, Git reports, disk usage and error logs. See the [user manual](docs/user-manual.md).
- **More tools** — Press Esc 9 for trash and restore, ZIP/TAR creation, SHA-256, key bindings, layouts, Git staging and file activity. F8 permanently deletes. Regex replacement requires Python 3 and image previews require Pillow.
- **Dual-pane navigation & mouse support**: Tab or click to switch panels, double-click to enter, right-click to mark, wheel scroll, and clickable bottom function-key bar and dialog buttons.
- **Built-in viewer & themes**: Syntax-highlighted viewer with encoding detection and search, plus preset/custom themes (`NO_COLOR` and `TERM=dumb` aware).
- **Archive browsing**: Read-only exploration and safe extraction for `.zip`, `.jar`, `.tar`, `.tar.gz`/`.tgz`, `.tar.bz2`, `.tar.xz`, `.tar.zst`, `.7z`, and `.rar` (including CP949 Korean filename decoding).
- **Remote SFTP**: Uses system OpenSSH (`ssh`). Built-in Connect dialog with **bookmarks (`Alt+B` add, `Alt+R` rename, `Delete` remove)** and **persistent recent hosts** (successful connections only).
- **Quick filter & recursive search**: Instant filtering and cancelable filename/content search supporting globs, negation, and Korean initial-consonant (choseong) matching.
- **Commands & persistent subshell**: Built-in command line with POSIX-quoted name insertion (`Alt+Enter` / `Ctrl+_`), ANSI color output view (`Enter`/`Esc`/`Ctrl+O` to return), command history, and a live PTY subshell (`Ctrl+]`) with read-only screen peek (`Ctrl+\`).
- **5 key profiles & bilingual UI**: `classic`, `mac`, `remote`, `remote-mac`, and `remote-win`, plus runtime switching for profiles and language (English / Korean).
- **Self-update & rollback**: Built-in `sel update` command and non-blocking startup update check with SHA-256 verification and `exec()` restart.

## Quick Install

### Windows x64

Extract the Windows ZIP containing `sel.exe` and run it from Windows Terminal or PowerShell. Windows builds use the `x86_64-pc-windows-msvc.zip` suffix in [GitHub Releases](https://github.com/seraph92/sel/releases). To build locally with Rust and the MSVC toolchain, run `cargo build --locked --release` and use `.\target\release\sel.exe`.

```powershell
.\sel.exe
.\sel.exe --theme nord "C:\Users" "$HOME"
```

Windows uses `cmd.exe` for commands and Notepad as the default editor. Type `D:` to switch drives. Use `exit` to return from the shell. Persistent PTY sessions and shell peek are Unix-only. Windows SFTP uses OpenSSH keys or an agent, without the in-app password prompt. See the [Windows guide in Korean](docs/windows.md).

### Linux and macOS

Install the latest prebuilt binary (Linux `x86_64`/`aarch64`, macOS `arm64`/`x86_64`) without Rust or build tools:

```sh
curl -fsSL https://raw.githubusercontent.com/seraph92/sel/main/install.sh | bash
```

- Installs to `/usr/local/bin` (when root/writable/`sudo`) or `~/.local/bin` (adds `PATH` to `~/.profile` automatically).
- Running `./install.sh` inside a local clone builds from source via `cargo build --release --locked`.

## Self-Update & Version Switching

```sh
sel update            # Update to the latest release
sel update --check    # Check if an update is available
sel update --list     # List published GitHub releases (-l)
sel update v0.2.0     # Install or roll back to a specific version
sel update --force    # Reinstall even if already on the same version
```

## Build from Source

Requires Rust (2024 edition):

```sh
cargo build --release --locked
./target/release/sel
```

## Key Shortcuts (`classic`)

| Action | Shortcut |
|---|---|
| Switch / Swap panel | `Tab` / `Ctrl+U` |
| Mark item / Pattern select / Deselect / Invert | `Insert` / `+` / `-` / `*` |
| Insert selected name(s) into cmdline | `Alt+Enter` (`Ctrl+_` on `mac`/`remote`) |
| View / Edit / Copy / Move / Mkdir / Delete | `F3` / `F4` / `F5` / `F6` / `F7` / `F8` |
| Connect / Disconnect SFTP | `Alt+C` / `Alt+D` (`Alt+B` bookmark, `Alt+R` rename, `Del` remove) |
| Show hidden files | `Alt+.` (`Ctrl+B` on `mac`/`remote`) |
| Quick filter / Recursive find / History | `Ctrl+S` / `Ctrl+F` (`F2`) / `Alt+H` |
| Toggle output view | `Ctrl+O` (empty-cmdline `Enter`/`Esc` returns to panels) |
| Subshell / Subshell screen peek | `Ctrl+]` / `Ctrl+\` |
| Palette / Help / Quit | `F9` (`Ctrl+P`) / `F1` / `F10` |

> In every profile, `Esc` followed by `1`–`0` invokes the classic function keys (`Esc 1` Help, `Esc 5` Copy, `Esc 9` Palette, `Esc 0` Quit).

## Documentation

- **[User Manual (English)](docs/user-manual.md)** — full guide to options, profiles, configuration, archives, SFTP, subshell, and mouse controls.
- **[사용자 매뉴얼 (한국어)](docs/user-manual.ko.md)** — 전체 기능, 단축키, 설정, 압축, SFTP, 서브셸 상세 안내.
- **[한국어 README](README.ko.md)**
