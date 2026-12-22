use super::*;
use crate::vfs::FileId;
use std::collections::HashSet;
#[derive(Default)]
pub(super) struct Totals {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
}
/// 조회 결과와 같은 파일 판정용 식별자(로컬만).
pub(super) struct Meta {
    pub entry: Entry,
    pub id: Option<FileId>,
}
impl Meta {
    pub fn is_dir(&self) -> bool {
        matches!(self.entry.kind, EntryKind::Dir)
    }
    pub fn is_file(&self) -> bool {
        matches!(self.entry.kind, EntryKind::File)
    }
    pub fn is_symlink(&self) -> bool {
        matches!(self.entry.kind, EntryKind::Symlink { .. })
    }
    pub fn len(&self) -> u64 {
        self.entry.size
    }
    pub fn modified(&self) -> Option<SystemTime> {
        self.entry.modified
    }
    fn class(&self) -> u8 {
        match self.entry.kind {
            EntryKind::Dir => 1,
            EntryKind::File => 2,
            EntryKind::Symlink { .. } => 3,
            EntryKind::Other => 4,
        }
    }
    /// 종류가 같은지. 로컬은 파일 유형 비트까지 비교한다(FIFO와 소켓 구분).
    pub fn same_type(&self, other: &Meta) -> bool {
        const TYPE_BITS: u32 = 0o170000;
        let (a, b) = (self.entry.mode & TYPE_BITS, other.entry.mode & TYPE_BITS);
        self.class() == other.class() && (a == 0 || b == 0 || a == b)
    }
}
pub(super) struct Node {
    pub path: PathBuf,
    pub meta: Meta,
    pub children: Vec<Node>,
    pub complete: bool,
    pub count: u64,
    pub bytes: u64,
}
/// 같은 항목인지. 식별자가 있으면 그것으로, 없으면 종류·크기·시각으로 본다.
pub(super) fn same(a: &Meta, b: &Meta) -> bool {
    match (a.id, b.id) {
        (Some(x), Some(y)) => x == y,
        // 디렉터리는 안의 항목을 지우거나 만들면 크기·시각이 바뀌므로 종류만 본다.
        (None, None) if a.is_dir() => b.is_dir(),
        (None, None) => {
            a.class() == b.class() && a.len() == b.len() && a.modified() == b.modified()
        }
        _ => false,
    }
}
pub(super) fn targets(worker: &Worker, spec: &JobSpec) -> io::Result<Vec<PathBuf>> {
    if spec.sources.is_empty() {
        return Err(invalid(crate::i18n::pick(
            "작업 대상이 없습니다",
            "No items selected",
        )));
    }
    let (srcv, dstv) = (&worker.vfs.src, &worker.vfs.dst);
    let same_vfs = srcv.id == dstv.id;
    let mut out = vec![];
    let mut ids = HashSet::new();
    let mut dirs = HashSet::new();
    if same_vfs && matches!(spec.kind, JobKind::Copy | JobKind::Move) {
        for src in &spec.sources {
            worker.check()?;
            if let Ok((meta, id)) = srcv.stat_id(src) {
                if let Some(id) = id {
                    ids.insert(id);
                }
                if matches!(meta.kind, EntryKind::Dir) {
                    dirs.insert(srcv.canonical(src)?);
                }
            }
        }
    }
    for src in &spec.sources {
        worker.check()?;
        let name = src.file_name().ok_or_else(|| {
            invalid(crate::i18n::pick(
                "루트 디렉터리는 작업할 수 없습니다",
                "Cannot operate on the root directory",
            ))
        })?;
        if spec.kind == JobKind::Delete {
            out.push(PathBuf::new());
            continue;
        }
        let dest = spec.dest.as_ref().ok_or_else(|| {
            invalid(crate::i18n::pick(
                "대상을 입력하세요",
                "Enter a destination",
            ))
        })?;
        let direct = existing(dstv, dest)?;
        let dst = if spec.kind == JobKind::Rename {
            if spec.sources.len() != 1
                || src.parent() != dest.parent()
                || dest.file_name().is_none_or(|n| !valid_name(n))
            {
                return Err(invalid(crate::i18n::pick(
                    "잘못된 이름입니다",
                    "Invalid name",
                )));
            }
            if dest != src && direct.is_some() {
                return Err(invalid(crate::i18n::pick(
                    "이미 존재하는 이름입니다",
                    "Already exists",
                )));
            }
            out.push(dest.clone());
            continue;
        } else if dstv.stat_follow(dest).is_ok_and(|e| e.directory()) {
            dest.join(name)
        } else if direct.is_none() && spec.sources.len() == 1 {
            dest.clone()
        } else {
            return Err(invalid(crate::i18n::pick(
                "대상 디렉터리가 올바르지 않습니다",
                "Invalid destination directory",
            )));
        };
        let parent = dst
            .parent()
            .filter(|p| dstv.stat_follow(p).is_ok_and(|e| e.directory()))
            .ok_or_else(|| {
                invalid(crate::i18n::pick(
                    "대상 상위 폴더가 없습니다",
                    "Destination parent does not exist",
                ))
            })?;
        let parent = dstv.canonical(parent)?;
        let resolved = parent.join(dst.file_name().ok_or_else(|| {
            invalid(crate::i18n::pick(
                "잘못된 대상입니다",
                "Invalid destination",
            ))
        })?);
        if resolved.ancestors().any(|p| dirs.contains(p)) {
            return Err(invalid(crate::i18n::pick(
                "디렉터리를 자기 자신 안으로 복사하거나 이동할 수 없습니다",
                "Cannot copy or move a directory into itself",
            )));
        }
        if existing(dstv, &dst)?.is_some_and(|m| m.id.is_some_and(|id| ids.contains(&id))) {
            return Err(invalid(crate::i18n::pick(
                "원본과 대상이 같은 파일입니다",
                "Source and destination are the same file",
            )));
        }
        out.push(dst)
    }
    Ok(out)
}
impl Worker {
    pub(super) fn scan(&mut self, path: &Path, t: &mut Totals) -> io::Result<Option<Node>> {
        self.progress(path, false);
        let src = self.vfs.src.clone();
        let Some((entry, id)) = self.attempt(path, |_| src.stat_id(path))? else {
            return Ok(None);
        };
        let meta = Meta { entry, id };
        let mut children = vec![];
        let mut complete = true;
        let mut count = 1;
        let mut bytes = 0;
        if meta.is_dir() {
            t.dirs += 1;
            let Some(paths) = self.attempt(path, |w| {
                Ok(src
                    .list(path, &w.token)?
                    .entries
                    .into_iter()
                    .map(|e| path.join(e.name))
                    .collect::<Vec<_>>())
            })?
            else {
                return Ok(None);
            };
            for child in paths {
                self.check()?;
                if let Some(node) = self.scan(&child, t)? {
                    count += node.count;
                    bytes += node.bytes;
                    complete &= node.complete;
                    children.push(node)
                } else {
                    complete = false
                }
            }
        } else {
            t.files += 1;
            if meta.is_file() {
                bytes = meta.len();
                t.bytes += bytes
            }
        }
        Ok(Some(Node {
            path: path.into(),
            meta,
            children,
            complete,
            count,
            bytes,
        }))
    }
}
