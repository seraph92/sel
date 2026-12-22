//! 압축 파일(zip/jar/tar/tar.gz/tgz, 시스템 도구를 쓰는 tar.bz2·xz·zst/7z/rar)을 읽기 전용 VFS로 보여 준다.
pub mod cp949;
pub mod index;
pub mod name;
pub mod sevenz;
pub mod tar;
pub mod tools;
pub mod zip;
use crate::{
    config::ArchiveConfig,
    event::AppEvent,
    fs::entry::{Entry, EntryKind},
    text::sanitize_display,
    vfs::{self, Cancel, Caps, CreateOpts, ListOut, Vfs, VfsId, VfsKind, VfsRef, Writer},
};
use index::{ArcEntry, ArchiveIndex, ENCRYPTED, Format, IndexCache, Kind, UNSUPPORTED_METHOD};
use name::NameEncoding;
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    io::{self, Read},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicUsize, Ordering},
        mpsc::Sender,
    },
};
use tools::Tools;

/// 이름만 보고 판단한 압축 형식.
#[derive(Debug, PartialEq, Eq)]
pub enum Classified {
    Supported(Format),
    /// 알려져 있지만 지원하지 않는 형식(예: `.7z`)
    Unsupported(&'static str),
    Other,
}

const SUPPORTED: [(&str, Format); 14] = [
    (".zip", Format::Zip),
    (".jar", Format::Zip),
    (".tar.gz", Format::TarGz),
    (".tgz", Format::TarGz),
    (".tar.bz2", Format::TarBz2),
    (".tbz2", Format::TarBz2),
    (".tbz", Format::TarBz2),
    (".tar.xz", Format::TarXz),
    (".txz", Format::TarXz),
    (".tar.zst", Format::TarZst),
    (".tzst", Format::TarZst),
    (".7z", Format::SevenZip),
    (".rar", Format::SevenZip),
    (".tar", Format::Tar),
];
const UNSUPPORTED: [&str; 3] = [".bz2", ".xz", ".gz"];

/// 확장자(대소문자 무시)로 형식을 분류한다.
pub fn classify(path: &Path) -> Classified {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if let Some((_, f)) = SUPPORTED.iter().find(|(ext, _)| name.ends_with(ext)) {
        return Classified::Supported(*f);
    }
    match UNSUPPORTED.iter().find(|ext| name.ends_with(**ext)) {
        Some(ext) => Classified::Unsupported(ext),
        None => Classified::Other,
    }
}

/// 내용(매직 바이트)으로 형식을 판별한다.
pub fn sniff(head: &[u8]) -> Option<Format> {
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        Some(Format::Zip)
    } else if head.starts_with(&[0x1f, 0x8b]) {
        Some(Format::TarGz)
    } else if head.starts_with(b"BZh") {
        Some(Format::TarBz2)
    } else if head.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
        Some(Format::TarXz)
    } else if head.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Some(Format::TarZst)
    } else if head.starts_with(&[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c])
        || head.starts_with(b"Rar!\x1a\x07")
    {
        Some(Format::SevenZip)
    } else if head.len() >= 262 && &head[257..262] == b"ustar" {
        Some(Format::Tar)
    } else {
        None
    }
}

fn read_head(path: &Path) -> io::Result<Vec<u8>> {
    let mut head = vec![];
    fs::File::open(path)?.take(512).read_to_end(&mut head)?;
    Ok(head)
}

