use super::*;
use crate::search::{FindEvent, FindMode, FindSpec, matcher::Matcher};
pub struct FindHit {
    pub rel: PathBuf,
    pub is_dir: bool,
    pub line: Option<(u64, String)>,
}
#[derive(Default)]
pub struct FindState {
    pub root: PathBuf,
    pub query: CmdLine,
    pub matcher: Matcher,
    pub mode: FindMode,
    pub include_hidden: bool,
    pub use_excludes: bool,
    pub results: Vec<FindHit>,
    pub selected: usize,
    pub scanned: u64,
    pub running: bool,
    pub truncated: bool,
    pub errors: u64,
    pub binary: u64,
    pub current_id: u64,
    pub(crate) deadline: Option<Duration>,
}
impl FindState {
    pub fn rows(height: usize) -> usize {
        (height * 4 / 5).saturating_sub(6).max(1)
    }
    fn receive(&mut self, event: FindEvent) {
        match event {
            FindEvent::Batch(batch) => {
                for event in batch {
                    self.receive(event)
                }
            }
            FindEvent::Hit { rel, is_dir, line } => {
                self.results.push(FindHit { rel, is_dir, line })
            }
            FindEvent::Progress { scanned } => self.scanned = scanned,
            FindEvent::Binary => self.binary += 1,
            FindEvent::Error { .. } => self.errors += 1,
            FindEvent::Finished {
                scanned, truncated, ..
            } => {
                self.scanned = scanned;
                self.running = false;
                self.truncated = truncated
            }
        }
    }
}
impl AppState {
    pub(super) fn find_event(&mut self, id: u64, event: FindEvent) {
        if let Some(Dialog::Find(d)) = &mut self.dialog
            && d.current_id == id
            && d.running
        {
            d.receive(event);
            self.dirty = true
        }
    }
    pub(super) fn find_tick(&mut self) -> Option<Effect> {
        let Some(Dialog::Find(d)) = &mut self.dialog else {
            return None;
        };
        if self.now < d.deadline? {
            return None;
        }
        d.deadline = None;
        d.running = true;
        self.dirty = true;
        let config = &self.config.search;
        Some(Effect::StartFind {
            id: d.current_id,
            spec: FindSpec {
                root: d.root.clone(),
                query: d.query.text.clone(),
                mode: d.mode,
                include_hidden: d.include_hidden,
                exclude_dirs: if d.use_excludes {
                    config.exclude_dirs.clone()
                } else {
                    vec![]
                },
                max_results: config.max_results,
                content_max_bytes: config.content_max_bytes,
            },
        })
    }
    pub(super) fn find_key(&mut self, k: KeyChord) -> Option<Effect> {
        let Some(Dialog::Find(d)) = &mut self.dialog else {
            return None;
        };
        let step = FindState::rows(self.rows + 6);
        let last = d.results.len().saturating_sub(1);
        match (k.ctrl, k.key) {
            (true, Key::Char('b')) => d.include_hidden = !d.include_hidden,
            (true, Key::Char('e')) => d.use_excludes = !d.use_excludes,
            (true, _) => return None,
            (_, Key::Tab) => {
                d.mode = match d.mode {
                    FindMode::Name => FindMode::Content,
                    FindMode::Content => FindMode::Name,
                }
            }
            (_, Key::Esc) => {
                self.dialog = None;
                return None;
            }
            (_, Key::Enter) => {
                let path = d.root.join(&d.results.get(d.selected)?.rel);
                self.dialog = None;
                let mut parent = path.parent()?.to_owned();
                let exists = path.symlink_metadata().is_ok();
                if !exists {
                    while !parent.is_dir() && parent.pop() {}
                    self.message(
                        crate::i18n::pick(
                            "검색 결과가 사라져 가까운 상위 디렉터리로 이동합니다",
                            "Result disappeared. Moved to the nearest existing parent.",
                        )
                        .into(),
                    );
                }
                self.view = ViewMode::Panels;
                let p = &mut self.panels[self.active];
                let effect = p.load(self.active, parent);
                p.focus = path.file_name().filter(|_| exists).map(Into::into);
                if p.focus
                    .as_ref()
                    .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."))
                {
                    p.show_hidden = true
                }
                return Some(effect);
            }
            (_, Key::Up) => {
                d.selected = d.selected.saturating_sub(1);
                return None;
            }
            (_, Key::Down) => {
                d.selected = (d.selected + 1).min(last);
                return None;
            }
            (_, Key::PageUp) => {
                d.selected = d.selected.saturating_sub(step);
                return None;
            }
            (_, Key::PageDown) => {
                d.selected = (d.selected + step).min(last);
                return None;
            }
            (_, Key::Home) => {
                d.selected = 0;
                return None;
            }
            (_, Key::End) => {
                d.selected = last;
                return None;
            }
            (_, key) => {
                let before = d.query.text.clone();
                d.query.edit(key);
                if before == d.query.text {
                    return None;
                }
            }
        }
        self.sequence += 1;
        d.current_id = self.sequence;
        d.results.clear();
        d.selected = 0;
        d.scanned = 0;
        d.errors = 0;
        d.binary = 0;
        d.running = false;
        d.truncated = false;
        d.matcher = Matcher::new(&d.query.text);
        d.deadline =
            (!d.query.text.trim().is_empty()).then(|| self.now + Duration::from_millis(120));
        None
    }
    pub(super) fn running_find(&self) -> Option<u64> {
        match &self.dialog {
            Some(Dialog::Find(d)) if d.running => Some(d.current_id),
            _ => None,
        }
    }
}
