use crate::{
    input::{
        chord::KeyChord,
        keymap::{Input, Keymap},
        profile,
    },
    text::*,
    ui::{put, theme::Theme},
};
use crossterm::event::*;
use ratatui::{Terminal, backend::Backend};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
pub fn run<B: Backend<Error = std::io::Error>>(
    terminal: &mut Terminal<B>,
    mut map: Keymap,
    theme: &Theme,
) -> anyhow::Result<()> {
    let mut vars = profile::environment();
    vars.retain(|(k, _)| {
        k.starts_with("TERM") || k.contains("ANTIGRAVITY") || k.contains("VSCODE")
    });
    for k in ["TERM", "TERM_PROGRAM"] {
        if !vars.iter().any(|(name, _)| name == k) {
            vars.push((k.into(), crate::i18n::pick("미설정", "Unset").into()))
        }
    }
    vars.sort_by_key(|(k, _)| (k != "TERM" && k != "TERM_PROGRAM", k.clone()));
    let env = vars
        .iter()
        .map(|(k, v)| {
            let sensitive = ["TOKEN", "SECRET", "PASSWORD", "PRIVATE_KEY", "API_KEY"]
                .iter()
                .any(|word| k.to_uppercase().contains(word));
            let value = if sensitive {
                crate::i18n::pick("[숨김]", "[hidden]")
            } else {
                v
            };
            sanitize_display(&format!("{k}={value}"))
        })
        .collect::<Vec<_>>()
        .join("  ");
    let mut lines = VecDeque::<String>::new();
    let start = Instant::now();
    let mut last = start;
    let mut previous = None;
    let mut hint = false;
    let mut dirty = true;
    loop {
        if map.expire(start.elapsed()) {
            lines.push_back(crate::i18n::pick("Esc | esc | 취소", "Esc | esc | Cancel").into());
            dirty = true
        }
        if !hint && last.elapsed() >= Duration::from_secs(3) {
            hint = true;
            dirty = true
        }
        if dirty {
            terminal.draw(|f| {
                let r = f.area();
                let w = r.width;
                let h = r.height;
                if h < 4 || w == 0 {
                    return;
                }
                put(
                    f,
                    0,
                    0,
                    w,
                    crate::i18n::pick(
                        "원시 이벤트 | KeyChord | Action",
                        "Raw event | KeyChord | Action",
                    ),
                    theme.dialog_title,
                );
                let env_rows = wrap(&env, usize::from(w));
                let n = env_rows.len().min(usize::from(h / 2));
                let count = usize::from(h) - 2 - n;
                for (i, line) in lines
                    .iter()
                    .skip(lines.len().saturating_sub(count))
                    .enumerate()
                {
                    put(f, 0, i as u16 + 1, w, line, theme.panel)
                }
                for (i, row) in env_rows.iter().take(n).enumerate() {
                    put(f, 0, (count + i + 1) as u16, w, row, theme.dialog)
                }
                put(
                    f,
                    0,
                    h - 1,
                    w,
                    &format!(
                        "[{}] {} {}",
                        map.name,
                        if map.pending() { "Esc-" } else { "" },
                        if hint {
                            crate::i18n::pick(
                                "종료하려면 Ctrl+C 두 번 또는 Esc 두 번",
                                "Press Ctrl+C twice or Esc twice to quit",
                            )
                        } else {
                            crate::i18n::pick("진단할 키를 누르세요", "Press a key to test")
                        }
                    ),
                    theme.dialog_title,
                )
            })?;
            dirty = false
        }
        if !poll(Duration::from_millis(50))? {
            continue;
        }
        dirty = true;
        let Event::Key(k) = read()? else { continue };
        if k.kind == KeyEventKind::Release {
            continue;
        }
        last = Instant::now();
        hint = false;
        let chord = KeyChord::normalize(k);
        let name = chord
            .map(|c| c.to_string())
            .unwrap_or_else(|| crate::i18n::pick("미지원", "Unsupported").into());
        if matches!(name.as_str(), "ctrl+c" | "esc") && previous.as_ref() == Some(&name) {
            break;
        }
        let actions = chord
            .map(|c| map.feed(c, start.elapsed(), true))
            .unwrap_or_default()
            .into_iter()
            .map(|input| match input {
                Input::Action(a) => format!("{a:?}"),
                Input::PaletteHotkeys => "Palette [m-]".into(),
                Input::Text(_) => crate::i18n::pick("문자 입력", "Insert character").into(),
                Input::Backspace => crate::i18n::pick("문자 삭제", "Delete character").into(),
                Input::Escape => crate::i18n::pick("취소", "Cancel").into(),
                Input::Unmapped => crate::i18n::pick("없음", "None").into(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let raw = format!("{:?} {:?} {:?}", k.code, k.modifiers, k.kind);
        let shown = match name.as_str() {
            "ctrl+]" => "ctrl+] (ctrl+5)",
            "ctrl+\\" => "ctrl+\\ (ctrl+4)",
            other => other,
        };
        let suffix = format!(" | {shown} | {actions}");
        let budget = usize::from(terminal.size()?.width).saturating_sub(display_width(&suffix));
        lines.push_back(truncate_end(&raw, budget, ellipsis()) + &suffix);
        previous = Some(name);
        while lines.len() > 1000 {
            lines.pop_front();
        }
    }
    Ok(())
}
