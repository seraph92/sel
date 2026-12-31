use super::*;
use crate::i18n::pick;
use std::sync::mpsc;
mod bulk;
mod compare;
mod disk;
pub use disk::dir_bytes;
mod extras;
mod files;
mod git;
#[derive(Default)]
struct Report {
    lines: Vec<String>,
    paths: Vec<Option<PathBuf>>,
}
impl From<Vec<String>> for Report {
    fn from(lines: Vec<String>) -> Self {
        Self {
            lines,
            paths: vec![],
        }
    }
}

type Lines = Result<Report, String>;
pub struct Tool {
    action: Action,
    dir: PathBuf,
    all: Vec<String>,
    writing: bool,
    finished: bool,
    paths: Vec<Option<PathBuf>>,
    marked: HashSet<usize>,
    reverse: HashSet<usize>,
    lines: Vec<String>,
    at: usize,
    left: usize,
    rule: Option<CmdLine>,
    names: Vec<String>,
    confirm: bool,
    worker: Option<mpsc::Receiver<Lines>>,
    cancel: Cancel,
}
impl Drop for Tool {
    fn drop(&mut self) {
        self.cancel.cancel()
    }
}
impl Tool {
    fn start(&mut self, work: impl FnOnce(Cancel) -> Lines + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.cancel = Cancel::new();
        let token = self.cancel.clone();
        self.lines = vec![pick("처리 중…", "Working…").into()];
        self.at = 0;
        match std::thread::Builder::new()
            .name("sel-tool".into())
            .spawn(move || {
                vfs::set_current_cancel(token.clone());
                let _ = tx.send(work(token));
            }) {
            Ok(_) => self.worker = Some(rx),
            Err(e) => self.lines = vec![e.to_string()],
        }
    }
    pub fn draw(&self, f: &mut ratatui::Frame, s: &AppState) {
        use crate::ui::{cmdline, put};
        let r = f.area();
        let t = &s.theme;
        let pos = (self.at + 1).min(self.lines.len());
        let title = format!(" {}  {pos}/{}", self.action.label(), self.lines.len());
        put(f, 0, 0, r.width, &title, t.dialog_title);
        put(f, 0, 1, r.width, "", t.dialog);
        if let Some(rule) = &self.rule {
            cmdline::input(f, 1, 1, r.width - 2, rule, t.dialog)
        } else {
            let a = &s.panels[s.active];
            let b = &s.panels[1 - s.active];
            let caption = if self.action == CompareDirs {
                format!(" {} → {} · {}", a.label(), b.label(), self.marked.len())
            } else if self.action == FileDiff {
                format!(
                    " - {}    + {}",
                    a.get_entry(a.cursor).map_or("", |e| &e.display),
                    b.get_entry(b.cursor).map_or("", |e| &e.display)
                )
            } else {
                a.label()
            };
            put(
                f,
                0,
                1,
                r.width,
                &text::sanitize_display(&caption),
                t.dialog,
            );
        }
        let rows = usize::from(r.height - 3);
        let first = (self.at + 1).saturating_sub(rows);
        for i in 0..rows {
            let idx = first + i;
            if self.action == FileDiff
                && let Some((left, right)) = self.lines.get(idx).and_then(|s| s.split_once('\t'))
            {
                let w = r.width / 2;
                for (x, width, part, style) in [
                    (0, w, left, t.broken),
                    (w + 1, r.width - w - 1, right, t.exec),
                ] {
                    let part = text::sanitize_display(part);
                    put(
                        f,
                        x,
                        2 + i as u16,
                        width,
                        &part[text::visible_range(&part, self.left, width.into())],
                        if idx == self.at {
                            t.dialog_selected
                        } else {
                            style
                        },
                    )
                }
                put(f, w, 2 + i as u16, 1, "│", t.dialog_title);
                continue;
            }
            let line = self
                .lines
                .get(idx)
                .map_or(String::new(), |v| text::sanitize_display(v));
            let line = if self.marked.contains(&idx) {
                format!(
                    "{} {line}",
                    if self.reverse.contains(&idx) {
                        "←"
                    } else {
                        "→"
                    }
                )
            } else {
                line
            };
            put(
                f,
                0,
                2 + i as u16,
                r.width,
                &line[text::visible_range(&line, self.left, r.width.into())],
                if idx == self.at {
                    t.dialog_selected
                } else if self.marked.contains(&idx) {
                    t.mark
                } else if matches!(self.action, CompareDirs | GitDiff | GitStaged | FileDiff)
                    && line.starts_with('+')
                {
                    t.exec
                } else if matches!(self.action, CompareDirs | GitDiff | GitStaged | FileDiff)
                    && line.starts_with('-')
                {
                    t.broken
                } else {
                    t.dialog
                },
            )
        }
        let hint = if let Some((message, _)) = &s.status
            && matches!(self.action, EditKeys | CreateZip | CreateTar)
        {
            message.as_str()
        } else if let Some(h) = self.hint() {
            h
        } else if self.worker.is_some() && self.action == BulkRename {
            pick("이름 변경 중…", "Renaming…")
        } else if self.action == CompareDirs {
            pick(
                "Ins 선택 · R 반대 · A 한쪽만 N 최신 C 해제 · Enter 검토",
                "Ins select R reverse A missing N newer C clear Enter review",
            )
        } else if self.confirm {
            pick("Enter 적용 · Esc 수정", "Enter apply · Esc edit")
        } else if self.rule.is_some() {
            pick(
                "{name} {ext} {003} {n} · Enter 검토 · Esc 닫기",
                "{name} {ext} {003} {n} · Enter review · Esc close",
            )
        } else {
            pick(
                "↔ ↑↓ PgUp PgDn 이동 · Esc 닫기",
                "↔ ↑↓ PgUp PgDn navigate · Esc close",
            )
        };
        put(f, 0, r.height - 1, r.width, hint, t.dialog_title)
    }
}
impl AppState {
    pub(super) fn open_tool(&mut self, action: Action) {
        let p = &self.panels[self.active];
        if p.loading || self.job.is_some() {
            return;
        }
        let mut tool = Tool {
            action,
            dir: PathBuf::new(),
            all: vec![],
            writing: false,
            finished: false,
            paths: vec![],
            marked: HashSet::new(),
            reverse: HashSet::new(),
            lines: vec![],
            at: 0,
            left: 0,
            rule: None,
            names: vec![],
            confirm: false,
            worker: None,
            cancel: Cancel::new(),
        };
        if let Err(e) = tool.prepare(self) {
            self.message(e);
            return;
        }
        if action == GitPanel && !p.branch.is_empty() {
            let panel = &mut self.panels[self.active];
            panel.branch.clear();
            panel.git.clear();
            return;
        }
        if action == DiskUsage {
            let loc = p.location();
            tool.start(move |c| disk::report(loc, c));
        }
        if matches!(action, GitStatus | GitDiff | GitStaged | GitLog) {
            let Some(dir) = p.local_path().map(PathBuf::from) else {
                self.message(pick("로컬 폴더에서 실행하세요", "Use a local directory").into());
                return;
            };
            tool.start(move |c| git::report(&dir, action, &c));
        }
        if matches!(action, CompareDirs | FileDiff) {
            let other = &self.panels[1 - self.active];
            if other.loading {
                return;
            }
            let mut a = p.location();
            let mut b = other.location();
            if action == FileDiff {
                let Some((left, right)) = p.get_entry(p.cursor).zip(other.get_entry(other.cursor))
                else {
                    return;
                };
                if left.directory() || right.directory() {
                    self.message(
                        pick("양쪽에서 파일을 선택하세요", "Select a file on each side").into(),
                    );
                    return;
                }
                a.path.push(&left.name);
                b.path.push(&right.name);
                tool.start(move |c| {
                    compare::diff(a, b, c)
                        .map(Into::into)
                        .map_err(|e| crate::error::describe(&e))
                });
            } else {
                tool.start(move |c| {
                    compare::directories(a, b, c).map_err(|e| crate::error::describe(&e))
                });
            }
        }
        if action == BulkRename {
            if !p.vfs.is_local()
                || p.marked.is_empty()
                || p.concealed_marks() != 0
                || p.selected()
                    .any(|e| !matches!(e.kind, EntryKind::File) || e.name.to_str().is_none())
            {
                self.message(
                    pick(
                        "로컬 일반 파일을 선택하고 필터를 해제하세요",
                        "Mark local regular files and clear filters",
                    )
                    .into(),
                );
                return;
            }
            tool.names = p
                .selected()
                .map(|e| e.name.to_string_lossy().into_owned())
                .collect();
            let mut rule = CmdLine {
                text: "{name}_{003}.{ext}".into(),
                cursor: 0,
            };
            rule.edit(Key::End);
            tool.lines = bulk::preview(&tool.names, &rule.text);
            tool.rule = Some(rule);
        }
        self.dialog = Some(Dialog::Tool(tool))
    }
    pub(super) fn poll_tool(&mut self) {
        let Some(Dialog::Tool(t)) = &mut self.dialog else {
            return;
        };
        let Some(rx) = &t.worker else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(pick("작업 중단", "Operation stopped").into()),
        };
        t.worker = None;
        let success = result.is_ok();
        let report = result.unwrap_or_else(|e| {
            self.error_log.record("tool", &e);
            vec![e].into()
        });
        t.lines = report.lines;
        t.paths = report.paths;
        if t.action == BulkRename && t.rule.is_some() {
            if success {
                t.all = std::mem::take(&mut t.lines);
                t.lines = t
                    .names
                    .iter()
                    .zip(&t.all)
                    .map(|(a, b)| format!("{a} → {b}"))
                    .collect();
                t.confirm = true;
            }
            self.dirty = true;
            return;
        }
        t.writing = false;
        t.finished = true;
        if matches!(t.action, Activity | ErrorSearch) {
            t.all = t.lines.clone()
        }
        if matches!(
            t.action,
            Trash | CreateZip | CreateTar | GitStage | GitUnstage | BulkRename
        ) || t.action == RestoreTrash && t.paths.is_empty()
        {
            self.activity
                .record(&t.action.name(), t.lines.first().map_or("", String::as_str));
            self.refresh = true;
        }
        if matches!(t.action, CompletePath | RestoreTrash) && !t.paths.is_empty() {
            t.finished = false
        }
        if success
            && matches!(t.action, GitStage | GitUnstage)
            && !self.panels[self.active].branch.is_empty()
        {
            let dir = t.dir.clone();
            t.action = GitPanel;
            t.start(move |_| extras::git_badges(dir));
            return;
        }
        if success && t.action == GitPanel {
            let p = &mut self.panels[self.active];
            p.git.clear();
            p.branch.clear();
            for line in &t.lines {
                if let Some(b) = line.strip_prefix("## ") {
                    p.branch = text::sanitize_display(b)
                } else if let Some(path) = line.get(3..) {
                    p.git
                        .insert(path.trim_end_matches('/').into(), line[..2].to_owned());
                }
            }
            self.dialog = None;
            self.dirty = true;
            return;
        }
        if t.lines.is_empty() {
            t.lines.push(pick("결과 없음", "No results").into())
        }
        if t.action == BulkRename {
            self.refresh = true
        }
        self.dirty = true
    }
    pub(super) fn tool_key(&mut self, k: KeyChord) -> Option<Effect> {
        let Some(Dialog::Tool(t)) = &mut self.dialog else {
            return None;
        };
        if t.worker.is_some() && (t.writing || t.action == BulkRename && t.rule.is_none()) {
            return None;
        }
        if t.worker.is_some() {
            if k.key == Key::Esc {
                self.dialog = None
            }
            return None;
        }
        if matches!(t.action, Activity | ErrorSearch) && k.ctrl {
            let line = t.lines.get(t.at)?.clone();
            if k.key == Key::Char('r')
                && let Some((_, detail)) = line.split_once(" [sftp.connect] ")
                && let Some((host, _)) = detail.split_once(" — ")
            {
                self.dialog = None;
                self.open_connect();
                if let Some(Dialog::Connect(menu)) = &mut self.dialog {
                    menu.query.text = host.into();
                    menu.query.edit(Key::End)
                }
            } else if k.key == Key::Char('y') {
                t.rule = None;
                t.action = CopyPath;
                t.start(move |_| files::clipboard(&line))
            }
            return None;
        }
        if k.key == Key::Enter && !matches!(t.action, CompareDirs | BulkRename) {
            return self.extra_enter();
        }
        let rows = self.rows + 3;
        match k.key {
            Key::Char('a' | 'c' | 'n') if t.action == CompareDirs => {
                t.marked.clear();
                t.reverse.clear();
                if k.key != Key::Char('c') {
                    for (i, line) in t.lines.iter().enumerate() {
                        if t.paths.get(i).is_some_and(Option::is_some)
                            && (line.starts_with(['+', '-'])
                                || (k.key == Key::Char('n')
                                    && (line.starts_with("≠>") || line.starts_with("≠<"))))
                        {
                            t.marked.insert(i);
                            if line.starts_with('-') || line.starts_with("≠<") {
                                t.reverse.insert(i);
                            }
                        }
                    }
                }
            }
            Key::Insert | Key::Char(' ' | 'r') if t.action == CompareDirs => {
                if t.paths.get(t.at).is_some_and(Option::is_some) {
                    let line = &t.lines[t.at];
                    let rev =
                        line.starts_with('-') || (k.key == Key::Char('r') && line.starts_with('≠'));
                    if t.marked.contains(&t.at) && t.reverse.contains(&t.at) == rev {
                        t.marked.remove(&t.at);
                        t.reverse.remove(&t.at);
                    } else {
                        t.marked.insert(t.at);
                        if rev {
                            t.reverse.insert(t.at);
                        } else {
                            t.reverse.remove(&t.at);
                        }
                    }
                }
                t.at = (t.at + 1).min(t.lines.len().saturating_sub(1))
            }
            Key::Enter if t.action == CompareDirs && !t.marked.is_empty() => {
                let a = &self.panels[self.active];
                let b = &self.panels[1 - self.active];
                let mut groups = std::collections::BTreeMap::<(bool, PathBuf), Vec<PathBuf>>::new();
                let mut lines = vec![
                    crate::localized!(
                        format,
                        "복사 → {} · ← {} · 삭제 없음",
                        "Copy → {} · ← {} · no deletions",
                        t.marked.len() - t.reverse.len(),
                        t.reverse.len()
                    ),
                    format!("A {}", a.label()),
                    format!("B {}", b.label()),
                ];
                for (i, path) in t.paths.iter().enumerate() {
                    if t.marked.contains(&i)
                        && let Some(path) = path
                    {
                        let rev = t.reverse.contains(&i);
                        let (src, dst) = if rev { (b, a) } else { (a, b) };
                        if let Err(e) = vfs::copy_guard(&src.vfs, &dst.vfs, false) {
                            self.dialog = None;
                            self.message(crate::i18n::message(e).into());
                            return None;
                        }
                        if lines.len() < 7 {
                            lines.push(format!(
                                "{} {}",
                                if rev { "B → A" } else { "A → B" },
                                path.display()
                            ))
                        }
                        groups
                            .entry((rev, dst.cwd.join(path.parent()?)))
                            .or_default()
                            .push(src.cwd.join(path));
                    }
                }
                let specs = groups
                    .into_iter()
                    .map(|((rev, dir), sources)| {
                        let (src, dst) = if rev { (b, a) } else { (a, b) };
                        (
                            JobSpec {
                                kind: crate::ops::JobKind::Copy,
                                sources,
                                dest: Some(dir),
                            },
                            JobVfs {
                                src: src.vfs.clone(),
                                dst: dst.vfs.clone(),
                            },
                        )
                    })
                    .collect();
                self.dialog = Some(Dialog::Confirm {
                    lines,
                    yes: false,
                    decision: Decision::Sync(specs),
                });
            }
            Key::Esc if t.confirm => {
                t.left = 0;
                t.confirm = false
            }
            Key::Esc => self.dialog = None,
            Key::Home if t.rule.is_none() => {
                t.at = 0;
                t.left = 0
            }
            Key::End if t.rule.is_none() => t.at = t.lines.len().saturating_sub(1),
            Key::Left if t.rule.is_none() || t.confirm => t.left = t.left.saturating_sub(8),
            Key::Right if t.rule.is_none() || t.confirm => {
                if t.lines.get(t.at).is_some_and(|l| {
                    text::display_width(l)
                        > t.left
                            + if t.action == FileDiff {
                                self.width / 2
                            } else {
                                self.width
                            }
                }) {
                    t.left += 8
                }
            }
            Key::Up => t.at = t.at.saturating_sub(1),
            Key::Down => t.at = (t.at + 1).min(t.lines.len().saturating_sub(1)),
            Key::PageUp => t.at = t.at.saturating_sub(rows),
            Key::PageDown => t.at = (t.at + rows).min(t.lines.len().saturating_sub(1)),
            Key::Enter if t.rule.is_some() => {
                if !t.confirm {
                    let rule = t.rule.as_ref()?.text.clone();
                    if rule.starts_with("re:") {
                        let names = t.names.clone();
                        t.start(move |c| bulk::plan(&names, &rule, &c).map(Into::into));
                        return None;
                    }
                    match bulk::plan(&t.names, &rule, &Cancel::new()) {
                        Ok(plan) => {
                            t.all = plan;
                            t.lines = t
                                .names
                                .iter()
                                .zip(&t.all)
                                .map(|(a, b)| format!("{a} → {b}"))
                                .collect();
                            t.confirm = true
                        }
                        Err(e) => t.lines = vec![e],
                    }
                    return None;
                }
                t.rule = None;
                let plan = std::mem::take(&mut t.all);
                let names = std::mem::take(&mut t.names);
                let dir = self.panels[self.active].cwd.clone();
                t.confirm = false;
                t.left = 0;
                t.start(move |_| bulk::apply(&dir, &names, plan).map(Into::into));
            }
            key if !t.confirm
                && let Some(rule) = &mut t.rule =>
            {
                if k.ctrl && key == Key::Char('u') {
                    *rule = CmdLine::default()
                } else if !k.alt && !k.ctrl {
                    rule.edit(key)
                }
                match t.action {
                    BulkRename => t.lines = bulk::preview(&t.names, &rule.text),
                    ErrorSearch | Activity => {
                        let q = rule.text.to_lowercase();
                        t.at = 0;
                        t.lines = t
                            .all
                            .iter()
                            .filter(|v| v.to_lowercase().contains(&q))
                            .cloned()
                            .collect()
                    }
                    _ => (),
                }
            }
            _ => (),
        }
        None
    }
}
