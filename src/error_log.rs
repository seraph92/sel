//! 현지 날짜별 오류 기록. 오늘을 포함해 7일만 보관한다.
use chrono::{DateTime, Local, NaiveDate};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct ErrorLog {
    directory: Option<PathBuf>,
    checked: Option<(NaiveDate, Instant)>,
    warning: Option<String>,
}

pub fn default_dir(state: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    state
        .filter(|p| p.is_absolute())
        .map(Path::to_owned)
        .or_else(|| home.map(|p| p.join(".local/state")))
        .map(|p| p.join("sel/logs"))
}

impl ErrorLog {
    pub(crate) fn recent_files(&self) -> io::Result<Vec<PathBuf>> {
        let mut paths = vec![];
        if let Some(dir) = &self.directory {
            let today = Local::now().date_naive();
            for days in 0..7 {
                let date = today - chrono::Days::new(days);
                let path = dir.join(format!("error-{date}.log"));
                match path.symlink_metadata() {
                    Ok(meta) if meta.is_file() => paths.push(path),
                    Ok(_) => (),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(paths)
    }
    pub fn new(directory: Option<PathBuf>) -> Self {
        let mut log = Self {
            directory,
            ..Self::default()
        };
        if log.directory.is_none() {
            log.warning = Some(
                crate::i18n::pick(
                    "오류 로그 경로를 확인할 수 없습니다",
                    "Cannot determine error log directory",
                )
                .into(),
            )
        }
        log.maintain();
        log
    }
    pub fn take_warning(&mut self) -> Option<String> {
        self.warning.take()
    }
    fn warn(&mut self, e: io::Error) {
        self.warning.get_or_insert_with(|| {
            crate::localized!(
                format,
                "오류 로그 처리 실패: {}",
                "Error log unavailable: {}",
                crate::error::describe(&e)
            )
        });
    }
    pub fn maintain(&mut self) {
        if self.directory.is_none()
            || self
                .checked
                .is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        self.rotate(Local::now().date_naive())
    }
    fn rotate(&mut self, today: NaiveDate) {
        let Some(dir) = &self.directory else { return };
        let previous = self.checked.replace((today, Instant::now()));
        if previous.is_none_or(|(day, _)| day != today)
            && let Err(e) = prune(dir, today)
        {
            self.warn(e)
        }
    }
    pub(crate) fn record_connection(&mut self, host: &str, message: &str) {
        // ssh의 상세 출력에는 인증 관련 정보가 섞일 수 있어 알려진 원인만 남긴다.
        let mut detail = format!("{host} — {message}");
        if let Some((summary, tail)) = message.split_once(" (ssh: ") {
            detail = format!("{host} — {summary}");
            for reason in [
                "Connection refused",
                "No route to host",
                "Connection timed out",
                "Operation timed out",
                "Network is unreachable",
                "Connection closed by",
                "Permission denied",
                "Host key verification failed",
                "REMOTE HOST IDENTIFICATION HAS CHANGED",
                "Could not resolve hostname",
                "subsystem request failed",
            ] {
                if tail.contains(reason) {
                    detail.push_str(": ");
                    detail.push_str(reason);
                    break;
                }
            }
        }
        self.record("sftp.connect", &detail)
    }
    pub fn record(&mut self, source: &str, detail: &str) {
        if self.directory.is_none() {
            return;
        }
        self.record_at(Local::now(), source, detail);
    }
    fn record_at(&mut self, now: DateTime<Local>, source: &str, detail: &str) {
        let day = now.date_naive();
        self.rotate(day);
        let Some(dir) = &self.directory else { return };
        let line = format!(
            "{} [{}] {}\n",
            now.format("%Y-%m-%dT%H:%M:%S%:z"),
            crate::text::sanitize_display(source),
            crate::text::sanitize_display(detail)
        );
        if let Err(e) = append(dir, day, &line) {
            self.warn(e)
        }
    }
}

fn append(dir: &Path, day: NaiveDate, line: &str) -> io::Result<()> {
    crate::fs::platform::directory(0o700)
        .recursive(true)
        .create(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let mut opts = crate::fs::platform::private_file();
    #[cfg(unix)]
    opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = opts
        .append(true)
        .create(true)
        .open(dir.join(format!("error-{day}.log")))?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    #[cfg(unix)]
    if meta.nlink() != 1 || meta.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    file.write_all(line.as_bytes())
}

fn prune(dir: &Path, today: NaiveDate) -> io::Result<()> {
    match dir.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Ok(meta) if !meta.is_dir() => return Err(io::ErrorKind::NotADirectory.into()),
        result => {
            result?;
        }
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(name) = name.to_str()
            && let Some(date) = name
                .strip_prefix("error-")
                .and_then(|s| s.strip_suffix(".log"))
            && let Ok(day) = date.parse::<NaiveDate>()
            && date == day.to_string()
            && (today - day).num_days() >= 7
            && entry.file_type()?.is_file()
        {
            match fs::remove_file(entry.path()) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => (),
            }
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::os::unix::fs::symlink;
    #[test]
    fn daily_files_and_seven_days() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("logs");
        let mut log = ErrorLog::new(Some(dir.clone()));
        for d in 1..=8 {
            let when = Local.with_ymd_and_hms(2026, 1, d, 12, 30, 0).unwrap();
            log.record_at(when, "test", "one\nline");
            log.record_at(when, "test", "again");
        }
        assert!(log.take_warning().is_none());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 7);
        assert!(!dir.join("error-2026-01-01.log").exists());
        assert!(dir.join("error-2026-01-02.log").exists());
        let path = dir.join("error-2026-01-08.log");
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 2);
        assert_eq!(dir.metadata().unwrap().mode() & 0o777, 0o700);
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
    }
    #[test]
    fn startup_cleanup_ignores_unrelated_files_and_links() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let old = dir.join("error-2001-01-01.log");
        let keep = dir.join("notes.log");
        let link = dir.join("error-2001-01-02.log");
        fs::write(&old, "").unwrap();
        fs::write(&keep, "private").unwrap();
        symlink(&keep, &link).unwrap();
        let today = dir.join(format!("error-{}.log", Local::now().date_naive()));
        symlink(&keep, &today).unwrap();
        let mut log = ErrorLog::new(Some(dir.into()));
        assert!(!old.exists() && link.is_symlink());
        log.record("test", "must not append to a symlink");
        assert!(log.take_warning().is_some());
        assert_eq!(fs::read_to_string(keep).unwrap(), "private");
    }
}
