//! 서브셸 화면 오버레이(ShellPeek)의 앱 상태·키·화면 시험(터미널 없이).
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    action::Action,
    app::{AppState, Effect, PEEK_NO_SHELL, update},
    event::AppEvent,
    input::profile,
    ui,
    vt::Screen,
};
use std::path::PathBuf;

fn state() -> AppState {
    AppState::new(
        [PathBuf::from("/"), PathBuf::from("/")],
        profile::load(Some("classic".into())).unwrap(),
    )
}
fn key(code: KeyCode, mods: M) -> AppEvent {
    AppEvent::Input(Event::Key(KeyEvent::new(code, mods)))
}
fn show(s: &AppState, w: u16, h: u16) -> Vec<String> {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t.backend()
        .buffer()
        .content
        .chunks(usize::from(w))
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect()
}
/// 2칸 문자 뒤 칸이 공백으로 나오므로 공백을 무시하고 비교한다.
fn has(rows: &[String], needle: &str) -> bool {
    let squash = |s: &str| s.split_whitespace().collect::<String>();
    rows.iter().any(|r| squash(r).contains(&squash(needle)))
}
fn open(s: &mut AppState, screen: &Screen) {
    update(
        s,
        AppEvent::ShellScreen {
            snapshot: Some(Box::new(screen.snapshot())),
            open: true,
        },
    );
}

#[test]
fn shell_peek_is_an_action_with_label_and_ctrl_backslash_default() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    assert_eq!(Action::ShellPeek.name(), "shell_peek");
    assert_eq!(Action::named("shell_peek"), Some(Action::ShellPeek));
    assert_eq!(Action::ShellPeek.label(), "서브셸 화면 보기");
    for name in ["classic", "mac", "remote"] {
        let map = profile::load(Some(name.into())).unwrap();
        assert_eq!(map.labels(Action::ShellPeek), "ctrl+\\", "{name}");
    }
}

#[test]
fn palette_runs_shell_peek_effect() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    update(&mut s, key(KeyCode::F(9), M::NONE));
    for c in "화면 보기".chars() {
        update(&mut s, key(KeyCode::Char(c), M::NONE));
    }
    assert_eq!(s.dialog.as_ref().unwrap().actions(), [Action::ShellPeek]);
    let effects = update(&mut s, key(KeyCode::Enter, M::NONE));
    assert!(matches!(effects.as_slice(), [Effect::ShellPeek]));
}

#[test]
fn without_a_shell_a_message_is_shown_and_no_overlay_opens() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    update(
        &mut s,
        AppEvent::ShellScreen {
            snapshot: None,
            open: true,
        },
    );
    assert!(s.peek.is_none());
    assert_eq!(s.status.as_ref().unwrap().0, PEEK_NO_SHELL);
    assert!(PEEK_NO_SHELL.contains("Ctrl+]"));
}

#[test]
fn overlay_shows_screen_text_and_any_key_closes_without_touching_panels() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    update(&mut s, AppEvent::Input(Event::Resize(100, 30)));
    let (cursor, active) = (s.panels[0].cursor, s.active);
    let mut sc = Screen::new(100, 30);
    sc.feed("$ echo hello\r\nhello\r\n\x1b[1;31m빨강\x1b[0m".as_bytes());
    open(&mut s, &sc);
    let rows = show(&s, 100, 30);
    assert!(has(&rows, "서브셸 화면 (읽기 전용"));
    assert!(has(&rows, "$ echo hello"));
    assert!(has(&rows, "hello"));
    assert!(has(&rows, "빨강"));
    // 아무 키(문자 키 포함)나 닫고 그 키는 소비된다.
    let effects = update(&mut s, key(KeyCode::Char('q'), M::NONE));
    assert!(effects.is_empty());
    assert!(s.peek.is_none());
    assert!(!s.should_quit);
    assert_eq!((s.panels[0].cursor, s.active), (cursor, active));
    assert!(!has(&show(&s, 100, 30), "$ echo hello"));
}

#[test]
fn ctrl_bracket_closes_and_switches_to_the_subshell() {
    for code in [KeyCode::Char(']'), KeyCode::Char('5')] {
        let mut s = state();
        open(&mut s, &Screen::new(80, 24));
        let effects = update(&mut s, key(code, M::CONTROL));
        assert!(s.peek.is_none());
        assert!(matches!(effects.as_slice(), [Effect::Subshell]), "{code:?}");
    }
    let mut s = state();
    open(&mut s, &Screen::new(80, 24));
    assert!(update(&mut s, key(KeyCode::Esc, M::NONE)).is_empty());
    assert!(s.peek.is_none());
}

