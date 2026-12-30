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

#[test]
fn quick_view_tracks_selection_and_preserves_panels() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir(d.path().join("folder")).unwrap();
    fs::write(d.path().join("folder/inside"), "").unwrap();
    fs::write(d.path().join("a.rs"), "fn 한글미리보기() {}").unwrap();
    fs::write(d.path().join("b.bin"), [0, 1, 2, 3]).unwrap();
    let mut s = state(d.path());
    press(&mut s, Char('v'), M::ALT);
    assert!(s.preview.enabled);
    for marker in ["inside", "한글미리보기", "00 01 02 03"] {
        key(&mut s, Down);
        s.now += std::time::Duration::from_secs(1);
        wait(&mut s, marker);
        assert!(screen(&s, 61).contains(marker));
    }
    key(&mut s, Tab);
    assert_eq!(s.panels[1].cursor, 0);
    assert!(!screen(&s, 80).contains("00 01 02 03"));
    key(&mut s, Down);
    s.now += std::time::Duration::from_secs(1);
    update(&mut s, AppEvent::Tick);
    key(&mut s, Down);
    s.now += std::time::Duration::from_secs(1);
    wait(&mut s, "한글미리보기");
    press(&mut s, Char('v'), M::ALT);
    assert!(!s.preview.enabled);
    assert_eq!(s.panels[0].cursor, 3);
}

#[test]
fn bookmarks_survive_restart_and_can_be_removed() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("한글 폴더");
    fs::create_dir(&path).unwrap();
    let file = d.path().join("bookmarks.toml");
    let mut s = state(&path);
    s.bookmarks_path = Some(file.clone());
    press(&mut s, Char('b'), M::ALT);
    key(&mut s, Insert);
    key(&mut s, Insert);
    let mut s = state(d.path());
    s.bookmarks_path = Some(file);
    press(&mut s, Char('b'), M::ALT);
    type_text(&mut s, "한글");
    assert!(screen(&s, 80).contains("한글 폴더"));
    assert!(matches!(key(&mut s,Enter).as_slice(),[Effect::LoadDir{path:p,..}] if p==&path));
    press(&mut s, Char('b'), M::ALT);
    key(&mut s, Delete);
    assert!(matches!(s.dialog,Some(Dialog::Places(ref d)) if d.items.is_empty()));
}

#[test]
fn error_logs_open_in_viewer_without_navigating() {
    let d = tempfile::tempdir().unwrap();
    let mut s = state(d.path());
    s.error_log = sel::error_log::ErrorLog::new(Some(d.path().into()));
    let logs = |s: &mut AppState| {
        key(s, F(9));
        type_text(s, "viewlogs");
        key(s, Enter);
    };
    logs(&mut s);
    assert!(s.dialog.is_none() && s.status.is_some());
    s.error_log.record("sftp.connect", "example-error");
    fs::write(d.path().join("error-2000-01-01.log"), "old").unwrap();
    logs(&mut s);
    assert!(matches!(s.dialog,Some(Dialog::Places(ref d)) if d.items.len()==1));
    assert!(screen(&s, 80).contains(".log"));
    key(&mut s, Enter);
    wait(&mut s, "example-error");
    key(&mut s, Esc);
    assert!(s.viewer.is_none());
    assert_eq!(s.panels[0].cwd, d.path());
}

#[test]
fn independent_tabs_keep_selection_and_refresh() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("a"), "a").unwrap();
    let mut s = state(d.path());
    key(&mut s, Down);
    key(&mut s, Insert);
    let old = s.panels[0].load_gen;
    for c in ['n', 'k', 'j', 'w'] {
        press(&mut s, Char(c), M::ALT);
        let p = &mut s.panels[0];
        assert!(p.loading && p.load_gen > old);
        assert!(!p.receive(old, Ok(vec![])));
        p.receive(
            p.load_gen,
            Ok(listing::list(d.path(), p.sort, true).unwrap()),
        );
        assert_eq!(p.marked.len(), usize::from(matches!(c, 'k' | 'w')));
        assert!(s.tabs[1].inactive.is_empty());
        if c == 'n' {
            assert!(screen(&s, 80).contains("[2/2]"))
        }
    }
    assert!(s.tabs[0].inactive.is_empty());
}

#[test]
fn sessions_skip_missing_tabs_and_respect_cli_paths() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("saved");
    fs::create_dir(&dir).unwrap();
    let mut s = state(&dir);
    press(&mut s, Char('n'), M::ALT);
    let file = d.path().join("session.toml");
    s.save_tabs(&file).unwrap();
    let mut s = state(d.path());
    s.restore_tabs(&file, 1).unwrap();
    assert_eq!(s.panels[0].cwd, d.path());
    assert_eq!(s.panels[1].cwd, dir);
    s.restore_tabs(&file, 0).unwrap();
    assert_eq!(s.tabs[0].current, 1);
    fs::remove_dir(&dir).unwrap();
    let mut s = state(d.path());
    s.restore_tabs(&file, 0).unwrap();
    assert!(s.tabs[0].inactive.is_empty());
    assert_eq!(s.panels[0].cwd, d.path());
}

