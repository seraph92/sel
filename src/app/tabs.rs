use super::*;

#[derive(Default)]
pub struct Tabs {
    pub inactive: Vec<PanelState>,
    pub current: usize,
    pub closed: Vec<PanelState>,
}
impl Tabs {
    pub fn label(&self) -> String {
        if self.inactive.is_empty() {
            String::new()
        } else {
            format!("[{}/{}] ", self.current + 1, self.inactive.len() + 1)
        }
    }
}
impl AppState {
    pub(super) fn tab(&mut self, action: Action) -> Option<Effect> {
        let i = self.active;
        let p = &mut self.panels[i];
        if p.loading || self.job.is_some() {
            self.message(
                crate::i18n::pick(
                    "작업 완료 후 탭을 전환하세요",
                    "Wait for the operation to finish",
                )
                .into(),
            );
            return None;
        }
        let tabs = &mut self.tabs[i];
        let n = tabs.inactive.len() + 1;
        let old = tabs.current;
        let generation = p.load_gen;
        match action {
            NewTab | DuplicateTab => {
                let mut next = PanelState {
                    units: p.units,
                    cwd: p.cwd.clone(),
                    vfs: p.vfs.clone(),
                    last_local: p.last_local.clone(),
                    sort: p.sort,
                    show_hidden: p.show_hidden,
                    ..Default::default()
                };
                if action == DuplicateTab {
                    next.marked = p.marked.clone();
                    next.cursor = p.cursor;
                    next.set_source(p.source.clone());
                    next.cursor = p.cursor;
                }
                tabs.inactive.insert(old, std::mem::replace(p, next));
                tabs.current += 1;
            }
            ReopenTab => {
                let next = tabs.closed.pop()?;
                tabs.inactive.insert(old, std::mem::replace(p, next));
                tabs.current += 1;
            }
            CloseTab if n > 1 => {
                tabs.closed.push(std::mem::take(p));
                if tabs.closed.len() > 10 {
                    tabs.closed.remove(0);
                }
                tabs.current = old.min(n - 2);
                *p = tabs.inactive.remove(tabs.current);
            }
            NextTab | PrevTab if n > 1 => {
                tabs.current = (old + if action == NextTab { 1 } else { n - 1 }) % n;
                tabs.inactive.insert(old, std::mem::take(p));
                *p = tabs.inactive.remove(tabs.current);
            }
            _ => return None,
        }
        p.load_gen = generation.max(p.load_gen);
        Some(p.request(i, p.cwd.clone()))
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Session {
    active: usize,
    panels: [SavedPanel; 2],
}
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedPanel {
    current: usize,
    paths: Vec<PathBuf>,
}
impl AppState {
    pub fn save_tabs(&self, file: &std::path::Path) -> std::io::Result<()> {
        let session = Session {
            active: self.active,
            panels: std::array::from_fn(|i| {
                let t = &self.tabs[i];
                let mut paths: Vec<_> = t
                    .inactive
                    .iter()
                    .map(|p| p.cwd_file_path().to_owned())
                    .collect();
                paths.insert(t.current, self.panels[i].cwd_file_path().to_owned());
                SavedPanel {
                    current: t.current,
                    paths,
                }
            }),
        };
        crate::history::rewrite(
            file,
            &[toml::to_string(&session).map_err(std::io::Error::other)?],
        )
    }
    pub fn restore_tabs(&mut self, file: &std::path::Path, explicit: usize) -> std::io::Result<()> {
        let data = match std::fs::read_to_string(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        let session: Session = toml::from_str(&data).map_err(std::io::Error::other)?;
        if explicit == 0 {
            self.active = session.active.min(1)
        }
        for (i, tab) in session.panels.into_iter().enumerate().skip(explicit) {
            let mut tabs = Tabs::default();
            for (index, cwd) in tab.paths.into_iter().enumerate() {
                if !cwd.is_absolute() || !cwd.is_dir() {
                    continue;
                }
                if index == tab.current {
                    tabs.current = tabs.inactive.len();
                    self.panels[i].last_local = cwd.clone();
                    self.panels[i].cwd = cwd;
                } else {
                    tabs.inactive.push(PanelState {
                        last_local: cwd.clone(),
                        cwd,
                        ..Default::default()
                    });
                }
            }
            self.tabs[i] = tabs;
        }
        Ok(())
    }
}
