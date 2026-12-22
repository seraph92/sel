use ratatui::{Terminal, backend::TestBackend};
use sel::{app::*, fs::listing, text::display_width, ui};
#[test]
fn snapshot() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let dir = tempfile::tempdir().unwrap();
    for name in ["한", "a한글👨‍👩‍👧é🙂보고서.txt", ".숨김"] {
        std::fs::write(dir.path().join(name), "").unwrap()
    }
    let mut p = PanelState::default();
    p.load(0, dir.path().into());
    assert!(!p.receive(0, Err("오래된 결과".into())));
    assert!(p.receive(
        1,
        listing::list(dir.path(), p.sort, false).map_err(|e| e.to_string())
    ));
    assert_eq!(p.visible_len(), 3);
    assert_eq!(p.entry(2).display, "한");
    for width in 30..=100 {
        let mut t = Terminal::new(TestBackend::new(width, 10)).unwrap();
        t.draw(|f| ui::panel::draw(f, f.area(), &p, true, &ui::theme::Theme::for_terminal()))
            .unwrap();
        let b = t.backend().buffer();
        for y in 0..10 {
            let mut x = 0;
            let mut row = String::new();
            while x < width {
                let s = b[(x, y)].symbol();
                row.push_str(s);
                x += display_width(s).max(1) as u16
            }
            assert_eq!(display_width(&row), width.into());
            if y == 1 {
                assert_eq!(row.contains("권한"), width >= 52);
                assert_eq!(row.contains("수정"), width >= 38)
            }
            if y == 3 {
                assert!(row.starts_with("│a한글👨‍👩‍👧é🙂"));
                assert!(row.ends_with("│"))
            }
        }
    }
}
