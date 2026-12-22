pub mod capture;
pub mod interactive;
pub mod output_log;
use crate::config::CommandsConfig;
use std::{collections::HashSet, path::Path};

#[derive(Debug, PartialEq)]
pub enum Mode {
    Capture,
    Interactive { pause_after: bool },
}

const REPL: [&str; 8] = [
    "python", "python3", "node", "irb", "ipython", "psql", "mysql", "sqlite3",
];
const ALWAYS: [&str; 20] = [
    "vi", "vim", "nvim", "nano", "emacs", "less", "more", "most", "man", "top", "htop", "btop",
    "ssh", "sftp", "tmux", "screen", "mc", "sel", "fzf", "watch",
];
fn basename(word: &str) -> &str {
    Path::new(word)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
}
/// 내장 목록에 설정의 추가·제거를 합성해 실행 방식을 판정한다.
pub struct Classifier {
    add: HashSet<String>,
    remove: HashSet<String>,
}
impl Classifier {
    pub fn new(config: &CommandsConfig) -> Self {
        let names = |list: &[String]| list.iter().map(|n| basename(n).to_owned()).collect();
        Self {
            add: names(&config.interactive),
            remove: names(&config.interactive_remove),
        }
    }
    /// 강제 실행(`!`)과 대화형 명령을 일반 캡처 명령에서 구분한다.
    /// 같은 이름이 추가와 제거에 모두 있으면 제거가 우선한다.
    pub fn classify<'a>(&self, line: &'a str) -> (&'a str, Mode) {
        if let Some(rest) = line.strip_prefix('!') {
            return (rest, Mode::Interactive { pause_after: true });
        }
        let mut words = line.split_whitespace();
        let name = basename(words.next().unwrap_or_default());
        let interactive = if self.remove.contains(name) {
            false
        } else if self.add.contains(name) || ALWAYS.contains(&name) {
            true
        } else if REPL.contains(&name) {
            words.next().is_none()
        } else {
            false
        };
        (
            line,
            if interactive {
                Mode::Interactive { pause_after: false }
            } else {
                Mode::Capture
            },
        )
    }
}
/// 설정 없이 내장 목록만 사용한다.
pub fn classify(line: &str) -> (&str, Mode) {
    Classifier::new(&CommandsConfig::default()).classify(line)
}

/// 셸 해석이 필요한 구문은 원문 그대로 셸에 맡긴다.
pub fn builtin_cd(line: &str) -> Option<&str> {
    if line.contains([
        '&', '|', ';', '<', '>', '(', ')', '$', '\x60', '\\', '*', '\n', '\r',
    ]) {
        return None;
    }
    let line = line.trim();
    if line.split_whitespace().next() != Some("cd") {
        return None;
    }
    let value = line.strip_prefix("cd")?.trim();
    if let Some(quote @ ('"' | '\'')) = value.chars().next() {
        let path = value.strip_prefix(quote)?.strip_suffix(quote)?;
        return (!path.contains(quote)).then_some(path);
    }
    (!value.contains(char::is_whitespace) && !value.contains(['"', '\''])).then_some(value)
}
