//! tar / tar.gz 색인과 순차 읽기.
use super::{
    Verified,
    index::{
        ArcEntry, ArchiveIndex, Builder, CancelReader, Format, Kind, Progress, invalid_archive,
    },
    name::{NameEncoding, Unsafe, decode_entry_name, normalize_name},
    tools::{self, Tool, ToolReader, Tools},
};
use crate::vfs::Cancel;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader, Read},
    path::Path,
    sync::mpsc,
    time::{Duration, SystemTime},
};

type Source = Box<dyn Read + Send>;

/// tar 바이트열을 얻는 방법.
#[derive(Clone, Debug)]
pub enum Comp {
    /// 압축 없는 tar
    Plain,
    /// 내장 gzip 디코더
    Gz,
    /// 시스템 도구(`<도구> -dc`)의 표준 출력
    Tool(Tool, Tools),
}

impl Comp {
    /// 형식에 맞는 방법. `tools`는 도구 계열에서만 쓴다.
    pub fn of(format: Format, tools: &Tools) -> Self {
        match format {
            Format::TarGz => Comp::Gz,
            Format::TarBz2 => Comp::Tool(Tool::Bzip2, tools.clone()),
            Format::TarXz => Comp::Tool(Tool::Xz, tools.clone()),
            Format::TarZst => Comp::Tool(Tool::Zstd, tools.clone()),
            _ => Comp::Plain,
        }
    }
    fn format(&self) -> Format {
        match self {
            Comp::Plain => Format::Tar,
            Comp::Gz => Format::TarGz,
            Comp::Tool(Tool::Bzip2, _) => Format::TarBz2,
            Comp::Tool(Tool::Xz, _) => Format::TarXz,
            Comp::Tool(..) => Format::TarZst,
        }
    }
}

/// 압축 파일을 처음부터 여는 스트림. 읽을 때마다 취소를 확인한다.
fn source(path: &Path, comp: &Comp, cancel: &Cancel) -> io::Result<Source> {
    if let Comp::Tool(tool, t) = comp {
        let program = t.resolve(*tool)?;
        // 경로는 `--` 뒤에 개별 인자로 넘겨 `-`로 시작해도 옵션으로 해석되지 않는다.
        let args = [
            tools::arg("-dc"),
            tools::arg("--"),
            tools::arg(path.as_os_str()),
        ];
        let reader = ToolReader::spawn(*tool, &program, &args, cancel, false)?;
        return Ok(Box::new(BufReader::with_capacity(64 * 1024, reader)));
    }
    let raw = CancelReader {
        inner: File::open(path)?,
        cancel: cancel.clone(),
    };
    Ok(if matches!(comp, Comp::Gz) {
        Box::new(flate2::read::MultiGzDecoder::new(raw))
    } else {
        Box::new(BufReader::with_capacity(64 * 1024, raw))
    })
}

fn tar_error(e: io::Error) -> io::Error {
    if tools::is_tool_failure(&e)
        || matches!(
            e.kind(),
            io::ErrorKind::Interrupted | io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
        )
    {
        e
    } else {
        invalid_archive()
    }
}

fn kind_of(t: tar::EntryType) -> Kind {
    if t.is_dir() {
        Kind::Dir
    } else if t.is_symlink() {
        Kind::Symlink
    } else if t.is_file() {
        Kind::File
    } else {
        Kind::Skip
    }
}

enum Item {
    /// PAX 전역 헤더 같은 메타 항목(항목으로 세지 않는다)
    Meta,
    /// 안전하지 않은 이름
    Hidden,
    /// 항목과 CP949로 변환했는지 여부
    Entry(ArcEntry, bool),
}

fn is_meta(t: tar::EntryType) -> bool {
    t.is_pax_global_extensions() || t.is_pax_local_extensions() || t.is_gnu_longname()
}

fn item_of<R: Read>(entry: &mut tar::Entry<R>, ordinal: u32, enc: NameEncoding) -> Item {
    let t = entry.header().entry_type();
    if is_meta(t) {
        return Item::Meta;
    }
    let raw = entry.path_bytes().into_owned();
    // PAX path가 UTF-8이면 raw가 UTF-8이므로 변환되지 않는다.
    let (name, converted) = decode_entry_name(&raw, false, enc);
    let rel = match normalize_name(&name, false) {
        Ok(p) => p,
        Err(Unsafe::Nul | Unsafe::Absolute | Unsafe::ParentDir | Unsafe::InvalidComponent) => {
            return Item::Hidden;
        }
    };
    let kind = kind_of(t);
    let mut e = ArcEntry::new(rel, kind);
    e.ordinal = ordinal;
    e.size = if kind == Kind::File { entry.size() } else { 0 };
    e.mode = entry.header().mode().ok().map(|m| m & 0o7777);
    e.mtime = entry
        .header()
        .mtime()
        .ok()
        .map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s));
    if kind == Kind::Symlink {
        e.link = entry.link_name_bytes().map(|l| l.into_owned());
    }
    Item::Entry(e, converted)
}

pub fn build(
    path: &Path,
    gz: bool,
    cancel: &Cancel,
    progress: &mut Progress,
    max_entries: usize,
    enc: NameEncoding,
) -> io::Result<ArchiveIndex> {
    let comp = if gz { Comp::Gz } else { Comp::Plain };
    build_with(path, &comp, cancel, progress, max_entries, enc)
}

