//! SSH 대화형 인증(askpass 브리지) 시험. 이 환경에서는 계정 암호 인증을 쓸 수 없어서, 패스프레이즈가 걸린
//! 사용자 키로 같은 askpass 경로(프롬프트 → 소켓 → 앱 → 응답)를 검증한다. 시험 값은 모두 가짜다.
//! 임시 디렉터리 검사를 위해 이 파일의 시험은 한 번에 하나씩 실행한다.
#[path = "common/sshd.rs"]
mod sshd;
use sel::{
    config::RemoteConfig,
    sftp::{
        self, ConnectSpec, Target,
        askpass::{AskAnswer, AskKind, AskReq, Bridge, Interactive, Prompter},
    },
    vfs::{Cancel, Vfs},
};
use sshd::Sshd;
use std::{
    fs,
    io::{Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

const PASS: &str = "t3st-Fake-Pass-패스워드";
const WRONG: &str = "wr0ng-Fake-Guess-9981";
const BIN: &str = env!("CARGO_BIN_EXE_sel");

static SERIAL: Mutex<()> = Mutex::new(());
fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
enum A {
    Text(&'static str),
    Yes,
    No,
    Abort,
}
type Log = Arc<Mutex<Vec<(String, AskKind)>>>;

fn base_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(d) if Path::new(&d).is_dir() => PathBuf::from(d),
        _ => std::env::temp_dir(),
    }
}
fn bridge_dirs() -> Vec<PathBuf> {
    fs::read_dir(base_dir())
        .map(|r| {
            r.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("sel-askpass-"))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}
fn mode(p: &Path) -> u32 {
    fs::metadata(p).unwrap().permissions().mode() & 0o777
}

/// 스크립트대로 답하는 질문 처리기. 질문이 올 때마다 브리지 디렉터리·소켓 권한도 확인한다.
fn prompter(script: Vec<A>) -> (Prompter, Log) {
    let log: Log = Default::default();
    let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(script)));
    let l = log.clone();
    let p: Prompter = Arc::new(move |req: AskReq| {
        let dirs = bridge_dirs();
        assert_eq!(dirs.len(), 1, "질문 중 브리지 디렉터리는 하나: {dirs:?}");
        assert_eq!(mode(&dirs[0]), 0o700, "디렉터리 권한");
        assert_eq!(mode(&dirs[0].join("askpass.sock")), 0o600, "소켓 권한");
        l.lock().unwrap().push((req.prompt.clone(), req.kind));
        let next = queue.lock().unwrap().pop_front().unwrap_or(A::Abort);
        let _ = req.reply.send(match next {
            A::Text(t) => AskAnswer::Text(t.as_bytes().to_vec()),
            A::Yes => AskAnswer::Yes,
            A::No => AskAnswer::No,
            A::Abort => AskAnswer::Abort,
        });
    });
    (p, log)
}

