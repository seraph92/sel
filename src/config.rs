//! 선택적 설정을 항목별로 검증하고 적용 직전까지 기존 상태를 보존한다.
use crate::{
    app::{AppState, Dialog},
    archive::name::NameEncoding,
    input::{keymap::Keymap, profile},
    text,
    ui::theme::Theme,
};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use toml::{Table, Value};

#[derive(Default, Debug)]
pub struct Config {
    pub keys_profile: Option<String>,
    pub language: Option<crate::i18n::Language>,
    pub theme: Option<String>,
    pub editor: Option<String>,
    pub ambiguous_wide: Option<bool>,
    pub restore_tabs: bool,
    pub user_keys: Vec<(String, String)>,
    pub user_keys_empty: Vec<(String, String)>,
    pub themes: Vec<ThemeSpec>,
    pub commands: CommandsConfig,
    pub search: SearchConfig,
    pub history: HistoryConfig,
    pub archive: ArchiveConfig,
    /// `[archive] name_encoding`(비UTF-8 압축 항목 이름 해석)
    pub archive_name_encoding: NameEncoding,
    /// `[archive] tools`(bzip2/xz/zstd/7z 명령 경로 덮어쓰기)
    pub archive_tools: crate::archive::tools::Tools,
    pub remote: RemoteConfig,
    pub viewer: crate::viewer::Options,
    pub subshell: SubshellConfig,
    pub bookmarks: Vec<Bookmark>,
    /// `interactive = true`인 즐겨찾기 이름(`Bookmark` 구조는 동결이라 별도로 둔다).
    pub interactive_bookmarks: Vec<String>,
}
impl Config {
    /// 이 접속에 쓸 `[remote]` 설정. 전역 `interactive_auth`가 꺼져 있어도 같은 대상·키의
    /// `interactive = true` 즐겨찾기로 접속하면 대화형 인증이 켜진다.
    pub fn remote_for(&self, spec: &crate::sftp::ConnectSpec) -> RemoteConfig {
        let mut r = self.remote.clone();
        if !r.interactive_auth
            && self.bookmarks.iter().any(|b| {
                self.interactive_bookmarks.contains(&b.name)
                    && b.target == spec.target
                    && b.identity == spec.identity
            })
        {
            r.interactive_auth = true;
        }
        r
    }
}
#[derive(Debug)]
pub struct ThemeSpec {
    pub name: String,
    pub values: Table,
}
#[derive(Debug)]
pub struct CommandsConfig {
    pub interactive: Vec<String>,
    pub interactive_remove: Vec<String>,
    pub force_color: bool,
}
impl Default for CommandsConfig {
    fn default() -> Self {
        Self {
            interactive: vec![],
            interactive_remove: vec![],
            force_color: true,
        }
    }
}
#[derive(Debug)]
pub struct SearchConfig {
    pub exclude_dirs: Vec<String>,
    pub max_results: usize,
    pub content_max_bytes: u64,
}
impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            exclude_dirs: [".git", "node_modules", "target"].map(String::from).into(),
            max_results: 10000,
            content_max_bytes: 8388608,
        }
    }
}
/// `[archive]` 설정. 모든 값은 0보다 커야 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveConfig {
    pub max_entries: usize,
    pub max_extract_bytes: u64,
    pub max_file_bytes: u64,
    pub view_max_bytes: u64,
}
impl Default for ArchiveConfig {
    fn default() -> Self {
        Self {
            max_entries: 200_000,
            max_extract_bytes: 8 << 30,
            max_file_bytes: 4 << 30,
            view_max_bytes: 64 << 20,
        }
    }
}
/// `[remote]` 설정. 비밀번호·키 내용은 어떤 항목으로도 받지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConfig {
    pub connect_timeout_secs: u64,
    pub request_timeout_secs: u64,
    /// 읽기 청크 크기(KiB, 4~128)
    pub read_chunk_kib: usize,
    /// 동시에 보내 둘 요청 수(1~32)
    pub inflight: usize,
    pub max_entries: usize,
    pub ssh_config: Option<PathBuf>,
    /// 원격 파일 편집(F4)으로 내려받을 수 있는 최대 크기(바이트)
    pub edit_max_bytes: u64,
    /// 모든 접속에서 SSH 대화형 인증(암호·패스프레이즈·호스트 키 확인)을 허용한다. 기본은 켜짐. false이면 BatchMode를 사용한다.
    pub interactive_auth: bool,
}
impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            connect_timeout_secs: 10,
            request_timeout_secs: 30,
            read_chunk_kib: 32,
            inflight: 8,
            max_entries: 200_000,
            ssh_config: None,
            edit_max_bytes: 16 << 20,
            interactive_auth: true,
        }
    }
}
/// `[subshell]` 설정.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubshellConfig {
    /// 비우면 `$SHELL`, 없으면 `/bin/sh`.
    pub shell: String,
    /// 진입 시 셸이 한가하면 활성 패널 경로로 `cd`.
    pub cd_on_enter: bool,
    /// 복귀 시 셸의 현재 디렉터리로 활성 패널 이동.
    pub sync_cwd: bool,
    /// 패널 화면 동안 셸 출력 보관량(KiB, 64~16384).
    pub buffer_kib: usize,
}
impl Default for SubshellConfig {
    fn default() -> Self {
        Self {
            shell: String::new(),
            cd_on_enter: true,
            sync_cwd: true,
            buffer_kib: 1024,
        }
    }
}
/// `[[remote.bookmarks]]` 항목. `identity`는 키 파일의 경로만 저장한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub name: String,
    pub target: crate::sftp::Target,
    pub identity: Option<PathBuf>,
}
#[derive(Debug)]
pub struct HistoryConfig {
    pub persist: bool,
    pub max_entries: usize,
}
impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            persist: true,
            max_entries: 1000,
        }
    }
}

