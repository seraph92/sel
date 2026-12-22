use super::{cmdline, put};
use crate::{app::AppState, app::ConnectMenu, text::*};
use ratatui::Frame;
pub(super) fn draw(f: &mut Frame, menu: &ConnectMenu, state: &AppState) {
    let r = f.area();
    let w = (r.width - 4).min(80);
    let h = (r.height - 4).min(20);
    let x = (r.width - w) / 2;
    let y = (r.height - h) / 2;
    let list = state.connect_matches(&menu.query.text);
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
                crate::i18n::pick(
                    " 연결  user@host[:포트][/경로] 또는 ssh 별칭  Enter 접속  Esc 닫기",
                    " Connect  user@host[:port][/path] or SSH alias  Enter connect  Esc close",
                ),
                t.dialog_title,
            ),
            1 => cmdline::input(f, x + 1, at, w - 2, &menu.query, t.dialog),
            _ if i == h - 1 => put(
                f,
                x,
                at,
                w,
                &crate::localized!(
                    format,
                    " 즐겨찾기 {}개  ↑↓ 선택",
                    " {} bookmarks  ↑↓ select",
                    list.len()
                ),
                t.dialog_title,
            ),
            _ => {
                let idx = first + usize::from(i - 2);
                if let Some(&b) = list.get(idx) {
                    let b = &state.config.bookmarks[b];
                    let line = sanitize_display(&format!(
                        "{}  {}{}",
                        b.name,
                        b.target.display(),
                        b.target
                            .path
                            .as_ref()
                            .map(|p| format!(":{}", p.display()))
                            .unwrap_or_default()
                    ));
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
