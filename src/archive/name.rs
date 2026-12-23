//! 압축 안 항목 이름의 정규화. 안전하지 않은 이름을 거르는 규칙은 이 파일 한 곳에만 둔다.
use super::cp949;
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

/// 비UTF-8 항목 이름의 해석 방식(`[archive] name_encoding`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum NameEncoding {
    /// UTF-8이 아니면 CP949 엄격 디코딩을 시도하고, 실패하면 원시 바이트를 보존한다.
    #[default]
    Auto,
    /// 변환하지 않는다(원시 바이트 보존).
    Utf8,
    /// 비UTF-8 이름을 CP949로 시도한다(실패하면 원시 바이트).
    Cp949,
}
impl NameEncoding {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "auto" => Some(Self::Auto),
            "utf8" => Some(Self::Utf8),
            "cp949" => Some(Self::Cp949),
            _ => None,
        }
    }
}

/// 항목 이름의 원시 바이트를 모드에 맞게 해석한다. 반환의 `bool`은 CP949로 변환했는지다.
///
/// UTF-8 플래그가 있거나 유효한 UTF-8이면 그대로 쓴다. 변환 결과는 NFC로 정규화하지 않으며,
/// 호출자가 결과에 `normalize_name`(안전 규칙)을 그대로 적용한다.
pub fn decode_entry_name(raw: &[u8], utf8_flag: bool, mode: NameEncoding) -> (Cow<'_, [u8]>, bool) {
    if utf8_flag || mode == NameEncoding::Utf8 || std::str::from_utf8(raw).is_ok() {
        return (Cow::Borrowed(raw), false);
    }
    match cp949::decode(raw) {
        Some(s) => (Cow::Owned(s.into_bytes()), true),
        None => (Cow::Borrowed(raw), false),
    }
}

/// 이름을 받아들이지 않는 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsafe {
    /// NUL 바이트 포함
    Nul,
    /// 선행 `/` 또는 드라이브 접두(`C:`)
    Absolute,
    /// `..` 성분 포함
    ParentDir,
    /// 현재 플랫폼의 파일명으로 표현할 수 없는 성분
    InvalidComponent,
}

/// 원시 이름을 루트 기준 상대 경로로 바꾼다.
///
/// 1. zip이면 `\`를 `/`로 바꾼다(tar는 그대로).
/// 2. NUL이 있으면 거부한다.
/// 3. 선행 `/`나 `C:` 같은 드라이브 접두가 있으면 거부한다.
/// 4. 빈 성분과 `.`은 버리고, `..`이 하나라도 있으면 거부한다(정규화로 상쇄하지 않는다).
///
/// 결과가 빈 경로이면 루트 자신을 뜻하므로 호출자가 건너뛴다.
pub fn normalize_name(raw: &[u8], zip: bool) -> Result<PathBuf, Unsafe> {
    if raw.contains(&0) {
        return Err(Unsafe::Nul);
    }
    let owned;
    let name = if zip && raw.contains(&b'\\') {
        owned = raw
            .iter()
            .map(|&b| if b == b'\\' { b'/' } else { b })
            .collect::<Vec<u8>>();
        owned.as_slice()
    } else {
        raw
    };
    if name.first() == Some(&b'/')
        || (name.len() >= 2 && name[0].is_ascii_alphabetic() && name[1] == b':')
    {
        return Err(Unsafe::Absolute);
    }
    let mut out = PathBuf::new();
    for part in name.split(|&b| b == b'/') {
        match part {
            b"" | b"." => {}
            b".." => return Err(Unsafe::ParentDir),
            p => {
                let part = crate::fs::platform::os_str(p).map_err(|_| Unsafe::InvalidComponent)?;
                #[cfg(windows)]
                if !crate::fs::platform::valid_component(part) {
                    return Err(Unsafe::InvalidComponent);
                }
                out.push(part)
            }
        }
    }
    Ok(out)
}

/// 패널이 쓰는 `/`로 시작하는 경로를 색인 키(루트 기준 상대 경로)로 바꾼다.
/// `.`은 버리고 `..`은 논리적으로 한 단계 올라간다(루트 위로는 올라가지 않는다).
pub fn key_of(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut key = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(p) => key.push(p),
            Component::ParentDir => {
                key.pop();
            }
            _ => (),
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(s: &str, zip: bool) -> Result<String, Unsafe> {
        normalize_name(s.as_bytes(), zip)
            .map(|p| p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
    }
    #[test]
    fn accepts_plain_names() {
        assert_eq!(n("a/b/c.txt", false).unwrap(), "a/b/c.txt");
        assert_eq!(n("./a//b/", false).unwrap(), "a/b");
        assert_eq!(
            n("한 글/파일 이름.txt", true).unwrap(),
            "한 글/파일 이름.txt"
        );
        assert_eq!(n("", false).unwrap(), "");
        assert_eq!(n("./", false).unwrap(), "");
        #[cfg(unix)]
        assert_eq!(n("a..b/..c/d..", false).unwrap(), "a..b/..c/d..");
    }
    #[test]
    fn rejects_parent_components() {
        for s in ["../x", "a/../../x", "a/..", "..", "a/b/../c", "./../x"] {
            assert_eq!(n(s, false), Err(Unsafe::ParentDir), "{s}");
        }
    }
    #[test]
    fn rejects_absolute_and_drive() {
        for s in ["/abs", "//x", "C:\\x", "c:/x", "Z:"] {
            assert_eq!(n(s, true), Err(Unsafe::Absolute), "{s}");
        }
    }
    #[test]
    fn rejects_nul() {
        assert_eq!(normalize_name(b"a\0b", false), Err(Unsafe::Nul));
        assert_eq!(normalize_name(b"\0", true), Err(Unsafe::Nul));
    }
    #[test]
    fn backslash_only_in_zip() {
        assert_eq!(n("a\\..\\..\\x", true), Err(Unsafe::ParentDir));
        assert_eq!(n("a\\b", true).unwrap(), "a/b");
        #[cfg(unix)]
        assert_eq!(n("a\\..\\x", false).unwrap(), "a\\..\\x");
        assert_eq!(n("\\abs", true), Err(Unsafe::Absolute));
    }
    #[test]
    #[cfg(unix)]
    fn non_utf8_is_preserved() {
        let p = normalize_name(b"a/\xff\xfe.txt", false).unwrap();
        assert_eq!(p.as_os_str().as_encoded_bytes(), b"a/\xff\xfe.txt");
    }
    #[test]
    fn key_of_is_lexical_and_bounded() {
        assert_eq!(key_of(Path::new("/")), PathBuf::new());
        assert_eq!(key_of(Path::new("/a/b/../c/./d")), PathBuf::from("a/c/d"));
        assert_eq!(key_of(Path::new("/../../a")), PathBuf::from("a"));
    }
}