/// 항목 리더를 감싸 선언 크기와 체크섬을 검증한다. 선언보다 길거나 짧으면 오류다.
pub struct Verified<R> {
    inner: R,
    declared: u64,
    read: u64,
    crc: Option<(flate2::Crc, u32)>,
}
impl<R: Read> Verified<R> {
    pub fn new(inner: R, declared: u64, crc: Option<u32>) -> Self {
        Self {
            inner,
            declared,
            read: 0,
            crc: crc.map(|c| (flate2::Crc::new(), c)),
        }
    }
}
fn size_mismatch() -> io::Error {
    io::Error::other(crate::i18n::pick(
        "항목 크기가 선언과 다릅니다(손상 또는 악성 압축)",
        "Size mismatch (damaged or malicious archive)",
    ))
}
impl<R: Read> Read for Verified<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // 선언 크기 + 1바이트까지만 읽어 초과를 감지한다.
        let allowed = (self.declared + 1).saturating_sub(self.read);
        if allowed == 0 {
            return Err(size_mismatch());
        }
        let cap = buf
            .len()
            .min(usize::try_from(allowed).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..cap])?;
        if n == 0 {
            if self.read < self.declared {
                return Err(size_mismatch());
            }
            if let Some((crc, expect)) = &self.crc
                && crc.sum() != *expect
            {
                return Err(io::Error::other(crate::i18n::pick(
                    "체크섬이 맞지 않습니다(손상된 압축 파일)",
                    "Checksum mismatch (damaged archive)",
                )));
            }
            return Ok(0);
        }
        self.read += n as u64;
        if self.read > self.declared {
            return Err(size_mismatch());
        }
        if let Some((crc, _)) = &mut self.crc {
            crc.update(&buf[..n])
        }
        Ok(n)
    }
}

pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return crate::localized!(format, "{bytes} 바이트", "{bytes} bytes");
    }
    let mut n = bytes as f64;
    let mut unit = "";
    for u in UNITS {
        n /= 1024.;
        unit = u;
        if n < 1024. {
            break;
        }
    }
    format!("{n:.1} {unit}")
}

pub fn cache() -> &'static IndexCache {
    static CACHE: LazyLock<IndexCache> = LazyLock::new(IndexCache::new);
    &CACHE
}

pub struct ArchiveVfs {
    id: VfsId,
    source: PathBuf,
    index: Arc<ArchiveIndex>,
    cfg: ArchiveConfig,
    tools: Tools,
    streams: AtomicUsize,
}

/// 압축 파일을 연다. `by_ext`이면 확장자와 내용이 맞는지도 확인한다(Enter·cd).
/// 아니면 내용만으로 판별한다(`OpenAsArchive`).
/// 이름을 변환하지 않는(`utf8`) 기존 진입점. 설정을 따르는 앱 경로는 `open_with_encoding`을 쓴다.
pub fn open(
    path: &Path,
    by_ext: bool,
    cfg: ArchiveConfig,
    cancel: &Cancel,
    report: &(dyn Fn(usize) + Sync),
) -> io::Result<Arc<ArchiveVfs>> {
    open_with_encoding(path, by_ext, cfg, NameEncoding::Utf8, cancel, report)
}

/// `open`에 이름 해석 모드를 지정한다(설정 `[archive] name_encoding`).
pub fn open_with_encoding(
    path: &Path,
    by_ext: bool,
    cfg: ArchiveConfig,
    enc: NameEncoding,
    cancel: &Cancel,
    report: &(dyn Fn(usize) + Sync),
) -> io::Result<Arc<ArchiveVfs>> {
    open_in_with_encoding(cache(), path, by_ext, cfg, enc, cancel, report)
}

pub fn open_in(
    cache: &IndexCache,
    path: &Path,
    by_ext: bool,
    cfg: ArchiveConfig,
    cancel: &Cancel,
    report: &(dyn Fn(usize) + Sync),
) -> io::Result<Arc<ArchiveVfs>> {
    open_in_with_encoding(cache, path, by_ext, cfg, NameEncoding::Utf8, cancel, report)
}

pub fn open_in_with_encoding(
    cache: &IndexCache,
    path: &Path,
    by_ext: bool,
    cfg: ArchiveConfig,
    enc: NameEncoding,
    cancel: &Cancel,
    report: &(dyn Fn(usize) + Sync),
) -> io::Result<Arc<ArchiveVfs>> {
    open_in_with_tools(
        cache,
        path,
        by_ext,
        cfg,
        enc,
        tools::global(),
        cancel,
        report,
    )
}

