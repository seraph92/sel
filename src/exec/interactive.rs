use crossterm::{cursor::Show, event, execute, terminal::*};
use std::{
    env,
    io::{self, Write, stdout},
    path::Path,
    process::{Command, ExitStatus},
    time::Duration,
};
/// 지정한 편집기 명령줄로 파일을 연다.
pub fn tool_with(path: &Path, editor_cmd: &str) -> Command {
    #[cfg(windows)]
    if Path::new(editor_cmd).is_file() {
        let mut cmd = Command::new(editor_cmd);
        cmd.arg(path);
        return cmd;
    }
    let mut parts = editor_cmd.split_whitespace();
    #[cfg(unix)]
    let default = "vi";
    #[cfg(windows)]
    let default = "notepad.exe";
    let mut cmd = Command::new(parts.next().unwrap_or(default));
    cmd.args(parts).arg(path);
    cmd
}
/// 시스템에서 실행 가능한 편집기 목록을 우선순위대로 반환한다.
pub fn available_editors() -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let push_if_found = |out: &mut Vec<String>, candidate: &str| {
        let candidate = candidate.trim();
        if candidate.is_empty() || out.iter().any(|e| e == candidate) {
            return;
        }
        let Some(bin) = candidate.split_whitespace().next() else {
            return;
        };
        let exists = {
            let p = Path::new(bin);
            if p.components().count() > 1 {
                p.is_file()
            } else {
                env::var_os("PATH").is_some_and(|paths| {
                    env::split_paths(&paths).any(|dir| {
                        let c = dir.join(bin);
                        c.is_file() || (cfg!(windows) && dir.join(format!("{bin}.exe")).is_file())
                    })
                })
            }
        };
        if exists {
            out.push(candidate.to_owned());
        }
    };
    if let Ok(v) = env::var("VISUAL") {
        push_if_found(&mut out, &v);
    }
    if let Ok(e) = env::var("EDITOR") {
        push_if_found(&mut out, &e);
    }
    #[cfg(unix)]
    let defaults = [
        "nvim", "vim", "nano", "vi", "emacs", "micro", "hx", "helix", "code",
    ];
    #[cfg(windows)]
    let defaults = ["nvim", "vim", "code", "notepad++", "notepad.exe"];
    for name in defaults {
        push_if_found(&mut out, name);
    }
    out
}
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
