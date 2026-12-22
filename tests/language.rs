//! 기본 언어와 실행 중 전환을 같은 프로세스에서 순서대로 확인한다.
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::{AppState, Dialog, update},
    config::{Settings, save_language},
    event::AppEvent,
    i18n::{self, Language},
    ui,
};
use std::{fs, path::Path, process::Command};

fn start(path: &Path) -> AppState {
    let settings = Settings::read(Some(path), Some("classic"), false).unwrap();
    let mut s = AppState::new(["/".into(), "/".into()], settings.keymap.clone());
    s.config_path = Some(path.into());
    settings.apply(&mut s, false);
    s
}
fn press(s: &mut AppState, key: KeyCode) {
    update(
        s,
        AppEvent::Input(Event::Key(KeyEvent::new(key, KeyModifiers::NONE))),
    );
}
fn screen(s: &AppState) -> String {
    let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t.backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>()
        .split_whitespace()
        .collect()
}
fn language_menu(s: &mut AppState, query: &str) {
    press(s, KeyCode::Esc);
    press(s, KeyCode::Char('9'));
    for c in query.chars() {
        press(s, KeyCode::Char(c))
    }
    press(s, KeyCode::Enter);
    assert!(matches!(s.dialog, Some(Dialog::Profile(_))));
    assert!(screen(s).contains("Language/언어"));
    press(s, KeyCode::Char('l'));
    assert!(screen(s).contains("2한국어"));
}
#[test]
fn switch_save_cancel_and_reload() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = tmp.path().join("config.toml");
    let initial = "[general]\nkeys = 'classic' # keep\n[keys]\n'ctrl+y' = 'copy'\nf5='none'\n";
    fs::write(&cfg, initial).unwrap();
    let mut s = start(&cfg);
    assert!(i18n::english());
    assert!(screen(&s).contains("Name"));
    assert_eq!(s.keymap.hints[4], "^YCopy");
    language_menu(&mut s, "settings");
    press(&mut s, KeyCode::Char('2'));
    press(&mut s, KeyCode::Esc);
    press(&mut s, KeyCode::Esc);
    assert!(i18n::english());
    assert_eq!(fs::read_to_string(&cfg).unwrap(), initial);
    language_menu(&mut s, "language");
    press(&mut s, KeyCode::Down);
    press(&mut s, KeyCode::Enter);
    assert!(screen(&s).contains("이름"));
    assert_eq!(s.keymap.hints[4], "^Y복사");
    let saved = fs::read_to_string(&cfg).unwrap();
    assert_eq!(saved.replace("language = \"ko\"\n", ""), initial);
    Language::English.activate();
    let mut s = start(&cfg);
    assert!(!i18n::english());
    assert_eq!(s.keymap.hints[4], "^Y복사");
    language_menu(&mut s, "언어");
    press(&mut s, KeyCode::Char('1'));
    press(&mut s, KeyCode::Enter);
    assert_eq!(s.keymap.hints[4], "^YCopy");
    assert!(
        fs::read_to_string(&cfg)
            .unwrap()
            .contains("language = \"en\"")
    );
    fs::write(&cfg, "[general]\nlanguage='ko' # keep\n").unwrap();
    Settings::read(Some(&cfg), None, false)
        .unwrap()
        .apply(&mut s, true);
    assert!(!i18n::english());
    save_language(&cfg, Language::English).unwrap();
    assert!(fs::read_to_string(&cfg).unwrap().contains("\"en\" # keep"));
    fs::write(&cfg, "[general").unwrap();
    language_menu(&mut s, "설정");
    press(&mut s, KeyCode::Char('1'));
    press(&mut s, KeyCode::Enter);
    assert!(matches!(s.dialog, Some(Dialog::Error { .. })));
    assert!(!i18n::english());
    assert_eq!(fs::read_to_string(&cfg).unwrap(), "[general");
}
#[test]
fn cli_defaults_and_diagnostics() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("config.toml");
    for (language, expected) in [
        ("", "Unknown setting"),
        ("language = 'ko'", "알 수 없는 항목"),
        ("language = 'fr'", "Invalid value"),
    ] {
        fs::write(&path, format!("[general]\n{language}\nfoo = true")).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_sel"))
            .env_remove("SEL_LANGUAGE")
            .arg("--config")
            .arg(&path)
            .arg("--check-config")
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains(expected));
    }
}
