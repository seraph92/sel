use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::*,
    config::CommandsConfig,
    cwd_file,
    event::AppEvent,
    exec::{Classifier, Mode, capture, output_log::CmdState},
    input::profile,
    text::display_width,
    ui,
};
use std::{
    fs,
    os::unix::ffi::OsStrExt,
    sync::mpsc::{self, Receiver, sync_channel},
    time::{Duration, Instant},
};

fn state() -> AppState {
    AppState::new(
        ["/".into(), "/".into()],
        profile::load(Some("classic".into())).unwrap(),
    )
}
fn press(s: &mut AppState, code: KeyCode) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(code, M::NONE))))
}
fn command(s: &mut AppState, line: &str) -> Effect {
    for c in line.chars() {
        press(s, KeyCode::Char(c));
    }
    press(s, KeyCode::Enter).pop().unwrap()
}
fn screen(s: &AppState) -> String {
    let mut t = Terminal::new(TestBackend::new(100, 24)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    let mut out = String::new();
    for y in 0..24 {
        let mut x = 0;
        while x < 100 {
            let symbol = t.backend().buffer()[(x, y)].symbol();
            out.push_str(symbol);
            x += display_width(symbol).max(1) as u16;
        }
        out.push('\n')
    }
    out
}
/// 명령을 실제로 실행하고 `running`이 풀릴 때까지의 시간을 돌려준다.
fn start(s: &mut AppState, line: &str) -> (Receiver<AppEvent>, Instant) {
    if let Some(first) = line.split_whitespace().next()
        && let Some(name) = std::path::Path::new(first)
            .file_name()
            .and_then(|n| n.to_str())
        && !s
            .config
            .commands
            .interactive_remove
            .iter()
            .any(|x| x == name)
    {
        s.config.commands.interactive_remove.push(name.to_owned());
    }
    let Effect::RunCapture { id, cmdline, cwd } = command(s, line) else {
        panic!("캡처 명령이 아닙니다")
    };
    let (tx, rx) = sync_channel(16);
    capture::spawn(id, cmdline, cwd, (80, 24), tx);
    (rx, Instant::now())
}
fn pump_until(s: &mut AppState, rx: &Receiver<AppEvent>, done: impl Fn(&AppState) -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !done(s) {
        let wait = limit.saturating_duration_since(Instant::now());
        update(s, rx.recv_timeout(wait).expect("시간 초과"));
    }
}

#[test]
fn background_command_detaches_and_counts() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    let (rx, started) = start(&mut s, "sleep 2 &");
    pump_until(&mut s, &rx, |s| s.running.is_none());
    let elapsed = started.elapsed();
    println!("백그라운드 전이 {elapsed:?}");
    assert!(
        elapsed >= Duration::from_millis(250) && elapsed < Duration::from_millis(900),
        "{elapsed:?}"
    );
    assert_eq!(s.output.state, CmdState::Exited(0));
    assert_eq!(s.background, 1);
    s.view = ViewMode::Panels;
    let view = screen(&s);
    assert!(view.contains("bg:1 [classic]"), "{view}");
    assert!(
        s.output
            .visual_lines(80)
            .contains(&"[백그라운드 계속]".to_string())
    );
    // 즉시 다음 명령을 실행할 수 있다.
    assert!(matches!(
        command(&mut s, "echo next"),
        Effect::RunInteractive {
            pause_after: true,
            ..
        }
    ));
    s.running = None;
    pump_until(&mut s, &rx, |s| s.background == 0);
    assert!(started.elapsed() >= Duration::from_millis(1800));
    assert!(!screen(&s).contains("bg:"));
}

#[test]
fn background_output_gets_prefix() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    let (rx, _) = start(
        &mut s,
        "(sleep 1; printf '\\033[31m늦은 출력\\033[0m\\n'; printf tail) &",
    );
    pump_until(&mut s, &rx, |s| s.running.is_none());
    let prefixed = |s: &AppState, text: &str| {
        s.output
            .visual_lines(80)
            .contains(&format!("[백그라운드] {text}"))
    };
    assert!(!prefixed(&s, "늦은 출력"));
    pump_until(&mut s, &rx, |s| s.background == 0);
    assert!(prefixed(&s, "늦은 출력"), "{:?}", s.output.visual_lines(80));
    // 개행 없는 마지막 조각도 끝날 때 기록된다.
    assert!(prefixed(&s, "tail"));
    let styled = s.output.styled_window(80, 100);
    let line = styled
        .iter()
        .find(|l| l.text.starts_with("[백그라운드] 늦은"))
        .unwrap();
    assert_eq!(line.runs.len(), 1);
    assert_eq!(&line.text[line.runs[0].start as usize..], "늦은 출력");
}

