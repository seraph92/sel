use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers as M};
use sel::{
    action::Action::{self, *},
    app::*,
    event::AppEvent,
    fs::listing,
    input::{
        keymap::{Input, Keymap, TIMEOUT},
        profile,
    },
    ui,
};
use std::{path::PathBuf, time::Duration};
fn state(name: &str) -> AppState {
    AppState::new(
        [PathBuf::from("/"), PathBuf::from("/")],
        profile::load(Some(name.into())).unwrap(),
    )
}
fn key(s: &mut AppState, k: KeyCode) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, M::NONE))))
}
fn type_text(s: &mut AppState, text: &str) {
    for c in text.chars() {
        key(s, KeyCode::Char(c));
    }
}
#[test]
fn profiles() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    for name in ["classic", "mac", "remote"] {
        let mut s = state(name);
        let map = &mut s.keymap;
        assert_eq!(map.name, name);
        assert_eq!(
            map.feed("ctrl+u".parse().unwrap(), Duration::ZERO, true),
            [Input::Action(if name == "classic" {
                SwapPanels
            } else {
                UnmarkAll
            })]
        );
        assert_eq!(
            map.feed("ctrl+o".parse().unwrap(), Duration::ZERO, true),
            [Input::Action(ToggleOutput)]
        );
        assert_eq!(
            map.feed("alt+5".parse().unwrap(), Duration::ZERO, true),
            [Input::Action(Copy)]
        );
        key(&mut s, KeyCode::Esc);
        type_text(&mut s, "9");
        assert_eq!(s.dialog.as_ref().unwrap().actions(), Action::ALL);
        assert_eq!(Action::ALL.len(), 86);
        let original = [
            CursorUp,
            CursorDown,
            PageUp,
            PageDown,
            CursorHome,
            CursorEnd,
            Enter,
            GoParent,
            SwitchPanel,
            SwapPanels,
            MirrorPanel,
            ToggleMark,
            MarkAll,
            UnmarkAll,
            InvertMarks,
            View,
            Edit,
            Copy,
            Move,
            Rename,
            MkDir,
            Delete,
            ToggleHidden,
            SortByName,
            SortBySize,
            SortByTime,
            ReverseSort,
            Refresh,
            ToggleOutput,
            OpenPalette,
            Help,
            Quit,
        ];
        for a in original
            .into_iter()
            .chain([QuickFilter, Find, History, ReloadConfig])
        {
            assert!(s.dialog.as_ref().unwrap().actions().contains(&a))
        }
        let expected = match name {
            "classic" => ["ctrl+s", "ctrl+f", "alt+h"],
            "mac" => ["ctrl+d", "ctrl+f", "ctrl+t"],
            _ => ["ctrl+d", "f2", "ctrl+x"],
        };
        for (key, a) in expected.into_iter().zip([QuickFilter, Find, History]) {
            assert_eq!(
                s.keymap.feed(key.parse().unwrap(), Duration::ZERO, true),
                [Input::Action(a)]
            );
        }
        key(&mut s, KeyCode::Tab);
        assert_eq!(s.active, 0);
        type_text(&mut s, "패널 전환");
        key(&mut s, KeyCode::Enter);
        assert_eq!(s.active, 1);
    }
}
#[test]
fn reject_bad_keys() {
    for entry in [
        "f1='help'\nf1='quit'",
        "F1='help'\nf1='quit'",
        "'ctrl+i'='help'",
        "'ctrl+m'='help'",
        "'ctrl+h'='help'",
        "'ctrl+j'='help'",
        "'ctrl+['='help'",
    ] {
        assert!(Keymap::from_toml(&format!("name='test'\n[keys]\n{entry}")).is_err())
    }
}
#[test]
fn prefix_and_text() {
    let mut s = state("classic");
    type_text(&mut s, "ㅂ가+-*");
    assert_eq!(s.cmdline.text, "ㅂ가+-*");
    key(&mut s, KeyCode::Esc);
    s.now = TIMEOUT - Duration::from_millis(1);
    update(&mut s, AppEvent::Tick);
    assert!(s.keymap.pending());
    s.now = TIMEOUT;
    update(&mut s, AppEvent::Tick);
    assert!(s.cmdline.text.is_empty());
    type_text(&mut s, "가");
    key(&mut s, KeyCode::Esc);
    type_text(&mut s, "x");
    assert_eq!(s.cmdline.text, "x");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("파일"), "").unwrap();
    let e = s.panels[0].load(0, dir.path().into());
    complete(&mut s, e);
    s.panels[0].cursor = 1;
    key(&mut s, KeyCode::Esc);
    type_text(&mut s, "5");
    assert!(matches!(s.dialog, Some(Dialog::Input { action: Copy, .. })));
}
#[test]
fn detection() {
    let mut env = vec![("SSH_CONNECTION".into(), "".into())];
    assert_eq!(profile::detect(&env, true), "classic");
    env.push(("TERM_PROGRAM".into(), "iTerm.app".into()));
    assert_eq!(profile::detect(&env, false), "mac");
    env.push(("ANTIGRAVITY_TEST".into(), "".into()));
    assert_eq!(profile::detect(&env, false), "remote");
}
fn complete(s: &mut AppState, e: Effect) {
    let Effect::LoadDir { panel, path, r#gen } = e else {
        panic!()
    };
    let result = listing::list(&path, s.panels[panel].sort, true).map_err(|e| e.to_string());
    update(
        s,
        AppEvent::DirLoaded {
            panel,
            r#gen,
            result,
        },
    );
}
#[test]
fn navigation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for i in 0..30 {
        std::fs::create_dir(root.join(format!("한🙂{i:02}"))).unwrap()
    }
    let mut s = state("remote");
    update(&mut s, AppEvent::Input(Event::Resize(81, 12)));
    for i in 0..2 {
        let e = s.panels[i].load(i, root.into());
        complete(&mut s, e)
    }
    key(&mut s, KeyCode::PageDown);
    assert_eq!(s.panels[0].cursor, 5);
    key(&mut s, KeyCode::End);
    assert_eq!(s.panels[0].scroll, 25);
    let e = key(&mut s, KeyCode::Enter).pop().unwrap();
    complete(&mut s, e);
    assert_eq!(s.panels[0].cwd, root.join("한🙂29"));
    assert_eq!(s.panels[0].entry(s.panels[0].cursor).name, "..");
    let e = key(&mut s, KeyCode::Enter).pop().unwrap();
    complete(&mut s, e);
    assert_eq!(s.panels[0].cursor, 30);
    assert_eq!(s.panels[1].cursor, 0);
    let e = s.panels[0].load(0, root.join("없음"));
    complete(&mut s, e);
    assert_eq!(s.panels[0].cwd, root);
    assert_eq!(s.panels[0].visible_len(), 31);
    for w in [60, 81, 104, 199, 200] {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, 12)).unwrap();
        terminal.draw(|f| ui::draw(f, &s)).unwrap();
        let b = terminal.backend().buffer();
        for y in 1..8 {
            for x in [0, w / 2 - 1, w / 2, w - 1] {
                assert_eq!(b[(x, y)].symbol(), "│")
            }
        }
    }
}
#[test]
fn prefix_fallback_and_literal_input() {
    for name in ["classic", "remote", "mac"] {
        let mut s = state(name);
        let map = &mut s.keymap;
        for (n, a) in [
            (1, Help),
            (2, Find),
            (3, View),
            (4, Edit),
            (5, Copy),
            (6, Move),
            (7, MkDir),
            (8, Delete),
            (9, OpenPalette),
            (0, Quit),
        ] {
            assert!(
                map.feed("esc".parse().unwrap(), Duration::ZERO, true)
                    .is_empty()
            );
            assert_eq!(
                map.feed(
                    n.to_string().parse().unwrap(),
                    Duration::from_millis(799),
                    true
                ),
                [Input::Action(a)]
            );
        }
        assert!(
            map.feed("esc".parse().unwrap(), Duration::ZERO, true)
                .is_empty()
        );
        assert_eq!(
            map.feed("x".parse().unwrap(), Duration::ZERO, false),
            [Input::Escape, Input::Text('x')]
        );
        type_text(&mut s, "가👨‍👩‍👧");
        key(&mut s, KeyCode::Backspace);
        assert_eq!(s.cmdline.text, "가");
    }
}
#[test]
fn marked_hidden_and_sort() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut s = state("classic");
    assert!(key(&mut s, KeyCode::Enter).is_empty());
    for (i, name) in [".숨김", "a", "B", "한"].iter().enumerate() {
        let f = std::fs::File::create(root.join(name)).unwrap();
        f.set_len(i as u64 + 1).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(10000 + i as u64))
            .unwrap();
    }
    std::fs::create_dir(root.join("z")).unwrap();
    let e = s.panels[0].load(0, root.into());
    complete(&mut s, e);
    let names = |s: &AppState| {
        s.panels[0]
            .visible()
            .map(|e| e.display.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&s), ["..", "z", "a", "B", "한"]);
    let invoke = |s: &mut AppState, a: Action| {
        key(s, KeyCode::F(9));
        type_text(s, &format!("{a:?}"));
        let e = key(s, KeyCode::Enter).pop().unwrap();
        complete(s, e)
    };
    invoke(&mut s, ToggleHidden);
    s.panels[0].cursor = 2;
    key(&mut s, KeyCode::Insert);
    invoke(&mut s, ToggleHidden);
    invoke(&mut s, SortByTime);
    assert_eq!(names(&s), ["..", "z", "한", "B", "a"]);
    invoke(&mut s, ReverseSort);
    invoke(&mut s, Refresh);
    assert_eq!(names(&s), ["..", "z", "a", "B", "한"]);
    assert_eq!(s.panels[0].marked_bytes, 1);
    assert_eq!(s.panels[0].selected().next().unwrap().name, ".숨김");
    type_text(&mut s, "+");
    assert!(matches!(s.dialog, Some(Dialog::Input { .. })));
    key(&mut s, KeyCode::Enter);
    assert_eq!(s.panels[0].marked.len(), 5);
    type_text(&mut s, "*");
    assert_eq!(s.panels[0].marked.len(), 1);
    type_text(&mut s, "-");
    assert!(matches!(s.dialog, Some(Dialog::Input { .. })));
    key(&mut s, KeyCode::Enter);
    assert!(s.panels[0].marked.is_empty());

    // 패턴 입력 후 Enter: 일치하는 항목만 선택/해제
    type_text(&mut s, "+");
    key(&mut s, KeyCode::Backspace);
    type_text(&mut s, "a");
    key(&mut s, KeyCode::Enter);
    assert_eq!(s.panels[0].marked.len(), 1);
    assert!(s.panels[0].marked.contains(std::ffi::OsStr::new("a")));
    type_text(&mut s, "-");
    key(&mut s, KeyCode::Backspace);
    type_text(&mut s, "a");
    key(&mut s, KeyCode::Enter);
    assert!(s.panels[0].marked.is_empty());
}

