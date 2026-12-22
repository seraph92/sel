use super::{cmdline, put};
use crate::{app::AppState, app::Dialog, text::*};
use ratatui::Frame;
pub fn draw(f: &mut Frame, d: &Dialog, state: &AppState) {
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
    let first = d.first_visible(rows).min(list.len().saturating_sub(rows));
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
                &crate::localized!(
                    format,
                    " {title} [{}]  ↑↓ 선택  Enter 확인  Esc 닫기",
                    " {title} [{}]  ↑↓ select  Enter OK  Esc close",
                    map.name
                ),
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
            1 => cmdline::input(f, x + 1, at, w - 2, &d.query, state.theme.dialog),
            _ if i == h - 1 => put(
                f,
                x,
                at,
                w,
                &crate::localized!(format, " {}개 항목", " {} items", list.len()),
                state.theme.dialog_title,
            ),
            _ => {
                let idx = first + usize::from(i - 2);
                if let Some(a) = list.get(idx) {
                    let row = format!(
                        "{}{}{}",
                        pad_end(&format!(" {a:?}"), 16),
                        pad_end(a.label(), 20),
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
            let filled = (j.copied.saturating_mul(30) / j.bytes.max(1)).min(30) as usize;
            rows.push(format!(
                "[{}{}]",
                "#".repeat(filled),
                "-".repeat(30 - filled)
            ));
            rows.push(crate::i18n::pick("Esc 또는 Ctrl+C 취소", "Esc or Ctrl+C to cancel").into());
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
    let h = 12u16.min(r.height);
    let y = (r.height - h) / 2;
    let t = &state.theme;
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
            8 => (
                crate::i18n::pick(
                    " Enter  이번 실행에만 적용",
                    " Enter  Apply for this session",
                )
                .to_owned(),
                t.dialog,
            ),
            9 => (
                crate::i18n::pick(
                    " s      적용하고 설정 파일에 저장",
                    " s      Apply and save to config",
                )
                .to_owned(),
                t.dialog,
            ),
            10 => (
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
