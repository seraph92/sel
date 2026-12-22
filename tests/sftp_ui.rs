//! 접속 대화상자·`cd sftp://`·연결 끊기·설정(`[remote]`, 즐겨찾기) 시험. 네트워크가 필요 없다.
#[allow(dead_code)]
#[path = "common/memvfs.rs"]
mod memvfs;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use memvfs::MemVfs;
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::*,
    config::{self, Bookmark},
    event::AppEvent,
    input::profile,
    sftp::Target,
    ui,
    vfs::{Location, VfsKind, VfsRef},
};
use std::{fs, path::PathBuf};
use tempfile::tempdir;

fn state() -> AppState {
    let mut s = AppState::new(
        ["/tmp".into(), "/tmp".into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut s, AppEvent::Input(Event::Resize(100, 30)));
    s
}
fn press(s: &mut AppState, k: KeyCode, m: M) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, m))))
}
fn key(s: &mut AppState, k: KeyCode) -> Vec<Effect> {
    press(s, k, M::NONE)
}
fn type_text(s: &mut AppState, text: &str) {
    for c in text.chars() {
        key(s, KeyCode::Char(c));
    }
}
fn status(s: &AppState) -> String {
    s.status
        .as_ref()
        .map(|(m, _)| m.clone())
        .unwrap_or_default()
}
fn bookmark(name: &str, target: &str, path: Option<&str>) -> Bookmark {
    let mut t = Target::parse(target).unwrap();
    t.path = path.map(PathBuf::from);
    Bookmark {
        name: name.into(),
        target: t,
        identity: Some("/home/me/.ssh/id_dev".into()),
    }
}
fn screen(s: &AppState) -> String {
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t.backend()
        .buffer()
        .content
        .chunks(100)
        .map(|r| r.iter().map(|c| c.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
        // 넓은 글자 뒤의 빈 칸 때문에 공백을 모두 지우고 비교한다.
        .split_whitespace()
        .collect()
}
fn connect_effect(e: Vec<Effect>) -> (usize, sel::sftp::ConnectSpec) {
    match e.into_iter().next() {
        Some(Effect::Connect { panel, spec, .. }) => (panel, spec),
        _ => panic!("Connect 효과가 아닙니다"),
    }
}

#[test]
fn ctrl_k_opens_the_menu_and_bookmarks_filter_by_initials() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    s.config.bookmarks = vec![
        bookmark("개발 서버", "me@dev.example.com:2222", Some("/srv/앱 폴더")),
        bookmark("백업 NAS", "nas", None),
    ];
    press(&mut s, KeyCode::Char('c'), M::ALT);
    assert!(matches!(s.dialog, Some(Dialog::Connect(_))));
    let text = screen(&s);
    assert!(
        text.contains("개발서버") && text.contains("백업NAS"),
        "{text}"
    );
    assert!(text.contains("me@dev.example.com:2222"));
    type_text(&mut s, "ㄱㅂ");
    let text = screen(&s);
    assert!(
        text.contains("개발서버") && !text.contains("백업NAS"),
        "{text}"
    );
    let (panel, spec) = connect_effect(key(&mut s, KeyCode::Enter));
    assert_eq!(panel, 0);
    assert_eq!(spec.target.host, "dev.example.com");
    assert_eq!(spec.target.port, Some(2222));
    assert_eq!(
        spec.target.path.as_deref(),
        Some(std::path::Path::new("/srv/앱 폴더"))
    );
    assert_eq!(
        spec.identity.as_deref(),
        Some(std::path::Path::new("/home/me/.ssh/id_dev"))
    );
    assert!(s.dialog.is_none());
    let p = &s.panels[0];
    assert!(p.loading && p.open_cancel.is_some());
    assert!(screen(&s).contains("접속중"));
    assert!(screen(&s).contains("me@dev.example.com:2222"));
}

#[test]
fn typed_target_connects_and_invalid_input_never_leaves_the_dialog_as_an_effect() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    key(&mut s, KeyCode::F(9));
    type_text(&mut s, "connect");
    key(&mut s, KeyCode::Enter);
    assert!(
        matches!(s.dialog, Some(Dialog::Connect(_))),
        "팔레트로도 열린다"
    );
    type_text(&mut s, "-oProxyCommand=touch");
    assert!(key(&mut s, KeyCode::Enter).is_empty());
    assert!(
        matches!(s.dialog, Some(Dialog::Connect(_))),
        "대화상자 유지"
    );
    assert_eq!(status(&s), "접속 대상 형식이 올바르지 않습니다");
    assert!(!s.panels[0].loading);
    // 지우고 올바른 값
    for _ in 0.."-oProxyCommand=touch".chars().count() {
        key(&mut s, KeyCode::Backspace);
    }
    type_text(&mut s, "user@host.example:2200/한글 폴더/x");
    let (_, spec) = connect_effect(key(&mut s, KeyCode::Enter));
    assert_eq!(spec.target.user.as_deref(), Some("user"));
    assert_eq!(
        spec.target.path.as_deref(),
        Some(std::path::Path::new("/한글 폴더/x"))
    );
    assert!(spec.identity.is_none());
}

