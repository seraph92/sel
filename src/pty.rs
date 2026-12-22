//! PTY 계층: 의사 터미널 생성, 셸 기동, 창 크기, 포그라운드 그룹 조회, 종료 정리.
//!
//! 터미널(raw 모드, 화면)을 전혀 건드리지 않는 순수 라이브러리다.
//! 이 프로젝트에서 PTY 관련 `unsafe`는 이 파일 안에만 있다(`src/exec/`의 기존 3곳 제외).
//! 모든 `unsafe` 블록에는 SAFETY 주석이 있다.
use std::{
    io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::process::{CommandExt, ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

/// 마스터 쪽 fd 와 셸 자식 프로세스.
pub struct Pty {
    pub master: OwnedFd,
    pub child: Child,
    reaped: bool,
}

/// 셸 이름이 알려진 대화형 셸이면 `-i`를 붙인다. 그 외는 인자 없이 실행한다.
pub fn shell_args(shell: &Path) -> &'static [&'static str] {
    match shell.file_name().and_then(|n| n.to_str()) {
        Some("bash" | "zsh" | "fish" | "sh" | "dash" | "ksh") => &["-i"],
        _ => &[],
    }
}

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

fn check(rc: libc::c_int) -> io::Result<libc::c_int> {
    if rc < 0 { Err(last_error()) } else { Ok(rc) }
}

fn set_cloexec(fd: RawFd) -> io::Result<()> {
    // SAFETY: `fd`는 호출자가 소유한 유효한 열린 fd 이며, F_GETFD/F_SETFD 는 fd 플래그만 바꾼다.
    unsafe {
        let flags = check(libc::fcntl(fd, libc::F_GETFD))?;
        check(libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC))?;
    }
    Ok(())
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: `fd`는 호출자가 소유한 유효한 열린 fd 이며, F_GETFL/F_SETFL 은 파일 상태 플래그만 바꾼다.
    unsafe {
        let flags = check(libc::fcntl(fd, libc::F_GETFL))?;
        check(libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK))?;
    }
    Ok(())
}

fn winsize(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// 셸을 새 세션의 리더로 띄우고 PTY 를 제어 터미널로 지정한다. `size`는 (열, 행).
/// `SEL_SUBSHELL=1`이 환경에 추가된다. 마스터는 `O_CLOEXEC` + 논블로킹이다.
pub fn spawn(
    shell: &Path,
    args: &[&str],
    cwd: &Path,
    size: (u16, u16),
    env: &[(&str, &str)],
) -> io::Result<Pty> {
    #[cfg(target_os = "macos")]
    let mut ws = winsize(size.0.max(1), size.1.max(1));
    #[cfg(not(target_os = "macos"))]
    let ws = winsize(size.0.max(1), size.1.max(1));
    let (mut master, mut slave): (libc::c_int, libc::c_int) = (-1, -1);
    // SAFETY: 두 출력 포인터는 이 스택 변수를 가리키는 유효한 포인터이고, 이름/termios 인자는
    // 널(허용됨), winsize 는 위에서 초기화한 값이다. 성공하면 두 fd 의 소유권이 우리에게 온다.
    #[cfg(target_os = "macos")]
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut ws,
        )
    };
    #[cfg(not(target_os = "macos"))]
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null(),
            &ws,
        )
    };
    check(opened)?;
    // SAFETY: openpty 가 방금 돌려준 서로 다른 fd 이고 다른 곳에 소유자가 없다.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    set_cloexec(master.as_raw_fd())?;
    set_cloexec(slave.as_raw_fd())?;
    set_nonblocking(master.as_raw_fd())?;
    let mut command = Command::new(shell);
    command
        .args(args)
        .current_dir(cwd)
        .env("SEL_SUBSHELL", "1")
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    for (key, value) in env {
        command.env(key, value);
    }
    // SAFETY: fork 이후 exec 이전의 자식에서만 실행되며 async-signal-safe 호출(setsid, ioctl)만 쓴다.
    // 할당·잠금·패닉이 없다. stdio 는 std 가 이미 0/1/2 로 복제해 두었으므로 fd 0 이 슬레이브다.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(last_error());
            }
            #[cfg(target_os = "macos")]
            let req = libc::c_ulong::from(libc::TIOCSCTTY);
            #[cfg(not(target_os = "macos"))]
            let req = libc::TIOCSCTTY;
            if libc::ioctl(0, req, 0) < 0 {
                return Err(last_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    // 부모가 가진 슬레이브 복제본(Command 안)을 여기서 닫는다.
    drop(command);
    Ok(Pty {
        master,
        child,
        reaped: false,
    })
}

fn kill(pid: i32, sig: i32) -> bool {
    if pid == 0 || pid == i32::MIN {
        return false;
    }
    // SAFETY: kill 은 정수 인자만 받는다. 호출자는 이 프로세스가 시작한 셸과 그 그룹에만 쓴다.
    unsafe { libc::kill(pid, sig) == 0 }
}

/// `/proc/<pid>/stat` 에서 (프로세스 그룹, 세션) 을 읽는다.
fn stat_ids(pid: i32) -> Option<(i32, i32)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // 형식: pid (comm) state ppid pgrp session ... — comm 에 공백·괄호가 있을 수 있어 마지막 ')'부터 센다.
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace().skip(2);
    let pgrp = fields.next()?.parse().ok()?;
    let session = fields.next()?.parse().ok()?;
    Some((pgrp, session))
}

