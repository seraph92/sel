use super::*;

/// 현재 파일시스템 안의 방문 기록만 보존해 닫힌 원격 연결을 참조하지 않는다.
#[derive(Default)]
pub struct Navigation {
    paths: Vec<PathBuf>,
    at: usize,
    requested: Option<(u64, usize)>,
}
impl PanelState {
    pub(super) fn navigate_dir(&mut self, side: usize, forward: bool) -> Option<Effect> {
        if self.loading {
            return None;
        }
        let at = if forward {
            self.navigation.at + 1
        } else {
            self.navigation.at.checked_sub(1)?
        };
        let path = self.navigation.paths.get(at)?.clone();
        let effect = self.load(side, path);
        self.navigation.requested = Some((self.load_gen, at));
        Some(effect)
    }
    pub(super) fn visited(&mut self) {
        let nav = &mut self.navigation;
        if self.vfs != self.pending_vfs {
            *nav = Navigation::default();
        } else if let Some((generation, at)) = nav.requested.take()
            && generation == self.load_gen
        {
            nav.at = at;
            return;
        } else if nav.paths.is_empty() {
            nav.paths.push(self.cwd.clone());
        }
        nav.paths.truncate(nav.at + 1);
        nav.paths.push(self.pending.clone());
        if nav.paths.len() > 100 {
            nav.paths.remove(0);
        }
        nav.at = nav.paths.len() - 1;
    }
}
