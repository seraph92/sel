//! Phase 2f: 실행 중 키 프로파일 변경(대화상자·적용·저장). 설정 파일은 항상 임시 디렉터리를 쓴다.
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    action::Action,
    app::{AppState, Dialog, Effect, update},
    config::{self, Settings},
    event::AppEvent,
    input::profile,
    ui,
};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, time::Duration};
use tempfile::tempdir;

fn state(name: &str) -> AppState {
    AppState::new(
        [PathBuf::from("/"), PathBuf::from("/")],
        profile::load(Some(name.into())).unwrap(),
    )
}
fn press(s: &mut AppState, code: KeyCode, mods: M) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(code, mods))))
}
fn key(s: &mut AppState, code: KeyCode) -> Vec<Effect> {
    press(s, code, M::NONE)
}
fn ch(s: &mut AppState, c: char) {
    key(s, KeyCode::Char(c));
}
fn draw(s: &AppState) -> Vec<String> {
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t.backend()
        .buffer()
        .content
        .chunks(100)
        .map(|row| row.iter().map(|c| c.symbol()).collect())
        .collect()
}
fn has(s: &AppState, needle: &str) -> bool {
    // 넓은 글자 뒤의 빈 셀 때문에 공백을 모두 제거해 비교한다.
    let squash = |t: &str| t.split_whitespace().collect::<String>();
    let needle = squash(needle);
    draw(s).iter().any(|l| squash(l).contains(&needle))
}
fn open(s: &mut AppState) {
    key(s, KeyCode::Esc);
    ch(s, '9');
    for c in "키 프로파일".chars() {
        ch(s, c)
    }
    assert_eq!(
        s.dialog.as_ref().unwrap().actions(),
        [Action::SwitchProfile]
    );
    key(s, KeyCode::Enter);
    assert!(matches!(s.dialog, Some(Dialog::Profile(_))));
}
fn status(s: &AppState) -> String {
    s.status
        .as_ref()
        .map(|(m, _)| m.clone())
        .unwrap_or_default()
}
fn with_config(s: &mut AppState, path: PathBuf) {
    s.config_path = Some(path);
}

#[test]
fn action_label_and_palette() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    assert_eq!(Action::SwitchProfile.name(), "switch_profile");
    assert_eq!(Action::named("switch_profile"), Some(Action::SwitchProfile));
    assert_eq!(Action::SwitchProfile.label(), "키 프로파일 변경");
    assert_eq!(Action::ALL.len(), 42);
    for name in ["classic", "mac", "remote"] {
        let map = profile::load(Some(name.into())).unwrap();
        assert_eq!(map.labels(Action::SwitchProfile), "", "{name}");
        let mut s = state(name);
        // 팔레트는 Esc 9 로 어느 프로파일에서나 열린다.
        key(&mut s, KeyCode::Esc);
        ch(&mut s, '9');
        assert!(matches!(s.dialog, Some(Dialog::Palette(_))), "{name}");
        for c in "변경".chars() {
            ch(&mut s, c)
        }
        assert!(
            s.dialog
                .as_ref()
                .unwrap()
                .actions()
                .contains(&Action::SwitchProfile)
        );
    }
}

#[test]
fn dialog_lists_current_and_navigates() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state("mac");
    open(&mut s);
    let Some(Dialog::Profile(m)) = &s.dialog else {
        panic!()
    };
    assert_eq!(m.selected, 1);
    assert_eq!(m.items.len(), 5);
    for (want, line) in [
        ("classic", "NC/MC 호환"),
        ("mac", "기능키 없는 맥"),
        ("remote", "원격 개발 터미널"),
    ] {
        assert!(
            has(&s, want) && has(&s, line),
            "{want}\n{}",
            draw(&s).join("\n")
        );
    }
    let rows = draw(&s);
    let mark = rows.iter().find(|l| l.contains('●')).unwrap();
    assert!(mark.contains("mac"));
    assert!(has(&s, "Enter") && has(&s, "이번 실행에만 적용"));
    assert!(has(&s, "설정 파일에 저장") && has(&s, "Esc"));
    let sel = |s: &AppState| match &s.dialog {
        Some(Dialog::Profile(m)) => m.selected,
        _ => 99,
    };
    key(&mut s, KeyCode::Up);
    assert_eq!(sel(&s), 0);
    key(&mut s, KeyCode::Up);
    assert_eq!(sel(&s), 0);
    key(&mut s, KeyCode::Down);
    key(&mut s, KeyCode::Down);
    key(&mut s, KeyCode::Down);
    assert_eq!(sel(&s), 3);
    ch(&mut s, '1');
    assert_eq!(sel(&s), 0);
    ch(&mut s, '3');
    assert_eq!(sel(&s), 2);
    ch(&mut s, '9');
    assert_eq!(sel(&s), 2);
    // Esc 는 취소: 키맵 그대로
    key(&mut s, KeyCode::Esc);
    assert!(s.dialog.is_none());
    assert_eq!(s.keymap.name, "mac");
    assert!(s.profile_override.is_none());
}

