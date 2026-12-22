//! C1: 서브셸 순수 로직·키·설정·앱 상태 시험(터미널 없이). 실제 화면 중계는 tests/pty_subshell.py 가 검증한다.
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use sel::{
    action::Action,
    app::{AppState, Dialog, Effect, update},
    config::{self, Settings, SubshellConfig},
    event::AppEvent,
    input::{
        chord::{Key, KeyChord},
        keymap::Input,
        profile,
    },
    subshell::{
        NESTED_MESSAGE, RingBuf, bytes_to_events, cd_command, exit_message, is_nested, pick_shell,
        scan_switch,
    },
};
use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::tempdir;

fn state(profile_name: &str) -> AppState {
    AppState::new(
        [PathBuf::from("/"), PathBuf::from("/")],
        profile::load(Some(profile_name.into())).unwrap(),
    )
}
fn key_event(code: KeyCode, mods: M) -> AppEvent {
    AppEvent::Input(Event::Key(KeyEvent::new(code, mods)))
}

// ---- 링 버퍼 ----
#[test]
fn ring_buffer_keeps_the_newest_bytes_within_the_limit() {
    let mut r = RingBuf::new(8);
    r.push(b"abcd");
    r.push(b"efgh");
    assert_eq!(r.len(), 8);
    assert_eq!(r.dropped(), 0);
    r.push(b"ij");
    assert_eq!(r.len(), 8);
    assert_eq!(r.dropped(), 2);
    assert_eq!(r.take(), b"cdefghij");
    assert!(r.is_empty());
    // 한도보다 큰 조각은 끝부분만 남는다.
    r.push(b"0123456789ABCDEF");
    assert_eq!(r.take(), b"89ABCDEF");
    assert_eq!(r.dropped(), 2 + 8);
    // 가득 찬 상태에서 큰 조각
    r.push(b"xxxxxxxx");
    r.push(b"0123456789");
    assert_eq!(r.take(), b"23456789");
}
#[test]
fn ring_buffer_limit_matches_buffer_kib() {
    let mut r = RingBuf::new(64 * 1024);
    for _ in 0..200 {
        r.push(&[b'x'; 1000])
    }
    assert_eq!(r.len(), 64 * 1024);
}

// ---- 0x1D 스캔 ----
#[test]
fn switch_byte_scan_handles_every_position() {
    assert_eq!(scan_switch(b""), None);
    assert_eq!(scan_switch(b"abc"), None);
    assert_eq!(scan_switch(b"\x1d"), Some(0));
    assert_eq!(scan_switch(b"\x1dabc"), Some(0));
    assert_eq!(scan_switch(b"ab\x1dcd"), Some(2));
    assert_eq!(scan_switch(b"abc\x1d"), Some(3));
    // 연속이면 첫 번째가 전환 키다. 나머지는 패널 입력으로 되돌아간다.
    assert_eq!(scan_switch(b"a\x1d\x1db"), Some(1));
    // 다른 제어 문자는 전환 키가 아니다.
    assert_eq!(scan_switch(b"\x03\x1a\x1c\x1e\x1f"), None);
}

// ---- cd 주입 ----
#[test]
fn cd_command_quotes_and_rejects_control_characters() {
    let cmd = |p: &str| cd_command(Path::new(p)).map(|b| String::from_utf8(b).unwrap());
    assert_eq!(cmd("/tmp/a"), Some("\x15 cd -- '/tmp/a'\n".into()));
    assert_eq!(cmd("/tmp/a b"), Some("\x15 cd -- '/tmp/a b'\n".into()));
    assert_eq!(
        cmd("/tmp/it's"),
        Some("\x15 cd -- '/tmp/it'\\''s'\n".into())
    );
    assert_eq!(
        cmd("/tmp/''"),
        Some("\x15 cd -- '/tmp/'\\'''\\'''\n".into())
    );
    assert_eq!(
        cmd("/tmp/한글 폴더"),
        Some("\x15 cd -- '/tmp/한글 폴더'\n".into())
    );
    assert_eq!(
        cmd("/tmp/$HOME `x` \"q\" \\"),
        Some("\x15 cd -- '/tmp/$HOME `x` \"q\" \\'\n".into())
    );
    assert_eq!(cmd("/tmp/a\nb"), None);
    assert_eq!(cmd("/tmp/a\rb"), None);
    assert_eq!(cmd("/tmp/a\0b"), None);
    assert_eq!(cmd("/tmp/a\x03b"), None);
    assert_eq!(cmd("/tmp/a\x1bb"), None);
    assert_eq!(cmd("/tmp/a\x7fb"), None);
    // UTF-8 이 아닌 이름도 바이트 그대로 따옴표 안에 들어간다.
    let raw = Path::new(OsStr::from_bytes(b"/tmp/\xb0\xa1"));
    assert_eq!(cd_command(raw).unwrap(), b"\x15 cd -- '/tmp/\xb0\xa1'\n");
}

