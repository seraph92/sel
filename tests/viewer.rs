use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEvent, KeyModifiers as M,
};
use ratatui::{Terminal, backend::TestBackend};
use sel::{app::*, event::AppEvent, fs::listing, input::profile, text::display_width, ui};
use std::{fs, path::Path, time::Instant};
fn state(path: &Path) -> AppState {
    let mut s = AppState::new(
        [path.into(), path.into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    for p in &mut s.panels {
        p.set_source(listing::list(path, p.sort, true).unwrap())
    }
    s.theme = ui::theme::Theme::default();
    update(&mut s, AppEvent::Input(Event::Resize(80, 24)));
    s
}
fn press(s: &mut AppState, k: KeyCode, m: M) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, m))))
}
fn key(s: &mut AppState, k: KeyCode) -> Vec<Effect> {
    press(s, k, M::NONE)
}
fn type_text(s: &mut AppState, q: &str) {
    for c in q.chars() {
        key(s, Char(c));
    }
}
fn screen(s: &AppState, width: u16) -> String {
    let mut t = Terminal::new(TestBackend::new(width, 24)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    let mut result = String::new();
    for y in 0..24 {
        let mut x = 0;
        let mut row = String::new();
        while x < width {
            let symbol = t.backend().buffer()[(x, y)].symbol();
            row.push_str(symbol);
            x += display_width(symbol).max(1) as u16;
        }
        assert_eq!(display_width(&row), width.into());
        result.push_str(&row);
        result.push('\n')
    }
    result
}
fn wait(s: &mut AppState, marker: &str) {
    let now = Instant::now();
    loop {
        update(s, AppEvent::Tick);
        let contents = screen(s, 80);
        if contents.contains(marker) {
            return;
        }
        assert!(now.elapsed().as_secs() < 5, "{marker}: {contents}");
        std::thread::sleep(std::time::Duration::from_millis(5))
    }
}
#[test]
fn keyboard_and_highlighting() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("한글.rs");
    fs::write(
        &path,
        format!(
            "fn main() {{\r\n\t한글\x1b\r\n{}\n다른 한글\n}}",
            "가".repeat(50)
        ),
    )
    .unwrap();
    let mut s = state(d.path());
    s.cmdline.text = "keep".into();
    s.open_viewer(&path);
    let content = screen(&s, 80);
    assert!(
        content.contains("UTF-8 CRLF") && content.contains("    2     한글·"),
        "{content}"
    );
    let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
    t.draw(|f| ui::draw(f, &s)).unwrap();
    assert_eq!(Some(t.backend().buffer()[(6, 1)].fg), s.theme.mark.fg);
    key(&mut s, F(1));
    assert!(screen(&s, 80).contains("Viewer help"));
    key(&mut s, Esc);
    key(&mut s, F(2));
    assert!(
        screen(&s, 80)
            .lines()
            .nth(4)
            .unwrap()
            .starts_with("      가")
    );
    type_text(&mut s, "/한글");
    key(&mut s, Enter);
    wait(&mut s, "Line 2/5");
    t.draw(|f| ui::draw(f, &s)).unwrap();
    assert_eq!(
        Some(t.backend().buffer()[(10, 1)].bg),
        s.theme.match_highlight.bg
    );
    key(&mut s, Char('n'));
    wait(&mut s, "Line 4/5");
    key(&mut s, Char('N'));
    wait(&mut s, "Line 2/5");
    key(&mut s, F(5));
    type_text(&mut s, "3");
    key(&mut s, Enter);
    assert!(screen(&s, 80).contains("Line 3/5"));
    key(&mut s, F(4));
    assert!(screen(&s, 80).contains("EA B0 80"));
    key(&mut s, F(4));
    assert!(screen(&s, 80).contains("Line 3/5"));
    key(&mut s, F(10));
    assert!(s.viewer.is_none());
    assert_eq!(s.cmdline.text, "keep");
}
#[test]
fn encodings_and_stage_cleanup() {
    let d = tempfile::tempdir().unwrap();
    let mut s = state(d.path());
    for (bytes, expected) in [
        (vec![0xc7, 0xd1, 0xb1, 0xdb], "CP949"),
        (
            "\u{feff}한글"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect(),
            "UTF-16LE",
        ),
        (
            "\u{feff}한글"
                .encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect(),
            "UTF-16BE",
        ),
    ] {
        let dir = sel::vfs::stage::StageDir::create_in(d.path()).unwrap();
        let path = dir.path().join("data.txt");
        fs::write(&path, bytes).unwrap();
        s.stage = Some(dir);
        s.open_viewer(&path);
        let view = screen(&s, 80);
        assert!(view.contains("한글") && view.contains(expected), "{view}");
        key(&mut s, F(8));
        assert!(!screen(&s, 80).contains(expected));
        key(&mut s, Esc);
        assert!(!path.exists());
    }
}
#[test]
fn binary_empty_and_large() {
    let d = tempfile::tempdir().unwrap();
    let mut s = state(d.path());
    let p = d.path().join("data");
    fs::write(&p, [0, 1, 2, 3, 0xff]).unwrap();
    s.open_viewer(&p);
    assert!(screen(&s, 80).contains("00 01 02 03 FF"));
    type_text(&mut s, "g3");
    key(&mut s, Enter);
    assert!(screen(&s, 80).contains("0000000000000003  03 FF"));
    key(&mut s, Char('q'));
    fs::write(&p, "").unwrap();
    s.open_viewer(&p);
    key(&mut s, End);
    assert!(screen(&s, 80).contains("Line 0/0"));
    key(&mut s, F(3));
    fs::write(&p, format!("{}마지막", "abcdefghij\n".repeat(100000))).unwrap();
    s.open_viewer(&p);
    key(&mut s, End);
    wait(&mut s, "마지막");
    key(&mut s, Home);
    key(&mut s, PageDown);
    assert!(screen(&s, 80).contains("Line 22/"));
    key(&mut s, PageUp);
    assert!(screen(&s, 80).contains("Line 1/"));
    type_text(&mut s, "/마지막");
    key(&mut s, Enter);
    wait(&mut s, "Line 100001/");
}
#[test]
fn viewer_config() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("sel.toml");
    fs::write(&p,"[viewer]\ninternal=false\nencoding='euc-kr'\nword_wrap=true\nsyntax=false\nline_numbers=false\ntab_width=8").unwrap();
    let loaded = sel::config::load(Some(&p));
    assert!(loaded.warnings.is_empty());
    let v = loaded.config.viewer;
    assert!(!v.internal && !v.syntax && !v.line_numbers && v.word_wrap);
    assert_eq!(v.encoding, Some(sel::viewer::Encoding::Korean));
    assert_eq!(v.tab_width, 8);
    fs::write(&p, "[viewer]\nencoding='bad'\ntab_width=0").unwrap();
    let loaded = sel::config::load(Some(&p));
    assert_eq!(loaded.warnings.len(), 2);
    assert!(loaded.config.viewer.internal);
}

#[test]
fn long_lines_search_cancel_and_resize() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("large.txt");
    fs::write(
        &path,
        format!("{}한글\n{}needle\n끝", "a".repeat(65535), "가".repeat(120)),
    )
    .unwrap();
    let mut s = state(d.path());
    s.open_viewer(&path);
    wait(&mut s, "한글");
    assert!(!screen(&s, 80).contains('�'));
    type_text(&mut s, "/needle");
    key(&mut s, Enter);
    wait(&mut s, "needle");
    key(&mut s, F(2));
    key(&mut s, Down);
    update(&mut s, AppEvent::Input(Event::Resize(60, 12)));
    let mut t = Terminal::new(TestBackend::new(60, 12)).unwrap();
    t.draw(|f| ui::draw(f, &s)).unwrap();
    type_text(&mut s, "/missing");
    key(&mut s, Enter);
    key(&mut s, Esc);
    assert!(s.viewer.is_some());
    type_text(&mut s, "/missing");
    key(&mut s, Enter);
    wait(&mut s, "No matches");
    key(&mut s, Esc);
    assert!(s.viewer.is_none());
}
