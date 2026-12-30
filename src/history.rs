//! 명령 히스토리. 한 줄에 명령 하나를 저장하며 실패해도 UI를 막지 않는다.
use crate::{error::describe, search::matcher::Matcher};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// `$XDG_STATE_HOME/sel/history`, 없으면 `~/.local/state/sel/history`.
pub fn default_path(xdg_state: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    xdg_state
        .filter(|p| p.is_absolute())
        .map(Path::to_owned)
        .or_else(|| home.map(|h| h.join(".local/state")))
        .map(|dir| dir.join("sel/history"))
}

pub struct History {
    entries: Vec<String>, // 오래된 순
    path: Option<PathBuf>,
    persist: bool,
    max: usize,
    loaded: bool,
    warned: bool,
}
impl Default for History {
    fn default() -> Self {
        Self {
            entries: vec![],
            path: None,
            persist: true,
            max: 1000,
            loaded: false,
            warned: false,
        }
    }
}
fn read_lines(path: &Path) -> io::Result<Vec<String>> {
    match fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes)
            .split('\n')
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}
fn ensure_dir(path: &Path) -> io::Result<()> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    if dir.exists() {
        return Ok(());
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?
    }
    crate::fs::platform::directory(0o700).create(dir)
}
fn append(path: &Path, line: &str) -> io::Result<()> {
    ensure_dir(path)?;
    let mut file = crate::fs::platform::private_file()
        .append(true)
        .create(true)
        .open(path)?;
    file.write_all(format!("{line}\n").as_bytes())
}
/// 같은 디렉터리의 임시 파일에 쓴 뒤 rename으로 교체한다.
pub(crate) fn rewrite(path: &Path, lines: &[String]) -> io::Result<()> {
    ensure_dir(path)?;
    let tmp = path.with_file_name(format!(
        "{}.tmp.{}",
        path.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp);
    let result = (|| {
        let mut file = crate::fs::platform::private_file()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let mut data = lines.join("\n");
        if !data.is_empty() {
            data.push('\n')
        }
        file.write_all(data.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
impl History {
    pub fn entries(&self) -> &[String] {
        &self.entries
    }
    pub fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
        self.loaded = false
    }
    fn trim(&mut self) {
        let extra = self.entries.len().saturating_sub(self.max);
        self.entries.drain(..extra);
    }
    fn warn(&mut self, e: &io::Error, action: &str) -> Option<String> {
        if std::mem::replace(&mut self.warned, true) {
            None
        } else {
            Some(crate::localized!(
                format,
                "히스토리를 {action}: {}",
                "Cannot {action} history: {}",
                describe(e)
            ))
        }
    }
    /// 설정을 반영한다. 저장이 켜진 채 처음이면 파일을 읽는다.
    pub fn configure(&mut self, persist: bool, max: usize) -> Option<String> {
        self.persist = persist;
        self.max = max.max(1);
        let mut warning = None;
        if persist
            && !self.loaded
            && let Some(path) = self.path.clone()
        {
            self.loaded = true;
            match read_lines(&path) {
                Ok(mut lines) => {
                    lines.append(&mut self.entries);
                    self.entries = lines
                }
                Err(e) => warning = self.warn(&e, crate::i18n::pick("읽지 못했습니다", "read")),
            }
        }
        self.trim();
        warning
    }
    /// 실행한 명령줄을 기록한다. 공백으로 시작하거나 직전과 같으면 무시한다.
    pub fn record(&mut self, raw: &str) -> Option<String> {
        let line = raw.trim();
        if raw.starts_with(char::is_whitespace)
            || line.is_empty()
            || self.entries.last().is_some_and(|last| last == line)
        {
            return None;
        }
        self.entries.push(line.into());
        self.trim();
        let path = self.path.clone().filter(|_| self.persist)?;
        append(&path, line).err().and_then(|e| {
            self.warn(
                &e,
                crate::i18n::pick("저장하지 못했습니다", "Could not save"),
            )
        })
    }
    /// 질의에 맞는 항목의 인덱스를 최근 순으로 돌려준다.
    pub fn matches(&self, query: &str) -> Vec<usize> {
        let matcher = Matcher::new(query);
        (0..self.entries.len())
            .rev()
            .filter(|&i| matcher.is_match(&self.entries[i]))
            .collect()
    }
    /// 항목을 제거하고 파일에도 즉시 반영한다.
    pub fn remove(&mut self, index: usize) -> Option<String> {
        if index >= self.entries.len() {
            return None;
        }
        let text = self.entries.remove(index);
        let path = self.path.clone().filter(|_| self.persist)?;
        // 뒤쪽에 같은 명령이 몇 번 남았는지 세어 파일에서도 같은 위치의 줄을 지운다.
        let later = self.entries[index..].iter().filter(|e| **e == text).count();
        let result = read_lines(&path).and_then(|mut lines| {
            let Some(at) = lines
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, l)| **l == text)
                .nth(later)
                .map(|(i, _)| i)
            else {
                return Ok(());
            };
            lines.remove(at);
            rewrite(&path, &lines)
        });
        result
            .err()
            .and_then(|e| self.warn(&e, crate::i18n::pick("갱신하지 못했습니다", "update")))
    }
    /// 종료 시 파일이 `2 × max`줄을 넘으면 최근 `max`개로 압축한다.
    pub fn finish(&mut self) -> Option<String> {
        let path = self.path.clone().filter(|_| self.persist && self.loaded)?;
        let result = read_lines(&path).and_then(|lines| {
            if lines.len() <= self.max * 2 {
                return Ok(());
            }
            rewrite(&path, &lines[lines.len() - self.max..])
        });
        result
            .err()
            .and_then(|e| self.warn(&e, crate::i18n::pick("정리하지 못했습니다", "compact")))
    }
}