#[test]
fn a_quoted_cd_runs_in_a_real_shell_for_hostile_names() {
    // 실제 셸이 따옴표 해석 결과를 정확히 받는지 확인한다(주입 방지).
    let d = tempdir().unwrap();
    let dir = d.path().join("it's $(touch pwned) `x` 한글 ;&|");
    std::fs::create_dir(&dir).unwrap();
    let cmd = cd_command(&dir).unwrap();
    let line = String::from_utf8(cmd).unwrap();
    let script = format!("{}\npwd -P\n", line.trim_start_matches('\x15'));
    let out = std::process::Command::new("/bin/sh")
        .current_dir(d.path())
        .arg("-c")
        .arg(&script)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim_end(),
        dir.canonicalize().unwrap().to_str().unwrap()
    );
    assert!(!d.path().join("pwned").exists());
}

// ---- 셸 선택·중첩·메시지 ----
#[test]
fn shell_selection_and_nesting_rules() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    assert_eq!(
        pick_shell("/usr/bin/zsh", Some(OsStr::new("/bin/bash"))),
        Path::new("/usr/bin/zsh")
    );
    assert_eq!(
        pick_shell("", Some(OsStr::new("/bin/bash"))),
        Path::new("/bin/bash")
    );
    assert_eq!(pick_shell("", None), Path::new("/bin/sh"));
    assert_eq!(pick_shell("", Some(OsStr::new(""))), Path::new("/bin/sh"));
    assert!(!is_nested(None));
    assert!(!is_nested(Some(OsStr::new(""))));
    assert!(is_nested(Some(OsStr::new("1"))));
    assert_eq!(NESTED_MESSAGE, "이미 서브셸 안에서 실행 중입니다");
    assert_eq!(
        exit_message(Some(0), None),
        "서브셸이 종료되었습니다(종료 코드 0)"
    );
    assert_eq!(
        exit_message(Some(3), None),
        "서브셸이 종료되었습니다(종료 코드 3)"
    );
    assert_eq!(
        exit_message(None, Some(9)),
        "서브셸이 종료되었습니다(신호 9)"
    );
}

// ---- 되돌림 바이트 -> 키 이벤트 ----
fn keys(bytes: &[u8]) -> Vec<(KeyCode, M)> {
    bytes_to_events(bytes)
        .into_iter()
        .map(|e| match e {
            Event::Key(k) => (k.code, k.modifiers),
            other => panic!("키가 아님: {other:?}"),
        })
        .collect()
}
#[test]
fn pushed_back_bytes_become_panel_keys() {
    assert_eq!(
        keys(b"ab"),
        [(KeyCode::Char('a'), M::NONE), (KeyCode::Char('b'), M::NONE)]
    );
    assert_eq!(keys("한".as_bytes()), [(KeyCode::Char('한'), M::NONE)]);
    assert_eq!(keys(b"\r"), [(KeyCode::Enter, M::NONE)]);
    assert_eq!(
        keys(b"\t\x7f"),
        [(KeyCode::Tab, M::NONE), (KeyCode::Backspace, M::NONE)]
    );
    assert_eq!(keys(b"\x1b"), [(KeyCode::Esc, M::NONE)]);
    assert_eq!(keys(b"\x03"), [(KeyCode::Char('c'), M::CONTROL)]);
    assert_eq!(
        keys(b"\x1b[A\x1b[B\x1b[C\x1b[D"),
        [KeyCode::Up, KeyCode::Down, KeyCode::Right, KeyCode::Left].map(|c| (c, M::NONE))
    );
    assert_eq!(
        keys(b"\x1b[5~\x1b[6~\x1b[3~\x1b[H\x1b[F"),
        [
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Delete,
            KeyCode::Home,
            KeyCode::End
        ]
        .map(|c| (c, M::NONE))
    );
    assert_eq!(
        keys(b"\x1b[15~\x1b[21~\x1bOP"),
        [
            (KeyCode::F(5), M::NONE),
            (KeyCode::F(10), M::NONE),
            (KeyCode::F(1), M::NONE)
        ]
    );
    assert_eq!(keys(b"\x1b[1;5A"), [(KeyCode::Up, M::CONTROL)]);
    assert_eq!(keys(b"\x1bx"), [(KeyCode::Char('x'), M::ALT)]);
    // 해석할 수 없는 시퀀스는 버리고 뒤의 입력은 살린다.
    assert_eq!(keys(b"\x1b[99~z"), [(KeyCode::Char('z'), M::NONE)]);
    assert_eq!(keys(b"\x1b[1;"), []);
    assert!(keys(b"").is_empty());
}
#[test]
fn pushed_back_ctrl_bracket_normalizes_like_a_real_key() {
    let events = bytes_to_events(b"\x1d");
    let Event::Key(k) = events[0] else { panic!() };
    assert_eq!(KeyChord::normalize(k).unwrap().to_string(), "ctrl+]");
}