#[derive(Default, Debug)]
pub struct Loaded {
    pub config: Config,
    pub warnings: Vec<ConfigIssue>,
}
#[derive(Debug)]
pub struct ConfigIssue {
    pub path: String,
    pub message: String,
    pub fatal: bool,
}
impl ConfigIssue {
    pub fn warning(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
            fatal: false,
        }
    }
    pub fn line(&self) -> String {
        text::sanitize_display(&format!("{}: {}", self.path, self.message))
    }
}
#[derive(Default)]
pub struct Env {
    pub config: Option<PathBuf>,
    pub xdg: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub keys: Option<String>,
}
impl Env {
    pub fn current() -> Self {
        Self {
            config: env::var_os("SEL_CONFIG").map(Into::into),
            xdg: env::var_os("XDG_CONFIG_HOME")
                .filter(|s| !s.is_empty())
                .map(Into::into),
            home: env::home_dir(),
            keys: env::var("SEL_KEYS").ok(),
        }
    }
    fn candidates(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.xdg
            .iter()
            .map(|p| p.join("sel/config.toml"))
            .chain(self.home.iter().map(|p| p.join(".config/sel/config.toml")))
    }
}
pub fn config_path(cli: Option<&Path>, env: &Env) -> Option<PathBuf> {
    cli.map(Path::to_owned)
        .or_else(|| env.config.clone())
        .or_else(|| env.candidates().find(|p| p.try_exists().unwrap_or(true)))
}
/// 키 프로파일 저장 대상: 기존 설정 파일, 없으면 첫 후보 경로.
pub fn save_path(cli: Option<&Path>, env: &Env) -> Option<PathBuf> {
    config_path(cli, env).or_else(|| env.candidates().next())
}
fn is_header(line: &str, name: &str) -> bool {
    let t = line.trim();
    t.strip_prefix('[')
        .and_then(|r| r.split_once(']'))
        .is_some_and(|(n, rest)| {
            n.trim() == name
                && !n.starts_with('[')
                && matches!(rest.trim_start().chars().next(), None | Some('#'))
        })
}
fn is_any_header(line: &str) -> bool {
    line.trim_start().starts_with('[')
}
/// 설정 파일 `[general]` 표의 문자열 한 줄만 최소 수정한 새 내용을 만든다.
fn edit_field(old: &str, section: &str, field: &str, name: &str) -> Result<String, String> {
    let eol = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let key = if section == "general" {
        field.to_owned()
    } else {
        Value::String(field.into()).to_string()
    };
    let entry = format!("{key} = {}", Value::String(name.into()));
    let mut lines: Vec<String> = old.split_inclusive('\n').map(str::to_owned).collect();
    let has_keys = old
        .parse::<Table>()
        .ok()
        .is_some_and(|t| t.contains_key(section));
    let header = lines.iter().position(|l| is_header(l, section));
    if has_keys && header.is_none() {
        return Err(crate::i18n::pick(
            "[general]이 표 머리글 형태가 아니라 자동으로 수정할 수 없습니다",
            "Cannot edit general settings without a [general] header",
        )
        .into());
    }
    match header {
        None => {
            if let Some(last) = lines.last_mut()
                && !last.ends_with('\n')
            {
                last.push_str(eol)
            }
            if !lines.is_empty() {
                lines.push(eol.to_owned())
            }
            lines.push(format!("[{section}]{eol}"));
            lines.push(format!("{entry}{eol}"));
        }
        Some(h) => {
            let end = (h + 1..lines.len())
                .find(|&i| is_any_header(&lines[i]))
                .unwrap_or(lines.len());
            let found = (h + 1..end).find(|&i| {
                let t = lines[i].trim_start();
                let key = t.split('=').next().unwrap_or("").trim();
                t.contains('=')
                    && (key == field
                        || key == format!("\"{field}\"")
                        || key == format!("'{field}'"))
            });
            if let Some(i) = found {
                let line = &lines[i];
                let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                let after = line.split_once('=').map_or("", |(_, v)| v.trim_start());
                // 값 뒤의 주석은 보존한다(값은 따옴표 문자열만 취급).
                let tail = after
                    .chars()
                    .next()
                    .filter(|ch| matches!(ch, '"' | '\''))
                    .and_then(|quote| after[1..].split_once(quote))
                    .map(|(_, rest)| rest.trim_end_matches(['\r', '\n']))
                    .unwrap_or("");
                let tail = if tail.trim_start().starts_with('#') {
                    tail
                } else {
                    ""
                };
                let ending = if line.ends_with("\r\n") {
                    "\r\n"
                } else if line.ends_with('\n') {
                    "\n"
                } else {
                    ""
                };
                lines[i] = format!("{indent}{entry}{tail}{ending}");
            } else {
                if !lines[h].ends_with('\n') {
                    lines[h].push_str(eol)
                }
                lines.insert(h + 1, format!("{entry}{eol}"));
            }
        }
    }
    Ok(lines.concat())
}
/// 설정 파일의 `[general] keys`(프로파일 이름)만 바꿔 원자적으로 저장한다(주석·다른 항목 보존).
pub fn save_keys_profile(path: &Path, name: &str) -> Result<(), String> {
    if !profile::NAMES.contains(&name) {
        return Err(crate::localized!(
            format,
            "알 수 없는 키 프로파일: {name}",
            "Unknown key profile: {name}"
        ));
    }
    save_general(path, "keys", name)
}
pub fn save_language(path: &Path, language: crate::i18n::Language) -> Result<(), String> {
    save_general(path, "language", language.code())
}
pub fn save_theme(path: &Path, name: &str) -> Result<(), String> {
    save_general(path, "theme", name)
}
pub fn save_editor(path: &Path, name: &str) -> Result<(), String> {
    save_general(path, "editor", name)
}
fn save_general(path: &Path, field: &str, name: &str) -> Result<(), String> {
    save_field(path, "general", field, name)
}
pub(crate) fn save_field(
    path: &Path,
    section: &str,
    field: &str,
    name: &str,
) -> Result<(), String> {
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let existing = match fs::read(&target) {
        Ok(b) => Some(String::from_utf8(b).map_err(|_| {
            crate::i18n::pick(
                "설정 파일이 UTF-8이 아니어서 저장하지 않았습니다",
                "Not saved. Config is not UTF-8.",
            )
        })?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            return Err(crate::localized!(
                format,
                "설정 파일을 읽지 못했습니다: {}",
                "Cannot read config: {}",
                crate::error::describe(&e)
            ));
        }
    };
    let old = existing.as_deref().unwrap_or("");
    let before: Table = old.parse().map_err(|e| {
        crate::localized!(
            format,
            "설정 파일을 해석할 수 없어 저장하지 않았습니다: {e}",
            "Not saved. Cannot parse config: {e}"
        )
    })?;
    let new = edit_field(old, section, field, name)?;
    // 쓰기 전에 결과를 검증한다: 지정한 항목만 바뀌고 나머지는 같아야 한다.
    let after: Table = new.parse().map_err(|e| {
        crate::localized!(
            format,
            "수정 결과를 검증하지 못해 저장하지 않았습니다: {e}",
            "Not saved. Cannot verify changes: {e}"
        )
    })?;
    let mut expected = before;
    let keys = expected
        .entry(section)
        .or_insert_with(|| Value::Table(Table::new()));
    match keys {
        Value::Table(t) => {
            t.insert(field.into(), Value::String(name.into()));
        }
        _ => {
            return Err(crate::i18n::pick(
                "[general]이 표가 아니어서 저장하지 않았습니다",
                "Not saved. [general] must be a table.",
            )
            .into());
        }
    }
    if after != expected {
        return Err(crate::i18n::pick(
            "수정 결과가 예상과 달라 저장하지 않았습니다",
            "Not saved. Unexpected changes detected.",
        )
        .into());
    }
    let dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|e| {
        crate::localized!(
            format,
            "설정 디렉터리를 만들지 못했습니다: {}",
            "Cannot create config directory: {}",
            crate::error::describe(&e)
        )
    })?;
    #[cfg(unix)]
    let mode = fs::metadata(&target)
        .map(|m| m.permissions().mode() & 0o7777)
        .unwrap_or(0o644);
    let tmp = dir.join(format!(".sel-config-{}.tmp", std::process::id()));
    let f = fs::File::create_new(&tmp).map_err(|e| crate::error::describe(&e))?;
    let write = || -> io::Result<()> {
        let mut f = f;
        #[cfg(unix)]
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        f.write_all(new.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, &target)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&tmp);
        crate::localized!(
            format,
            "설정 파일을 저장하지 못했습니다: {}",
            "Cannot save config: {}",
            crate::error::describe(&e)
        )
    })
}