struct Env {
    h: Sshd,
    config: PathBuf,
    known: PathBuf,
}
impl Env {
    fn new() -> Option<Self> {
        let h = Sshd::start()?;
        let d = h.dir.path();
        let key = d.join("pass_key");
        let ok = Command::new("/usr/bin/ssh-keygen")
            .args(["-q", "-t", "ed25519", "-C", "sel-auth", "-N", PASS, "-f"])
            .arg(&key)
            .stdin(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(ok);
        // 패스프레이즈 키만 허용한다(기존 하네스의 암호 없는 키는 클라이언트 설정에서 쓰지 않는다).
        fs::write(
            d.join("authorized_keys"),
            fs::read_to_string(d.join("pass_key.pub")).unwrap(),
        )
        .unwrap();
        let known = d.join("known_hosts_ask");
        fs::write(&known, "").unwrap();
        fs::write(d.join("known_hosts_none"), "").unwrap();
        let host = |alias: &str, strict: &str, hosts: &str| {
            format!(
                "Host {alias}\n  HostName 127.0.0.1\n  Port {}\n  User {}\n  IdentityFile {d}/pass_key\n  \
                 IdentitiesOnly yes\n  IdentityAgent none\n  UserKnownHostsFile {d}/{hosts}\n  \
                 GlobalKnownHostsFile /dev/null\n  StrictHostKeyChecking {strict}\n  ConnectTimeout 5\n",
                h.port,
                h.user,
                d = d.display()
            )
        };
        let config = d.join("ssh_auth_config");
        fs::write(
            &config,
            [
                host("selpass", "no", "known_hosts_none"),
                host("selask", "ask", "known_hosts_ask"),
            ]
            .join("\n"),
        )
        .unwrap();
        Some(Self { h, config, known })
    }
    fn cfg(&self, interactive: bool) -> RemoteConfig {
        RemoteConfig {
            ssh_config: Some(self.config.clone()),
            connect_timeout_secs: 5,
            request_timeout_secs: 20,
            interactive_auth: interactive,
            ..Default::default()
        }
    }
    fn spec(alias: &str) -> ConnectSpec {
        ConnectSpec {
            target: Target::parse(alias).unwrap(),
            identity: None,
        }
    }
    fn connect(&self, alias: &str, script: Vec<A>, cancel: &Cancel) -> (Result<Conn, String>, Log) {
        let (p, log) = prompter(script);
        let iv = Interactive {
            prompter: p,
            program: Some(BIN.into()),
        };
        let r = sftp::connect_with(&Self::spec(alias), &self.cfg(true), cancel, Some(&iv))
            .map(|(vfs, _)| Conn(Some(vfs)));
        (r, log)
    }
    /// 이 환경이 띄운 ssh 프로세스 PID(설정 파일 경로로 식별).
    fn ssh_pids(&self) -> Vec<u32> {
        procs()
            .into_iter()
            .filter(|(_, cmd)| {
                cmd.starts_with("ssh\0") && cmd.contains(self.config.to_str().unwrap())
            })
            .map(|(pid, _)| pid)
            .collect()
    }
}
struct Conn(Option<Arc<sftp::RemoteVfs>>);
impl Conn {
    fn vfs(&self) -> &Arc<sftp::RemoteVfs> {
        self.0.as_ref().unwrap()
    }
}
impl Drop for Conn {
    fn drop(&mut self) {
        if let Some(v) = self.0.take() {
            sftp::disconnect(Vfs::id(&*v));
        }
    }
}

fn procs() -> Vec<(u32, String)> {
    fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let cmd = fs::read(e.path().join("cmdline")).ok()?;
            Some((pid, String::from_utf8_lossy(&cmd).into_owned()))
        })
        .collect()
}
fn wait_gone(env: &Env) {
    let until = Instant::now() + Duration::from_secs(5);
    while !env.ssh_pids().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(env.ssh_pids().is_empty(), "ssh 자식이 남았습니다");
    assert!(bridge_dirs().is_empty(), "브리지 디렉터리가 남았습니다");
}
fn contains(hay: &[u8], needle: &str) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}
/// 모든 프로세스의 명령줄·환경과 주어진 디렉터리 아래 모든 파일에서 문자열을 찾는다.
fn traces(needle: &str, dirs: &[&Path]) -> Vec<String> {
    let mut hits = vec![];
    for e in fs::read_dir("/proc").unwrap().flatten() {
        if e.file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
            .is_none()
        {
            continue;
        }
        for f in ["cmdline", "environ"] {
            if let Ok(b) = fs::read(e.path().join(f))
                && contains(&b, needle)
            {
                hits.push(format!("{}/{f}", e.path().display()));
            }
        }
    }
    fn walk(p: &Path, needle: &str, hits: &mut Vec<String>) {
        let Ok(rd) = fs::read_dir(p) else { return };
        for e in rd.flatten() {
            let path = e.path();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                walk(&path, needle, hits)
            } else if t.is_file()
                && let Ok(b) = fs::read(&path)
                && contains(&b, needle)
            {
                hits.push(path.display().to_string());
            }
        }
    }
    for d in dirs {
        walk(d, needle, &mut hits);
    }
    hits
}

