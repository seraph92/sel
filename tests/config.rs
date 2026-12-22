use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    action::Action::*,
    app::{AppState, Dialog, Effect, update},
    config::{self, Env, Settings},
    event::AppEvent,
    input::{
        keymap::{Input, Keymap},
        profile,
    },
    ui,
};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command, time::Duration};
use tempfile::tempdir;

fn read(path: &Path) -> Settings {
    Settings::read(Some(path), Some("classic"), false).unwrap()
}
fn feed(m: &mut Keymap, key: &str, empty: bool) -> Vec<Input> {
    m.feed(key.parse().unwrap(), Duration::ZERO, empty)
}
fn state() -> AppState {
    AppState::new(
        ["/".into(), "/".into()],
        profile::load(Some("classic".into())).unwrap(),
    )
}
fn draw(s: &AppState) -> Vec<String> {
    let mut t = Terminal::new(TestBackend::new(130, 40)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t.backend()
        .buffer()
        .content
        .chunks(130)
        .map(|row| row.iter().map(|c| c.symbol()).collect())
        .collect()
}
#[test]
fn paths_and_defaults() {
    let d = tempdir().unwrap();
    let mut env = Env {
        home: Some(d.path().into()),
        xdg: Some(d.path().join("xdg")),
        ..Default::default()
    };
    assert!(config::config_path(None, &env).is_none());
    assert!(config::load(None).warnings.is_empty());
    let home = d.path().join(".config/sel/config.toml");
    let xdg = d.path().join("xdg/sel/config.toml");
    for p in [&home, &xdg] {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "").unwrap();
        assert_eq!(config::config_path(None, &env).as_ref(), Some(p));
    }
    env.config = Some(d.path().join("explicit"));
    assert_eq!(config::config_path(None, &env), env.config);
    assert_eq!(config::config_path(Some(&home), &env), Some(home.clone()));
    assert!(read(env.config.as_ref().unwrap()).failed());
    let mut s = state();
    let before = draw(&s);
    read(&home).apply(&mut s, false);
    assert_eq!(draw(&s), before)
}
#[test]
fn partial_schema() {
    let d = tempdir().unwrap();
    let path = d.path().join("config");
    fs::write(&path,"[general]\nkeys='mac'\nambiguous_wide=true\nextra=3\n[typo]\n[commands]\nforce_color=false\ninteractive=['glow']\n[search]\nmax_results=-5\ncontent_max_bytes=24\n[history]\npersist=false\nmax_entries='글'").unwrap();
    let loaded = config::load(Some(&path));
    assert_eq!(loaded.warnings.len(), 4);
    let c = loaded.config;
    assert_eq!(c.keys_profile.as_deref(), Some("mac"));
    assert_eq!(c.ambiguous_wide, Some(true));
    assert_eq!(c.search.max_results, 10000);
    assert_eq!(c.search.content_max_bytes, 24);
    assert_eq!(c.commands.interactive, ["glow"]);
    assert!(!c.commands.force_color && !c.history.persist);
    assert_eq!(c.history.max_entries, 1000);
}
#[test]
fn key_protection() {
    let invalid = [
        "ctrl+o",
        "ctrl+c",
        "backspace",
        "ctrl+pageup",
        "tab",
        "esc",
        "enter",
        "up",
        "down",
        "home",
        "end",
        "pageup",
        "pagedown",
        "ctrl+i",
        "ctrl+m",
        "ctrl+h",
        "ctrl+j",
        "ctrl+[",
        "ctrl+",
    ];
    let mut user: Vec<_> = invalid
        .iter()
        .map(|k| (k.to_string(), "none".into()))
        .collect();
    user.extend([
        ("f10".into(), "edit".into()),
        ("f9".into(), "none".into()),
        ("ctrl+p".into(), "none".into()),
        ("f5".into(), "cpy".into()),
    ]);
    let (mut m, w) = profile::load(Some("classic".into()))
        .unwrap()
        .with_user(&user, &[("m".into(), "toggle_mark".into())]);
    assert_eq!(w.len(), invalid.len() + 3);
    assert!(w.iter().any(|i| i.message.contains("copy")));
    for (k, a) in [
        ("ctrl+o", ToggleOutput),
        ("f10", Edit),
        ("f5", Copy),
        ("m", ToggleMark),
    ] {
        assert_eq!(feed(&mut m, k, true), [Input::Action(a)])
    }
    assert_eq!(feed(&mut m, "m", false), [Input::Text('m')]);
    for (k, a) in [("9", OpenPalette), ("0", Quit)] {
        feed(&mut m, "esc", true);
        assert_eq!(feed(&mut m, k, true), [Input::Action(a)])
    }
}
#[test]
fn hint_snapshots() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    for (name, slots) in [
        (
            "classic",
            [
                "1도움말",
                "2찾기",
                "3보기",
                "4편집",
                "5복사",
                "6이동",
                "7새폴더",
                "8삭제",
                "9팔레트",
                "10종료",
            ],
        ),
        (
            "mac",
            [
                "^G도움말",
                "^F찾기",
                "^V보기",
                "^E편집",
                "^Y복사",
                "^X이동",
                "^N새폴더",
                "^K삭제",
                "^P팔레트",
                "^Q종료",
            ],
        ),
        (
            "remote",
            [
                "Esc1도움말",
                "2찾기",
                "F3보기",
                "F4편집",
                "^Y복사",
                "F6이동",
                "F7새폴더",
                "F8삭제",
                "^G팔레트",
                "F10종료",
            ],
        ),
    ] {
        let mut s = state();
        s.keymap = profile::load(Some(name.into())).unwrap();
        assert_eq!(s.keymap.hints, slots);
        let profile = format!("[{name}]");
        let width = 130 - sel::text::display_width(&profile);
        let expected = slots
            .iter()
            .enumerate()
            .map(|(i, h)| sel::text::pad_end(h, width / 10 + usize::from(i < width % 10)))
            .collect::<String>()
            + &profile;
        let mut t = Terminal::new(TestBackend::new(130, 40)).unwrap();
        t.draw(|f| ui::draw(f, &s)).unwrap();
        let mut x = 0;
        for (g, w) in sel::text::clusters(&expected) {
            assert_eq!(t.backend().buffer()[(x, 39)].symbol(), g);
            x += w as u16
        }
    }
    let old = Keymap::from_toml(
        "name='old'\n[keys]\n[hints]\nslots=['1도움말','2','3','4','5','6','7','8','9','10']",
    )
    .unwrap();
    assert_eq!(old.hints[0], "1도움말")
}
#[test]
fn reload_and_diagnostics() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let path = d.path().join("config");
    let mut s = state();
    fs::write(
        &path,
        "[keys]\nf5='none'\n'ctrl+y'='copy'\nf12='reload_config'",
    )
    .unwrap();
    read(&path).apply(&mut s, false);
    assert_eq!(s.keymap.hints[4], "^Y복사");
    assert_eq!(feed(&mut s.keymap, "f5", true), [Input::Unmapped]);
    for code in [KeyCode::F(1), KeyCode::F(9)] {
        update(
            &mut s,
            AppEvent::Input(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))),
        );
        assert!(
            draw(&s).iter().any(|line| line.contains("Copy")
                && line.contains("ctrl+y")
                && !line.contains("f5"))
        );
        s.dialog = None
    }
    assert!(matches!(
        update(
            &mut s,
            AppEvent::Input(Event::Key(KeyEvent::new(
                KeyCode::F(12),
                KeyModifiers::NONE
            )))
        )
        .as_slice(),
        [Effect::ReloadConfig]
    ));
    fs::write(&path, "[keys]\nf5='none'").unwrap();
    read(&path).apply(&mut s, true);
    assert_eq!(s.keymap.hints[4], "-");
    fs::write(&path, "[keys]\nf5=???").unwrap();
    read(&path).apply(&mut s, true);
    assert_eq!(s.keymap.hints[4], "-");
    assert!(
        matches!(s.dialog,Some(Dialog::Error{ref lines,..}) if lines.iter().any(|s|s.contains("2줄")))
    );
    let mut fresh = state();
    read(&path).apply(&mut fresh, false);
    assert_eq!(fresh.keymap.hints[4], "5복사");
    assert!(matches!(fresh.dialog, Some(Dialog::Error { .. })));
}
#[test]
fn cli_validation_and_init() {
    let d = tempdir().unwrap();
    let p = d.path().join("sel/config.toml");
    let run = |mode: &str| {
        Command::new(env!("CARGO_BIN_EXE_sel"))
            .env_remove("SEL_KEYS")
            .arg("--config")
            .arg(&p)
            .arg(mode)
            .output()
            .unwrap()
    };
    assert_eq!(run("--check-config").status.code(), Some(1));
    assert!(run("--init-config").status.success());
    assert_eq!(
        fs::metadata(&p).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert!(run("--check-config").status.success());
    fs::write(&p, "[keys]\nf1='cpy'").unwrap();
    assert!(!run("--init-config").status.success());
    let r = run("--check-config");
    assert!(r.status.success());
    assert!(String::from_utf8(r.stdout).unwrap().contains("copy"));
    fs::write(&p, "[keys").unwrap();
    assert_eq!(run("--check-config").status.code(), Some(1));
}

#[test]
fn theme_render_reload_and_priority() {
    use ratatui::style::{Color::*, Modifier};
    use ui::theme::Theme;
    // 테스트 프로세스의 환경을 바꾸지 않고 터미널 조건을 고정한다.
    if std::env::var_os("SEL_THEME_TEST_CHILD").is_none() {
        for env in ["", "mono"] {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact", "theme_render_reload_and_priority"])
                .env("SEL_THEME_TEST_CHILD", "1")
                .env_remove("NO_COLOR")
                .env_remove("SEL_THEME")
                .env("TERM", "xterm-256color")
                .env("COLORTERM", "24bit");
            if !env.is_empty() {
                cmd.env("SEL_THEME", env);
            }
            assert!(cmd.status().unwrap().success());
        }
        return;
    }
    let d = tempdir().unwrap();
    let path = d.path().join("config");
    fs::write(
        &path,
        r##"[general]
theme="mine"
[theme.mine]
base="parent"
panel.fg="red"
panel.bold=true
panel={fg="green",bg="#0b2a5b"}
[theme.parent]
base="light"
dir.fg=208
"##,
    )
    .unwrap();
    let settings = read(&path);
    assert!(
        settings.loaded.warnings.is_empty(),
        "{:?}",
        settings.loaded.warnings
    );
    if std::env::var_os("SEL_THEME").is_some() {
        assert_eq!(settings.theme, Theme::mono());
    } else {
        assert_eq!(settings.theme.panel.fg, Some(Green));
    }
    let mut s = state();
    Settings::read_with_theme(Some(&path), Some("classic"), false, Some("mine"))
        .unwrap()
        .apply(&mut s, false);
    assert_eq!(s.theme.dir.fg, Some(Indexed(208)));
    assert_eq!(s.theme.dialog, Theme::builtin("light").unwrap().dialog);
    let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
    t.draw(|f| ui::draw(f, &s)).unwrap();
    let cell = &t.backend().buffer()[(1, 4)];
    assert_eq!((cell.fg, cell.bg), (Green, Rgb(11, 42, 91)));
    assert!(cell.modifier.contains(Modifier::BOLD));
    fs::write(&path, "[theme.mine]\nbase='light'").unwrap();
    let reload =
        || Settings::read_with_theme(Some(&path), Some("classic"), false, Some("mine")).unwrap();
    reload().apply(&mut s, true);
    assert_eq!(s.theme, Theme::builtin("light").unwrap());
    fs::write(&path, "[theme.mine").unwrap();
    reload().apply(&mut s, true);
    assert_eq!(s.theme, Theme::builtin("light").unwrap());
}

#[test]
fn theme_invalid_items_and_contrast() {
    use ratatui::style::Modifier;
    use ui::theme::Theme;
    let d = tempdir().unwrap();
    let path = d.path().join("config");
    fs::write(&path,"[theme.bad]\npanel={fg='red',bg='red',bold=true}\ncursor_active={fg='black',bg=0}\ndialog={fg='blue',bg='blue'}\ndir={fg=256,bold=false}\nlink.bg='#ffaa'\nother.dim=true").unwrap();
    let loaded = config::load(Some(&path));
    let base = Theme::default();
    let (theme, issues) = Theme::from_spec(&loaded.config.themes[0], &base);
    assert_eq!(issues.len(), 6);
    assert_eq!(theme.panel, base.panel);
    assert_eq!(theme.dialog, base.dialog);
    assert_eq!(theme.cursor_active, base.cursor_active);
    assert_eq!(theme.dir.fg, base.dir.fg);
    assert!(!theme.dir.add_modifier.contains(Modifier::BOLD));
}