pub fn init(cli: Option<&Path>, env: &Env) -> io::Result<PathBuf> {
    let path = config_path(cli, env)
        .or_else(|| env.candidates().next())
        .ok_or_else(|| {
            io::Error::other(crate::i18n::pick(
                "설정 파일 경로를 확인할 수 없습니다",
                "Cannot determine the config file path",
            ))
        })?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?
    }
    let mut file = fs::File::create_new(&path)?;
    #[cfg(unix)]
    file.set_permissions(fs::Permissions::from_mode(0o644))?;
    file.write_all(include_bytes!("config.sample.toml"))?;
    Ok(path)
}

pub fn load(path: Option<&Path>) -> Loaded {
    read_config(path, false)
}
// 언어는 TOML을 읽는 데 성공한 뒤, 항목별 경고를 만들기 전에 적용한다.
fn read_config(path: Option<&Path>, activate: bool) -> Loaded {
    let Some(path) = path else {
        if activate {
            crate::i18n::fallback().activate()
        }
        return Loaded::default();
    };
    let fail = |message| Loaded {
        warnings: vec![ConfigIssue {
            path: path.display().to_string(),
            message,
            fatal: true,
        }],
        ..Loaded::default()
    };
    let raw = match fs::read_to_string(path) {
        Ok(v) => v,
        Err(e) => return fail(crate::error::describe(&e)),
    };
    match raw
        .parse::<Table>()
        .or_else(|err| merge_inline(&raw).ok_or(err))
    {
        Ok(table) => {
            if activate {
                table
                    .get("general")
                    .and_then(|g| g.get("language"))
                    .and_then(Value::as_str)
                    .and_then(crate::i18n::Language::parse)
                    .unwrap_or_else(crate::i18n::fallback)
                    .activate();
            }
            parse(table)
        }
        Err(e) => {
            let at = e.span().map_or(0, |s| s.start.min(raw.len()));
            let before = &raw[..raw.floor_char_boundary(at)];
            let line = before.matches('\n').count() + 1;
            let col = before
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .count()
                + 1;
            fail(crate::localized!(
                format,
                "TOML 문법 오류 ({line}줄 {col}열)",
                "TOML syntax error (line {line}, column {col})"
            ))
        }
    }
}
// TOML에서 금지하는 점 표기와 인라인 표의 중복만 테마 역할에 한해 허용한다.
fn merge_inline(raw: &str) -> Option<Table> {
    const PREFIX: &str = "__sel_inline_";
    if raw.contains(PREFIX) {
        return None;
    }
    let mut rewritten = String::new();
    let mut in_theme = false;
    let mut count = 0;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_theme = trimmed.starts_with("[theme.")
        }
        if in_theme
            && let Some((key, value)) = trimmed.split_once('=')
            && value.trim_start().starts_with('{')
            && key
                .trim()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            rewritten.push_str(PREFIX);
            rewritten.push_str(trimmed);
            count += 1;
        } else {
            rewritten.push_str(line)
        }
        rewritten.push('\n');
    }
    let mut root = rewritten.parse::<Table>().ok()?;
    for (_, theme) in root.get_mut("theme")?.as_table_mut()?.iter_mut() {
        let Some(table) = theme.as_table_mut() else {
            continue;
        };
        let keys: Vec<_> = table
            .keys()
            .filter(|k| k.starts_with(PREFIX))
            .cloned()
            .collect();
        for key in keys {
            let inline = table.remove(&key)?;
            let name = &key[PREFIX.len()..];
            if let Some(existing) = table.get_mut(name) {
                existing.as_table_mut()?.extend(inline.as_table()?.clone());
            } else {
                table.insert(name.into(), inline);
            }
            count -= 1;
        }
    }
    (count == 0).then_some(root)
}

