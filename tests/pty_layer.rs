//! C0: PTY 계층(`sel::pty`) 단위 시험. 터미널은 건드리지 않고, 시험이 띄운 셸은 가드가 정리한다.
use sel::pty::{self, Pty};
use std::{
    fs::File,
    io::Read,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::tempdir;

/// 시험이 시작한 셸을 어떤 경로(패닉 포함)에서도 정리한다.
struct Guard {
    pty: Pty,
    out: File,
    seen: Vec<u8>,
}
impl Guard {
    fn new(shell: &str, args: &[&str], cwd: &Path, size: (u16, u16), env: &[(&str, &str)]) -> Self {
        let pty = pty::spawn(Path::new(shell), args, cwd, size, env).unwrap();
        let out = File::from(pty.master.try_clone().unwrap());
        Self {
            pty,
            out,
            seen: vec![],
        }
    }
    /// 대화형 `/bin/sh`.
    fn sh(cwd: &Path) -> Self {
        Self::new(
            "/bin/sh",
            pty::shell_args(Path::new("/bin/sh")),
            cwd,
            (100, 30),
            &[],
        )
    }
    fn send(&self, text: &str) {
        use std::io::Write;
        (&self.out).write_all(text.as_bytes()).unwrap();
    }
    /// 마커가 나올 때까지 읽는다. `from`은 이미 읽은 바이트 중 무시할 앞부분 길이.
    fn read_until(&mut self, marker: &str, from: usize) -> usize {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let text = String::from_utf8_lossy(&self.seen[from..]).into_owned();
            if let Some(at) = text.find(marker) {
                return from + at + marker.len();
            }
            assert!(Instant::now() < end, "마커 '{marker}' 없음: {text:?}");
            if pty::wait_readable(self.out.as_raw_fd(), 50).unwrap() {
                let mut buf = [0u8; 4096];
                match (&self.out).read(&mut buf) {
                    Ok(n) if n > 0 => self.seen.extend_from_slice(&buf[..n]),
                    _ => (),
                }
            }
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.pty.hangup_and_reap();
    }
}

/// `/proc`에서 세션 `sid`에 속한 (pid, cmdline) 목록.
fn session(sid: i32) -> Vec<(i32, String)> {
    let mut out = vec![];
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<i32>().ok())
        else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        let rest = &stat[stat.rfind(')').unwrap() + 1..];
        let session: i32 = rest.split_whitespace().nth(3).unwrap().parse().unwrap();
        if session == sid {
            let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            out.push((pid, String::from_utf8_lossy(&cmd).replace('\0', " ")));
        }
    }
    out
}
fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !ok() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn spawn_reads_output_and_sets_environment() {
    let d = tempdir().unwrap();
    let mut g = Guard::new(
        "/bin/sh",
        &["-c", "echo out:$SEL_SUBSHELL:$MARK; pwd"],
        d.path(),
        (80, 24),
        &[("MARK", "x1")],
    );
    let at = g.read_until("out:1:x1", 0);
    g.read_until(d.path().canonicalize().unwrap().to_str().unwrap(), at);
    wait_until("셸 종료", || g.pty.try_wait().unwrap().is_some());
}

#[test]
fn shell_arguments_follow_the_shell_name() {
    for name in ["bash", "zsh", "fish", "sh", "dash", "ksh"] {
        assert_eq!(
            pty::shell_args(Path::new(&format!("/usr/bin/{name}"))),
            ["-i"]
        );
    }
    assert!(pty::shell_args(Path::new("/usr/bin/nu")).is_empty());
    assert!(pty::shell_args(Path::new("/")).is_empty());
}

#[test]
fn spawn_failure_is_an_error_and_leaves_nothing() {
    let d = tempdir().unwrap();
    assert!(
        pty::spawn(
            Path::new("/nonexistent/shell"),
            &[],
            d.path(),
            (80, 24),
            &[]
        )
        .is_err()
    );
    assert!(
        pty::spawn(
            Path::new("/bin/sh"),
            &[],
            &d.path().join("none"),
            (80, 24),
            &[]
        )
        .is_err()
    );
}