/// 세션 `sid` 에 속한 프로세스의 (pid, pgrp). `/proc`이 없으면 빈 목록.
fn session_members(sid: i32) -> Vec<(i32, i32)> {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return vec![];
    };
    dir.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<i32>().ok())
        .filter_map(|pid| {
            let (pgrp, session) = stat_ids(pid)?;
            (session == sid).then_some((pid, pgrp))
        })
        .collect()
}

impl Pty {
    /// 창 크기를 바꾼다(커널이 포그라운드 그룹에 SIGWINCH 를 보낸다).
    pub fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = winsize(cols.max(1), rows.max(1));
        // SAFETY: master 는 이 구조체가 소유한 유효한 fd 이고 `ws`는 유효한 winsize 를 가리킨다.
        check(unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &ws) }).map(|_| ())
    }
    /// 이 PTY 의 포그라운드 프로세스 그룹.
    pub fn foreground_pgrp(&self) -> io::Result<i32> {
        // SAFETY: master 는 이 구조체가 소유한 유효한 fd 이다. tcgetpgrp 는 정수만 돌려준다.
        check(unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) })
    }
    /// 셸 자신의 프로세스 그룹(= 세션 리더의 pid).
    pub fn shell_pgrp(&self) -> i32 {
        self.child.id() as i32
    }
    /// 셸이 프롬프트에서 대기 중인가(포그라운드 그룹이 셸 자신인가).
    pub fn is_idle(&self) -> bool {
        self.foreground_pgrp().is_ok_and(|g| g == self.shell_pgrp())
    }
    /// 포그라운드 그룹 전체에 시그널을 보낸다.
    pub fn signal_foreground(&self, sig: i32) {
        if self.reaped {
            return;
        }
        if let Ok(group) = self.foreground_pgrp()
            && group > 1
        {
            kill(-group, sig);
        }
    }
    /// 셸이 끝났는지 확인한다(끝났으면 수거한다).
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.reaped {
            return self.child.try_wait();
        }
        let status = self.child.try_wait()?;
        self.reaped |= status.is_some();
        Ok(status)
    }
    /// 셸의 현재 디렉터리(Linux `/proc`). 읽을 수 없으면 `None`.
    pub fn cwd(&self) -> Option<PathBuf> {
        if self.reaped {
            return None;
        }
        std::fs::read_link(format!("/proc/{}/cwd", self.child.id())).ok()
    }
    /// SIGHUP 으로 정리하고 200ms 안에 끝나지 않으면 셸 그룹을 SIGKILL 한 뒤 수거한다.
    /// 같은 세션의 다른 작업 그룹에는 SIGHUP(+SIGCONT)만 보낸다. 여러 번 불러도 안전하다.
    pub fn hangup_and_reap(&mut self) {
        if self.reaped {
            return;
        }
        let pid = self.shell_pgrp();
        let others: Vec<i32> = session_members(pid)
            .into_iter()
            .filter(|&(p, g)| g != pid && p != pid)
            .map(|(p, _)| p)
            .collect();
        for sig in [libc::SIGHUP, libc::SIGCONT] {
            kill(-pid, sig);
            for &p in &others {
                kill(p, sig);
            }
        }
        let end = Instant::now() + Duration::from_millis(200);
        loop {
            match self.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) if Instant::now() >= end => {
                    kill(-pid, libc::SIGKILL);
                    let _ = self.child.wait();
                    self.reaped = true;
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        self.reaped = true;
        // 셸은 끝났지만 HUP 를 무시하는 그룹 구성원이 남았다면(그룹 id 가 아직 점유 중이라 안전하다) 정리한다.
        if session_members(pid).iter().any(|&(_, g)| g == pid) {
            kill(-pid, libc::SIGKILL);
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.hangup_and_reap();
    }
}

/// 종료 상태를 사람이 읽을 수 있는 형태로: (종료 코드, 시그널).
pub fn describe_status(status: ExitStatus) -> (Option<i32>, Option<i32>) {
    (status.code(), status.signal())
}

fn wait_fd(fd: RawFd, events: libc::c_short, timeout_ms: i32) -> io::Result<bool> {
    let mut pfd = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    // SAFETY: `pfd`는 유효한 pollfd 하나를 가리키고 개수는 1 이다.
    let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
    if rc < 0 {
        let err = last_error();
        return if err.kind() == io::ErrorKind::Interrupted {
            Ok(false)
        } else {
            Err(err)
        };
    }
    // POLLHUP/POLLERR 도 "읽기를 시도해 볼 수 있음"으로 취급한다(읽으면 EOF/EIO 가 나온다).
    Ok(rc > 0 && pfd.revents != 0)
}

/// `fd`가 읽기 가능(또는 끊김)해질 때까지 최대 `timeout_ms` 기다린다. 시그널로 깨면 `false`.
pub fn wait_readable(fd: RawFd, timeout_ms: i32) -> io::Result<bool> {
    wait_fd(fd, libc::POLLIN, timeout_ms)
}

/// `fd`가 쓰기 가능해질 때까지 최대 `timeout_ms` 기다린다.
pub fn wait_writable(fd: RawFd, timeout_ms: i32) -> io::Result<bool> {
    wait_fd(fd, libc::POLLOUT, timeout_ms)
}

/// `fd`에서 바로 읽는다(표준 라이브러리의 내부 버퍼를 거치지 않는다). 시그널로 끊기면 `Interrupted`.
pub fn read_fd(fd: RawFd, buf: &mut [u8]) -> io::Result<usize> {
    // SAFETY: `buf`는 유효한 쓰기 가능 메모리이고 길이를 정확히 넘긴다. fd 는 호출자가 책임진다.
    let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 {
        Err(last_error())
    } else {
        Ok(n as usize)
    }
}
