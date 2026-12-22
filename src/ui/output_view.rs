use super::put;
use crate::{
    app::AppState,
    exec::output_log::{AnsiStyle, BOLD, CmdState, DIM, REVERSE, StyledLine, UNDERLINE},
    text::{clusters, display_width, ellipsis, nfc, sanitize_display, truncate_end},
};
use ratatui::{
    Frame,
    style::{Modifier, Style},
};
/// 기본 스타일 위에 SGR 상태를 덮어쓴다. 무색 모드에서는 색을 버린다.
fn style_of(base: Style, ansi: AnsiStyle, color: bool) -> Style {
    let mut style = base;
    if color {
        style.fg = ansi.fg.or(style.fg);
        style.bg = ansi.bg.or(style.bg);
    }
    for (bit, modifier) in [
        (BOLD, Modifier::BOLD),
        (DIM, Modifier::DIM),
        (UNDERLINE, Modifier::UNDERLINED),
        (REVERSE, Modifier::REVERSED),
    ] {
        if ansi.attrs & bit != 0 {
            style = style.add_modifier(modifier)
        }
    }
    style
}
/// 한 줄을 스타일 구간별로 그린다. 구간 경계는 문자소 경계다.
fn put_styled(f: &mut Frame, y: u16, width: u16, line: &StyledLine, base: Style, color: bool) {
    put(f, 0, y, width, "", base);
    let mut segments = vec![];
    let mut start = 0;
    let mut style = AnsiStyle::default();
    for run in &line.runs {
        segments.push((start..run.start as usize, style));
        start = run.start as usize;
        style = run.style
    }
    segments.push((start..line.text.len(), style));
    let mut col = 0u16;
    for (range, ansi) in segments {
        let style = style_of(base, ansi, color);
        for (g, w) in clusters(&nfc(&line.text[range])) {
            if w == 0 {
                continue;
            }
            if col + w as u16 > width {
                return;
            }
            let cell = &mut f.buffer_mut()[(col, y)];
            cell.reset();
            cell.set_symbol(g).set_style(style);
            if w == 2 {
                f.buffer_mut()[(col + 1, y)].reset();
            }
            col += w as u16
        }
    }
}
pub fn draw(f: &mut Frame, s: &AppState) {
    let theme = s.active_theme();
    let r = f.area();
    let width = r.width;
    let h = r.height - 4;
    let log = &s.output;
    let status = match log.state {
        CmdState::Running => crate::i18n::pick("실행 중", "Running").into(),
        CmdState::Exited(n) => crate::localized!(format, "종료 코드 {n}", "Exit code {n}"),
        CmdState::Signaled(n) => crate::localized!(format, "시그널 {n}", "Signal {n}"),
        CmdState::None => crate::i18n::pick("기록", "History").into(),
    };
    let prefix = crate::i18n::pick("출력 — ", "Output — ");
    let suffix = format!(" [{status}]");
    let budget = usize::from(width).saturating_sub(display_width(prefix) + display_width(&suffix));
    let cmd = sanitize_display(log.last_cmd.as_deref().unwrap_or_default());
    let title = format!("{prefix}{}{suffix}", truncate_end(&cmd, budget, ellipsis()));
    put(f, 0, 0, width, &title, theme.output_title);
    let mut rows = log.styled_window(width.into(), h.into());
    if rows.is_empty() {
        rows.push(StyledLine {
            text: crate::i18n::pick("아직 실행한 명령이 없습니다", "No commands run yet").into(),
            runs: vec![],
        })
    }
    let offset = if log.follow {
        usize::from(h) - rows.len()
    } else {
        0
    };
    for i in 0..h {
        let line = usize::from(i)
            .checked_sub(offset)
            .and_then(|idx| rows.get(idx));
        put_styled(
            f,
            i + 1,
            width,
            line.unwrap_or(&StyledLine::default()),
            theme.output,
            theme.color,
        )
    }
}
