//! Windows 콘솔에서는 상주 PTY 대신 종료 후 패널로 돌아오는 대화형 셸을 연다.
use std::{io, path::PathBuf, process::Command};
pub const NESTED_MESSAGE: &str = "이미 서브셸 안에서 실행 중입니다";
pub struct EnterRequest {
    pub local: Option<PathBuf>,
    pub last_local: PathBuf,
    pub config: crate::config::SubshellConfig,
}
#[derive(Default)]
pub struct Visit {
    pub message: Option<String>,
    pub error: Option<String>,
    pub sync: Option<PathBuf>,
    pub pending: Vec<crossterm::event::Event>,
}
#[derive(Default)]
pub struct Tick {
    pub busy: bool,
    pub exited: Option<String>,
}
#[derive(Default)]
pub struct Subshell;
impl Subshell {
    pub fn new() -> Self {
        Self
    }
    pub fn is_running(&self) -> bool {
        false
    }
    pub fn tick(&mut self) -> Tick {
        Tick::default()
    }
    pub fn peek(&self) -> Option<crate::vt::Snapshot> {
        None
    }
    pub fn shutdown(&mut self) {}
    pub fn enter(&mut self, request: &EnterRequest) -> io::Result<Visit> {
        if std::env::var_os("SEL_SUBSHELL").is_some_and(|v| !v.is_empty()) {
            return Ok(Visit {
                message: Some(crate::i18n::message(NESTED_MESSAGE).into()),
                ..Default::default()
            });
        }
        let shell = request.config.shell.trim();
        let mut cmd = Command::new(if shell.is_empty() { "cmd.exe" } else { shell });
        cmd.env("SEL_SUBSHELL", "1");
        crate::exec::interactive::run(
            cmd,
            request.local.as_ref().unwrap_or(&request.last_local),
            false,
        )?;
        Ok(Visit::default())
    }
}
