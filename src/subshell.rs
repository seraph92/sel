//! 상주 서브셸: 상태 기계, 출력 버퍼, 입출력 중계, cwd 동기화 로직.
//!
//! 패널은 대체 화면, 셸은 터미널의 일반 화면을 쓴다. 서브셸 동안 이 모듈이 stdin/stdout 과
//! PTY 마스터 사이의 바이트를 그대로 중계하고 `Ctrl+]`(0x1D)만 가로채 패널로 돌아간다.
//! `unsafe`는 쓰지 않는다(필요한 libc 호출은 모두 `crate::pty` 안에 있다).
use crate::{config::SubshellConfig, pty::Pty};
use crossterm::{
    cursor::Show,
    event::{Event, KeyCode, KeyEvent, KeyModifiers},
    execute,
    style::Print,
    terminal::{
        Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
        enable_raw_mode,
    },
};
use std::{
    collections::VecDeque,
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, RawFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    process::ExitStatus,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// 서브셸에서 패널로 돌아오는 키(`Ctrl+]`).
pub const SWITCH_BYTE: u8 = 0x1D;
pub const NESTED_MESSAGE: &str = "이미 서브셸 안에서 실행 중입니다";
/// 복귀 때 일반 화면이 아닌 터미널 모드를 되돌리는 시퀀스(마우스·붙여넣기·커서 키·키패드·SGR).
const RESET_MODES: &str =
    "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b>\x1b[0m";

/// 읽기 스레드와 메인 스레드가 공유하는 출력 버퍼. 가득 차면 오래된 바이트부터 버린다.
pub struct RingBuf {
    cap: usize,
    data: VecDeque<u8>,
    dropped: u64,
}
impl RingBuf {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            data: VecDeque::new(),
            dropped: 0,
        }
    }
    pub fn push(&mut self, bytes: &[u8]) {
        if bytes.len() >= self.cap {
            self.dropped += (self.data.len() + bytes.len() - self.cap) as u64;
            self.data.clear();
            self.data.extend(&bytes[bytes.len() - self.cap..]);
            return;
        }
        let excess = (self.data.len() + bytes.len()).saturating_sub(self.cap);
        if excess > 0 {
            self.data.drain(..excess);
            self.dropped += excess as u64;
        }
        self.data.extend(bytes);
    }
    pub fn len(&self) -> usize {
        self.data.len()
    }
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
    /// 지금까지 버려진 바이트 수.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
    /// 보관한 내용을 모두 꺼낸다.
    pub fn take(&mut self) -> Vec<u8> {
        self.data.drain(..).collect()
    }
}

/// 첫 `Ctrl+]`(0x1D)의 위치.
pub fn scan_switch(chunk: &[u8]) -> Option<usize> {
    chunk.iter().position(|&b| b == SWITCH_BYTE)
}

/// 서브셸 안에서 sel 을 중첩 실행하는 환경인가(`SEL_SUBSHELL`이 비어 있지 않게 설정됨).
pub fn is_nested(var: Option<&OsStr>) -> bool {
    var.is_some_and(|v| !v.is_empty())
}

/// 설정의 셸 > `$SHELL` > `/bin/sh` 순으로 고른다.
pub fn pick_shell(configured: &str, env_shell: Option<&OsStr>) -> PathBuf {
    if !configured.is_empty() {
        return PathBuf::from(configured);
    }
    match env_shell {
        Some(s) if !s.is_empty() => PathBuf::from(s),
        _ => PathBuf::from("/bin/sh"),
    }
}

/// 셸에 주입할 `cd` 명령(앞의 `\x15`는 입력 줄 지우기, 앞 공백은 히스토리 제외용).
/// 제어 문자(개행·NUL 포함)가 있는 경로는 `None`.
pub fn cd_command(path: &Path) -> Option<Vec<u8>> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.iter().any(|&b| b < 0x20 || b == 0x7f) {
        return None;
    }
    let mut out = b"\x15 cd -- '".to_vec();
    for &b in bytes {
        if b == b'\'' {
            out.extend_from_slice(b"'\\''")
        } else {
            out.push(b)
        }
    }
    out.extend_from_slice(b"'\n");
    Some(out)
}

/// 셸 종료 안내 문구.
pub fn exit_message(code: Option<i32>, signal: Option<i32>) -> String {
    match (code, signal) {
        (Some(n), _) => crate::localized!(
            format,
            "서브셸이 종료되었습니다(종료 코드 {n})",
            "Subshell exited (code {n})"
        ),
        (None, Some(n)) => crate::localized!(
            format,
            "서브셸이 종료되었습니다(신호 {n})",
            "Subshell exited (signal {n})"
        ),
        (None, None) => crate::i18n::pick("서브셸이 종료되었습니다", "Subshell exited").into(),
    }
}
fn status_message(status: ExitStatus) -> String {
    let (code, signal) = crate::pty::describe_status(status);
    exit_message(code, signal)
}

