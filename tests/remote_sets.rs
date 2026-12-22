//! Phase 2g: remote-win / remote-mac 키 세트, 예약 키 검증, 프로파일 변경 대화상자, 키 도달 점검 상태 기계.
//! 설정 파일은 항상 임시 디렉터리를 쓴다(사용자의 실제 설정은 건드리지 않는다).
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    action::Action,
    app::{AppState, Dialog, update},
    config,
    event::AppEvent,
    input::{
        chord::{Key, KeyChord},
        keymap::function,
        profile,
        reserved::{self, Client},
    },
    keycheck::{Check, Feedback, Target},
    ui,
};
use std::{path::PathBuf, process::Command, time::Duration};
use tempfile::tempdir;

fn state(name: &str) -> AppState {
    AppState::new(
        [PathBuf::from("/"), PathBuf::from("/")],
        profile::load(Some(name.into())).unwrap(),
    )
}
fn key(s: &mut AppState, code: KeyCode) {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(code, M::NONE))));
}
fn ch(s: &mut AppState, c: char) {
    key(s, KeyCode::Char(c))
}
fn draw(s: &AppState) -> String {
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t.backend()
        .buffer()
        .content
        .chunks(100)
        .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
fn squash(t: &str) -> String {
    t.split_whitespace().collect()
}
fn sections(name: &str) -> Vec<(String, String)> {
    let table: toml::Table = profile::source(name).unwrap().parse().unwrap();
    ["keys", "keys_when_cmdline_empty"]
        .iter()
        .flat_map(|sec| {
            table
                .get(*sec)
                .and_then(|v| v.as_table())
                .into_iter()
                .flat_map(move |t| t.keys().map(move |k| ((*sec).to_owned(), k.clone())))
        })
        .collect()
}

#[test]
fn profiles_load_with_description() {
    assert_eq!(
        profile::NAMES,
        ["classic", "mac", "remote", "remote-win", "remote-mac"]
    );
    for (name, env) in [("remote-win", "Windows"), ("remote-mac", "macOS")] {
        let m = profile::load(Some(name.into())).unwrap();
        assert_eq!(m.name, name);
        assert!(m.description.contains(env) && m.description.contains("antigravity"));
    }
    assert!(profile::load(Some("remote-linux".into())).is_err());
}

#[test]
fn profiles_avoid_reserved_keys() {
    for (name, client) in [("remote-win", Client::Windows), ("remote-mac", Client::Mac)] {
        let all = sections(name);
        assert!(all.len() >= 10, "{name}");
        for (sec, raw) in all {
            let chord: KeyChord = raw.parse().unwrap();
            assert_eq!(
                reserved::reason(client, chord),
                None,
                "{name} [{sec}] {raw} 는 예약 키"
            );
        }
    }
}

#[test]
fn reserved_tables_catch_known_conflicts() {
    let c = |s: &str| s.parse::<KeyChord>().unwrap();
    // 표가 실제로 키를 걸러내는지(기존 프로파일은 위반) 확인한다.
    for k in [
        "ctrl+y",
        "ctrl+k",
        "ctrl+d",
        "alt+o",
        "ctrl+shift+p",
        "f5",
        "f1",
    ] {
        assert!(reserved::reason(Client::Windows, c(k)).is_some(), "{k}");
    }
    for k in [
        "ctrl+k",
        "ctrl+g",
        "ctrl+p",
        "f2",
        "alt+h",
        "ctrl+left",
        "ctrl+f3",
    ] {
        assert!(reserved::reason(Client::Mac, c(k)).is_some(), "{k}");
    }
    // 사용자가 도달을 확인한 키와 구두점은 예약이 아니다.
    for k in [
        "ctrl+]", "ctrl+\\", "f2", "f3", "f4", "?", "/", "=", ".", ",", ";", "@",
    ] {
        assert!(reserved::reason(Client::Windows, c(k)).is_none(), "{k}");
    }
    for k in [
        "ctrl+]", "ctrl+\\", "ctrl+y", "ctrl+f", "ctrl+x", "ctrl+t", "?",
    ] {
        assert!(reserved::reason(Client::Mac, c(k)).is_none(), "{k}");
    }
    // 기존 remote 프로파일은 Windows 표를 위반한다(표가 의미 있다는 증거).
    assert!(
        sections("remote").iter().any(|(_, k)| reserved::reason(
            Client::Windows,
            k.parse().unwrap()
        )
        .is_some())
    );
}

#[test]
fn no_key_in_both_sections_and_all_reachable() {
    for name in ["remote-win", "remote-mac"] {
        let all = sections(name);
        for (i, (s1, k1)) in all.iter().enumerate() {
            for (s2, k2) in &all[i + 1..] {
                assert!(
                    !(s1 != s2 && k1.parse::<KeyChord>().unwrap() == k2.parse().unwrap()),
                    "{name} {k1}"
                );
            }
        }
        // Esc+숫자 열 개가 모두 서로 다른 동작을 부르고, 팔레트(Esc 9)가 모든 동작을 보여 준다.
        let acts: Vec<_> = (1..=10).filter_map(function).collect();
        assert_eq!(acts.len(), 10);
        assert!(acts.contains(&Action::OpenPalette) && acts.contains(&Action::Quit));
        let mut s = state(name);
        key(&mut s, KeyCode::Esc);
        ch(&mut s, '9');
        let Some(d) = &s.dialog else {
            panic!("{name}: 팔레트가 열리지 않음")
        };
        assert!(matches!(d, Dialog::Palette(_)));
        assert_eq!(d.actions(), Action::ALL);
        assert!(Action::ALL.contains(&Action::SwitchProfile));
    }
}

#[test]
fn punctuation_keys_only_when_cmdline_empty() {
    let mut s = state("remote-win");
    ch(&mut s, '?');
    assert!(matches!(s.dialog, Some(Dialog::Help(_))), "빈 명령줄의 ?");
    key(&mut s, KeyCode::Esc);
    key(&mut s, KeyCode::Esc);
    s.dialog = None;
    ch(&mut s, ';');
    assert!(matches!(s.dialog, Some(Dialog::History(_))));
    s.dialog = None;
    // 글자가 있으면 구두점은 문자로 입력된다.
    for c in "ls ".chars() {
        ch(&mut s, c);
    }
    for c in "?;=.,/@+-*".chars() {
        ch(&mut s, c);
    }
    assert!(s.dialog.is_none());
    assert_eq!(s.cmdline.text, "ls ?;=.,/@+-*");
    // remote-mac 의 ? 도 마찬가지
    let mut m = state("remote-mac");
    ch(&mut m, 'x');
    ch(&mut m, '?');
    assert!(m.dialog.is_none() && m.cmdline.text == "x?");
}

#[test]
fn hint_bar_shows_profile_keys() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let w = profile::load(Some("remote-win".into())).unwrap();
    assert_eq!(
        w.hints.to_vec(),
        [
            "?도움말",
            "2찾기",
            "F3보기",
            "F4편집",
            "Esc5복사",
            "Esc6이동",
            "Esc7새폴더",
            "Esc8삭제",
            "Esc9팔레트",
            "Esc0종료"
        ]
    );
    let m = profile::load(Some("remote-mac".into())).unwrap();
    assert_eq!(
        m.hints.to_vec(),
        [
            "?도움말",
            "^F찾기",
            "^V보기",
            "^E편집",
            "^Y복사",
            "^X이동",
            "^N새폴더",
            "Esc8삭제",
            "Esc9팔레트",
            "^Q종료"
        ]
    );
}