#[test]
fn backspace_only_edits_text() {
    for profile in ["classic", "mac", "remote"] {
        let mut s = state(profile);
        s.panels[0].cwd = "/상위/현재".into();
        type_text(&mut s, "한👨‍👩‍👧");
        assert!(key(&mut s, KeyCode::Backspace).is_empty());
        assert_eq!(s.cmdline.text, "한");
        for _ in 0..20 {
            s.now += Duration::from_millis(100);
            assert!(key(&mut s, KeyCode::Backspace).is_empty());
        }
        assert!(s.cmdline.text.is_empty());
        assert!(!s.panels[0].loading);
        s.now += Duration::from_secs(5);
        assert!(key(&mut s, KeyCode::Backspace).is_empty());
        assert!(!s.panels[0].loading);
    }
}
#[test]
fn parent_navigation_preserves_input() {
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("하위");
    std::fs::create_dir(&child).unwrap();
    for name in ["classic", "mac", "remote"] {
        let mut s = state(name);
        let e = s.panels[0].load(0, child.clone());
        complete(&mut s, e);
        key(&mut s, KeyCode::Backspace);
        assert!(!s.panels[0].loading);
        let e = key(&mut s, KeyCode::Enter).pop().unwrap();
        complete(&mut s, e);
        assert_eq!(s.panels[0].cwd, dir.path());
        let e = key(&mut s, KeyCode::Enter).pop().unwrap();
        complete(&mut s, e);
        type_text(&mut s, "입력");
        let k = KeyEvent::new(KeyCode::PageUp, M::CONTROL);
        let e = update(&mut s, AppEvent::Input(Event::Key(k)))
            .pop()
            .unwrap();
        complete(&mut s, e);
        assert_eq!(s.panels[0].cwd, dir.path());
        assert_eq!(s.cmdline.text, "입력");
    }
}
#[test]
fn backspace_repeat_and_release() {
    let mut s = state("classic");
    s.panels[0].cwd = "/현재".into();
    type_text(&mut s, "a");
    key(&mut s, KeyCode::Backspace);
    s.now = Duration::from_secs(1);
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        let event = KeyEvent::new_with_kind(KeyCode::Backspace, M::NONE, kind);
        assert!(update(&mut s, AppEvent::Input(Event::Key(event))).is_empty());
    }
    assert!(key(&mut s, KeyCode::Backspace).is_empty());
    assert!(!s.panels[0].loading);
}