/// 패널로 되돌려 줄 바이트를 키 이벤트로 바꾼다. 해석하지 못하는 시퀀스는 버린다.
pub fn bytes_to_events(bytes: &[u8]) -> Vec<Event> {
    let key = |code, mods| Event::Key(KeyEvent::new(code, mods));
    let none = KeyModifiers::NONE;
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        match b {
            0x1b => {
                let Some(&next) = bytes.get(i) else {
                    out.push(key(KeyCode::Esc, none));
                    continue;
                };
                if next == b'[' || next == b'O' {
                    let start = i + 1;
                    let mut end = start;
                    while end < bytes.len() && !(0x40..=0x7e).contains(&bytes[end]) {
                        end += 1;
                    }
                    if end >= bytes.len() {
                        i = bytes.len();
                        continue;
                    }
                    let params = std::str::from_utf8(&bytes[start..end]).unwrap_or_default();
                    if let Some(event) = csi_key(next == b'O', params, bytes[end]) {
                        out.push(event)
                    }
                    i = end + 1;
                } else if (0x20..0x80).contains(&next) {
                    i += 1;
                    out.push(key(KeyCode::Char(next as char), KeyModifiers::ALT));
                } else {
                    out.push(key(KeyCode::Esc, none));
                }
            }
            b'\r' | b'\n' => out.push(key(KeyCode::Enter, none)),
            b'\t' => out.push(key(KeyCode::Tab, none)),
            0x7f | 0x08 => out.push(key(KeyCode::Backspace, none)),
            0x00 => out.push(key(KeyCode::Char(' '), KeyModifiers::CONTROL)),
            // crossterm 은 0x1C~0x1F 를 ctrl+4..7 로 해석한다. 같은 경로로 정규화되도록 같게 만든다.
            0x1c..=0x1f => out.push(key(
                KeyCode::Char((b - 0x1c + b'4') as char),
                KeyModifiers::CONTROL,
            )),
            0x01..=0x1a => out.push(key(
                KeyCode::Char((b + 0x60) as char),
                KeyModifiers::CONTROL,
            )),
            0x20..=0x7e => out.push(key(KeyCode::Char(b as char), none)),
            _ => {
                let len = match b {
                    0xc0..=0xdf => 2,
                    0xe0..=0xef => 3,
                    0xf0..=0xf7 => 4,
                    _ => continue,
                };
                let end = (i - 1 + len).min(bytes.len());
                if let Ok(s) = std::str::from_utf8(&bytes[i - 1..end])
                    && let Some(c) = s.chars().next()
                {
                    out.push(key(KeyCode::Char(c), none));
                    i = end;
                }
            }
        }
    }
    out
}

fn csi_key(ss3: bool, params: &str, fin: u8) -> Option<Event> {
    let mut parts = params.split(';');
    let first: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(1);
    let modifier: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(1);
    let mut mods = KeyModifiers::NONE;
    let bits = modifier.saturating_sub(1);
    if bits & 1 != 0 {
        mods |= KeyModifiers::SHIFT
    }
    if bits & 2 != 0 {
        mods |= KeyModifiers::ALT
    }
    if bits & 4 != 0 {
        mods |= KeyModifiers::CONTROL
    }
    let code = match fin {
        b'A' => KeyCode::Up,
        b'B' => KeyCode::Down,
        b'C' => KeyCode::Right,
        b'D' => KeyCode::Left,
        b'H' => KeyCode::Home,
        b'F' => KeyCode::End,
        b'P' if ss3 => KeyCode::F(1),
        b'Q' if ss3 => KeyCode::F(2),
        b'R' if ss3 => KeyCode::F(3),
        b'S' if ss3 => KeyCode::F(4),
        b'~' if !ss3 => match first {
            1 | 7 => KeyCode::Home,
            2 => KeyCode::Insert,
            3 => KeyCode::Delete,
            4 | 8 => KeyCode::End,
            5 => KeyCode::PageUp,
            6 => KeyCode::PageDown,
            11..=15 => KeyCode::F((first - 10) as u8),
            17..=21 => KeyCode::F((first - 11) as u8),
            23 | 24 => KeyCode::F((first - 12) as u8),
            _ => return None,
        },
        _ => return None,
    };
    Some(Event::Key(KeyEvent::new(code, mods)))
}