#[test]
fn existing_profiles_are_unchanged() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let l = |n: &str, a: Action| profile::load(Some(n.into())).unwrap().labels(a);
    assert_eq!(l("remote", Action::Copy), "ctrl+y, Esc 5");
    assert_eq!(l("remote", Action::Delete), "f8, Esc 8");
    assert_eq!(l("remote", Action::OpenPalette), "ctrl+g, Esc 9");
    assert_eq!(l("mac", Action::Delete), "ctrl+k, Esc 8");
    assert_eq!(l("mac", Action::Help), "ctrl+g, Esc 1");
    assert_eq!(l("classic", Action::Connect), "ctrl+k");
    assert_eq!(
        profile::load(Some("remote".into())).unwrap().hints[0],
        "Esc1도움말"
    );
}

#[test]
fn dialog_lists_and_selects_new_profiles() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state("classic");
    key(&mut s, KeyCode::Esc);
    ch(&mut s, '9');
    for c in "키 프로파일".chars() {
        ch(&mut s, c);
    }
    key(&mut s, KeyCode::Enter);
    let Some(Dialog::Profile(m)) = &s.dialog else {
        panic!()
    };
    assert_eq!(m.items.len(), 5);
    let screen = squash(&draw(&s));
    for want in [
        "remote-win",
        "Windows클라이언트+antigravity",
        "remote-mac",
        "macOS클라이언트+antigravity",
        "↑↓/1~5선택",
    ] {
        assert!(screen.contains(want), "{want}\n{}", draw(&s));
    }
    ch(&mut s, '4');
    key(&mut s, KeyCode::Enter);
    assert_eq!(s.keymap.name, "remote-win");
    // 새 프로파일에서 다시 열어 remote-mac 으로, 원격↔원격 전환은 제한이 없다.
    key(&mut s, KeyCode::Esc);
    ch(&mut s, '9');
    for c in "키 프로파일".chars() {
        ch(&mut s, c);
    }
    key(&mut s, KeyCode::Enter);
    ch(&mut s, '5');
    key(&mut s, KeyCode::Enter);
    assert_eq!(s.keymap.name, "remote-mac");
}

