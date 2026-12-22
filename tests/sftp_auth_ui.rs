//! SSH 대화형 인증 대화상자·설정 시험. 네트워크가 필요 없다. 시험 값은 모두 가짜다.
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::*,
    config,
    event::AppEvent,
    input::profile,
    sftp::{
        ConnectSpec, Target,
        askpass::{AskAnswer, AskKind, AskReq},
    },
    ui,
};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
};
use tempfile::tempdir;

fn state() -> AppState {
    let mut s = AppState::new(
        ["/tmp".into(), "/tmp".into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut s, AppEvent::Input(Event::Resize(100, 30)));
    s
}
fn key(s: &mut AppState, k: KeyCode) {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, M::NONE))));
}
fn type_text(s: &mut AppState, text: &str) {
    for c in text.chars() {
        key(s, KeyCode::Char(c));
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
}
fn flat(s: &AppState) -> String {
    screen(s).split_whitespace().collect()
}
fn ask(s: &mut AppState, prompt: &str, kind: AskKind) -> (Receiver<AskAnswer>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel();
    let alive = Arc::new(AtomicBool::new(true));
    update(
        s,
        AppEvent::AskPass(AskReq {
            prompt: prompt.into(),
            kind,
            reply: tx,
            alive: alive.clone(),
        }),
    );
    (rx, alive)
}

#[test]
fn secret_input_is_masked_and_returned_as_bytes() {
    let mut s = state();
    let (rx, _) = ask(&mut s, "Enter passphrase for key '/k': ", AskKind::Secret);
    assert!(matches!(s.dialog, Some(Dialog::AskPass(_))));
    type_text(&mut s, "fakeSecret가나");
    let shown = flat(&s);
    assert!(shown.contains(&"●".repeat(12)), "{shown}");
    assert!(!shown.contains(&"●".repeat(13)));
    for part in ["fake", "Secret", "가", "나"] {
        assert!(!shown.contains(part), "화면에 입력 글자가 보인다: {part}");
    }
    assert!(shown.contains("passphrase"), "프롬프트는 보인다");
    key(&mut s, KeyCode::Backspace);
    key(&mut s, KeyCode::Backspace);
    assert!(
        !flat(&s).contains(&"●".repeat(11)),
        "지우면 마스크가 줄어든다"
    );
    assert!(flat(&s).contains(&"●".repeat(10)));
    type_text(&mut s, "Z");
    key(&mut s, KeyCode::Enter);
    assert!(s.dialog.is_none());
    match rx.try_recv().unwrap() {
        AskAnswer::Text(t) => assert_eq!(t, "fakeSecretZ".as_bytes()),
        _ => panic!("텍스트 응답이어야 한다"),
    }
}

#[test]
fn esc_aborts_and_ctrl_c_too() {
    for ctrl_c in [false, true] {
        let mut s = state();
        let (rx, _) = ask(&mut s, "Password: ", AskKind::Secret);
        type_text(&mut s, "abc");
        if ctrl_c {
            update(
                &mut s,
                AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::Char('c'), M::CONTROL))),
            );
        } else {
            key(&mut s, KeyCode::Esc);
        }
        assert!(matches!(rx.try_recv().unwrap(), AskAnswer::Abort));
        assert!(s.dialog.is_none());
    }
}