// ---- 키·chord ----
#[test]
fn ctrl_bracket_is_normalized_from_ctrl_5() {
    // crossterm 은 0x1D 를 ctrl+5 로 보고한다.
    let from_terminal = KeyChord::normalize(KeyEvent::new(KeyCode::Char('5'), M::CONTROL)).unwrap();
    let typed: KeyChord = "ctrl+]".parse().unwrap();
    let alias: KeyChord = "ctrl+5".parse().unwrap();
    let upper: KeyChord = "Ctrl+]".parse().unwrap();
    assert_eq!(from_terminal, typed);
    assert_eq!(alias, typed);
    assert_eq!(upper, typed);
    assert_eq!(typed.to_string(), "ctrl+]");
    assert_eq!(typed.key, Key::Char(']'));
    // 다른 수정자 조합과 일반 5 는 그대로다.
    assert_eq!(
        KeyChord::normalize(KeyEvent::new(KeyCode::Char('5'), M::NONE))
            .unwrap()
            .to_string(),
        "5"
    );
    assert_eq!("alt+5".parse::<KeyChord>().unwrap().to_string(), "alt+5");
    assert_eq!(
        "ctrl+alt+5".parse::<KeyChord>().unwrap().to_string(),
        "ctrl+alt+5"
    );
    assert_eq!(
        KeyChord::normalize(KeyEvent::new(KeyCode::Char('5'), M::CONTROL | M::ALT))
            .unwrap()
            .to_string(),
        "ctrl+alt+5"
    );
}
#[test]
fn every_profile_binds_ctrl_bracket_to_subshell() {
    for name in ["classic", "mac", "remote"] {
        let mut map = profile::load(Some(name.into())).unwrap();
        for chord in ["ctrl+]", "ctrl+5"] {
            assert_eq!(
                map.feed(chord.parse().unwrap(), Duration::ZERO, true),
                [Input::Action(Action::Subshell)],
                "{name} {chord}"
            );
        }
        assert_eq!(map.labels(Action::Subshell), "ctrl+]", "{name}");
    }
}
#[test]
fn subshell_action_has_a_name_label_and_effect() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    assert_eq!(Action::Subshell.name(), "subshell");
    assert_eq!(Action::named("subshell"), Some(Action::Subshell));
    assert_eq!(Action::Subshell.label(), "서브셸");
    assert_eq!(Action::ALL.len(), 42);
    for name in ["classic", "mac", "remote"] {
        let mut s = state(name);
        // 터미널이 보내는 형태(ctrl+5) 그대로 넣는다.
        let effects = update(&mut s, key_event(KeyCode::Char('5'), M::CONTROL));
        assert!(matches!(effects.as_slice(), [Effect::Subshell]), "{name}");
    }
}
#[test]
fn subshell_is_reachable_from_the_palette() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state("classic");
    update(&mut s, key_event(KeyCode::F(9), M::NONE));
    for c in "서브셸".chars() {
        update(&mut s, key_event(KeyCode::Char(c), M::NONE));
    }
    assert_eq!(
        s.dialog.as_ref().unwrap().actions(),
        [Action::Subshell, Action::ShellPeek]
    );
    let effects = update(&mut s, key_event(KeyCode::Enter, M::NONE));
    assert!(matches!(effects.as_slice(), [Effect::Subshell]));
}
#[test]
fn user_key_overrides_accept_ctrl_bracket_and_keep_reserved_keys() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let path = d.path().join("c.toml");
    std::fs::write(
        &path,
        "[keys]\n\"ctrl+]\" = \"none\"\n\"alt+s\" = \"subshell\"\n\"ctrl+5\" = \"help\"\n",
    )
    .unwrap();
    // ctrl+] 와 ctrl+5 는 같은 키라 두 번째는 중복 경고다.
    let s = Settings::read(Some(&path), Some("classic"), false).unwrap();
    assert!(
        s.loaded.warnings.iter().any(|w| w.message.contains("중복")),
        "{:?}",
        s.loaded.warnings
    );
    let mut map = s.keymap;
    assert_eq!(
        map.feed("alt+s".parse().unwrap(), Duration::ZERO, true),
        [Input::Action(Action::Subshell)]
    );
    // 위 두 설정 중 첫 번째 `none`이 적용되어 기본 바인딩이 제거된다.
    assert!(
        map.labels(Action::Subshell)
            .split(", ")
            .all(|k| k != "ctrl+]")
    );

    // 다른 키로 옮기기
    std::fs::write(&path, "[keys]\n\"ctrl+5\" = \"help\"\n").unwrap();
    let s = Settings::read(Some(&path), Some("classic"), false).unwrap();
    assert!(s.loaded.warnings.is_empty(), "{:?}", s.loaded.warnings);
    let mut map = s.keymap;
    assert_eq!(
        map.feed("ctrl+]".parse().unwrap(), Duration::ZERO, true),
        [Input::Action(Action::Help)]
    );

    // 고정 키와 금지 chord 목록은 그대로다.
    std::fs::write(
        &path,
        "[keys]\n\"ctrl+o\" = \"subshell\"\n\"ctrl+[\" = \"subshell\"\n\"ctrl+j\" = \"subshell\"\n",
    )
    .unwrap();
    let s = Settings::read(Some(&path), Some("classic"), false).unwrap();
    assert_eq!(s.loaded.warnings.len(), 3, "{:?}", s.loaded.warnings);
}

