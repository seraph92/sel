use crossterm::{cursor::Show, event, execute, terminal::*};
use std::{
    env,
    io::{self, Write, stdout},
    path::Path,
    process::{Command, ExitStatus},
    time::Duration,
};
/// 편집기와 뷰어에는 원본 경로를 독립된 인자로 전달한다.
pub fn tool(path: &Path, editor: bool) -> Command {
    let setting = if editor {
        env::var("VISUAL").or_else(|_| env::var("EDITOR"))
    } else {
        env::var("PAGER")
    }
    .unwrap_or_default();
    let mut parts = setting.split_whitespace();
    let mut cmd = Command::new(parts.next().unwrap_or(if editor { "vi" } else { "less" }));
    cmd.args(parts).arg(path);
    cmd
}
pub fn shell(line: &str) -> Command {
    let mut cmd = Command::new(env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
    cmd.arg("-c").arg(line);
    cmd
}
extern "C" fn ignore_interrupt(_: libc::c_int) {}
struct Return {
    previous: Option<libc::sighandler_t>,
    restored: bool,
}
impl Return {
    fn restore(&mut self) -> io::Result<()> {
        if let Some(old) = self.previous.take() {
            // 자식을 기다리는 동안만 바꾼 부모 프로세스의 SIGINT 처리기를 원복한다.
            unsafe {
                libc::signal(libc::SIGINT, old);
            }
        }
        enable_raw_mode()?;
        execute!(
            stdout(),
            EnterAlternateScreen,
            event::EnableMouseCapture,
            Clear(ClearType::All)
        )?;
        self.restored = true;
        Ok(())
    }
}
impl Drop for Return {
    fn drop(&mut self) {
        if !self.restored {
            let _ = self.restore();
        }
    }
}
pub fn run(mut command: Command, cwd: &Path, pause: bool) -> io::Result<ExitStatus> {
    while event::poll(Duration::ZERO)? {
        event::read()?;
    }
    let mut guard = Return {
        previous: None,
        restored: false,
    };
    // 부모가 터미널을 넘기는 동안 SIGINT를 무시한다. exec 시 사용자 정의
    // 처리기는 기본 동작으로 초기화되므로 자식은 Ctrl+C를 정상 수신한다.
    let old = unsafe {
        libc::signal(
            libc::SIGINT,
            ignore_interrupt as *const () as libc::sighandler_t,
        )
    };
    if old == libc::SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    guard.previous = Some(old);
    disable_raw_mode()?;
    execute!(
        stdout(),
        event::DisableMouseCapture,
        LeaveAlternateScreen,
        Show
    )?;
    let mut child = command.current_dir(cwd).spawn()?;
    let status = child.wait()?;
    if pause {
        crate::localized!(
            print,
            "\nEnter를 누르면 돌아갑니다",
            "\nPress Enter to return"
        );
        stdout().flush()?;
        io::stdin().read_line(&mut String::new())?;
    }
    guard.restore()?;
    Ok(status)
}
