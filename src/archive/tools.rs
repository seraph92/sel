//! 시스템 압축 도구(bzip2/xz/zstd/7z) 탐색과 자식 프로세스 관리.
//!
//! 자식은 셸을 거치지 않고 개별 인자로 실행한다. 취소·종료·오류·`Drop`에서 반드시
//! `kill`+`wait`로 정리하며, 표준 오류의 꼬리를 오류 메시지에 붙인다.
use crate::vfs::Cancel;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// 압축 해제·색인에 쓰는 외부 도구.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Bzip2,
    Xz,
    Zstd,
    SevenZip,
}

impl Tool {
    /// 설정 `[archive] tools`의 키이자 안내 문구에 쓰는 명령 이름.
    pub fn key(self) -> &'static str {
        match self {
            Tool::Bzip2 => "bzip2",
            Tool::Xz => "xz",
            Tool::Zstd => "zstd",
            Tool::SevenZip => "7z",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        [Tool::Bzip2, Tool::Xz, Tool::Zstd, Tool::SevenZip]
            .into_iter()
            .find(|t| t.key() == key)
    }
    /// `PATH`에서 차례로 찾을 이름(7z는 대체 이름을 함께 찾는다).
    fn candidates(self) -> &'static [&'static str] {
        match self {
            Tool::Bzip2 => &["bzip2"],
            Tool::Xz => &["xz"],
            Tool::Zstd => &["zstd"],
            Tool::SevenZip => &["7z", "7za", "7zz"],
        }
    }
}

/// 도구가 없을 때의 안내 문구.
pub fn missing_message(tool: Tool) -> String {
    crate::localized!(
        format,
        "이 형식은 '{}' 명령이 필요합니다. 설치하세요",
        "Install '{}' to open this format",
        tool.key()
    )
}

/// 명령 경로 덮어쓰기 표(`[archive] tools`). 비어 있으면 모두 `PATH`에서 찾는다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    overrides: HashMap<Tool, PathBuf>,
}

impl Tools {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set(&mut self, tool: Tool, path: PathBuf) {
        self.overrides.insert(tool, path);
    }
    /// 실행할 명령의 경로를 정한다. 지정 경로가 있으면 그것만 쓰고 없으면 오류다.
    pub fn resolve(&self, tool: Tool) -> io::Result<PathBuf> {
        if let Some(p) = self.overrides.get(&tool) {
            return find(p).ok_or_else(|| io::Error::other(missing_message(tool)));
        }
        for name in tool.candidates() {
            if let Some(p) = find(Path::new(name)) {
                return Ok(p);
            }
        }
        Err(io::Error::other(missing_message(tool)))
    }
}

#[cfg(windows)]
fn executable(p: &Path) -> bool {
    p.is_file()
}
#[cfg(unix)]
fn executable(p: &Path) -> bool {
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// 경로 구분자가 있으면 그 경로를, 없으면 `PATH`를 찾는다.
fn find(p: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let exe = p.with_extension("exe");
    #[cfg(windows)]
    let p = if p.extension().is_none() {
        exe.as_path()
    } else {
        p
    };
    if p.components().count() > 1 || p.is_absolute() {
        return executable(p).then(|| p.to_owned());
    }
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|d| d.join(p))
        .find(|c| executable(c))
}

static GLOBAL: RwLock<Option<Tools>> = RwLock::new(None);

/// 앱 설정을 반영한다(시작·`ReloadConfig`).
pub fn set_global(tools: Tools) {
    *GLOBAL.write().unwrap_or_else(|e| e.into_inner()) = Some(tools);
}

/// 현재 설정의 도구 표.
pub fn global() -> Tools {
    GLOBAL
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// 도구가 비정상 종료했다는 오류(표준 오류 꼬리 포함).
#[derive(Debug)]
pub struct ToolFailed(pub String);
impl std::fmt::Display for ToolFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ToolFailed {}

/// 오류가 `ToolFailed`이면 그 문구를 그대로 쓰도록 구분한다.
pub fn is_tool_failure(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<ToolFailed>())
}

const TAIL_BYTES: usize = 2048;

fn tail_text(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let last = lines
        .iter()
        .rev()
        .take(3)
        .rev()
        .copied()
        .collect::<Vec<_>>();
    let joined = last.join(" / ");
    let clipped: String = joined.chars().take(300).collect();
    crate::text::sanitize_display(&clipped)
}

/// 실행 중인 자식. `Drop`이 `kill`+`wait`를 보장한다.
struct Proc {
    name: String,
    child: Arc<Mutex<Child>>,
    tail: Arc<Mutex<Vec<u8>>>,
    drain: Option<JoinHandle<()>>,
    watcher: Option<JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    cancel: Cancel,
    reaped: bool,
}

