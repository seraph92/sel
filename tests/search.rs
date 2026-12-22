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
    s
}
fn press(s: &mut AppState, k: KeyCode, m: M) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, m))))
}
fn key(s: &mut AppState, k: KeyCode) -> Vec<Effect> {
    press(s, k, M::NONE)
}
fn ctrl(s: &mut AppState, c: char) -> Vec<Effect> {
    press(s, Char(c), M::CONTROL)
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
#[test]
fn filter_navigation() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempfile::tempdir().unwrap();
    for name in ["보고서", "보고서 초안", "다른.rs", ".숨김"] {
        fs::write(d.path().join(name), "").unwrap()
    }
    let mut s = state(d.path());
    for q in ["보고 !초안", "ㅂㄱㅅ !초안", "*.rs"] {
        ctrl(&mut s, 's');
        type_text(&mut s, q);
        assert_eq!(s.panels[0].visible_len(), 2);
        assert_eq!(s.panels[0].entry(0).name, "..");
        key(&mut s, End);
        assert_eq!(s.panels[0].cursor, 1);
        key(&mut s, Esc);
        assert!(s.panels[0].filter.is_none());
    }
    ctrl(&mut s, 's');
    type_text(&mut s, "👨‍👩‍👧");
    assert!(screen(&s, 80).contains("일치하는 항목이 없습니다"));
    key(&mut s, Backspace);
    assert!(s.panels[0].filter.is_none());
    ctrl(&mut s, 's');
    type_text(&mut s, "보고");
    key(&mut s, Tab);
    assert_eq!(s.active, 1);
    assert!(!s.panels[0].editing());
    ctrl(&mut s, 's');
    type_text(&mut s, "다른");
    key(&mut s, Enter);
    assert_eq!(s.panels[1].visible_len(), 2);
    assert_eq!(s.panels[0].visible_len(), 3);
    key(&mut s, Home);
    key(&mut s, Enter);
    assert!(s.panels[1].filter.is_none());
}
#[test]
fn concealed_copy() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempfile::tempdir().unwrap();
    for name in ["보고서", "가려진 파일"] {
        fs::write(d.path().join(name), "").unwrap()
    }
    let mut s = state(d.path());
    key(&mut s, Down);
    ctrl(&mut s, 't');
    ctrl(&mut s, 's');
    type_text(&mut s, "보고");
    for w in [60, 81, 120] {
        let snapshot = screen(&s, w);
        assert!(snapshot.contains(" 필터: 보고▏ (1/2) "));
        assert!(snapshot.contains("선택 1개 중 1개 가려짐"));
    }
    key(&mut s, Enter);
    for n in [5, 6, 8] {
        key(&mut s, F(n));
        let snapshot = screen(&s, 100);
        assert!(
            snapshot.contains("가려진 항목 포함") && snapshot.contains("가려진 파일"),
            "{snapshot}"
        );
        key(&mut s, Esc);
    }
}
#[test]
fn concealed_copy_confirmation_and_empty_query() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempfile::tempdir().unwrap();
    for name in ["보고서", "가려진 파일"] {
        fs::write(d.path().join(name), "").unwrap()
    }
    let mut s = state(d.path());
    key(&mut s, Down);
    ctrl(&mut s, 't');
    ctrl(&mut s, 's');
    type_text(&mut s, "보고");
    key(&mut s, Enter);
    // 복사 대상 입력 후 두 번째 확인 단계에서도 안내가 보여야 한다.
    key(&mut s, F(5));
    key(&mut s, Enter);
    assert!(matches!(s.dialog, Some(Dialog::Confirm { .. })));
    let snapshot = screen(&s, 100);
    assert!(
        snapshot.contains("복사하시겠습니까?") && snapshot.contains("가려진 항목 포함"),
        "{snapshot}"
    );
    key(&mut s, Esc);
    // 가려진 마크가 없으면 줄이 없다.
    s.panels[0].marked.clear();
    s.panels[0].marked_bytes = 0;
    key(&mut s, F(5));
    key(&mut s, Enter);
    assert!(!screen(&s, 100).contains("가려진 항목 포함"));
    key(&mut s, Esc);
    // B3: 질의를 모두 지우면 필터가 종료된다.
    s.panels[0].clear_filter();
    ctrl(&mut s, 's');
    type_text(&mut s, "ab");
    assert!(s.panels[0].filter.is_some());
    key(&mut s, Backspace);
    assert!(s.panels[0].filter.is_some());
    key(&mut s, Backspace);
    assert!(s.panels[0].filter.is_none());
}
#[test]
fn filter_perf() {
    let d = tempfile::tempdir().unwrap();
    fs::write(d.path().join("test"), "").unwrap();
    let mut s = state(d.path());
    let p = &mut s.panels[0];
    let mut entries = std::mem::take(&mut p.source);
    entries.truncate(1);
    use sel::fs::entry::{Entry, EntryKind};
    entries.extend((0..50000).map(|i| {
        let display = format!("보고서-{i:05}.txt");
        Entry {
            name: display.clone().into(),
            display,
            kind: EntryKind::File,
            size: 0,
            modified: None,
            mode: 0,
            is_exec: false,
            uid: 0,
            gid: 0,
            target: None,
        }
    }));
    p.set_source(entries);
    ctrl(&mut s, 's');
    for c in "ㅂㄱㅅ".chars() {
        let start = Instant::now();
        key(&mut s, Char(c));
        eprintln!("필터 {c} {:?}", start.elapsed());
        assert_eq!(s.panels[0].visible_len(), 50001)
    }
}

