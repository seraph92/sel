//! 원격 접속 대화상자와 연결 끊기.
use super::*;
use crate::{
    search::matcher::Matcher,
    sftp::{ConnectSpec, Target},
};
const MAX_RECENT_HOSTS: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectEntry {
    Bookmark(usize),
    Recent(String),
    Alias(String),
}

#[derive(Default)]
pub struct ConnectMenu {
    pub query: CmdLine,
    pub selected: usize,
    /// 사용자가 ↑↓/Tab으로 목록을 직접 골랐는가(입력값보다 목록을 우선한다).
    pub picked: bool,
    /// 즐겨찾기 이름 변경 중인 `config.bookmarks` 인덱스.
    pub renaming: Option<usize>,
}
pub(super) fn format_target(t: &Target) -> String {
    format!(
        "{}{}",
        t.display(),
        t.path
            .as_ref()
            .map(|p| format!("/{}", p.to_string_lossy().trim_start_matches('/')))
            .unwrap_or_default()
    )
}
fn toml_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
fn replace_bookmark_name(content: &str, old_name: &str, target: &str, new_name: &str) -> String {
    let mut out = String::with_capacity(content.len() + new_name.len());
    let mut in_bookmark = false;
    let mut block_lines: Vec<&str> = Vec::new();
    let flush = |out: &mut String, lines: &mut Vec<&str>, replaced: &mut bool| {
        if lines.is_empty() {
            return;
        }
        let target_needle = format!("\"{}\"", toml_escape(target));
        let name_needle = format!("\"{}\"", toml_escape(old_name));
        let has_target = lines.iter().any(|l| {
            let t = l.trim();
            t.starts_with("target") && t.contains(&target_needle)
        });
        let has_name = lines.iter().any(|l| {
            let t = l.trim();
            t.starts_with("name") && t.contains(&name_needle)
        });
        if !*replaced && has_target && has_name {
            *replaced = true;
            for l in lines.drain(..) {
                let t = l.trim_start();
                if t.starts_with("name") && t.contains('=') {
                    out.push_str(&format!("name = \"{}\"\n", toml_escape(new_name)));
                } else {
                    out.push_str(l);
                    out.push('\n');
                }
            }
        } else {
            for l in lines.drain(..) {
                out.push_str(l);
                out.push('\n');
            }
        }
    };
    let mut replaced = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "[[remote.bookmarks]]" {
            if in_bookmark {
                flush(&mut out, &mut block_lines, &mut replaced);
            }
            in_bookmark = true;
            block_lines.push(line);
        } else if in_bookmark && trimmed.starts_with('[') && trimmed.ends_with(']') {
            flush(&mut out, &mut block_lines, &mut replaced);
            in_bookmark = false;
            out.push_str(line);
            out.push('\n');
        } else if in_bookmark {
            block_lines.push(line);
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if in_bookmark {
        flush(&mut out, &mut block_lines, &mut replaced);
    }
    out
}
fn remove_bookmark_block(content: &str, name: &str, target: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut in_bookmark = false;
    let mut block_lines: Vec<&str> = Vec::new();
    let mut removed = false;
    let flush = |out: &mut String, lines: &mut Vec<&str>, removed: &mut bool| {
        if lines.is_empty() {
            return;
        }
        let target_needle = format!("\"{}\"", toml_escape(target));
        let name_needle = format!("\"{}\"", toml_escape(name));
        let has_target = lines.iter().any(|l| {
            let t = l.trim();
            t.starts_with("target") && t.contains(&target_needle)
        });
        let has_name = lines.iter().any(|l| {
            let t = l.trim();
            t.starts_with("name") && t.contains(&name_needle)
        });
        if !*removed && has_target && has_name {
            *removed = true;
            lines.clear();
        } else {
            for l in lines.drain(..) {
                out.push_str(l);
                out.push('\n');
            }
        }
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "[[remote.bookmarks]]" {
            if in_bookmark {
                flush(&mut out, &mut block_lines, &mut removed);
            }
            in_bookmark = true;
            block_lines.push(line);
        } else if in_bookmark && trimmed.starts_with('[') && trimmed.ends_with(']') {
            flush(&mut out, &mut block_lines, &mut removed);
            in_bookmark = false;
            out.push_str(line);
            out.push('\n');
        } else if in_bookmark {
            block_lines.push(line);
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if in_bookmark {
        flush(&mut out, &mut block_lines, &mut removed);
    }
    out
}
impl AppState {
    fn remove_bookmark_file(&self, name: &str, target: &Target) -> Result<(), String> {
        let Some(path) = self.config_path.clone() else {
            return Err(crate::i18n::pick(
                "설정 파일 경로를 알 수 없어 저장하지 못했습니다",
                "Config path unavailable; bookmark not removed",
            )
            .into());
        };
        let content = std::fs::read_to_string(&path).map_err(|e| crate::error::describe(&e))?;
        let updated = remove_bookmark_block(&content, name, &target.display());
        std::fs::write(&path, updated).map_err(|e| crate::error::describe(&e))
    }
    fn remove_bookmark(&mut self, idx: usize) {
        if idx >= self.config.bookmarks.len() {
            return;
        }
        let b = self.config.bookmarks.remove(idx);
        match self.remove_bookmark_file(&b.name, &b.target) {
            Ok(()) => self.message(crate::localized!(
                format,
                "즐겨찾기에서 삭제했습니다: {}",
                "Removed bookmark: {}",
                b.name
            )),
            Err(err) => self.message(crate::localized!(
                format,
                "즐겨찾기 삭제 저장 실패(이번 실행에만 적용): {err}",
                "Failed to save bookmark removal (session only): {err}"
            )),
        }
    }
    fn update_bookmark_name_file(
        &self,
        old_name: &str,
        target: &Target,
        new_name: &str,
    ) -> Result<(), String> {
        let Some(path) = self.config_path.clone() else {
            return Err(crate::i18n::pick(
                "설정 파일 경로를 알 수 없어 저장하지 못했습니다",
                "Config path unavailable; bookmark not saved",
            )
            .into());
        };
        let content = std::fs::read_to_string(&path).map_err(|e| crate::error::describe(&e))?;
        let updated = replace_bookmark_name(&content, old_name, &target.display(), new_name);
        std::fs::write(&path, updated).map_err(|e| crate::error::describe(&e))
    }
    fn save_bookmark(&mut self, name: &str, target: &Target) -> Result<(), String> {
        let Some(path) = self.config_path.clone() else {
            return Err(crate::i18n::pick(
                "설정 파일 경로를 알 수 없어 저장하지 못했습니다",
                "Config path unavailable; bookmark not saved",
            )
            .into());
        };
        if let Some(dir) = path.parent()
            && !dir.exists()
        {
            std::fs::create_dir_all(dir).map_err(|e| crate::error::describe(&e))?;
        }
        let mut block = format!(
            "\n[[remote.bookmarks]]\nname = \"{}\"\ntarget = \"{}\"\n",
            toml_escape(name),
            toml_escape(&target.display()),
        );
        if let Some(p) = &target.path {
            block.push_str(&format!(
                "path = \"{}\"\n",
                toml_escape(&p.to_string_lossy())
            ));
        }
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| crate::error::describe(&e))?;
        f.write_all(block.as_bytes())
            .map_err(|e| crate::error::describe(&e))
    }
    fn add_bookmark_from_dialog(&mut self, q: &str, chosen: Option<ConnectEntry>, picked: bool) {
        let input = Target::parse(q.trim());
        let target = if let Some(ConnectEntry::Recent(host) | ConnectEntry::Alias(host)) = &chosen
            && (picked || input.is_err())
        {
            Target::parse(host)
        } else if let Ok(t) = input {
            Ok(t)
        } else if matches!(chosen, Some(ConnectEntry::Bookmark(_))) {
            self.message(
                crate::i18n::pick("이미 즐겨찾기에 등록된 항목입니다", "Already in bookmarks")
                    .into(),
            );
            return;
        } else {
            self.message(
                crate::i18n::pick(
                    "즐겨찾기에 추가할 대상을 입력하거나 선택하세요",
                    "Enter or select a target to bookmark",
                )
                .into(),
            );
            return;
        };
        let target = match target {
            Ok(t) => t,
            Err(e) => {
                self.invalid_target(e);
                return;
            }
        };
        let key = format_target(&target);
        if self
            .config
            .bookmarks
            .iter()
            .any(|b| format_target(&b.target) == key)
        {
            self.message(
                crate::i18n::pick("이미 즐겨찾기에 등록된 항목입니다", "Already in bookmarks")
                    .into(),
            );
            return;
        }
        let name = target.display();
        self.config.bookmarks.push(crate::config::Bookmark {
            name: name.clone(),
            target: target.clone(),
            identity: None,
        });
        match self.save_bookmark(&name, &target) {
            Ok(()) => self.message(crate::localized!(
                format,
                "즐겨찾기에 추가했습니다: {key}",
                "Added bookmark: {key}"
            )),
            Err(err) => self.message(crate::localized!(
                format,
                "즐겨찾기 저장 실패(이번 실행에만 적용): {err}",
                "Failed to save bookmark (session only): {err}"
            )),
        }
        if let Some(Dialog::Connect(menu)) = &mut self.dialog {
            menu.query = CmdLine::default();
            menu.selected = 0;
            menu.picked = false;
        }
    }
    pub fn set_recent_hosts_path(&mut self, path: Option<PathBuf>) {
        if let Some(p) = &path
            && let Ok(raw) = std::fs::read_to_string(p)
        {
            self.recent_hosts = raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && Target::parse(l).is_ok())
                .take(MAX_RECENT_HOSTS)
                .map(String::from)
                .collect();
        }
        self.recent_hosts_path = path;
    }
    fn write_recent_hosts(&self) {
        if let Some(path) = &self.recent_hosts_path {
            if let Some(dir) = path.parent()
                && !dir.exists()
            {
                let _ = std::fs::create_dir_all(dir);
            }
            use std::io::Write;

            if let Ok(mut f) = crate::fs::platform::private_file()
                .write(true)
                .create(true)
                .truncate(true)
                .open(path)
            {
                let content = if self.recent_hosts.is_empty() {
                    String::new()
                } else {
                    format!("{}\n", self.recent_hosts.join("\n"))
                };
                let _ = f.write_all(content.as_bytes());
            }
        }
    }
    pub(super) fn record_recent_host_str(&mut self, entry: String) {
        self.recent_hosts.retain(|h| h != &entry);
        self.recent_hosts.insert(0, entry);
        self.recent_hosts.truncate(MAX_RECENT_HOSTS);
        self.write_recent_hosts();
    }
    fn remove_recent_host(&mut self, entry: &str) {
        let before = self.recent_hosts.len();
        self.recent_hosts.retain(|h| h != entry);
        if self.recent_hosts.len() != before {
            self.write_recent_hosts();
            self.message(crate::localized!(
                format,
                "최근 접속에서 삭제했습니다: {entry}",
                "Removed recent host: {entry}"
            ));
        }
    }
    fn invalid_target(&mut self, error: &str) {
        // 검증되지 않은 접속 문자열에는 비밀번호가 섞일 수 있다.
        self.error_log.record("sftp.target", error);
        self.message(error.into());
    }
    pub(super) fn open_connect(&mut self) {
        let path = self
            .config
            .remote
            .ssh_config
            .clone()
            .or_else(|| self.home.as_ref().map(|p| p.join(".ssh/config")));
        self.ssh_aliases = path
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|s| ssh_aliases(&s))
            .unwrap_or_default();
        self.dialog = Some(Dialog::Connect(ConnectMenu::default()))
    }
    /// 질의(초성/부분 일치)에 맞는 즐겨찾기의 `config.bookmarks` 인덱스.
    pub fn connect_matches(&self, query: &str) -> Vec<usize> {
        let matcher = Matcher::new(query);
        self.config
            .bookmarks
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                matcher.is_match(&b.name)
                    || matcher.is_match(&b.target.display())
                    || matcher.is_match(&format_target(&b.target))
            })
            .map(|(i, _)| i)
            .collect()
    }
    /// 즐겨찾기와 최근 접속 목록(즐겨찾기와 중복 제외)을 합쳐 반환한다.
    pub fn connect_entries(&self, query: &str) -> Vec<ConnectEntry> {
        let matcher = Matcher::new(query);
        let mut out: Vec<ConnectEntry> = self
            .connect_matches(query)
            .into_iter()
            .map(ConnectEntry::Bookmark)
            .collect();
        let bookmark_targets: std::collections::HashSet<String> = self
            .config
            .bookmarks
            .iter()
            .map(|b| format_target(&b.target))
            .collect();
        for host in &self.recent_hosts {
            if !bookmark_targets.contains(host) && matcher.is_match(host) {
                out.push(ConnectEntry::Recent(host.clone()));
            }
        }
        for host in &self.ssh_aliases {
            if !bookmark_targets.contains(host)
                && !self.recent_hosts.contains(host)
                && matcher.is_match(host)
            {
                out.push(ConnectEntry::Alias(host.clone()))
            }
        }
        out
    }
    /// 접속 요청을 만든다(활성 패널). 잘못된 대상은 ssh 실행 전에 안내만 한다.
    pub(super) fn begin_connect(&mut self, spec: ConnectSpec) -> Option<Effect> {
        if let Err(e) = spec.target.validate() {
            self.invalid_target(e);
            return None;
        }
        let index = self.active;
        Some(self.panels[index].connect(index, spec))
    }
    pub(super) fn connect_key(&mut self, k: KeyChord) -> Option<Effect> {
        // 즐겨찾기 이름 변경 모드 처리
        if let Some(Dialog::Connect(menu)) = &mut self.dialog
            && let Some(idx) = menu.renaming
        {
            if k.ctrl || k.alt {
                return None;
            }
            match k.key {
                Key::Esc => {
                    menu.renaming = None;
                    menu.query = CmdLine::default();
                }
                Key::Enter => {
                    let new_name = menu.query.text.trim().to_owned();
                    if new_name.is_empty() {
                        self.message(crate::i18n::pick("이름을 입력하세요", "Enter a name").into());
                        return None;
                    }
                    menu.renaming = None;
                    menu.query = CmdLine::default();
                    if let Some(b) = self.config.bookmarks.get_mut(idx) {
                        let old_name = std::mem::replace(&mut b.name, new_name.clone());
                        let target = b.target.clone();
                        match self.update_bookmark_name_file(&old_name, &target, &new_name) {
                            Ok(()) => self.message(crate::localized!(
                                format,
                                "즐겨찾기 이름을 바꿨습니다: {new_name}",
                                "Renamed bookmark: {new_name}"
                            )),
                            Err(err) => self.message(crate::localized!(
                                format,
                                "이름 저장 실패(이번 실행에만 적용): {err}",
                                "Failed to save name (session only): {err}"
                            )),
                        }
                    }
                }
                key => menu.query.edit(key),
            }
            return None;
        }
        if k.alt && !k.ctrl && k.key == Key::Char('r') {
            let (q, selected) = match &self.dialog {
                Some(Dialog::Connect(menu)) => (menu.query.text.clone(), menu.selected),
                _ => return None,
            };
            if let Some(ConnectEntry::Bookmark(idx)) = self.connect_entries(&q).get(selected)
                && let Some(name) = self.config.bookmarks.get(*idx).map(|b| b.name.clone())
                && let Some(Dialog::Connect(menu)) = &mut self.dialog
            {
                let cursor = text::clusters(&name).count();
                menu.renaming = Some(*idx);
                menu.query = CmdLine { text: name, cursor };
            }
            return None;
        }
        if k.alt && !k.ctrl && k.key == Key::Char('b') {
            let (q, selected, picked) = match &self.dialog {
                Some(Dialog::Connect(menu)) => {
                    (menu.query.text.clone(), menu.selected, menu.picked)
                }
                _ => return None,
            };
            let chosen = self.connect_entries(&q).get(selected).cloned();
            self.add_bookmark_from_dialog(&q, chosen, picked);
            return None;
        }
        if k.ctrl || k.alt {
            return None;
        }
        let q = match &self.dialog {
            Some(Dialog::Connect(menu)) => menu.query.text.clone(),
            _ => return None,
        };
        let list = self.connect_entries(&q);
        let Some(Dialog::Connect(menu)) = &mut self.dialog else {
            return None;
        };
        let last = list.len().saturating_sub(1);
        match k.key {
            Key::Esc => self.dialog = None,
            Key::Up => {
                menu.selected = menu.selected.saturating_sub(1);
                menu.picked = true
            }
            Key::Down | Key::Tab => {
                menu.selected = (menu.selected + 1).min(last);
                menu.picked = true
            }
            Key::Delete if menu.picked || menu.query.text.is_empty() => {
                match list.get(menu.selected).cloned() {
                    Some(ConnectEntry::Alias(_)) => (),
                    Some(ConnectEntry::Recent(host)) => {
                        self.remove_recent_host(&host);
                    }
                    Some(ConnectEntry::Bookmark(idx)) => {
                        self.remove_bookmark(idx);
                    }
                    None => (),
                }
                let new_len = self.connect_entries(&q).len();
                if let Some(Dialog::Connect(menu)) = &mut self.dialog {
                    menu.selected = menu.selected.min(new_len.saturating_sub(1));
                }
            }
            Key::Enter => {
                let input = Target::parse(menu.query.text.trim());
                let chosen = list.get(menu.selected);
                let use_list = chosen.is_some() && (menu.picked || input.is_err());
                let spec = if use_list {
                    match chosen.unwrap() {
                        ConnectEntry::Bookmark(idx) => {
                            let b = &self.config.bookmarks[*idx];
                            Ok(ConnectSpec {
                                target: b.target.clone(),
                                identity: b.identity.clone(),
                            })
                        }
                        ConnectEntry::Recent(host) | ConnectEntry::Alias(host) => {
                            Target::parse(host).map(|target| ConnectSpec {
                                target,
                                identity: None,
                            })
                        }
                    }
                } else {
                    input.map(|target| ConnectSpec {
                        target,
                        identity: None,
                    })
                };
                match spec {
                    Ok(spec) => {
                        self.dialog = None;
                        return self.begin_connect(spec);
                    }
                    Err(e) => self.invalid_target(e),
                }
            }
            key => {
                menu.query.edit(key);
                menu.selected = 0;
                menu.picked = false
            }
        }
        None
    }
    /// `cd sftp://…`: 대상 문자열을 검증해 접속한다.
    pub(super) fn connect_to(&mut self, arg: &str) -> Option<Effect> {
        match Target::parse(arg) {
            Ok(target) => self.begin_connect(ConnectSpec {
                target,
                identity: None,
            }),
            Err(e) => {
                self.invalid_target(e);
                None
            }
        }
    }
    /// 활성 패널의 원격 연결을 닫고, 그 연결을 쓰는 모든 패널을 마지막 로컬 위치로 되돌린다.
    pub(super) fn disconnect(&mut self) {
        let active = &self.panels[self.active];
        if active.vfs.kind() != VfsKind::Remote {
            self.message(
                crate::i18n::pick("원격에 연결되어 있지 않습니다", "No remote connection").into(),
            );
            return;
        }
        let id = active.vfs.id;
        self.queued.push(Effect::Disconnect { id });
        for tab in self
            .tabs
            .iter_mut()
            .flat_map(|t| t.inactive.iter_mut().chain(&mut t.closed))
        {
            if tab.vfs.id == id {
                tab.set_location(Location {
                    vfs: VfsRef::local(),
                    path: tab.last_local.clone(),
                });
                tab.previous_vfs = None;
                tab.previous = None;
            }
        }
        for i in 0..2 {
            let p = &mut self.panels[i];
            if p.vfs.id == id || p.pending_vfs.id == id {
                p.cancel_open();
                let home = if p.last_local.as_os_str().is_empty() {
                    self.home.clone().unwrap_or_else(|| "/".into())
                } else {
                    p.last_local.clone()
                };
                let effect = p.load_at(
                    i,
                    Location {
                        vfs: VfsRef::local(),
                        path: home,
                    },
                );
                self.queued.push(effect);
            }
        }
        self.message(crate::i18n::pick("연결을 끊었습니다", "Disconnected").into());
    }
}

fn ssh_aliases(raw: &str) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for line in raw.lines() {
        let mut fields = line
            .split('#')
            .next()
            .unwrap_or("")
            .split([' ', '\t', '='])
            .filter(|v| !v.is_empty());
        if !fields
            .next()
            .is_some_and(|v| v.eq_ignore_ascii_case("host"))
        {
            continue;
        }
        for token in fields {
            let alias = token.trim_matches('"');
            if Target::parse(alias).is_ok_and(|target| {
                target.host == alias
                    && target.port.is_none()
                    && target.user.is_none()
                    && target.path.is_none()
            }) {
                out.insert(alias.to_owned());
            }
        }
    }
    out.into_iter().collect()
}

#[test]
fn ssh_aliases_ignore_patterns_and_options() {
    assert_eq!(
        ssh_aliases(
            "Host dev prod !test *\n HostName server\n HOST=dev\nHost *.test \"db\" # comment\n"
        ),
        ["db", "dev", "prod"]
    );
}