fn parse(root: Table) -> Loaded {
    let mut loaded = Loaded::default();
    let c = &mut loaded.config;
    for (section, items) in root {
        if !matches!(
            section.as_str(),
            "general"
                | "keys"
                | "keys_when_cmdline_empty"
                | "theme"
                | "commands"
                | "history"
                | "search"
                | "archive"
                | "remote"
                | "viewer"
                | "subshell"
        ) {
            loaded.warnings.push(ConfigIssue::warning(
                section,
                crate::i18n::pick("알 수 없는 섹션입니다", "Unknown section"),
            ));
            continue;
        }
        let Value::Table(items) = items else {
            loaded.warnings.push(ConfigIssue::warning(
                section,
                crate::i18n::pick("표 형식이 필요합니다", "Expected a table"),
            ));
            continue;
        };
        for (key, v) in items {
            let path = format!("{section}.{key}");
            let mut reason = crate::i18n::pick("잘못된 값입니다", "Invalid value");
            let valid = match (section.as_str(), key.as_str()) {
                ("general", "language") => v
                    .as_str()
                    .and_then(crate::i18n::Language::parse)
                    .map(|lang| c.language = Some(lang)),
                ("general", "keys") => v
                    .as_str()
                    .filter(|k| profile::NAMES.contains(k))
                    .map(|k| c.keys_profile = Some(k.into())),
                ("general", "editor") => v
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| c.editor = Some(s.trim().to_owned())),
                ("general", "theme") => v
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|s| c.theme = Some(s.into())),
                ("general", "ambiguous_wide") => v.as_bool().map(|b| c.ambiguous_wide = Some(b)),
                ("general", "restore_tabs") => v.as_bool().map(|b| c.restore_tabs = b),
                ("keys", _) => v
                    .as_str()
                    .map(|a| c.user_keys.push((key.clone(), a.into()))),
                ("keys_when_cmdline_empty", _) => v
                    .as_str()
                    .map(|a| c.user_keys_empty.push((key.clone(), a.into()))),
                ("theme", _) => v.as_table().map(|t| {
                    c.themes.push(ThemeSpec {
                        name: key.clone(),
                        values: t.clone(),
                    })
                }),
                ("commands", "force_color") => v.as_bool().map(|b| c.commands.force_color = b),
                ("commands", "interactive") => strings(v, &mut c.commands.interactive),
                ("commands", "interactive_remove") => {
                    strings(v, &mut c.commands.interactive_remove)
                }
                ("search", "exclude_dirs") => strings(v, &mut c.search.exclude_dirs),
                ("search", "max_results") => positive(&v).map(|n| c.search.max_results = n),
                ("search", "content_max_bytes") => {
                    positive(&v).map(|n| c.search.content_max_bytes = n as u64)
                }
                ("archive", "max_entries") => positive(&v).map(|n| c.archive.max_entries = n),
                ("archive", "max_extract_bytes") => {
                    positive(&v).map(|n| c.archive.max_extract_bytes = n as u64)
                }
                ("archive", "max_file_bytes") => {
                    positive(&v).map(|n| c.archive.max_file_bytes = n as u64)
                }
                ("archive", "view_max_bytes") => {
                    positive(&v).map(|n| c.archive.view_max_bytes = n as u64)
                }
                ("archive", "name_encoding") => v
                    .as_str()
                    .and_then(NameEncoding::parse)
                    .map(|e| c.archive_name_encoding = e),
                ("archive", "tools") => {
                    parse_tools(&v, &mut c.archive_tools, &mut loaded.warnings);
                    Some(())
                }
                ("remote", "connect_timeout_secs") => {
                    positive(&v).map(|n| c.remote.connect_timeout_secs = n as u64)
                }
                ("remote", "request_timeout_secs") => {
                    positive(&v).map(|n| c.remote.request_timeout_secs = n as u64)
                }
                ("remote", "read_chunk_kib") => positive(&v)
                    .filter(|n| (4..=128).contains(n))
                    .map(|n| c.remote.read_chunk_kib = n),
                ("remote", "inflight") => positive(&v)
                    .filter(|n| (1..=32).contains(n))
                    .map(|n| c.remote.inflight = n),
                ("remote", "max_entries") => positive(&v).map(|n| c.remote.max_entries = n),
                ("remote", "edit_max_bytes") => {
                    positive(&v).map(|n| c.remote.edit_max_bytes = n as u64)
                }
                ("remote", "interactive_auth") => {
                    v.as_bool().map(|b| c.remote.interactive_auth = b)
                }
                ("remote", "ssh_config") => v
                    .as_str()
                    .filter(|s| !s.is_empty() && !s.contains('\0'))
                    .map(|s| c.remote.ssh_config = Some(expand_home(s))),
                ("remote", "bookmarks") => {
                    parse_bookmarks(
                        &v,
                        &mut c.bookmarks,
                        &mut c.interactive_bookmarks,
                        &mut loaded.warnings,
                    );
                    Some(())
                }
                ("viewer", "internal") => v.as_bool().map(|b| c.viewer.internal = b),
                ("viewer", "line_numbers") => v.as_bool().map(|b| c.viewer.line_numbers = b),
                ("viewer", "word_wrap") => v.as_bool().map(|b| c.viewer.word_wrap = b),
                ("viewer", "syntax") => v.as_bool().map(|b| c.viewer.syntax = b),
                ("viewer", "tab_width") => v
                    .as_integer()
                    .filter(|n| (1..=16).contains(n))
                    .map(|n| c.viewer.tab_width = n as usize),
                ("viewer", "encoding") => v
                    .as_str()
                    .and_then(|s| {
                        if s.eq_ignore_ascii_case("auto") {
                            Some(None)
                        } else {
                            crate::viewer::Encoding::parse(s).map(Some)
                        }
                    })
                    .map(|e| c.viewer.encoding = e),
                ("subshell", "shell") => v
                    .as_str()
                    .filter(|s| !s.contains('\0') && !s.chars().any(char::is_control))
                    .map(|s| c.subshell.shell = s.trim().to_owned()),
                ("subshell", "cd_on_enter") => v.as_bool().map(|b| c.subshell.cd_on_enter = b),
                ("subshell", "sync_cwd") => v.as_bool().map(|b| c.subshell.sync_cwd = b),
                ("subshell", "buffer_kib") => positive(&v)
                    .filter(|n| (64..=16384).contains(n))
                    .map(|n| c.subshell.buffer_kib = n),
                ("history", "max_entries") => positive(&v).map(|n| c.history.max_entries = n),
                ("history", "persist") => v.as_bool().map(|b| c.history.persist = b),
                _ => {
                    reason = crate::i18n::pick("알 수 없는 항목입니다", "Unknown setting");
                    None
                }
            };
            if valid.is_none() {
                loaded.warnings.push(ConfigIssue::warning(path, reason))
            }
        }
    }
    loaded
}
/// `[archive] tools`를 항목별로 검증한다. 잘못된 항목은 경고하고 기본값(PATH 탐색)을 쓴다.
fn parse_tools(v: &Value, out: &mut crate::archive::tools::Tools, warnings: &mut Vec<ConfigIssue>) {
    use crate::archive::tools::Tool;
    let Some(t) = v.as_table() else {
        warnings.push(ConfigIssue::warning(
            "archive.tools",
            crate::i18n::pick(
                "표 형식({ xz = \"/usr/bin/xz\" })이 필요합니다",
                "Expected a table ({ xz = \"/usr/bin/xz\" })",
            ),
        ));
        return;
    };
    for (key, val) in t {
        let at = format!("archive.tools.{key}");
        let Some(tool) = Tool::from_key(key) else {
            warnings.push(ConfigIssue::warning(
                at,
                crate::i18n::pick(
                    "알 수 없는 도구입니다(bzip2, xz, zstd, 7z)",
                    "Unknown tool (bzip2, xz, zstd, 7z)",
                ),
            ));
            continue;
        };
        let Some(path) = val.as_str().filter(|s| !s.is_empty()) else {
            warnings.push(ConfigIssue::warning(
                at,
                crate::i18n::pick(
                    "명령 경로 문자열이 필요합니다",
                    "Expected a command path string",
                ),
            ));
            continue;
        };
        if path.chars().any(char::is_control) {
            warnings.push(ConfigIssue::warning(
                at,
                crate::i18n::pick(
                    "경로에 제어 문자를 쓸 수 없습니다",
                    "Control characters are not allowed in paths",
                ),
            ));
            continue;
        }
        let path = expand_home(path);
        // 인자를 붙인 값("xz -T4")은 받지 않는다. 공백이 든 경로는 실제 파일일 때만 허용한다.
        if path.to_string_lossy().contains(char::is_whitespace) && !path.is_file() {
            warnings.push(ConfigIssue::warning(
                at,
                crate::i18n::pick(
                    "경로만 지정할 수 있습니다(인자는 쓸 수 없습니다)",
                    "Specify a path without arguments",
                ),
            ));
            continue;
        }
        out.set(tool, path);
    }
}
fn expand_home(s: &str) -> PathBuf {
    match (s.strip_prefix("~/"), env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(s),
    }
}
/// `[[remote.bookmarks]]`를 항목별로 검증한다. 잘못된 항목은 경고하고 무시한다.
fn parse_bookmarks(
    v: &Value,
    out: &mut Vec<Bookmark>,
    interactive: &mut Vec<String>,
    warnings: &mut Vec<ConfigIssue>,
) {
    let Some(items) = v.as_array() else {
        warnings.push(ConfigIssue::warning(
            "remote.bookmarks",
            crate::i18n::pick(
                "표 배열([[remote.bookmarks]])이 필요합니다",
                "Expected an array of tables ([[remote.bookmarks]])",
            ),
        ));
        return;
    };
    for (i, item) in items.iter().enumerate() {
        let at = format!("remote.bookmarks[{}]", i + 1);
        let Some(t) = item.as_table() else {
            warnings.push(ConfigIssue::warning(
                at,
                crate::i18n::pick("표 형식이 필요합니다", "Expected a table"),
            ));
            continue;
        };
        for key in t.keys() {
            if !matches!(
                key.as_str(),
                "name" | "target" | "path" | "identity" | "interactive"
            ) {
                // 값은 출력하지 않는다(비밀번호가 화면에 나오지 않게).
                let reason = if matches!(
                    key.to_lowercase().as_str(),
                    "password" | "passphrase" | "key" | "private_key" | "secret"
                ) {
                    crate::i18n::pick(
                        "비밀번호·키 내용은 설정에 저장하지 않습니다(키는 identity에 경로만 지정하세요)",
                        "Do not store passwords or key data here. Specify only a key path in identity.",
                    )
                } else {
                    crate::i18n::pick("알 수 없는 항목입니다", "Unknown setting")
                };
                warnings.push(ConfigIssue::warning(format!("{at}.{key}"), reason));
            }
        }
        let name = t
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty());
        let Some(name) = name else {
            warnings.push(ConfigIssue::warning(
                at,
                crate::i18n::pick("name(문자열)이 필요합니다", "Expected name (string)"),
            ));
            continue;
        };
        let Some(raw) = t.get("target").and_then(Value::as_str) else {
            warnings.push(ConfigIssue::warning(
                at,
                crate::i18n::pick("target(문자열)이 필요합니다", "Expected target (string)"),
            ));
            continue;
        };
        let mut target = match crate::sftp::Target::parse(raw) {
            Ok(t) => t,
            Err(e) => {
                warnings.push(ConfigIssue::warning(format!("{at}.target"), e));
                continue;
            }
        };
        match t.get("path") {
            None => (),
            Some(Value::String(p)) if !p.is_empty() && !p.chars().any(char::is_control) => {
                target.path = Some(PathBuf::from(p))
            }
            Some(_) => {
                warnings.push(ConfigIssue::warning(
                    format!("{at}.path"),
                    crate::i18n::pick("잘못된 값입니다", "Invalid value"),
                ));
                continue;
            }
        }
        let identity = match t.get("identity") {
            None => None,
            Some(Value::String(p)) if !p.is_empty() && !p.contains('\0') => Some(expand_home(p)),
            Some(_) => {
                warnings.push(ConfigIssue::warning(
                    format!("{at}.identity"),
                    crate::i18n::pick("잘못된 값입니다", "Invalid value"),
                ));
                continue;
            }
        };
        // 잘못된 값은 경고하고 기본값(꺼짐)을 쓴다.
        let want_interactive = match t.get("interactive") {
            None => false,
            Some(Value::Boolean(b)) => *b,
            Some(_) => {
                warnings.push(ConfigIssue::warning(
                    format!("{at}.interactive"),
                    crate::i18n::pick("true 또는 false가 필요합니다", "Expected true or false"),
                ));
                false
            }
        };
        let bookmark = Bookmark {
            name: name.to_owned(),
            target,
            identity,
        };
        if let Some(pos) = out.iter().position(|b| b.name == bookmark.name) {
            warnings.push(ConfigIssue::warning(
                at,
                crate::localized!(
                    format,
                    "이름이 중복되어 마지막 항목만 유지합니다: {}",
                    "Duplicate name, keeping last entry: {}",
                    bookmark.name
                ),
            ));
            out.remove(pos);
            interactive.retain(|n| *n != bookmark.name);
        }
        if want_interactive {
            interactive.push(bookmark.name.clone());
        }
        out.push(bookmark);
    }
}
fn strings(v: Value, dest: &mut Vec<String>) -> Option<()> {
    *dest = v.try_into().ok()?;
    Some(())
}
fn positive(v: &Value) -> Option<usize> {
    usize::try_from(v.as_integer()?).ok().filter(|n| *n > 0)
}