/// `open_in_with_encoding`에 외부 도구 경로 표를 직접 지정한다(시험·설정 반영용).
#[allow(clippy::too_many_arguments)]
pub fn open_in_with_tools(
    cache: &IndexCache,
    path: &Path,
    by_ext: bool,
    cfg: ArchiveConfig,
    enc: NameEncoding,
    tools: Tools,
    cancel: &Cancel,
    report: &(dyn Fn(usize) + Sync),
) -> io::Result<Arc<ArchiveVfs>> {
    let path = path.canonicalize()?;
    let meta = fs::metadata(&path)?;
    if !meta.is_file() {
        return Err(index::invalid_archive());
    }
    let actual = sniff(&read_head(&path)?).ok_or_else(index::invalid_archive)?;
    if by_ext {
        match classify(&path) {
            Classified::Supported(expected) if expected == actual => {}
            Classified::Supported(_) => return Err(index::invalid_archive()),
            Classified::Unsupported(ext) => return Err(unsupported(ext)),
            Classified::Other => {}
        }
    }
    let modified = meta.modified().ok();
    let key = (path.clone(), modified, meta.len(), cfg.max_entries, enc);
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let id = VfsId(hasher.finish() | 1);
    let index = cache.get_or_build(key, || {
        let mut progress = index::Progress::new(report);
        match actual {
            Format::Zip => zip::build(&path, cancel, &mut progress, cfg.max_entries, enc),
            Format::SevenZip => {
                sevenz::build(&path, &tools, cancel, &mut progress, cfg.max_entries, enc)
            }
            f => tar::build_with(
                &path,
                &tar::Comp::of(f, &tools),
                cancel,
                &mut progress,
                cfg.max_entries,
                enc,
            ),
        }
    })?;
    Ok(Arc::new(ArchiveVfs {
        id,
        source: path,
        index,
        cfg,
        tools,
        streams: AtomicUsize::new(0),
    }))
}

pub fn unsupported(ext: &str) -> io::Error {
    io::Error::other(unsupported_message(ext))
}
pub fn unsupported_message(ext: &str) -> String {
    crate::localized!(
        format,
        "지원하지 않는 압축 형식입니다({ext})",
        "Unsupported archive format ({ext})"
    )
}

/// 백그라운드에서 압축을 열고 `Opened`로 결과를 돌려준다. 진행은 `OpenProgress`로 알린다.
pub fn spawn_open(
    tx: Sender<AppEvent>,
    panel: usize,
    path: PathBuf,
    generation: u64,
    by_ext: bool,
    cfg: ArchiveConfig,
    cancel: Cancel,
) {
    spawn_open_with_encoding(
        tx,
        panel,
        path,
        generation,
        by_ext,
        cfg,
        NameEncoding::Utf8,
        cancel,
    )
}

/// `spawn_open`에 이름 해석 모드를 지정한다(설정 `[archive] name_encoding`).
#[allow(clippy::too_many_arguments)]
pub fn spawn_open_with_encoding(
    tx: Sender<AppEvent>,
    panel: usize,
    path: PathBuf,
    generation: u64,
    by_ext: bool,
    cfg: ArchiveConfig,
    enc: NameEncoding,
    cancel: Cancel,
) {
    std::thread::spawn(move || {
        let progress = tx.clone();
        let report = move |count: usize| {
            let _ = progress.send(AppEvent::OpenProgress {
                panel,
                r#gen: generation,
                count,
            });
        };
        let result = open_with_encoding(&path, by_ext, cfg, enc, &cancel, &report)
            .map(|a| {
                let note = a.index.note();
                (a, note)
            })
            .map_err(|e| {
                if e.kind() == io::ErrorKind::Interrupted {
                    crate::i18n::pick("취소", "Cancel").to_string()
                } else {
                    crate::error::describe(&e)
                }
            });
        let (result, note) = match result {
            Ok((a, note)) => (Ok((VfsRef::new(a), PathBuf::from("/"))), note),
            Err(e) => (Err(e), None),
        };
        let _ = tx.send(AppEvent::Opened {
            panel,
            r#gen: generation,
            result,
            note,
        });
    });
}