pub fn build_with(
    path: &Path,
    comp: &Comp,
    cancel: &Cancel,
    progress: &mut Progress,
    max_entries: usize,
    enc: NameEncoding,
) -> io::Result<ArchiveIndex> {
    let mut b = Builder::new(max_entries);
    let mut ordinal = 0u32;
    let add = |b: &mut Builder, item: Item, ordinal: &mut u32| {
        match item {
            Item::Meta => return,
            Item::Hidden => b.hidden += 1,
            Item::Entry(e, converted) => {
                b.converted += u32::from(converted);
                b.add(e)
            }
        }
        *ordinal += 1;
    };
    if !matches!(comp, Comp::Plain) {
        let mut archive = tar::Archive::new(source(path, comp, cancel)?);
        for entry in archive.entries().map_err(tar_error)? {
            cancel.check()?;
            let mut entry = entry.map_err(tar_error)?;
            let item = item_of(&mut entry, ordinal, enc);
            add(&mut b, item, &mut ordinal);
            progress.tick(b.count());
            if b.full() {
                break;
            }
        }
    } else {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut archive = tar::Archive::new(CancelReader {
            inner: file,
            cancel: cancel.clone(),
        });
        for entry in archive.entries_with_seek().map_err(tar_error)? {
            cancel.check()?;
            let mut entry = entry.map_err(tar_error)?;
            // 탐색으로 건너뛰므로 끝이 잘린 파일은 여기서 걸러야 한다.
            let end = entry
                .raw_file_position()
                .checked_add(entry.size())
                .ok_or_else(invalid_archive)?;
            if end > len {
                return Err(invalid_archive());
            }
            let item = item_of(&mut entry, ordinal, enc);
            add(&mut b, item, &mut ordinal);
            progress.tick(b.count());
            if b.full() {
                break;
            }
        }
    }
    Ok(b.finish(comp.format()))
}

/// 순차 스캔으로 `want`(순서 번호 → 호출자 인덱스)에 있는 항목마다 `f`를 부른다.
/// 모두 처리하면 조기 종료한다. 호출은 압축 안의 순서대로 일어난다.
pub fn scan(
    path: &Path,
    comp: &Comp,
    cancel: &Cancel,
    want: &HashMap<u32, usize>,
    f: &mut dyn FnMut(usize, &mut dyn Read) -> io::Result<()>,
) -> io::Result<()> {
    let mut archive = tar::Archive::new(source(path, comp, cancel)?);
    let mut left = want.len();
    let mut ordinal = 0u32;
    for entry in archive.entries().map_err(tar_error)? {
        if left == 0 {
            return Ok(());
        }
        cancel.check()?;
        let mut entry = entry.map_err(tar_error)?;
        if is_meta(entry.header().entry_type()) {
            continue;
        }
        let o = ordinal;
        ordinal += 1;
        if let Some(&i) = want.get(&o) {
            left -= 1;
            let size = entry.size();
            let mut reader = Verified::new(&mut entry, size, None);
            f(i, &mut reader)?;
        }
    }
    if left > 0 {
        return Err(io::Error::other(crate::i18n::pick(
            "압축 안에서 항목을 찾을 수 없습니다",
            "Entry not found in archive",
        )));
    }
    Ok(())
}

/// 항목 하나를 읽는 독립 리더. tar 항목은 압축 스트림을 빌려 쓰므로
/// 별도 스레드가 스캔하고 조각을 채널로 넘긴다. 리더를 버리면 스레드가 멈춘다.
pub fn open_entry(
    path: &Path,
    comp: &Comp,
    ordinal: u32,
    size: u64,
) -> io::Result<Box<dyn Read + Send>> {
    let cancel = Cancel::new();
    let (tx, rx) = mpsc::sync_channel::<io::Result<Vec<u8>>>(4);
    let path = path.to_owned();
    let comp = comp.clone();
    let stop = cancel.clone();
    let mut want = HashMap::new();
    want.insert(ordinal, 0usize);
    std::thread::spawn(move || {
        let result = scan(&path, &comp, &stop, &want, &mut |_, r| {
            loop {
                let mut buf = vec![0u8; 64 * 1024];
                let n = r.read(&mut buf)?;
                if n == 0 {
                    return Ok(());
                }
                buf.truncate(n);
                if tx.send(Ok(buf)).is_err() {
                    return Err(io::Error::from(io::ErrorKind::Interrupted));
                }
            }
        });
        if let Err(e) = result
            && e.kind() != io::ErrorKind::Interrupted
        {
            let _ = tx.send(Err(e));
        }
    });
    let _ = size;
    Ok(Box::new(ChannelReader {
        rx,
        buf: vec![],
        at: 0,
        cancel,
    }))
}

struct ChannelReader {
    rx: mpsc::Receiver<io::Result<Vec<u8>>>,
    buf: Vec<u8>,
    at: usize,
    cancel: Cancel,
}
impl Read for ChannelReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.at >= self.buf.len() {
            match self.rx.recv() {
                Ok(Ok(chunk)) => {
                    self.buf = chunk;
                    self.at = 0
                }
                Ok(Err(e)) => return Err(e),
                // 보내는 쪽이 정상적으로 끝났다.
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
impl Drop for ChannelReader {
    fn drop(&mut self) {
        self.cancel.cancel()
    }
}
