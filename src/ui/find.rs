use super::{cmdline, put, theme::Theme};
use crate::{
    app::{FindHit, FindState},
    text::*,
};
use ratatui::Frame;
use std::ops::Range;

fn result(d: &FindState, hit: &FindHit, width: usize) -> (String, Vec<Range<usize>>) {
    let path = sanitize_display(&hit.rel.to_string_lossy());
    if let Some((number, snippet)) = &hit.line {
        let suffix = format!(":{number}: ");
        let available = width.saturating_sub(display_width(&suffix));
        let path = truncate_start(
            &path,
            available.saturating_sub(display_width(snippet).min(available / 2)),
            ellipsis(),
        );
        let prefix = format!("{path}{suffix}");
        let budget = width.saturating_sub(display_width(&prefix));
        let shown = if display_width(snippet) > budget {
            match_window(snippet, d.matcher.anchor(snippet), budget)
        } else {
            snippet.clone()
        };
        let ranges = d
            .matcher
            .highlight_fragment(&shown)
            .into_iter()
            .map(|r| r.start + prefix.len()..r.end + prefix.len())
            .collect();
        return (prefix + &shown, ranges);
    }
    let start = if d.query.text.contains('/') {
        0
    } else {
        path.rfind('/').map_or(0, |i| i + 1)
    };
    let shown = truncate_start(&path, width, ellipsis());
    let removed = path.len() - shown.len();
    let prefix = if shown != path { ellipsis().len() } else { 0 };
    let ranges = d
        .matcher
        .highlight(&path[start..])
        .into_iter()
        .filter_map(|r| {
            let end = (r.end + start).saturating_sub(removed);
            let begin = (r.start + start).saturating_sub(removed).max(prefix);
            (begin < end).then_some(begin..end)
        })
        .collect();
    (shown, ranges)
}

pub(super) fn draw(f: &mut Frame, d: &FindState, t: &Theme) {
    let area = f.area();
    let w = area.width / 5 * 4;
    let h = (usize::from(area.height) * 4 / 5) as u16;
    let x = (area.width - w) / 2;
    let y = (area.height - h) / 2;
    for row in y..y + h {
        for col in [x - 1, x + w - 1] {
            let c = &mut f.buffer_mut()[(col, row)];
            if display_width(c.symbol()) == 2 {
                c.reset()
            }
        }
        put(f, x, row, w, "", t.dialog)
    }
    let content = d.mode == crate::search::FindMode::Content;
    put(
        f,
        x,
        y,
        w,
        if content {
            crate::i18n::pick(
                " 찾기 ─ 내용     Enter 이동  Esc 닫기",
                " Find - Content   Enter go to  Esc close",
            )
        } else {
            crate::i18n::pick(
                " 찾기 ─ 이름     Enter 이동  Esc 닫기",
                " Find - Name   Enter go to  Esc close",
            )
        },
        t.dialog_title,
    );
    let label = crate::i18n::pick(" 질의: ", " Query: ");
    let offset = display_width(label) as u16;
    put(f, x, y + 1, offset, label, t.dialog);
    cmdline::input(f, x + offset, y + 1, w - offset, &d.query, t.dialog);
    put(
        f,
        x,
        y + 2,
        w,
        if content {
            crate::i18n::pick(
                " 모드: 이름  [내용]    Tab 전환",
                " Mode: Name  [Content]    Tab switch",
            )
        } else {
            crate::i18n::pick(
                " 모드: [이름]  내용    Tab 전환",
                " Mode: [Name]  Content    Tab switch",
            )
        },
        t.dialog,
    );
    let check = |flag| if flag { "x" } else { " " };
    put(
        f,
        x,
        y + 3,
        w,
        &crate::localized!(
            format,
            " [{}] 숨김 포함(Ctrl+B)  [{}] 제외 폴더(Ctrl+E)",
            " [{}] Hidden (Ctrl+B)  [{}] Exclusions (Ctrl+E)",
            check(d.include_hidden),
            check(d.use_excludes)
        ),
        t.dialog,
    );
    let count = FindState::rows(area.height.into());
    let first = (d.selected + 1).saturating_sub(count);
    for (idx, hit) in d.results.iter().enumerate().skip(first).take(count) {
        let row = y + 4 + (idx - first) as u16;
        let (line, ranges) = result(d, hit, usize::from(w - 2));
        let selected = idx == d.selected;
        let style = if selected {
            t.dialog_selected
        } else {
            t.dialog
        };
        put(
            f,
            x,
            row,
            w,
            &format!("{} {line}", if selected { ">" } else { " " }),
            style,
        );
        let mut col = x + 2;
        let mut byte = 0;
        let mut marks = ranges.iter().peekable();
        for (g, cells) in clusters(&line) {
            while marks.peek().is_some_and(|r| r.end <= byte) {
                marks.next();
            }
            if cells > 0 && marks.peek().is_some_and(|r| r.start <= byte) {
                f.buffer_mut()[(col, row)].set_style(t.match_highlight);
            }
            col += cells as u16;
            byte += g.len();
        }
    }
    let status = if d.running {
        crate::i18n::pick("검색 중…", "Searching…")
    } else if d.deadline.is_some() {
        crate::i18n::pick("입력 대기", "Waiting")
    } else {
        crate::i18n::pick("검색 완료", "Done")
    };
    put(
        f,
        x,
        y + h - 2,
        w,
        &crate::localized!(
            format,
            " {status} {}개 탐색 · 일치 {}개",
            " {status} {} scanned · {} matches",
            d.scanned,
            d.results.len()
        ),
        t.dialog,
    );
    let mut notes = vec![];
    if d.truncated {
        notes.push(crate::i18n::pick("결과가 많아 일부만 표시", "Result limit reached").to_owned())
    }
    if d.binary > 0 {
        notes.push(crate::localized!(
            format,
            "바이너리 {}개 건너뜀",
            "Skipped {} binary files",
            d.binary
        ))
    }
    if d.errors > 0 {
        notes.push(crate::localized!(
            format,
            "읽지 못한 항목 {}개",
            "Could not read {} items",
            d.errors
        ))
    }
    put(f, x, y + h - 1, w, &notes.join(" · "), t.dialog);
}