pub struct Settings {
    pub loaded: Loaded,
    pub keymap: Keymap,
    pub theme: Theme,
    theme_name: String,
    theme_forced: bool,
    pub wide: bool,
}
impl Settings {
    pub fn read(path: Option<&Path>, keys: Option<&str>, wide: bool) -> anyhow::Result<Self> {
        Self::read_with_theme(path, keys, wide, None)
    }
    pub fn read_with_theme(
        path: Option<&Path>,
        keys: Option<&str>,
        wide: bool,
        theme: Option<&str>,
    ) -> anyhow::Result<Self> {
        let env = Env::current();
        let config_file = config_path(path, &env);
        let mut loaded = read_config(config_file.as_deref(), true);
        let c = &loaded.config;
        let name = keys.or(env.keys.as_deref()).or(c.keys_profile.as_deref());
        let profile = match name {
            Some(name) if profile::NAMES.contains(&name) => name,
            _ => {
                if name.is_some() {
                    loaded.warnings.push(ConfigIssue::warning(
                        "SEL_KEYS",
                        crate::i18n::pick("알 수 없는 키 프로파일입니다", "Unknown key profile"),
                    ))
                }
                c.keys_profile.as_deref().unwrap_or_else(|| {
                    profile::detect(&profile::environment(), cfg!(target_os = "macos"))
                })
            }
        };
        let (keymap, issues) =
            profile::load(Some(profile.into()))?.with_user(&c.user_keys, &c.user_keys_empty);
        loaded.warnings.extend(issues);
        let (theme_name, theme, theme_forced) = Theme::selection(c, theme, &mut loaded.warnings);
        let wide = wide || c.ambiguous_wide.unwrap_or(false);
        Ok(Self {
            loaded,
            keymap,
            theme,
            theme_name,
            theme_forced,
            wide,
        })
    }
    pub fn failed(&self) -> bool {
        self.loaded.warnings.iter().any(|w| w.fatal)
    }
    pub fn apply(self, s: &mut AppState, reload: bool) {
        let keep = reload && self.failed();
        if !keep {
            crate::archive::tools::set_global(self.loaded.config.archive_tools.clone());
            s.config = self.loaded.config;
            s.keymap = self.keymap;
            if reload && let Some(name) = s.profile_override.clone() {
                // 실행 중 고른 프로파일은 설정을 다시 읽어도 유지한다(새 사용자 [keys]는 반영).
                if let Ok(base) = profile::load(Some(name)) {
                    let c = &s.config;
                    s.keymap = base.with_user(&c.user_keys, &c.user_keys_empty).0;
                }
            }
            s.theme = self.theme;
            s.theme_name = self.theme_name;
            s.theme_forced = self.theme_forced;
            text::set_ambiguous_wide(self.wide);
            let history = &s.config.history;
            if let Some(warning) = s.history.configure(history.persist, history.max_entries) {
                s.status = Some((
                    text::sanitize_display(&warning),
                    s.now + std::time::Duration::from_secs(3),
                ))
            }
        }
        if !self.loaded.warnings.is_empty() {
            let mut lines = vec![if keep {
                crate::i18n::pick(
                    "설정을 읽지 못해 기존 설정을 유지합니다",
                    "Could not reload. Keeping previous settings.",
                )
                .into()
            } else {
                crate::localized!(
                    format,
                    "설정 문제 {}개",
                    "Configuration issues: {}",
                    self.loaded.warnings.len()
                )
            }];
            lines.extend(self.loaded.warnings.iter().take(4).map(ConfigIssue::line));
            if self.loaded.warnings.len() > 4 {
                lines.push(
                    crate::i18n::pick(
                        "--check-config로 전체 내용을 확인하세요",
                        "Run --check-config for details",
                    )
                    .into(),
                )
            }
            s.dialog = Some(Dialog::Error {
                lines,
                selected: 0,
                waiting: false,
            })
        } else if reload {
            s.status = Some((
                crate::i18n::pick("설정을 다시 읽었습니다", "Settings reloaded").into(),
                s.now + std::time::Duration::from_secs(3),
            ))
        }
        s.dirty = true
    }
}