#[test]
fn refresh_updates_only_while_open_and_closes_when_the_shell_is_gone() {
    let mut s = state();
    let mut sc = Screen::new(80, 24);
    // 닫힌 상태의 주기 갱신은 열지 않는다.
    update(
        &mut s,
        AppEvent::ShellScreen {
            snapshot: Some(Box::new(sc.snapshot())),
            open: false,
        },
    );
    assert!(s.peek.is_none());
    sc.feed(b"first");
    open(&mut s, &sc);
    s.dirty = false;
    // 같은 내용이면 다시 그리지 않는다.
    update(
        &mut s,
        AppEvent::ShellScreen {
            snapshot: Some(Box::new(sc.snapshot())),
            open: false,
        },
    );
    assert!(!s.dirty);
    sc.feed(b" second");
    update(
        &mut s,
        AppEvent::ShellScreen {
            snapshot: Some(Box::new(sc.snapshot())),
            open: false,
        },
    );
    assert!(s.dirty);
    assert_eq!(s.peek.as_ref().unwrap().row_text(0), "first second");
    update(
        &mut s,
        AppEvent::ShellScreen {
            snapshot: None,
            open: false,
        },
    );
    assert!(s.peek.is_none());
}

#[test]
fn oversized_grid_is_clipped_keeping_the_bottom_rows_and_left_columns() {
    let mut s = state();
    update(&mut s, AppEvent::Input(Event::Resize(60, 12)));
    let mut sc = Screen::new(200, 50);
    for i in 0..50 {
        sc.feed(format!("row{i:02} {}\r\n", "x".repeat(150)).as_bytes());
    }
    sc.feed(b"LAST");
    open(&mut s, &sc);
    let rows = show(&s, 60, 12);
    assert!(has(&rows, "LAST"));
    assert!(!has(&rows, "row00"));
    // 왼쪽 위 기준이므로 줄 앞부분이 보인다.
    assert!(has(&rows, "row4"));
    // 폭을 넘는 문자열도 패닉 없이 잘린다.
    for r in &rows {
        assert_eq!(r.chars().count().min(60), r.chars().count());
    }
}

#[test]
fn wide_chars_cut_at_the_right_edge_do_not_panic() {
    let mut s = state();
    update(&mut s, AppEvent::Input(Event::Resize(60, 12)));
    let mut sc = Screen::new(80, 10);
    sc.feed("가".repeat(40).as_bytes());
    open(&mut s, &sc);
    for w in [60, 61, 62, 80, 120] {
        let _ = show(&s, w, 12);
    }
    // 아주 작은 화면 크기에서도 패닉하지 않는다.
    for (w, h) in [(60, 12), (59, 11), (3, 3), (1, 1)] {
        let _ = show(&s, w, h);
    }
}

#[test]
fn overlay_refresh_event_time_is_small() {
    let mut s = state();
    update(&mut s, AppEvent::Input(Event::Resize(200, 50)));
    let mut sc = Screen::new(200, 50);
    for i in 0..60 {
        sc.feed(
            format!(
                "\x1b[3{}m줄 {i} {}\x1b[0m\r\n",
                i % 8,
                "lorem ipsum ".repeat(12)
            )
            .as_bytes(),
        );
    }
    let mut worst = std::time::Duration::ZERO;
    let mut term = Terminal::new(TestBackend::new(200, 50)).unwrap();
    for n in 0..200 {
        sc.feed(format!("tick {n}\r\n").as_bytes());
        let start = std::time::Instant::now();
        update(
            &mut s,
            AppEvent::ShellScreen {
                snapshot: Some(Box::new(sc.snapshot())),
                open: n == 0,
            },
        );
        term.draw(|f| ui::draw(f, &s)).unwrap();
        worst = worst.max(start.elapsed());
    }
    println!("오버레이 갱신(스냅샷+갱신+그리기) 최대 {worst:?}");
    if !cfg!(debug_assertions) {
        assert!(worst < std::time::Duration::from_millis(20), "{worst:?}");
    }
}

/// 터미널은 Ctrl+\\(0x1C)를 ctrl+4 로 보고한다. 같은 키로 정규화되고 문자열로도 지정할 수 있다.
#[test]
fn ctrl_backslash_is_normalized_parsed_and_reaches_the_overlay_action() {
    use sel::input::chord::KeyChord;
    let typed: KeyChord = "ctrl+\\".parse().unwrap();
    let alias: KeyChord = "ctrl+4".parse().unwrap();
    assert_eq!(typed, alias);
    assert_eq!(typed.to_string(), "ctrl+\\");
    // 서브셸 키(ctrl+])와 섞이지 않는다.
    assert_ne!(typed, "ctrl+]".parse::<KeyChord>().unwrap());
    let mut s = state();
    // 실제 입력 경로: crossterm 이 보고하는 ctrl+4 가 ShellPeek 효과로 이어진다.
    let effects = update(&mut s, key(KeyCode::Char('4'), M::CONTROL));
    assert!(matches!(effects.as_slice(), [Effect::ShellPeek]));
}
