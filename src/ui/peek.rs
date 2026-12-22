//! 서브셸 화면 오버레이: 에뮬레이터 격자를 패널 영역 위에 읽기 전용으로 그린다.
use crate::{
    app::AppState,
    text,
    vt::{self, Cell, Color as VtColor, Snapshot},
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, Borders, Clear},
};

pub const TITLE: &str = " 서브셸 화면 (읽기 전용 · 아무 키나 닫기 · Ctrl+]로 서브셸 전환) ";

fn color(c: VtColor) -> Color {
    match c {
        VtColor::Default => Color::Reset,
        VtColor::Indexed(n) => Color::Indexed(n),
        VtColor::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

pub fn style(cell: &Cell) -> Style {
    let mut s = Style::default().fg(color(cell.fg)).bg(color(cell.bg));
    let m = cell.mods;
    for (bit, modifier) in [
        (vt::BOLD, Modifier::BOLD),
        (vt::DIM, Modifier::DIM),
        (vt::ITALIC, Modifier::ITALIC),
        (vt::UNDERLINE, Modifier::UNDERLINED),
        (vt::REVERSE, Modifier::REVERSED),
        (vt::STRIKE, Modifier::CROSSED_OUT),
    ] {
        if m & bit != 0 {
            s = s.add_modifier(modifier)
        }
    }
    s
}

/// 격자 중 보일 행 범위. 넘치면 아래쪽 행을 우선하되, 내용이 위쪽에만 있으면(빈 아래 행은 건너뜀)
/// 쓰인 마지막 행(또는 커서 행)까지가 보이도록 창을 잡는다.
pub fn visible_rows(snap: &Snapshot, height: usize) -> std::ops::Range<usize> {
    let used = (0..snap.rows)
        .rev()
        .find(|&y| (0..snap.cols).any(|x| snap.cell(x, y).ch != ' ' || snap.cell(x, y).width == 0))
        .map_or(0, |y| y + 1);
    let end = used.max(snap.cursor.1 + 1).max(height).min(snap.rows);
    end.saturating_sub(height)..end
}

pub fn draw(f: &mut Frame, snap: &Snapshot, state: &AppState) {
    let r = f.area();
    let area = Rect::new(0, 0, r.width, r.height.saturating_sub(3));
    if area.width < 4 || area.height < 3 {
        return;
    }
    f.render_widget(Clear, area);
    let title = text::truncate_end(
        crate::i18n::message(TITLE),
        usize::from(area.width) - 2,
        text::ellipsis(),
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(state.theme.dialog)
        .title(title)
        .title_style(state.theme.dialog_title);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let rows = visible_rows(snap, usize::from(inner.height));
    let first = rows.start;
    for y in rows {
        let sy = inner.y + (y - first) as u16;
        let mut x = 0usize;
        while x < snap.cols.min(usize::from(inner.width)) {
            let cell = snap.cell(x, y);
            let at_cursor = snap.cursor_visible && snap.cursor == (x, y);
            let mut st = style(cell);
            if at_cursor {
                st = st.add_modifier(Modifier::REVERSED);
            }
            let sx = inner.x + x as u16;
            match cell.width {
                0 => {}
                2 if x + 1 >= usize::from(inner.width) => {
                    // 오른쪽 경계에 걸린 2칸 문자는 공백으로 대신한다.
                    f.buffer_mut()[(sx, sy)].reset();
                }
                w => {
                    let mut buf = [0u8; 4];
                    let out = &mut f.buffer_mut()[(sx, sy)];
                    out.reset();
                    out.set_symbol(cell.ch.encode_utf8(&mut buf)).set_style(st);
                    if w == 2 {
                        let tail = &mut f.buffer_mut()[(sx + 1, sy)];
                        tail.reset();
                        tail.set_style(st);
                    }
                }
            }
            x += 1;
        }
    }
}