#[derive(Default)]
struct Inner {
    visible: bool,
    ring: Option<RingBuf>,
}
struct Shared {
    inner: Mutex<Inner>,
    /// 오버레이용 화면 격자. 읽기 스레드가 출력 바이트를 계속 먹인다.
    screen: Mutex<crate::vt::Screen>,
    stop: AtomicBool,
    eof: AtomicBool,
}
fn lock(shared: &Shared) -> MutexGuard<'_, Inner> {
    shared.inner.lock().unwrap_or_else(|e| e.into_inner())
}
fn lock_screen(shared: &Shared) -> MutexGuard<'_, crate::vt::Screen> {
    shared.screen.lock().unwrap_or_else(|e| e.into_inner())
}
fn write_stdout(bytes: &[u8]) {
    let mut out = io::stdout().lock();
    let _ = out.write_all(bytes);
    let _ = out.flush();
}

/// 마스터를 계속 읽어 보이는 동안은 곧바로 화면에, 아니면 링 버퍼에 둔다.
fn read_loop(file: File, shared: Arc<Shared>) {
    let mut buf = vec![0u8; 16 * 1024];
    let fd = file.as_raw_fd();
    let mut reader = &file;
    while !shared.stop.load(Ordering::Relaxed) {
        match crate::pty::wait_readable(fd, 100) {
            Ok(false) => continue,
            Ok(true) => (),
            Err(_) => break,
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                {
                    let mut inner = lock(&shared);
                    if inner.visible {
                        write_stdout(&buf[..n])
                    } else if let Some(ring) = &mut inner.ring {
                        ring.push(&buf[..n])
                    }
                }
                // 릴레이를 먼저 끝낸 뒤 화면 격자에 먹인다(락은 이 호출 동안만).
                lock_screen(&shared).feed(&buf[..n]);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            // 슬레이브가 모두 닫히면 리눅스는 EIO 를 돌려준다.
            Err(_) => break,
        }
    }
    shared.eof.store(true, Ordering::SeqCst);
}

