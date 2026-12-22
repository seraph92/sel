use super::{cmdline, put};
use crate::{app::AppState, app::Menu, text::*};
use ratatui::Frame;
pub(super) fn draw(f: &mut Frame, menu: &Menu, state: &AppState) {
    let r = f.area();
    let w = (r.width - 4).min(80);
    let h = (r.height - 4).min(20);
    let x = (r.width - w) / 2;
    let y = (r.height - h) / 2;
    let list = state.history_matches(menu);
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
                    " 명령 히스토리  ↑↓ 선택  Enter 채우기  Delete 삭제  Esc 닫기",
                    " History  ↑↓ select  Enter insert  Delete remove  Esc close",
                ),
                t.dialog_title,
            ),
            1 => cmdline::input(f, x + 1, at, w - 2, &menu.query, t.dialog),
            _ if i == h - 1 => put(
                f,
                x,
                at,
                w,
                &crate::localized!(format, " {}개 항목", " {} items", list.len()),
                t.dialog_title,
            ),
            _ => {
                let idx = first + usize::from(i - 2);
                if let Some(&entry) = list.get(idx) {
                    let line = sanitize_display(&state.history.entries()[entry]);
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
