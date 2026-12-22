//! SSH 대화형 인증 브리지. ssh가 암호·패스프레이즈·호스트 키 확인을 물을 때 실행하는 `SSH_ASKPASS` 프로그램으로
//! sel 자신을 쓰고(askpass 모드), 질문은 0700 임시 디렉터리의 Unix 소켓(0600)으로 앱에 전달한다.
//! 안전한 코드만 쓴다. 응답(암호)은 `Vec<u8>`로만 다루고 쓴 뒤 0으로 덮어쓴다(최선의 노력: 커널·터미널·
//! 입력 이벤트 버퍼에 남은 사본까지 지우지는 못한다).
use crate::vfs::Cancel;
use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{fs::DirBuilderExt, fs::PermissionsExt, net::UnixListener, net::UnixStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// 프롬프트 문자열 상한(바이트). 호스트 키 확인 문구도 이보다 훨씬 짧다.
const MAX_PROMPT: usize = 8 * 1024;
/// 응답 상한(바이트).
const MAX_ANSWER: usize = 4 * 1024;
const POLL: Duration = Duration::from_millis(20);
pub const ENV_SOCK: &str = "SEL_ASKPASS_SOCK";
pub const ENV_TOKEN: &str = "SEL_ASKPASS_TOKEN";

/// 질문의 종류. 프롬프트 문자열로 판단한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskKind {
    /// 암호·패스프레이즈·인증 코드 등(마스킹 입력)
    Secret,
    /// 예/아니오(호스트 키 확인)
    YesNo,
    /// 안내만(확인 후 계속)
    Info,
}

/// 앱이 돌려주는 답.
pub enum AskAnswer {
    Text(Vec<u8>),
    Yes,
    No,
    /// 인증을 중단한다(연결 시도 전체 취소).
    Abort,
}

/// 앱에 보내는 질문 한 건.
pub struct AskReq {
    /// ssh가 보낸 프롬프트 원문(표시할 때 `sanitize_display`를 거쳐야 한다).
    pub prompt: String,
    pub kind: AskKind,
    pub reply: Sender<AskAnswer>,
    /// 브리지가 끝나면 거짓이 된다(대화상자를 닫아야 한다는 신호).
    pub alive: Arc<AtomicBool>,
}

pub type Prompter = Arc<dyn Fn(AskReq) + Send + Sync>;

/// 접속에 붙일 대화형 인증 설정.
#[derive(Clone)]
pub struct Interactive {
    pub prompter: Prompter,
    /// `SSH_ASKPASS`로 쓸 프로그램. 없으면 현재 실행 파일.
    pub program: Option<PathBuf>,
}

/// 프롬프트 문자열과 ssh의 `SSH_ASKPASS_PROMPT` 힌트로 질문 종류를 정한다.
/// 알 수 없는 프롬프트는 안전하게 마스킹 입력으로 취급한다.
pub fn classify(prompt: &str, hint: &str) -> AskKind {
    let p = prompt.to_lowercase();
    if hint == "none" {
        AskKind::Info
    } else if hint == "confirm" || p.contains("(yes/no") {
        AskKind::YesNo
    } else {
        AskKind::Secret
    }
}

fn hex16() -> io::Result<String> {
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// 값을 0으로 덮어쓴다(컴파일러가 지우지 못하게 `black_box`를 거친다).
pub fn wipe(v: &mut Vec<u8>) {
    v.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(&mut *v);
    v.clear();
}

/// 소켓·토큰·임시 디렉터리를 가진 한 접속 시도의 브리지. 버리면 모두 정리한다.
pub struct Bridge {
    dir: PathBuf,
    sock: PathBuf,
    token: String,
    program: PathBuf,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

fn base_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(d) if Path::new(&d).is_dir() => PathBuf::from(d),
        _ => std::env::temp_dir(),
    }
}

