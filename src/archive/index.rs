//! 압축 파일의 색인. 형식별 스캐너(zip/tar)가 `Builder`에 항목을 넣고 `finish`로 확정한다.
use super::name::NameEncoding;
use crate::vfs::Cancel;
use std::{
    collections::HashMap,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::SystemTime,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Zip,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
    TarZst,
    /// 7z 도구로 읽는 형식(7z, rar)
    SevenZip,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    File,
    Dir,
    Symlink,
    /// 하드링크·장치·FIFO 같은 특수 항목(읽거나 해제하지 않는다)
    Skip,
}

pub const ENCRYPTED: u8 = 1;
pub const UNSUPPORTED_METHOD: u8 = 2;

/// zip 항목을 직접 읽기 위한 위치 정보(중앙 디렉터리에서 얻는다).
#[derive(Clone, Copy, Debug)]
pub struct ZipInfo {
    pub header_start: u64,
    pub compressed: u64,
    pub method: u16,
    pub crc: u32,
}

#[derive(Clone, Debug)]
pub struct ArcEntry {
    /// 정규화된 내부 경로(루트 기준, 선행 `/` 없음)
    pub path: PathBuf,
    pub kind: Kind,
    pub size: u64,
    pub mtime: Option<SystemTime>,
    pub mode: Option<u32>,
    /// 압축 안의 순서(tar 순차 읽기 기준)
    pub ordinal: u32,
    pub zip: Option<ZipInfo>,
    /// 7z 도구에 넘길 항목 이름(압축 안의 원래 이름)
    pub raw: Option<Vec<u8>>,
    pub flags: u8,
    /// 심볼릭 링크 대상(원시 바이트)
    pub link: Option<Vec<u8>>,
    /// 하위 항목 때문에 합성된 디렉터리
    pub implicit: bool,
}

impl ArcEntry {
    pub fn new(path: PathBuf, kind: Kind) -> Self {
        Self {
            path,
            kind,
            size: 0,
            mtime: None,
            mode: None,
            ordinal: u32::MAX,
            zip: None,
            raw: None,
            flags: 0,
            link: None,
            implicit: false,
        }
    }
}

#[derive(Debug)]
pub struct ArchiveIndex {
    pub format: Format,
    pub entries: Vec<ArcEntry>,
    map: HashMap<PathBuf, u32>,
    children: HashMap<PathBuf, Vec<u32>>,
    /// 안전하지 않은 이름이라 색인에서 뺀 항목 수
    pub hidden: u32,
    /// 이름 충돌로 뺀 항목 수
    pub conflicts: u32,
    /// CP949로 해석해 이름을 복원한 항목 수
    pub converted: u32,
    pub truncated: bool,
    pub max_entries: usize,
}