#[test]
fn master_is_cloexec_and_nonblocking() {
    let d = tempdir().unwrap();
    let g = Guard::sh(d.path());
    let info =
        std::fs::read_to_string(format!("/proc/self/fdinfo/{}", g.pty.master.as_raw_fd())).unwrap();
    let flags = info
        .lines()
        .find_map(|l| l.strip_prefix("flags:"))
        .map(|v| u32::from_str_radix(v.trim(), 8).unwrap())
        .unwrap();
    assert_ne!(flags & 0o2000000, 0, "O_CLOEXEC 아님: {info}");
    assert_ne!(flags & 0o4000, 0, "O_NONBLOCK 아님: {info}");
}

#[test]
fn window_size_is_applied_and_resized() {
    let d = tempdir().unwrap();
    let mut g = Guard::sh(d.path());
    g.send("stty size\n");
    let at = g.read_until("30 100", 0);
    g.pty.resize(120, 40).unwrap();
    g.send("stty size\n");
    g.read_until("40 120", at);
}

#[test]
fn foreground_group_and_idle_follow_the_running_command() {
    let d = tempdir().unwrap();
    let mut g = Guard::sh(d.path());
    wait_until("프롬프트 대기", || g.pty.is_idle());
    assert_eq!(g.pty.foreground_pgrp().unwrap(), g.pty.shell_pgrp());
    g.send("sleep 331\n");
    wait_until("sleep 실행 중", || !g.pty.is_idle());
    let fg = g.pty.foreground_pgrp().unwrap();
    assert!(fg > 0 && fg != g.pty.shell_pgrp(), "fg={fg}");
    // Ctrl+C 상당: 포그라운드 그룹에만 시그널이 간다.
    g.pty.signal_foreground(libc::SIGINT);
    wait_until("다시 한가", || g.pty.is_idle());
    assert!(g.pty.try_wait().unwrap().is_none(), "셸은 살아 있어야 한다");
}

#[test]
fn hangup_and_reap_cleans_the_whole_session() {
    let d = tempdir().unwrap();
    let mut g = Guard::sh(d.path());
    wait_until("프롬프트 대기", || g.pty.is_idle());
    // 백그라운드 작업(별도 그룹)과 포그라운드 작업 모두 만든다.
    g.send("sleep 341 &\n");
    g.send("sleep 342\n");
    let sid = g.pty.shell_pgrp();
    wait_until("작업 시작", || {
        let procs = session(sid);
        procs.iter().any(|(_, c)| c.contains("sleep 341"))
            && procs.iter().any(|(_, c)| c.contains("sleep 342"))
    });
    let started = Instant::now();
    g.pty.hangup_and_reap();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "정리가 오래 걸림"
    );
    wait_until("세션 정리", || session(sid).is_empty());
    assert!(g.pty.try_wait().unwrap().is_some());
    assert!(g.pty.cwd().is_none());
    // 두 번 불러도 안전하다.
    g.pty.hangup_and_reap();
}

#[test]
fn hangup_and_reap_kills_a_shell_that_ignores_sighup() {
    let d = tempdir().unwrap();
    let mut g = Guard::new(
        "/bin/sh",
        &["-c", "trap '' HUP; echo ready; while :; do sleep 1; done"],
        d.path(),
        (80, 24),
        &[],
    );
    g.read_until("ready", 0);
    let sid = g.pty.shell_pgrp();
    wait_until("작업 시작", || !session(sid).is_empty());
    g.pty.hangup_and_reap();
    assert!(g.pty.try_wait().unwrap().is_some());
    wait_until("세션 정리", || session(sid).is_empty());
}

#[test]
fn cwd_reads_the_proc_link_and_follows_cd() {
    let d = tempdir().unwrap();
    let real: PathBuf = d.path().canonicalize().unwrap();
    let mut g = Guard::sh(&real);
    wait_until("처음 cwd", || {
        g.pty.cwd().as_deref() == Some(real.as_path())
    });
    let other = tempdir().unwrap();
    let other_real = other.path().canonicalize().unwrap();
    g.send(&format!("cd '{}'\necho moved\n", other_real.display()));
    g.read_until("moved", 0);
    wait_until("cd 반영", || {
        g.pty.cwd().as_deref() == Some(other_real.as_path())
    });
}