#[test]
fn correct_passphrase_connects_and_lists() {
    let _g = serial();
    let Some(env) = Env::new() else { return };
    fs::write(env.h.dir.path().join("hello.txt"), "hi").unwrap();
    let (r, log) = env.connect("selpass", vec![A::Text(PASS)], &Cancel::new());
    let conn = r.expect("접속 성공");
    let prompts = log.lock().unwrap().clone();
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    assert!(
        prompts[0].0.to_lowercase().contains("passphrase"),
        "{prompts:?}"
    );
    assert_eq!(prompts[0].1, AskKind::Secret);
    let names = conn
        .vfs()
        .list(env.h.dir.path(), &Cancel::new())
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.display)
        .collect::<Vec<_>>();
    assert!(names.contains(&"hello.txt".to_owned()), "{names:?}");
    assert!(
        bridge_dirs().is_empty(),
        "접속이 끝나면 소켓 디렉터리는 지워진다"
    );
    drop(conn);
    wait_gone(&env);
}

#[test]
fn wrong_passphrase_three_times_fails_with_the_interactive_message() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let _g = serial();
    let Some(env) = Env::new() else { return };
    let (r, log) = env.connect(
        "selpass",
        vec![
            A::Text(WRONG),
            A::Text(WRONG),
            A::Text(WRONG),
            A::Text(WRONG),
        ],
        &Cancel::new(),
    );
    let e = r.err().expect("실패");
    assert!(
        e.starts_with("인증에 실패했습니다: 입력한 암호/응답이 올바르지 않습니다"),
        "{e}"
    );
    assert!(!e.contains(WRONG), "오류 문구에 입력값이 없어야 한다: {e}");
    let n = log.lock().unwrap().len();
    assert_eq!(n, 3, "NumberOfPasswordPrompts=3 만큼만 묻는다");
    wait_gone(&env);
}

#[test]
fn cancel_aborts_cleans_child_socket_and_directory() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let _g = serial();
    let Some(env) = Env::new() else { return };
    let cancel = Cancel::new();
    let started = Instant::now();
    let (r, log) = env.connect("selpass", vec![A::Abort], &cancel);
    assert_eq!(r.err().as_deref(), Some("취소"));
    assert_eq!(log.lock().unwrap().len(), 1, "취소 뒤 다시 묻지 않는다");
    assert!(started.elapsed() < Duration::from_secs(5));
    wait_gone(&env);
}

#[test]
fn external_cancel_while_waiting_for_an_answer_stops_the_connect() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let _g = serial();
    let Some(env) = Env::new() else { return };
    let cancel = Cancel::new();
    // 응답하지 않고 기다리다가 바깥에서 취소한다.
    let hold: Prompter = {
        let c = cancel.clone();
        Arc::new(move |req: AskReq| {
            let c = c.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                c.cancel();
                drop(req);
            });
        })
    };
    let iv = Interactive {
        prompter: hold,
        program: Some(BIN.into()),
    };
    let r = sftp::connect_with(&Env::spec("selpass"), &env.cfg(true), &cancel, Some(&iv));
    assert_eq!(r.err().as_deref(), Some("취소"));
    wait_gone(&env);
}

#[test]
fn unknown_host_key_asks_yes_no_and_no_fails_without_registering() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let _g = serial();
    let Some(env) = Env::new() else { return };
    let (r, log) = env.connect("selask", vec![A::No], &Cancel::new());
    let e = r.err().expect("거절하면 실패");
    assert!(e.contains("호스트 키를 확인할 수 없습니다"), "{e}");
    let p = log.lock().unwrap().clone();
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(p[0].1, AskKind::YesNo);
    assert!(p[0].0.contains("(yes/no"), "{:?}", p[0].0);
    assert!(p[0].0.contains("fingerprint"), "{:?}", p[0].0);
    assert_eq!(
        fs::read_to_string(&env.known).unwrap(),
        "",
        "자동 수락 금지"
    );
    wait_gone(&env);
}

#[test]
fn unknown_host_key_yes_then_passphrase_connects_and_registers_the_key() {
    let _g = serial();
    let Some(env) = Env::new() else { return };
    let (r, log) = env.connect("selask", vec![A::Yes, A::Text(PASS)], &Cancel::new());
    let conn = r.expect("yes 후 접속");
    let p = log.lock().unwrap().clone();
    assert_eq!(p.len(), 2, "{p:?}");
    assert_eq!(p[0].1, AskKind::YesNo);
    assert_eq!(p[1].1, AskKind::Secret);
    assert!(
        fs::read_to_string(&env.known)
            .unwrap()
            .contains("ssh-ed25519"),
        "사용자가 yes 를 고른 때만 등록된다"
    );
    drop(conn);
    wait_gone(&env);
}

