use super::*;
use crate::search::matcher::Matcher;
#[derive(Default)]
pub struct FilterState {
    pub query: String,
    pub matcher: Matcher,
    pub editing: bool,
    pub total: usize,
}
impl PanelState {
    pub fn concealed_marks(&self) -> usize {
        if self.marked.is_empty() {
            return 0;
        }
        self.marked.len().saturating_sub(
            self.visible()
                .filter(|e| self.marked.contains(&e.name))
                .count(),
        )
    }
    pub(super) fn rebuild(&mut self) {
        let old = self.entries.get(self.cursor).copied().unwrap_or(0);
        self.entries.clear();
        self.entries.reserve(self.source.len());
        let mut total = 0;
        for (i, e) in self.source.iter().enumerate() {
            if e.name != ".." {
                if !self.show_hidden && e.name.as_encoded_bytes().starts_with(b".") {
                    continue;
                }
                total += 1;
                if let Some(f) = &self.filter
                    && !f.matcher.matches_nfc(&e.display)
                {
                    continue;
                }
            }
            self.entries.push(i);
        }
        if let Some(f) = &mut self.filter {
            f.total = total
        }
        self.cursor = self
            .entries
            .partition_point(|&i| i <= old)
            .saturating_sub(1);
    }
    pub fn clear_filter(&mut self) {
        if self.filter.take().is_some() {
            self.rebuild()
        }
    }
    pub fn editing(&self) -> bool {
        self.filter.as_ref().is_some_and(|f| f.editing)
    }
    fn filter_key(&mut self, key: Key, step: usize) {
        let Some(f) = &mut self.filter else { return };
        match key {
            Key::Char(c) if !c.is_control() => f.query.push(c),
            Key::Backspace => {
                let end = text::clusters(&f.query)
                    .next_back()
                    .map_or(0, |(g, _)| f.query.len() - g.len());
                f.query.truncate(end);
                if f.query.is_empty() {
                    return self.clear_filter();
                }
            }
            Key::Esc => return self.clear_filter(),
            Key::Enter | Key::Tab => {
                f.editing = false;
                return;
            }
            Key::Up => return self.cursor = self.cursor.saturating_sub(1),
            Key::Down => return self.cursor += 1,
            Key::PageUp => return self.cursor = self.cursor.saturating_sub(step),
            Key::PageDown => return self.cursor += step,
            Key::Home => return self.cursor = 0,
            Key::End => return self.cursor = self.visible_len(),
            _ => return,
        }

        f.matcher = Matcher::new(&f.query);
        self.rebuild();
    }
}
impl AppState {
    pub(super) fn filter_input(&mut self, k: KeyChord) -> bool {
        let p = &mut self.panels[self.active];
        if k.ctrl || k.alt || !p.editing() || self.view != ViewMode::Panels {
            return false;
        }
        p.filter_key(k.key, self.rows.saturating_sub(1).max(1));
        if k.key == Key::Tab {
            self.active = 1 - self.active
        }
        true
    }
}
