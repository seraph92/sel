//! 비로컬 VFS의 목록 적재 워커. 로컬은 기존 `fs::listing::spawn`을 그대로 쓴다.
use super::*;
use crate::event::AppEvent;
use std::sync::mpsc::Sender;
pub fn spawn(
    tx: Sender<AppEvent>,
    panel: usize,
    vfs: VfsRef,
    path: PathBuf,
    generation: u64,
    sort: SortSpec,
    resolve: bool,
) {
    std::thread::spawn(move || {
        let cancel = Cancel::new();
        let load = |dir: &Path| -> io::Result<Vec<Entry>> {
            let out = vfs.list(dir, &cancel)?;
            if let Some(note) = out.note {
                let _ = tx.send(AppEvent::ListNote {
                    panel,
                    r#gen: generation,
                    note,
                });
            }
            let parent = dotdot(&*vfs, dir)?;
            Ok(finish_listing(out.entries, sort, parent))
        };
        let result = if resolve {
            vfs.canonical(&path).and_then(|canonical| {
                let entries = load(&canonical)?;
                let _ = tx.send(AppEvent::Resolved {
                    panel,
                    generation,
                    path: canonical,
                });
                Ok(entries)
            })
        } else {
            load(&path)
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
