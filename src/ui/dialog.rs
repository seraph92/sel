use super::{cmdline, put};
use crate::{app::AppState, app::Dialog, input::chord::Key, text::*};
use ratatui::Frame;

use crate::app::profile::ThemePicker;
pub enum DialogClick {
    ThemeRow(usize),
    Key(Key),
    MenuRow(usize),
}

/// 대화상자의 버튼/항목 클릭 좌표를 판정한다.
pub fn hit_test(state: &AppState, col: u16, row: u16) -> Option<DialogClick> {
    let d = state.dialog.as_ref()?;
    let screen_w = state.width as u16;
    let screen_h = (state.rows + 6) as u16;
    if screen_w < 60 || screen_h < 12 {
        return None;
    }
    let w = (screen_w - 4).min(60);
    let x = (screen_w - w) / 2;
    if col < x || col >= x + w {
        return None;
    }
    let rel_x = usize::from(col - x);

    if let Dialog::Places(d) = d {
        let rows = crate::app::Menu::page_rows(screen_h.into());
        let y = (screen_h - rows as u16 - 3) / 2;
        let i = usize::from(row.checked_sub(y + 2)?);
        let idx = d.menu.first_visible(rows) + i;
        return (i < rows && idx < d.matches().len()).then_some(DialogClick::MenuRow(idx));
    }
    // Help / Palette 메뉴 목록 클릭
    if matches!(d, Dialog::Help(_) | Dialog::Palette(_)) {
        let rows = crate::app::Menu::page_rows(screen_h.into());
        let h = rows as u16 + 3;
        let y = (screen_h - h) / 2;
        if row >= y + 2 && row < y + h - 1 {
            let menu = d.menu();
            let list = menu.actions();
            let first = menu
                .first_visible(rows)
                .min(list.len().saturating_sub(rows));
            let idx = first + usize::from(row - (y + 2));
            if idx < list.len() {
                return Some(DialogClick::MenuRow(idx));
            }
        }
        return None;
    }

    // Profile / Language 선택 대화상자 클릭
    if let Dialog::Profile(menu) = d {
        if let Some(picker) = &menu.themes {
            let rows = ThemePicker::rows(screen_h.into());
            let y = (screen_h - (rows + 5) as u16) / 2;
            let i = usize::from(row.checked_sub(y)?);
            if (1..=rows).contains(&i) {
                let idx = picker.first(rows) + i - 1;
                return (idx < picker.items.len()).then_some(DialogClick::ThemeRow(idx));
            }
            return if i == rows + 3 {
                Some(DialogClick::Key(Key::Enter))
            } else if i == rows + 4 {
                Some(DialogClick::Key(Key::Esc))
            } else {
                None
            };
        }
        if let Some(picker) = &menu.editors {
            let h = (picker.items.len() as u16 + 5).clamp(9, screen_h);
            let y = (screen_h - h) / 2;
            let i = usize::from(row.checked_sub(y)?);
            if i == h as usize - 2 {
                return Some(DialogClick::Key(Key::Enter));
            }
            if i == h as usize - 1 {
                return Some(DialogClick::Key(Key::Esc));
            }
            return None;
        }
        let h = 13u16.min(screen_h);
        let y = (screen_h - h) / 2;
        let i = row.checked_sub(y)?;
        if i >= h {
            return None;
        }
        if menu.language.is_some() {
            return match i {
                3 => Some(DialogClick::Key(Key::Char('1'))),
                4 => Some(DialogClick::Key(Key::Char('2'))),
                8 => Some(DialogClick::Key(Key::Enter)),
                9 => Some(DialogClick::Key(Key::Esc)),
                _ => None,
            };
        }
        return match i {
            1 => Some(DialogClick::Key(Key::Char('l'))),
            7 => Some(DialogClick::Key(Key::Char('t'))),
            8 => Some(DialogClick::Key(Key::Char('e'))),
            2..=6 => {
                let idx = usize::from(i - 2);
                if idx < menu.items.len() {
                    Some(DialogClick::Key(Key::Char((b'1' + idx as u8) as char)))
                } else {
                    None
                }
            }
            9 => Some(DialogClick::Key(Key::Enter)),
            10 => Some(DialogClick::Key(Key::Char('s'))),
            11 => Some(DialogClick::Key(Key::Esc)),
            _ => None,
        };
    }

    let (row_count, btn_kind) = match d {
        Dialog::Confirm {
            lines, decision, ..
        } => {
            let (yes_l, no_l) = if matches!(decision, crate::app::jobs::Decision::EditSave) {
                (
                    crate::i18n::pick("저장", "Save"),
                    crate::i18n::pick("버리기", "Discard"),
                )
            } else {
                (
                    crate::i18n::pick("예", "Yes"),
                    crate::i18n::pick("아니오", "No"),
                )
            };
            (
                lines.len() + 1,
                HitKind::TwoChoice(yes_l, no_l, Key::Char('y'), Key::Char('n')),
            )
        }
        Dialog::Input {
            action, sources, ..
        } => {
            let mut n = 1usize; // 입력줄
            if matches!(
                action,
                crate::action::Action::Copy | crate::action::Action::Move
            ) {
                n += 1 + sources.len().min(5);
            }
            n += 1; // Enter 확인  Esc 취소
            let ok = crate::i18n::pick("Enter 확인", "Enter OK");
            let cancel = crate::i18n::pick("Esc 취소", "Esc cancel");
            (n, HitKind::TwoChoice(ok, cancel, Key::Enter, Key::Esc))
        }
        Dialog::Progress => (
            4 + usize::from(state.transfers.transferable) + state.transfers.queue.len().min(4),
            HitKind::Single(Key::Esc),
        ),
        Dialog::Error { lines, waiting, .. } => {
            if *waiting {
                let labels = [
                    crate::i18n::pick("재시도", "Retry"),
                    crate::i18n::pick("건너뛰기", "Skip"),
                    crate::i18n::pick("모두 건너뛰기", "Skip all"),
                    crate::i18n::pick("중단", "Abort"),
                ];
                let line = buttons(&labels, 0);
                (lines.len() + 1, HitKind::WrappedButtons(vec![line], 4))
            } else {
                (lines.len() + 1, HitKind::Single(Key::Enter))
            }
        }
        Dialog::Conflict { lines, selected } => {
            let labels = [
                crate::i18n::pick("덮어쓰기", "Overwrite"),
                crate::i18n::pick("건너뛰기", "Skip"),
                crate::i18n::pick("이름변경", "Rename"),
                crate::i18n::pick("모두 덮어쓰기", "Overwrite all"),
                crate::i18n::pick("모두 건너뛰기", "Skip all"),
                crate::i18n::pick("취소", "Cancel"),
            ];
            let b = buttons(&labels, *selected);
            let wrapped = wrap(&b, (w - 2).into());
            let wlen = wrapped.len();
            (lines.len() + wlen, HitKind::WrappedButtons(wrapped, 6))
        }
        Dialog::AskPass(a) => {
            use crate::sftp::askpass::AskKind;
            let mut n = 0usize;
            for l in a.prompt.trim_end().split('\n') {
                n += wrap(&sanitize_display(l), (w - 2).into()).len();
            }
            n += 1;
            match a.kind {
                AskKind::Secret => {
                    n += 2;
                    let ok = crate::i18n::pick("Enter 확인", "Enter OK");
                    let cancel = crate::i18n::pick("Esc 취소(접속 중단)", "Esc cancel connection");
                    (n, HitKind::TwoChoice(ok, cancel, Key::Enter, Key::Esc))
                }
                AskKind::YesNo => {
                    n += 2;
                    let yes_l = crate::i18n::pick("예", "Yes");
                    let no_l = crate::i18n::pick("아니오", "No");
                    (
                        n,
                        HitKind::TwoChoiceRowAbove(yes_l, no_l, Key::Char('y'), Key::Char('n')),
                    )
                }
                AskKind::Info => {
                    n += 1;
                    let ok = crate::i18n::pick("Enter 계속", "Enter continue");
                    let cancel = crate::i18n::pick("Esc 취소(접속 중단)", "Esc cancel connection");
                    (n, HitKind::TwoChoice(ok, cancel, Key::Enter, Key::Esc))
                }
            }
        }
        _ => return None,
    };

    let h = (row_count as u16 + 1).min(screen_h - 1);
    let y = (screen_h - h) / 2;
    let last_y = y + h - 1;

    match btn_kind {
        HitKind::Single(key) => (row == last_y).then_some(DialogClick::Key(key)),
        HitKind::TwoChoice(left, right, left_key, right_key) => {
            if row != last_y {
                return None;
            }
            let left_end = display_width(left) + 2;
            let right_start = left_end + 1;
            let right_end = right_start + display_width(right) + 2;
            if rel_x <= left_end {
                Some(DialogClick::Key(left_key))
            } else if rel_x >= right_start && rel_x <= right_end {
                Some(DialogClick::Key(right_key))
            } else {
                None
            }
        }
        HitKind::TwoChoiceRowAbove(left, right, left_key, right_key) => {
            if row != last_y.saturating_sub(1) {
                return None;
            }
            let left_end = display_width(left) + 2;
            let right_start = left_end + 1;
            let right_end = right_start + display_width(right) + 2;
            if rel_x <= left_end {
                Some(DialogClick::Key(left_key))
            } else if rel_x >= right_start && rel_x <= right_end {
                Some(DialogClick::Key(right_key))
            } else {
                None
            }
        }
        HitKind::WrappedButtons(wrapped, count) => {
            let start_y = y + h - wrapped.len() as u16;
            if row < start_y || row >= y + h {
                return None;
            }
            let line = &wrapped[usize::from(row - start_y)];
            // 각 줄에서 `1`..`count` 숫자가 포함된 버튼 토큰의 표시 폭 범위를 계산한다.
            for n in 1..=count {
                let needle = n.to_string();
                let mut search = 0usize;
                while let Some(pos) = line[search..].find(&needle) {
                    let abs = search + pos;
                    let before = abs
                        .checked_sub(1)
                        .and_then(|_| line[..abs].chars().next_back());
                    if matches!(before, Some('[' | ' ') | None) {
                        let start_col = display_width(&line[..abs.saturating_sub(1)]);
                        // 다음 버튼 번호나 줄 끝까지를 이 버튼 범위로 본다.
                        let rest = &line[abs..];
                        let end_rel = rest
                            .find(']')
                            .map(|p| p + 1)
                            .or_else(|| rest.find("  "))
                            .unwrap_or(rest.len());
                        let end_col = display_width(&line[..abs + end_rel]);
                        if rel_x >= start_col && rel_x <= end_col {
                            return Some(DialogClick::Key(Key::Char((b'0' + n as u8) as char)));
                        }
                        break;
                    }
                    search = abs + 1;
                }
            }
            None
        }
    }
}

