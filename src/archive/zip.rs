//! zip 색인과 항목 읽기. 목록은 `zip` 크레이트의 중앙 디렉터리 해석을 쓰고,
//! 내용은 중앙 디렉터리가 알려 준 위치에서 직접 읽어(저장/deflate) 항목별 독립 리더를 만든다.
use super::{
    Verified,
    index::{
        ArcEntry, ArchiveIndex, Builder, CancelReader, ENCRYPTED, Format, Kind, Progress,
        UNSUPPORTED_METHOD, ZipInfo, invalid_archive,
    },
    name::{NameEncoding, Unsafe, decode_entry_name, normalize_name},
};
use crate::vfs::Cancel;
use chrono::TimeZone;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    time::SystemTime,
};

const STORED: u16 = 0;
const DEFLATED: u16 = 8;

fn dos_time(d: zip::DateTime) -> Option<SystemTime> {
    let naive = chrono::NaiveDate::from_ymd_opt(
        i32::from(d.year()),
        u32::from(d.month()),
        u32::from(d.day()),
    )?
    .and_hms_opt(
        u32::from(d.hour()),
        u32::from(d.minute()),
        u32::from(d.second()),
    )?;
    chrono::Local
        .from_local_datetime(&naive)
        .earliest()
        .map(SystemTime::from)
}

fn zip_error(e: zip::result::ZipError) -> io::Error {
    match e {
        zip::result::ZipError::Io(e) if e.kind() == io::ErrorKind::Interrupted => e,
        _ => invalid_archive(),
    }
}

pub fn build(
    path: &Path,
    cancel: &Cancel,
    progress: &mut Progress,
    max_entries: usize,
    enc: NameEncoding,
) -> io::Result<ArchiveIndex> {
    let file = CancelReader {
        inner: File::open(path)?,
        cancel: cancel.clone(),
    };
    let archive = zip::ZipArchive::new(file).map_err(zip_error)?;
    let mut b = Builder::new(max_entries);
    for i in 0..archive.len() {
        cancel.check()?;
        if b.full() {
            break;
        }
        progress.tick(b.count());
        let z = archive.by_index_data(i).map_err(zip_error)?;
        // 이름 해석(CP949 복원)이 먼저, 안전 규칙은 변환된 이름에 적용한다.
        let (name, converted) = decode_entry_name(z.name_raw(), false, enc);
        let rel = match normalize_name(&name, true) {
            Ok(p) if p.as_os_str().is_empty() => continue,
            Ok(p) => {
                b.converted += u32::from(converted);
                p
            }
            Err(Unsafe::Nul | Unsafe::Absolute | Unsafe::ParentDir | Unsafe::InvalidComponent) => {
                b.hidden += 1;
                continue;
            }
        };
        let kind = if z.is_dir() {
            Kind::Dir
        } else if z.is_symlink() {
            Kind::Symlink
        } else {
            Kind::File
        };
        let mut e = ArcEntry::new(rel, kind);
        e.size = if kind == Kind::Dir { 0 } else { z.size() };
        e.mtime = z.last_modified().and_then(dos_time);
        e.mode = z.unix_mode().map(|m| m & 0o7777);
        e.ordinal = i as u32;
        // 알 수 없는 방식의 번호를 안내에 쓰려면 숫자가 필요하다.
        #[allow(deprecated)]
        let method = z.compression().to_u16();
        e.zip = Some(ZipInfo {
            header_start: z.header_start(),
            compressed: z.compressed_size(),
            method,
            crc: z.crc32(),
        });
        if z.encrypted() {
            e.flags |= ENCRYPTED
        }
        if method != STORED && method != DEFLATED {
            e.flags |= UNSUPPORTED_METHOD
        }
        if kind == Kind::Symlink && e.flags == 0 && e.size <= 4096 {
            e.link = read_all(path, &e, 4096).ok();
        }
        b.add(e);
    }
    Ok(b.finish(Format::Zip))
}

fn read_all(path: &Path, e: &ArcEntry, cap: u64) -> io::Result<Vec<u8>> {
    let mut out = vec![];
    open_entry(path, e)?.take(cap).read_to_end(&mut out)?;
    Ok(out)
}

/// 항목 하나의 내용을 읽는 독립 리더(파일 핸들을 새로 연다).
pub fn open_entry(path: &Path, e: &ArcEntry) -> io::Result<Box<dyn Read + Send>> {
    let info = e.zip.ok_or_else(invalid_archive)?;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(info.header_start))?;
    let mut header = [0u8; 30];
    file.read_exact(&mut header)
        .map_err(|_| invalid_archive())?;
    if header[..4] != *b"PK\x03\x04" {
        return Err(invalid_archive());
    }
    let name = u64::from(u16::from_le_bytes([header[26], header[27]]));
    let extra = u64::from(u16::from_le_bytes([header[28], header[29]]));
    let start = info
        .header_start
        .checked_add(30 + name + extra)
        .ok_or_else(invalid_archive)?;
    file.seek(SeekFrom::Start(start))?;
    let raw = file.take(info.compressed);
    let inner: Box<dyn Read + Send> = match info.method {
        STORED => Box::new(raw),
        DEFLATED => Box::new(flate2::read::DeflateDecoder::new(raw)),
        n => {
            return Err(io::Error::other(crate::localized!(
                format,
                "지원하지 않는 압축 방식(method {n})",
                "Unsupported compression method {n}"
            )));
        }
    };
    Ok(Box::new(Verified::new(inner, e.size, Some(info.crc))))
}
