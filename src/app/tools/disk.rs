use super::*;
use std::path::Path;

/// 단일 디렉터리의 재귀 논리적 크기(바이트)를 계산한다. 취소 시 `None`을 반환한다.
pub fn dir_bytes(vfs: &VfsRef, start: &Path, c: &Cancel) -> Option<u64> {
    let mut pending = vec![start.to_path_buf()];
    let mut bytes = 0u128;
    while let Some(path) = pending.pop() {
        c.check().ok()?;
        let Ok(entries) = vfs.list(&path, c) else {
            continue;
        };
        for child in entries.entries {
            if !crate::ops::valid_name(&child.name) {
                continue;
            }
            match child.kind {
                EntryKind::Dir => pending.push(path.join(child.name)),
                EntryKind::File => bytes += u128::from(child.size),
                _ => {}
            }
        }
    }
    Some(bytes.min(u64::MAX as u128) as u64)
}

pub(super) fn report(root: Location, c: Cancel) -> Lines {
    let mut sizes = vec![];
    let mut skipped = 0;
    let mut pending = vec![];
    let mut total = 0u128;
    let root_entries = root
        .vfs
        .list(&root.path, &c)
        .map_err(|e| crate::error::describe(&e))?;
    if root_entries.note.is_some() {
        skipped += 1
    }
    for e in root_entries.entries {
        if !crate::ops::valid_name(&e.name) {
            skipped += 1;
            continue;
        }
        c.check().map_err(|e| e.to_string())?;
        let mut bytes = 0u128;
        match e.kind {
            EntryKind::Dir => pending.push(root.path.join(&e.name)),
            EntryKind::File => bytes = e.size.into(),
            _ => {
                skipped += 1;
                continue;
            }
        }
        while let Some(path) = pending.pop() {
            c.check().map_err(|e| e.to_string())?;
            let Ok(entries) = root.vfs.list(&path, &c) else {
                skipped += 1;
                continue;
            };
            if entries.note.is_some() {
                skipped += 1
            }
            for child in entries.entries {
                if !crate::ops::valid_name(&child.name) {
                    skipped += 1;
                    continue;
                }
                match child.kind {
                    EntryKind::Dir => pending.push(path.join(child.name)),
                    EntryKind::File => bytes += u128::from(child.size),
                    _ => skipped += 1,
                }
            }
        }
        sizes.push((bytes, e.display));
        total += bytes;
    }
    sizes.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut lines = vec![crate::localized!(
        format,
        "합계 {total} B · 생략/일부 {skipped}",
        "Total {total} B · skipped/partial {skipped}"
    )];
    for (size, name) in sizes {
        let pct = size * 100 / total.max(1);
        let bar = "#".repeat((pct / 5) as usize);
        lines.push(format!(
            "{} {}% {} B  {name}",
            text::pad_end(&bar, 20),
            text::pad_start(&pct.to_string(), 3),
            text::pad_start(&size.to_string(), 14)
        ));
    }
    Ok(lines.into())
}
#[test]
fn disk_counts_hidden_and_skips_cycles() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().to_owned();
    std::fs::create_dir(path.join("sub")).unwrap();
    std::fs::write(path.join("sub/.hidden"), "abc").unwrap();
    std::fs::write(path.join("small"), "x").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&path, path.join("sub/loop")).unwrap();
    let root = Location {
        path,
        vfs: VfsRef::local(),
    };
    let c = Cancel::new();
    let r = report(root.clone(), c.clone()).unwrap();
    assert!(r.lines[0].contains("4 B"));
    assert!(r.lines[1].contains("75%") && r.lines[1].ends_with("sub"));
    c.cancel();
    assert!(report(root, c).is_err());
}