enum HitKind {
    Single(Key),
    TwoChoice(&'static str, &'static str, Key, Key),
    TwoChoiceRowAbove(&'static str, &'static str, Key, Key),
    WrappedButtons(Vec<String>, usize),
}
pub fn draw(f: &mut Frame, d: &Dialog, state: &AppState) {
    if let Dialog::Tool(tool) = d {
        return tool.draw(f, state);
    }
    if let Dialog::Places(d) = d {
        return places(f, d, state);
    }
    if let Dialog::Find(d) = d {
        return super::find::draw(f, d, &state.theme);
    }
    let map = &state.keymap;
    if let Dialog::History(menu) = d {
        return super::history::draw(f, menu, state);
    }
    if let Dialog::Connect(menu) = d {
        return super::connect::draw(f, menu, state);
    }
    if let Dialog::Profile(menu) = d {
        return profile(f, menu, state);
    }
    if !matches!(d, Dialog::Help(_) | Dialog::Palette(_)) {
        return job(f, d, state);
    }
    let help = matches!(d, Dialog::Help(_));
    let d = d.menu();
    let r = f.area();
    let w = (r.width - 4).min(60);
    let rows = crate::app::Menu::page_rows(r.height.into());
    let h = rows as u16 + 3;
    let x = (r.width - w) / 2;
    let y = (r.height - h) / 2;
    let title = if help {
        crate::i18n::pick("도움말", "Help")
    } else {
        crate::i18n::pick("팔레트", "Palette")
    };
    let list = d.actions();
    let active_group = if !help && d.hotkey_mode {
        d.hotkey_group.and_then(crate::action::PaletteGroup::find)
    } else {
        None
    };
    let show_groups = !help && d.hotkey_mode && active_group.is_none();
    let item_count = if show_groups {
        crate::action::PaletteGroup::ALL.len()
    } else {
        list.len()
    };
    let first = d.first_visible(rows).min(item_count.saturating_sub(rows));
    for i in 0..h {
        let at = y + i;
        for col in [x - 1, x + w - 1] {
            let cell = &mut f.buffer_mut()[(col, at)];
            if display_width(cell.symbol()) == 2 {
                cell.reset()
            }
        }
        put(f, x, at, w, "", state.theme.dialog);
        match i {
            0 => put(
                f,
                x,
                at,
                w,
                &if let Some(group) = active_group {
                    crate::localized!(
                        format,
                        " 팔레트 [m-{}-] {}  영문자 즉시 실행  Esc 뒤로",
                        " Palette [m-{}-] {}  Press a letter  Esc back",
                        group.key,
                        group.label()
                    )
                } else if show_groups {
                    crate::i18n::pick(
                        " 팔레트 [m-]  그룹 키 선택  Esc 취소",
                        " Palette [m-]  Choose a group key  Esc back",
                    )
                    .into()
                } else {
                    crate::localized!(
                        format,
                        " {title} [{}]  ↑↓ 선택  m+그룹+키 실행  Esc 닫기",
                        " {title} [{}]  ↑↓ select  m+group+key  Esc close",
                        map.name
                    )
                },
                state.theme.dialog_title,
            ),
            1 if help => put(
                f,
                x,
                at,
                w,
                crate::i18n::pick(
                    " Esc + 숫자는 classic 기능키와 같습니다",
                    " Esc + digit acts like a classic function key",
                ),
                state.theme.dialog,
            ),
            1 if show_groups => put(
                f,
                x,
                at,
                w,
                crate::i18n::pick(
                    " 아래 그룹의 영문자 키를 누르면 해당 메뉴가 열립니다",
                    " Press a group letter below to open its commands",
                ),
                state.theme.dialog,
            ),
            1 if active_group.is_some() => put(
                f,
                x,
                at,
                w,
                crate::i18n::pick(
                    " 괄호 안 영문자를 누르면 명령이 바로 실행됩니다",
                    " Press the letter in parentheses to run a command",
                ),
                state.theme.dialog,
            ),
            1 => cmdline::input(f, x + 1, at, w - 2, &d.query, state.theme.dialog),
            _ if i == h - 1 => put(
                f,
                x,
                at,
                w,
                &if show_groups {
                    crate::localized!(format, " {}개 그룹", " {} groups", item_count)
                } else {
                    crate::localized!(format, " {}개 항목", " {} items", item_count)
                },
                state.theme.dialog_title,
            ),
            _ if show_groups => {
                let idx = first + usize::from(i - 2);
                if let Some(g) = crate::action::PaletteGroup::ALL.get(idx) {
                    let row = format!(
                        " ({}) {}  ({}개)",
                        g.key,
                        pad_end(g.label(), 22),
                        g.items.len()
                    );
                    put(
                        f,
                        x,
                        at,
                        w,
                        &row,
                        if idx == d.selected {
                            state.theme.dialog_selected
                        } else {
                            state.theme.dialog
                        },
                    )
                }
            }
            _ => {
                let idx = first + usize::from(i - 2);
                if let Some(a) = list.get(idx) {
                    let badge = match active_group
                        .and_then(|g| g.items.iter().find(|(_, act)| *act == *a).map(|(k, _)| *k))
                    {
                        Some(k) => format!("({k}) "),
                        None => " ".into(),
                    };
                    let row = format!(
                        "{}{}{}",
                        pad_end(&format!("{badge}{a:?}"), 19),
                        pad_end(
                            if d.theme_query() {
                                crate::i18n::pick("설정 · 테마", "Settings · Theme")
                            } else {
                                a.label()
                            },
                            20
                        ),
                        map.labels(*a)
                    );
                    put(
                        f,
                        x,
                        at,
                        w,
                        &row,
                        if idx == d.selected {
                            state.theme.dialog_selected
                        } else {
                            state.theme.dialog
                        },
                    )
                }
            }
        }
    }
}
fn buttons(labels: &[&str], selected: usize) -> String {
    labels
        .iter()
        .enumerate()
        .map(|(i, s)| {
            if selected == i {
                format!("[{}{s}]", i + 1)
            } else {
                format!(" {}{s} ", i + 1)
            }
        })
        .collect()
}
fn job(f: &mut Frame, d: &Dialog, state: &AppState) {
    let r = f.area();
    let w = (r.width - 4).min(60);
    let x = (r.width - w) / 2;
    let mut rows = vec![];
    let mut input = None;
    let title = match d {
        Dialog::Confirm {
            lines,
            yes,
            decision,
        } => {
            rows.extend(lines.clone());
            let (y, n) = if matches!(decision, crate::app::jobs::Decision::EditSave) {
                (
                    crate::i18n::pick("저장", "Save"),
                    crate::i18n::pick("버리기", "Discard"),
                )
            } else {
                (
                    crate::i18n::pick("예", "Yes"),
                    crate::i18n::pick("아니오", "No"),
                )
            };
            rows.push(if *yes {
                format!("[{y}]   {n}")
            } else {
                format!(" {y}   [{n}]")
            });
            crate::i18n::pick("확인", "Confirm")
        }
        Dialog::Input {
            line,
            action,
            sources,
            ..
        } => {
            input = Some(line);
            rows.push(String::new());
            if matches!(
                action,
                crate::action::Action::Copy | crate::action::Action::Move
            ) {
                let warning = if state.panels[state.active].concealed_marks() > 0 {
                    crate::i18n::pick(" · 가려진 항목 포함", " · Includes hidden selections")
                } else {
                    ""
                };
                rows.push(crate::localized!(
                    format,
                    "{}개 항목{warning}",
                    "{} item(s){warning}",
                    sources.len()
                ));
                rows.extend(
                    sources
                        .iter()
                        .take(5)
                        .filter_map(|p| p.file_name())
                        .map(|name| name.to_string_lossy().into_owned()),
                );
            }
            rows.push(crate::i18n::pick("Enter 확인  Esc 취소", "Enter OK  Esc cancel").into());
            action.label()
        }
        Dialog::Progress => {
            let Some(j) = &state.job else { return };
            rows.push(j.current.display().to_string());
            rows.push(crate::localized!(
                format,
                "{}/{}개  {}/{} 바이트  {}초",
                "{}/{} items  {}/{} bytes  {}s",
                j.done,
                j.total,
                j.copied,
                j.bytes,
                state.now.saturating_sub(j.started).as_secs()
            ));
            if state.transfers.transferable {
                let secs = state.now.saturating_sub(j.started).as_secs().max(1);
                let speed = j.copied / secs;
                let eta = j
                    .bytes
                    .saturating_sub(j.copied)
                    .checked_div(speed)
                    .map(|v| format!("{v}s"))
                    .unwrap_or_else(|| "—".into());
                rows.push(format!("{speed} B/s · ETA {eta}"));
            }
            let filled = (j.copied.saturating_mul(30) / j.bytes.max(1)).min(30) as usize;
            rows.push(format!(
                "[{}{}]",
                "#".repeat(filled),
                "-".repeat(30 - filled)
            ));
            for (idx, (spec, vfs)) in state
                .transfers
                .queue
                .iter()
                .enumerate()
                .skip(state.transfers.selected.saturating_sub(3))
                .take(4)
            {
                if let Some(path) = &spec.dest {
                    let label = vfs.dst.label(path);
                    rows.push(format!(
                        "{}{} · {} → {label}",
                        if idx == state.transfers.selected {
                            ">"
                        } else {
                            " "
                        },
                        idx + 1,
                        spec.sources.len()
                    ));
                }
            }
            rows.push(if state.transfers.transferable {
                crate::localized!(
                    format,
                    "B 배경 P {} Esc 취소 ± 순서 Del 제외 · {}",
                    "B bg P {} Esc cancel +/- order Del drop · {}",
                    if state.transfers.paused {
                        crate::i18n::pick("재개", "resume")
                    } else {
                        crate::i18n::pick("정지", "pause")
                    },
                    state.transfers.queue.len()
                )
            } else {
                crate::i18n::pick("Esc 또는 Ctrl+C 취소", "Esc or Ctrl+C to cancel").into()
            });
            crate::i18n::pick("작업 중", "Working")
        }
        Dialog::Conflict { lines, selected } => {
            rows.extend(lines.clone());
            let labels = [
                crate::i18n::pick("덮어쓰기", "Overwrite"),
                crate::i18n::pick("건너뛰기", "Skip"),
                crate::i18n::pick("이름변경", "Rename"),
                crate::i18n::pick("모두 덮어쓰기", "Overwrite all"),
                crate::i18n::pick("모두 건너뛰기", "Skip all"),
                crate::i18n::pick("취소", "Cancel"),
            ];
            let b = buttons(&labels, *selected);
            rows.extend(wrap(&b, (w - 2).into()));
            crate::i18n::pick("충돌", "Conflict")
        }
        Dialog::Error {
            lines,
            selected,
            waiting,
        } => {
            rows.extend(lines.clone());
            rows.push(if *waiting {
                buttons(
                    &[
                        crate::i18n::pick("재시도", "Retry"),
                        crate::i18n::pick("건너뛰기", "Skip"),
                        crate::i18n::pick("모두 건너뛰기", "Skip all"),
                        crate::i18n::pick("중단", "Abort"),
                    ],
                    *selected,
                )
            } else {
                crate::i18n::pick("[확인]", "[OK]").into()
            });
            crate::i18n::pick("오류", "Error")
        }
        Dialog::AskPass(a) => {
            use crate::sftp::askpass::AskKind;
            for l in a.prompt.trim_end().split('\n') {
                rows.extend(wrap(&sanitize_display(l), (w - 2).into()));
            }
            rows.push(String::new());
            match a.kind {
                AskKind::Secret => {
                    rows.push(format!("> {}", "●".repeat(a.chars)));
                    rows.push(
                        crate::i18n::pick(
                            "Enter 확인  Esc 취소(접속 중단)",
                            "Enter OK  Esc cancel connection",
                        )
                        .into(),
                    );
                }
                AskKind::YesNo => {
                    rows.push(if a.yes {
                        crate::i18n::pick("[예]   아니오", "[Yes]   No").into()
                    } else {
                        crate::i18n::pick(" 예   [아니오]", " Yes   [No]").into()
                    });
                    rows.push(
                        crate::i18n::pick(
                            "y 예  n 아니오  Enter 선택  Esc 아니오",
                            "y yes  n no  Enter select  Esc no",
                        )
                        .into(),
                    );
                }
                AskKind::Info => rows.push(
                    crate::i18n::pick(
                        "Enter 계속  Esc 취소(접속 중단)",
                        "Enter continue  Esc cancel connection",
                    )
                    .into(),
                ),
            }
            crate::i18n::pick("원격 인증", "Remote authentication")
        }
        _ => return,
    };
    let h = (rows.len() as u16 + 1).min(r.height - 1);
    let y = (r.height - h) / 2;
    for i in 0..h {
        for col in [x - 1, x + w - 1] {
            let cell = &mut f.buffer_mut()[(col, y + i)];
            if display_width(cell.symbol()) == 2 {
                cell.reset()
            }
        }
        if i == 0 {
            put(
                f,
                x,
                y,
                w,
                title,
                if matches!(d, Dialog::Error { .. }) {
                    state.theme.error
                } else {
                    state.theme.dialog_title
                },
            );
            continue;
        }
        let line = sanitize_display(&rows[usize::from(i - 1)]);
        put(
            f,
            x,
            y + i,
            w,
            &truncate_start(&line, w.into(), ellipsis()),
            state.theme.dialog,
        )
    }
    if let Some(line) = input {
        cmdline::input(f, x + 1, y + 1, w - 2, line, state.theme.dialog)
    }
}
fn profile(f: &mut Frame, menu: &crate::app::ProfileMenu, state: &AppState) {
    let r = f.area();
    let w = (r.width - 4).min(60);
    let x = (r.width - w) / 2;
    let h = if menu.themes.is_some() {
        r.height.clamp(12, 18)
    } else if let Some(picker) = &menu.editors {
        (picker.items.len() as u16 + 5).clamp(9, r.height)
    } else {
        13u16.min(r.height)
    };
    let y = (r.height - h) / 2;
    let t = state.active_theme();
    let inner = usize::from(w).saturating_sub(2);
    for i in 0..h {
        let at = y + i;
        for col in [x - 1, x + w - 1] {
            let cell = &mut f.buffer_mut()[(col, at)];
            if display_width(cell.symbol()) == 2 {
                cell.reset()
            }
        }
        use crate::i18n::{Language, current, pick};
        if let Some(picker) = &menu.themes {
            theme_row(f, state, picker, (x, at, w), usize::from(i));
            continue;
        }
        if let Some(picker) = &menu.editors {
            let cur = state.config.editor.as_deref();
            let (line, style) = match usize::from(i) {
                0 => (
                    pick(" 설정 · 편집기 선택", " Settings · Editor").into(),
                    t.dialog_title,
                ),
                n if n == usize::from(h) - 2 => (
                    pick(" Enter / s  저장", " Enter / s  Save").into(),
                    t.dialog,
                ),
                n if n == usize::from(h) - 1 => (
                    pick(" Esc        뒤로", " Esc        Back").into(),
                    t.dialog,
                ),
                n => {
                    let idx = n - 1;
                    match picker.items.get(idx) {
                        Some(ed) => {
                            let mark = if cur == Some(ed.as_str()) { "●" } else { " " };
                            (
                                format!(" {mark} {ed}"),
                                if idx == picker.selected {
                                    t.dialog_selected
                                } else {
                                    t.dialog
                                },
                            )
                        }
                        None => (String::new(), t.dialog),
                    }
                }
            };
            put(f, x, at, w, &line, style);
            continue;
        }
        if let Some(selected) = menu.language {
            let (line, style) = match i {
                0 => (" Settings / 설정    Language / 언어".into(), t.dialog_title),
                3 | 4 => {
                    let (lang, label) = if i == 3 {
                        (Language::English, "1  English")
                    } else {
                        (Language::Korean, "2  한국어")
                    };
                    let mark = if lang == current() { "●" } else { " " };
                    (
                        format!(" {mark} {label}"),
                        if selected == lang {
                            t.dialog_selected
                        } else {
                            t.dialog
                        },
                    )
                }
                7 => (" ↑↓  Select / 선택".into(), t.dialog),
                8 => (" Enter  Save / 저장".into(), t.dialog),
                9 => (" Esc    Back / 뒤로".into(), t.dialog),
                _ => (String::new(), t.dialog),
            };
            put(f, x, at, w, &line, style);
            continue;
        }
        let (text, style) = match usize::from(i) {
            1 => (
                format!(" L      Language / 언어   [{}]", pick("한국어", "English")),
                t.dialog,
            ),
            0 => (
                crate::i18n::pick(" 설정 · 키 프로파일 변경", " Settings · Keyboard profile")
                    .to_owned(),
                t.dialog_title,
            ),
            n @ 2..=6 => {
                let idx = n - 2;
                match menu.items.get(idx) {
                    Some((name, desc)) => {
                        let mark = if *name == menu.current { "●" } else { " " };
                        let desc = if crate::i18n::english() {
                            match name.as_str() {
                                "classic" => "NC/MC compatible",
                                "remote" => "Remote development terminal",
                                "mac" => "Mac without function keys",
                                "remote-mac" => "macOS client + Antigravity Remote",
                                "remote-win" => "Windows client + Antigravity Remote",
                                _ => desc,
                            }
                        } else {
                            desc
                        };
                        let line = format!(" {mark} {}  {}", pad_end(name, 11), desc);
                        (
                            truncate_end(&line, inner, ellipsis()),
                            if idx == menu.selected {
                                t.dialog_selected
                            } else {
                                t.dialog
                            },
                        )
                    }
                    None => (String::new(), t.dialog),
                }
            }
            7 => (
                format!(
                    " T      {}   [{}]",
                    pick("테마", "Theme"),
                    sanitize_display(&state.theme_name)
                ),
                t.dialog,
            ),
            8 => {
                let ed = state
                    .config
                    .editor
                    .as_deref()
                    .map(|s| s.to_owned())
                    .or_else(|| std::env::var("VISUAL").ok())
                    .or_else(|| std::env::var("EDITOR").ok())
                    .unwrap_or_else(|| if cfg!(windows) { "notepad.exe" } else { "vi" }.into());
                (
                    format!(
                        " E      {}   [{}]",
                        pick("편집기", "Editor"),
                        sanitize_display(&ed)
                    ),
                    t.dialog,
                )
            }
            9 => (
                crate::i18n::pick(
                    " Enter  이번 실행에만 적용",
                    " Enter  Apply for this session",
                )
                .to_owned(),
                t.dialog,
            ),
            10 => (
                crate::i18n::pick(
                    " s      적용하고 설정 파일에 저장",
                    " s      Apply and save to config",
                )
                .to_owned(),
                t.dialog,
            ),
            11 => (
                crate::i18n::pick(
                    " Esc    취소   ↑↓/1~5 선택",
                    " Esc    Cancel   ↑↓/1–5 select",
                )
                .to_owned(),
                t.dialog,
            ),
            _ => (String::new(), t.dialog),
        };
        put(f, x, at, w, &text, style);
    }
}

