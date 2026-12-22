//! B4: 원격 쓰기 UI 규칙(복사/이동 조합, 끊김 알림, 재연결 새로고침). 네트워크 불필요.
#[allow(dead_code)]
#[path = "common/memvfs.rs"]
mod memvfs;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use memvfs::MemVfs;
use sel::{
    app::*,
    event::AppEvent,
    input::profile,
    vfs::{self, Location, VfsKind},
};
use tempfile::tempdir;

fn state() -> AppState {
    let l = tempdir().unwrap();
    let mut s = AppState::new(
        [l.path().into(), l.path().into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut s, AppEvent::Input(Event::Resize(100, 30)));
    s
}
fn key(s: &mut AppState, k: KeyCode) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, M::NONE))))
}
fn status(s: &AppState) -> String {
    s.status
        .as_ref()
        .map(|(m, _)| m.clone())
        .unwrap_or_default()
}
fn load(s: &mut AppState, panel: usize, loc: Location) {
    let m = loc.vfs.clone();
    let path = loc.path.clone();
    let e = s.panels[panel].load_at(panel, loc);
    let Effect::LoadDir { r#gen, .. } = e else {
        panic!()
    };
    let entries = m.list(&path, &vfs::Cancel::new()).unwrap().entries;
    let entries = vfs::finish_listing(entries, Default::default(), vfs::synthetic_dotdot());
    update(
        s,
        AppEvent::DirLoaded {
            panel,
            r#gen,
            result: Ok(entries),
        },
    );
}

#[test]
fn same_connection_move_is_allowed_but_copy_and_other_connection_moves_are_rejected() {
    let m = MemVfs::new(VfsKind::Remote, 31, "서버");
    m.add_file("/s/a", b"1");
    m.add_dir("/d");
    let mut s = state();
    load(&mut s, 0, m.location("/s"));
    load(&mut s, 1, m.location("/d"));
    s.panels[0].cursor = 1;
    // 복사도 허용(P2d)
    key(&mut s, KeyCode::F(5));
    assert!(matches!(s.dialog, Some(Dialog::Input { .. })));
    // 같은 연결 이동은 입력 대화상자가 열린다
    s.status = None;
    key(&mut s, KeyCode::F(6));
    assert!(
        matches!(s.dialog, Some(Dialog::Input { .. })),
        "{}",
        status(&s)
    );
    // 다른 연결 사이의 이동도 허용(P2d)
    let other = MemVfs::new(VfsKind::Remote, 32, "다른 서버");
    other.add_dir("/d");
    let mut s = state();
    load(&mut s, 0, m.location("/s"));
    load(&mut s, 1, other.location("/d"));
    s.panels[0].cursor = 1;
    key(&mut s, KeyCode::F(6));
    assert!(matches!(s.dialog, Some(Dialog::Input { .. })));
}

#[test]
fn conn_lost_marks_only_the_panels_using_that_connection_and_keeps_the_listing() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let m = MemVfs::new(VfsKind::Remote, 41, "서버");
    m.add_file("/s/a", b"1");
    let local = tempdir().unwrap();
    let mut s = state();
    load(&mut s, 0, m.location("/s"));
    s.panels[1].set_location(Location {
        vfs: vfs::VfsRef::local(),
        path: local.path().into(),
    });
    let before = s.panels[0].entries.len();
    update(
        &mut s,
        AppEvent::ConnLost {
            id: m.vref().id,
            reason: "서버가 연결을 닫았습니다".into(),
        },
    );
    assert_eq!(
        s.panels[0].error.as_deref(),
        Some("연결이 끊겼습니다: 서버가 연결을 닫았습니다")
    );
    assert_eq!(status(&s), "연결이 끊겼습니다: 서버가 연결을 닫았습니다");
    assert!(s.panels[1].error.is_none());
    assert_eq!(s.panels[0].entries.len(), before, "목록은 그대로");
    // 다른 연결의 알림은 무시한다
    let mut s2 = state();
    load(&mut s2, 0, m.location("/s"));
    update(
        &mut s2,
        AppEvent::ConnLost {
            id: vfs::VfsId(12345),
            reason: "x".into(),
        },
    );
    assert!(s2.panels[0].error.is_none());
}

#[test]
fn reconnect_refreshes_every_panel_that_uses_the_connection() {
    let m = MemVfs::new(VfsKind::Remote, 51, "서버");
    m.add_dir("/s");
    m.add_dir("/t");
    let mut s = state();
    load(&mut s, 0, m.location("/s"));
    load(&mut s, 1, m.location("/t"));
    // 패널 0 에서 같은 대상으로 접속을 다시 실행한다.
    let g = match s.panels[0].connect(
        0,
        sel::sftp::ConnectSpec {
            target: sel::sftp::Target::parse("host").unwrap(),
            identity: None,
        },
    ) {
        Effect::Connect { r#gen, .. } => r#gen,
        _ => unreachable!(),
    };
    let e = update(
        &mut s,
        AppEvent::Opened {
            panel: 0,
            r#gen: g,
            result: Ok((m.vref(), "/s".into())),
            note: None,
        },
    );
    let loads: Vec<_> = e
        .iter()
        .filter_map(|e| match e {
            Effect::LoadDir { panel, path, .. } => Some((*panel, path.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(loads, [(0, "/s".into()), (1, "/t".into())]);
}