impl ArchiveIndex {
    pub fn get(&self, key: &Path) -> Option<&ArcEntry> {
        self.map.get(key).map(|&i| &self.entries[i as usize])
    }
    pub fn children(&self, key: &Path) -> impl Iterator<Item = &ArcEntry> {
        self.children
            .get(key)
            .into_iter()
            .flatten()
            .map(|&i| &self.entries[i as usize])
    }
    /// 항목 수(합성 디렉터리 포함)
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// 목록 아래 보일 안내 문구(숨김·상한·충돌).
    pub fn note(&self) -> Option<String> {
        let mut parts = vec![];
        if self.hidden > 0 {
            parts.push(crate::localized!(
                format,
                "안전하지 않은 항목 {}개 숨김",
                "Hid {} unsafe entries",
                self.hidden
            ));
        }
        if self.converted > 0 {
            parts.push(crate::localized!(
                format,
                "이름 {}개를 CP949로 해석했습니다",
                "Decoded {} names using CP949",
                self.converted
            ));
        }
        if self.truncated {
            parts.push(crate::localized!(
                format,
                "항목이 많아 일부만 표시(상한 {})",
                "Showing up to {} entries",
                self.max_entries
            ));
        }
        if self.conflicts > 0 {
            parts.push(crate::localized!(
                format,
                "이름이 충돌한 항목 {}개 제외",
                "Excluded {} conflicting names",
                self.conflicts
            ));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// 스캐너가 항목을 넣는 도구. 암묵적 디렉터리 합성, 중복·충돌 처리, 상한을 맡는다.
pub struct Builder {
    entries: Vec<ArcEntry>,
    map: HashMap<PathBuf, u32>,
    max: usize,
    pub hidden: u32,
    pub converted: u32,
    conflicts: u32,
    truncated: bool,
}

impl Builder {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: vec![],
            map: HashMap::new(),
            max: max_entries,
            hidden: 0,
            converted: 0,
            conflicts: 0,
            truncated: false,
        }
    }
    /// 상한에 걸려 더 받지 않는 상태. 스캐너는 이때 스캔을 멈춘다.
    pub fn full(&self) -> bool {
        self.truncated
    }
    pub fn count(&self) -> usize {
        self.entries.len()
    }
    fn push(&mut self, e: ArcEntry) -> bool {
        if self.entries.len() >= self.max {
            self.truncated = true;
            return false;
        }
        self.map.insert(e.path.clone(), self.entries.len() as u32);
        self.entries.push(e);
        true
    }
    /// 정규화된 비어 있지 않은 경로의 항목을 넣는다.
    pub fn add(&mut self, e: ArcEntry) {
        if self.truncated || e.path.as_os_str().is_empty() {
            return;
        }
        let ancestors: Vec<PathBuf> = e
            .path
            .ancestors()
            .skip(1)
            .filter(|a| !a.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .collect();
        for dir in ancestors.into_iter().rev() {
            match self.map.get(&dir).copied() {
                None => {
                    let mut d = ArcEntry::new(dir, Kind::Dir);
                    d.implicit = true;
                    if !self.push(d) {
                        return;
                    }
                }
                Some(i) if self.entries[i as usize].kind != Kind::Dir => {
                    // 파일과 디렉터리가 충돌하면 디렉터리가 이긴다.
                    let mut d = ArcEntry::new(dir, Kind::Dir);
                    d.implicit = true;
                    self.entries[i as usize] = d;
                    self.conflicts += 1;
                }
                Some(_) => {}
            }
        }
        match self.map.get(&e.path).copied() {
            None => {
                self.push(e);
            }
            Some(i) => {
                let old = &self.entries[i as usize];
                match (old.kind == Kind::Dir, e.kind == Kind::Dir) {
                    // 디렉터리가 이미 있으면 같은 이름의 파일은 제외한다.
                    (true, false) => self.conflicts += 1,
                    (false, true) => {
                        self.conflicts += 1;
                        self.entries[i as usize] = e
                    }
                    // 같은 종류는 나중 항목이 앞 항목을 대체한다.
                    _ => self.entries[i as usize] = e,
                }
            }
        }
    }
    pub fn finish(self, format: Format) -> ArchiveIndex {
        let mut children: HashMap<PathBuf, Vec<u32>> = HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            let parent = e.path.parent().map(Path::to_path_buf).unwrap_or_default();
            children.entry(parent).or_default().push(i as u32);
        }
        ArchiveIndex {
            format,
            entries: self.entries,
            map: self.map,
            children,
            hidden: self.hidden,
            converted: self.converted,
            conflicts: self.conflicts,
            truncated: self.truncated,
            max_entries: self.max,
        }
    }
}

/// 읽을 때마다 취소 플래그를 확인한다(색인·건너뛰기 중 빠른 취소용).
pub struct CancelReader<R> {
    pub inner: R,
    pub cancel: Cancel,
}
impl<R: Read> Read for CancelReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.cancel.check()?;
        self.inner.read(buf)
    }
}
impl<R: io::Seek> io::Seek for CancelReader<R> {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// 진행 상황을 일정 간격으로만 알리는 도구.
pub struct Progress<'a> {
    pub report: &'a (dyn Fn(usize) + Sync),
    last: std::time::Instant,
}
impl<'a> Progress<'a> {
    pub fn new(report: &'a (dyn Fn(usize) + Sync)) -> Self {
        Self {
            report,
            last: std::time::Instant::now(),
        }
    }
    pub fn tick(&mut self, count: usize) {
        if self.last.elapsed() >= std::time::Duration::from_millis(250) {
            self.last = std::time::Instant::now();
            (self.report)(count)
        }
    }
}

/// `(경로, mtime, 크기, 항목 상한, 이름 해석 모드)`. 모드가 바뀌면 색인 이름이 달라지므로 키에 넣는다.
pub type Key = (PathBuf, Option<SystemTime>, u64, usize, NameEncoding);

