//! 한 개의 SFTP 채널(보통 ssh 자식 프로세스 하나). 읽기 스레드 하나가 응답을 요청 ID별 채널로 나눠 준다.
use super::{
    askpass::Interactive,
    target::{INVALID_TARGET, Target},
    wire::{self, Packet, Reply, status, ty},
};
use crate::{config::RemoteConfig, vfs::Cancel};
use std::{
    collections::HashMap,
    ffi::OsString,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// 테스트용: 지금까지 ssh 프로세스를 띄운 횟수.
pub static SSH_SPAWNS: AtomicUsize = AtomicUsize::new(0);
const TICK: Duration = Duration::from_millis(100);
/// 응답을 기다리는 동안 취소·시간 제한을 확인하는 간격(취소가 100ms 안에 반영되도록 더 짧게 둔다).
const WAIT_TICK: Duration = Duration::from_millis(20);
/// 이 횟수만큼 연속으로 시간 초과가 나면 연결이 끊긴 것으로 본다.
const MAX_TIMEOUTS: u32 = 3;
const STDERR_TAIL: usize = 4096;

#[derive(Debug)]
struct ConnLost(String);
impl std::fmt::Display for ConnLost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {}",
            crate::i18n::pick("연결이 끊겼습니다", "Disconnected"),
            self.0
        )
    }
}
impl std::error::Error for ConnLost {}
/// 연결이 끊겨 대기 중이던 요청에 돌려주는 오류.
pub fn conn_lost(reason: &str) -> io::Error {
    io::Error::other(ConnLost(reason.to_owned()))
}
pub fn is_conn_lost(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|i| i.is::<ConnLost>())
}
fn timeout_error() -> io::Error {
    io::Error::other(crate::i18n::pick(
        "원격 서버가 응답하지 않습니다(시간 초과)",
        "Remote server timed out",
    ))
}
fn unexpected() -> io::Error {
    io::Error::other(crate::i18n::pick(
        "원격 서버의 응답이 예상과 다릅니다",
        "Unexpected server response",
    ))
}

enum Msg {
    Reply(Reply),
    Lost(String),
}
#[derive(Default)]
struct Pend {
    map: HashMap<u32, Sender<Msg>>,
    lost: Option<String>,
}
type LostHook = Box<dyn FnOnce(&str) + Send>;
#[derive(Default)]
struct Shared {
    pending: Mutex<Pend>,
    /// 연결이 끊길 때 한 번 호출되는 알림(`Session::watch`).
    hooks: Mutex<Vec<LostHook>>,
    /// 연속으로 응답이 늦은 횟수.
    timeouts: AtomicU32,
}
impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Pend> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn lose(&self, reason: &str) {
        let first = {
            let mut p = self.lock();
            let first = p.lost.is_none();
            if first {
                p.lost = Some(reason.to_owned())
            }
            for (_, tx) in p.map.drain() {
                let _ = tx.send(Msg::Lost(reason.to_owned()));
            }
            first
        };
        if first {
            // 잠금 밖에서 알림을 보낸다(알림이 다시 세션을 호출해도 안전하다).
            let hooks = std::mem::take(&mut *self.hooks.lock().unwrap_or_else(|e| e.into_inner()));
            for h in hooks {
                h(reason)
            }
        }
    }
}

/// 보낸 요청 하나. 버리면 등록을 지워 늦게 온 응답은 무시된다(취소).
pub struct Pending {
    id: u32,
    rx: Receiver<Msg>,
    shared: Arc<Shared>,
    timeout: Duration,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.shared.lock().map.remove(&self.id);
    }
}
impl Pending {
    /// 기다리지 않고 응답이 이미 왔는지만 확인한다.
    pub fn try_take(&self) -> Option<io::Result<Reply>> {
        match self.rx.try_recv() {
            Ok(Msg::Reply(r)) => {
                self.shared.timeouts.store(0, Ordering::Relaxed);
                Some(Ok(r))
            }
            Ok(Msg::Lost(why)) => Some(Err(conn_lost(&why))),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(conn_lost(crate::i18n::pick(
                "연결이 닫혔습니다",
                "Connection closed",
            )))),
        }
    }
    /// 20ms마다 취소와 전체 시간 제한을 확인하며 응답을 기다린다.
    pub fn wait(&self, cancel: &Cancel) -> io::Result<Reply> {
        let deadline = Instant::now() + self.timeout;
        loop {
            match self.rx.recv_timeout(WAIT_TICK) {
                Ok(Msg::Reply(r)) => {
                    self.shared.timeouts.store(0, Ordering::Relaxed);
                    return Ok(r);
                }
                Ok(Msg::Lost(why)) => return Err(conn_lost(&why)),
                Err(RecvTimeoutError::Timeout) => {
                    cancel.check()?;
                    if Instant::now() >= deadline {
                        // 연속으로 응답이 없으면 연결이 죽은 것으로 보고 끊김 처리한다.
                        let n = self.shared.timeouts.fetch_add(1, Ordering::Relaxed) + 1;
                        if n >= MAX_TIMEOUTS {
                            let why = crate::i18n::pick(
                                "서버가 응답하지 않습니다(연속 시간 초과)",
                                "Server unresponsive after repeated timeouts",
                            );
                            self.shared.lose(why);
                            return Err(conn_lost(why));
                        }
                        return Err(timeout_error());
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(conn_lost(crate::i18n::pick(
                        "연결이 닫혔습니다",
                        "Connection closed",
                    )));
                }
            }
        }
    }
}