#[test]
fn esc_m_opens_palette() {
    for name in ["classic", "remote", "mac"] {
        let mut s = state(name);
        let map = &mut s.keymap;
        assert!(
            map.feed("esc".parse().unwrap(), Duration::ZERO, true)
                .is_empty()
        );
        assert_eq!(
            map.feed("m".parse().unwrap(), Duration::from_millis(100), true),
            [Input::PaletteHotkeys]
        );
        // alt+m 은 기존 비교 단축키를 유지한다.
        assert_eq!(
            map.feed("alt+m".parse().unwrap(), Duration::ZERO, true),
            [Input::Action(CompareDirs)]
        );
    }
    // 실제 앱 상태에서 Esc + m 은 바로 m- 모드로 열린다.
    let mut s = state("classic");
    key(&mut s, KeyCode::Esc);
    type_text(&mut s, "m");
    assert!(matches!(s.dialog, Some(Dialog::Palette(_))));
    assert!(s.dialog.as_ref().unwrap().menu().hotkey_mode);
}

#[test]
fn palette_hotkey_mode_runs_single_letter_command() {
    use sel::action::PaletteGroup;
    use std::collections::HashSet;

    // 그룹 키 중복 없음, 그룹 내 명령 키 중복 없음, 모든 Action 매핑 보장.
    let mut group_keys = HashSet::new();
    let mut covered = HashSet::new();
    for g in PaletteGroup::ALL {
        assert!(group_keys.insert(g.key), "duplicate group key: {}", g.key);
        let mut keys = HashSet::new();
        for &(k, action) in g.items {
            assert!(keys.insert(k), "duplicate key '{k}' in group '{}'", g.key);
            covered.insert(action);
        }
    }
    for &action in Action::ALL {
        assert!(covered.contains(&action), "unmapped action: {action:?}");
    }

    let mut s = state("classic");
    key(&mut s, KeyCode::F(9));
    assert!(matches!(s.dialog, Some(Dialog::Palette(_))));

    // m 입력 → 1단계 그룹 목록 진입
    type_text(&mut s, "m");
    assert!(s.dialog.as_ref().unwrap().menu().hotkey_mode);
    assert!(s.dialog.as_ref().unwrap().menu().hotkey_group.is_none());

    // g(Git/비교) 입력 → 2단계 그룹 명령 목록 진입
    type_text(&mut s, "g");
    assert_eq!(s.dialog.as_ref().unwrap().menu().hotkey_group, Some('g'));
    assert_eq!(
        s.dialog.as_ref().unwrap().actions().len(),
        PaletteGroup::find('g').unwrap().items.len()
    );

    // Esc → 그룹 목록으로 복귀
    key(&mut s, KeyCode::Esc);
    assert!(s.dialog.as_ref().unwrap().menu().hotkey_mode);
    assert!(s.dialog.as_ref().unwrap().menu().hotkey_group.is_none());

    // Esc → 일반 팔레트로 복귀
    key(&mut s, KeyCode::Esc);
    assert!(matches!(s.dialog, Some(Dialog::Palette(_))));
    assert!(!s.dialog.as_ref().unwrap().menu().hotkey_mode);

    // m → v(보기·정렬) → l(화면 배치 전환) 즉시 실행 및 팔레트 닫힘
    type_text(&mut s, "m");
    type_text(&mut s, "v");
    type_text(&mut s, "l");
    assert!(s.dialog.is_none());
}