impl ArchiveVfs {
    pub fn index(&self) -> &Arc<ArchiveIndex> {
        &self.index
    }
    pub fn source(&self) -> &Path {
        &self.source
    }
    /// 항목 스트림(압축 파일을 처음부터 여는 일)을 만든 횟수. 시험용 계수기다.
    pub fn stream_opens(&self) -> usize {
        self.streams.load(Ordering::Relaxed)
    }
    fn lookup(&self, path: &Path) -> io::Result<&ArcEntry> {
        self.index
            .get(&name::key_of(path))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
    fn readable(&self, e: &ArcEntry) -> io::Result<()> {
        match e.kind {
            Kind::Dir => return Err(io::Error::from(io::ErrorKind::IsADirectory)),
            Kind::Symlink | Kind::Skip => {
                return Err(io::Error::other(crate::i18n::pick(
                    "링크·특수 항목은 읽을 수 없습니다",
                    "Cannot read links or special files",
                )));
            }
            Kind::File => {}
        }
        if e.flags & ENCRYPTED != 0 {
            return Err(io::Error::other(crate::i18n::pick(
                "암호화된 항목은 지원하지 않습니다",
                "Encrypted entries are not supported",
            )));
        }
        if e.flags & UNSUPPORTED_METHOD != 0 {
            let method = e.zip.map_or(0, |z| z.method);
            return Err(io::Error::other(crate::localized!(
                format,
                "지원하지 않는 압축 방식(method {method})",
                "Unsupported compression method {method}"
            )));
        }
        if e.size > self.cfg.max_file_bytes {
            return Err(io::Error::other(crate::localized!(
                format,
                "파일 하나의 해제 상한({})을 넘습니다",
                "Exceeds per-file extraction limit ({})",
                human(self.cfg.max_file_bytes)
            )));
        }
        Ok(())
    }
    fn to_entry(&self, e: &ArcEntry) -> Entry {
        let name = e.path.file_name().unwrap_or_default().to_owned();
        let mut mode = e.mode.unwrap_or(0);
        if e.flags & (ENCRYPTED | UNSUPPORTED_METHOD) != 0 {
            mode |= Entry::UNREADABLE
        }
        Entry {
            display: sanitize_display(&name.to_string_lossy()),
            kind: match e.kind {
                Kind::File => EntryKind::File,
                Kind::Dir => EntryKind::Dir,
                Kind::Symlink => EntryKind::Symlink {
                    target_is_dir: false,
                    broken: false,
                },
                Kind::Skip => EntryKind::Other,
            },
            name,
            size: e.size,
            modified: e.mtime,
            is_exec: e.kind == Kind::File && mode & 0o111 != 0,
            mode,
            uid: Entry::UNKNOWN_ID,
            gid: Entry::UNKNOWN_ID,
            target: e
                .link
                .as_ref()
                .map(|l| sanitize_display(&String::from_utf8_lossy(l))),
        }
    }
    fn root_entry(&self) -> Entry {
        let mut e = vfs::synthetic_dotdot();
        e.name = "/".into();
        e.display = "/".into();
        e
    }
    fn open_stream(&self, e: &ArcEntry, cancel: &Cancel) -> io::Result<Box<dyn Read + Send>> {
        match self.index.format {
            Format::Zip => zip::open_entry(&self.source, e),
            Format::SevenZip => {
                self.streams.fetch_add(1, Ordering::Relaxed);
                sevenz::open_entry(&self.source, &self.tools, e, cancel)
            }
            f => {
                self.streams.fetch_add(1, Ordering::Relaxed);
                tar::open_entry(
                    &self.source,
                    &tar::Comp::of(f, &self.tools),
                    e.ordinal,
                    e.size,
                )
            }
        }
    }
}

fn read_only() -> io::Error {
    io::Error::other(vfs::msg::readonly(VfsKind::Archive))
}

impl Vfs for ArchiveVfs {
    fn id(&self) -> VfsId {
        self.id
    }
    fn kind(&self) -> VfsKind {
        VfsKind::Archive
    }
    fn caps(&self) -> Caps {
        Caps::default()
    }
    fn label(&self, path: &Path) -> String {
        let name = self
            .source
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        format!("{name}:/{}", name::key_of(path).display())
    }
    fn list(&self, dir: &Path, cancel: &Cancel) -> io::Result<ListOut> {
        cancel.check()?;
        let key = name::key_of(dir);
        if !key.as_os_str().is_empty() {
            match self.index.get(&key) {
                Some(e) if e.kind == Kind::Dir => {}
                Some(_) => return Err(io::Error::from(io::ErrorKind::NotADirectory)),
                None => return Err(io::Error::from(io::ErrorKind::NotFound)),
            }
        }
        let entries = self
            .index
            .children(&key)
            .filter(|e| e.kind != Kind::Skip || !e.path.as_os_str().is_empty())
            .map(|e| self.to_entry(e))
            .collect();
        Ok(ListOut {
            entries,
            note: self.index.note(),
        })
    }
    fn stat(&self, path: &Path) -> io::Result<Entry> {
        if name::key_of(path).as_os_str().is_empty() {
            return Ok(self.root_entry());
        }
        Ok(self.to_entry(self.lookup(path)?))
    }
    fn stat_follow(&self, path: &Path) -> io::Result<Entry> {
        self.stat(path)
    }
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        let key = name::key_of(path);
        if !key.as_os_str().is_empty() && self.index.get(&key).is_none() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        Ok(Path::new("/").join(key))
    }
    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        let e = self.lookup(path)?;
        self.readable(e)?;
        self.open_stream(e, &Cancel::new())
    }
    fn check_readable(&self, path: &Path) -> io::Result<()> {
        self.readable(self.lookup(path)?)
    }
    fn read_batch(
        &self,
        items: &[PathBuf],
        cancel: &Cancel,
        f: &mut dyn FnMut(usize, &mut dyn Read) -> io::Result<()>,
    ) -> io::Result<()> {
        if matches!(self.index.format, Format::Zip | Format::SevenZip) {
            // 임의 접근이 되는 형식은 항목마다 연다(7z는 항목마다 자식 프로세스).
            for (i, path) in items.iter().enumerate() {
                cancel.check()?;
                let e = self.lookup(path)?;
                self.readable(e)?;
                let mut reader = self.open_stream(e, cancel)?;
                f(i, &mut reader)?;
            }
            return Ok(());
        }
        // tar 계열은 압축을 한 번만 처음부터 훑는다.
        let mut want = HashMap::new();
        for (i, path) in items.iter().enumerate() {
            let e = self.lookup(path)?;
            self.readable(e)?;
            want.insert(e.ordinal, i);
        }
        if want.is_empty() {
            return Ok(());
        }
        self.streams.fetch_add(1, Ordering::Relaxed);
        tar::scan(
            &self.source,
            &tar::Comp::of(self.index.format, &self.tools),
            cancel,
            &want,
            f,
        )
    }
    fn create(&self, _path: &Path, _opts: CreateOpts) -> io::Result<Box<dyn Writer>> {
        Err(read_only())
    }
    fn mkdir(&self, _path: &Path, _mode: u32) -> io::Result<()> {
        Err(read_only())
    }
    fn remove_file(&self, _path: &Path) -> io::Result<()> {
        Err(read_only())
    }
    fn remove_dir(&self, _path: &Path) -> io::Result<()> {
        Err(read_only())
    }
    fn rename(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        Err(read_only())
    }
    fn readlink(&self, path: &Path) -> io::Result<PathBuf> {
        match &self.lookup(path)?.link {
            Some(l) => Ok(PathBuf::from(std::ffi::OsString::from_vec(l.clone()))),
            None => Err(io::Error::other(crate::i18n::pick(
                "링크 대상을 알 수 없습니다",
                "Unknown link target",
            ))),
        }
    }
    fn limits(&self) -> Option<ArchiveConfig> {
        Some(self.cfg)
    }
    fn note(&self) -> Option<String> {
        self.index.note()
    }
    fn exit_to(&self) -> Option<PathBuf> {
        Some(self.source.clone())
    }
}
