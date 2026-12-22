use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthChar;

static WIDE: AtomicBool = AtomicBool::new(false);
pub fn set_ambiguous_wide(value: bool) {
    WIDE.store(value, Ordering::Relaxed)
}
pub fn ellipsis() -> &'static str {
    if WIDE.load(Ordering::Relaxed) {
        "..."
    } else {
        "…"
    }
}
pub fn nfc(s: &str) -> String {
    s.nfc().collect()
}
pub fn sanitize_display(s: &str) -> String {
    s.nfc()
        .map(|c| if c.is_control() { '·' } else { c })
        .collect()
}
pub fn clusters(s: &str) -> impl DoubleEndedIterator<Item = (&str, usize)> {
    let wide = WIDE.load(Ordering::Relaxed);
    s.graphemes(true).map(move |g| {
        let width = g
            .chars()
            .filter_map(|c| if wide { c.width_cjk() } else { c.width() })
            .max()
            .unwrap_or(0);
        (g, width)
    })
}
pub fn cell_offset_of_grapheme(s: &str, index: usize) -> usize {
    clusters(s).take(index).map(|(_, w)| w).sum()
}
pub fn display_width(s: &str) -> usize {
    cell_offset_of_grapheme(s, usize::MAX)
}
fn clip(s: &str, max: usize, mark: &str, left: bool) -> String {
    if display_width(s) <= max {
        return s.into();
    }
    let Some(mut budget) = max.checked_sub(display_width(mark)) else {
        return String::new();
    };
    let mut parts = clusters(s);
    let mut boundary = if left { s.len() } else { 0 };
    while let Some((g, w)) = if left {
        parts.next_back()
    } else {
        parts.next()
    } {
        if w > budget {
            break;
        }
        budget -= w;
        if left {
            boundary -= g.len()
        } else {
            boundary += g.len()
        }
    }
    if left {
        format!("{mark}{}", &s[boundary..])
    } else {
        format!("{}{mark}", &s[..boundary])
    }
}
/// 가로 스크롤한 화면에 온전히 들어가는 문자소의 바이트 구간.
/// 긴 줄에서 화면 오른쪽의 보이지 않는 접미사는 순회하지 않는다.
pub(crate) fn visible_range(line: &str, left: usize, width: usize) -> Range<usize> {
    let mut start = 0;
    let mut end = 0;
    let mut skipped = 0;
    let mut used = 0;
    for (g, cells) in clusters(line) {
        if skipped < left {
            skipped += cells;
            start += g.len();
            end = start;
        } else if used + cells <= width {
            used += cells;
            end += g.len();
        } else {
            break;
        }
    }
    start..end
}
pub fn truncate_end(s: &str, max: usize, mark: &str) -> String {
    clip(s, max, mark, false)
}
pub fn truncate_start(s: &str, max: usize, mark: &str) -> String {
    clip(s, max, mark, true)
}
pub fn pad_end(s: &str, cells: usize) -> String {
    let mut out = truncate_end(s, cells, "");
    out.push_str(&" ".repeat(cells - display_width(&out)));
    out
}
pub fn pad_start(s: &str, cells: usize) -> String {
    let out = truncate_start(s, cells, "");
    " ".repeat(cells - display_width(&out)) + &out
}
pub fn wrap(s: &str, cells: usize) -> Vec<String> {
    let mut lines = vec![];
    for line in s.split('\n') {
        let mut row = String::new();
        let mut used = 0;
        for (g, w) in clusters(line) {
            if used + w > cells && used > 0 {
                lines.push(std::mem::take(&mut row));
                used = 0
            }
            if w <= cells {
                row.push_str(g);
                used += w
            }
        }
        lines.push(row)
    }
    lines
}
#[test]
fn wrap_ranges_matches_wrap() {
    for s in [
        "",
        "abcdefgh",
        "가나다라마",
        "a한b",
        "한👨‍👩‍👧e\u{301}x한",
        "\u{301}a한",
        "\u{1112}\u{1161}\u{11ab}가a",
    ] {
        for cells in 1..9 {
            let rows: Vec<_> = wrap_ranges(s, cells).into_iter().map(|r| &s[r]).collect();
            assert_eq!(rows, wrap(s, cells), "{s:?} {cells}")
        }
    }
}
#[test]
fn contract() {
    for (s, w) in [
        ("abc", 3),
        ("한글", 4),
        ("a한b", 4),
        ("e\u{301}", 1),
        ("🙂", 2),
        ("👨‍👩‍👧", 2),
    ] {
        assert_eq!(display_width(s), w)
    }
    assert_eq!(truncate_end("한글파일", 5, "…"), "한글…");
    assert_eq!(truncate_end("한글파일", 4, "…"), "한…");
    assert_eq!(pad_end("한", 4), "한  ");
    assert_eq!(pad_end("한글파일", 5), "한글 ");
    assert_eq!(pad_start("12", 5), "   12");
    let path = truncate_start("/home/seraph/문서/보고서", 12, "…");
    assert!(display_width(&path) <= 12 && path.starts_with('…') && path.ends_with("보고서"));
    assert_eq!(wrap("가나다라", 5), ["가나", "다라"]);
    assert_eq!(nfc("\u{1112}\u{1161}\u{11ab}"), "한");
    assert_eq!(sanitize_display("a\nb"), "a·b");
    assert_eq!(cell_offset_of_grapheme("한👨‍👩‍👧a", 2), 4);
}

