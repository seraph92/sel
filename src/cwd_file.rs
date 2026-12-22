//! 종료 시 활성 패널의 경로를 셸 래퍼가 읽을 파일에 남긴다.
use std::{
    fs,
    io::{self, Write},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
};

/// `--cwd-file` 옵션이 `SEL_CWD_FILE`보다 우선한다. 빈 값은 없는 것으로 본다.
pub fn target(option: Option<PathBuf>, env: Option<std::ffi::OsString>) -> Option<PathBuf> {
    option
        .or_else(|| env.map(PathBuf::from))
        .filter(|p| !p.as_os_str().is_empty())
}
/// 경로의 원시 바이트를 개행 없이 같은 디렉터리의 임시 파일에 쓰고 rename으로 교체한다.
pub fn write(file: &Path, cwd: &Path) -> io::Result<()> {
    let dir = match file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{name}.sel-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let result = (|| {
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        out.write_all(cwd.as_os_str().as_bytes())?;
        out.sync_all()?;
        fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
