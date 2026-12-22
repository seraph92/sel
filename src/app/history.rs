use super::*;
impl AppState {
    pub(super) fn open_history(&mut self) {
        let mut query = CmdLine {
            text: self.cmdline.text.clone(),
            cursor: 0,
        };
        query.edit(Key::End);
        self.dialog = Some(Dialog::History(Menu {
            query,
            ..Menu::default()
        }));
    }
    /// 현재 질의에 맞는 `history.entries()` 인덱스 목록(최근 순).
    pub fn history_matches(&self, menu: &Menu) -> Vec<usize> {
        self.history.matches(&menu.query.text)
    }
    pub(super) fn history_key(&mut self, k: KeyChord) -> Option<Effect> {
        if k.ctrl || k.alt {
            return None;
        }
        let Some(Dialog::History(menu)) = &mut self.dialog else {
            return None;
        };
        let list = self.history.matches(&menu.query.text);
        let last = list.len().saturating_sub(1);
        match k.key {
            Key::Esc => self.dialog = None,
            Key::Enter => {
                let chosen = list
                    .get(menu.selected)
                    .map(|&i| self.history.entries()[i].clone());
                self.dialog = None;
                if let Some(text) = chosen {
                    self.cmdline = CmdLine { text, cursor: 0 };
                    self.cmdline.edit(Key::End);
                }
            }
            Key::Up => menu.selected = menu.selected.saturating_sub(1),
            Key::Down => menu.selected = (menu.selected + 1).min(last),
            Key::PageUp => menu.selected = menu.selected.saturating_sub(10),
            Key::PageDown => menu.selected = (menu.selected + 10).min(last),
            Key::Delete => {
                if let Some(&index) = list.get(menu.selected) {
                    menu.selected = menu.selected.min(last.saturating_sub(1));
                    if let Some(warning) = self.history.remove(index) {
                        self.message(warning)
                    }
                }
            }
            key => {
                menu.query.edit(key);
                menu.selected = 0
            }
        }
        None
    }
}