#[test]
fn palette_page_navigation() {
    let mut s = state("classic");
    update(&mut s, AppEvent::Input(Event::Resize(100, 24)));
    key(&mut s, KeyCode::F(9));
    let pos = |s: &AppState| {
        let m = s.dialog.as_ref().unwrap().menu();
        (m.selected, m.scroll)
    };
    key(&mut s, KeyCode::PageDown);
    assert_eq!(pos(&s), (17, 17));
    key(&mut s, KeyCode::PageUp);
    assert_eq!(pos(&s), (0, 0));
    update(&mut s, AppEvent::Input(Event::Resize(100, 60)));
    key(&mut s, KeyCode::PageDown);
    assert_eq!(pos(&s).0, 32);
    key(&mut s, KeyCode::PageDown);
    assert_eq!(pos(&s).0, 64);
    key(&mut s, KeyCode::PageDown);
    assert_eq!(pos(&s).0, Action::ALL.len() - 1);
    type_text(&mut s, "SortBy");
    key(&mut s, KeyCode::PageDown);
    assert_eq!(pos(&s), (2, 0));
    key(&mut s, KeyCode::PageUp);
    assert_eq!(pos(&s), (0, 0));
    assert_eq!(s.dialog.as_ref().unwrap().menu().query.text, "SortBy");
}