pub struct Session {
    shared: Arc<Shared>,
    writer: Mutex<Box<dyn Write + Send>>,
    next_id: AtomicU32,
    child: Mutex<Option<Child>>,
    stderr: Arc<Mutex<Vec<u8>>>,
    pub cfg: RemoteConfig,
    /// INIT/VERSION 핸드셰이크로 측정한 기준 왕복 지연(RTT).
    pub rtt: Duration,
    home: OnceLock<PathBuf>,
    pub posix_rename: bool,
    closed: AtomicBool,
    watched: AtomicBool,
    pid: Option<u32>,
}

fn reader_loop(
    mut r: Box<dyn Read + Send>,
    shared: Arc<Shared>,
    ver: Sender<io::Result<(u32, Vec<String>)>>,
) {
    match wire::read_packet(&mut r) {
        Ok((ty::VERSION, body)) => {
            let _ = ver.send(wire::parse_version(&body));
        }
        Ok(_) => {
            let _ = ver.send(Err(io::Error::new(
                io::ErrorKind::InvalidData,
                crate::i18n::pick(
                    "SFTP 서버의 첫 응답이 올바르지 않습니다",
                    "Invalid initial SFTP response",
                ),
            )));
            shared.lose(crate::i18n::pick(
                "잘못된 첫 응답",
                "Invalid initial response",
            ));
            return;
        }
        Err(e) => {
            let _ = ver.send(Err(e));
            shared.lose(crate::i18n::pick(
                "서버가 응답 없이 연결을 닫았습니다",
                "Server closed connection without responding",
            ));
            return;
        }
    }
    loop {
        match wire::read_packet(&mut r) {
            Ok((t, body)) => match wire::parse_reply(t, &body) {
                Ok(Some((id, reply))) => {
                    let tx = shared.lock().map.remove(&id);
                    if let Some(tx) = tx {
                        let _ = tx.send(Msg::Reply(reply));
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    shared.lose(&crate::localized!(
                        format,
                        "잘못된 응답을 받았습니다({e})",
                        "Invalid response ({e})"
                    ));
                    return;
                }
            },
            Err(e) => {
                let why = if e.kind() == io::ErrorKind::UnexpectedEof {
                    crate::i18n::pick("서버가 연결을 닫았습니다", "Server closed the connection")
                        .to_owned()
                } else {
                    crate::error::describe(&e)
                };
                shared.lose(&why);
                return;
            }
        }
    }
}

/// 기본 설정(32 KiB, 8)일 때 측정 RTT 기반으로 `(chunk_bytes, inflight)`를 자동 선택한다.
pub fn auto_transfer_params(rtt: Duration, cfg: &RemoteConfig) -> (usize, usize) {
    let is_default = cfg.read_chunk_kib == 32 && cfg.inflight == 8;
    if !is_default {
        return (
            cfg.read_chunk_kib.clamp(4, 128) * 1024,
            cfg.inflight.clamp(1, 32),
        );
    }
    let inflight = if rtt < Duration::from_millis(5) {
        16 // LAN / localhost → 2 MiB 창
    } else if rtt < Duration::from_millis(40) {
        32 // 근거리 WAN → 4 MiB 창
    } else {
        64 // 고지연 WAN → 8 MiB 창
    };
    (128 * 1024, inflight)
}

impl Session {
    /// 이미 열린 입출력 한 쌍으로 핸드셰이크(INIT/VERSION 3)를 마친 세션을 만든다.
    pub fn start(
        reader: Box<dyn Read + Send>,
        mut writer: Box<dyn Write + Send>,
        child: Option<Child>,
        stderr: Arc<Mutex<Vec<u8>>>,
        cfg: RemoteConfig,
        cancel: &Cancel,
        handshake: Duration,
    ) -> io::Result<Arc<Self>> {
        let pid = child.as_ref().map(Child::id);
        let shared = Arc::new(Shared::default());
        let (vtx, vrx) = mpsc::channel();
        {
            let shared = shared.clone();
            thread::spawn(move || reader_loop(reader, shared, vtx));
        }
        // 실패하면 `session`이 버려지며 자식을 정리한다.
        let session = Arc::new(Self {
            shared,
            writer: Mutex::new(Box::new(io::sink())),
            next_id: AtomicU32::new(1),
            child: Mutex::new(child),
            stderr,
            cfg,
            rtt: Duration::ZERO,
            home: OnceLock::new(),
            posix_rename: false,
            closed: AtomicBool::new(false),
            watched: AtomicBool::new(false),
            pid,
        });
        let init_started = Instant::now();
        writer.write_all(&wire::init_packet())?;
        writer.flush()?;
        let deadline = Instant::now() + handshake;
        let (version, exts) = loop {
            match vrx.recv_timeout(TICK) {
                Ok(v) => break v?,
                Err(RecvTimeoutError::Timeout) => {
                    cancel.check()?;
                    if Instant::now() >= deadline {
                        return Err(timeout_error());
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
                }
            }
        };
        let rtt = init_started.elapsed();
        if version != 3 {
            return Err(io::Error::other(crate::localized!(
                format,
                "지원하지 않는 SFTP 버전입니다({version}). 버전 3만 지원합니다",
                "Unsupported SFTP version {version}. Only version 3 is supported."
            )));
        }
        let mut session = Arc::into_inner(session).expect("아직 공유되지 않았다");
        *session.writer.get_mut().unwrap_or_else(|e| e.into_inner()) = writer;
        session.rtt = rtt;
        session.posix_rename = exts.iter().any(|e| e == "posix-rename@openssh.com");
        Ok(Arc::new(session))
    }
    /// 측정된 RTT에 따라 전송 청크 크기(바이트)와 동시 요청 수(inflight)를 자동 조정한다.
    /// 사용자가 `config.toml`에서 기본값(32 KiB, 8) 외의 값을 명시하면 그 값을 그대로 따른다.
    pub fn transfer_params(&self) -> (usize, usize) {
        auto_transfer_params(self.rtt, &self.cfg)
    }
    /// ssh 자식의 PID(시험·진단용).
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }
    pub fn set_home(&self, home: PathBuf) {
        let _ = self.home.set(home);
    }
    pub fn home(&self) -> PathBuf {
        self.home
            .get()
            .cloned()
            .unwrap_or_else(|| PathBuf::from("/"))
    }
    pub fn is_lost(&self) -> bool {
        self.shared.lock().lost.is_some()
    }
    /// 연결이 끊길 때 한 번 호출할 알림을 등록한다. 세션마다 한 번만 등록되고, 이미 끊겼으면 즉시 호출한다.
    /// `shutdown`(사용자가 닫음)으로 끊긴 경우에는 호출하지 않는다.
    pub fn watch(&self, hook: impl FnOnce(&str) + Send + 'static) {
        if self.watched.swap(true, Ordering::AcqRel) {
            return;
        }
        let lost = {
            let p = self.shared.lock();
            if p.lost.is_none() {
                self.shared
                    .hooks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(Box::new(hook));
                return;
            }
            p.lost.clone()
        };
        if let Some(why) = lost
            && !self.closed.load(Ordering::Acquire)
        {
            hook(&why)
        }
    }
    pub fn lost_reason(&self) -> Option<String> {
        self.shared.lock().lost.clone()
    }
    pub fn stderr_tail(&self) -> String {
        let b = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&b).into_owned()
    }
    /// 요청을 보내고 응답 대기용 핸들을 돌려준다.
    pub fn start_req(
        self: &Arc<Self>,
        t: u8,
        fill: impl FnOnce(&mut Packet),
    ) -> io::Result<Pending> {
        let (tx, rx) = mpsc::channel();
        let id = {
            let mut p = self.shared.lock();
            if let Some(why) = &p.lost {
                return Err(conn_lost(why));
            }
            let mut id = self.next_id.fetch_add(1, Ordering::Relaxed);
            while id == 0 || p.map.contains_key(&id) {
                id = self.next_id.fetch_add(1, Ordering::Relaxed);
            }
            p.map.insert(id, tx);
            id
        };
        let pending = Pending {
            id,
            rx,
            shared: self.shared.clone(),
            timeout: Duration::from_secs(self.cfg.request_timeout_secs),
        };
        let mut packet = Packet::new(t);
        packet.u32(id);
        fill(&mut packet);
        let bytes = packet.finish();
        let sent = {
            let mut w = self.writer.lock().unwrap_or_else(|e| e.into_inner());
            w.write_all(&bytes).and_then(|()| w.flush())
        };
        if let Err(e) = sent {
            let why = crate::error::describe(&e);
            self.shared.lose(&why);
            return Err(conn_lost(&why));
        }
        Ok(pending)
    }
    pub fn call(
        self: &Arc<Self>,
        cancel: &Cancel,
        t: u8,
        fill: impl FnOnce(&mut Packet),
    ) -> io::Result<Reply> {
        self.start_req(t, fill)?.wait(cancel)
    }
    /// ssh 자식을 즉시 끝낸다. 대기 중인 요청은 연결 끊김 오류를 받는다.
    pub fn shutdown(&self) {
        self.closed.store(true, Ordering::Release);
        // 사용자가 닫는 경우에는 끊김 알림을 보내지 않는다.
        self.shared
            .hooks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.shared
            .lose(crate::i18n::pick("연결을 닫았습니다", "Connection closed"));
        let child = self.child.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut child) = child {
            // kill 직후 wait가 오래 걸리면 호출 스레드가 막히므로 별도 스레드에서 정리한다.
            thread::spawn(move || {
                let _ = child.kill();
                let _ = child.wait();
            });
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown()
    }
}