#[test]
fn yes_no_defaults_to_no_and_yes_needs_an_explicit_choice() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let prompt = "The authenticity of host 'h (1.2.3.4)' can't be established.\nED25519 key fingerprint is SHA256:abc.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
    let run = |keys: &[KeyCode]| {
        let mut s = state();
        let (rx, _) = ask(&mut s, prompt, AskKind::YesNo);
        let shown = flat(&s);
        assert!(shown.contains("SHA256:abc"), "지문이 보인다: {shown}");
        assert!(shown.contains("[아니오]"), "기본 선택은 아니오");
        for k in keys {
            key(&mut s, *k);
        }
        rx.try_recv().ok()
    };
    assert!(matches!(run(&[KeyCode::Enter]), Some(AskAnswer::No)));
    assert!(matches!(run(&[KeyCode::Esc]), Some(AskAnswer::No)));
    assert!(matches!(run(&[KeyCode::Char('n')]), Some(AskAnswer::No)));
    assert!(matches!(run(&[KeyCode::Char('y')]), Some(AskAnswer::Yes)));
    assert!(matches!(
        run(&[KeyCode::Tab, KeyCode::Enter]),
        Some(AskAnswer::Yes)
    ));
    assert!(matches!(
        run(&[KeyCode::Tab, KeyCode::Tab, KeyCode::Enter]),
        Some(AskAnswer::No)
    ));
    // 다른 글자는 무시한다(타이핑이 yes 로 해석되지 않는다).
    assert!(run(&[KeyCode::Char('x'), KeyCode::Char(' ')]).is_none());
}

#[test]
fn prompt_is_sanitized_before_display() {
    let mut s = state();
    let _rx = ask(
        &mut s,
        "\x1b[31mPassword:\x1b[0m \u{7}\r\nfake\x1b]0;title\x07",
        AskKind::Secret,
    );
    let raw = screen(&s);
    assert!(!raw.contains('\u{1b}') && !raw.contains('\u{7}'));
    assert!(raw.contains("Password"));
}

#[test]
fn typing_never_reaches_history_command_line_or_status() {
    let mut s = state();
    let before = s.history.entries().to_vec();
    let (_rx, _) = ask(&mut s, "Password: ", AskKind::Secret);
    type_text(&mut s, "ls -la secret");
    key(&mut s, KeyCode::Enter);
    assert_eq!(s.history.entries(), before.as_slice());
    assert!(s.cmdline.text.is_empty(), "명령줄로 입력이 새지 않는다");
    assert!(s.status.as_ref().is_none_or(|(m, _)| !m.contains("secret")));
    assert!(!screen(&s).contains("secret"));
}

#[test]
fn waiting_marker_shows_while_connecting_and_clears_after() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut s = state();
    let spec = ConnectSpec {
        target: Target::parse("me@host").unwrap(),
        identity: None,
    };
    let _ = s.panels[0].connect(0, spec);
    assert!(flat(&s).contains("접속중"));
    assert!(!flat(&s).contains("인증대기"));
    let (_rx, _) = ask(&mut s, "Password: ", AskKind::Secret);
    assert!(flat(&s).contains("인증대기"), "{}", screen(&s));
    key(&mut s, KeyCode::Enter);
    assert!(!flat(&s).contains("인증대기"));
    assert!(flat(&s).contains("접속중"));
}

#[test]
fn questions_queue_behind_another_dialog_and_stale_ones_vanish() {
    let mut s = state();
    // 다른 대화상자가 열려 있으면 기다린다.
    key(&mut s, KeyCode::F(1));
    assert!(
        matches!(s.dialog, Some(Dialog::Help(_))),
        "도움말이 열려 있다"
    );
    let (rx, _) = ask(&mut s, "Password: ", AskKind::Secret);
    assert!(matches!(s.dialog, Some(Dialog::Help(_))));
    key(&mut s, KeyCode::Esc);
    assert!(
        matches!(s.dialog, Some(Dialog::AskPass(_))),
        "닫히면 질문이 뜬다"
    );
    key(&mut s, KeyCode::Enter);
    assert!(matches!(rx.try_recv().unwrap(), AskAnswer::Text(t) if t.is_empty()));
    // 접속이 이미 끝났으면(alive=false) 질문이 사라진다.
    let (_rx2, alive) = ask(&mut s, "Password: ", AskKind::Secret);
    assert!(matches!(s.dialog, Some(Dialog::AskPass(_))));
    alive.store(false, Ordering::Release);
    update(&mut s, AppEvent::Tick);
    assert!(s.dialog.is_none());
    // 이미 끝난 접속의 대기 질문은 띄우지 않는다.
    let (_rx3, alive) = ask(&mut s, "Password: ", AskKind::Secret);
    key(&mut s, KeyCode::Esc);
    let _ = alive;
    assert!(s.dialog.is_none());
}

