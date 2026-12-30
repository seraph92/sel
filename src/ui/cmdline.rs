use super::put;
use crate::{
    app::{AppState, CmdLine},
    fs::perm::permissions,
    text::*,
};
use ratatui::{Frame, style::Style};
pub fn input(f: &mut Frame, x: u16, y: u16, width: u16, cmd: &CmdLine, style: Style) {
    let offset = cell_offset_of_grapheme(&cmd.text, cmd.cursor);
    let left = clusters(&cmd.text)
        .take(cmd.cursor)
        .map(|(g, _)| g)
        .collect::<String>();
    let visible = truncate_start(&left, usize::from(width - 1), "");
    let cursor = offset.min(display_width(&visible));
    let line = visible
        + &clusters(&cmd.text)
            .skip(cmd.cursor)
            .map(|(g, _)| g)
            .collect::<String>();
    put(f, x, y, width, &line, style);
    f.set_cursor_position((x + cursor as u16, y))
}
pub fn draw(f: &mut Frame, s: &AppState) {
    let theme = s.active_theme();
    let r = f.area();
    let w = r.width;
    let y = r.height - 3;
    let p = &s.panels[s.active];
    let profile = format!("[{}]", s.keymap.name);
    let pw = display_width(&profile) as u16;
    // 정보 줄 오른쪽 끝: 백그라운드가 있으면 `bg:N`을 프로파일 앞에 붙인다.
    let tag = if s.background > 0 {
        format!("bg:{} ", s.background)
    } else {
        String::new()
    };
    let rw = display_width(&tag) as u16 + pw;
    let info = if s.keymap.pending() {
        "Esc-".into()
    } else if let Some((msg, _)) = &s.status {
        msg.clone()
    } else if s.transfers.background
        && let Some(j) = &s.job
    {
        crate::localized!(
            format,
            "전송 {}/{} B · 대기 {}",
            "Transfer {}/{} B · {} queued",
            j.copied,
            j.bytes,
            s.transfers.queue.len()
        )
    } else if !p.marked.is_empty() {
        let hidden = p.concealed_marks();
        if hidden > 0 {
            crate::localized!(
                format,
                "선택 {}개 중 {}개 가려짐 ({} 바이트)",
                "{} selected, {} hidden ({} bytes)",
                p.marked.len(),
                hidden,
                p.marked_bytes
            )
        } else {
            crate::localized!(
                format,
                "{}개 선택 ({} 바이트, 숨김 0개)",
                "{} selected ({} bytes, 0 hidden)",
                p.marked.len(),
                p.marked_bytes
            )
        }
    } else if let Some(e) = p.get_entry(p.cursor) {
        let id = |n: u32| {
            if n == crate::fs::entry::Entry::UNKNOWN_ID {
                "?".to_string()
            } else {
                n.to_string()
            }
        };
        let owner = format!("{} {}:{} ", permissions(e.mode), id(e.uid), id(e.gid));
        let size = crate::localized!(format, " {} 바이트", " {} bytes", e.size);
        let budget =
            usize::from(w - rw).saturating_sub(display_width(&owner) + display_width(&size));
        let name_budget = if e.target.is_some() {
            budget / 2
        } else {
            budget
        };
        let name = truncate_end(&e.display, name_budget, ellipsis());
        let mut info = format!("{owner}{name}{size}");
        if let Some(target) = &e.target {
            let arrow = " → ";
            let cells = budget.saturating_sub(display_width(&name) + display_width(arrow));
            info.push_str(arrow);
            info.push_str(&truncate_start(target, cells, ellipsis()));
        }
        info
    } else {
        p.error.clone().unwrap_or_default()
    };
    put(f, 0, y, w - rw, &info, theme.info);
    put(f, w - rw, y, rw, &format!("{tag}{profile}"), theme.info);
    let path = if p.vfs.is_local() {
        let path = s
            .home
            .as_ref()
            .and_then(|home| p.cwd.strip_prefix(home).ok())
            .map(|rest| std::path::Path::new("~").join(rest))
            .unwrap_or_else(|| p.cwd.clone());
        sanitize_display(&path.to_string_lossy())
    } else {
        sanitize_display(&p.label())
    };
    let prompt = format!(
        "{}$ ",
        truncate_start(&path, usize::from(w) * 2 / 5 - 2, ellipsis())
    );
    let x = display_width(&prompt) as u16;
    put(f, 0, y + 1, x, &prompt, theme.cmdline);
    if s.dialog.is_none() {
        input(f, x, y + 1, w - x, &s.cmdline, theme.cmdline);
    } else {
        put(f, x, y + 1, w - x, &s.cmdline.text, theme.cmdline)
    }
    let total = if w >= 80 + pw {
        put(f, w - pw, y + 2, pw, &profile, theme.hint_odd);
        w - pw
    } else {
        w
    };
    let mut x = 0;
    for (i, hint) in s.keymap.hints.iter().enumerate() {
        let width = total / 10 + u16::from((i as u16) < total % 10);
        put(
            f,
            x,
            y + 2,
            width,
            hint,
            if i % 2 == 0 {
                theme.hint_odd
            } else {
                theme.hint_even
            },
        );
        x += width
    }
}
