//! 파일 권한과 경로 표현의 플랫폼 차이를 모은다.
use std::{
    ffi::OsStr,
    fs::{DirBuilder, OpenOptions},
    io,
};

pub fn directory(mode: u32) -> DirBuilder {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = DirBuilder::new();
        builder.mode(mode);
        builder
    }
    #[cfg(windows)]
    {
        // 새 파일과 디렉터리는 상위 폴더의 ACL을 상속한다.
        let _ = mode;
        DirBuilder::new()
    }
}

pub fn private_file() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    options
}

#[cfg(windows)]
pub const OPEN_REPARSE_POINT: u32 = 0x00200000;

pub fn os_str(bytes: &[u8]) -> io::Result<&OsStr> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(OsStr::from_bytes(bytes))
    }
    #[cfg(windows)]
    {
        std::str::from_utf8(bytes)
            .map(OsStr::new)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

#[cfg(windows)]
pub fn valid_component(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(|c| c < ' ')
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|prefix| {
        matches!(
            stem.strip_prefix(prefix),
            Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
        )
    })
}

/// Win32 도구가 일반 드라이브 경로를 받도록 한다. 일반 표기가 같은 경로를
/// 가리키는 경우에만 확장 경로 접두사를 제거한다.
pub fn canonical(path: &std::path::Path) -> io::Result<std::path::PathBuf> {
    let full = path.canonicalize()?;
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(prefix)) = full.components().next()
        && matches!(prefix.kind(), std::path::Prefix::VerbatimDisk(_))
        && let Some(dos) = full.to_str().and_then(|s| s.strip_prefix(r"\\?\"))
        && std::fs::canonicalize(dos).is_ok_and(|p| p == full)
    {
        return Ok(dos.into());
    }
    Ok(full)
}
