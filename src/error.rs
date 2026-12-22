//! 앱 자체의 오류 설명은 유지하고 운영체제 오류를 한국어로 표시한다.
use std::io::{Error, ErrorKind};

pub fn describe(error: &Error) -> String {
    let message = match error.kind() {
        ErrorKind::NotFound => {
            crate::i18n::pick("파일이나 디렉터리가 없습니다", "No such file or directory")
        }
        ErrorKind::PermissionDenied => {
            crate::i18n::pick("접근 권한이 없습니다", "Permission denied")
        }
        ErrorKind::AlreadyExists => crate::i18n::pick("이미 존재하는 이름입니다", "Already exists"),
        ErrorKind::NotADirectory => crate::i18n::pick("디렉터리가 아닙니다", "Not a directory"),
        ErrorKind::IsADirectory => {
            crate::i18n::pick("디렉터리에는 사용할 수 없습니다", "Is a directory")
        }
        ErrorKind::DirectoryNotEmpty => {
            crate::i18n::pick("디렉터리가 비어 있지 않습니다", "Directory not empty")
        }
        ErrorKind::ReadOnlyFilesystem => {
            crate::i18n::pick("읽기 전용 파일시스템입니다", "Read-only filesystem")
        }
        ErrorKind::StorageFull => crate::i18n::pick("저장 공간이 부족합니다", "No space left"),
        ErrorKind::InvalidInput => crate::i18n::pick("입력값이 올바르지 않습니다", "Invalid input"),
        ErrorKind::Other if error.raw_os_error().is_none() => return error.to_string(),
        // 사유 문구를 직접 붙인 경우(읽기 전용 연결 등)는 그대로 보여 준다.
        ErrorKind::Unsupported if error.get_ref().is_some() => return error.to_string(),
        _ => {
            return error.raw_os_error().map_or_else(
                || crate::i18n::pick("입출력 오류가 발생했습니다", "I/O error").into(),
                |code| {
                    crate::localized!(
                        format,
                        "시스템 오류 (번호 {code})",
                        "System error (code {code})"
                    )
                },
            );
        }
    };
    message.into()
}
