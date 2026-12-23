use std::{ffi::OsString, time::SystemTime};
#[derive(Debug, Clone)]
pub enum EntryKind {
    File,
    Dir,
    Symlink { target_is_dir: bool, broken: bool },
    Other,
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: OsString,
    pub display: String,
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub mode: u32,
    pub is_exec: bool,
    pub uid: u32,
    pub gid: u32,
    pub target: Option<String>,
}
impl Entry {
    pub const HIDDEN: u32 = 1 << 25;
    pub fn hidden(&self) -> bool {
        self.mode & Self::HIDDEN != 0 || self.name.as_encoded_bytes().starts_with(b".")
    }
    /// 소유자를 알 수 없는 VFS(압축·원격)가 uid/gid에 채우는 값.
    pub const UNKNOWN_ID: u32 = u32::MAX;
    /// `mode`의 상위 비트에 싣는 표시: 암호화·미지원 방식이라 읽을 수 없는 압축 항목.
    pub const UNREADABLE: u32 = 1 << 24;
    pub fn unreadable(&self) -> bool {
        self.mode & Self::UNREADABLE != 0
    }
    pub fn directory(&self) -> bool {
        matches!(
            self.kind,
            EntryKind::Dir
                | EntryKind::Symlink {
                    target_is_dir: true,
                    ..
                }
        )
    }
    pub fn size_label(&self) -> String {
        match self.kind {
            EntryKind::Dir => "<DIR>".into(),
            EntryKind::Symlink { .. } => "<LINK>".into(),
            _ => {
                if self.size < 1024 {
                    return self.size.to_string();
                }
                let mut n = self.size as f64;
                for unit in ["K", "M", "G", "T", "P", "E"] {
                    n /= 1024.;
                    if n < 1023.95 {
                        return format!("{n:.1}{unit}");
                    }
                }
                unreachable!()
            }
        }
    }
    pub fn time_label(&self) -> String {
        self.modified
            .map(|t| {
                let old = t.elapsed().is_ok_and(|d| d.as_secs() >= 365 * 86400);
                chrono::DateTime::<chrono::Local>::from(t)
                    .format(if old { " %Y-%m-%d" } else { "%m-%d %H:%M" })
                    .to_string()
            })
            .unwrap_or_default()
    }
}
#[derive(Default, Clone, Copy)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Time,
}
#[derive(Default, Clone, Copy)]
pub struct SortSpec {
    pub key: SortKey,
    pub reverse: bool,
}
