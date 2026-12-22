use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use sel::{
    app::{AppState, update},
    event::AppEvent,
    fs::entry::{Entry, EntryKind},
    input::profile,
};
use std::path::PathBuf;

fn entry(name: &str, is_dir: bool) -> Entry {
    Entry {
        name: name.into(),
        display: name.into(),
        kind: if is_dir {
            EntryKind::Dir
        } else {
            EntryKind::File
        },
        size: 10,
        modified: None,
        mode: if is_dir { 0o040755 } else { 0o100644 },
        is_exec: false,
        uid: 0,
        gid: 0,
        target: None,
    }
}

fn state(profile_name: &str) -> AppState {
    let mut s = AppState::new(
        [PathBuf::from("/"), PathBuf::from("/")],
        profile::load(Some(profile_name.into())).unwrap(),
    );
    s.panels[0].set_source(vec![
        entry("..", true),
        entry("alpha.rs", false),
        entry("my dir", true),
        entry("it's.txt", false),
    ]);
    s
}

#[test]
fn insert_cursor_entry_and_skip_parent() {
    let mut s = state("classic");
    let alt_enter = AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::Enter, M::ALT)));

    // `..`는 명령줄에 넣지 않는다.
    s.panels[0].cursor = 0;
    update(&mut s, alt_enter);
    assert_eq!(s.cmdline.text, "");

    // 일반 파일은 그대로 넣고 뒤에 공백을 붙인다.
    s.panels[0].cursor = 1;
    update(
        &mut s,
        AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::Enter, M::ALT))),
    );
    assert_eq!(s.cmdline.text, "alpha.rs ");

    // 공백이 있는 디렉터리는 작은따옴표로 감싼다.
    s.panels[0].cursor = 2;
    update(
        &mut s,
        AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::Enter, M::ALT))),
    );
    assert_eq!(s.cmdline.text, "alpha.rs 'my dir' ");
}

#[test]
fn insert_marked_entries_in_order_with_quoting() {
    let mut s = state("mac");
    s.panels[0].marked.insert("my dir".into());
    s.panels[0].marked.insert("it's.txt".into());
    s.panels[0].marked.insert("alpha.rs".into());
    s.cmdline.text = "ls -la".into();
    s.cmdline.cursor = s.cmdline.text.chars().count();

    update(
        &mut s,
        AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::Char('_'), M::CONTROL))),
    );
    assert_eq!(s.cmdline.text, "ls -la alpha.rs 'my dir' 'it'\\''s.txt' ");
}