impl Proc {
    fn kill(&self) {
        let mut c = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = c.kill();
    }
    /// 종료를 기다린다. 취소되면 죽이고 `Interrupted`를 돌려준다.
    fn wait(&mut self, allow_warning: bool) -> io::Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if self.cancel.is_cancelled() {
                self.kill();
            }
            let polled = self
                .child
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .try_wait();
            match polled? {
                Some(s) => break s,
                None if Instant::now() >= deadline => {
                    self.kill();
                    self.reap();
                    return Err(io::Error::other(ToolFailed(crate::localized!(
                        format,
                        "'{}' 명령이 끝나지 않아 중단했습니다",
                        "Stopped unresponsive command '{}'",
                        self.name
                    ))));
                }
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        };
        self.reaped = true;
        if let Some(h) = self.drain.take() {
            let _ = h.join();
        }
        self.cancel.check()?;
        let ok = status.success() || (allow_warning && status.code() == Some(1));
        if ok {
            return Ok(());
        }
        let tail = tail_text(&self.tail.lock().unwrap_or_else(|e| e.into_inner()));
        let how = status.code().map_or_else(
            || crate::i18n::pick("신호로 종료", "terminated by signal").to_string(),
            |c| crate::localized!(format, "종료 코드 {c}", "exit code {c}"),
        );
        Err(io::Error::other(ToolFailed(if tail.is_empty() {
            crate::localized!(
                format,
                "'{}' 명령이 실패했습니다({how})",
                "'{}' failed ({how})",
                self.name
            )
        } else {
            crate::localized!(
                format,
                "'{}' 명령이 실패했습니다({how}): {tail}",
                "'{}' failed ({how}): {tail}",
                self.name
            )
        })))
    }
    fn reap(&mut self) {
        if !self.reaped {
            self.kill();
            let _ = self.child.lock().unwrap_or_else(|e| e.into_inner()).wait();
            self.reaped = true;
        }
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.reap();
        if let Some(w) = self.watcher.take() {
            w.thread().unpark();
            let _ = w.join();
        }
        // 표준 오류 수집 스레드는 자식이 죽으면 곧 끝난다. 기다리지 않고 분리한다.
        drop(self.drain.take());
    }
}

/// 자식의 표준 출력을 `Read`로 노출한다. 끝(EOF)에서 종료 상태를 확인한다.
pub struct ToolReader {
    stdout: Option<ChildStdout>,
    proc: Proc,
    allow_warning: bool,
    done: bool,
}

impl ToolReader {
    /// `program`을 `args`로 실행한다(셸 미경유). 표준 입력은 닫는다.
    pub fn spawn(
        tool: Tool,
        program: &Path,
        args: &[OsString],
        cancel: &Cancel,
        allow_warning: bool,
    ) -> io::Result<Self> {
        cancel.check()?;
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    io::Error::other(missing_message(tool))
                } else {
                    e
                }
            })?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
        let drain = stderr.map(|mut err| {
            let tail = tail.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = err.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut t = tail.lock().unwrap_or_else(|e| e.into_inner());
                    t.extend_from_slice(&buf[..n]);
                    let over = t.len().saturating_sub(TAIL_BYTES);
                    t.drain(..over);
                }
            })
        });
        let child = Arc::new(Mutex::new(child));
        let stop = Arc::new(AtomicBool::new(false));
        // 취소되면 자식을 즉시 죽여 막힌 읽기를 풀어 준다.
        let watcher = {
            let (child, stop, cancel) = (child.clone(), stop.clone(), cancel.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    if cancel.is_cancelled() {
                        let _ = child.lock().unwrap_or_else(|e| e.into_inner()).kill();
                        return;
                    }
                    std::thread::park_timeout(Duration::from_millis(10));
                }
            })
        };
        Ok(Self {
            stdout,
            proc: Proc {
                name: program
                    .file_name()
                    .map_or_else(|| tool.key().into(), |n| n.to_string_lossy().into_owned()),
                child,
                tail,
                drain,
                watcher: Some(watcher),
                stop,
                cancel: cancel.clone(),
                reaped: false,
            },
            allow_warning,
            done: false,
        })
    }
}

impl Read for ToolReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done {
            return Ok(0);
        }
        self.proc.cancel.check()?;
        let Some(out) = self.stdout.as_mut() else {
            return Ok(0);
        };
        let n = loop {
            match out.read(buf) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    self.proc.cancel.check()?;
                    return Err(e);
                }
                Ok(n) => break n,
            }
        };
        if n > 0 {
            return Ok(n);
        }
        self.done = true;
        self.proc.wait(self.allow_warning)?;
        Ok(0)
    }
}

/// 인자 하나를 `OsString`으로.
pub fn arg(s: impl AsRef<OsStr>) -> OsString {
    s.as_ref().to_owned()
}
