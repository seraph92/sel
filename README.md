# sel — Shell Explorer & Launcher

**English** | [한국어](README.ko.md)

A fast, keyboard- and mouse-friendly dual-pane TUI file manager for **Linux, macOS, and Windows x64** terminals, written in Rust.
Browse local directories, archives, and remote SFTP servers side by side, compare and sync folders, inspect Git status and diffs, run commands with live ANSI output, and switch into a shell with `Ctrl+]` (persistent PTY on Linux and macOS).

![sel screenshot](docs/assets/screenshot.png)

## Features (v1.0.0)

- **Dual-pane navigation, tabs & mouse**: Panel tabs (`Alt+N`/`W`/`J`/`K`, duplicate/reopen, optional `restore_tabs`), directory history (`Alt+←`/`→`), local bookmarks (`Alt+B`), path completion (`Alt+I`), layout switching (side-by-side / stacked / single), size unit cycling, and full mouse support (click, double-click, right-click mark, wheel scroll, hint bar & dialog buttons).
- **Quick View, built-in viewer & themes**: Opposite-panel Quick View (`Alt+V`) including SFTP, archive root, binary hex, and terminal image previews (PNG/JPEG/GIF/BMP/WebP via Python 3 + Pillow); syntax-highlighted viewer (`F3`) with encoding detection and search; preset & custom themes (`NO_COLOR` / `TERM=dumb` aware).
- **File operations & safety tools**: Copy, move, rename, mkdir, permanent delete (`F8`), **safe Trash & Restore**, **Bulk Rename** (templates, `replace:old=>new`, Python 3 `re:` regex with preview), **ZIP/TAR creation**, **SHA-256 checksum**, clipboard copy (name / path / relative path), and recent files list.
- **Archives**: Read-only browsing and safe extraction for `.zip`, `.jar`, `.tar`, `.tar.gz`/`.tgz`, `.tar.bz2`, `.tar.xz`, `.tar.zst`, `.7z`, and `.rar` (including CP949 Korean filename decoding).
- **Remote SFTP & background transfers**: Uses system OpenSSH (`ssh`) with automatic RTT-based window tuning (`2`/`4`/`8 MiB`), SSH config `Host` aliases, in-dialog bookmarks (`Alt+B` add, `Alt+R` rename, `Del` remove), successful-only recent hosts, **background transfer queue** (`B` to background, `Alt+T` to view, `P` to pause/resume, `+`/`-` reorder, `Del` drop), and error search with reconnect (`Ctrl+R`).
- **Compare, sync, Git & disk usage**: Recursive folder compare & selective bidirectional sync, side-by-side file diff (up to 2 MiB), Git branch/status/diff/staged/log/panel badges/staging, and logical disk usage analyzer (local & remote).
- **Search, commands & subshell**: Instant quick filter and cancelable recursive find (globs, negation, Korean initial-consonant matching); command line with POSIX-quoted name insertion (`Alt+Enter` / `Ctrl+_`), ANSI color output view (`Enter`/`Esc`/`Ctrl+O` to return), history, and live PTY subshell (`Ctrl+]`) with read-only screen peek (`Ctrl+\`).
- **5 key profiles, bilingual UI & self-update**: `classic`, `mac`, `remote`, `remote-mac`, `remote-win`, runtime key editor (`edit_keys`), English/Korean UI switching, and `sel update` with SHA-256 verification and rollback.

## Quick Install

### Linux and macOS

Install the latest prebuilt binary (`Linux x86_64`/`aarch64`, `macOS arm64`/`x86_64`) without Rust or build tools:

```sh
curl -fsSL https://raw.githubusercontent.com/seraph92/sel/main/install.sh | bash
```

- Installs to `/usr/local/bin` (when root/writable/`sudo`) or `~/.local/bin` (adds `PATH` to `~/.profile` automatically).
- Running `./install.sh` inside a local clone builds from source via `cargo build --release --locked`.

### Windows x64

Download the `x86_64-pc-windows-msvc.zip` asset from [GitHub Releases](https://github.com/seraph92/sel/releases), extract it, and run `sel.exe` in Windows Terminal or PowerShell:

```powershell
.\sel.exe
.\sel.exe --theme nord "C:\Users" "$HOME"
```

- Uses `cmd.exe` for commands and Notepad as the default editor. Type `D:` to switch drives.
- Persistent PTY subshell and screen peek are Unix-only; Windows SFTP uses OpenSSH keys or `ssh-agent` without in-app password prompts.
- See the [Windows guide (Korean)](docs/windows.md) for platform-specific details.

## Self-Update & Version Switching

```sh
sel update            # Update to the latest release
sel update --check    # Check if an update is available
sel update --list     # List published GitHub releases (-l)
sel update v1.0.0     # Install or roll back to a specific version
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
| Tabs: New / Close / Next / Prev | `Alt+N` / `Alt+W` / `Alt+J` / `Alt+K` |
| Dir history: Back / Forward | `Alt+←` / `Alt+→` |
| Local bookmarks / Path completion | `Alt+B` / `Alt+I` |
| Mark item / Pattern select / Deselect / Invert | `Insert` / `+` / `-` / `*` |
| Insert selected name(s) into cmdline | `Alt+Enter` (`Ctrl+_` on `mac`/`remote`) |
| Quick View (opposite panel) | `Alt+V` |
| View / Edit / Copy / Move / Mkdir / Delete | `F3` / `F4` / `F5` / `F6` / `F7` / `F8` |
| Bulk rename / Trash / Restore trash | `Alt+R` / `Alt+Delete` / `Alt+Insert` |
| Create ZIP / Copy absolute path | `Alt+Z` / `Alt+Y` |
| Layout / Size units / Reverse sort | `Alt+L` / `Alt+S` / `Ctrl+F4` |
| Compare & sync / File diff / Disk usage | `Alt+M` / `Alt+X` / `Alt+U` |
| Git status / Git panel badges | `Alt+G` / `Alt+P` |
| Recent files / Activity / Error search / Logs | `Alt+F` / `Alt+A` / `Alt+E` / `Alt+Q` |
| Transfer queue / Pause / Background | `Alt+T` / `P` / `B` |
| Connect / Disconnect SFTP | `Alt+C` / `Alt+D` (`Alt+B` add, `Alt+R` rename, `Del` remove) |
| Show hidden files | `Alt+.` (`Ctrl+B` on `mac`/`remote`) |
| Quick filter / Recursive find / History | `Ctrl+S` / `Ctrl+F` (`F2`) / `Alt+H` |
| Toggle output view | `Ctrl+O` (empty-cmdline `Enter`/`Esc` returns to panels) |
| Subshell / Subshell screen peek | `Ctrl+]` / `Ctrl+\` |
| Palette / Help / Quit | `F9` (`Ctrl+P`) / `F1` / `F10` |

> In every profile, `Esc` followed by `1`–`0` invokes the classic function keys (`Esc 1` Help, `Esc 5` Copy, `Esc 9` Palette, `Esc 0` Quit). Palette-only tools (`trash`, `bulk_rename`, `compare_dirs`, `file_diff`, `git_status`, `disk_usage`, `checksum`, `create_zip`, `edit_keys`, `cycle_layout`, etc.) are documented in the [User Manual](docs/user-manual.md).

## Documentation

- **[User Manual (English)](docs/user-manual.md)** — Complete guide to all v1.0.0 features, CLI options, config, shortcuts, and tools.
- **[사용자 매뉴얼 (한국어)](docs/user-manual.ko.md)** — 전체 v1.0.0 기능, 옵션, 설정, 단축키, 확장 도구 상세 안내.
- **[Release Notes (v1.0.0)](docs/releases/v1.0.0.md)** · **[Windows Guide (KO)](docs/windows.md)** · **[한국어 README](README.ko.md)**