fn unexpected_status(code: u32, message: &str) -> io::Error {
    if code == status::OK {
        unexpected()
    } else {
        wire::status_error(code, message)
    }
}
pub fn expect_ok(r: Reply) -> io::Result<()> {
    match r {
        Reply::Status {
            code: status::OK, ..
        } => Ok(()),
        Reply::Status { code, message } => Err(wire::status_error(code, &message)),
        _ => Err(unexpected()),
    }
}
pub fn expect_handle(r: Reply) -> io::Result<Vec<u8>> {
    match r {
        Reply::Handle(h) => Ok(h),
        Reply::Status { code, message } => Err(unexpected_status(code, &message)),
        _ => Err(unexpected()),
    }
}
pub fn expect_attrs(r: Reply) -> io::Result<wire::Attrs> {
    match r {
        Reply::Attrs(a) => Ok(a),
        Reply::Status { code, message } => Err(unexpected_status(code, &message)),
        _ => Err(unexpected()),
    }
}
pub fn expect_name(r: Reply) -> io::Result<Vec<wire::NameEntry>> {
    match r {
        Reply::Name(n) => Ok(n),
        Reply::Status { code, message } => Err(unexpected_status(code, &message)),
        _ => Err(unexpected()),
    }
}

/// ssh를 띄워 세션을 만든다. 실패 메시지는 사용자에게 보일 한국어다.
pub fn connect(
    target: &Target,
    identity: Option<&Path>,
    cfg: &RemoteConfig,
    cancel: &Cancel,
) -> Result<Arc<Session>, String> {
    connect_with(target, identity, cfg, cancel, None)
}