fn theme_row(
    f: &mut Frame,
    state: &AppState,
    picker: &ThemePicker,
    (x, y, w): (u16, u16, u16),
    row: usize,
) {
    use crate::i18n::pick;
    let t = state.active_theme();
    let rows = ThemePicker::rows(f.area().height.into());
    if row == 0 {
        let title = format!(
            " {}    {}/{}",
            pick("설정 · 테마", "Settings · Theme"),
            picker.selected + 1,
            picker.items.len()
        );
        put(f, x, y, w, &title, t.dialog_title);
    } else if row <= rows {
        let index = picker.first(rows) + row - 1;
        let Some((name, theme)) = picker.items.get(index) else {
            put(f, x, y, w, "", t.dialog);
            return;
        };
        let mark = if *name == state.theme_name { "*" } else { " " };
        let arrow = if index == picker.selected { ">" } else { " " };
        let style = if index == picker.selected {
            t.dialog_selected
        } else {
            t.dialog
        };
        let label = format!(" {arrow} {mark}  {}", sanitize_display(name));
        put(
            f,
            x,
            y,
            w,
            &truncate_end(&label, usize::from(w - 18), ellipsis()),
            style,
        );
        if !picker.disabled && theme.color {
            let colors = [
                theme.panel.bg,
                theme.panel.fg,
                theme.cursor_active.bg,
                theme.link.fg,
                theme.exec.fg,
                theme.mark.fg,
                theme.broken.fg,
            ];
            for (i, color) in colors.into_iter().enumerate() {
                if let Some(c) = color {
                    put(
                        f,
                        x + w - 16 + i as u16 * 2,
                        y,
                        2,
                        "",
                        ratatui::style::Style::new().bg(c),
                    )
                }
            }
        }
    } else {
        let line = match row - rows {
            1 if picker.disabled => pick(
                " NO_COLOR / TERM=dumb · 색상 미리보기 꺼짐",
                " NO_COLOR / TERM=dumb · Color preview disabled",
            ),
            1 if state.theme_forced => pick(
                " 재시작 시 --theme 또는 SEL_THEME 우선",
                " --theme or SEL_THEME takes precedence on restart",
            ),
            1 => pick(
                " * 현재 테마    ↑↓ 미리보기    PgUp/PgDn 이동",
                " * Current    ↑↓ Preview    PgUp/PgDn Page",
            ),
            2 => pick(" Home 처음    End 마지막", " Home First    End Last"),
            3 => pick(" Enter  적용하고 저장", " Enter  Apply and save"),
            _ => pick(" Esc    취소하고 돌아가기", " Esc    Cancel and go back"),
        };
        put(f, x, y, w, line, t.dialog)
    }
}