#[test]
fn transfer_queue_waits_for_input_then_starts_next_job() {
    use sel::ops::{JobEvent, JobSummary};
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("a"), "a").unwrap();
    let mut s = state(d.path());
    s.panels[1].cwd = d.path().join("dst");
    key(&mut s, Down);
    key(&mut s, F(5));
    key(&mut s, Enter);
    assert!(matches!(
        key(&mut s, Enter).as_slice(),
        [Effect::StartJob(_)]
    ));
    key(&mut s, Char('b'));
    assert!(s.transfers.background && s.dialog.is_none());
    key(&mut s, F(5));
    key(&mut s, Enter);
    update(
        &mut s,
        AppEvent::Job(JobEvent::Done {
            summary: JobSummary::default(),
        }),
    );
    assert!(matches!(s.dialog, Some(Dialog::Confirm { .. })));
    let effects = key(&mut s, Enter);
    assert!(effects.iter().any(|e| matches!(e, Effect::StartJob(_))));
    assert!(s.transfers.background && s.transfers.queue.is_empty());
    key(&mut s, F(10));
    assert!(matches!(s.dialog, Some(Dialog::Confirm { .. })));
    assert!(matches!(
        key(&mut s, Char('y')).as_slice(),
        [Effect::CancelJob]
    ));
    update(
        &mut s,
        AppEvent::Job(JobEvent::Cancelled {
            summary: JobSummary::default(),
        }),
    );
    assert!(s.job.is_none() && !s.transfers.background);
}

#[test]
fn sync_only_copies_selected_paths_after_confirmation() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("left");
    let b = d.path().join("right");
    for p in [&a, &b] {
        fs::create_dir_all(p.join("sub")).unwrap()
    }
    fs::write(a.join("sub/a"), "a").unwrap();
    fs::write(b.join("sub/a"), "b").unwrap();
    fs::write(b.join("keep"), "b").unwrap();
    let mut s = state(&a);
    s.panels[1].cwd = b.clone();
    key(&mut s, F(9));
    type_text(&mut s, "comparedirs");
    key(&mut s, Enter);
    wait(&mut s, "keep");
    key(&mut s, Down);
    key(&mut s, Insert);
    assert!(key(&mut s, Enter).is_empty());
    assert!(matches!(s.dialog, Some(Dialog::Confirm { yes: false, .. })));
    let effects = key(&mut s, Char('y'));
    let [Effect::StartJob(spec)] = effects.as_slice() else {
        panic!()
    };
    assert_eq!(spec.sources, [a.join("sub/a")]);
    assert_eq!(spec.dest, Some(b.join("sub")));
    assert!(b.join("keep").exists());
}

#[test]
fn quick_view_archive_index_does_not_change_location() {
    use std::io::Write;
    let d = tempfile::tempdir().unwrap();
    let mut zip = zip::ZipWriter::new(fs::File::create(d.path().join("test.zip")).unwrap());
    zip.start_file("inside.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"secret").unwrap();
    zip.finish().unwrap();
    let mut s = state(d.path());
    key(&mut s, Down);
    press(&mut s, Char('v'), M::ALT);
    s.now += std::time::Duration::from_secs(1);
    wait(&mut s, "inside.txt");
    assert!(!screen(&s, 80).contains("secret"));
    assert_eq!(s.panels[0].cwd, d.path());
}

#[test]
fn bulk_rename_preview_and_confirmation() {
    let d = tempfile::tempdir().unwrap();
    for n in ["가.txt", "나.txt"] {
        fs::write(d.path().join(n), n).unwrap()
    }
    let mut s = state(d.path());
    key(&mut s, Down);
    key(&mut s, Insert);
    key(&mut s, Insert);
    key(&mut s, F(9));
    type_text(&mut s, "bulkrename");
    key(&mut s, Enter);
    press(&mut s, Char('u'), M::CONTROL);
    type_text(&mut s, "file_{003}.{ext}");
    assert!(screen(&s, 80).contains("file_002.txt"));
    key(&mut s, Enter);
    assert!(d.path().join("가.txt").exists());
    key(&mut s, Enter);
    let start = Instant::now();
    while update(&mut s, AppEvent::Tick).is_empty() {
        assert!(start.elapsed().as_secs() < 5);
        std::thread::sleep(std::time::Duration::from_millis(5))
    }
    assert_eq!(
        fs::read_to_string(d.path().join("file_001.txt")).unwrap(),
        "가.txt"
    );
    assert!(!d.path().join("나.txt").exists());
}

#[test]
fn disk_report_and_cancel_return_to_panel() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("data"), "abc").unwrap();
    let mut s = state(d.path());
    key(&mut s, F(9));
    type_text(&mut s, "diskusage");
    key(&mut s, Enter);
    wait(&mut s, "100%");
    key(&mut s, Esc);
    assert!(s.dialog.is_none());
}