#[test]
fn secret_leaves_no_trace_in_processes_files_or_errors() {
    let _g = serial();
    let Some(env) = Env::new() else { return };
    let (r, _) = env.connect("selpass", vec![A::Text(PASS)], &Cancel::new());
    let conn = r.expect("접속");
    let pid = conn.vfs().session().pid().expect("ssh pid");
    assert!(env.ssh_pids().contains(&pid));
    // ssh 가 살아 있는 지금, 모든 프로세스의 명령줄·환경과 임시 디렉터리·브리지 기준 디렉터리 전체를 검사한다.
    let t = std::env::temp_dir();
    let mut dirs = vec![env.h.dir.path(), t.as_path()];
    let rt = base_dir();
    dirs.push(rt.as_path());
    let hits = traces(PASS, &dirs);
    // 이 소스 파일처럼 시험 코드 자체가 임시 위치에 있을 일은 없지만, 있다면 구분이 되도록 경로를 보여 준다.
    assert!(hits.is_empty(), "암호 흔적: {hits:?}");
    // 비교 대조군: 같은 검사 코드가 실제로 값을 찾아내는지(검사가 무력하지 않다는 증명).
    let marker = env.h.dir.path().join("marker.txt");
    fs::write(&marker, WRONG).unwrap();
    assert_eq!(
        traces(WRONG, &[env.h.dir.path()]),
        [marker.display().to_string()]
    );
    // ssh 자식 환경에는 토큰류가 있을 수 있으나(허용) 암호는 없어야 한다.
    let environ = fs::read(format!("/proc/{pid}/environ")).unwrap();
    assert!(
        contains(&environ, "SEL_ASKPASS_SOCK"),
        "ssh 환경에 브리지 변수"
    );
    assert!(!contains(&environ, PASS));
    let cmd = fs::read(format!("/proc/{pid}/cmdline")).unwrap();
    assert!(!contains(&cmd, PASS) && !contains(&cmd, "SEL_ASKPASS_TOKEN"));
    drop(conn);
    wait_gone(&env);
    // 실패 경로도 같다.
    let (r, _) = env.connect("selpass", vec![A::Text(WRONG); 3], &Cancel::new());
    let e = r.err().unwrap();
    assert!(!e.contains(WRONG));
    assert!(
        traces(WRONG, &[env.h.dir.path()]).len() == 1,
        "마커 파일 하나만"
    );
    wait_gone(&env);
}

#[test]
fn disabled_setting_keeps_batch_mode_and_never_prompts() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let _g = serial();
    let Some(env) = Env::new() else { return };
    let (p, log) = prompter(vec![A::Text(PASS)]);
    let iv = Interactive {
        prompter: p,
        program: Some(BIN.into()),
    };
    // 브리지를 줘도 설정이 꺼져 있으면 기존 BatchMode 경로다.
    let r = sftp::connect_with(
        &Env::spec("selpass"),
        &env.cfg(false),
        &Cancel::new(),
        Some(&iv),
    );
    let e = r
        .err()
        .expect("BatchMode 에서는 패스프레이즈 키로 접속할 수 없다");
    assert!(
        e.contains("인증에 실패했습니다. 키가 에이전트에 등록"),
        "{e}"
    );
    assert!(!e.contains("입력한 암호/응답"), "{e}");
    assert!(log.lock().unwrap().is_empty());
    // 브리지 없이 설정만 켜도 같다.
    let r = sftp::connect(&Env::spec("selpass"), &env.cfg(true), &Cancel::new());
    assert!(r.err().unwrap().contains("인증에 실패했습니다"));
    wait_gone(&env);
}