/// 개행이 없는 한 줄을 `wrap`과 같은 규칙으로 나누어 각 행의 바이트 구간을 돌려준다.
/// 구간 경계는 항상 문자소 경계이며 셀 폭보다 넓어 버려지는 문자소는 구간에서 빠진다.
pub fn wrap_ranges(line: &str, cells: usize) -> Vec<Range<usize>> {
    // 제어 문자가 치환된 출력 로그 줄은 대부분 ASCII이므로 문자소 분해 없이 자른다.
    if cells > 0 && line.is_ascii() && !line.bytes().any(|b| b.is_ascii_control()) {
        let mut rows: Vec<_> = (0..line.len())
            .step_by(cells)
            .map(|at| at..(at + cells).min(line.len()))
            .collect();
        if rows.is_empty() {
            rows.push(0..0)
        }
        return rows;
    }
    let mut rows = vec![];
    let mut row: Option<Range<usize>> = None;
    let mut used = 0;
    let mut at = 0;
    for (g, w) in clusters(line) {
        if used + w > cells && used > 0 {
            rows.extend(row.take());
            used = 0
        }
        if w <= cells {
            match &mut row {
                Some(r) => r.end = at + g.len(),
                None => row = Some(at..at + g.len()),
            }
            used += w
        }
        at += g.len()
    }
    rows.push(row.unwrap_or(line.len()..line.len()));
    rows
}

/// 일치 시작점 앞의 문맥을 일부 남기고 셀 폭 안에 들어오는 구간을 고른다.
pub fn match_window(line: &str, at: usize, width: usize) -> String {
    if clusters(line)
        .try_fold(0, |total, (_, w)| (total + w <= width).then_some(total + w))
        .is_some()
    {
        return line.into();
    }
    let mut start = at;
    let mut left = 0;
    for (g, cells) in clusters(&line[..at]).rev() {
        if left + cells > width / 4 {
            break;
        }
        start -= g.len();
        left += cells;
    }
    let mark = ellipsis();
    let mut out = if start == 0 {
        String::new()
    } else {
        mark.to_owned()
    };
    let mut used = display_width(&out);
    for (g, cells) in clusters(&line[start..]) {
        out.push_str(g);
        used += cells;
        if used > width {
            return truncate_end(&out, width, mark);
        }
    }
    out
}
