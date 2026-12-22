# sel User Manual

[English](user-manual.md) | [한국어](user-manual.ko.md) · [Back to README](../README.md)

This manual covers all features, shortcuts, configuration options, and workflows of **sel — Shell Explorer & Launcher**.

## Table of Contents

1. [Installation & Updates](#installation--updates)
2. [CLI Options](#cli-options)
3. [Navigation, Selection & Mouse](#navigation-selection--mouse)
4. [Keyboard Profiles](#keyboard-profiles)
5. [Configuration File](#configuration-file)
6. [Themes & Built-in Viewer](#themes--built-in-viewer)
7. [Quick Filter & Recursive Search](#quick-filter--recursive-search)
8. [Commands, Output View & History](#commands-output-view--history)
9. [Archives](#archives)
10. [Remote SFTP (Bookmarks & Recent Hosts)](#remote-sftp-bookmarks--recent-hosts)
11. [Subshell & Screen Peek](#subshell--screen-peek)

---

## Installation & Updates

### One-line Remote Install (Recommended)

Installs the latest prebuilt binary from GitHub Releases and verifies its SHA-256 checksum (supports Linux `x86_64`/`aarch64` and macOS `arm64`/`x86_64`).

```sh
curl -fsSL https://raw.githubusercontent.com/seraph92/sel/main/install.sh | bash
```

- Installs to `/usr/local/bin` when run as root, when writable, or when `sudo` succeeds (falls back automatically otherwise).
- For non-root users, installs to `~/.local/bin` and adds `export PATH="$HOME/.local/bin:$PATH"` to `~/.profile` without duplication.
- Running `./install.sh` inside a local clone builds from source via `cargo build --release --locked`.
- Pass a custom path as `./install.sh /path/to/dir` or set `SEL_INSTALL_DIR`.

### Self-Update & Rollback

```sh
sel update            # Check latest release and update if newer
sel update --check    # Only check if an update is available
sel update --list     # List published GitHub releases (-l)
sel update v0.2.0     # Install or roll back to a specific version
sel update --force    # Reinstall even if already on the same version
```

When launching the interactive TUI, `sel` checks GitHub Releases asynchronously with a short timeout (`--connect-timeout 2 --max-time 4`) so offline startup never stalls. If a newer version is available, a confirmation modal offers to download, verify SHA-256, replace the binary, and restart in place via `exec()`.

### Build from Source

Requires Rust (2024 edition):

```sh
cargo build --release --locked
cargo install --path . --locked
```

---

## CLI Options

`sel [options] [left_path [right_path]]`

| Option | Description |
|---|---|
| `update [--check\|--list\|-l\|--force\|<VERSION>]` | Self-update or switch to a specific release version |
| `--keys <profile>` | Choose key profile: `classic`, `mac`, `remote`, `remote-win`, `remote-mac` |
| `--lang ko\|en` | Override UI language (`SEL_LANGUAGE` or config `[general] language`) |
| `--theme <name>` | Choose color theme (`SEL_THEME` or config `[general] theme`) |
| `--config <path>` | Use a specific config file |
| `--check-config` | Validate config file and print warnings/errors |
| `--init-config` | Generate a commented sample config file |
| `--cwd-file <path>` | Write active panel directory to file on normal exit (`SEL_CWD_FILE`) |
| `--keytest` | Interactive key input diagnostics |
| `--keytest --check <profile>` | Check whether each profile key reaches the terminal over your host |
| `--ambiguous-wide` | Treat East Asian ambiguous-width characters as double-width |
| `-h`, `--help` | Show help |
| `-V`, `--version` | Show version |

---

## Navigation, Selection & Mouse

### Keyboard Navigation

- `Tab` switches between left and right panels.
- `↑` / `↓`, `PageUp` / `PageDown`, `Home` / `End` move the cursor.
- `Enter` (empty command line) enters directories, opens supported archives, or runs executable files.
- `Ctrl+PgUp` or `Enter` on `..` moves to the parent directory.
- `Backspace` only edits the command line text and never navigates up.
- `Alt+Enter` (`classic`) or `Ctrl+_` (`mac`, `remote`, `remote-mac`) inserts selected (or cursor) entry names into the command line with POSIX shell quoting (`insert_name`).

### Selection (Marking)

- `Insert` (or `Ctrl+T` / `Ctrl+S`) toggles selection on the current item and moves down.
- `+` opens a **pattern selection dialog** (default `*` — press `Enter` to select all, or enter a glob/substring/Korean initial/negation pattern).
- `-` opens a **pattern deselection dialog** (default `*` — clears all marks including hidden ones).
- `*` inverts selection across visible items.

### Mouse Support

- **Left click**: Focus panel and move cursor to the clicked entry.
- **Double click** (within 400 ms): Open directory, archive, or executable.
- **Right click**: Move to entry and toggle selection (mark).
- **Scroll wheel**: Scroll the hovered panel (or output view) by 3 lines.
- **Bottom hint bar**: Click slots `1`–`10` to trigger their actions.
- **Dialogs**: Click `[Yes]`/`[No]`, `Enter OK`/`Esc cancel`, `[1]`–`[6]` conflict/error buttons, palette/help rows, and scroll lists with the wheel.

> Hold `Shift+drag` (or `Option+drag` / `Fn+drag` on macOS) to select terminal text for copy/paste.

---

## Keyboard Profiles

Selection priority: `--keys` → `SEL_KEYS` → config `[general] keys` → auto-detection.

| Profile | Target Environment |
|---|---|
| `classic` | NC/MC-compatible layout for local Linux and SSH (`Alt+C` connect, `Alt+D` disconnect, `Alt+Enter` insert name) |
| `mac` | macOS terminals without requiring Fn or Option-as-Meta |
| `remote` | VS Code / JetBrains remote terminals |
| `remote-mac` | macOS client + Antigravity Remote |
| `remote-win` | Windows client + Antigravity Remote (avoids Ctrl+letter shortcuts) |

Switch profiles (and UI language) at runtime via the Palette (`F9` / `Ctrl+P` / `Ctrl+G` / `Esc 9`) → `Settings / Language`.
Press `Esc` followed by `1`–`0` within 800 ms in any profile to invoke the `classic` function keys (`Esc 1` Help, `Esc 5` Copy, `Esc 9` Palette, `Esc 0` Quit).

---

## Configuration File

Lookup order: `--config` → `SEL_CONFIG` → `$XDG_CONFIG_HOME/sel/config.toml` → `~/.config/sel/config.toml`.

Run `sel --init-config` to generate a commented template and `sel --check-config` to validate it.

```toml
[general]
keys = "classic"              # classic | mac | remote | remote-win | remote-mac
language = "en"               # ko | en
theme = "default"             # default | mono | light | preset or [theme.name]
ambiguous_wide = false

[keys]                        # Override bindings: "key" = "action" | "none"
"ctrl+enter" = "insert_name"

[keys_when_cmdline_empty]
"m" = "toggle_mark"

[commands]
interactive = ["glow", "k9s"]
interactive_remove = ["watch"]
force_color = true

[search]
exclude_dirs = [".git", "node_modules", "target"]
max_results = 10000
content_max_bytes = 8388608

[history]
persist = true
max_entries = 1000

[archive]
max_entries = 200000
max_extract_bytes = 8589934592
max_file_bytes = 4294967296
view_max_bytes = 67108864
name_encoding = "auto"        # auto | utf8 | cp949

[remote]
connect_timeout_secs = 10
request_timeout_secs = 30
read_chunk_kib = 32
inflight = 8
max_entries = 200000
edit_max_bytes = 16777216
interactive_auth = false

[subshell]
shell = ""
cd_on_enter = true
sync_cwd = true
buffer_kib = 1024
```

---

## Themes & Built-in Viewer

- Built-in themes include `default`, `mono`, `light`, and presets under Settings/Palette.
- `NO_COLOR` or `TERM=dumb` automatically forces monochrome output.
- Pressing `View` (`F3` / `Ctrl+V` / `Esc 3`) opens the built-in viewer with encoding detection, syntax highlighting, search, and safe stage cleanup for archive/remote files.

---

## Quick Filter & Recursive Search

- **Quick Filter** (`Ctrl+S` classic / `Ctrl+D` mac & remote / `=` remote-win): narrows the active panel instantly.
- **Recursive Find** (`Ctrl+F` / `F2` / `Esc 2`): searches filenames and file contents asynchronously with cancellation.
- Query syntax (AND of space-separated terms):
  - `report` — substring (Unicode NFC/NFD normalized)
  - `ㅂㄱㅅ` — Korean initial-consonant (choseong) match
  - `*.rs`, `a?c` — glob match
  - `!draft` — negation
  - Uppercase triggers case-sensitive matching

---

## Commands, Output View & History

- Type any command directly on the bottom command line and press `Enter` to run it in the active local directory.
- Captured output opens in the **Output View** with ANSI SGR color rendering and scroll support (`↑↓`, `PageUp`/`PageDown`, `Home`/`End`, mouse wheel).
- Press **`Enter`** (with empty command line), **`Esc`**, or **`Ctrl+O`** to return cleanly to the dual panels.
- Prefix with `!` (e.g., `!ls`) to run interactively on the main terminal and pause for `Enter` when done.
- Built-in `cd` supports `cd`, `cd -`, `cd ~/dir`, `cd "dir with spaces"`, and `cd sftp://user@host/path`.
- **Command History** (`Alt+H` classic / `Ctrl+T` mac / `Ctrl+X` remote): stored in `$XDG_STATE_HOME/sel/history` (`0600`). Commands starting with a leading space are not recorded.

### Shell Wrapper (`--cwd-file`)

```sh
sel() {
  local tmp; tmp="$(mktemp)" || return
  command sel --cwd-file "$tmp" "$@"
  if [ -s "$tmp" ]; then local d; d="$(cat "$tmp")"; [ -d "$d" ] && [ "$d" != "$PWD" ] && cd -- "$d"; fi
  rm -f -- "$tmp"
}
```

---

## Archives

Press `Enter` on supported archive files to browse them read-only like directories and copy items out to extract:

| Format | Extensions | External Command |
|---|---|---|
| zip, jar | `.zip` `.jar` | Built-in |
| tar, tar+gzip | `.tar` `.tar.gz` `.tgz` | Built-in |
| tar+bzip2 | `.tar.bz2` `.tbz2` `.tbz` | `bzip2` |
| tar+xz | `.tar.xz` `.txz` | `xz` |
| tar+zstd | `.tar.zst` `.tzst` | `zstd` |
| 7z, rar | `.7z` `.rar` | `7z` (`7za` / `7zz`) |

Includes path-traversal protection, symlink skipping, compression-bomb limits, and automatic CP949 filename decoding for non-UTF-8 Korean archives (`name_encoding = "auto"`).

---

## Remote SFTP (Bookmarks & Recent Hosts)

Requires system OpenSSH (`ssh`). Reuses `~/.ssh/config`, ssh-agent, and `known_hosts`.

### Opening the Connect Dialog

- `classic`: **`Alt+C`** connect · **`Alt+D`** disconnect
- `remote-win`: **`@`** connect
- All profiles: Palette → `Connect` / `Disconnect`, or `cd sftp://user@host[:port][/path]`

### Managing Bookmarks & Recent Connections

Inside the Connect dialog:

- **`[★]` Bookmarks** and **`[최근]` / `[Recent]` Recent hosts** appear together (deduplicated).
- Only **successful** connections are recorded in `$XDG_STATE_HOME/sel/recent_hosts` (`0600`, max 20).
- **`Enter`**: Connect to the selected item or typed address.
- **`Alt+B`**: Add the selected recent host or typed address to bookmarks (`[[remote.bookmarks]]` in `config.toml`).
- **`Alt+R`**: Rename the selected bookmark inline (`Enter` save, `Esc` cancel).
- **`Delete`**: Remove the selected recent host or bookmark (and update the file).

For advanced bookmark fields (`identity`, `interactive`), edit `config.toml` directly:

```toml
[[remote.bookmarks]]
name = "Production"
target = "dev@example.com:2222"
path = "/srv/app"
identity = "~/.ssh/id_ed25519"
interactive = false
```

---

## Subshell & Screen Peek

- **`Ctrl+]`** switches to a persistent interactive shell (PTY) using the normal terminal screen. Press `Ctrl+]` again to return to the panels with automatic cwd sync on Linux.
- **`Ctrl+\`** opens a read-only **Screen Peek** overlay showing the live subshell screen without leaving the panels. Press any key to close, or `Ctrl+]` to switch into the subshell.