fn places(f: &mut Frame, d: &crate::app::places::Places, s: &AppState) {
    let r = f.area();
    let w = (r.width - 4).min(60);
    let rows = crate::app::Menu::page_rows(r.height.into());
    let x = (r.width - w) / 2;
    let y = (r.height - rows as u16 - 3) / 2;
    let t = &s.theme;
    let m = &d.menu;
    let indices = d.matches();
    let first = m.first_visible(rows);
    for i in 0..rows + 3 {
        let at = y + i as u16;
        for col in [x - 1, x + w - 1] {
            let cell = &mut f.buffer_mut()[(col, at)];
            if display_width(cell.symbol()) == 2 {
                cell.reset()
            }
        }
        put(f, x, at, w, "", t.dialog);
        match i {
            0 => put(f, x, at, w, d.action.label(), t.dialog_title),
            1 => cmdline::input(f, x + 1, at, w - 2, &m.query, t.dialog),
            _ if i == rows + 2 => put(f, x, at, w, d.hint(), t.dialog_title),
            _ => {
                let idx = first + i - 2;
                if let Some(&j) = indices.get(idx) {
                    let path = sanitize_display(&d.items[j].to_string_lossy());
                    put(
                        f,
                        x,
                        at,
                        w,
                        &truncate_start(&path, w.into(), ellipsis()),
                        if idx == m.selected {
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