use sel::search::{self, FindEvent, FindMode, FindSpec};
use std::{os::unix::fs::symlink, sync::mpsc, time::Duration};
fn spec(path: &Path, q: &str) -> FindSpec {
    FindSpec {
        root: path.into(),
        query: q.into(),
        mode: FindMode::Name,
        include_hidden: false,
        exclude_dirs: vec![".git".into(), "node_modules".into()],
        max_results: 10000,
        content_max_bytes: 8192,
    }
}
fn run(spec: FindSpec) -> FindState {
    let mut s = state(&spec.root);
    key(&mut s, F(2));
    if spec.mode == FindMode::Content {
        key(&mut s, Tab);
    }
    type_text(&mut s, &spec.query);
    s.now = Duration::from_millis(120);
    let effects = update(&mut s, AppEvent::Tick);
    let [Effect::StartFind { id, .. }] = effects.as_slice() else {
        panic!()
    };
    let (tx, rx) = mpsc::channel();
    let _worker = search::spawn(spec, tx, *id);
    while let Ok(event) = rx.recv_timeout(Duration::from_secs(2)) {
        update(&mut s, event);
    }
    let Some(Dialog::Find(d)) = s.dialog else {
        panic!()
    };
    assert!(!d.running);
    d
}
#[test]
fn tree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for sub in ["문서 모음", ".숨김", ".git", "node_modules"] {
        fs::create_dir(root.join(sub)).unwrap();
        fs::write(root.join(sub).join("보고서.txt"), "").unwrap()
    }
    symlink(root, root.join("보고서 링크")).unwrap();
    let mut cfg = spec(root, "ㅂㄱㅅ");
    let d = run(cfg.clone());
    assert_eq!(d.results.len(), 2);
    assert!(
        d.results
            .iter()
            .any(|h| h.rel == Path::new("문서 모음/보고서.txt"))
    );
    cfg.include_hidden = true;
    assert_eq!(run(cfg.clone()).results.len(), 3);
    cfg.exclude_dirs.clear();
    assert_eq!(run(cfg.clone()).results.len(), 5);
    cfg.max_results = 2;
    let d = run(cfg);
    assert!(d.truncated);
    assert_eq!(d.results.len(), 2);
    assert_eq!(run(spec(root, "모음/보고")).results.len(), 1);
}
#[test]
fn debounce_and_cancel() {
    let d = tempfile::tempdir().unwrap();
    let mut s = state(d.path());
    key(&mut s, F(2));
    type_text(&mut s, "보고");
    s.now = Duration::from_millis(119);
    assert!(update(&mut s, AppEvent::Tick).is_empty());
    s.now += Duration::from_millis(1);
    let effects = update(&mut s, AppEvent::Tick);
    let [Effect::StartFind { id, .. }] = effects.as_slice() else {
        panic!()
    };
    assert!(matches!(key(&mut s,Backspace).as_slice(),[Effect::CancelFind{id:old}] if old==id));
    ctrl(&mut s, 'b');
    ctrl(&mut s, 'e');
    s.now += Duration::from_millis(120);
    let effects = update(&mut s, AppEvent::Tick);
    assert!(
        matches!(effects.as_slice(),[Effect::StartFind{spec,..}] if spec.include_hidden&&spec.exclude_dirs.is_empty()&&spec.query=="보")
    );
    update(
        &mut s,
        AppEvent::Find {
            id: *id,
            event: FindEvent::Progress { scanned: 99 },
        },
    );
    let Some(Dialog::Find(dialog)) = &s.dialog else {
        panic!()
    };
    assert_eq!(dialog.scanned, 0);
    assert!(matches!(
        key(&mut s, Esc).as_slice(),
        [Effect::CancelFind { .. }]
    ));
}
fn cancel_worker(cfg: FindSpec) {
    let (tx, rx) = mpsc::channel();
    let handle = search::spawn(cfg, tx, 42);
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let start = Instant::now();
    handle.cancel();
    while !handle.is_finished() {
        assert!(start.elapsed() < Duration::from_millis(100));
        std::thread::yield_now()
    }
    eprintln!("워커 취소 {:?}", start.elapsed());
}
#[test]
fn cancel_tree() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..3000 {
        fs::write(d.path().join(format!("보고서{i}")), "").unwrap()
    }
    cancel_worker(spec(d.path(), "보고"))
}
#[test]
fn result_focus() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempfile::tempdir().unwrap();
    let sub = d.path().join("긴 디렉터리 이름".repeat(6));
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("보고서"), "").unwrap();
    let mut s = state(d.path());
    for q in ["긴", "보고", "보고"] {
        ctrl(&mut s, 's');
        type_text(&mut s, "없음");
        key(&mut s, Enter);
        let dialog = run(spec(d.path(), q));
        s.dialog = Some(Dialog::Find(dialog));
        assert!(screen(&s, 60).contains("…"));
        if s.panels[0].cwd == sub {
            fs::remove_dir_all(&sub).unwrap()
        }
        let effects = key(&mut s, Enter);
        let [Effect::LoadDir { path, r#gen, .. }] = effects.as_slice() else {
            panic!()
        };
        let p = &mut s.panels[0];
        assert!(p.filter.is_none());
        p.receive(*r#gen, Ok(listing::list(path, p.sort, true).unwrap()));
        if !sub.exists() {
            assert_eq!(p.cwd, d.path());
            assert!(s.status.as_ref().unwrap().0.contains("사라져"))
        } else if q == "긴" {
            assert_eq!(p.entry(p.cursor).name, sub.file_name().unwrap())
        } else {
            assert_eq!(p.cwd, sub);
            assert_eq!(p.entry(p.cursor).name, "보고서")
        }
    }
}

#[test]
fn content_rules() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    fs::write(root.join("기록"), "보고\n완료\n보고 완료\r\n".repeat(24)).unwrap();
    fs::write(root.join("큰 파일"), "보고 완료".repeat(1000)).unwrap();
    let mut broken = vec![0xff, 0xfe];
    broken.extend("보고 완료".as_bytes());
    fs::write(root.join("깨짐"), broken).unwrap();
    let mut binary = b"".to_vec();
    binary.extend("보고 완료\n".as_bytes());
    binary.resize(8191, b'A');
    binary.push(0);
    fs::write(root.join("바이너리"), binary).unwrap();
    symlink(root.join("기록"), root.join("링크")).unwrap();
    let mut cfg = spec(root, "보고 완료");
    cfg.mode = FindMode::Content;
    let result = run(cfg);
    assert_eq!(result.mode, FindMode::Content);
    assert_eq!(result.binary, 1);
    assert_eq!(result.results.len(), 21);
    let mut count = 0;
    for item in result.results {
        let (number, snippet) = item.line.unwrap();
        if item.rel == Path::new("기록") {
            count += 1;
            assert_eq!(number, 3 * count);
            assert_eq!(snippet, "보고 완료");
        } else {
            assert_eq!(item.rel, Path::new("깨짐"));
            assert!(snippet.contains('�'))
        }
    }
    assert_eq!(count, 20)
}
#[test]
fn content_window() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("한글 자료.txt");
    fs::write(
        &path,
        format!("열기\n{}보고서{}", "가족👨‍👩‍👧".repeat(50), "뒤".repeat(100)),
    )
    .unwrap();
    let mut cfg = spec(d.path(), "ㅂㄱㅅ");
    cfg.mode = FindMode::Content;
    let dialog = run(cfg);
    let (number, line) = dialog.results[0].line.as_ref().unwrap();
    assert_eq!(*number, 2);
    assert!(display_width(line) <= 80 && line.contains("보고서"));
    let mut s = state(d.path());
    s.dialog = Some(Dialog::Find(dialog));
    s.theme = ui::theme::Theme::default();
    for width in [60, 79, 100, 160] {
        let snapshot = screen(&s, width);
        let row = snapshot
            .lines()
            .find(|row| row.contains("자료.txt:2:"))
            .unwrap();
        assert!(row.contains("보고서"), "{row}");
    }
    let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
    t.draw(|f| ui::draw(f, &s)).unwrap();
    assert!(
        t.backend()
            .buffer()
            .content
            .iter()
            .any(|c| c.symbol() == "보" && Some(c.fg) == s.theme.match_highlight.fg)
    );
    key(&mut s, Enter);
    assert_eq!(s.panels[0].focus.as_deref(), path.file_name())
}
#[test]
fn cancel_content() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..1000 {
        fs::write(d.path().join(format!("파일{i}")), "보고\n".repeat(200)).unwrap()
    }
    let mut cfg = spec(d.path(), "보고");
    cfg.mode = FindMode::Content;
    cancel_worker(cfg)
}