#[test]
fn config_interactive_auth_and_bookmark_flag() {
    let d = tempdir().unwrap();
    let write = |body: &str| {
        let p = d.path().join("c.toml");
        fs::write(&p, body).unwrap();
        config::load(Some(&p))
    };
    assert!(config::RemoteConfig::default().interactive_auth);
    assert!(write("").config.remote.interactive_auth);
    assert!(
        !write("[remote]\ninteractive_auth = false")
            .config
            .remote
            .interactive_auth
    );
    let l = write("[remote]\ninteractive_auth = true\n");
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    assert!(l.config.remote.interactive_auth);
    let l = write("[remote]\ninteractive_auth = \"네\"\ninflight = 4\n");
    let w: Vec<_> = l.warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(w, ["remote.interactive_auth"]);
    assert!(l.config.remote.interactive_auth, "기본값");
    assert_eq!(l.config.remote.inflight, 4);

    let l = write(
        "[remote]\ninteractive_auth = false\n[[remote.bookmarks]]\nname = \"a\"\ntarget = \"me@a\"\ninteractive = true\n\
         [[remote.bookmarks]]\nname = \"b\"\ntarget = \"me@b\"\n\
         [[remote.bookmarks]]\nname = \"c\"\ntarget = \"me@c\"\ninteractive = \"yes\"\n",
    );
    let w: Vec<_> = l.warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(w, ["remote.bookmarks[3].interactive"]);
    let spec = |i: usize| ConnectSpec {
        target: l.config.bookmarks[i].target.clone(),
        identity: l.config.bookmarks[i].identity.clone(),
    };
    assert!(l.config.remote_for(&spec(0)).interactive_auth, "a 만 켜짐");
    assert!(!l.config.remote_for(&spec(1)).interactive_auth);
    assert!(
        !l.config.remote_for(&spec(2)).interactive_auth,
        "잘못된 값은 꺼짐"
    );
    // 전역 설정이 켜지면 모두 켜진다.
    let l = write(
        "[remote]\ninteractive_auth = true\n[[remote.bookmarks]]\nname = \"b\"\ntarget = \"me@b\"\n",
    );
    assert!(l.config.remote_for(&spec_of(&l.config, 0)).interactive_auth);
    // 같은 이름이 중복되면 마지막 항목의 값을 따른다.
    let l = write(
        "[[remote.bookmarks]]\nname = \"a\"\ntarget = \"me@a\"\ninteractive = true\n\
         [[remote.bookmarks]]\nname = \"a\"\ntarget = \"me@a2\"\n",
    );
    assert!(l.config.interactive_bookmarks.is_empty());
    // 비밀번호 항목은 여전히 거부된다.
    let l = write("[[remote.bookmarks]]\nname = \"a\"\ntarget = \"me@a\"\npassword = \"x\"\n");
    assert!(l.warnings.iter().any(|w| w.path.ends_with(".password")));
    assert!(include_str!("../src/config.sample.toml").contains("# interactive_auth"));
    assert!(include_str!("../src/config.sample.toml").contains("# interactive = "));
}
fn spec_of(c: &config::Config, i: usize) -> ConnectSpec {
    ConnectSpec {
        target: c.bookmarks[i].target.clone(),
        identity: c.bookmarks[i].identity.clone(),
    }
}

#[test]
fn interactive_failure_message_branch() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let t = Target::parse("me@host").unwrap();
    let e = std::io::Error::other("x");
    let denied = "me@host: Permission denied (publickey,password).";
    let off = sel::sftp::interpret_error(denied, &t, &e);
    assert!(off.starts_with("인증에 실패했습니다. 키가"), "{off}");
    let on = sel::sftp::interpret_error_in(denied, &t, &e, true);
    assert!(
        on.starts_with("인증에 실패했습니다: 입력한 암호/응답이 올바르지 않습니다"),
        "{on}"
    );
}