#[test]
fn normal_commands_finish_without_grace_or_loss() {
    let mut s = state();
    let (rx, started) = start(&mut s, "echo a; echo b");
    pump_until(&mut s, &rx, |s| s.running.is_none());
    println!("일반 명령 종료 {:?}", started.elapsed());
    assert!(
        started.elapsed() < Duration::from_millis(250),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(s.background, 0);
    assert_eq!(&s.output.visual_lines(80)[1..], ["a", "b"]);
}

#[test]
fn quit_with_background_asks_and_does_not_kill() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    let (rx, _) = start(&mut s, "sleep 2 &");
    pump_until(&mut s, &rx, |s| s.running.is_none());
    assert_eq!(s.background, 1);
    // 기본은 '아니오'이므로 Enter는 종료하지 않는다.
    assert!(press(&mut s, KeyCode::F(10)).is_empty());
    let Some(Dialog::Confirm {
        lines, yes: false, ..
    }) = &s.dialog
    else {
        panic!("확인 대화상자가 없습니다")
    };
    assert!(lines[0].contains("백그라운드 프로세스 1개"));
    assert!(screen(&s).contains("종료할까요?"));
    assert!(press(&mut s, KeyCode::Enter).is_empty());
    assert!(s.dialog.is_none() && !s.should_quit);
    press(&mut s, KeyCode::F(10));
    assert!(matches!(
        press(&mut s, KeyCode::Char('y')).as_slice(),
        [Effect::Quit]
    ));
    assert!(s.should_quit);
}

#[test]
fn heavy_background_output_stays_bounded() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    let (rx, _) = start(&mut s, "(sleep 0.4; yes 한글출력 | head -c 6000000) &");
    pump_until(&mut s, &rx, |s| s.running.is_none());
    assert_eq!(s.background, 1);
    // 채널 용량이 16이므로 읽는 쪽이 느려도 이벤트가 무한히 쌓이지 않는다.
    std::thread::sleep(Duration::from_millis(900));
    let mut queued = 0;
    while rx.try_recv().is_ok() {
        queued += 1;
        assert!(queued <= 32);
    }
    pump_until(&mut s, &rx, |s| s.background == 0);
    assert!(s.output.byte_count() <= 8 * 1024 * 1024);
    let lines = s.output.visual_lines(80);
    // 마지막 줄은 `head -c`가 중간에서 자른 조각일 수 있다.
    assert!(
        lines
            .iter()
            .rev()
            .skip(1)
            .take(5)
            .all(|l| l == "[백그라운드] 한글출력"),
        "{:?}",
        &lines[lines.len() - 7..]
    );
}

