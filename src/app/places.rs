use super::*;
use crate::{i18n::pick, search::matcher::Matcher};
use std::{fs, io, path::Path};

#[derive(Default, serde::Deserialize, serde::Serialize)]
struct Bookmarks {
    paths: Vec<PathBuf>,
}
impl Bookmarks {
    fn read(file: &Path) -> io::Result<Self> {
        match fs::read_to_string(file) {
            Ok(data) => toml::from_str(&data).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }
    fn save(&self, file: &Path) -> io::Result<()> {
        let raw = toml::to_string(self).map_err(io::Error::other)?;
        crate::history::rewrite(file, &[raw])
    }
}
pub struct Places {
    pub menu: Menu,
    pub items: Vec<PathBuf>,
    pub action: Action,
}
impl Places {
    pub fn matches(&self) -> Vec<usize> {
        let matcher = Matcher::new(&self.menu.query.text);
        self.items
            .iter()
            .enumerate()
            .filter_map(|(i, p)| matcher.is_match(&p.to_string_lossy()).then_some(i))
            .collect()
    }
    pub fn hint(&self) -> &'static str {
        if self.action == RecentFiles {
            return pick(
                "Enter 보기 · F4 편집 · Del 목록 삭제",
                "Enter view · F4 edit · Del forget",
            );
        }
        if self.action == ViewLogs {
            return pick(
                " 날짜 검색 · Enter 열기 · Esc 닫기",
                " Filter by date · Enter open · Esc close",
            );
        }
        pick(
            " Insert 현재 폴더 추가 · Del 삭제 · Enter 이동",
            " Ins add current · Del remove · Enter open",
        )
    }
}
impl AppState {
    pub fn add_recent_file(&mut self, path: &Path) {
        if self.stage.is_some() || self.edit.is_some() || !path.is_absolute() {
            return;
        }
        let Some(file) = self
            .bookmarks_path
            .as_ref()
            .map(|p| p.with_file_name("recent_files.toml"))
        else {
            return;
        };
        if let Ok(mut list) = Bookmarks::read(&file) {
            list.paths.retain(|p| p != path);
            list.paths.insert(0, path.to_owned());
            list.paths.truncate(100);
            if let Err(e) = list.save(&file) {
                self.error_log.record("recent", &e.to_string())
            }
        }
    }
    pub(super) fn open_places(&mut self, action: Action) {
        if action == ViewLogs {
            match self.error_log.recent_files() {
                Ok(items) if items.is_empty() => self.message(
                    pick(
                        "최근 7일간 오류 기록이 없습니다",
                        "No errors logged in the last seven days",
                    )
                    .into(),
                ),
                Ok(items) => {
                    self.dialog = Some(Dialog::Places(Places {
                        menu: Menu::default(),
                        items,
                        action,
                    }))
                }
                Err(e) => self.message(crate::error::describe(&e)),
            }
            return;
        }
        let Some(file) = self.bookmarks_path.as_deref() else {
            self.message(pick("저장 경로가 없습니다", "No state directory").into());
            return;
        };
        let recent = file.with_file_name("recent_files.toml");
        let file = if action == RecentFiles {
            recent.as_path()
        } else {
            file
        };
        match Bookmarks::read(file) {
            Ok(b) => {
                self.dialog = Some(Dialog::Places(Places {
                    menu: Menu::default(),
                    items: b.paths,
                    action,
                }))
            }
            Err(e) => self.message(crate::error::describe(&e)),
        }
    }
    pub(super) fn place_key(&mut self, k: KeyChord) -> Option<Effect> {
        let Some(Dialog::Places(d)) = &mut self.dialog else {
            return None;
        };
        let indices = d.matches();
        let m = &mut d.menu;
        let chosen = indices.get(m.selected).copied();
        match k.key {
            Key::Enter | Key::F(4) if d.action == RecentFiles => {
                let path = d.items[chosen?].clone();
                self.dialog = None;
                if !path.is_file() {
                    self.message(pick("파일 없음", "File not found").into());
                    return None;
                }
                return Some(if k.key == Key::Enter {
                    Effect::OpenPager(path)
                } else {
                    Effect::OpenEditor(path)
                });
            }
            Key::Esc => self.dialog = None,
            Key::Enter => {
                let path = d.items[chosen?].clone();
                if d.action == ViewLogs {
                    self.dialog = None;
                    self.open_viewer(&path);
                    return None;
                }
                if !path.is_absolute() {
                    return None;
                }
                self.dialog = None;
                return Some(self.panels[self.active].load_at(
                    self.active,
                    Location {
                        vfs: VfsRef::local(),
                        path,
                    },
                ));
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                m.navigate(k.key, Menu::page_rows(self.rows + 6), indices.len())
            }
            Key::Insert | Key::Delete
                if d.action == Bookmarks || (d.action == RecentFiles && k.key == Key::Delete) =>
            {
                let mut b = Bookmarks {
                    paths: d.items.clone(),
                };
                if k.key == Key::Insert {
                    let Some(path) = self.panels[self.active]
                        .local_path()
                        .filter(|p| p.is_absolute())
                    else {
                        self.message(
                            pick("로컬 폴더에서 추가하세요", "Add from a local directory").into(),
                        );
                        return None;
                    };
                    b.paths.retain(|p| p != path);
                    b.paths.insert(0, path.to_owned());
                } else {
                    b.paths.remove(chosen?);
                }
                let file = self.bookmarks_path.as_deref()?;
                let recent = file.with_file_name("recent_files.toml");
                match b.save(if d.action == RecentFiles {
                    &recent
                } else {
                    file
                }) {
                    Ok(()) => {
                        d.items = b.paths;
                        *m = Menu::default()
                    }
                    Err(e) => self.message(crate::error::describe(&e)),
                }
            }
            key if !k.ctrl && !k.alt => {
                m.query.edit(key);
                m.selected = 0;
                m.scroll = 0
            }
            _ => (),
        }
        None
    }
}