// ---- 설정 ----
fn load_str(text: &str) -> config::Loaded {
    let d = tempdir().unwrap();
    let path = d.path().join("c.toml");
    std::fs::write(&path, text).unwrap();
    config::load(Some(&path))
}
#[test]
fn subshell_config_defaults_and_parsing() {
    let d = SubshellConfig::default();
    assert_eq!(
        (d.shell.as_str(), d.cd_on_enter, d.sync_cwd, d.buffer_kib),
        ("", true, true, 1024)
    );
    assert_eq!(config::Config::default().subshell, d);
    let l = load_str(
        "[subshell]\nshell = \"/bin/zsh\"\ncd_on_enter = false\nsync_cwd = false\nbuffer_kib = 64\n",
    );
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    let c = l.config.subshell;
    assert_eq!(
        (c.shell.as_str(), c.cd_on_enter, c.sync_cwd, c.buffer_kib),
        ("/bin/zsh", false, false, 64)
    );
    let l = load_str("[subshell]\nbuffer_kib = 16384\n");
    assert_eq!(l.config.subshell.buffer_kib, 16384);
}
#[test]
fn invalid_subshell_values_warn_and_keep_defaults() {
    for (line, path) in [
        ("buffer_kib = 63", "subshell.buffer_kib"),
        ("buffer_kib = 16385", "subshell.buffer_kib"),
        ("buffer_kib = 0", "subshell.buffer_kib"),
        ("buffer_kib = -5", "subshell.buffer_kib"),
        ("buffer_kib = \"big\"", "subshell.buffer_kib"),
        ("cd_on_enter = \"yes\"", "subshell.cd_on_enter"),
        ("sync_cwd = 1", "subshell.sync_cwd"),
        ("shell = 5", "subshell.shell"),
        ("shell = \"a\\nb\"", "subshell.shell"),
        ("unknown = 1", "subshell.unknown"),
    ] {
        let l = load_str(&format!("[subshell]\n{line}\n"));
        assert_eq!(l.warnings.len(), 1, "{line}: {:?}", l.warnings);
        assert_eq!(l.warnings[0].path, path, "{line}");
        assert!(!l.warnings[0].fatal);
        assert_eq!(l.config.subshell, SubshellConfig::default(), "{line}");
    }
    let l = load_str("subshell = 3\n");
    assert_eq!(l.warnings.len(), 1);
}
#[test]
fn reload_applies_subshell_settings_to_the_next_visit() {
    let d = tempdir().unwrap();
    let path = d.path().join("c.toml");
    std::fs::write(&path, "[subshell]\nbuffer_kib = 128\n").unwrap();
    let mut s = state("classic");
    Settings::read(Some(&path), Some("classic"), false)
        .unwrap()
        .apply(&mut s, true);
    assert_eq!(s.config.subshell.buffer_kib, 128);
    std::fs::write(&path, "[subshell]\nbuffer_kib = 256\nsync_cwd = false\n").unwrap();
    Settings::read(Some(&path), Some("classic"), false)
        .unwrap()
        .apply(&mut s, true);
    assert_eq!(s.config.subshell.buffer_kib, 256);
    assert!(!s.config.subshell.sync_cwd);
}
#[test]
fn sample_config_documents_subshell_settings() {
    let sample = include_str!("../src/config.sample.toml");
    for line in [
        "# [subshell]",
        "# shell = ",
        "# cd_on_enter = true",
        "# sync_cwd = true",
        "# buffer_kib = 1024",
    ] {
        assert!(sample.contains(line), "{line}");
    }
    // 주석을 모두 풀어도 경고 없이 읽혀야 한다.
    let uncommented: String = sample
        .lines()
        .skip_while(|l| !l.starts_with("# [subshell]"))
        .take_while(|l| !l.is_empty())
        .map(|l| l.strip_prefix("# ").unwrap_or(l).to_owned() + "\n")
        .collect();
    let l = load_str(&uncommented);
    assert!(l.warnings.is_empty(), "{:?}\n{uncommented}", l.warnings);
    assert_eq!(l.config.subshell, SubshellConfig::default());
}

