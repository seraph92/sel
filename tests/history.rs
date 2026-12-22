use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::*,
    config::Settings,
    event::AppEvent,
    history::{History, default_path},
    input::profile,
    text::display_width,
    ui,
};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};
use tempfile::tempdir;

fn state() -> AppState {
    AppState::new(
        ["/".into(), "/".into()],
        profile::load(Some("classic".into())).unwrap(),
    )
}
fn press(s: &mut AppState, code: KeyCode, mods: M) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(code, mods))))
}
fn key(s: &mut AppState, code: KeyCode) -> Vec<Effect> {
    press(s, code, M::NONE)
}
fn type_text(s: &mut AppState, text: &str) {
    for c in text.chars() {
        key(s, KeyCode::Char(c));
    }
}
fn run(s: &mut AppState, line: &str) {
    type_text(s, line);
    key(s, KeyCode::Enter);
    // 캡처 명령은 실행하지 않고 결과만 정리한다.
    s.running = None;
    s.view = ViewMode::Panels;
}
fn screen(s: &AppState) -> String {
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    let mut result = String::new();
    for y in 0..30 {
        let mut x = 0;
        while x < 100 {
            let symbol = t.backend().buffer()[(x, y)].symbol();
            result.push_str(symbol);
            x += display_width(symbol).max(1) as u16;
        }
        result.push('\n')
    }
    result
}
fn with_file(path: &Path, persist: bool, max: usize) -> History {
    let mut h = History::default();
    h.set_path(Some(path.into()));
    h.configure(persist, max);
    h
}

#[test]
fn path_follows_xdg_state_home() {
    let tmp = tempdir().unwrap();
    assert_eq!(
        default_path(Some(tmp.path()), Some(Path::new("/home/x"))),
        Some(tmp.path().join("sel/history"))
    );
    assert_eq!(
        default_path(None, Some(Path::new("/home/x"))),
        Some(Path::new("/home/x/.local/state/sel/history").into())
    );
    assert_eq!(default_path(None, None), None);
}

#[test]
fn append_permissions_and_rules() {
    let tmp = tempdir().unwrap();
    let path = default_path(Some(tmp.path()), None).unwrap();
    let mut h = with_file(&path, true, 1000);
    for line in [
        "echo 한글",
        "echo 한글",
        " ls",
        "cd /tmp",
        "!vim a",
        "  ",
        "ls",
    ] {
        assert_eq!(h.record(line), None)
    }
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "echo 한글\ncd /tmp\n!vim a\nls\n"
    );
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
    // 다음 실행에서 복원되고 초성으로 검색된다.
    let again = with_file(&path, true, 1000);
    assert_eq!(again.entries(), ["echo 한글", "cd /tmp", "!vim a", "ls"]);
    let found = again.matches("ㅎㄱ");
    assert_eq!(found, [0]);
    assert_eq!(again.matches("*vim*"), [2]);
}

#[test]
fn persist_false_never_touches_files() {
    let tmp = tempdir().unwrap();
    let path = default_path(Some(tmp.path()), None).unwrap();
    let mut h = with_file(&path, false, 10);
    h.record("echo a");
    h.record("echo b");
    assert_eq!(h.entries(), ["echo a", "echo b"]);
    assert_eq!(h.finish(), None);
    assert!(!tmp.path().join("sel").exists());
    // 기존 파일이 있어도 읽지 않는다.
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "old\n").unwrap();
    assert!(with_file(&path, false, 10).entries().is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "old\n");
}

#[test]
fn compaction_keeps_latest_entries() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("sel/history");
    let mut h = with_file(&path, true, 5);
    for i in 0..10 {
        h.record(&format!("echo {i}"));
    }
    // 2 x max 이하이면 압축하지 않는다.
    assert_eq!(h.finish(), None);
    assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 10);
    h.record("echo 10");
    assert_eq!(h.finish(), None);
    let lines: Vec<_> = fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(lines, ["echo 6", "echo 7", "echo 8", "echo 9", "echo 10"]);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // 임시 파일이 남지 않는다.
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(with_file(&path, true, 5).entries().len(), 5);
}

