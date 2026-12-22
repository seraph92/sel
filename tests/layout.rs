use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Terminal,
    backend::{Backend, TestBackend},
    layout::Position,
};
use sel::{
    app::*,
    event::AppEvent,
    exec::output_log::OutputLog,
    fs::{listing, perm::permissions},
    input::profile,
    text::display_width,
    ui,
};
use std::{os::unix::fs::symlink, time::Duration};

fn state(name: &str) -> AppState {
    AppState::new(
        ["/".into(), "/".into()],
        profile::load(Some(name.into())).unwrap(),
    )
}
fn key(s: &mut AppState, k: KeyCode) {
    update(
        s,
        AppEvent::Input(Event::Key(KeyEvent::new(k, KeyModifiers::NONE))),
    );
}
fn draw(s: &AppState, w: u16, h: u16) -> Terminal<TestBackend> {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t
}
fn row(t: &Terminal<TestBackend>, y: u16) -> String {
    let b = t.backend().buffer();
    let mut line = String::new();
    let mut x = 0;
    while x < b.area.width {
        let g = b[(x, y)].symbol();
        line.push_str(g);
        x += display_width(g).max(1) as u16
    }
    line
}
#[test]
fn info_and_status() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempfile::tempdir().unwrap();
    let mut s = state("classic");
    std::fs::write(d.path().join("한글"), "abc").unwrap();
    symlink("한글", d.path().join("링크")).unwrap();
    let p = &mut s.panels[0];
    p.set_source(listing::list(d.path(), Default::default(), false).unwrap());
    p.cursor = 1;
    let e = p.entry(1);
    let expected = format!(
        "{} {}:{} 링크 {} 바이트 → 한글",
        permissions(e.mode),
        e.uid,
        e.gid,
        e.size
    );
    let size = e.size + 3;
    assert!(row(&draw(&s, 120, 24), 21).starts_with(&expected));
    key(&mut s, KeyCode::Char('+'));
    key(&mut s, KeyCode::Enter);
    assert!(row(&draw(&s, 120, 24), 21).contains(&format!("2개 선택 ({size} 바이트")));
    update(
        &mut s,
        AppEvent::DirLoaded {
            panel: 0,
            r#gen: 0,
            result: Err("목록 오류".into()),
        },
    );
    s.now = Duration::from_millis(2999);
    update(&mut s, AppEvent::Tick);
    assert!(row(&draw(&s, 120, 24), 21).contains("목록 오류"));
    s.now = Duration::from_secs(3);
    update(&mut s, AppEvent::Tick);
    assert!(row(&draw(&s, 120, 24), 21).contains("2개 선택"));
}
#[test]
fn cursor_and_scroll() {
    let mut s = state("classic");
    s.home = None;
    for c in "한글👨‍👩‍👧e\u{301}".chars() {
        key(&mut s, KeyCode::Char(c))
    }
    for expected in [10, 9, 7, 5, 3] {
        let mut t = draw(&s, 60, 12);
        assert_eq!(
            t.backend_mut().get_cursor_position().unwrap(),
            Position::new(expected, 10)
        );
        if expected > 3 {
            key(&mut s, KeyCode::Backspace)
        }
    }
    for _ in 0..80 {
        key(&mut s, KeyCode::Char('한'))
    }
    let mut t = draw(&s, 60, 12);
    assert_eq!(t.backend_mut().get_cursor_position().unwrap().x, 59);
    key(&mut s, KeyCode::Home);
    key(&mut s, KeyCode::Delete);
    key(&mut s, KeyCode::Right);
    assert_eq!(s.cmdline.text, "한".repeat(79));
    assert_eq!(
        draw(&s, 60, 12)
            .backend_mut()
            .get_cursor_position()
            .unwrap()
            .x,
        5
    );
}
#[test]
fn resize_fuzz() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state("remote");
    let mut t = draw(&s, 80, 24);
    let mut seed = 719u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16) as u16
    };
    for (w, h) in (0..160)
        .map(|_| (60 + next() % 141, 12 + next() % 49))
        .chain([(59, 20), (80, 11), (60, 12), (200, 60)])
    {
        t.backend_mut().resize(w, h);
        update(&mut s, AppEvent::Input(Event::Resize(w, h)));
        t.draw(|f| ui::draw(f, &s)).unwrap();
        if w < 60 || h < 12 {
            assert!(row(&t, 0).starts_with("터미널이 너무 작습니다"));
            for y in 1..h {
                assert!(row(&t, y).trim().is_empty())
            }
        } else {
            assert_eq!(t.backend().buffer()[(w / 2, 1)].symbol(), "│");
            assert!(row(&t, h - 1).contains("^Y"));
        }
    }
}
#[test]
fn help_uses_profile() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    for (name, copy, swap) in [
        ("classic", "f5", "ctrl+u"),
        ("mac", "ctrl+y", "ctrl+w"),
        ("remote", "ctrl+y", ""),
    ] {
        let mut s = state(name);
        key(&mut s, KeyCode::Esc);
        key(&mut s, KeyCode::Char('1'));
        let t = draw(&s, 100, 44);
        let find = |a: &str| (0..44).map(|y| row(&t, y)).find(|r| r.contains(a)).unwrap();
        assert!(find("Copy").contains(copy));
        let line = find("SwapPanels");
        if swap.is_empty() {
            assert!(!line.contains("ctrl+"))
        } else {
            assert!(line.contains(swap))
        }
        assert!(find("도움말 [").contains(name));
    }
}
#[test]
fn localized_errors() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    for (code, expected) in [
        (libc::ENOENT, "없습니다"),
        (libc::EACCES, "권한"),
        (libc::EEXIST, "이미 존재"),
    ] {
        let msg = sel::error::describe(&std::io::Error::from_raw_os_error(code));
        assert!(msg.contains(expected) && !msg.contains("os error"))
    }
}
#[test]
fn streaming_tail() {
    let mut log = OutputLog::default();
    log.begin_command("검사");
    for (i, bytes) in "한글👨‍👩‍👧한e\u{301}abc"
        .repeat(50)
        .as_bytes()
        .chunks(37)
        .enumerate()
    {
        log.push_bytes(bytes);
        let w = if i < 25 { 17 } else { 23 };
        let lines = log.visual_lines(w);
        assert_eq!(log.window(w, 5), lines[lines.len().saturating_sub(5)..]);
    }
    log.push_bytes("\r교체".as_bytes());
    assert_eq!(log.window(20, 1), ["교체"]);
}
