use crate::event::AppEvent;
use std::{
    env,
    io::{self, Read},
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    thread,
    time::{Duration, Instant},
};
#[derive(Default, Clone)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release)
    }
}
#[cfg(unix)]
use std::os::unix::process::{CommandExt, ExitStatusExt};
#[cfg(unix)]
fn signal(group: i32, sig: i32) -> bool {
    // 새 자식의 양수 PID만 음수로 바꾸어 해당 프로세스 그룹 전체에 전달한다.
    group > 1 && unsafe { libc::kill(-group, sig) } == 0
}
/// 색 출력을 유도할 환경변수. `NO_COLOR`가 이미 있으면 아무것도 추가하지 않는다.
pub fn color_env(force_color: bool, no_color: bool) -> Vec<(&'static str, &'static str)> {
    if force_color && !no_color {
        vec![("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "1")]
    } else {
        vec![]
    }
}
/// 셸이 끝난 뒤 남은 출력을 비우기 위해 기다리는 시간.
pub const GRACE: Duration = Duration::from_millis(300);
/// 환경을 건드리지 않고 실행한다.
pub fn spawn(
    id: u64,
    line: String,
    cwd: PathBuf,
    size: (u16, u16),
    tx: SyncSender<AppEvent>,
) -> Cancel {
    spawn_with(id, line, cwd, size, tx, false)
}
struct Finished {
    status: std::process::ExitStatus,
    /// 유예 뒤에도 파이프가 열려 있으면 계속 출력을 읽는 리더.
    background: Option<thread::JoinHandle<io::Result<()>>>,
}
/// 두 출력 스트림이 같은 파이프에 기록되도록 한 후 별도 스레드에서 읽는다.
/// 종료는 파이프 EOF가 아니라 셸(직접 자식)의 종료로 판정한다.
pub fn spawn_with(
    id: u64,
    line: String,
    cwd: PathBuf,
    size: (u16, u16),
    tx: SyncSender<AppEvent>,
    force_color: bool,
) -> Cancel {
    let token = Cancel::default();
    let cancel = token.clone();
    let colors = color_env(force_color, env::var_os("NO_COLOR").is_some());
    thread::spawn(move || {
        let (status, signal, background) = match run(id, line, cwd, size, &colors, &tx, cancel) {
            Ok(done) => {
                #[cfg(unix)]
                let sig = done.status.signal();
                #[cfg(windows)]
                let sig = None;
                (done.status.code(), sig, done.background)
            }
            Err(e) => {
                let _ = tx.send(AppEvent::CmdError {
                    id,
                    message: crate::localized!(
                        format,
                        "명령 실행 실패: {}",
                        "Command failed: {}",
                        crate::error::describe(&e)
                    ),
                });
                (None, None, None)
            }
        };
        let _ = tx.send(AppEvent::CmdExited {
            id,
            status,
            signal,
            background: background.is_some(),
        });
        // 이 스레드가 리더를 기다렸다가 끝을 알리므로 종료 알림이 항상 앞선다.
        if let Some(reader) = background {
            let _ = reader.join();
            let _ = tx.send(AppEvent::BgEnded { id });
        }
    });
    token
}
fn run(
    id: u64,
    line: String,
    cwd: PathBuf,
    size: (u16, u16),
    colors: &[(&str, &str)],
    tx: &SyncSender<AppEvent>,
    cancel: Cancel,
) -> io::Result<Finished> {
    let (mut pipe, out) = io::pipe()?;
    let mut cmd = super::interactive::shell(&line);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd
        .current_dir(cwd)
        .env("COLUMNS", size.0.to_string())
        .env("LINES", size.1.to_string())
        .envs(colors.iter().copied())
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out)
        .spawn()?;
    drop(cmd);
    #[cfg(unix)]
    let group = child.id() as i32;
    let send = tx.clone();
    let background = Arc::new(AtomicBool::new(false));
    let detached = background.clone();
    let reader = thread::spawn(move || -> io::Result<()> {
        let mut buf = [0; 32768];
        loop {
            let n = match pipe.read(&mut buf) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            let chunk = buf[..n.min(buf.len())].to_vec();
            let event = if detached.load(Ordering::Acquire) {
                AppEvent::BgOutput { id, chunk }
            } else {
                AppEvent::CmdOutput { id, chunk }
            };
            if n == 0 || send.send(event).is_err() {
                return Ok(());
            }
        }
    });
    #[cfg(unix)]
    let mut next = Instant::now();
    #[cfg(unix)]
    let mut signals = [libc::SIGINT, libc::SIGTERM, libc::SIGKILL]
        .into_iter()
        .peekable();
    let mut status = None;
    let mut exited_at = None;
    loop {
        let stopping = cancel.0.load(Ordering::Acquire);
        #[cfg(windows)]
        if stopping && status.is_none() && child.try_wait()?.is_none() {
            let _ = std::process::Command::new("taskkill.exe")
                .args(["/PID", &child.id().to_string(), "/T", "/F"])
                .output();
            let _ = child.kill();
        }
        #[cfg(unix)]
        if stopping
            && Instant::now() >= next
            && let Some(sig) = signals.next()
        {
            signal(group, sig);
            next = Instant::now() + Duration::from_secs(2);
        }
        if status.is_none() {
            status = child.try_wait()?
        }
        if let Some(exit) = status {
            #[cfg(unix)]
            let stopped = !stopping || signals.peek().is_none() || !signal(group, 0);
            #[cfg(windows)]
            let stopped = true;
            if reader.is_finished() && stopped {
                reader.join().map_err(|_| {
                    io::Error::other(crate::i18n::pick("출력 수신 실패", "Cannot receive output"))
                })??;
                return Ok(Finished {
                    status: exit,
                    background: None,
                });
            }
            // 취소 중에는 그룹 전체를 끝내야 하므로 백그라운드로 넘기지 않는다.
            let since = *exited_at.get_or_insert_with(Instant::now);
            if (!stopping || cfg!(windows)) && since.elapsed() >= GRACE {
                background.store(true, Ordering::Release);
                return Ok(Finished {
                    status: exit,
                    background: Some(reader),
                });
            }
        }
        thread::sleep(Duration::from_millis(15))
    }
}
