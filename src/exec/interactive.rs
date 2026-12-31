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
    #[cfg(windows)]
    if Path::new(&setting).is_file() {
        let mut cmd = Command::new(setting);
        cmd.arg(path);
        return cmd;
    }
    let mut parts = setting.split_whitespace();
    #[cfg(unix)]
    let default = if editor { "vi" } else { "less" };
    #[cfg(windows)]
    let default = if editor { "notepad.exe" } else { "more.com" };
    let mut cmd = Command::new(parts.next().unwrap_or(default));
    cmd.args(parts).arg(path);
    cmd
}
#[cfg(windows)]
pub fn shell(line: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/D", "/V:OFF", "/S", "/C"])
        .raw_arg(format!("\"{line}\""));
    cmd
}
#[cfg(unix)]
pub fn shell(line: &str) -> Command {
    let mut cmd = Command::new(env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()));
    cmd.arg("-c").arg(line);
    cmd
}
#[cfg(unix)]
extern "C" fn ignore_interrupt(_: libc::c_int) {}
struct Return {
    #[cfg(unix)]
    previous: Option<libc::sighandler_t>,
    restored: bool,
}
impl Return {
    fn restore(&mut self) -> io::Result<()> {
        #[cfg(unix)]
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
        #[cfg(unix)]
        previous: None,
        restored: false,
    };
    // 부모가 터미널을 넘기는 동안 SIGINT를 무시한다. exec 시 사용자 정의
    // 처리기는 기본 동작으로 초기화되므로 자식은 Ctrl+C를 정상 수신한다.
    #[cfg(unix)]
    {
        // SAFETY: SIGINT에 C 호출 규약의 정적 함수만 등록하고 Return에서 복원한다.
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
    }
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
/// 일반 터미널 화면(방금 실행한 대화형 명령의 출력)을 보여 주고 키 입력 후 패널로 복귀한다.
pub fn peek_screen() -> io::Result<()> {
    while event::poll(Duration::ZERO)? {
        event::read()?;
    }
    execute!(
        stdout(),
        event::DisableMouseCapture,
        LeaveAlternateScreen,
        Show
    )?;
    let _ = loop {
        if let event::Event::Key(k) = event::read()?
            && k.kind != event::KeyEventKind::Release
        {
            break k;
        }
    };
    enable_raw_mode()?;
    execute!(
        stdout(),
        EnterAlternateScreen,
        event::EnableMouseCapture,
        Clear(ClearType::All)
    )?;
    Ok(())
}
