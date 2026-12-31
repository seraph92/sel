use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use sel::{
    app::*,
    event::AppEvent,
    exec::{
        self, capture, interactive,
        output_log::{CmdState, OutputLog},
    },
    fs::listing,
    input::profile,
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
#[test]
fn ansi_and_utf8() {
    let mut log = OutputLog::default();
    for byte in "\x1b[31m한글\x1b[0m\tX\r\n\x1b]title\x1b\\10%\r완료\n".as_bytes() {
        log.push_bytes(&[*byte])
    }
    log.push_bytes(&[0xff, 1, 0xf0]);
    log.finish();
    assert_eq!(log.visual_lines(20), ["한글    X", "완료", "�·�"]);
    assert_eq!(log.visual_lines(4)[0], "한글");
}
#[test]
fn limits() {
    let mut log = OutputLog::default();
    log.push_bytes("a\n".repeat(12000).as_bytes());
    assert_eq!(log.visual_lines(10).len(), 10000);
    log.push_bytes(&vec![b'x'; 9 * 1024 * 1024]);
    assert_eq!(log.byte_count(), 8 * 1024 * 1024);
    log.push_bytes(b"\ny\n");
    assert_eq!(log.visual_lines(2), ["y"])
}
fn state() -> AppState {
    AppState::new(
        [std::env::current_dir().unwrap(), "/".into()],
        profile::load(Some("classic".into())).unwrap(),
    )
}
fn press(s: &mut AppState, code: KeyCode, mods: M) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(code, mods))))
}
fn command(s: &mut AppState, line: &str) -> Effect {
    for c in line.chars() {
        press(s, KeyCode::Char(c), M::NONE);
    }
    press(s, KeyCode::Enter, M::NONE).pop().unwrap()
}
fn command_capture(s: &mut AppState, line: &str) -> Effect {
    if let Some(first) = line.split_whitespace().next()
        && !s
            .config
            .commands
            .interactive_remove
            .iter()
            .any(|x| x == first)
    {
        s.config.commands.interactive_remove.push(first.to_owned());
    }
    command(s, line)
}
#[test]
fn ctrl_o_peeks_after_interactive_command() {
    let mut s = state();
    update(
        &mut s,
        AppEvent::InteractiveDone {
            label: "dcm".into(),
            result: Ok("종료 코드 0".into()),
        },
    );
    assert!(s.last_interactive);
    assert!(matches!(
        press(&mut s, KeyCode::Char('o'), M::CONTROL).as_slice(),
        [Effect::PeekOutput]
    ));
}
#[test]
fn capture_and_toggle() {
    let mut s = state();
    let Effect::RunCapture { id, cmdline, cwd } = command_capture(
        &mut s,
        "echo 한글; printf A; printf B >&2; printf C; exit 3",
    ) else {
        panic!()
    };
    let (tx, rx) = mpsc::sync_channel(8);
    capture::spawn(id, cmdline, cwd, (80, 20), tx);
    while s.running.is_some() {
        update(&mut s, rx.recv_timeout(Duration::from_secs(3)).unwrap());
    }
    assert_eq!(s.output.state, CmdState::Exited(3));
    assert_eq!(s.view, ViewMode::Output);
    assert_eq!(&s.output.visual_lines(100)[1..], ["한글", "ABC"]);
    assert_eq!(press(&mut s, KeyCode::Char('o'), M::CONTROL).len(), 2);
    assert_eq!(s.view, ViewMode::Panels);
    press(&mut s, KeyCode::Char('o'), M::CONTROL);
    assert_eq!(s.view, ViewMode::Output);
    press(&mut s, KeyCode::Esc, M::NONE);
    s.now = Duration::from_secs(1);
    update(&mut s, AppEvent::Tick);
    assert_eq!(s.view, ViewMode::Panels);
    // 출력 화면에서 빈 명령줄 Enter는 숨은 패널 항목으로 진입하지 않고 패널 화면으로 복귀한다.
    press(&mut s, KeyCode::Char('o'), M::CONTROL);
    assert_eq!(s.view, ViewMode::Output);
    let cwd_before = s.panels[s.active].cwd.clone();
    let effects = press(&mut s, KeyCode::Enter, M::NONE);
    assert_eq!(s.view, ViewMode::Panels);
    assert_eq!(s.panels[s.active].cwd, cwd_before);
    assert!(effects.iter().all(|e| matches!(e, Effect::LoadDir { .. })));
}
#[test]
fn cancel_group() {
    let (tx, rx) = mpsc::sync_channel(8);
    let mut s = state();
    let Effect::RunCapture { id, cmdline, cwd } = command_capture(&mut s, "echo ready; sleep 10")
    else {
        panic!()
    };
    let token = capture::spawn(id, cmdline, cwd, (80, 20), tx);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        AppEvent::CmdOutput { .. }
    ));
    let t = Instant::now();
    assert!(matches!(
        press(&mut s, KeyCode::Char('c'), M::CONTROL).as_slice(),
        [Effect::KillCmd { .. }]
    ));
    token.request();
    while s.running.is_some() {
        update(&mut s, rx.recv_timeout(Duration::from_secs(6)).unwrap());
    }
    assert!(t.elapsed() < Duration::from_secs(6));
    assert_ne!(s.output.state, CmdState::Exited(0))
}
#[test]
fn interactive_modes_and_paths() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("한 글 '$");
    std::fs::write(&path, "").unwrap();
    for editor in [true, false] {
        let tool = interactive::tool(&path, editor);
        assert_eq!(tool.get_args().last(), Some(path.as_os_str()))
    }
    let mut s = state();
    assert!(matches!(
        command(&mut s, "vim"),
        Effect::RunInteractive { .. }
    ));
}
#[test]
fn cd_history_and_failure() {
    let mut s = state();
    let root = tempfile::tempdir().unwrap();
    s.home = Some(root.path().into());
    let initial = s.panels[0].cwd.clone();
    std::fs::create_dir(root.path().join("한 글")).unwrap();
    for (line, expected) in [
        ("cd \"~/한 글\"", root.path().join("한 글")),
        ("cd -", initial),
        ("cd", root.path().into()),
        ("cd ~/없는경로", root.path().into()),
    ] {
        let Effect::LoadDir { panel, path, r#gen } = command(&mut s, line) else {
            panic!()
        };
        let (tx, rx) = mpsc::channel();
        listing::spawn(tx, panel, path, r#gen, s.panels[0].sort, true);
        for event in rx {
            update(&mut s, event);
        }
        assert_eq!(s.panels[0].cwd, expected.canonicalize().unwrap());
    }
    assert!(s.status.is_some())
}
#[test]
fn force_stop_and_quit_confirmation() {
    let mut s = state();
    let Effect::RunCapture { id, cmdline, cwd } =
        command_capture(&mut s, "trap '' INT TERM; echo ready; exec sleep 10")
    else {
        panic!()
    };
    let (tx, rx) = mpsc::sync_channel(4);
    let cancel = capture::spawn(id, cmdline, cwd, (80, 24), tx);
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        AppEvent::CmdOutput { .. }
    ));
    press(&mut s, KeyCode::F(10), M::NONE);
    assert!(matches!(s.dialog, Some(Dialog::Confirm { yes: false, .. })));
    assert!(matches!(
        press(&mut s, KeyCode::Char('y'), M::NONE).as_slice(),
        [Effect::KillCmd { .. }]
    ));
    let start = Instant::now();
    cancel.request();
    let event = rx.recv_timeout(Duration::from_secs(7)).unwrap();
    assert!(matches!(
        event,
        AppEvent::CmdExited {
            signal: Some(libc::SIGKILL),
            ..
        }
    ));
    assert!(start.elapsed() >= Duration::from_secs(4));
    assert!(matches!(update(&mut s, event).as_slice(), [Effect::Quit]))
}
#[test]
fn output_scroll_and_follow() {
    let mut s = state();
    let Effect::RunCapture { id, .. } = command_capture(&mut s, "echo test") else {
        panic!()
    };
    update(
        &mut s,
        AppEvent::CmdOutput {
            id,
            chunk: b"1\n2\n3\n4\n".to_vec(),
        },
    );
    assert_eq!(s.output.window(80, 3), ["2", "3", "4"]);
    press(&mut s, KeyCode::Up, M::NONE);
    update(
        &mut s,
        AppEvent::CmdOutput {
            id,
            chunk: b"5\n".to_vec(),
        },
    );
    assert_eq!(s.output.window(80, 3), ["1", "2", "3"]);
    press(&mut s, KeyCode::End, M::NONE);
    assert_eq!(s.output.window(80, 3), ["3", "4", "5"]);
}
#[test]
fn execution_modes() {
    for name in [
        "python", "python3", "node", "irb", "ipython", "psql", "mysql", "sqlite3",
    ] {
        assert!(matches!(
            command(&mut state(), name),
            Effect::RunInteractive {
                pause_after: false,
                ..
            }
        ));
        assert!(matches!(
            command(&mut state(), &format!("{name} -c x")),
            Effect::RunInteractive {
                pause_after: true,
                ..
            }
        ));
    }
    assert!(
        matches!(command(&mut state(),"!ls"),Effect::RunInteractive{cmdline,pause_after:true,..} if cmdline=="ls")
    );
    assert!(matches!(
        command(&mut state(), "vim a.txt"),
        Effect::RunInteractive {
            pause_after: false,
            ..
        }
    ));
}
#[test]
fn simple_cd_only() {
    for (line, arg) in [
        ("cd 한글폴더", "한글폴더"),
        ("cd \"a b\"", "a b"),
        ("cd -", "-"),
        ("cd", ""),
    ] {
        assert_eq!(exec::builtin_cd(line), Some(arg))
    }
    for line in [
        "cd 한글폴더 && pwd",
        "cd a b",
        "cd 'a' 'b'",
        "cd a\n",
        "cd $HOME",
        "cd a*",
    ] {
        assert_eq!(exec::builtin_cd(line), None)
    }
    let mut s = state();
    let cwd = s.panels[0].cwd.clone();
    assert!(matches!(
        command(&mut s, "cd 한글폴더 && pwd"),
        Effect::RunInteractive {
            pause_after: true,
            ..
        }
    ));
    assert_eq!(s.panels[0].cwd, cwd)
}
// A8: 종료 판정을 파이프 EOF에서 셸 종료 기준으로 바꾸기 전에 기존 동작을 고정하는 보강 테스트.
fn collect(rx: &mpsc::Receiver<AppEvent>, limit: Duration) -> (String, Duration, Option<AppEvent>) {
    let start = Instant::now();
    let mut out = vec![];
    loop {
        match rx.recv_timeout(limit).unwrap() {
            AppEvent::CmdOutput { chunk, .. } => out.extend(chunk),
            event @ AppEvent::CmdExited { .. } => {
                return (
                    String::from_utf8(out).unwrap(),
                    start.elapsed(),
                    Some(event),
                );
            }
            _ => (),
        }
    }
}
#[test]
fn cancel_ends_commands_holding_the_pipe() {
    let (tx, rx) = mpsc::sync_channel(8);
    let token = capture::spawn(1, "sleep 30 & sleep 30".into(), "/".into(), (80, 24), tx);
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    token.request();
    let (_, _, event) = collect(&rx, Duration::from_secs(8));
    assert!(matches!(event, Some(AppEvent::CmdExited { .. })));
    assert!(start.elapsed() < Duration::from_secs(6));
}
#[test]
fn last_output_is_never_lost_and_exit_is_prompt() {
    let (tx, rx) = mpsc::sync_channel(8);
    capture::spawn(
        1,
        "seq 1 5000; echo a; echo b >&2".into(),
        "/".into(),
        (80, 24),
        tx,
    );
    let (out, elapsed, event) = collect(&rx, Duration::from_secs(5));
    assert!(
        out.starts_with("1\n2\n") && out.ends_with("5000\na\nb\n"),
        "{}",
        &out[out.len() - 20..]
    );
    assert_eq!(out.lines().count(), 5002);
    assert!(matches!(
        event,
        Some(AppEvent::CmdExited {
            status: Some(0),
            ..
        })
    ));
    assert!(elapsed < Duration::from_millis(250), "{elapsed:?}");
}