#[test]
fn ssh_args_differ_only_in_the_auth_options() {
    let t = Target::parse("me@host").unwrap();
    let on = t.ssh_args(&RemoteConfig::default(), None);
    let off = t.ssh_args(
        &RemoteConfig {
            interactive_auth: false,
            ..Default::default()
        },
        None,
    );
    let s = |v: &[std::ffi::OsString]| {
        v.iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    let (off, on) = (s(&off), s(&on));
    assert!(off.contains(&"BatchMode=yes".into()));
    assert!(off.contains(&"NumberOfPasswordPrompts=0".into()));
    assert!(!on.contains(&"BatchMode=yes".into()));
    assert!(!on.contains(&"NumberOfPasswordPrompts=0".into()));
    assert!(on.contains(&"NumberOfPasswordPrompts=3".into()));
    assert!(on.contains(&"ConnectTimeout=10".into()));
    let rest = |v: &[String]| {
        v.iter()
            .filter(|a| *a != "-o")
            .filter(|a| !a.contains("BatchMode") && !a.contains("NumberOfPasswordPrompts"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(rest(&off), rest(&on));
}

fn bridge(script: Vec<A>) -> (Bridge, Log) {
    let (p, log) = prompter(script);
    let iv = Interactive {
        prompter: p,
        program: Some(BIN.into()),
    };
    (Bridge::start(&iv, Cancel::new()).unwrap(), log)
}
fn token_of(b: &Bridge) -> String {
    b.env()
        .into_iter()
        .find(|(k, _)| *k == "SEL_ASKPASS_TOKEN")
        .unwrap()
        .1
        .into_string()
        .unwrap()
}
fn raw(sock: &Path, token: &str, hint: &str, prompt: &str) -> Vec<u8> {
    let mut s = UnixStream::connect(sock).unwrap();
    write!(s, "{token}\n{hint}\n{}\n{prompt}", prompt.len()).unwrap();
    s.shutdown(std::net::Shutdown::Write).unwrap();
    let mut out = vec![];
    let _ = s.read_to_end(&mut out);
    out
}

#[test]
fn wrong_token_is_rejected_and_never_reaches_the_app() {
    let _g = serial();
    let (b, log) = bridge(vec![A::Text("x")]);
    let out = raw(b.socket(), "0000", "", "Password: ");
    assert!(out.is_empty(), "토큰이 다르면 아무 응답도 없다: {out:?}");
    let out = raw(b.socket(), "", "", "Password: ");
    assert!(out.is_empty());
    assert!(
        log.lock().unwrap().is_empty(),
        "앱에 질문이 전달되지 않는다"
    );
    // 올바른 토큰은 통과한다.
    let out = raw(b.socket(), &token_of(&b), "", "Password: ");
    assert_eq!(out, b"Ox");
    assert_eq!(log.lock().unwrap().len(), 1);
}

#[test]
fn bridge_permissions_and_cleanup() {
    let _g = serial();
    let (b, _) = bridge(vec![]);
    let dir = b.dir().to_path_buf();
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(b.socket()), 0o600);
    assert_eq!(token_of(&b).len(), 32);
    assert!(token_of(&b).bytes().all(|c| c.is_ascii_hexdigit()));
    let (b2, _) = bridge(vec![]);
    assert_ne!(token_of(&b), token_of(&b2), "토큰은 매번 다르다");
    drop(b);
    drop(b2);
    assert!(!dir.exists());
    assert!(bridge_dirs().is_empty());
}

#[test]
fn only_one_prompt_at_a_time() {
    let _g = serial();
    let hold: Prompter = Arc::new(|req: AskReq| {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let _ = req.reply.send(AskAnswer::Text(b"late".to_vec()));
        });
    });
    let iv = Interactive {
        prompter: hold,
        program: Some(BIN.into()),
    };
    let b = Bridge::start(&iv, Cancel::new()).unwrap();
    let (sock, tok) = (b.socket().to_path_buf(), token_of(&b));
    let first = {
        let (s, t) = (sock.clone(), tok.clone());
        std::thread::spawn(move || raw(&s, &t, "", "Password: "))
    };
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        raw(&sock, &tok, "", "Password: "),
        b"C",
        "동시 두 번째는 거절"
    );
    assert_eq!(first.join().unwrap(), b"Olate");
}

