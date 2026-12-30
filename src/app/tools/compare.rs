use super::*;
use std::{
    collections::BTreeMap,
    io::{self, Read},
    path::Path,
};

fn list(loc: &Location, dir: &Path, c: &Cancel) -> io::Result<BTreeMap<OsString, Entry>> {
    let mut out = BTreeMap::new();
    for e in loc.vfs.list(&loc.path.join(dir), c)?.entries {
        if !crate::ops::valid_name(&e.name) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        out.insert(e.name.clone(), e);
    }
    Ok(out)
}
fn equal(a: &Location, b: &Location, path: &Path, size: u64, c: &Cancel) -> io::Result<bool> {
    let mut left = a.vfs.open_read(&a.path.join(path))?;
    let mut right = b.vfs.open_read(&b.path.join(path))?;
    let mut x = vec![0; 65536];
    let mut y = vec![0; 65536];
    let mut left_bytes = size;
    while left_bytes > 0 {
        c.check()?;
        let n = left_bytes.min(65536) as usize;
        left.read_exact(&mut x[..n])?;
        right.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left_bytes -= n as u64;
    }
    Ok(left.read(&mut x[..1])? == 0 && right.read(&mut y[..1])? == 0)
}
pub(super) fn directories(a: Location, b: Location, c: Cancel) -> io::Result<Report> {
    let mut stack = vec![PathBuf::new()];
    let mut result = Report::default();
    while let Some(dir) = stack.pop() {
        c.check()?;
        let mut other = list(&b, &dir, &c)?;
        for (name, e) in list(&a, &dir, &c)? {
            c.check()?;
            let path = dir.join(&name);
            let (tag, copy) = match (&e.kind, other.remove(&name)) {
                (EntryKind::Dir, Some(r)) if matches!(r.kind, EntryKind::Dir) => {
                    stack.push(path);
                    continue;
                }
                (EntryKind::File, Some(r)) if matches!(r.kind, EntryKind::File) => {
                    if e.size == r.size && equal(&a, &b, &path, e.size, &c)? {
                        ("=", false)
                    } else {
                        let tag = match (e.modified, r.modified) {
                            (Some(l), Some(r)) if l > r => "≠>",
                            (Some(l), Some(r)) if l < r => "≠<",
                            _ => "≠",
                        };
                        (tag, true)
                    }
                }
                (EntryKind::File | EntryKind::Dir, None) => ("+", true),
                _ => ("!", false),
            };
            let suffix = if e.directory() { "/" } else { "" };
            result
                .lines
                .push(format!("{tag}  {}{suffix}", path.display()));
            result.paths.push(copy.then_some(path));
        }
        for (name, e) in other {
            let suffix = if e.directory() { "/" } else { "" };
            result
                .lines
                .push(format!("-  {}{suffix}", dir.join(&name).display()));
            result
                .paths
                .push(matches!(e.kind, EntryKind::File | EntryKind::Dir).then(|| dir.join(name)));
        }
    }
    Ok(result)
}

fn read(loc: Location, c: &Cancel) -> io::Result<Vec<String>> {
    const MAX: u64 = 2 * 1024 * 1024;
    let entry = loc.vfs.stat(&loc.path)?;
    if !matches!(entry.kind, EntryKind::File) || entry.size > MAX {
        return Err(io::Error::other(pick(
            "2 MiB 이하 일반 파일을 선택하세요",
            "Select regular files up to 2 MiB",
        )));
    }
    let mut bytes = vec![];
    let mut file = loc.vfs.open_prefix(&loc.path, MAX)?;
    let mut buf = [0; 8192];
    loop {
        c.check()?;
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
    }
    let text = crate::viewer::Encoding::detect(&bytes).decode(&bytes);
    if text.contains('\0') {
        return Err(io::Error::other(pick("바이너리 파일", "Binary file")));
    }
    Ok(text.split('\n').map(String::from).collect())
}
pub(super) fn diff(a: Location, b: Location, c: Cancel) -> io::Result<Vec<String>> {
    let a = read(a, &c)?;
    let b = read(b, &c)?;
    let mut out = vec![];
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        c.check()?;
        if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        let insert = b
            .get(j..)
            .is_some_and(|v| v.iter().take(16).any(|s| Some(s) == a.get(i)));
        let delete = a
            .get(i..)
            .is_some_and(|v| v.iter().take(16).any(|s| Some(s) == b.get(j)));
        let mut left = String::new();
        let mut right = String::new();
        if i < a.len() && (!insert || delete) {
            left = format!("{}  {}", i + 1, a[i].replace('\t', "    "));
            i += 1;
        }
        if j < b.len() && (!delete || insert) {
            right = format!("{}  {}", j + 1, b[j].replace('\t', "    "));
            j += 1;
        }
        out.push(format!("{left}\t{right}"));
        if out.len() > 50000 {
            out.push(pick("표시 한도 도달", "Display limit reached").into());
            break;
        }
    }
    if out.is_empty() {
        out.push(pick("같은 텍스트", "Identical text").into())
    }
    Ok(out)
}

#[test]
fn compares_bytes_recursively_and_excludes_target_only_files() {
    let d = tempfile::tempdir().unwrap();
    let loc = |name: &str| Location {
        path: d.path().join(name),
        vfs: VfsRef::local(),
    };
    for name in ["a", "b"] {
        let p = loc(name).path;
        std::fs::create_dir_all(p.join("sub")).unwrap();
        std::fs::write(p.join("sub/test"), name).unwrap();
        std::fs::write(p.join("same"), "한글").unwrap();
    }
    std::fs::write(loc("b").path.join("keep"), "").unwrap();
    let r = directories(loc("a"), loc("b"), Cancel::new()).unwrap();
    assert_eq!(
        r.paths.into_iter().flatten().collect::<Vec<_>>(),
        [PathBuf::from("keep"), PathBuf::from("sub/test")]
    );
    assert_eq!(
        diff(loc("a/sub/test"), loc("b/sub/test"), Cancel::new())
            .unwrap()
            .len(),
        1
    );
}
