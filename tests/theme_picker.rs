use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::{AppState, Dialog, update},
    config::Settings,
    event::AppEvent,
    input::profile,
    ui::{
        self,
        theme::{BUILTINS, Theme},
    },
};
use std::{fs, path::Path};
fn state(path: &Path) -> AppState {
    let mut s = AppState::new(
        ["/".into(), "/".into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    s.config_path = Some(path.into());
    Settings::read(Some(path), Some("classic"), false)
        .unwrap()
        .apply(&mut s, false);
    update(&mut s, AppEvent::Input(Event::Resize(60, 12)));
    s
}
fn key(s: &mut AppState, key: KeyCode) {
    update(
        s,
        AppEvent::Input(Event::Key(KeyEvent::new(key, KeyModifiers::NONE))),
    );
}
fn palette(s: &mut AppState, q: &str) {
    key(s, Esc);
    key(s, Char('9'));
    for c in q.chars() {
        key(s, Char(c))
    }
    key(s, Enter)
}
fn selected(s: &AppState) -> &str {
    let Some(Dialog::Profile(menu)) = &s.dialog else {
        panic!("settings")
    };
    let picker = menu.themes.as_ref().unwrap();
    &picker.items[picker.selected].0
}
fn click(s: &mut AppState, row: u16) {
    update(
        s,
        AppEvent::Input(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 12,
            row,
            modifiers: KeyModifiers::NONE,
        })),
    );
}
#[test]
fn preview_cancel_persist_and_reload() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("config.toml");
    let original =
        "[general]\ntheme = 'default' # keep\n[viewer]\ntab_width = 7\n[theme.mine]\nbase='nord'\n";
    fs::write(&path, original).unwrap();
    let mut s = state(&path);
    let before = s.theme.clone();
    palette(&mut s, "settings");
    key(&mut s, Char('t'));
    key(&mut s, Home);
    key(&mut s, Down);
    assert_eq!(selected(&s), "dracula");
    let expected = if Theme::color_disabled() {
        Theme::mono()
    } else {
        Theme::builtin("dracula").unwrap()
    };
    assert_eq!(s.active_theme(), &expected);
    let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
    terminal.draw(|f| ui::draw(f, &s)).unwrap();
    assert_eq!(terminal.backend().buffer()[(2, 2)].symbol(), " ");
    assert_eq!(terminal.backend().buffer()[(3, 2)].symbol(), ">");
    key(&mut s, Esc);
    assert_eq!(s.active_theme(), &before);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    click(&mut s, 7);
    key(&mut s, Home);
    click(&mut s, 3);
    assert_eq!(selected(&s), "nord");
    click(&mut s, 10);
    assert!(s.dialog.is_none());
    assert_eq!(s.theme_name, "nord");
    assert_eq!(s.config.theme.as_deref(), Some("nord"));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        original.replace("'default'", "\"nord\"")
    );
    let mut reopened = state(&path);
    assert_eq!(reopened.config.viewer.tab_width, 7);
    assert_eq!(
        reopened.theme_name,
        std::env::var("SEL_THEME")
            .ok()
            .filter(|n| BUILTINS.contains(&n.as_str()))
            .as_deref()
            .unwrap_or("nord")
    );
    palette(&mut reopened, "테마");
    key(&mut reopened, Home);
    key(&mut reopened, PageDown);
    assert_eq!(selected(&reopened), BUILTINS[7]);
    key(&mut reopened, PageUp);
    assert_eq!(selected(&reopened), "default");
    key(&mut reopened, End);
    assert_eq!(selected(&reopened), "mine");
    key(&mut reopened, Enter);
    assert_eq!(reopened.theme_name, "mine");
    if !Theme::color_disabled() {
        assert_eq!(reopened.theme, Theme::builtin("nord").unwrap())
    }
}
#[test]
fn failed_save_restores_original() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("config");
    fs::write(&p, "[general]\ntheme='light'").unwrap();
    let mut s = state(&p);
    let before = s.theme.clone();
    palette(&mut s, "theme");
    key(&mut s, Home);
    key(&mut s, Down);
    fs::write(&p, "[broken").unwrap();
    key(&mut s, Enter);
    assert!(matches!(s.dialog, Some(Dialog::Error { .. })));
    assert_eq!(s.active_theme(), &before);
    assert_eq!(fs::read_to_string(p).unwrap(), "[broken");
}