#[test]
fn typed_input_wins_unless_the_list_was_picked() {
    let mut s = state();
    s.config.bookmarks = vec![bookmark("dev", "me@dev.example.com", None)];
    press(&mut s, KeyCode::Char('c'), M::ALT);
    type_text(&mut s, "dev");
    let (_, spec) = connect_effect(key(&mut s, KeyCode::Enter));
    assert_eq!(
        spec.target.host, "dev",
        "입력이 대상 형식이면 입력값(ssh 별칭)"
    );
    assert!(spec.identity.is_none());
    let mut s = state();
    s.config.bookmarks = vec![bookmark("dev", "me@dev.example.com", None)];
    press(&mut s, KeyCode::Char('c'), M::ALT);
    type_text(&mut s, "dev");
    key(&mut s, KeyCode::Down);
    let (_, spec) = connect_effect(key(&mut s, KeyCode::Enter));
    assert_eq!(
        spec.target.host, "dev.example.com",
        "목록을 직접 고르면 즐겨찾기"
    );
    // 입력이 비어 있으면 목록의 첫 항목
    let mut s = state();
    s.config.bookmarks = vec![bookmark("dev", "me@dev.example.com", None)];
    press(&mut s, KeyCode::Char('c'), M::ALT);
    let (_, spec) = connect_effect(key(&mut s, KeyCode::Enter));
    assert_eq!(spec.target.host, "dev.example.com");
    // Esc로 닫으면 효과 없음
    let mut s = state();
    press(&mut s, KeyCode::Char('c'), M::ALT);
    type_text(&mut s, "host");
    assert!(key(&mut s, KeyCode::Esc).is_empty());
    assert!(s.dialog.is_none());
}