/// 실행 중인 셸과 그 부속 자원.
struct Running {
    pty: Pty,
    shared: Arc<Shared>,
    reader: Option<JoinHandle<()>>,
    input: File,
    entered_before: bool,
}
impl Running {
    fn start(shell: &Path, cwd: &Path, size: (u16, u16), buffer_kib: usize) -> io::Result<Self> {
        let pty = crate::pty::spawn(shell, crate::pty::shell_args(shell), cwd, size, &[])?;
        let input = File::from(pty.master.try_clone()?);
        let source = File::from(pty.master.try_clone()?);
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                visible: false,
                ring: Some(RingBuf::new(buffer_kib * 1024)),
            }),
            screen: Mutex::new(crate::vt::Screen::new(size.0.into(), size.1.into())),
            stop: AtomicBool::new(false),
            eof: AtomicBool::new(false),
        });
        let thread_shared = shared.clone();
        let reader = std::thread::Builder::new()
            .name("subshell-reader".into())
            .spawn(move || read_loop(source, thread_shared))?;
        Ok(Self {
            pty,
            shared,
            reader: Some(reader),
            input,
            entered_before: false,
        })
    }
    /// 셸·읽기 스레드를 정리한다. 여러 번 불러도 안전하다.
    fn shutdown(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.pty.hangup_and_reap();
        if let Some(handle) = self.reader.take() {
            let _ = handle.join();
        }
    }
    fn write_input(&self, mut data: &[u8]) -> io::Result<()> {
        let fd = self.input.as_raw_fd();
        let mut file = &self.input;
        while !data.is_empty() {
            match file.write(data) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => data = &data[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    // 셸이 입력을 받지 않는 동안 기다린다. 셸이 사라졌으면 남은 입력은 버린다.
                    if !crate::pty::wait_writable(fd, 100)?
                        && self.shared.eof.load(Ordering::SeqCst)
                    {
                        return Ok(());
                    }
                }
                Err(e) if e.raw_os_error() == Some(libc::EIO) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    /// 읽기 스레드가 EOF 를 알렸거나 자식이 끝났으면 종료 상태를 돌려준다.
    fn poll_exit(&mut self) -> io::Result<Option<ExitStatus>> {
        if let Some(status) = self.pty.try_wait()? {
            return Ok(Some(status));
        }
        if self.shared.eof.load(Ordering::SeqCst) {
            // 출력 쪽이 닫혔다. 곧 끝나야 하므로 잠깐 기다리고, 그래도 살아 있으면 정리한다.
            let end = Instant::now() + Duration::from_millis(500);
            while Instant::now() < end {
                if let Some(status) = self.pty.try_wait()? {
                    return Ok(Some(status));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            self.pty.hangup_and_reap();
            return self.pty.try_wait();
        }
        Ok(None)
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.shutdown()
    }
}

enum State {
    None,
    Running(Box<Running>),
}

/// 한 번의 방문 결과.
#[derive(Default)]
pub struct Visit {
    /// 상태 줄에 보일 안내(종료·거절).
    pub message: Option<String>,
    /// 오류 대화상자로 보일 시작 실패 사유.
    pub error: Option<String>,
    /// 복귀 후 활성 패널을 옮길 셸의 현재 디렉터리.
    pub sync: Option<PathBuf>,
    /// `Ctrl+]` 뒤에 같은 입력 덩어리에 있던 바이트(패널 입력으로 되돌린다).
    pub pending: Vec<Event>,
}
/// 방문에 필요한 정보(활성 패널 기준).
pub struct EnterRequest {
    /// 활성 패널이 로컬이면 그 경로.
    pub local: Option<PathBuf>,
    pub last_local: PathBuf,
    pub config: SubshellConfig,
}
/// 메인 루프가 주기적으로 확인하는 상태.
#[derive(Default)]
pub struct Tick {
    /// 셸이 실행 중이고 프롬프트 대기가 아니다.
    pub busy: bool,
    /// 패널이 보이는 동안 셸이 끝났다면 안내 문구.
    pub exited: Option<String>,
}

pub struct Subshell {
    state: State,
}
impl Default for Subshell {
    fn default() -> Self {
        Self::new()
    }
}

/// 패널 화면으로 돌아갈 때 터미널을 복원한다. 중계 중 어떤 오류·패닉에서도 `Drop`이 복원한다.
struct ScreenGuard {
    restored: bool,
}
impl ScreenGuard {
    fn begin() -> io::Result<Self> {
        // 서브셸로 가는 동안 쌓인 패널용 입력은 버린다.
        while crossterm::event::poll(Duration::ZERO)? {
            crossterm::event::read()?;
        }
        let guard = Self { restored: false };
        execute!(
            io::stdout(),
            crossterm::event::DisableMouseCapture,
            LeaveAlternateScreen,
            Show
        )?;
        Ok(guard)
    }
    fn restore(&mut self) -> io::Result<()> {
        self.restored = true;
        // 셸이 터미널을 이상한 모드로 남겼을 수 있어 raw 설정을 다시 적용한다.
        let _ = disable_raw_mode();
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            Print(RESET_MODES),
            EnterAlternateScreen,
            crossterm::event::EnableMouseCapture,
            Clear(ClearType::All)
        )
    }
}
impl Drop for ScreenGuard {
    fn drop(&mut self) {
        if !self.restored {
            let _ = self.restore();
        }
    }
}

enum RelayEnd {
    Switch(Vec<u8>),
    Exited(ExitStatus),
}

fn terminal_size() -> (u16, u16) {
    crossterm::terminal::size().unwrap_or((80, 24))
}

impl Subshell {
    pub fn new() -> Self {
        Self { state: State::None }
    }
    pub fn is_running(&self) -> bool {
        matches!(self.state, State::Running(_))
    }
    /// 셸의 PID(실행 중일 때).
    pub fn pid(&self) -> Option<u32> {
        match &self.state {
            State::Running(r) => Some(r.pty.child.id()),
            State::None => None,
        }
    }
    /// 메인 루프 주기 점검: 한가함 여부와 패널 화면 중 셸 종료 감지.
    pub fn tick(&mut self) -> Tick {
        let State::Running(run) = &mut self.state else {
            return Tick::default();
        };
        match run.poll_exit() {
            Ok(Some(status)) => {
                let message = status_message(status);
                self.state = State::None;
                Tick {
                    busy: false,
                    exited: Some(message),
                }
            }
            Ok(None) => Tick {
                busy: !run.pty.is_idle(),
                exited: None,
            },
            Err(_) => Tick::default(),
        }
    }
    /// 서브셸 화면의 복제본(셸이 실행 중이 아니면 `None`).
    pub fn peek(&self) -> Option<crate::vt::Snapshot> {
        match &self.state {
            State::Running(r) => Some(lock_screen(&r.shared).snapshot()),
            State::None => None,
        }
    }
    /// sel 종료 때 셸과 자식을 정리한다.
    pub fn shutdown(&mut self) {
        if let State::Running(run) = &mut self.state {
            run.shutdown();
        }
        self.state = State::None;
    }

    /// 서브셸 화면으로 들어가 `Ctrl+]`/셸 종료까지 중계한다. 화면은 어떤 경로로든 패널로 복원된다.
    pub fn enter(&mut self, request: &EnterRequest) -> io::Result<Visit> {
        if is_nested(std::env::var_os("SEL_SUBSHELL").as_deref()) {
            return Ok(Visit {
                message: Some(crate::i18n::message(NESTED_MESSAGE).into()),
                ..Visit::default()
            });
        }
        // 패널이 보이는 동안 이미 끝난 셸은 새로 시작하기 전에 정리한다.
        if let State::Running(run) = &mut self.state
            && run.poll_exit().ok().flatten().is_some()
        {
            self.state = State::None;
        }
        if matches!(self.state, State::None) {
            let cwd = request.local.as_deref().unwrap_or(&request.last_local);
            let shell = pick_shell(&request.config.shell, std::env::var_os("SHELL").as_deref());
            let size = terminal_size();
            match Running::start(&shell, cwd, size, request.config.buffer_kib) {
                Ok(run) => self.state = State::Running(Box::new(run)),
                Err(e) => {
                    return Ok(Visit {
                        error: Some(format!(
                            "{}: {}",
                            shell.display(),
                            crate::error::describe(&e)
                        )),
                        ..Visit::default()
                    });
                }
            }
        } else if request.config.cd_on_enter
            && let State::Running(run) = &self.state
        {
            inject_cd(run, request.local.as_deref());
        }
        let State::Running(run) = &mut self.state else {
            unreachable!()
        };
        let mut guard = ScreenGuard::begin()?;
        let relay = relay(run);
        // 화면 전환 순서: 먼저 셸 출력 표시를 끄고 그다음 패널 화면으로 복원한다.
        lock(&run.shared).visible = false;
        let restored = guard.restore();
        let end = relay?;
        restored?;
        let mut visit = Visit::default();
        match end {
            RelayEnd::Switch(rest) => {
                if request.config.sync_cwd {
                    visit.sync = run.pty.cwd().filter(|d| d.is_dir());
                }
                visit.pending = bytes_to_events(&rest);
            }
            RelayEnd::Exited(status) => {
                visit.message = Some(status_message(status));
                if let State::Running(mut run) = std::mem::replace(&mut self.state, State::None) {
                    run.shutdown();
                }
            }
        }
        Ok(visit)
    }
}

/// 셸이 한가하고 디렉터리가 다르면 `cd`를 입력해 넣는다.
fn inject_cd(run: &Running, local: Option<&Path>) {
    let Some(dir) = local else { return };
    if !run.pty.is_idle() {
        return;
    }
    let target = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    if run.pty.cwd().is_some_and(|c| c == target) {
        return;
    }
    if let Some(command) = cd_command(&target) {
        let _ = run.write_input(&command);
    }
}

/// 서브셸 화면의 입출력 중계.
fn relay(run: &mut Running) -> io::Result<RelayEnd> {
    let size = terminal_size();
    run.pty.resize(size.0, size.1)?;
    lock_screen(&run.shared).resize(size.0.into(), size.1.into());
    // 보류했던 출력을 재생하고 이후 출력은 곧바로 화면으로 보낸다.
    let reentry = run.entered_before;
    run.entered_before = true;
    {
        let mut inner = lock(&run.shared);
        if let Some(ring) = &mut inner.ring {
            let data = ring.take();
            if !data.is_empty() {
                write_stdout(&data)
            }
        }
        inner.visible = true;
    }
    if reentry && !run.pty.is_idle() {
        // 전체 화면 프로그램(vim, less 등)이 다시 그리도록 한다.
        run.pty.signal_foreground(libc::SIGWINCH);
    }
    let stdin: RawFd = 0;
    let mut buf = [0u8; 4096];
    let mut known = size;
    let mut last_check = Instant::now();
    loop {
        if let Some(status) = run.poll_exit()? {
            return Ok(RelayEnd::Exited(status));
        }
        if crate::pty::wait_readable(stdin, 100)? {
            match crate::pty::read_fd(stdin, &mut buf) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        crate::i18n::pick("표준 입력이 닫혔습니다", "Standard input closed"),
                    ));
                }
                Ok(n) => match scan_switch(&buf[..n]) {
                    Some(at) => {
                        run.write_input(&buf[..at])?;
                        return Ok(RelayEnd::Switch(buf[at + 1..n].to_vec()));
                    }
                    None => run.write_input(&buf[..n])?,
                },
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        if last_check.elapsed() >= Duration::from_millis(100) {
            last_check = Instant::now();
            let now = terminal_size();
            if now != known {
                known = now;
                run.pty.resize(now.0, now.1)?;
                lock_screen(&run.shared).resize(now.0.into(), now.1.into());
            }
        }
    }
}