// ---- 앱 상태 ----
#[test]
fn quit_asks_only_when_the_subshell_is_busy() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state("classic");
    let effects = update(&mut s, key_event(KeyCode::F(10), M::NONE));
    assert!(
        matches!(effects.as_slice(), [Effect::Quit]),
        "한가하면 바로 종료"
    );

    let mut s = state("classic");
    s.subshell_busy = true;
    let effects = update(&mut s, key_event(KeyCode::F(10), M::NONE));
    assert!(effects.is_empty());
    let Some(Dialog::Confirm { lines, .. }) = &s.dialog else {
        panic!("확인 대화상자가 열려야 한다")
    };
    assert!(
        lines
            .iter()
            .any(|l| l.contains("서브셸에서 실행 중인 작업이 있습니다")),
        "{lines:?}"
    );
    // y 로 확인하면 종료한다.
    let effects = update(&mut s, key_event(KeyCode::Char('y'), M::NONE));
    assert!(matches!(effects.as_slice(), [Effect::Quit]));
    // 아니오는 종료하지 않는다.
    let mut s = state("classic");
    s.subshell_busy = true;
    update(&mut s, key_event(KeyCode::F(10), M::NONE));
    let effects = update(&mut s, key_event(KeyCode::Char('n'), M::NONE));
    assert!(effects.is_empty());
    assert!(!s.should_quit);
}
#[test]
fn done_event_shows_messages_and_errors() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state("classic");
    update(
        &mut s,
        AppEvent::SubshellDone {
            message: Some(exit_message(Some(7), None)),
            error: None,
            sync: None,
        },
    );
    assert_eq!(
        s.status.as_ref().unwrap().0,
        "서브셸이 종료되었습니다(종료 코드 7)"
    );
    update(
        &mut s,
        AppEvent::SubshellDone {
            message: None,
            error: Some("/no/shell: 파일이나 디렉터리가 없습니다".into()),
            sync: None,
        },
    );
    let Some(Dialog::Error { lines, .. }) = &s.dialog else {
        panic!()
    };
    assert_eq!(lines[0], "서브셸을 시작하지 못했습니다");
    assert!(lines[1].contains("/no/shell"));
}
#[test]
fn done_event_moves_only_a_local_active_panel() {
    let d = tempdir().unwrap();
    let target = d.path().canonicalize().unwrap();
    let mut s = state("classic");
    // 활성 로컬 패널(경로 "/")은 셸의 디렉터리로 이동한다.
    let effects = update(
        &mut s,
        AppEvent::SubshellDone {
            message: None,
            error: None,
            sync: Some(target.clone()),
        },
    );
    assert!(
        matches!(effects.as_slice(), [Effect::LoadDir { panel: 0, path, .. }] if *path == target),
        "{}",
        effects.len()
    );
    // 같은 디렉터리면 아무것도 하지 않는다.
    let mut s = AppState::new(
        [target.clone(), PathBuf::from("/")],
        profile::load(Some("classic".into())).unwrap(),
    );
    let effects = update(
        &mut s,
        AppEvent::SubshellDone {
            message: None,
            error: None,
            sync: Some(target.clone()),
        },
    );
    assert!(effects.is_empty());
    // 동기화 값이 없으면 이동하지 않는다.
    let effects = update(
        &mut s,
        AppEvent::SubshellDone {
            message: None,
            error: None,
            sync: None,
        },
    );
    assert!(effects.is_empty());
    // 반대 패널은 건드리지 않는다.
    let mut s = state("classic");
    s.active = 1;
    let effects = update(
        &mut s,
        AppEvent::SubshellDone {
            message: None,
            error: None,
            sync: Some(target.clone()),
        },
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::LoadDir { panel: 1, .. }]
    ));
}