#[test]
fn names_work_in_config_and_save() {
    let d = tempdir().unwrap();
    let p = d.path().join("config.toml");
    for name in ["remote-win", "remote-mac"] {
        config::save_keys_profile(&p, name).unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().contains(name));
        if std::env::var_os("SEL_KEYS").is_none() {
            let s = config::Settings::read_with_theme(Some(&p), None, false, None).unwrap();
            assert_eq!(s.keymap.name, name);
            assert!(s.loaded.warnings.is_empty());
        }
    }
    assert!(config::save_keys_profile(&p, "remote-linux").is_err());
}

fn sel(args: &[&str], env: &[(&str, &str)], cfg: &std::path::Path) -> std::process::Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_sel"));
    c.env("SEL_LANGUAGE", "ko")
        .env_remove("SEL_KEYS")
        .env("HOME", cfg.parent().unwrap())
        .env("XDG_CONFIG_HOME", cfg.parent().unwrap())
        .args(["--config", cfg.to_str().unwrap()])
        .args(args);
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().unwrap()
}

#[test]
fn keys_option_and_env_accept_new_names() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let cfg = d.path().join("config.toml");
    std::fs::write(&cfg, "").unwrap();
    for name in ["remote-win", "remote-mac"] {
        let o = sel(&["--keys", name, "--check-config"], &[], &cfg);
        assert!(o.status.success(), "{name}");
        let o = sel(&["--check-config"], &[("SEL_KEYS", name)], &cfg);
        assert!(o.status.success() && o.stdout.is_empty(), "SEL_KEYS={name}");
    }
    let o = sel(&["--keys", "remote-linux", "--check-config"], &[], &cfg);
    assert!(!o.status.success());
    let o = sel(&["--check-config"], &[("SEL_KEYS", "remote-linux")], &cfg);
    assert!(String::from_utf8_lossy(&o.stdout).contains("알 수 없는 키 프로파일"));
    let help = sel(&["--help"], &[], &cfg);
    let text = String::from_utf8_lossy(&help.stdout).into_owned();
    assert!(text.contains("remote-win|remote-mac") && text.contains("--keytest --check"));
    assert_eq!(
        std::fs::read_to_string(&cfg).unwrap(),
        "",
        "점검·검사는 설정 파일을 바꾸지 않는다"
    );
}

#[test]
fn check_option_requires_known_profile() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let cfg = d.path().join("config.toml");
    for args in [
        &["--keytest", "--check"][..],
        &["--keytest", "--check", "nope"],
        &["--check", "remote-win"],
    ] {
        let o = sel(args, &[], &cfg);
        assert!(!o.status.success(), "{args:?}");
    }
    let o = sel(&["--keytest", "--check", "nope"], &[], &cfg);
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(
        err.contains("사용법") && err.contains("remote-win"),
        "{err}"
    );
}

// ---- 점검 모드 상태 기계 ----
fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}
fn chord(s: &str) -> Option<KeyChord> {
    Some(s.parse().unwrap())
}
fn press_target(c: &mut Check, t: Target, ms: u64) -> Feedback {
    match t {
        Target::Key(k) => c.on_key(Some(k), at(ms)),
        Target::Esc(d) => {
            assert_eq!(c.on_key(chord("esc"), at(ms)), Feedback::Armed);
            c.on_key(chord(&d.to_string()), at(ms + 10))
        }
    }
}

#[test]
fn check_all_reached() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    for name in profile::NAMES {
        let map = profile::load(Some(name.into())).unwrap();
        let mut c = Check::new(&map);
        assert_eq!(c.items.len(), map.declared().len() + 10, "{name}");
        let targets: Vec<_> = c.items.iter().map(|i| i.target).collect();
        for (i, t) in targets.into_iter().enumerate() {
            assert_eq!(press_target(&mut c, t, i as u64 * 10), Feedback::Reached);
        }
        assert!(c.done());
        assert_eq!(
            c.summary(),
            format!("도달 {}개 / 막힘 0개", c.items.len()),
            "{name}"
        );
        assert!(c.override_example().is_empty());
        assert_eq!(c.on_key(chord("a"), at(0)), Feedback::Done);
    }
}