#[test]
fn enter_swaps_keymap_with_real_keys() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state("classic");
    // classic: ctrl+k = 연결 대화상자, ctrl+x 무동작
    press(&mut s, KeyCode::Char('k'), M::CONTROL);
    assert!(matches!(s.dialog, Some(Dialog::Connect(_))));
    key(&mut s, KeyCode::Esc);
    press(&mut s, KeyCode::Char('x'), M::CONTROL);
    assert!(s.dialog.is_none());
    open(&mut s);
    key(&mut s, KeyCode::Down);
    key(&mut s, KeyCode::Down);
    key(&mut s, KeyCode::Enter);
    assert!(s.dialog.is_none());
    assert_eq!(s.keymap.name, "remote");
    assert_eq!(s.profile_override.as_deref(), Some("remote"));
    assert_eq!(status(&s), "키 프로파일을 remote로 바꿨습니다");
    // remote: ctrl+k 무동작, ctrl+x = 히스토리, f8 삭제 유지
    press(&mut s, KeyCode::Char('k'), M::CONTROL);
    assert!(s.dialog.is_none());
    press(&mut s, KeyCode::Char('x'), M::CONTROL);
    assert!(matches!(s.dialog, Some(Dialog::History(_))));
    key(&mut s, KeyCode::Esc);
    assert!(s.dialog.is_none());
    key(&mut s, KeyCode::F(8));
    // 빈 디렉터리 항목이 없어도 삭제 키가 그대로 동작하는지는 hints 로 확인
    assert!(s.keymap.hints[7].starts_with("F8") || s.keymap.hints[7].contains('8'));
    // 상태줄 표시
    assert!(has(&s, "[remote]") && !has(&s, "[classic]"));
}

#[test]
fn pending_prefix_is_reset() {
    let mut s = state("classic");
    key(&mut s, KeyCode::Esc);
    assert!(s.keymap.pending());
    s.apply_profile("remote").unwrap();
    assert!(!s.keymap.pending());
    // 접두가 사라졌으므로 '9'는 팔레트가 아니라 입력 문자다.
    ch(&mut s, '9');
    assert!(s.dialog.is_none());
    assert_eq!(s.cmdline.text, "9");
}

#[test]
fn user_keys_survive_and_reload_keeps_override() {
    let d = tempdir().unwrap();
    let path = d.path().join("config.toml");
    fs::write(
        &path,
        "[general]\nkeys = \"classic\"\n[keys]\n\"ctrl+y\" = \"history\"\n",
    )
    .unwrap();
    let mut s = state("classic");
    Settings::read(Some(&path), None, false)
        .unwrap()
        .apply(&mut s, false);
    with_config(&mut s, path.clone());
    assert_eq!(s.keymap.name, "classic");
    open(&mut s);
    key(&mut s, KeyCode::Down);
    key(&mut s, KeyCode::Down);
    key(&mut s, KeyCode::Enter);
    assert_eq!(s.keymap.name, "remote");
    // 사용자 [keys] 덮어쓰기 보존
    press(&mut s, KeyCode::Char('y'), M::CONTROL);
    assert!(matches!(s.dialog, Some(Dialog::History(_))));
    key(&mut s, KeyCode::Esc);
    // ReloadConfig 후에도 override 유지(파일은 여전히 classic)
    fs::write(
        &path,
        "[general]\nkeys = \"classic\"\n[keys]\n\"ctrl+y\" = \"find\"\n",
    )
    .unwrap();
    Settings::read(Some(&path), None, false)
        .unwrap()
        .apply(&mut s, true);
    assert_eq!(s.keymap.name, "remote");
    press(&mut s, KeyCode::Char('y'), M::CONTROL);
    assert!(matches!(s.dialog, Some(Dialog::Find(_))));
    // 파일은 건드리지 않았다
    assert!(fs::read_to_string(&path).unwrap().contains("classic"));
}

#[test]
fn save_creates_missing_file_and_parents() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let path = d.path().join("a/b/config.toml");
    let mut s = state("classic");
    with_config(&mut s, path.clone());
    open(&mut s);
    ch(&mut s, '3');
    ch(&mut s, 's');
    assert!(s.dialog.is_none(), "{:?}", status(&s));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[general]\nkeys = \"remote\"\n"
    );
    assert!(s.profile_override.is_none());
    assert_eq!(s.config.keys_profile.as_deref(), Some("remote"));
    assert_eq!(
        status(&s),
        "키 프로파일을 remote로 바꾸고 설정 파일에 저장했습니다"
    );
    // 저장 결과는 설정으로 다시 읽힌다
    let r = Settings::read(Some(&path), None, false).unwrap();
    assert!(r.loaded.warnings.is_empty());
    let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().collect();
    assert_eq!(leftovers.len(), 1, "임시 파일이 남지 않아야 한다");
}