/// 대화형 인증 대기 시간을 포함한 핸드셰이크 전체 제한(사용자가 입력하는 시간 포함).
const INTERACTIVE_HANDSHAKE: Duration = Duration::from_secs(600);

/// `connect`에 대화형 인증(askpass 브리지)을 선택적으로 붙인다. `auth`가 없거나
/// `cfg.interactive_auth`가 꺼져 있으면 `connect`와 완전히 같다(BatchMode).
pub fn connect_with(
    target: &Target,
    identity: Option<&Path>,
    cfg: &RemoteConfig,
    cancel: &Cancel,
    auth: Option<&Interactive>,
) -> Result<Arc<Session>, String> {
    // ssh 실행 이전에 검증한다.
    target
        .validate()
        .map_err(|_| crate::i18n::message(INVALID_TARGET).to_owned())?;
    #[cfg(windows)]
    let _ = auth;
    #[cfg(unix)]
    use super::askpass::Bridge;
    #[cfg(unix)]
    let auth = auth.filter(|_| cfg.interactive_auth);
    // 브리지는 이 함수가 끝날 때(성공·실패·취소) 소켓과 디렉터리를 지운다.
    #[cfg(unix)]
    let bridge = match auth {
        Some(iv) => Some(Bridge::start(iv, cancel.clone()).map_err(|e| {
            crate::localized!(
                format,
                "인증 브리지를 만들 수 없습니다: {}",
                "Cannot create authentication bridge: {}",
                crate::error::describe(&e)
            )
        })?),
        None => None,
    };
    let mut args_cfg = cfg.clone();
    #[cfg(unix)]
    let interactive = bridge.is_some();
    #[cfg(windows)]
    let interactive = false;
    args_cfg.interactive_auth = interactive;
    let args: Vec<OsString> = target.ssh_args(&args_cfg, identity);
    let mut cmd = Command::new("ssh");
    #[cfg(unix)]
    if let Some(b) = &bridge {
        cmd.envs(b.env());
    }
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // 앱의 프로세스 그룹과 분리해 터미널 시그널이 ssh로 가지 않게 한다.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);

    SSH_SPAWNS.fetch_add(1, Ordering::SeqCst);
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            crate::i18n::pick(
                "ssh 명령을 찾을 수 없습니다(OpenSSH 클라이언트 필요)",
                "ssh not found (OpenSSH client required)",
            )
            .to_owned()
        } else {
            crate::localized!(
                format,
                "ssh를 실행할 수 없습니다: {}",
                "Cannot start ssh: {}",
                crate::error::describe(&e)
            )
        }
    })?;
    let stdin = child.stdin.take().expect("piped");
    let stdout = child.stdout.take().expect("piped");
    let mut stderr_pipe = child.stderr.take().expect("piped");
    let tail = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(AtomicBool::new(false));
    {
        let (tail, done) = (tail.clone(), done.clone());
        thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n) = stderr_pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut t = tail.lock().unwrap_or_else(|e| e.into_inner());
                t.extend_from_slice(&buf[..n]);
                let extra = t.len().saturating_sub(STDERR_TAIL);
                t.drain(..extra);
            }
            done.store(true, Ordering::Release);
        });
    }
    let handshake = if interactive {
        INTERACTIVE_HANDSHAKE
    } else {
        Duration::from_secs(cfg.connect_timeout_secs + 10)
    };
    let started = Session::start(
        Box::new(stdout),
        Box::new(stdin),
        Some(child),
        tail.clone(),
        cfg.clone(),
        cancel,
        handshake,
    );
    match started {
        Ok(s) => Ok(s),
        Err(e) => {
            if cancel.is_cancelled() {
                return Err(crate::i18n::pick("취소", "Cancel").into());
            }
            // 자식이 종료되며 남긴 stderr를 잠깐 기다려 모은다.
            let until = Instant::now() + Duration::from_millis(1500);
            while !done.load(Ordering::Acquire) && Instant::now() < until {
                thread::sleep(Duration::from_millis(10));
            }
            let text = String::from_utf8_lossy(&tail.lock().unwrap_or_else(|e| e.into_inner()))
                .into_owned();
            Err(super::interpret_error_in(&text, target, &e, interactive))
        }
    }
}

