use super::{put, theme::Theme};
use crate::{
    app::PanelState,
    fs::{entry::EntryKind, perm::permissions},
    text::*,
    vfs::VfsKind,
};
use ratatui::{Frame, layout::Rect};
pub fn draw(f: &mut Frame, r: Rect, p: &PanelState, active: bool, theme: &Theme) {
    draw_tab(f, r, p, active, theme, "")
}
pub(super) fn draw_tab(
    f: &mut Frame,
    r: Rect,
    p: &PanelState,
    active: bool,
    theme: &Theme,
    tab: &str,
) {
    if r.width < 24 || r.height < 4 {
        return;
    }
    let w = usize::from(r.width - 2);
    let border = if ellipsis() == "…" {
        ("│", "─", "┌", "┐", "└", "┘")
    } else {
        ("|", "-", "+", "+", "+", "+")
    };
    // 로컬이 아닌 위치는 VFS 표시 문자열을 제목으로 쓰고 오른쪽 끝에 종류 배지를 붙인다.
    let badge = match p.vfs.kind() {
        VfsKind::Local => "",
        VfsKind::Archive => crate::i18n::pick("[압축]", "[Archive]"),
        VfsKind::Remote if p.vfs.is_lost() => "[SFTP x]",
        VfsKind::Remote => "[SFTP]",
    };
    let shown = if badge.is_empty() {
        p.cwd.to_string_lossy().into_owned()
    } else {
        p.label()
    };
    let shown = if p.branch.is_empty() {
        shown
    } else {
        format!("{shown} [{}]", p.branch)
    };
    let title = truncate_start(
        &sanitize_display(&shown),
        w.saturating_sub(display_width(badge) + display_width(tab)),
        ellipsis(),
    );
    let title = format!("{tab}{title}");
    let top = format!(
        "{}{}{}{}{}",
        border.2,
        title,
        border
            .1
            .repeat(w - display_width(&title) - display_width(badge)),
        badge,
        border.3
    );
    put(
        f,
        r.x,
        r.y,
        r.width,
        &top,
        if active {
            theme.panel_title_active
        } else {
            theme.panel
        },
    );
    let bottom = format!("{}{}{}", border.4, border.1.repeat(w), border.5);
    put(f, r.x, r.bottom() - 1, r.width, &bottom, theme.panel);
    if let Some(filter) = &p.filter {
        let count = format!(
            "{} ({}/{}) ",
            if filter.editing { "▏" } else { "" },
            p.visible_len().saturating_sub(1),
            filter.total
        );
        let label = crate::i18n::pick(" 필터: ", " Filter: ");
        let budget = w.saturating_sub(display_width(label) + display_width(&count));
        let line = format!(
            "{label}{}{count}",
            truncate_start(&filter.query, budget, ellipsis())
        );
        put(
            f,
            r.x + 1,
            r.bottom() - 1,
            r.width - 2,
            &line,
            theme.filter_bar,
        );
    }
    let size_width = if p.units == 1 { 20.min(w - 4) } else { 7 };
    let date = if w >= 36 { 12 } else { 0 };
    let mode = if w >= 50 { 10 } else { 0 };
    let columns = |name: &str, size: &str, time: &str, perm: &str| {
        format!(
            "{} {}{}{}",
            pad_end(name, w - 1 - size_width - date - mode),
            pad_start(size, size_width),
            pad_start(time, date),
            pad_start(perm, mode)
        )
    };
    for i in 1..r.height - 1 {
        let idx = p.scroll + usize::from(i - 1);
        let (line, style) = if i == 1 {
            (
                columns(
                    crate::i18n::pick("이름", "Name"),
                    crate::i18n::pick("크기", "Size"),
                    crate::i18n::pick("수정 시각", "Modified"),
                    crate::i18n::pick("권한", "Mode"),
                ),
                theme.dir,
            )
        } else if i == 2 && p.loading {
            (
                if let Some(host) = &p.connecting {
                    crate::localized!(
                        format,
                        "접속 중{} {}",
                        "Connecting{} {}",
                        ellipsis(),
                        sanitize_display(host)
                    )
                } else if p.open_cancel.is_some() {
                    crate::localized!(
                        format,
                        "압축 색인 중{} {}개",
                        "Indexing archive{} {} entries",
                        ellipsis(),
                        p.open_count
                    )
                } else {
                    crate::localized!(format, "불러오는 중{}", "Loading{}", ellipsis())
                },
                theme.panel,
            )
        } else if let Some(e) = p.get_entry(idx - 1) {
            let mut name = e.display.clone();
            if let Some(status) = p.git.get(&e.name) {
                name = format!("{status} {name}")
            }
            let dir_size = matches!(e.kind, EntryKind::Dir)
                .then(|| p.dir_sizes.get(&e.name).copied())
                .flatten();
            let size = if let Some(bytes) = if matches!(e.kind, EntryKind::File) {
                Some(e.size)
            } else {
                dir_size
            } {
                if p.units == 0 {
                    crate::fs::entry::Entry::format_bytes(bytes)
                } else if p.units == 1 {
                    bytes.to_string()
                } else {
                    format!(
                        "{:.1}{}",
                        bytes as f64 / 1024f64.powi(p.units as i32 - 1),
                        ["", "", "K", "M", "G"][p.units]
                    )
                }
            } else {
                e.size_label()
            };
            let mut style = match e.kind {
                EntryKind::Dir => theme.dir,
                EntryKind::Symlink { broken, .. } => {
                    name.insert(0, '@');
                    if broken { theme.broken } else { theme.link }
                }
                _ if e.unreadable() => {
                    // 암호화·미지원 방식 압축 항목
                    name.insert(0, '!');
                    theme.broken
                }
                _ if e.is_exec => theme.exec,
                _ => theme.panel,
            };
            if p.cursor == idx - 1 {
                style = if active {
                    theme.cursor_active
                } else {
                    theme.cursor_inactive
                }
            }
            if p.marked.contains(&e.name) {
                name.insert(0, '*');
                style = if p.cursor == idx - 1 {
                    theme.marked_cursor()
                } else {
                    theme.mark
                };
            }
            (
                columns(&name, &size, &e.time_label(), &permissions(e.mode)),
                style,
            )
        } else if i == 3 && p.filter.is_some() && p.visible_len() == 1 {
            (
                crate::i18n::pick("일치하는 항목이 없습니다", "No matches").into(),
                theme.panel,
            )
        } else {
            (String::new(), theme.panel)
        };
        let y = r.y + i;
        put(f, r.x, y, 1, border.0, theme.panel);
        put(f, r.x + 1, y, r.width - 2, &line, style);
        put(f, r.right() - 1, y, 1, border.0, theme.panel)
    }
}