#[test]
fn save_edits_minimally() {
    let d = tempdir().unwrap();
    let p = d.path().join("c.toml");
    let cases = [
        // [general] 없음 → 끝에 추가, 줄바꿈 없는 끝줄 처리
        (
            "[search]\nmax_results = 5 # 주석",
            "[search]\nmax_results = 5 # 주석\n\n[general]\nkeys = \"mac\"\n",
        ),
        // [general] 있고 keys 없음 → 머리글 바로 아래
        (
            "# 위\n[general]\ntheme = \"dark\"  # 테마\n\n[search]\nmax_results = 5\n",
            "# 위\n[general]\nkeys = \"mac\"\ntheme = \"dark\"  # 테마\n\n[search]\nmax_results = 5\n",
        ),
        // keys 있음 → 그 줄만 교체, 뒤 주석 보존
        (
            "[general]\n  keys = \"classic\"  # 기본\ntheme = \"dark\"\n",
            "[general]\n  keys = \"mac\"  # 기본\ntheme = \"dark\"\n",
        ),
        // CRLF 보존
        (
            "[general]\r\nkeys = \"classic\"\r\n[search]\r\nmax_results = 5\r\n",
            "[general]\r\nkeys = \"mac\"\r\n[search]\r\nmax_results = 5\r\n",
        ),
        // 다른 표의 keys 항목과 [keys] 표는 건드리지 않는다
        (
            "[other]\nkeys = \"x\"\n[keys]\n\"ctrl+y\" = \"copy\"\n[general]\nkeys = \"remote\"\n",
            "[other]\nkeys = \"x\"\n[keys]\n\"ctrl+y\" = \"copy\"\n[general]\nkeys = \"mac\"\n",
        ),
    ];
    for (before, after) in cases {
        fs::write(&p, before).unwrap();
        config::save_keys_profile(&p, "mac").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), after, "{before:?}");
    }
}

#[test]
fn save_keeps_permissions_and_follows_symlink() {
    let d = tempdir().unwrap();
    let p = d.path().join("real.toml");
    fs::write(&p, "[general]\nkeys = \"classic\"\n").unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
    let link = d.path().join("link.toml");
    std::os::unix::fs::symlink(&p, &link).unwrap();
    config::save_keys_profile(&link, "remote").unwrap();
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(fs::read_to_string(&p).unwrap().contains("remote"));
}

#[test]
fn save_refuses_unparsable_file_and_keeps_applied_profile() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let p = d.path().join("bad.toml");
    fs::write(&p, "[general\nkeys = ???\n").unwrap();
    let mut s = state("classic");
    with_config(&mut s, p.clone());
    open(&mut s);
    ch(&mut s, '2');
    ch(&mut s, 's');
    assert_eq!(fs::read_to_string(&p).unwrap(), "[general\nkeys = ???\n");
    assert_eq!(s.keymap.name, "mac");
    assert_eq!(s.profile_override.as_deref(), Some("mac"));
    let Some(Dialog::Error { lines, .. }) = &s.dialog else {
        panic!("오류 대화상자 필요")
    };
    assert!(lines.iter().any(|l| l.contains("저장하지 못했습니다")));
    assert!(lines.iter().any(|l| l.contains("해석할 수 없어")));
    assert!(config::save_keys_profile(&p, "nope").is_err());
}

#[test]
fn save_without_config_path_reports() {
    let mut s = state("classic");
    open(&mut s);
    ch(&mut s, '2');
    ch(&mut s, 's');
    assert_eq!(s.keymap.name, "mac");
    assert!(matches!(s.dialog, Some(Dialog::Error { .. })));
}

#[test]
fn forced_keys_note_on_save() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let p = d.path().join("config.toml");
    let mut s = state("remote");
    with_config(&mut s, p.clone());
    s.keys_forced = true;
    open(&mut s);
    ch(&mut s, '1');
    ch(&mut s, 's');
    assert!(
        status(&s).contains("--keys/SEL_KEYS가 지정되면 그쪽이 우선합니다"),
        "{}",
        status(&s)
    );
    assert!(fs::read_to_string(&p).unwrap().contains("classic"));
}

#[test]
fn user_key_warnings_show_after_switch() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let p = d.path().join("config.toml");
    // 키를 모두 해제하면 classic 에서는 팔레트 경고가 나지 않지만 'f9'를 없애도 Esc 9 는 남는다.
    fs::write(&p, "[keys]\n\"ctrl+h\" = \"copy\"\n").unwrap();
    let mut s = state("classic");
    Settings::read(Some(&p), Some("classic"), false)
        .unwrap()
        .apply(&mut s, false);
    s.dialog = None;
    s.apply_profile("mac").unwrap();
    open(&mut s);
    ch(&mut s, '3');
    key(&mut s, KeyCode::Enter);
    assert!(matches!(s.dialog, Some(Dialog::Error { .. })));
    let Some(Dialog::Error { lines, .. }) = &s.dialog else {
        unreachable!()
    };
    assert!(lines[0].contains("키 설정 문제"));
    assert_eq!(s.keymap.name, "remote");
    let _ = Duration::ZERO;
}
