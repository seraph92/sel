pub mod output_view;
pub mod panel;
pub mod peek;
pub mod theme;
use crate::text;
use ratatui::{Frame, style::Style};
pub fn put(f: &mut Frame, x: u16, y: u16, width: u16, s: &str, style: Style) {
    let mut col = x;
    for (g, w) in text::clusters(&text::pad_end(s, width.into())) {
        if w == 0 {
            continue;
        }
        let cell = &mut f.buffer_mut()[(col, y)];
        cell.reset();
        cell.set_symbol(g).set_style(style);
        if w == 2 {
            f.buffer_mut()[(col + 1, y)].reset();
        }
        col += w as u16;
    }
}
pub mod cmdline;
mod connect;
pub mod dialog;
mod history;
use crate::app::AppState;
use ratatui::layout::Rect;
pub fn draw(f: &mut Frame, s: &AppState) {
    let r = f.area();
    if r.width < 60 || r.height < 12 {
        if r.height > 0 {
            put(
                f,
                0,
                0,
                r.width,
                crate::i18n::pick(
                    "터미널이 너무 작습니다 (최소 60×12)",
                    "Terminal too small (minimum 60×12)",
                ),
                s.active_theme().info,
            )
        }
        return;
    }
    if let Some(v) = &s.viewer {
        v.draw(f, &s.theme);
        if let Some(d) = &s.dialog {
            dialog::draw(f, d, s)
        }
        return;
    }
    if s.view == crate::app::ViewMode::Output {
        output_view::draw(f, s)
    } else {
        let half = r.width / 2;
        let h = r.height - 3;
        for (i, (x, w)) in [(0, half), (half, r.width - half)].into_iter().enumerate() {
            let area = match s.layout {
                1 => Rect::new(
                    0,
                    if i == 0 { 0 } else { h / 2 },
                    r.width,
                    (h + i as u16) / 2,
                ),
                2 if i != s.active => continue,
                2 => Rect::new(0, 0, r.width, h),
                _ => Rect::new(x, 0, w, h),
            };
            if s.preview.enabled && i != s.active {
                s.preview
                    .draw(f, area, &s.panels[s.active], s.active_theme());
                continue;
            }
            panel::draw_tab(
                f,
                area,
                &s.panels[i],
                s.active == i,
                s.active_theme(),
                &s.tabs[i].label(),
            )
        }
    }
    cmdline::draw(f, s);
    if let Some(snap) = &s.peek {
        peek::draw(f, snap, s)
    }
    if let Some(d) = &s.dialog {
        dialog::draw(f, d, s)
    }
}
mod find;