#[test]
fn classifier_uses_config() {
    let config = |add: &[&str], remove: &[&str]| CommandsConfig {
        interactive: add.iter().map(|s| s.to_string()).collect(),
        interactive_remove: remove.iter().map(|s| s.to_string()).collect(),
        force_color: true,
    };
    let kind = |c: &Classifier, line: &str| matches!(c.classify(line).1, Mode::Interactive { .. });
    let base = Classifier::new(&config(&[], &[]));
    // mc 방식: 기본값은 실제 터미널(Interactive)이며, TUI/REPL은 pause_after=false, 일반 명령은 pause_after=true.
    assert_eq!(
        base.classify("vim a").1,
        Mode::Interactive { pause_after: false }
    );
    assert_eq!(
        base.classify("glow a").1,
        Mode::Interactive { pause_after: true }
    );
    assert_eq!(
        base.classify("ls").1,
        Mode::Interactive { pause_after: true }
    );
    assert_eq!(
        base.classify("python3").1,
        Mode::Interactive { pause_after: false }
    );
    assert_eq!(
        base.classify("python3 -c x").1,
        Mode::Interactive { pause_after: true }
    );
    let custom = Classifier::new(&config(&["glow", "python3"], &["vim", "python", "less"]));
    // 추가한 명령은 인자와 무관하게 종료 후 바로 복귀(pause_after=false).
    assert_eq!(
        custom.classify("glow README.md").1,
        Mode::Interactive { pause_after: false }
    );
    assert_eq!(
        custom.classify("/usr/bin/glow").1,
        Mode::Interactive { pause_after: false }
    );
    assert_eq!(
        custom.classify("python3 script.py").1,
        Mode::Interactive { pause_after: false }
    );
    // 제거한 명령은 캡처로 실행되며 REPL 규칙 대상도 제거할 수 있다.
    assert!(!kind(&custom, "vim a") && !kind(&custom, "python") && !kind(&custom, "less x"));
    assert!(kind(&custom, "nano a"));
    // 같은 이름이 양쪽에 있으면 제거가 우선한다.
    let both = Classifier::new(&config(&["glow", "vim"], &["glow", "vim"]));
    assert!(!kind(&both, "glow") && !kind(&both, "vim"));
    // `!` 접두 규칙은 유지한다.
    assert_eq!(
        both.classify("!vim a"),
        ("vim a", Mode::Interactive { pause_after: true })
    );
}

#[test]
fn reload_changes_classification_immediately() {
    let mut s = state();
    assert!(matches!(
        command(&mut s, "glow a"),
        Effect::RunInteractive {
            pause_after: true,
            ..
        }
    ));
    s.running = None;
    s.config.commands.interactive = vec!["glow".into()];
    s.config.commands.interactive_remove = vec!["vim".into()];
    assert!(matches!(
        command(&mut s, "glow a"),
        Effect::RunInteractive {
            pause_after: false,
            ..
        }
    ));
    assert!(matches!(
        command(&mut s, "vim a"),
        Effect::RunCapture { .. }
    ));
    s.running = None;
    s.config.commands = Default::default();
    assert!(matches!(
        command(&mut s, "vim a"),
        Effect::RunInteractive {
            pause_after: false,
            ..
        }
    ));
}

#[test]
fn cwd_file_writes_raw_bytes_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cwd");
    fs::write(&file, "이전").unwrap();
    let cwd = std::path::Path::new("/tmp/한글 폴더/a b'$");
    cwd_file::write(&file, cwd).unwrap();
    assert_eq!(fs::read(&file).unwrap(), cwd.as_os_str().as_bytes());
    let invalid = std::ffi::OsStr::from_bytes(b"/tmp/\xff\xfe");
    cwd_file::write(&file, std::path::Path::new(invalid)).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"/tmp/\xff\xfe");
    // 임시 파일이 남지 않는다.
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    // 쓸 수 없는 경로는 오류를 돌려줄 뿐이다.
    assert!(cwd_file::write(std::path::Path::new("/proc/x"), cwd).is_err());
    assert!(cwd_file::write(&dir.path().join("없는/폴더/cwd"), cwd).is_err());
    // 옵션이 환경변수보다 우선하고 빈 값은 무시한다.
    let target =
        |o: Option<&str>, e: Option<&str>| cwd_file::target(o.map(Into::into), e.map(Into::into));
    assert_eq!(target(Some("a"), Some("b")), Some("a".into()));
    assert_eq!(target(None, Some("b")), Some("b".into()));
    assert_eq!(target(None, Some("")), None);
    assert_eq!(target(None, None), None);
}

#[test]
fn background_state_is_not_shared_between_commands() {
    // 백그라운드 알림이 늦게 와도 다른 id의 출력을 섞지 않는다.
    let mut s = state();
    let (_tx, rx): (_, mpsc::Receiver<AppEvent>) = mpsc::channel();
    drop(rx);
    update(
        &mut s,
        AppEvent::BgOutput {
            id: 99,
            chunk: b"x\n".to_vec(),
        },
    );
    update(&mut s, AppEvent::BgEnded { id: 99 });
    assert_eq!(s.background, 0);
    assert!(
        s.output
            .visual_lines(80)
            .iter()
            .all(|l| !l.contains("백그라운드"))
    );
}