/// `(경로, mtime, 크기)` 키로 최근 색인을 4개까지 보관한다.
#[derive(Default)]
pub struct IndexCache {
    items: Mutex<Vec<(Key, Arc<ArchiveIndex>)>>,
    builds: AtomicUsize,
}
impl IndexCache {
    pub const CAPACITY: usize = 4;
    pub fn new() -> Self {
        Self::default()
    }
    /// 지금까지 실제로 색인을 만든 횟수.
    pub fn builds(&self) -> usize {
        self.builds.load(Ordering::Relaxed)
    }
    pub fn get_or_build(
        &self,
        key: Key,
        build: impl FnOnce() -> io::Result<ArchiveIndex>,
    ) -> io::Result<Arc<ArchiveIndex>> {
        {
            let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(at) = items.iter().position(|(k, _)| *k == key) {
                let hit = items.remove(at);
                let index = hit.1.clone();
                items.insert(0, hit);
                return Ok(index);
            }
        }
        let index = Arc::new(build()?);
        self.builds.fetch_add(1, Ordering::Relaxed);
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.retain(|(k, _)| *k != key);
        items.insert(0, (key, index.clone()));
        items.truncate(Self::CAPACITY);
        Ok(index)
    }
}

pub fn invalid_archive() -> io::Error {
    io::Error::other(crate::i18n::pick(
        "압축 파일이 아니거나 손상되었습니다",
        "Invalid or damaged archive",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(p: &str) -> ArcEntry {
        ArcEntry::new(p.into(), Kind::File)
    }
    fn dir(p: &str) -> ArcEntry {
        ArcEntry::new(p.into(), Kind::Dir)
    }
    fn names(i: &ArchiveIndex, d: &str) -> Vec<String> {
        let mut v: Vec<_> = i
            .children(Path::new(d))
            .map(|e| e.path.to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
    #[test]
    fn implicit_directories_are_synthesized() {
        let mut b = Builder::new(100);
        b.add(file("a/b/c.txt"));
        let i = b.finish(Format::Tar);
        assert_eq!(names(&i, ""), ["a"]);
        assert_eq!(names(&i, "a"), ["a/b"]);
        assert_eq!(names(&i, "a/b"), ["a/b/c.txt"]);
        assert!(i.get(Path::new("a")).unwrap().implicit);
    }
    #[test]
    fn later_duplicate_wins() {
        let mut b = Builder::new(100);
        let mut x = file("f");
        x.size = 1;
        let mut y = file("f");
        y.size = 2;
        b.add(x);
        b.add(y);
        let i = b.finish(Format::Tar);
        assert_eq!(i.len(), 1);
        assert_eq!(i.get(Path::new("f")).unwrap().size, 2);
    }
    #[test]
    fn directory_beats_file() {
        crate::i18n::initialize(crate::i18n::Language::Korean);
        let mut b = Builder::new(100);
        b.add(dir("d"));
        b.add(file("d"));
        b.add(file("g"));
        b.add(file("g/x"));
        b.add(file("h/y"));
        b.add(file("h"));
        let i = b.finish(Format::Zip);
        for d in ["d", "g", "h"] {
            assert_eq!(i.get(Path::new(d)).unwrap().kind, Kind::Dir, "{d}");
        }
        assert_eq!(i.conflicts, 3);
        assert!(i.get(Path::new("g/x")).is_some());
        assert!(i.note().unwrap().contains("충돌"));
    }
    #[test]
    fn explicit_dir_replaces_implicit_metadata() {
        let mut b = Builder::new(100);
        b.add(file("d/x"));
        let mut d = dir("d");
        d.mode = Some(0o700);
        b.add(d);
        let i = b.finish(Format::Zip);
        let e = i.get(Path::new("d")).unwrap();
        assert!(!e.implicit);
        assert_eq!(e.mode, Some(0o700));
        assert_eq!(i.conflicts, 0);
    }
    #[test]
    fn limit_truncates_without_failing() {
        crate::i18n::initialize(crate::i18n::Language::Korean);
        let mut b = Builder::new(3);
        for n in 0..10 {
            b.add(file(&format!("f{n}")));
        }
        assert!(b.full());
        let i = b.finish(Format::Tar);
        assert_eq!(i.len(), 3);
        assert!(i.note().unwrap().contains("일부만 표시(상한 3)"));
    }
    #[test]
    fn cache_is_lru_of_four() {
        let c = IndexCache::new();
        let mk = |n: u64| {
            (
                PathBuf::from(format!("/p{n}")),
                None,
                n,
                10,
                NameEncoding::Auto,
            )
        };
        let build = || Ok(Builder::new(10).finish(Format::Tar));
        for n in 0..5 {
            c.get_or_build(mk(n), build).unwrap();
        }
        assert_eq!(c.builds(), 5);
        c.get_or_build(mk(4), build).unwrap();
        c.get_or_build(mk(1), build).unwrap();
        assert_eq!(c.builds(), 5);
        c.get_or_build(mk(0), build).unwrap();
        assert_eq!(c.builds(), 6);
    }
}