#[test]
fn check_blocked_and_wrong_keys() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let map = profile::load(Some("remote-win".into())).unwrap();
    let mut c = Check::new(&map);
    let first = *c.current().unwrap();
    // 다른 키는 진행하지 않는다.
    assert_eq!(
        c.on_key(chord("ctrl+z"), at(0)),
        Feedback::Other("ctrl+z".into())
    );
    assert_eq!(c.results.len(), 0);
    assert_eq!(c.on_key(chord("enter"), at(1)), Feedback::Blocked);
    // 다음은 Tab 으로 막힘, 그다음은 도달
    assert_eq!(c.on_key(chord("tab"), at(2)), Feedback::Blocked);
    let third = c.current().unwrap().target;
    assert_eq!(press_target(&mut c, third, 3), Feedback::Reached);
    // 나머지는 모두 도달 처리
    while let Some(i) = c.current().copied() {
        press_target(&mut c, i.target, 100);
    }
    let sum = c.summary();
    assert!(
        sum.starts_with("도달 ") && sum.contains("/ 막힘 2개: "),
        "{sum}"
    );
    let Target::Key(k) = first.target else {
        panic!()
    };
    assert!(
        sum.contains(&format!("{k}({})", first.action.label())),
        "{sum}"
    );
    let ex = c.override_example().join("\n");
    assert!(
        ex.contains("[keys]") || ex.contains("[keys_when_cmdline_empty]"),
        "{ex}"
    );
    assert!(ex.contains(&format!("\"{k}\" = \"none\"")), "{ex}");
}

#[test]
fn check_empty_only_keys_go_to_empty_section() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let map = profile::load(Some("remote-win".into())).unwrap();
    let mut c = Check::new(&map);
    // 구두점(명령줄이 빌 때) 항목만 막힘으로 표시한다.
    while let Some(i) = c.current().copied() {
        if i.empty_only {
            c.on_key(chord("enter"), at(0));
        } else {
            press_target(&mut c, i.target, 0);
        }
    }
    let ex = c.override_example().join("\n");
    assert!(
        ex.contains("[keys_when_cmdline_empty]") && !ex.contains("[keys]\n"),
        "{ex}"
    );
    assert!(ex.contains("\"?\" = \"none\""), "{ex}");
    assert!(c.report().contains("키 점검 결과 [remote-win]"));
}

#[test]
fn check_esc_digit_rules() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let map = profile::load(Some("remote-win".into())).unwrap();
    let mut c = Check::new(&map);
    let n = map.declared().len();
    for _ in 0..n {
        c.on_key(chord("enter"), at(0));
    }
    let Some(Target::Esc(d)) = c.current().map(|i| i.target) else {
        panic!()
    };
    assert_eq!(d, 1);
    // Esc 후 800ms 가 지나면 접두가 만료된다.
    assert_eq!(c.on_key(chord("esc"), at(0)), Feedback::Armed);
    assert!(matches!(c.on_key(chord("1"), at(900)), Feedback::Other(_)));
    // 숫자를 먼저 누르면 도달이 아니다.
    assert!(matches!(c.on_key(chord("1"), at(1000)), Feedback::Other(_)));
    // 터미널이 Alt+숫자로 보고해도 같은 바이트이므로 도달이다.
    assert_eq!(c.on_key(chord("alt+1"), at(1100)), Feedback::Reached);
    // 다른 숫자는 도달이 아니다.
    assert_eq!(c.on_key(chord("esc"), at(1200)), Feedback::Armed);
    assert!(matches!(c.on_key(chord("3"), at(1210)), Feedback::Other(_)));
    assert_eq!(c.on_key(chord("esc"), at(1300)), Feedback::Armed);
    assert_eq!(c.on_key(chord("enter"), at(1310)), Feedback::Blocked);
    assert!(c.summary().contains("Esc 다음 2(찾기)"), "{}", c.summary());
    assert!(c.override_example().iter().any(|l| l.contains("Esc")));
    assert!(matches!(c.current().unwrap().target, Target::Esc(3)));
    let _ = Key::Esc;
}

#[test]
fn check_summary_reports_unchecked() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let map = profile::load(Some("remote-mac".into())).unwrap();
    let mut c = Check::new(&map);
    let t = c.current().unwrap().target;
    press_target(&mut c, t, 0);
    assert_eq!(
        c.summary(),
        format!("도달 1개 / 막힘 0개 / 미확인 {}개", c.items.len() - 1)
    );
}
