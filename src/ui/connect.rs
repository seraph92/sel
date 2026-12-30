use super::{cmdline, put};
use crate::{
    app::{AppState, ConnectEntry, ConnectMenu},
    text::*,
};
use ratatui::Frame;
pub(super) fn draw(f: &mut Frame, menu: &ConnectMenu, state: &AppState) {
    let r = f.area();
    let w = (r.width - 4).min(80);
    let h = (r.height - 4).min(20);
    let x = (r.width - w) / 2;
    let y = (r.height - h) / 2;
    let list = state.connect_entries(&menu.query.text);
    let bookmark_count = list
        .iter()
        .filter(|e| matches!(e, ConnectEntry::Bookmark(_)))
        .count();
    let recent_count = list
        .iter()
        .filter(|e| matches!(e, ConnectEntry::Recent(_)))
        .count();
    let rows = usize::from(h - 3);
    let first = (menu.selected + 1).saturating_sub(rows);
    let t = &state.theme;
    for i in 0..h {
        let at = y + i;
        for col in [x - 1, x + w - 1] {
            let cell = &mut f.buffer_mut()[(col, at)];
            if display_width(cell.symbol()) == 2 {
                cell.reset()
            }
        }
        put(f, x, at, w, "", t.dialog);
        match i {
            0 => put(
                f,
                x,
                at,
                w,
                if menu.renaming.is_some() {
                    crate::i18n::pick(
                        " 즐겨찾기 이름 변경  Enter 저장  Esc 취소",
                        " Rename bookmark  Enter save  Esc cancel",
                    )
                } else {
                    crate::i18n::pick(
                        " 연결  user@host[:포트][/경로] 또는 ssh 별칭  Enter 접속  Esc 닫기",
                        " Connect  user@host[:port][/path] or SSH alias  Enter connect  Esc close",
                    )
                },
                t.dialog_title,
            ),
            1 => cmdline::input(f, x + 1, at, w - 2, &menu.query, t.dialog),
            _ if i == h - 1 => put(
                f,
                x,
                at,
                w,
                if menu.renaming.is_some() {
                    crate::i18n::pick(
                        " 새 이름을 입력하고 Enter를 누르세요",
                        " Type a new name and press Enter",
                    )
                    .into()
                } else {
                    crate::localized!(
                        format,
                        " 즐겨찾기 {} · 최근 {}  Alt+B 추가  Alt+R 이름  Del 삭제",
                        " {} bookmarks · {} recent  Alt+B add  Alt+R rename  Del remove",
                        bookmark_count,
                        recent_count
                    )
                }
                .as_str(),
                t.dialog_title,
            ),
            _ => {
                let idx = first + usize::from(i - 2);
                if let Some(entry) = list.get(idx) {
                    let line = match entry {
                        ConnectEntry::Bookmark(b) => {
                            let b = &state.config.bookmarks[*b];
                            sanitize_display(&format!(
                                "[★] {}  {}{}",
                                b.name,
                                b.target.display(),
                                b.target
                                    .path
                                    .as_ref()
                                    .map(|p| format!(":{}", p.display()))
                                    .unwrap_or_default()
                            ))
                        }
                        ConnectEntry::Alias(host) => sanitize_display(&format!("[SSH] {host}")),
                        ConnectEntry::Recent(host) => sanitize_display(&format!(
                            "[{}] {}",
                            crate::i18n::pick("최근", "Recent"),
                            host
                        )),
                    };
                    let row = format!(" {}", truncate_end(&line, usize::from(w) - 2, ellipsis()));
                    put(
                        f,
                        x,
                        at,
                        w,
                        &row,
                        if idx == menu.selected {
                            t.dialog_selected
                        } else {
                            t.dialog
                        },
                    )
                }
            }
        }
    }
}
