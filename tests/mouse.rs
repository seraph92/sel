use crossterm::event::{Event, KeyModifiers as M, MouseButton, MouseEvent, MouseEventKind};
use sel::{
    app::{AppState, Dialog, Effect, ViewMode, update},
    event::AppEvent,
    fs::entry::{Entry, EntryKind},
    input::profile,
};
use std::{path::PathBuf, time::Duration};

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

fn state() -> AppState {
    let mut s = AppState::new(
        [PathBuf::from("/left"), PathBuf::from("/right")],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut s, AppEvent::Input(Event::Resize(100, 20)));
    s.panels[0].set_source(vec![
        entry("..", true),
        entry("dir_a", true),
        entry("file_b", false),
        entry("file_c", false),
        entry("file_d", false),
        entry("file_e", false),
    ]);
    s.panels[1].set_source(vec![entry("..", true), entry("r_dir", true)]);
    s
}

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> AppEvent {
    AppEvent::Input(Event::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: M::NONE,
    }))
}

#[test]
fn click_panel_focus_and_double_click_enter() {
    let mut s = state();
    assert_eq!(s.active, 0);

    // 오른쪽 패널 클릭 → 포커스 전환 + 커서 이동
    s.dirty = false;
    update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 60, 3),
    );
    assert!(s.dirty);
    assert_eq!(s.active, 1);
    assert_eq!(s.panels[1].cursor, 1);

    // 왼쪽 패널의 dir_a(row 3) 첫 클릭
    s.now = Duration::from_millis(100);
    let eff = update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 10, 3),
    );
    assert_eq!(s.active, 0);
    assert_eq!(s.panels[0].cursor, 1);
    assert!(eff.is_empty());

    // 같은 항목 400ms 이내 두 번째 클릭 → 진입(LoadDir)
    s.now = Duration::from_millis(300);
    let eff = update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 10, 3),
    );
    assert!(matches!(
        eff.as_slice(),
        [Effect::LoadDir { panel: 0, path, .. }] if path == &PathBuf::from("/left/dir_a")
    ));
}

#[test]
fn right_click_toggles_mark_and_wheel_scrolls() {
    let mut s = state();

    // 우클릭 → 마크 토글
    update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Right), 10, 4),
    );
    assert!(s.panels[0].marked.contains(std::ffi::OsStr::new("file_b")));

    // 휠 아래 → 커서 3칸 이동
    update(&mut s, mouse(MouseEventKind::ScrollDown, 10, 5));
    assert_eq!(s.panels[0].cursor, 5);

    // 휠 위 → 커서 3칸 위로
    update(&mut s, mouse(MouseEventKind::ScrollUp, 10, 5));
    assert_eq!(s.panels[0].cursor, 2);
}

#[test]
fn click_hint_bar_triggers_action_and_ignores_in_dialog() {
    let mut s = state();
    let hint_row = (s.rows + 5) as u16;

    // 첫 번째 슬롯(도움말) 클릭
    update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 2, hint_row),
    );
    assert!(matches!(s.dialog, Some(Dialog::Help(_))));

    // 대화상자가 열려 있을 때는 배경 패널 클릭 무시
    update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 70, 3),
    );
    assert_eq!(s.active, 0);

    // 출력 화면에서는 배경 패널 클릭 무시
    s.dialog = None;
    s.view = ViewMode::Output;
    update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 70, 3),
    );
    assert_eq!(s.active, 0);
}

#[test]
fn click_confirm_and_input_dialog_buttons() {
    use sel::action::Action;
    use sel::app::CmdLine;
    use sel::app::jobs::Decision;
    use sel::ops::{JobKind, JobSpec, JobVfs};
    use sel::vfs::VfsRef;

    let mut s = state();
    // 100x20 화면에서 w=60, x=20
    // Confirm (lines 1개 + 버튼 1줄 = 2줄, h=3, y=(20-3)/2=8, 버튼줄=10)
    s.dialog = Some(Dialog::Confirm {
        lines: vec!["삭제하시겠습니까?".into()],
        yes: false,
        decision: Decision::Run(
            JobSpec {
                kind: JobKind::Delete,
                sources: vec![PathBuf::from("/left/file_b")],
                dest: None,
            },
            JobVfs {
                src: VfsRef::local(),
                dst: VfsRef::local(),
            },
        ),
    });
    // [아니오] 클릭 → 닫힘
    let eff = update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 28, 10),
    );
    assert!(s.dialog.is_none());
    assert!(eff.is_empty());

    // [예] 클릭 → 삭제 작업 시작
    s.dialog = Some(Dialog::Confirm {
        lines: vec!["삭제하시겠습니까?".into()],
        yes: false,
        decision: Decision::Run(
            JobSpec {
                kind: JobKind::Delete,
                sources: vec![PathBuf::from("/left/file_b")],
                dest: None,
            },
            JobVfs {
                src: VfsRef::local(),
                dst: VfsRef::local(),
            },
        ),
    });
    let eff = update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 22, 10),
    );
    assert!(eff.iter().any(|e| matches!(e, Effect::StartJob(_))));

    // MkDir Input (입력줄 1 + 안내줄 1 = 2줄, h=3, y=8, 안내줄=10)
    s.dialog = Some(Dialog::Input {
        action: Action::MkDir,
        sources: vec![],
        line: CmdLine {
            text: "new_folder".into(),
            cursor: 10,
        },
        conflict: false,
    });
    // "Esc 취소" 클릭 → 취소
    let eff = update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 35, 10),
    );
    assert!(s.dialog.is_none());
    assert!(eff.is_empty());

    // Error [확인] 클릭 → 닫힘
    s.dialog = Some(Dialog::Error {
        lines: vec!["오류 발생".into()],
        selected: 0,
        waiting: false,
    });
    update(
        &mut s,
        mouse(MouseEventKind::Down(MouseButton::Left), 22, 10),
    );
    assert!(s.dialog.is_none());
}