fn askpass_bin(b: &Bridge, hint: &str, prompt: &str) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    let mut c = Command::new(BIN);
    c.arg(prompt)
        .env("SEL_ASKPASS_SOCK", b.socket())
        .env("SEL_ASKPASS_TOKEN", token_of(b))
        .env("SSH_ASKPASS_PROMPT", hint)
        // 설정·히스토리를 읽지 않음을 보이기 위해 존재하지 않는 홈을 준다.
        .env("HOME", "/nonexistent-sel-home")
        .env("XDG_STATE_HOME", "/nonexistent-sel-state")
        .env("XDG_CONFIG_HOME", "/nonexistent-sel-config");
    let o = c.output().unwrap();
    (o.status.code(), o.stdout, o.stderr)
}

#[test]
fn askpass_mode_prints_the_answer_and_exits_zero_or_one() {
    let _g = serial();
    let (b, _) = bridge(vec![
        A::Text("fake-answer"),
        A::Yes,
        A::No,
        A::Yes,
        A::No,
        A::Abort,
    ]);
    let (code, out, err) = askpass_bin(&b, "", "Enter passphrase for key '/k': ");
    assert_eq!(
        (code, out.as_slice(), err.as_slice()),
        (Some(0), &b"fake-answer\n"[..], &b""[..])
    );
    // confirm 모드: 예=종료 0(출력 없음), 아니오=종료 1.
    let (code, out, _) = askpass_bin(&b, "confirm", "Are you sure (yes/no)? ");
    assert_eq!((code, out.as_slice()), (Some(0), &b""[..]));
    let (code, out, _) = askpass_bin(&b, "confirm", "Are you sure (yes/no)? ");
    assert_eq!((code, out.as_slice()), (Some(1), &b""[..]));
    // 구형 방식: 예/아니오를 글자로 돌려준다.
    let (code, out, _) = askpass_bin(&b, "", "Are you sure (yes/no)? ");
    assert_eq!((code, out.as_slice()), (Some(0), &b"yes\n"[..]));
    let (code, out, _) = askpass_bin(&b, "", "Are you sure (yes/no)? ");
    assert_eq!((code, out.as_slice()), (Some(0), &b"no\n"[..]));
    let (code, out, _) = askpass_bin(&b, "", "Password: ");
    assert_eq!(
        (code, out.as_slice()),
        (Some(1), &b""[..]),
        "취소는 종료 1, 출력 없음"
    );
}

#[test]
fn askpass_mode_needs_env_and_exactly_one_argument() {
    let _g = serial();
    // 환경변수가 없으면 일반 실행이다(1 인자 --version 이 버전을 출력한다).
    let o = Command::new(BIN)
        .arg("--version")
        .env_remove("SEL_ASKPASS_SOCK")
        .env_remove("SEL_ASKPASS_TOKEN")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("sel "));
    // 소켓만 있고 토큰이 없으면 일반 실행이다.
    let o = Command::new(BIN)
        .arg("--version")
        .env("SEL_ASKPASS_SOCK", "/nonexistent.sock")
        .env_remove("SEL_ASKPASS_TOKEN")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("sel "));
    // 인자가 둘이면 환경변수가 있어도 일반 실행이다.
    let o = Command::new(BIN)
        .args(["--version", "--version"])
        .env("SEL_ASKPASS_SOCK", "/nonexistent.sock")
        .env("SEL_ASKPASS_TOKEN", "t")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("sel "));
    // 환경변수 + 인자 하나면 askpass 모드: 소켓이 없으면 TUI 를 띄우지 않고 종료 1.
    let o = Command::new(BIN)
        .arg("Password: ")
        .env("SEL_ASKPASS_SOCK", "/nonexistent.sock")
        .env("SEL_ASKPASS_TOKEN", "t")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
}

#[test]
fn askpass_mode_survives_a_dead_app_without_hanging() {
    let _g = serial();
    let (b, _) = bridge(vec![]);
    let (sock, tok) = (b.socket().to_path_buf(), token_of(&b));
    drop(b);
    let o = Command::new(BIN)
        .arg("Password: ")
        .env("SEL_ASKPASS_SOCK", sock)
        .env("SEL_ASKPASS_TOKEN", tok)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
}