#[test]
fn write_failure_warns_once() {
    // /proc 아래에는 디렉터리를 만들 수 없다. 읽기는 파일 없음으로 처리된다.
    let mut h = with_file(Path::new("/proc/sel-test/history"), true, 10);
    assert!(h.record("echo a").is_some());
    assert_eq!(h.record("echo b"), None);
    assert_eq!(h.entries(), ["echo a", "echo b"]);
}
#[test]
fn dialog_fills_cmdline_without_running() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("sel/history");
    let mut s = state();
    s.history.set_path(Some(path.clone()));
    s.history.configure(true, 1000);
    for line in ["echo 한글", "echo abc", "ls -la"] {
        run(&mut s, line);
    }
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "echo 한글\necho abc\nls -la\n"
    );
    // 명령줄 내용이 초기 질의가 된다.
    type_text(&mut s, "echo");
    press(&mut s, KeyCode::Char('h'), M::ALT);
    assert!(matches!(s.dialog, Some(Dialog::History(_))));
    let view = screen(&s);
    assert!(view.contains("echo abc") && view.contains("echo 한글") && !view.contains("ls -la"));
    assert!(view.contains("2개 항목"));
    // 초성 검색으로 좁힌 뒤 선택한다.
    for _ in 0..4 {
        key(&mut s, KeyCode::Backspace);
    }
    type_text(&mut s, "ㅎㄱ");
    assert!(screen(&s).contains("1개 항목"));
    s.running = None;
    let effects = key(&mut s, KeyCode::Enter);
    assert!(effects.is_empty() && s.running.is_none());
    assert!(s.dialog.is_none());
    assert_eq!(s.cmdline.text, "echo 한글");
    // 실행은 사용자가 Enter를 눌러야 한다.
    assert_eq!(s.history.entries().len(), 3);
    // Esc는 아무것도 바꾸지 않는다.
    s.cmdline = Default::default();
    press(&mut s, KeyCode::Char('h'), M::ALT);
    key(&mut s, KeyCode::Down);
    key(&mut s, KeyCode::Esc);
    assert!(s.dialog.is_none() && s.cmdline.text.is_empty());
}

#[test]
fn dialog_delete_updates_file_immediately() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("sel/history");
    let mut s = state();
    s.history.set_path(Some(path.clone()));
    s.history.configure(true, 1000);
    for line in ["echo one", "echo two", "echo three"] {
        run(&mut s, line);
    }
    press(&mut s, KeyCode::Char('h'), M::ALT);
    key(&mut s, KeyCode::Down); // 최근 순: three, two, one
    key(&mut s, KeyCode::Delete);
    assert_eq!(s.history.entries(), ["echo one", "echo three"]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "echo one\necho three\n");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!screen(&s).contains("echo two"));
}

#[test]
fn reload_applies_history_settings() {
    let tmp = tempdir().unwrap();
    let cfg = tmp.path().join("config.toml");
    let file = tmp.path().join("state/sel/history");
    let mut s = state();
    s.history.set_path(Some(file.clone()));
    fs::write(&cfg, "[history]\nmax_entries = 2\n").unwrap();
    Settings::read(Some(&cfg), Some("classic"), false)
        .unwrap()
        .apply(&mut s, false);
    for line in ["echo a", "echo b", "echo c"] {
        run(&mut s, line);
    }
    assert_eq!(s.history.entries(), ["echo b", "echo c"]);
    fs::write(&cfg, "[history]\npersist = false\n").unwrap();
    Settings::read(Some(&cfg), Some("classic"), false)
        .unwrap()
        .apply(&mut s, true);
    run(&mut s, "echo d");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "echo a\necho b\necho c\n"
    );
    assert_eq!(s.history.entries().last().unwrap(), "echo d");
}
