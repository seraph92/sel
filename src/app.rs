pub mod askpass;
pub mod commands;
use crate::exec::output_log::OutputLog;
pub use commands::{RunningCmd, ViewMode};
mod connect;
pub mod edit;
mod filter;
mod find;
mod history;
mod navigation;
pub mod places;
pub mod profile;
pub mod tabs;
pub mod tools;
pub use connect::{ConnectEntry, ConnectMenu};
pub use find::{FindHit, FindState};
pub use profile::ProfileMenu;
pub mod jobs;
use crate::archive;
use crate::fs::entry::*;
use crate::ops::{JobReply, JobSpec, JobVfs};
use crate::vfs::{Cancel, Location, VfsKind, VfsRef, stage::StageDir};
use crate::{
    action::Action::{self, *},
    event::AppEvent,
    input::{
        chord::{Key, KeyChord},
        keymap::{Input, Keymap},
    },
    text, vfs,
};
use crossterm::event::{Event, KeyEventKind};
pub use filter::FilterState;
use jobs::{Decision, JobState};
use std::time::Duration;
use std::{collections::HashSet, ffi::OsString, path::PathBuf};
#[derive(Default)]
pub struct PanelState {
    pub units: usize,
    pub git: std::collections::HashMap<OsString, String>,
    pub dir_sizes: std::collections::HashMap<OsString, u64>,
    pub branch: String,
    pub navigation: navigation::Navigation,
    pub pending: PathBuf,
    pub previous: Option<PathBuf>,
    pub resolve: bool,
    pub focus: Option<OsString>,
    pub cwd: PathBuf,
    pub filter: Option<FilterState>,
    pub source: Vec<Entry>,  // 정렬된 전체 목록
    pub entries: Vec<usize>, // 화면에 표시할 source 인덱스
    pub cursor: usize,
    pub scroll: usize,
    pub marked_bytes: u128,
    pub marked: HashSet<OsString>, // 이름 기준 (재정렬/새로고침에 안전)
    pub sort: SortSpec,
    pub show_hidden: bool,
    pub load_gen: u64, // 오래된 로딩 결과 무시용
    pub loading: bool,
    pub error: Option<String>,
    /// 현재 위치의 VFS. `cwd`는 그 VFS 안의 경로다.
    pub vfs: VfsRef,
    pub pending_vfs: VfsRef,
    pub previous_vfs: Option<VfsRef>,
    /// 마지막으로 머문 로컬 위치(`--cwd-file`용).
    pub last_local: PathBuf,
    /// 압축·원격을 여는 동안의 취소 토큰.
    pub open_cancel: Option<Cancel>,
    /// 압축을 여는 동안 지금까지 색인한 항목 수.
    pub open_count: usize,
    /// 원격에 접속하는 동안 표시할 대상(`user@host`).
    pub connecting: Option<String>,
    /// 접속 성공 시 최근 목록에 기록할 대상 문자열(경로 포함).
    pub connecting_target: Option<String>,
}
/// 서브셸에서 실행 중인 작업이 있을 때 종료 확인에 덧붙이는 문구.
pub const PEEK_NO_SHELL: &str = "서브셸이 실행 중이 아닙니다. Ctrl+]로 시작하세요";
pub const SUBSHELL_BUSY: &str = "서브셸에서 실행 중인 작업이 있습니다. 종료하면 중단됩니다";
pub enum Effect {
    StartFind {
        id: u64,
        spec: crate::search::FindSpec,
    },
    CancelFind {
        id: u64,
    },
    RunCapture {
        id: u64,
        cmdline: String,
        cwd: PathBuf,
    },
    RunInteractive {
        cmdline: String,
        cwd: PathBuf,
        pause_after: bool,
    },
    RunFile(PathBuf),
    OpenEditor(PathBuf),
    OpenPager(PathBuf),
    /// 원격 편집: 저장 직전에 서버 쪽 파일의 상태를 조회한다(결과는 `AppEvent::EditChecked`).
    EditCheck {
        vfs: VfsRef,
        path: PathBuf,
    },
    KillCmd {
        id: u64,
    },
    StartJob(JobSpec),
    /// 로컬이 아닌 VFS가 낀 작업.
    StartJobVfs {
        spec: JobSpec,
        vfs: JobVfs,
    },
    ReplyJob(JobReply),
    CancelJob,
    PauseJob(bool),
    LoadDir {
        panel: usize,
        path: PathBuf,
        r#gen: u64,
    },
    CalcDirSizes {
        panel: usize,
        r#gen: u64,
        vfs: VfsRef,
        root: PathBuf,
        names: Vec<OsString>,
    },
    /// 로컬 압축 파일을 열어 색인한다. `by_ext`가 거짓이면 내용(매직 바이트)만 본다.
    OpenArchive {
        panel: usize,
        path: PathBuf,
        r#gen: u64,
        by_ext: bool,
    },
    /// 원격 서버에 접속한다(결과는 `AppEvent::Opened`).
    Connect {
        panel: usize,
        spec: crate::sftp::ConnectSpec,
        r#gen: u64,
    },
    /// 원격 연결을 닫는다.
    Disconnect {
        id: vfs::VfsId,
    },
    ReloadConfig,
    /// 서브셸 화면으로 전환한다(실행기가 터미널을 넘긴다).
    Subshell,
    /// 서브셸 화면 복제본을 요청한다(`ShellScreen` 이벤트로 돌아온다).
    ShellPeek,
    /// 방금 실행한 대화형 명령의 일반 터미널 화면을 다시 본다(`Ctrl+O`).
    PeekOutput,
    /// 새 버전을 다운로드해 교체하고 `exec()`로 재시작한다.
    ApplyUpdate(String),
    Quit,
}
impl PanelState {
    pub fn visible_len(&self) -> usize {
        self.entries.len()
    }
    pub fn entry(&self, index: usize) -> &Entry {
        &self.source[self.entries[index]]
    }
    pub fn get_entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index).map(|&i| &self.source[i])
    }
    pub fn visible(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().map(|&i| &self.source[i])
    }
    pub fn set_source(&mut self, source: Vec<Entry>) {
        self.source = source;
        self.rebuild();
    }
    pub fn load(&mut self, panel: usize, path: PathBuf) -> Effect {
        self.clear_filter();
        self.request(panel, path)
    }
    /// 다른 VFS(또는 같은 VFS의 다른 경로)로 이동을 요청한다.
    pub fn load_at(&mut self, panel: usize, loc: Location) -> Effect {
        self.clear_filter();
        let effect = self.request(panel, loc.path);
        self.pending_vfs = loc.vfs;
        effect
    }
    pub fn location(&self) -> Location {
        Location {
            vfs: self.vfs.clone(),
            path: self.cwd.clone(),
        }
    }
    /// 목록 적재 없이 위치를 바로 바꾼다(테스트·교환용). 목록은 비운다.
    pub fn set_location(&mut self, loc: Location) {
        self.navigation = Default::default();
        self.pending = loc.path.clone();
        self.pending_vfs = loc.vfs.clone();
        self.cwd = loc.path;
        self.vfs = loc.vfs;
        if self.vfs.is_local() {
            self.last_local = self.cwd.clone()
        }
        self.load_gen += 1;
        self.loading = false;
        self.error = None;
        self.clear_filter();
        self.marked.clear();
        self.marked_bytes = 0;
        self.set_source(vec![]);
        self.cursor = 0;
        self.scroll = 0;
    }
    /// 로컬 전용 기능(셸·검색·편집기·실행)이 쓰는 유일한 접근자.
    pub fn local_path(&self) -> Option<&std::path::Path> {
        (self.vfs.kind() == VfsKind::Local).then_some(self.cwd.as_path())
    }
    /// `--cwd-file`에 기록할 경로. 비로컬 위치에서는 마지막 로컬 위치다.
    pub fn cwd_file_path(&self) -> &std::path::Path {
        self.local_path()
            .unwrap_or(if self.last_local.as_os_str().is_empty() {
                &self.cwd
            } else {
                &self.last_local
            })
    }
    /// 위치를 표시할 문자열(제목·프롬프트).
    pub fn label(&self) -> String {
        self.vfs.label(&self.cwd)
    }
    /// 압축 파일 열기를 요청한다. 위치는 열기에 성공할 때까지 바뀌지 않는다.
    pub fn open_archive(&mut self, panel: usize, path: PathBuf, by_ext: bool) -> Effect {
        self.cancel_open();
        self.loading = true;
        self.load_gen += 1;
        self.error = None;
        self.open_count = 0;
        self.open_cancel = Some(Cancel::new());
        Effect::OpenArchive {
            panel,
            path,
            r#gen: self.load_gen,
            by_ext,
        }
    }
    /// 원격 접속을 요청한다. 위치는 접속에 성공할 때까지 바뀌지 않는다.
    pub fn connect(&mut self, panel: usize, spec: crate::sftp::ConnectSpec) -> Effect {
        self.cancel_open();
        self.loading = true;
        self.load_gen += 1;
        self.error = None;
        self.open_count = 0;
        self.open_cancel = Some(Cancel::new());
        self.connecting = Some(spec.target.display());
        self.connecting_target = Some(connect::format_target(&spec.target));
        Effect::Connect {
            panel,
            spec,
            r#gen: self.load_gen,
        }
    }
    /// 진행 중인 압축 열기·접속을 취소한다. 취소할 것이 있었으면 참.
    pub fn cancel_open(&mut self) -> bool {
        self.connecting = None;
        self.connecting_target = None;
        match self.open_cancel.take() {
            Some(c) => {
                c.cancel();
                self.loading = false;
                self.load_gen += 1;
                true
            }
            None => false,
        }
    }
    fn request(&mut self, panel: usize, path: PathBuf) -> Effect {
        if let Some(c) = self.open_cancel.take() {
            c.cancel()
        }
        self.pending_vfs = self.vfs.clone();
        self.resolve = false;
        self.loading = true;
        self.load_gen += 1;
        self.error = None;
        self.focus = if self.cwd == path {
            self.get_entry(self.cursor).map(|e| e.name.clone())
        } else if self.cwd.parent() == Some(path.as_path()) {
            self.cwd.file_name().map(Into::into)
        } else {
            None
        };
        self.pending = path.clone();
        Effect::LoadDir {
            panel,
            path,
            r#gen: self.load_gen,
        }
    }
    pub fn receive(&mut self, generation: u64, result: Result<Vec<Entry>, String>) -> bool {
        if self.load_gen != generation {
            return false;
        }
        self.loading = false;
        match result {
            Ok(entries) => {
                if self.cwd != self.pending || self.vfs != self.pending_vfs {
                    self.visited();
                    self.git.clear();
                    self.dir_sizes.clear();
                    self.branch.clear();
                    self.previous = Some(self.cwd.clone());
                    self.previous_vfs = Some(self.vfs.clone());
                    self.marked.clear()
                } else {
                    self.dir_sizes.clear();
                }
                self.marked_bytes = 0;
                self.marked = entries
                    .iter()
                    .filter(|e| self.marked.contains(&e.name))
                    .map(|e| {
                        self.marked_bytes += u128::from(e.size);
                        e.name.clone()
                    })
                    .collect();
                self.set_source(entries);
                self.cwd = self.pending.clone();
                self.vfs = self.pending_vfs.clone();
                if self.vfs.is_local() {
                    self.last_local = self.cwd.clone()
                }
                self.scroll = 0;
                self.cursor = self
                    .focus
                    .take()
                    .and_then(|name| self.visible().position(|e| e.name == name))
                    .unwrap_or(0);
            }
            Err(message) => self.error = Some(message),
        }
        true
    }
}
#[derive(Default)]
pub struct CmdLine {
    pub text: String,
    pub cursor: usize,
}
impl CmdLine {
    fn byte(&self) -> usize {
        text::clusters(&self.text)
            .take(self.cursor)
            .map(|(g, _)| g.len())
            .sum()
    }
    pub fn edit(&mut self, key: Key) {
        let at = self.byte();
        match key {
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = text::clusters(&self.text).count(),
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right if at < self.text.len() => self.cursor += 1,
            Key::Backspace if at > 0 => {
                self.cursor -= 1;
                self.text.drain(self.byte()..at);
            }
            Key::Delete if at < self.text.len() => {
                let next = text::clusters(&self.text[at..]).next().unwrap().0.len();
                self.text.drain(at..at + next);
            }
            Key::Char(c) if !c.is_control() => {
                self.text.insert(at, c);
                self.cursor = text::clusters(&self.text[..at + c.len_utf8()]).count()
            }
            _ => (),
        }
    }
}
pub enum Dialog {
    Tool(tools::Tool),
    Find(FindState),
    Confirm {
        lines: Vec<String>,
        yes: bool,
        decision: Decision,
    },
    Input {
        action: Action,
        sources: Vec<PathBuf>,
        line: CmdLine,
        conflict: bool,
    },
    Progress,
    Conflict {
        lines: Vec<String>,
        selected: usize,
    },
    Error {
        lines: Vec<String>,
        selected: usize,
        waiting: bool,
    },
    Help(Menu),
    Palette(Menu),
    History(Menu),
    Places(places::Places),
    /// 원격 접속 대화상자(입력 줄 + 즐겨찾기 목록)
    Connect(ConnectMenu),
    /// SSH 대화형 인증 질문(마스킹 입력 또는 예/아니오)
    AskPass(askpass::AskState),
    /// 키 프로파일 선택
    Profile(ProfileMenu),
}
#[derive(Default)]
pub struct Menu {
    pub scroll: usize,
    pub query: CmdLine,
    pub selected: usize,
    /// 팔레트 2단계 단축키 모드(`Esc+m` → 그룹 키 → 명령 키).
    pub hotkey_mode: bool,
    /// 현재 선택된 팔레트 그룹 키(`None`이면 그룹 목록 표시).
    pub hotkey_group: Option<char>,
}
impl Dialog {
    pub fn menu(&self) -> &Menu {
        match self {
            Self::Help(m) | Self::Palette(m) | Self::History(m) => m,
            _ => unreachable!(),
        }
    }
    pub fn actions(&self) -> Vec<Action> {
        self.menu().actions()
    }
}
impl Menu {
    // 위아래 여백 4줄, 제목·검색창·항목 수 3줄을 제외한다.
    pub fn page_rows(height: usize) -> usize {
        height.saturating_sub(7).clamp(1, 32)
    }
    pub fn first_visible(&self, rows: usize) -> usize {
        self.scroll
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(rows))
    }
    fn navigate(&mut self, key: Key, rows: usize, count: usize) {
        let first = self.first_visible(rows);
        let step = if matches!(key, Key::PageUp | Key::PageDown) {
            rows
        } else {
            1
        };
        self.selected = if matches!(key, Key::Up | Key::PageUp) {
            self.selected.saturating_sub(step)
        } else {
            (self.selected + step).min(count.saturating_sub(1))
        };
        self.scroll = match key {
            Key::PageUp => first.saturating_sub(rows),
            Key::PageDown => (first + rows).min(count.saturating_sub(rows)),
            _ => first,
        };
        self.scroll = self.first_visible(rows);
    }

    pub fn theme_query(&self) -> bool {
        matches!(
            text::nfc(&self.query.text).to_lowercase().as_str(),
            "theme" | "테마"
        )
    }
    pub fn actions(&self) -> Vec<Action> {
        if self.hotkey_mode {
            if let Some(group) = self
                .hotkey_group
                .and_then(crate::action::PaletteGroup::find)
            {
                return group.items.iter().map(|(_, a)| *a).collect();
            }
            return vec![];
        }
        let q = text::nfc(&self.query.text).to_lowercase();
        if matches!(
            q.as_str(),
            "설정" | "settings" | "language" | "언어" | "theme" | "테마"
        ) {
            return vec![SwitchProfile];
        }
        let mut matches: Vec<_> = Action::ALL
            .iter()
            .copied()
            .filter(|a| {
                format!("{a:?} {} {}", a.label(), a.name())
                    .to_lowercase()
                    .contains(&q)
                    || *a == SwitchProfile
                        && "settings language keyboard profile theme 설정 언어 키 프로파일 테마"
                            .contains(&q)
            })
            .collect();
        if !q.is_empty() {
            matches.sort_by_key(|a| {
                !format!("{a:?}").eq_ignore_ascii_case(&q)
                    && a.name() != q
                    && a.label().to_lowercase() != q
            })
        }
        matches
    }
}
pub struct AppState {
    pub layout: usize,
    pub tabs: [tabs::Tabs; 2],
    pub config: crate::config::Config,
    pub theme: crate::ui::theme::Theme,
    pub theme_name: String,
    pub theme_forced: bool,
    pub history: crate::history::History,
    pub recent_hosts: Vec<String>,
    pub ssh_aliases: Vec<String>,
    pub recent_hosts_path: Option<PathBuf>,
    pub bookmarks_path: Option<PathBuf>,
    pub activity: crate::error_log::ErrorLog,
    pub error_log: crate::error_log::ErrorLog,
    pub view: ViewMode,
    /// 마지막 실행 명령이 일반 터미널(Interactive)이었는지 여부(`Ctrl+O`로 화면 다시 보기).
    pub last_interactive: bool,
    pub output: OutputLog,
    pub running: Option<RunningCmd>,
    /// 셸은 끝났지만 출력 파이프를 계속 잡고 있는 백그라운드 명령 수.
    pub background: u32,
    bg_ids: Vec<u64>,
    pub home: Option<PathBuf>,
    pub width: usize,
    sequence: u64,
    refresh: bool,
    pub job: Option<JobState>,
    pub transfers: jobs::Transfers,
    /// 뷰어에 넘기려고 꺼낸 파일의 임시 디렉터리. 뷰어 종료·취소·오류·앱 종료 때 지워진다.
    pub stage: Option<StageDir>,
    /// 진행 중인 원격 편집(임시 파일 포함). 끝나면 지워지고, 저장 실패 때만 보존된다.
    pub edit: Option<edit::EditSession>,
    pub panels: [PanelState; 2],
    pub active: usize,
    pub keymap: Keymap,
    /// 실행 중 고른 프로파일(`ReloadConfig` 뒤에도 유지). 저장하면 해제된다.
    pub profile_override: Option<String>,
    /// 프로파일 저장 대상 설정 파일(없으면 저장 불가).
    pub config_path: Option<PathBuf>,
    /// `--keys`/`SEL_KEYS`가 지정되어 설정 파일의 프로파일보다 우선한다.
    pub keys_forced: bool,
    pub cmdline: CmdLine,
    pub dialog: Option<Dialog>,
    pub dirty: bool,
    pub should_quit: bool,
    last_click: Option<(usize, usize, Duration)>,
    /// 서브셸이 실행 중이고 프롬프트 대기가 아니다(메인 루프가 갱신).
    pub subshell_busy: bool,
    pub preview: crate::viewer::preview::Preview,
    pub viewer: Option<crate::viewer::Viewer>,
    /// 열려 있는 서브셸 화면 오버레이(읽기 전용).
    pub peek: Option<Box<crate::vt::Snapshot>>,
    pub rows: usize,
    pub now: Duration,
    pub status: Option<(String, Duration)>,
    /// 한 입력으로 효과가 둘 이상 생길 때 `update`가 함께 내보낼 효과.
    queued: Vec<Effect>,
    /// 아직 띄우지 못한 SSH 인증 질문.
    ask_pending: std::collections::VecDeque<crate::sftp::askpass::AskReq>,
}
impl PanelState {
    pub fn selected(&self) -> impl Iterator<Item = &Entry> {
        // 기존 순서를 유지한다. 표시된 선택을 먼저, 가려진 선택을 그 뒤에 둔다.
        let mut visible = self.entries.iter().copied().peekable();
        let concealed = self
            .source
            .iter()
            .enumerate()
            .filter_map(move |(index, entry)| {
                if visible.next_if_eq(&index).is_some() {
                    None
                } else {
                    Some(entry)
                }
            });
        self.visible()
            .chain(concealed)
            .filter(|e| self.marked.contains(&e.name))
    }
    fn mark(&mut self, a: Action) {
        let start = if a == ToggleMark { self.cursor } else { 1 };
        let count = if a == ToggleMark { 1 } else { usize::MAX };
        for &idx in self.entries.iter().skip(start).take(count) {
            let e = &self.source[idx];
            if e.name == ".." {
                continue;
            }
            if a != MarkAll && self.marked.remove(&e.name) {
                self.marked_bytes -= u128::from(e.size)
            } else if a != UnmarkAll && self.marked.insert(e.name.clone()) {
                self.marked_bytes += u128::from(e.size)
            }
        }
        if a == ToggleMark {
            self.cursor += 1
        }
        if a == UnmarkAll {
            self.marked.clear();
            self.marked_bytes = 0
        }
    }
    pub(super) fn mark_pattern(&mut self, a: Action, pattern: &str) {
        let trimmed = pattern.trim();
        if trimmed.is_empty() || trimmed == "*" {
            self.mark(a);
            return;
        }
        let matcher = crate::search::matcher::Matcher::new(trimmed);
        for &idx in &self.entries {
            let e = &self.source[idx];
            if e.name == ".." || !matcher.is_match(&e.display) {
                continue;
            }
            if a == UnmarkAll {
                if self.marked.remove(&e.name) {
                    self.marked_bytes -= u128::from(e.size);
                }
            } else if self.marked.insert(e.name.clone()) {
                self.marked_bytes += u128::from(e.size);
            }
        }
    }
    fn align(&mut self, rows: usize) {
        self.cursor = self.cursor.min(self.visible_len().saturating_sub(1));
        self.scroll = self
            .scroll
            .min(self.cursor)
            .min(self.visible_len().saturating_sub(rows))
            .max((self.cursor + 1).saturating_sub(rows));
    }
}
impl AppState {
    fn panel_rows(&self, index: usize) -> usize {
        if self.layout != 1 {
            return self.rows;
        }
        ((self.rows + 3 + index) / 2).saturating_sub(3).max(1)
    }
    pub fn new(paths: [PathBuf; 2], keymap: Keymap) -> Self {
        Self {
            layout: 0,
            tabs: Default::default(),
            config: Default::default(),
            theme: crate::ui::theme::Theme::for_terminal(),
            theme_name: "default".into(),
            theme_forced: false,
            history: Default::default(),
            recent_hosts: vec![],
            ssh_aliases: vec![],
            recent_hosts_path: None,
            bookmarks_path: None,
            activity: Default::default(),
            error_log: Default::default(),
            view: ViewMode::Panels,
            last_interactive: false,
            output: Default::default(),
            running: None,
            background: 0,
            bg_ids: vec![],
            home: std::env::home_dir(),
            width: 80,
            sequence: 0,
            refresh: false,
            job: None,
            transfers: Default::default(),
            stage: None,
            edit: None,
            panels: paths.map(|cwd| PanelState {
                last_local: cwd.clone(),
                cwd,
                ..Default::default()
            }),
            active: 0,
            keymap,
            profile_override: None,
            config_path: None,
            keys_forced: false,
            cmdline: Default::default(),
            dialog: None,
            dirty: true,
            should_quit: false,
            last_click: None,
            subshell_busy: false,
            preview: Default::default(),
            viewer: None,
            peek: None,
            rows: 1,
            now: Duration::ZERO,
            status: None,
            queued: vec![],
            ask_pending: Default::default(),
        }
    }
    pub fn message(&mut self, s: String) {
        self.status = Some((
            text::sanitize_display(&s),
            self.now + Duration::from_secs(3),
        ))
    }
    fn act(&mut self, a: Action) -> Option<Effect> {
        if self.view == ViewMode::Output && self.cmdline.text.is_empty() {
            if a == Enter {
                self.toggle_output();
                return None;
            }
            if matches!(
                a,
                CursorHome | CursorEnd | CursorUp | CursorDown | PageUp | PageDown
            ) {
                self.scroll_output(a);
                return None;
            }
        }
        if matches!(a, Edit | View) && self.busy() {
            return None;
        }
        let index = self.active;
        let step = self.panel_rows(index).saturating_sub(1).max(1);
        let p = &mut self.panels[index];
        match a {
            CycleLayout => {
                self.layout = (self.layout + 1) % 3;
                if self.layout == 2 {
                    self.preview.enabled = false
                }
            }
            SizeUnit => {
                p.units = (p.units + 1) % 5;
                let unit = p.units;
                self.message(["Auto", "B", "KiB", "MiB", "GiB"][unit].into())
            }
            RecentFiles => self.open_places(a),
            CompletePath | EditKeys | Trash | RestoreTrash | Checksum | CreateZip | CreateTar
            | CopyName | CopyPath | CopyRelative | Activity | ErrorSearch | GitStage
            | GitUnstage | GitPanel => self.open_tool(a),
            Transfers => self.show_transfers(),
            Quit if self.transfers.deferred.is_some() => (),
            Quit if self.job.is_some() => {
                self.transfers.background = false;
                self.dialog = Some(Dialog::Confirm {
                    lines: vec![
                        crate::i18n::pick(
                            "전송과 대기열을 취소할까요? 완료 후 다시 종료하세요",
                            "Cancel transfers and queue? Quit again when stopped",
                        )
                        .into(),
                    ],
                    yes: false,
                    decision: Decision::Cancel,
                })
            }
            Disconnect if self.job.is_some() => self.show_transfers(),
            Copy | Move | Rename | Delete | MkDir => self.file_action(a),
            ToggleOutput => {
                if self.view == ViewMode::Panels && self.last_interactive {
                    return Some(Effect::PeekOutput);
                }
                self.toggle_output()
            }
            Enter if !self.cmdline.text.is_empty() => return self.command(),
            View | Edit => {
                let e = p.get_entry(p.cursor)?;
                if !e.directory() {
                    let Some(dir) = p.local_path() else {
                        if a == Edit {
                            if p.vfs.kind() == VfsKind::Remote {
                                return self.begin_edit();
                            }
                            self.message(crate::i18n::message(vfs::msg::EDIT).into());
                            return None;
                        }
                        return self.begin_stage();
                    };
                    let path = dir.join(&e.name);
                    return Some(if a == Edit {
                        Effect::OpenEditor(path)
                    } else {
                        Effect::OpenPager(path)
                    });
                }
            }
            Quit if self.running.is_some() => {
                let mut lines = vec![
                    crate::i18n::pick(
                        "실행 중인 명령을 중단하고 종료하시겠습니까?",
                        "Stop the running command and quit?",
                    )
                    .into(),
                ];
                if self.background > 0 {
                    lines.push(crate::localized!(
                        format,
                        "백그라운드 프로세스 {}개의 출력 연결도 끊어집니다",
                        "Output from {} background processes will also disconnect.",
                        self.background
                    ))
                }
                if self.subshell_busy {
                    lines.push(crate::i18n::message(SUBSHELL_BUSY).into())
                }
                self.dialog = Some(Dialog::Confirm {
                    lines,
                    yes: false,
                    decision: Decision::Quit,
                })
            }
            Quit if self.background > 0 => {
                let mut lines = vec![crate::localized!(
                    format,
                    "백그라운드 프로세스 {}개가 실행 중입니다. 종료하면 출력 연결이 끊어집니다. 종료할까요?",
                    "{} background processes will lose their output connection. Quit?",
                    self.background
                )];
                if self.subshell_busy {
                    lines.push(crate::i18n::message(SUBSHELL_BUSY).into())
                }
                self.dialog = Some(Dialog::Confirm {
                    lines,
                    yes: false,
                    decision: Decision::QuitBackground,
                })
            }
            Quit if self.subshell_busy => {
                self.dialog = Some(Dialog::Confirm {
                    lines: vec![
                        crate::i18n::message(SUBSHELL_BUSY).into(),
                        crate::i18n::pick("종료할까요?", "Quit?").into(),
                    ],
                    yes: false,
                    decision: Decision::QuitBackground,
                })
            }
            OpenAsArchive => return self.open_as_archive(),
            Subshell => return Some(Effect::Subshell),
            ShellPeek => return Some(Effect::ShellPeek),
            SwitchProfile => self.open_profile(),
            InsertName => self.insert_name(),
            QuickView => {
                self.view = ViewMode::Panels;
                if self.layout == 2 {
                    self.layout = 0
                }
                self.preview.enabled = !self.preview.enabled;
            }
            Connect => self.open_connect(),
            Disconnect => self.disconnect(),
            Quit => {
                self.should_quit = true;
                return Some(Effect::Quit);
            }
            DuplicateTab | ReopenTab | NewTab | NextTab | PrevTab | CloseTab => return self.tab(a),
            DirBack | DirForward => return p.navigate_dir(index, a == DirForward),
            SwitchPanel => self.active = 1 - index,
            SwapPanels => {
                if !self.panels.iter().any(|p| p.loading) {
                    self.panels.swap(0, 1);
                    self.tabs.swap(0, 1);
                    self.active = 1 - index
                }
            }
            MirrorPanel => {
                let loc = p.location();
                return Some(self.panels[1 - index].load_at(1 - index, loc));
            }
            ToggleMark | InvertMarks => p.mark(a),
            MarkAll | UnmarkAll => {
                self.dialog = Some(Dialog::Input {
                    action: a,
                    sources: vec![],
                    line: CmdLine {
                        text: "*".into(),
                        cursor: 1,
                    },
                    conflict: false,
                });
            }
            ToggleHidden | SortByName | SortBySize | SortByTime | ReverseSort | Refresh => {
                match a {
                    ToggleHidden => p.show_hidden = !p.show_hidden,
                    SortByName => p.sort.key = SortKey::Name,
                    SortByTime => p.sort.key = SortKey::Time,
                    SortBySize => p.sort.key = SortKey::Size,
                    ReverseSort => p.sort.reverse = !p.sort.reverse,
                    _ => (),
                }
                if a == Refresh {
                    p.clear_filter()
                }
                return Some(p.request(index, p.cwd.clone()));
            }
            CursorUp => p.cursor = p.cursor.saturating_sub(1),
            CursorDown => p.cursor += 1,
            PageUp => p.cursor = p.cursor.saturating_sub(step),
            PageDown => p.cursor += step,
            CursorHome | CursorEnd if !self.cmdline.text.is_empty() => self
                .cmdline
                .edit(if a == CursorHome { Key::Home } else { Key::End }),
            CursorHome => p.cursor = 0,
            CursorEnd => p.cursor = p.visible_len(),
            GoParent | Enter => {
                if p.loading || (a == Enter && p.visible_len() == 0) {
                    return None;
                }
                let path = if a == GoParent || p.cursor == 0 {
                    match p.cwd.parent() {
                        Some(parent) => parent.to_owned(),
                        None => {
                            // 압축 루트에서 나가면 압축 파일이 있던 로컬 디렉터리로 돌아간다.
                            let file = p.vfs.exit_to()?;
                            let dir = file.parent()?.to_owned();
                            let effect = p.load_at(
                                index,
                                Location {
                                    vfs: VfsRef::local(),
                                    path: dir,
                                },
                            );
                            p.focus = file.file_name().map(Into::into);
                            return Some(effect);
                        }
                    }
                } else {
                    let e = p.get_entry(p.cursor)?;
                    if !e.directory() {
                        let Some(dir) = p.local_path() else {
                            self.message(crate::i18n::message(vfs::msg::ENTER_FILE).into());
                            return None;
                        };
                        let path = dir.join(&e.name);
                        // 압축 파일 판정은 일반 실행보다 먼저 한다.
                        if matches!(archive::classify(&path), archive::Classified::Supported(_)) {
                            return Some(p.open_archive(index, path, true));
                        }
                        if e.is_exec {
                            if !self.busy() {
                                return Some(Effect::RunFile(path));
                            }
                        } else if let archive::Classified::Unsupported(ext) =
                            archive::classify(&path)
                        {
                            self.message(archive::unsupported_message(ext))
                        } else {
                            self.message(
                                crate::i18n::pick(
                                    "파일을 보려면 보기 기능을 사용하세요",
                                    "Use View to open this file.",
                                )
                                .into(),
                            )
                        }
                        return None;
                    }
                    p.cwd.join(&e.name)
                };
                return Some(p.load(index, path));
            }
            QuickFilter => {
                self.view = ViewMode::Panels;
                if p.filter.is_none() {
                    p.filter = Some(FilterState::default());
                    p.rebuild()
                }
                p.filter.as_mut().unwrap().editing = true
            }
            Find => {
                let Some(root) = p.local_path() else {
                    self.message(crate::i18n::message(vfs::msg::FIND).into());
                    return None;
                };
                self.dialog = Some(Dialog::Find(FindState {
                    root: root.to_owned(),
                    use_excludes: true,
                    ..Default::default()
                }))
            }
            History => self.open_history(),
            DiskUsage | GitStatus | GitDiff | GitStaged | GitLog | BulkRename | CompareDirs
            | FileDiff => self.open_tool(a),
            DirSize => {
                let p = &self.panels[self.active];
                let e = p.get_entry(p.cursor)?;
                if !matches!(e.kind, EntryKind::Dir) {
                    self.message(
                        crate::i18n::pick("폴더에서 실행하세요", "Select a folder first").into(),
                    );
                    return None;
                }
                return Some(Effect::CalcDirSizes {
                    panel: self.active,
                    r#gen: p.load_gen,
                    vfs: p.vfs.clone(),
                    root: p.cwd.clone(),
                    names: vec![e.name.clone()],
                });
            }
            AllDirSizes => {
                let p = &self.panels[self.active];
                let names: Vec<OsString> = p
                    .entries
                    .iter()
                    .filter_map(|&idx| p.source.get(idx))
                    .filter(|e| matches!(e.kind, EntryKind::Dir))
                    .map(|e| e.name.clone())
                    .collect();
                if names.is_empty() {
                    return None;
                }
                return Some(Effect::CalcDirSizes {
                    panel: self.active,
                    r#gen: p.load_gen,
                    vfs: p.vfs.clone(),
                    root: p.cwd.clone(),
                    names,
                });
            }
            LaunchLsm => {
                return self.launch_sister_tool(
                    "LSM",
                    &["lsm-rs", "lsm"],
                    "https://raw.githubusercontent.com/seraph92/linux-server-manager/main/install.sh",
                    "https://github.com/seraph92/linux-server-manager",
                );
            }
            LaunchRdb => {
                return self.launch_sister_tool(
                    "RDBClient",
                    &["rdbclient"],
                    "https://raw.githubusercontent.com/seraph92/RDBClient/main/install.sh",
                    "https://github.com/seraph92/RDBClient",
                );
            }
            LaunchDcm => {
                return self.launch_sister_tool(
                    "DCM",
                    &["dcm"],
                    "https://raw.githubusercontent.com/seraph92/docker-container-manager/main/install.sh",
                    "https://github.com/seraph92/docker-container-manager",
                );
            }
            Bookmarks | ViewLogs => self.open_places(a),
            ReloadConfig => return Some(Effect::ReloadConfig),
            Help | OpenPalette => {
                self.dialog = Some(if a == Help {
                    Dialog::Help(Menu::default())
                } else {
                    Dialog::Palette(Menu::default())
                })
            }
        }
        None
    }
    /// 서브셸 방문 결과를 반영한다: 안내·오류, 그리고 셸의 디렉터리로 활성 패널 이동.
    fn launch_sister_tool(
        &mut self,
        name: &str,
        bins: &[&str],
        install_url: &str,
        repo_url: &str,
    ) -> Option<Effect> {
        let cwd = self.panels[self.active].last_local.clone();
        if let Some(exe) = find_sister_tool(bins) {
            return Some(Effect::RunInteractive {
                cmdline: commands::shell_quote(&exe.to_string_lossy()),
                cwd,
                pause_after: false,
            });
        }
        let primary = bins[0];
        if cfg!(windows) {
            self.message(crate::localized!(
                format,
                "{name}({primary})이 설치되어 있지 않습니다: {repo_url}",
                "{name} ({primary}) is not installed: {repo_url}"
            ));
            return None;
        }
        let cmdline = format!(
            "curl -fsSL {install_url} | bash && (command -v {primary} >/dev/null 2>&1 && {primary} || \"$HOME/.local/bin/{primary}\")"
        );
        self.dialog = Some(Dialog::Confirm {
            lines: vec![
                crate::localized!(
                    format,
                    "{name}({primary})이 설치되어 있지 않습니다.",
                    "{name} ({primary}) is not installed."
                ),
                crate::i18n::pick(
                    "지금 다운로드하여 설치한 뒤 실행할까요?",
                    "Download, install, and launch it now?",
                )
                .into(),
            ],
            yes: true,
            decision: Decision::InstallTool { cmdline, cwd },
        });
        None
    }
    fn subshell_done(
        &mut self,
        message: Option<String>,
        error: Option<String>,
        sync: Option<PathBuf>,
    ) -> Option<Effect> {
        self.dirty = true;
        if let Some(error) = error {
            self.error_log.record("subshell", &error);
            self.dialog = Some(Dialog::Error {
                lines: vec![
                    crate::i18n::pick(
                        "서브셸을 시작하지 못했습니다",
                        "Could not start the subshell",
                    )
                    .into(),
                    error,
                ],
                selected: 0,
                waiting: false,
            })
        }
        if let Some(message) = message {
            self.message(message)
        }
        let index = self.active;
        let dir = sync?;
        let p = &mut self.panels[index];
        match p.local_path() {
            // 비로컬 패널은 건드리지 않고 마지막 로컬 위치만 갱신한다.
            None => {
                p.last_local = dir;
                None
            }
            Some(current) => {
                let same = std::fs::canonicalize(current).is_ok_and(|c| c == dir);
                (!same && !p.loading).then(|| p.load(index, dir))
            }
        }
    }
    pub fn open_viewer(&mut self, path: &std::path::Path) {
        self.dirty = true;
        match crate::viewer::Viewer::open(path, self.config.viewer) {
            Ok(v) => self.viewer = Some(v),
            Err(e) => {
                self.stage = None;
                let msg = crate::error::describe(&e);
                self.error_log.record("viewer", &msg);
                self.message(msg)
            }
        }
    }
    fn key(&mut self, k: KeyChord) -> Option<Effect> {
        self.dirty = true;
        if self.running.as_ref().is_some_and(|r| r.quitting) {
            return None;
        }
        if self.dialog.is_none()
            && let Some(v) = &mut self.viewer
        {
            if v.key(k, self.width, self.rows + 6) {
                self.viewer = None;
                self.stage = None;
            }
            return None;
        }
        if self.peek.is_some() {
            // 오버레이는 읽기 전용이다. 아무 키나 닫고, Ctrl+] 는 서브셸로 전환한다.
            self.peek = None;
            let switch = k.ctrl && matches!(k.key, Key::Char(']' | '5'));
            return switch.then_some(Effect::Subshell);
        }
        if let Some(dialog) = &mut self.dialog {
            let help = matches!(dialog, Dialog::Help(_));
            let d = match dialog {
                Dialog::Help(m) | Dialog::Palette(m) => m,
                Dialog::Find(_) => return self.find_key(k),
                Dialog::Tool(_) => return self.tool_key(k),
                Dialog::Places(_) => return self.place_key(k),
                Dialog::History(_) => return self.history_key(k),
                Dialog::Connect(_) => return self.connect_key(k),
                Dialog::AskPass(_) => return self.ask_key(k),
                Dialog::Profile(_) => return self.profile_key(k),
                _ => return self.job_key(k),
            };
            if k.ctrl || k.alt {
                return None;
            }
            match k.key {
                Key::Esc | Key::Backspace if !help && d.hotkey_mode => {
                    if d.hotkey_group.is_some() {
                        d.hotkey_group = None;
                    } else {
                        d.hotkey_mode = false;
                    }
                    d.scroll = 0;
                    d.selected = 0;
                }
                Key::Esc => self.dialog = None,
                Key::Char(c) if !help && d.hotkey_mode => {
                    if let Some(group) = d.hotkey_group.and_then(crate::action::PaletteGroup::find)
                    {
                        if let Some(action) = group.action(c) {
                            self.dialog = None;
                            return self.act(action);
                        }
                        d.hotkey_group = None;
                        d.scroll = 0;
                        d.selected = 0;
                    } else if let Some(group) = crate::action::PaletteGroup::find(c) {
                        d.hotkey_group = Some(group.key);
                        d.scroll = 0;
                        d.selected = 0;
                    } else {
                        d.hotkey_mode = false;
                        d.scroll = 0;
                        d.selected = 0;
                    }
                }
                Key::Char('m') if !help && d.query.text.is_empty() => {
                    d.hotkey_mode = true;
                    d.hotkey_group = None;
                    d.scroll = 0;
                    d.selected = 0;
                }
                Key::Enter if !help && d.hotkey_mode && d.hotkey_group.is_none() => {
                    if let Some(group) = crate::action::PaletteGroup::ALL.get(d.selected) {
                        d.hotkey_group = Some(group.key);
                        d.scroll = 0;
                        d.selected = 0;
                    }
                }
                Key::Enter => {
                    let dialog = self.dialog.take().unwrap();
                    let d = dialog.menu();
                    if !help {
                        if d.theme_query() {
                            self.open_profile();
                            self.open_themes();
                            return None;
                        }
                        return self.act(*d.actions().get(d.selected)?);
                    }
                }
                Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                    let count = if !help && d.hotkey_mode && d.hotkey_group.is_none() {
                        crate::action::PaletteGroup::ALL.len()
                    } else {
                        d.actions().len()
                    };
                    d.navigate(k.key, Menu::page_rows(self.rows + 6), count)
                }
                key if !help => {
                    d.query.edit(key);
                    d.scroll = 0;
                    d.selected = 0
                }
                _ => (),
            }
            return None;
        }
        if k.ctrl && k.key == Key::Char('c') {
            return self.running.as_ref().map(|r| Effect::KillCmd { id: r.id });
        }
        self.status = None;
        if k.key == Key::Esc && !k.ctrl && !k.alt && self.cancel_open() {
            self.message(crate::i18n::pick("취소", "Cancel").into());
            return None;
        }
        if self.filter_input(k) {
            return None;
        }
        for input in self.keymap.feed(k, self.now, self.cmdline.text.is_empty()) {
            match input {
                Input::Backspace => self.cmdline.edit(Key::Backspace),
                Input::Action(a) => return self.act(a),
                Input::PaletteHotkeys => {
                    self.dialog = Some(Dialog::Palette(Menu {
                        hotkey_mode: true,
                        ..Default::default()
                    }));
                    return None;
                }
                Input::Escape => self.escape(),
                Input::Text(c) => self.cmdline.edit(Key::Char(c)),
                Input::Unmapped
                    if !k.ctrl
                        && !k.alt
                        && matches!(k.key, Key::Left | Key::Right | Key::Delete) =>
                {
                    self.cmdline.edit(k.key)
                }
                _ => (),
            }
        }
        None
    }
    fn mouse(&mut self, m: crossterm::event::MouseEvent) -> Option<Effect> {
        use crossterm::event::{MouseButton, MouseEventKind};
        if self.peek.is_some() {
            return None;
        }
        if self.dialog.is_some() {
            match m.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    match crate::ui::dialog::hit_test(self, m.column, m.row)? {
                        crate::ui::dialog::DialogClick::Key(key) => {
                            return self.key(KeyChord {
                                ctrl: false,
                                alt: false,
                                shift: false,
                                key,
                            });
                        }
                        crate::ui::dialog::DialogClick::ThemeRow(idx) => {
                            if let Some(Dialog::Profile(menu)) = &mut self.dialog
                                && let Some(picker) = &mut menu.themes
                            {
                                picker.selected = idx
                            }
                            return None;
                        }
                        crate::ui::dialog::DialogClick::MenuRow(idx) => {
                            if let Some(Dialog::Help(menu) | Dialog::Palette(menu)) =
                                self.dialog.as_mut()
                            {
                                menu.selected = idx;
                            } else if let Some(Dialog::Places(d)) = self.dialog.as_mut() {
                                let menu = &mut d.menu;
                                menu.selected = idx;
                            }
                            return self.key(KeyChord {
                                ctrl: false,
                                alt: false,
                                shift: false,
                                key: Key::Enter,
                            });
                        }
                    }
                }
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                    let key = if matches!(m.kind, MouseEventKind::ScrollUp) {
                        Key::Up
                    } else {
                        Key::Down
                    };
                    if matches!(
                        self.dialog,
                        Some(
                            Dialog::Help(_)
                                | Dialog::Palette(_)
                                | Dialog::Profile(_)
                                | Dialog::History(_)
                                | Dialog::Places(_)
                                | Dialog::Tool(_)
                                | Dialog::Connect(_)
                                | Dialog::Find(_)
                        )
                    ) {
                        return self.key(KeyChord {
                            ctrl: false,
                            alt: false,
                            shift: false,
                            key,
                        });
                    }
                }
                _ => (),
            }
            return None;
        }
        if let Some(v) = &mut self.viewer {
            if matches!(
                m.kind,
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
            ) {
                let key = if matches!(m.kind, MouseEventKind::ScrollUp) {
                    Key::Up
                } else {
                    Key::Down
                };
                let chord = KeyChord {
                    ctrl: false,
                    alt: false,
                    shift: false,
                    key,
                };
                for _ in 0..3 {
                    v.key(chord, self.width, self.rows + 6);
                }
            }
            return None;
        }
        let col = usize::from(m.column);
        let row = usize::from(m.row);
        let w = self.width;
        let hint_row = self.rows + 5;
        let mut row = row;
        let panel_idx = if row >= self.rows + 3 {
            self.active
        } else {
            match self.layout {
                1 => {
                    let split = (self.rows + 3) / 2;
                    if row >= split {
                        row -= split;
                        1
                    } else {
                        0
                    }
                }
                2 => self.active,
                _ => usize::from(col >= w / 2),
            }
        };
        let num_rows = self.panel_rows(panel_idx);
        if self.preview.enabled
            && self.view == ViewMode::Panels
            && panel_idx != self.active
            && row < self.rows + 3
        {
            return None;
        }
        match m.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta = if matches!(m.kind, MouseEventKind::ScrollUp) {
                    -3isize
                } else {
                    3isize
                };
                if self.view == ViewMode::Output {
                    let action = if delta < 0 { CursorUp } else { CursorDown };
                    for _ in 0..3 {
                        self.scroll_output(action);
                    }
                    return None;
                }
                let p = &mut self.panels[panel_idx];
                if delta < 0 {
                    p.cursor = p.cursor.saturating_sub(3);
                } else {
                    p.cursor = (p.cursor + 3).min(p.visible_len().saturating_sub(1));
                }
                return None;
            }
            MouseEventKind::Down(MouseButton::Left) => {
                // 하단 기능키 힌트 바 클릭
                if row == hint_row {
                    let profile = format!("[{}]", self.keymap.name);
                    let pw = text::display_width(&profile);
                    let total = if w >= 80 + pw { w - pw } else { w };
                    if col < total {
                        let mut x = 0;
                        for i in 0..10 {
                            let width = total / 10 + usize::from(i < total % 10);
                            if col < x + width {
                                let action = self.keymap.hint_action(i)?;
                                return self.act(action);
                            }
                            x += width;
                        }
                    }
                    return None;
                }
                if self.view == ViewMode::Output {
                    return None;
                }
                // 패널 전환 및 항목 선택/더블클릭 진입
                if row < self.rows + 3 {
                    self.active = panel_idx;
                    if row >= 2 && row < 2 + num_rows {
                        let target = self.panels[panel_idx].scroll + (row - 2);
                        if target < self.panels[panel_idx].visible_len() {
                            self.panels[panel_idx].cursor = target;
                            let is_double = self.last_click.is_some_and(|(p, i, at)| {
                                p == panel_idx
                                    && i == target
                                    && self.now.saturating_sub(at) <= Duration::from_millis(400)
                            });
                            if is_double {
                                self.last_click = None;
                                return self.act(Enter);
                            }
                            self.last_click = Some((panel_idx, target, self.now));
                        }
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                if self.view == ViewMode::Output {
                    return None;
                }
                if row >= 2 && row < 2 + num_rows {
                    let target = self.panels[panel_idx].scroll + (row - 2);
                    if target < self.panels[panel_idx].visible_len() {
                        self.active = panel_idx;
                        self.panels[panel_idx].cursor = target;
                        self.panels[panel_idx].mark(ToggleMark);
                    }
                }
            }
            _ => (),
        }
        None
    }
}
/// 입력과 워커 결과를 상태 변화 및 실행할 효과로 변환한다.
pub fn update(s: &mut AppState, event: AppEvent) -> Vec<Effect> {
    let mut effects = vec![];
    let previous = s.running_find();
    let input = matches!(event, AppEvent::Input(_));
    match event {
        AppEvent::Input(Event::Key(k)) if k.kind != KeyEventKind::Release => {
            if let Some(chord) = KeyChord::normalize(k) {
                effects.extend(s.key(chord))
            }
        }
        AppEvent::Input(Event::Mouse(m)) => {
            use crossterm::event::{MouseButton, MouseEventKind};
            if matches!(
                m.kind,
                MouseEventKind::Down(MouseButton::Left | MouseButton::Right)
                    | MouseEventKind::ScrollUp
                    | MouseEventKind::ScrollDown
            ) {
                s.dirty = true;
            }
            effects.extend(s.mouse(m))
        }
        AppEvent::Input(Event::Resize(w, h)) => {
            s.width = usize::from(w).max(1);
            if let Some(v) = &mut s.viewer {
                v.resize(s.width)
            }
            s.rows = usize::from(h.saturating_sub(6)).max(1);
            if !s.output.follow && s.view == ViewMode::Output && w >= 60 && h >= 12 {
                let end = s.output.visual_len(s.width).saturating_sub(s.rows + 2);
                s.output.scroll = s.output.scroll.min(end);
            }
            s.dirty = true
        }
        AppEvent::DirLoaded {
            panel,
            r#gen,
            result,
        } => {
            let p = &mut s.panels[panel];
            if p.receive(r#gen, result) {
                s.dirty = true;
                if let Some(e) = p.error.clone() {
                    s.error_log.record(
                        if p.pending_vfs.kind() == VfsKind::Remote {
                            "sftp.list"
                        } else {
                            "directory"
                        },
                        &e,
                    );
                    s.message(e)
                }
            }
        }
        AppEvent::ListNote { panel, r#gen, note } => {
            if s.panels[panel].load_gen == r#gen {
                s.message(note);
                s.dirty = true
            }
        }
        AppEvent::OpenProgress {
            panel,
            r#gen,
            count,
        } => {
            let p = &mut s.panels[panel];
            if p.load_gen == r#gen && p.open_cancel.is_some() {
                p.open_count = count;
                s.dirty = true
            }
        }
        AppEvent::Opened {
            panel,
            r#gen,
            result,
            note: _,
        } => {
            let p = &mut s.panels[panel];
            if p.load_gen == r#gen && p.open_cancel.is_some() {
                p.open_cancel = None;
                let connecting = p.connecting.take();
                let recent_target = p.connecting_target.take();
                s.dirty = true;
                match result {
                    Ok((vfs, path)) => {
                        let id = vfs.id;
                        effects.push(p.load_at(panel, Location { vfs, path }));
                        // 재연결: 같은 연결을 쓰는 다른 패널도 새 세션으로 새로고침한다.
                        for (i, q) in s.panels.iter_mut().enumerate() {
                            if i != panel && q.vfs.id == id && q.vfs.kind() == VfsKind::Remote {
                                let cwd = q.cwd.clone();
                                effects.push(q.load(i, cwd))
                            }
                        }
                        if let Some(target) = recent_target {
                            s.record_recent_host_str(target);
                        }
                    }
                    Err(message) => {
                        p.loading = false;
                        p.error = Some(message.clone());
                        if let Some(host) = connecting {
                            s.error_log.record_connection(&host, &message);
                        } else {
                            s.error_log.record("archive.open", &message)
                        }
                        s.message(message)
                    }
                }
            }
        }
        AppEvent::ConnLost { id, reason } => {
            // 목록은 마지막 상태를 그대로 두고 안내만 표시한다.
            let text = crate::localized!(
                format,
                "연결이 끊겼습니다: {}",
                "Disconnected: {}",
                text::sanitize_display(&reason)
            );
            let mut hit = false;
            for p in s.panels.iter_mut().filter(|p| p.vfs.id == id) {
                p.error = Some(text.clone());
                hit = true
            }
            if hit {
                s.error_log.record("sftp.disconnect", &text);
                s.message(text);
                s.dirty = true
            }
        }
        AppEvent::Resolved {
            panel,
            generation,
            path,
        } => {
            let p = &mut s.panels[panel];
            if p.load_gen == generation {
                p.pending = path
            }
        }
        AppEvent::CmdOutput { id, chunk } if s.current(id) => {
            s.output.push_bytes(&chunk);
            s.dirty |= s.view == ViewMode::Output
        }
        // 종료 알림 직전에 읽은 조각이 늦게 도착해도 백그라운드 출력으로 취급한다.
        AppEvent::CmdOutput { id, chunk } | AppEvent::BgOutput { id, chunk }
            if s.bg_ids.contains(&id) =>
        {
            s.output.push_background(id, &chunk);
            s.dirty |= s.view == ViewMode::Output
        }
        AppEvent::BgEnded { id } => {
            if let Some(at) = s.bg_ids.iter().position(|&i| i == id) {
                s.bg_ids.remove(at);
                s.background = s.background.saturating_sub(1);
                s.output.finish_background(id);
                s.dirty = true
            }
        }
        AppEvent::CmdError { id, message } if s.current(id) => {
            s.error_log.record("command", &message);
            s.output.note(&message);
            s.message(message);
            s.dirty = true
        }
        AppEvent::CmdExited {
            id,
            status,
            signal,
            background,
        } => effects.extend(s.cmd_done(id, status, signal, background)),
        AppEvent::InteractiveDone { label, result } => {
            s.last_interactive = true;
            let ok = result.is_ok();
            let status = result.unwrap_or_else(|e| {
                s.error_log.record("interactive", &e);
                s.message(e.clone());
                e
            });
            s.stage = None;
            s.edit_editor_done(&label, ok);
            s.output.note(&crate::localized!(
                format,
                "[대화형 실행: {label} ({status})]",
                "[Interactive: {label} ({status})]"
            ));
            s.refresh = true;
            s.dirty = true
        }
        AppEvent::SubshellDone {
            message,
            error,
            sync,
        } => effects.extend(s.subshell_done(message, error, sync)),
        AppEvent::ShellScreen { snapshot, open } => match snapshot {
            Some(snap) if open || s.peek.is_some() => {
                if s.peek.as_ref() != Some(&snap) {
                    s.peek = Some(snap);
                    s.dirty = true
                }
            }
            Some(_) => (),
            None => {
                if open {
                    s.message(crate::i18n::message(PEEK_NO_SHELL).into())
                }
                s.peek = None;
                s.dirty = true
            }
        },
        AppEvent::Job(event) => effects.extend(s.receive_transfer(event)),
        AppEvent::EditChecked { result } => {
            s.dirty = true;
            effects.extend(s.edit_checked(result))
        }
        AppEvent::Find { id, event } => s.find_event(id, event),
        AppEvent::AskPass(req) => s.ask_event(req),
        AppEvent::DirSize {
            panel,
            r#gen,
            name,
            bytes,
        } => {
            if let Some(p) = s.panels.get_mut(panel)
                && p.load_gen == r#gen
            {
                p.dir_sizes.insert(name, bytes);
                s.dirty = true;
            }
        }
        AppEvent::UpdateAvailable(tag) => {
            if s.viewer.is_none() && s.dialog.is_none() && s.job.is_none() && s.edit.is_none() {
                s.dialog = Some(Dialog::Confirm {
                    lines: vec![crate::localized!(
                        format,
                        "새 버전 {tag}이 있습니다. 다운로드 후 재시작할까요?",
                        "Version {tag} is available. Download and restart?"
                    )],
                    yes: true,
                    decision: Decision::Update(tag),
                });
                s.dirty = true;
            }
        }
        AppEvent::Tick => {
            s.error_log.maintain();
            s.poll_tool();
            if let Some(v) = &mut s.viewer {
                s.dirty |= v.tick(s.width, s.rows + 6)
            }
            s.show_ask();
            effects.extend(s.find_tick());
            if s.keymap.expire(s.now) {
                s.escape();
                s.dirty = true
            }
            if s.status.as_ref().is_some_and(|(_, until)| s.now >= *until) {
                s.status = None;
                s.dirty = true
            }
        }
        _ => (),
    }
    if input
        && let Some(id) = previous
        && s.running_find() != previous
    {
        effects.insert(0, Effect::CancelFind { id })
    }
    if s.dialog.is_none() && s.viewer.is_none() && s.peek.is_none() {
        if let Some(event) = s.transfers.deferred.take() {
            effects.extend(s.receive_transfer(event))
        } else {
            effects.extend(s.next_transfer())
        }
    }
    if std::mem::take(&mut s.refresh) {
        effects.extend(s.reload())
    }
    s.show_ask();
    effects.extend(std::mem::take(&mut s.queued));
    for i in 0..2 {
        let rows = s.panel_rows(i);
        s.panels[i].align(rows)
    }
    s.dirty |= s
        .preview
        .update(s.active, &s.panels[s.active], s.now, &s.config);
    effects
}

fn find_sister_tool(bins: &[&str]) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if cfg!(unix) {
        if let Some(home) = std::env::home_dir() {
            dirs.push(home.join(".local/bin"));
        }
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    for bin in bins {
        for dir in &dirs {
            let candidate = if cfg!(windows) {
                dir.join(format!("{bin}.exe"))
            } else {
                dir.join(bin)
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