#[test]
fn panel_navigation_commits_only_successful_visits() {
    let mut s = state("classic");
    for path in ["a", "b"] {
        let p = &mut s.panels[0];
        p.load(0, PathBuf::from(path));
        p.receive(p.load_gen, Ok(vec![]));
    }
    let go = |s: &mut AppState, k| update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, M::ALT))));
    go(&mut s, KeyCode::Left);
    let p = &mut s.panels[0];
    p.receive(p.load_gen, Err("missing".into()));
    assert_eq!(p.cwd, PathBuf::from("b"));
    go(&mut s, KeyCode::Left);
    let p = &mut s.panels[0];
    p.receive(p.load_gen, Ok(vec![]));
    assert_eq!(p.cwd, PathBuf::from("a"));
    go(&mut s, KeyCode::Right);
    let p = &mut s.panels[0];
    p.receive(p.load_gen, Ok(vec![]));
    assert_eq!(p.cwd, PathBuf::from("b"));
    go(&mut s, KeyCode::Left);
    let p = &mut s.panels[0];
    p.receive(p.load_gen, Ok(vec![]));
    p.load(0, "c".into());
    p.receive(p.load_gen, Ok(vec![]));
    assert!(go(&mut s, KeyCode::Right).is_empty());
    assert_eq!(s.panels[1].cwd, PathBuf::from("/"));
}
