//! 실행 중 선택된 언어를 UI와 워커에서 공유한다. 사용자 입력과 파일명은 번역하지 않는다.
pub fn message(key: &'static str) -> &'static str {
    if !english() {
        return key;
    }
    match key {
        crate::app::PEEK_NO_SHELL => "No subshell running. Press Ctrl+] to start one.",
        crate::app::SUBSHELL_BUSY => "A subshell job is running. Quitting will stop it.",
        crate::app::askpass::WAITING => " (awaiting authentication)",
        crate::ui::peek::TITLE => " Subshell (read only · any key to close · Ctrl+] to switch) ",
        "파일이 너무 커서 편집할 수 없습니다([remote] edit_max_bytes 상한)" => {
            "File exceeds [remote] edit_max_bytes"
        }
        crate::sftp::target::INVALID_TARGET => "Invalid connection target",
        crate::subshell::NESTED_MESSAGE => "Already running in a subshell",
        crate::vfs::msg::SHELL => "Switch to a local panel to run commands",
        crate::vfs::msg::FIND => "Search is available in local directories only",
        crate::vfs::msg::EDIT => "Copy the file out of the archive before editing",
        crate::vfs::msg::ENTER_FILE => "Copy the file or press F3 to view",
        crate::vfs::msg::TOO_BIG => "File too large to view. Copy it before opening.",
        crate::vfs::msg::NOT_CONNECTED => "Feature unavailable",
        crate::vfs::msg::COPY_TO_ARCHIVE => "Cannot copy into an archive",
        crate::vfs::msg::REMOTE_TO_REMOTE => "Copy through a local panel between remote locations",
        crate::vfs::msg::COPY_TO_READONLY => "Cannot copy to a read-only location",
        _ => key,
    }
}
use std::sync::atomic::{AtomicBool, Ordering};
static ENGLISH: AtomicBool = AtomicBool::new(true);
pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}
fn set_english(value: bool) {
    ENGLISH.store(value, Ordering::Relaxed)
}
pub fn pick(ko: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { ko }
}

/// 두 언어의 형식 문자열과 인자를 컴파일 시점에 함께 검사한다.
#[macro_export]
macro_rules! localized {
 ($op:path, $ko:literal, $en:literal $(, $arg:expr)* $(,)?)=>{
 if $crate::i18n::english(){$op!($en $(,$arg)*)}else{$op!($ko $(,$arg)*)}
 };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Korean,
}
impl Language {
    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "en" => Some(Self::English),
            "ko" => Some(Self::Korean),
            _ => None,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Korean => "ko",
        }
    }
    pub fn activate(self) {
        set_english(self == Self::English)
    }
}
pub fn current() -> Language {
    if english() {
        Language::English
    } else {
        Language::Korean
    }
}

/// 설정에 언어가 없을 때 사용할 시작 언어를 정한다.
static DEFAULT: std::sync::OnceLock<Language> = std::sync::OnceLock::new();
pub fn initialize(language: Language) {
    DEFAULT.get_or_init(|| {
        language.activate();
        language
    });
}
pub fn fallback() -> Language {
    DEFAULT.get().copied().unwrap_or_default()
}