impl Bridge {
    pub fn start(iv: &Interactive, cancel: Cancel) -> io::Result<Self> {
        let program = match &iv.program {
            Some(p) => p.clone(),
            None => std::env::current_exe()?,
        };
        let token = hex16()?;
        let dir = base_dir().join(format!("sel-askpass-{}", hex16()?));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let sock = dir.join("askpass.sock");
        let make = || -> io::Result<UnixListener> {
            let l = UnixListener::bind(&sock)?;
            std::fs::set_permissions(&sock, std::fs::Permissions::from_mode(0o600))?;
            l.set_nonblocking(true)?;
            Ok(l)
        };
        let listener = match make() {
            Ok(l) => l,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let ctx = Ctx {
            token: token.clone(),
            prompter: iv.prompter.clone(),
            stop: stop.clone(),
            alive: alive.clone(),
            busy: Arc::new(AtomicBool::new(false)),
            cancel,
        };
        let thread = thread::spawn(move || {
            while !ctx.stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let ctx = ctx.clone();
                        thread::spawn(move || handle(stream, &ctx));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(POLL / 2),
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            dir,
            sock,
            token,
            program,
            stop,
            alive,
            thread: Some(thread),
        })
    }
    /// ssh 자식에 줄 환경변수. 암호는 들어 있지 않다(토큰은 이 접속 시도에서만 유효하다).
    pub fn env(&self) -> Vec<(&'static str, OsString)> {
        vec![
            ("SSH_ASKPASS", self.program.clone().into_os_string()),
            ("SSH_ASKPASS_REQUIRE", "force".into()),
            (ENV_SOCK, self.sock.clone().into_os_string()),
            (ENV_TOKEN, self.token.clone().into()),
        ]
    }
    pub fn socket(&self) -> &Path {
        &self.sock
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.alive.store(false, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_file(&self.sock);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Clone)]
struct Ctx {
    token: String,
    prompter: Prompter,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    cancel: Cancel,
}

fn line(r: &mut impl BufRead, max: usize) -> io::Result<Vec<u8>> {
    let mut v = vec![];
    r.take(max as u64 + 1).read_until(b'\n', &mut v)?;
    if v.last() != Some(&b'\n') || v.len() > max {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    v.pop();
    Ok(v)
}

/// 요청 형식: `토큰\n힌트\n길이\n` 다음에 프롬프트 바이트. 응답: `O<텍스트>`, `N`(아니오), `C`(취소).
fn handle(stream: UnixStream, ctx: &Ctx) {
    let _ = serve(stream, ctx);
}
fn serve(mut stream: UnixStream, ctx: &Ctx) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut r = BufReader::new(stream.try_clone()?);
    let token = line(&mut r, 64)?;
    // 토큰이 다르면 아무 것도 돌려주지 않고 닫는다.
    if !ct_eq(&token, ctx.token.as_bytes()) {
        return Ok(());
    }
    let hint = String::from_utf8_lossy(&line(&mut r, 16)?).into_owned();
    let len: usize = String::from_utf8_lossy(&line(&mut r, 8)?)
        .parse()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    if len > MAX_PROMPT {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut prompt = vec![0u8; len];
    r.read_exact(&mut prompt)?;
    let prompt = String::from_utf8_lossy(&prompt).into_owned();
    // 한 연결당 동시 프롬프트는 하나뿐이다.
    if ctx.busy.swap(true, Ordering::AcqRel) {
        return stream.write_all(b"C");
    }
    let result = ask(ctx, prompt, &hint);
    ctx.busy.store(false, Ordering::Release);
    let confirm = hint == "confirm";
    match result {
        AskAnswer::Text(mut t) => {
            let mut out = Vec::with_capacity(t.len() + 1);
            out.push(b'O');
            out.extend_from_slice(&t);
            let r = stream.write_all(&out);
            wipe(&mut t);
            wipe(&mut out);
            r
        }
        AskAnswer::Yes if confirm => stream.write_all(b"O"),
        AskAnswer::Yes => stream.write_all(b"Oyes"),
        AskAnswer::No => stream.write_all(b"N"),
        AskAnswer::Abort => {
            ctx.cancel.cancel();
            stream.write_all(b"C")
        }
    }
}
fn ask(ctx: &Ctx, prompt: String, hint: &str) -> AskAnswer {
    let (tx, rx): (Sender<AskAnswer>, Receiver<AskAnswer>) = mpsc::channel();
    let kind = classify(&prompt, hint);
    (ctx.prompter)(AskReq {
        prompt,
        kind,
        reply: tx,
        alive: ctx.alive.clone(),
    });
    loop {
        if ctx.stop.load(Ordering::Acquire) || ctx.cancel.is_cancelled() {
            return AskAnswer::Abort;
        }
        match rx.recv_timeout(POLL) {
            Ok(a) => return a,
            Err(RecvTimeoutError::Timeout) => (),
            Err(RecvTimeoutError::Disconnected) => return AskAnswer::Abort,
        }
    }
}

/// askpass 모드 진입 조건: 소켓·토큰 환경변수가 모두 있고 인자가 정확히 하나(ssh가 넘긴 프롬프트)다.
/// 진입하면 종료 코드를 돌려주고, 아니면 `None`(일반 실행). 이 모드는 설정·히스토리를 읽지 않는다.
pub fn maybe_run(args: &[OsString]) -> Option<u8> {
    let sock = std::env::var_os(ENV_SOCK).filter(|s| !s.is_empty())?;
    let token = std::env::var_os(ENV_TOKEN).filter(|s| !s.is_empty())?;
    if args.len() != 1 {
        return None;
    }
    let hint = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    Some(run(Path::new(&sock), &token, &args[0], &hint))
}

/// 소켓에 질문을 보내고 답을 표준 출력에 쓴다. 종료 코드: 0 응답, 1 취소·실패.
pub fn run(sock: &Path, token: &OsString, prompt: &OsString, hint: &str) -> u8 {
    use std::os::unix::ffi::OsStrExt;
    let mut out = io::stdout().lock();
    let mut resp = match exchange(sock, token.as_bytes(), prompt.as_bytes(), hint) {
        Ok(r) => r,
        Err(_) => {
            crate::localized!(
                eprintln,
                "sel: 인증 요청을 앱에 전달하지 못했습니다",
                "sel: cannot relay authentication request"
            );
            return 1;
        }
    };
    let code = match resp.first() {
        Some(b'O') => {
            let ok = hint == "confirm" || {
                let mut text = resp[1..].to_vec();
                text.push(b'\n');
                let r = out.write_all(&text).and_then(|()| out.flush()).is_ok();
                wipe(&mut text);
                r
            };
            u8::from(!ok)
        }
        Some(b'N') if hint != "confirm" => {
            let _ = out.write_all(b"no\n");
            0
        }
        _ => 1,
    };
    wipe(&mut resp);
    code
}
fn exchange(sock: &Path, token: &[u8], prompt: &[u8], hint: &str) -> io::Result<Vec<u8>> {
    let mut s = UnixStream::connect(sock)?;
    let mut msg = Vec::with_capacity(prompt.len() + 96);
    msg.extend_from_slice(token);
    msg.push(b'\n');
    msg.extend_from_slice(hint.as_bytes());
    msg.push(b'\n');
    msg.extend_from_slice(prompt.len().to_string().as_bytes());
    msg.push(b'\n');
    msg.extend_from_slice(prompt);
    s.write_all(&msg)?;
    s.shutdown(std::net::Shutdown::Write)?;
    let mut resp = vec![];
    s.take(MAX_ANSWER as u64 + 2).read_to_end(&mut resp)?;
    if resp.is_empty() {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classify_prompts() {
        assert_eq!(classify("user@h's password: ", ""), AskKind::Secret);
        assert_eq!(
            classify("Enter passphrase for key '/k': ", ""),
            AskKind::Secret
        );
        assert_eq!(classify("Verification code: ", ""), AskKind::Secret);
        assert_eq!(classify("모르는 질문: ", ""), AskKind::Secret);
        assert_eq!(
            classify("Are you sure (yes/no/[fingerprint])? ", ""),
            AskKind::YesNo
        );
        assert_eq!(classify("Continue?", "confirm"), AskKind::YesNo);
        assert_eq!(classify("Touch your key", "none"), AskKind::Info);
    }
    #[test]
    fn ct_eq_works() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
    }
    #[test]
    fn wipe_clears() {
        let mut v = b"secret".to_vec();
        wipe(&mut v);
        assert!(v.is_empty());
    }
}