fn palette(s: &mut AppState, action: &str) -> Vec<Effect> {
    key(s, F(9));
    type_text(s, action);
    key(s, Enter)
}
#[test]
fn new_panels_keys_completion_and_tabs() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("한글 예제"), "a").unwrap();
    let mut s = state(dir.path());
    let config = dir.path().join("settings.toml");
    s.config_path = Some(config.clone());
    palette(&mut s, "edit_keys");
    type_text(&mut s, "alt+g");
    assert!(matches!(
        key(&mut s, Enter).as_slice(),
        [Effect::ReloadConfig]
    ));
    assert!(
        sel::config::load(Some(&config))
            .config
            .user_keys
            .contains(&("alt+g".into(), "cursor_up".into()))
    );
    for mode in [1, 2, 0] {
        palette(&mut s, "cycle_layout");
        assert_eq!(s.layout, mode);
        assert!(screen(&s, 81).contains("한글"));
    }
    palette(&mut s, "size_unit");
    assert_eq!(s.panels[0].units, 1);
    type_text(&mut s, "cat 한");
    press(&mut s, Char('i'), M::ALT);
    wait(&mut s, "한글 예제");
    key(&mut s, Enter);
    assert!(s.cmdline.text.contains("한글 예제"));
    s.cmdline = Default::default();
    key(&mut s, Down);
    key(&mut s, Insert);
    for action in ["duplicate_tab", "close_tab", "reopen_tab"] {
        palette(&mut s, action);
        let p = &mut s.panels[0];
        assert!(p.loading);
        p.receive(
            p.load_gen,
            Ok(listing::list(dir.path(), p.sort, true).unwrap()),
        );
        assert_eq!(p.marked.len(), 1);
    }
    assert_eq!(s.tabs[0].current, 1);
}

#[test]
fn compare_can_queue_both_directions_but_never_delete() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(a.join("only-left"), "1").unwrap();
    fs::write(b.join("only-right"), "2").unwrap();
    let mut s = state(&a);
    s.panels[1].cwd = b.clone();
    palette(&mut s, "compare_dirs");
    wait(&mut s, "only-right");
    key(&mut s, Char('a'));
    key(&mut s, Enter);
    let e = key(&mut s, Char('y'));
    let [Effect::StartJob(first)] = e.as_slice() else {
        panic!()
    };
    assert_eq!(first.sources, [a.join("only-left")]);
    let (second, _) = s.transfers.queue.front().unwrap();
    assert_eq!(second.sources, [b.join("only-right")]);
    assert_eq!(second.kind, sel::ops::JobKind::Copy);
    assert!(matches!(
        key(&mut s, Char('p')).as_slice(),
        [Effect::PauseJob(true)]
    ));
    assert!(matches!(
        key(&mut s, Char('p')).as_slice(),
        [Effect::PauseJob(false)]
    ));
    key(&mut s, Delete);
    assert!(s.transfers.queue.is_empty());
}

#[test]
fn error_search_and_reconnect_keep_destination_visible() {
    let d = tempfile::tempdir().unwrap();
    let mut s = state(d.path());
    s.error_log = sel::error_log::ErrorLog::new(Some(d.path().join("logs")));
    s.error_log
        .record("sftp.connect", "guest@localhost:2222 — failed");
    s.error_log.record("command", "other-error");
    palette(&mut s, "error_search");
    wait(&mut s, "other-error");
    type_text(&mut s, "guest");
    assert!(!screen(&s, 80).contains("other-error"));
    press(&mut s, Char('r'), M::CONTROL);
    assert!(matches!(&s.dialog,Some(Dialog::Connect(m)) if m.query.text=="guest@localhost:2222"));
}

#[test]
fn recent_files_are_deduplicated_and_opened() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("example.txt");
    fs::write(&file, b"hello").unwrap();
    let mut s = state(d.path());
    s.bookmarks_path = Some(d.path().join("bookmarks.toml"));
    s.add_recent_file(&file);
    s.add_recent_file(&file);
    palette(&mut s, "recent_files");
    assert!(matches!(&s.dialog,Some(Dialog::Places(m)) if m.items.len()==1));
    assert!(matches!(key(&mut s,Enter).as_slice(),[Effect::OpenPager(p)] if p==&file));
}