pub fn path_bytes(p: &Path) -> std::borrow::Cow<'_, [u8]> {
    let raw = p.as_os_str().as_encoded_bytes();
    #[cfg(windows)]
    if raw.contains(&b'\\') {
        return std::borrow::Cow::Owned(
            raw.iter()
                .map(|&b| if b == b'\\' { b'/' } else { b })
                .collect(),
        );
    }
    std::borrow::Cow::Borrowed(raw)
}

#[cfg(test)]
mod auto_tune_tests {
    use super::*;

    #[test]
    fn tunes_window_from_rtt_and_respects_user_overrides() {
        let def = RemoteConfig::default();
        assert_eq!(
            auto_transfer_params(Duration::from_millis(1), &def),
            (128 * 1024, 16)
        );
        assert_eq!(
            auto_transfer_params(Duration::from_millis(20), &def),
            (128 * 1024, 32)
        );
        assert_eq!(
            auto_transfer_params(Duration::from_millis(120), &def),
            (128 * 1024, 64)
        );
        let custom = RemoteConfig {
            read_chunk_kib: 64,
            inflight: 4,
            ..RemoteConfig::default()
        };
        assert_eq!(
            auto_transfer_params(Duration::from_millis(200), &custom),
            (64 * 1024, 4)
        );
    }
}