#[test]
fn recent_hosts_persist_and_reconnect() {
    let dir = tempfile::tempdir().unwrap();
    let recent_file = dir.path().join("recent_hosts");
    let mut s = state();
    s.set_recent_hosts_path(Some(recent_file.clone()));

    // 접속 실패는 최근 목록에 기록되지 않는다.
    press(&mut s, KeyCode::Char('c'), M::ALT);
    type_text(&mut s, "bad@example.com:2222/nope");
    let eff = key(&mut s, KeyCode::Enter);
    let r#gen = match eff.as_slice() {
        [Effect::Connect { r#gen, .. }] => *r#gen,
        _ => panic!("Connect 효과가 아닙니다"),
    };
    update(
        &mut s,
        AppEvent::Opened {
            panel: 0,
            r#gen,
            result: Err("connection refused".into()),
            note: None,
        },
    );
    assert!(s.recent_hosts.is_empty());

    // 접속 성공 시에만 최근 목록에 기록된다.
    press(&mut s, KeyCode::Char('c'), M::ALT);
    type_text(&mut s, "dev@example.com:2222/srv");
    let eff = key(&mut s, KeyCode::Enter);
    let r#gen = match eff.as_slice() {
        [Effect::Connect { r#gen, .. }] => *r#gen,
        _ => panic!("Connect 효과가 아닙니다"),
    };
    update(
        &mut s,
        AppEvent::Opened {
            panel: 0,
            r#gen,
            result: Ok((sel::vfs::VfsRef::local(), PathBuf::from("/"))),
            note: None,
        },
    );
    assert_eq!(s.recent_hosts, vec!["dev@example.com:2222/srv"]);

    // 새 세션에서 파일로부터 다시 읽히고 Alt+C 목록에 표시됨
    let mut s2 = state();
    s2.set_recent_hosts_path(Some(recent_file.clone()));
    assert_eq!(
        s2.connect_entries(""),
        vec![sel::app::ConnectEntry::Recent(
            "dev@example.com:2222/srv".into()
        )]
    );
    press(&mut s2, KeyCode::Char('c'), M::ALT);
    key(&mut s2, KeyCode::Down);
    let eff = key(&mut s2, KeyCode::Enter);
    assert!(eff.iter().any(|e| matches!(e, Effect::Connect { .. })));

    // Delete로 최근 접속 항목 제거 및 파일 반영
    press(&mut s2, KeyCode::Char('c'), M::ALT);
    key(&mut s2, KeyCode::Delete);
    assert!(s2.recent_hosts.is_empty());
    assert_eq!(std::fs::read_to_string(&recent_file).unwrap(), "");

    // Alt+B로 직접 입력한 대상을 즐겨찾기에 바로 추가하고 설정 파일에 저장
    let cfg = dir.path().join("config.toml");
    s2.config_path = Some(cfg.clone());
    type_text(&mut s2, "dev@example.com:2222/srv");
    press(&mut s2, KeyCode::Char('b'), M::ALT);
    assert_eq!(s2.config.bookmarks.len(), 1);
    assert_eq!(
        s2.config.bookmarks[0].target.display(),
        "dev@example.com:2222"
    );
    let saved = std::fs::read_to_string(&cfg).unwrap();
    assert!(saved.contains("[[remote.bookmarks]]"));
    assert!(saved.contains("dev@example.com:2222"));
    assert!(saved.contains("path = \"/srv\""));
    // 즐겨찾기와 중복된 최근 항목은 목록에서 중복 표시하지 않는다.
    assert_eq!(s2.connect_entries("").len(), 1);
    assert!(matches!(
        s2.connect_entries("")[0],
        sel::app::ConnectEntry::Bookmark(0)
    ));

    // Alt+R로 즐겨찾기 이름 변경 및 설정 파일 반영
    press(&mut s2, KeyCode::Char('r'), M::ALT);
    for _ in 0..30 {
        key(&mut s2, KeyCode::Backspace);
    }
    type_text(&mut s2, "운영 서버");
    key(&mut s2, KeyCode::Enter);
    assert_eq!(s2.config.bookmarks[0].name, "운영 서버");
    let renamed = std::fs::read_to_string(&cfg).unwrap();
    assert!(renamed.contains("name = \"운영 서버\""));

    // Delete로 즐겨찾기 삭제 및 설정 파일 반영
    key(&mut s2, KeyCode::Delete);
    assert!(s2.config.bookmarks.is_empty());
    let after_del = std::fs::read_to_string(&cfg).unwrap();
    assert!(!after_del.contains("[[remote.bookmarks]]"));
}

#[test]
fn cd_sftp_connects_and_rejects_bad_targets() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    type_text(&mut s, "cd sftp://me@srv.example:2022/home/me");
    let (panel, spec) = connect_effect(key(&mut s, KeyCode::Enter));
    assert_eq!(panel, 0);
    assert_eq!(spec.target.display(), "me@srv.example:2022");
    assert_eq!(
        spec.target.path.as_deref(),
        Some(std::path::Path::new("/home/me"))
    );
    // ssh:// 도 허용
    let mut s = state();
    type_text(&mut s, "cd ssh://srv");
    connect_effect(key(&mut s, KeyCode::Enter));
    // 잘못된 대상: 효과 없음 + 안내
    for bad in [
        "cd sftp://-oProxyCommand=x@host",
        "cd sftp://-v@host",
        "cd sftp://",
        "cd sftp://a@@b",
    ] {
        let mut s = state();
        type_text(&mut s, bad);
        assert!(key(&mut s, KeyCode::Enter).is_empty(), "{bad}");
        assert_eq!(status(&s), "접속 대상 형식이 올바르지 않습니다", "{bad}");
        assert!(!s.panels[0].loading);
    }
}

#[test]
fn esc_cancels_a_pending_connection_and_late_results_are_ignored() {
    let mut s = state();
    type_text(&mut s, "cd sftp://host");
    let e = key(&mut s, KeyCode::Enter);
    let Some(Effect::Connect { r#gen, .. }) = e.first() else {
        panic!()
    };
    let g = *r#gen;
    let token = s.panels[0].open_cancel.clone().unwrap();
    assert!(!token.is_cancelled());
    key(&mut s, KeyCode::Esc);
    assert!(token.is_cancelled(), "접속 워커가 볼 취소 토큰");
    assert!(!s.panels[0].loading && s.panels[0].open_cancel.is_none());
    assert!(s.panels[0].connecting.is_none());
    // 늦게 도착한 성공 결과는 무시한다(위치 불변)
    let m = MemVfs::new(VfsKind::Remote, 5, "x");
    let before = s.panels[0].cwd.clone();
    let e = update(
        &mut s,
        AppEvent::Opened {
            panel: 0,
            r#gen: g,
            result: Ok((m.vref(), "/".into())),
            note: None,
        },
    );
    assert!(e.is_empty());
    assert_eq!(s.panels[0].cwd, before);
}

#[test]
fn opened_success_loads_remote_and_failure_reports_message() {
    let mut s = state();
    type_text(&mut s, "cd sftp://host");
    let e = key(&mut s, KeyCode::Enter);
    let Some(Effect::Connect { r#gen, .. }) = e.first() else {
        panic!()
    };
    let g = *r#gen;
    let m = MemVfs::new(VfsKind::Remote, 6, "user@host");
    let e = update(
        &mut s,
        AppEvent::Opened {
            panel: 0,
            r#gen: g,
            result: Ok((m.vref(), "/home".into())),
            note: None,
        },
    );
    assert!(matches!(e.as_slice(), [Effect::LoadDir { panel: 0, .. }]));
    assert!(s.panels[0].connecting.is_none());
    assert_eq!(s.panels[0].pending_vfs.kind(), VfsKind::Remote);
    // 실패
    let mut s = state();
    type_text(&mut s, "cd sftp://host");
    let e = key(&mut s, KeyCode::Enter);
    let Some(Effect::Connect { r#gen, .. }) = e.first() else {
        panic!()
    };
    let g = *r#gen;
    update(
        &mut s,
        AppEvent::Opened {
            panel: 0,
            r#gen: g,
            result: Err("호스트 이름을 찾을 수 없습니다".into()),
            note: None,
        },
    );
    assert_eq!(status(&s), "호스트 이름을 찾을 수 없습니다");
    assert!(!s.panels[0].loading);
    assert_eq!(s.panels[0].cwd, PathBuf::from("/tmp"));
}

fn on_remote(s: &mut AppState, panel: usize, m: &MemVfs, path: &str) {
    s.panels[panel].set_location(Location {
        vfs: m.vref(),
        path: path.into(),
    });
}

#[test]
fn disconnect_returns_every_panel_using_the_connection_to_its_last_local_dir() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    s.panels[0].last_local = "/var".into();
    s.panels[1].last_local = "/usr".into();
    let m = MemVfs::new(VfsKind::Remote, 7, "user@host");
    let other = MemVfs::new(VfsKind::Remote, 8, "other@host");
    on_remote(&mut s, 0, &m, "/a");
    on_remote(&mut s, 1, &m, "/b");
    s.panels[0].last_local = "/var".into();
    s.panels[1].last_local = "/usr".into();
    key(&mut s, KeyCode::F(9));
    type_text(&mut s, "disconnect");
    let e = key(&mut s, KeyCode::Enter);
    assert!(matches!(e[0], Effect::Disconnect { id } if id == m.vref().id));
    let loads: Vec<_> = e
        .iter()
        .filter_map(|e| match e {
            Effect::LoadDir { panel, path, .. } => Some((*panel, path.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(loads, [(0, "/var".into()), (1, "/usr".into())]);
    assert!(s.panels.iter().all(|p| p.pending_vfs.is_local()));
    // 다른 연결을 쓰는 패널은 건드리지 않는다
    let mut s = state();
    on_remote(&mut s, 0, &m, "/a");
    on_remote(&mut s, 1, &other, "/b");
    key(&mut s, KeyCode::F(9));
    type_text(&mut s, "disconnect");
    let e = key(&mut s, KeyCode::Enter);
    assert_eq!(
        e.iter()
            .filter(|e| matches!(e, Effect::LoadDir { .. }))
            .count(),
        1
    );
    assert_eq!(s.panels[1].vfs.kind(), VfsKind::Remote);
    // 원격이 아니면 안내만
    let mut s = state();
    key(&mut s, KeyCode::F(9));
    type_text(&mut s, "disconnect");
    assert!(key(&mut s, KeyCode::Enter).is_empty());
    assert_eq!(status(&s), "원격에 연결되어 있지 않습니다");
}

#[test]
fn remote_write_actions_say_the_connection_is_read_only() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    let m = MemVfs::new(VfsKind::Remote, 9, "user@host");
    m.read_only();
    on_remote(&mut s, 0, &m, "/s");
    let msg = sel::vfs::msg::readonly(VfsKind::Remote);
    assert!(msg.contains("읽기 전용 연결"));
    for (k, m_) in [
        (KeyCode::F(8), M::NONE),
        (KeyCode::F(7), M::NONE),
        (KeyCode::F(6), M::SHIFT),
    ] {
        s.status = None;
        press(&mut s, k, m_);
        assert!(s.dialog.is_none());
        assert_eq!(status(&s), msg, "{k:?}");
    }
    // 로컬에서 원격으로의 복사
    let mut s = state();
    on_remote(&mut s, 1, &m, "/s");
    key(&mut s, KeyCode::F(5));
    assert!(s.dialog.is_none());
    assert_eq!(status(&s), sel::vfs::msg::COPY_TO_READONLY);
}

fn write_cfg(text: &str) -> (tempfile::TempDir, PathBuf) {
    let d = tempdir().unwrap();
    let p = d.path().join("c.toml");
    fs::write(&p, text).unwrap();
    (d, p)
}

#[test]
fn remote_settings_and_bookmarks_parse_with_per_item_warnings() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let (_d, p) = write_cfg(
        r#"
[remote]
connect_timeout_secs = 7
request_timeout_secs = 40
read_chunk_kib = 64
inflight = 16
max_entries = 1234
ssh_config = "/tmp/ssh_cfg"

[[remote.bookmarks]]
name = "개발 서버"
target = "seraph@dev.example.com:22"
path = "/home/seraph/work space"
identity = "/keys/id_ed25519"

[[remote.bookmarks]]
name = "별칭"
target = "myalias"

[[remote.bookmarks]]
name = "나쁨"
target = "-oProxyCommand=x"

[[remote.bookmarks]]
name = "개발 서버"
target = "second.example.com"

[[remote.bookmarks]]
name = "비밀"
target = "host"
password = "hunter2"

[[remote.bookmarks]]
target = "no-name"
"#,
    );
    let l = config::load(Some(&p));
    let r = &l.config.remote;
    assert_eq!(
        (
            r.connect_timeout_secs,
            r.request_timeout_secs,
            r.read_chunk_kib,
            r.inflight,
            r.max_entries
        ),
        (7, 40, 64, 16, 1234)
    );
    assert_eq!(
        r.ssh_config.as_deref(),
        Some(std::path::Path::new("/tmp/ssh_cfg"))
    );
    let names: Vec<_> = l.config.bookmarks.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        ["별칭", "개발 서버", "비밀"],
        "중복은 마지막 유지, 잘못된 대상은 무시"
    );
    let dev = &l.config.bookmarks[1];
    assert_eq!(dev.target.host, "second.example.com");
    let lines: Vec<_> = l.warnings.iter().map(|w| w.line()).collect();
    assert!(
        lines
            .iter()
            .any(|w| w.contains("remote.bookmarks[3].target") && w.contains("접속 대상 형식")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|w| w.contains("remote.bookmarks[4]") && w.contains("중복")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|w| w.contains("remote.bookmarks[5].password") && w.contains("저장하지 않습니다")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|w| w.contains("remote.bookmarks[6]") && w.contains("name")),
        "{lines:?}"
    );
    // 비밀번호 값은 어디에도 출력되지 않는다
    assert!(!lines.iter().any(|w| w.contains("hunter2")));
    assert!(l.warnings.iter().all(|w| !w.fatal));
}

#[test]
fn bookmark_path_and_identity_are_kept_verbatim_and_targets_keep_their_own_path() {
    let (_d, p) = write_cfg(
        r#"
[[remote.bookmarks]]
name = "a"
target = "sftp://u@h/from/target"
[[remote.bookmarks]]
name = "b"
target = "u@h"
path = "/from/path key"
identity = "~/.ssh/id_x"
"#,
    );
    let l = config::load(Some(&p));
    let b = &l.config.bookmarks;
    assert_eq!(
        b[0].target.path.as_deref(),
        Some(std::path::Path::new("/from/target"))
    );
    assert_eq!(
        b[1].target.path.as_deref(),
        Some(std::path::Path::new("/from/path key"))
    );
    let id = b[1].identity.as_ref().unwrap();
    assert!(id.ends_with(".ssh/id_x") && id.is_absolute());
}

#[test]
fn out_of_range_remote_values_warn_and_keep_defaults() {
    let (_d, p) = write_cfg(
        r#"
[remote]
read_chunk_kib = 3
inflight = 0
connect_timeout_secs = -1
request_timeout_secs = "x"
max_entries = 0
unknown = 1
"#,
    );
    let l = config::load(Some(&p));
    assert_eq!(l.config.remote, config::RemoteConfig::default());
    assert_eq!(l.warnings.len(), 6);
    let (_d, p) = write_cfg("[remote]\nread_chunk_kib = 129\ninflight = 33\n");
    let l = config::load(Some(&p));
    assert_eq!(l.warnings.len(), 2);
    let (_d, p) = write_cfg("[remote]\nread_chunk_kib = 4\ninflight = 32\n");
    let l = config::load(Some(&p));
    assert!(l.warnings.is_empty());
    assert_eq!(
        (l.config.remote.read_chunk_kib, l.config.remote.inflight),
        (4, 32)
    );
    let (_d, p) = write_cfg("remote = 3\n");
    assert_eq!(config::load(Some(&p)).warnings.len(), 1);
}

#[test]
fn reload_config_applies_remote_settings() {
    let (_d, p) =
        write_cfg("[remote]\ninflight = 4\n[[remote.bookmarks]]\nname=\"x\"\ntarget=\"h\"\n");
    let mut s = state();
    config::Settings::read(Some(&p), Some("classic"), false)
        .unwrap()
        .apply(&mut s, true);
    assert_eq!(s.config.remote.inflight, 4);
    assert_eq!(s.config.bookmarks.len(), 1);
    // 깨진 설정을 다시 읽으면 기존 값을 유지한다
    fs::write(&p, "[remote\n").unwrap();
    config::Settings::read(Some(&p), Some("classic"), false)
        .unwrap()
        .apply(&mut s, true);
    assert_eq!(s.config.remote.inflight, 4);
}

#[test]
fn sample_config_documents_remote_settings() {
    let sample = include_str!("../src/config.sample.toml");
    for needle in [
        "[remote]",
        "connect_timeout_secs",
        "read_chunk_kib",
        "inflight",
        "[[remote.bookmarks]]",
        "identity",
    ] {
        assert!(sample.contains(needle), "{needle}");
    }
    // 주석을 모두 풀어도 경고 없이 읽혀야 한다.
    let uncommented: String = sample
        .lines()
        .skip_while(|l| !l.starts_with("# [remote]"))
        .filter_map(|l| l.strip_prefix("# "))
        .filter(|l| l.starts_with('[') || l.contains('='))
        .collect::<Vec<_>>()
        .join("\n");
    let _ = VfsRef::local();
    let (_d, p) = write_cfg(&uncommented);
    let l = config::load(Some(&p));
    let remote_warnings: Vec<_> = l
        .warnings
        .iter()
        .filter(|w| w.path.starts_with("remote"))
        .map(|w| w.line())
        .collect();
    assert!(remote_warnings.is_empty(), "{remote_warnings:?}");
    assert!(!l.config.bookmarks.is_empty());
}

#[test]
fn connection_failure_outlives_status_without_auth_input() {
    let tmp = tempdir().unwrap();
    let mut s = state();
    s.error_log = sel::error_log::ErrorLog::new(Some(tmp.path().join("logs")));
    press(&mut s, KeyCode::Char('c'), M::ALT);
    type_text(&mut s, "seraph@localhost:2222/home/seraph");
    let effects = key(&mut s, KeyCode::Enter);
    let [Effect::Connect { r#gen, .. }] = effects.as_slice() else {
        panic!()
    };
    update(
        &mut s,
        AppEvent::Opened {
            panel: 0,
            r#gen: *r#gen,
            result: Err("Authentication failed (ssh: private diagnostic)".into()),
            note: None,
        },
    );
    s.now = std::time::Duration::from_secs(4);
    update(&mut s, AppEvent::Tick);
    assert!(s.status.is_none());
    press(&mut s, KeyCode::Char('c'), M::ALT);
    type_text(&mut s, "user:private-password@host");
    key(&mut s, KeyCode::Enter);
    let path = fs::read_dir(tmp.path().join("logs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let log = fs::read_to_string(path).unwrap();
    assert!(
        log.contains("[sftp.connect] seraph@localhost:2222")
            && log.contains("Authentication failed")
            && log.contains("[sftp.target]")
    );
    assert!(!log.contains("private") && !log.contains("/home/seraph"));
}
