use super::entry::*;
use crate::{
    event::AppEvent,
    text::sanitize_display,
    vfs::{self, Cancel},
};
use std::{fs, io, os::unix::fs::MetadataExt, path::Path, sync::mpsc::Sender};
pub(crate) fn build(path: &Path, name: std::ffi::OsString, m: &fs::Metadata) -> Entry {
    let kind = if m.is_symlink() {
        let dest = fs::metadata(path);
        EntryKind::Symlink {
            target_is_dir: dest.as_ref().is_ok_and(|d| d.is_dir()),
            broken: dest.is_err(),
        }
    } else if m.is_dir() {
        EntryKind::Dir
    } else if m.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    };
    Entry {
        display: sanitize_display(&name.to_string_lossy()),
        name,
        kind,
        size: m.len(),
        mode: m.mode(),
        is_exec: m.is_file() && m.mode() & 0o111 != 0,
        modified: m.modified().ok(),
        uid: m.uid(),
        gid: m.gid(),
        target: if m.is_symlink() {
            fs::read_link(path)
                .ok()
                .map(|p| sanitize_display(&p.to_string_lossy()))
        } else {
            None
        },
    }
}
pub(crate) fn entry(path: &Path, name: std::ffi::OsString) -> io::Result<Entry> {
    Ok(build(path, name, &fs::symlink_metadata(path)?))
}
/// 디렉터리의 항목을 정렬 없이 읽는다. `cancel`이 있으면 항목마다 확인한다.
pub(crate) fn read_entries(
    path: &Path,
    hidden: bool,
    cancel: Option<&Cancel>,
) -> io::Result<Vec<Entry>> {
    let mut entries = vec![];
    for item in fs::read_dir(path)? {
        if let Some(c) = cancel {
            c.check()?
        }
        let Ok(item) = item else { continue };
        let name = item.file_name();
        if !hidden && name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        if let Ok(e) = entry(&item.path(), name) {
            entries.push(e)
        }
    }
    Ok(entries)
}
/// 로컬 전용 얇은 래퍼. 정렬과 `..` 삽입은 `vfs::finish_listing`이 한다.
pub fn list(path: &Path, sort: SortSpec, hidden: bool) -> io::Result<Vec<Entry>> {
    let entries = read_entries(path, hidden, None)?;
    let parent = entry(path.parent().unwrap_or(path), "..".into())?;
    Ok(vfs::finish_listing(entries, sort, parent))
}
pub fn spawn(
    tx: Sender<AppEvent>,
    panel: usize,
    path: std::path::PathBuf,
    generation: u64,
    sort: SortSpec,
    resolve: bool,
) {
    std::thread::spawn(move || {
        let result = if resolve {
            path.canonicalize().and_then(|canonical| {
                let entries = list(&canonical, sort, true)?;
                let _ = tx.send(AppEvent::Resolved {
                    panel,
                    generation,
                    path: canonical,
                });
                Ok(entries)
            })
        } else {
            list(&path, sort, true)
        }
        .map_err(|e| {
            crate::localized!(
                format,
                "디렉터리 읽기 실패: {}",
                "Cannot read directory: {}",
                crate::error::describe(&e)
            )
        });
        let _ = tx.send(AppEvent::DirLoaded {
            panel,
            r#gen: generation,
            result,
        });
    });
}
