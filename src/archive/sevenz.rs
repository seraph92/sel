//! 7z / rar: 시스템 `7z` 명령의 출력으로 색인하고 항목별로 읽는다.
//!
//! 색인은 `7z l -slt -ba`의 "속성 = 값" 목록을 파싱한다. 이름 줄에 개행이 들어 있어
//! 목록 형식을 속이는 항목은 믿지 않고 숨긴다(`Builder::hidden`).
use super::{
    Verified,
    index::{ArcEntry, ArchiveIndex, Builder, ENCRYPTED, Format, Kind, Progress, invalid_archive},
    name::{NameEncoding, Unsafe, decode_entry_name, normalize_name},
    tools::{self, Tool, ToolReader, Tools},
};
use crate::vfs::Cancel;
use std::{
    io::{self, BufRead, BufReader, Read},
    path::Path,
    time::{Duration, SystemTime},
};

/// 한 항목의 속성 묶음.
#[derive(Default)]
struct Record {
    props: Vec<(String, Vec<u8>)>,
    /// 목록 형식이 깨졌다는 표시(이어지는 줄, 중복 속성 등)
    anomaly: bool,
}

impl Record {
    fn get(&self, key: &str) -> Option<&[u8]> {
        self.props
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_slice())
    }
    fn text(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(|v| std::str::from_utf8(v).ok())
    }
}

/// `키 = 값` 줄을 나눈다. 키는 영문자·공백만 허용한다.
fn parse_prop(line: &[u8]) -> Option<(String, Vec<u8>)> {
    let at = line.windows(2).position(|w| w == b" =")?;
    let key = &line[..at];
    if key.is_empty()
        || !key[0].is_ascii_alphabetic()
        || !key.iter().all(|b| b.is_ascii_alphabetic() || *b == b' ')
    {
        return None;
    }
    let rest = &line[at + 2..];
    let value = match rest.first() {
        None => &[][..],
        Some(b' ') => &rest[1..],
        Some(_) => return None,
    };
    Some((String::from_utf8_lossy(key).into_owned(), value.to_vec()))
}

/// `drwxr-xr-x` 같은 유닉스 모드 문자열이면 (종류 문자, 권한 비트).
fn unix_mode(attr: &str) -> Option<(char, u32)> {
    let tok = attr
        .split_whitespace()
        .find(|t| t.len() == 10 && "-dlcbps".contains(&t[..1]))?;
    let b = tok.as_bytes();
    if !b[1..].iter().all(|c| b"rwxsStT-".contains(c)) {
        return None;
    }
    let mut mode = 0u32;
    for (i, c) in b[1..].iter().enumerate() {
        if matches!(c, b'r' | b'w' | b'x' | b's' | b't') {
            let bit = [
                0o400, 0o200, 0o100, 0o040, 0o020, 0o010, 0o004, 0o002, 0o001,
            ][i];
            // 's'/'t'는 실행 비트가 있는 경우만 x로 센다(setuid 등은 어차피 제거된다).
            if !matches!(c, b's' | b't') || i % 3 == 2 {
                mode |= bit;
            }
        }
    }
    Some((b[0] as char, mode))
}

fn parse_time(s: &str) -> Option<SystemTime> {
    let head = s.get(..19)?;
    let t = chrono::NaiveDateTime::parse_from_str(head, "%Y-%m-%d %H:%M:%S").ok()?;
    let secs = u64::try_from(t.and_utc().timestamp()).ok()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

enum Item {
    Hidden,
    Entry(ArcEntry, bool),
}

fn item_of(rec: &Record, ordinal: u32, enc: NameEncoding) -> Item {
    let Some(raw) = rec.get("Path") else {
        return Item::Hidden;
    };
    // 개행이 든 이름은 목록 형식을 속일 수 있어 안전하지 않은 항목으로 본다.
    if raw.contains(&b'\n') || raw.contains(&b'\r') {
        return Item::Hidden;
    }
    let (name, converted) = decode_entry_name(raw, false, enc);
    let rel = match normalize_name(&name, false) {
        Ok(p) => p,
        Err(Unsafe::Nul | Unsafe::Absolute | Unsafe::ParentDir | Unsafe::InvalidComponent) => {
            return Item::Hidden;
        }
    };
    let attr = rec.text("Attributes").unwrap_or("");
    let unix = unix_mode(attr);
    let dir = rec.get("Folder") == Some(b"+")
        || attr
            .split_whitespace()
            .next()
            .is_some_and(|t| t.contains('D'))
        || unix.is_some_and(|(c, _)| c == 'd');
    let link_key = rec
        .get("Symbolic Link")
        .or_else(|| rec.get("Link"))
        .is_some_and(|v| !v.is_empty());
    let kind = if dir {
        Kind::Dir
    } else if unix.is_some_and(|(c, _)| c == 'l') || link_key {
        Kind::Symlink
    } else if unix.is_some_and(|(c, _)| matches!(c, 'c' | 'b' | 'p' | 's'))
        || rec.get("Hard Link").is_some_and(|v| !v.is_empty())
    {
        Kind::Skip
    } else {
        Kind::File
    };
    let size = if kind == Kind::File {
        match rec.text("Size").and_then(|s| s.trim().parse::<u64>().ok()) {
            Some(n) => n,
            None => return Item::Hidden,
        }
    } else {
        0
    };
    let mut e = ArcEntry::new(rel, kind);
    e.ordinal = ordinal;
    e.size = size;
    e.mode = unix.map(|(_, m)| m);
    e.mtime = rec.text("Modified").and_then(parse_time);
    e.raw = Some(raw.to_vec());
    if kind == Kind::File && rec.get("Encrypted") == Some(b"+") {
        e.flags |= ENCRYPTED;
    }
    Item::Entry(e, converted)
}

/// `7z l -slt -ba` 출력을 색인으로 만든다. 시험이 고정 문자열로 직접 부른다.
pub fn parse<R: BufRead>(
    mut input: R,
    cancel: &Cancel,
    progress: &mut Progress,
    max_entries: usize,
    enc: NameEncoding,
) -> io::Result<ArchiveIndex> {
    let mut b = Builder::new(max_entries);
    let mut rec = Record::default();
    let mut ordinal = 0u32;
    // 앞 항목이 속임수였으면 그 뒤 항목도 믿지 않는다(이름 속의 가짜 줄이 번질 수 있다).
    let mut spill = false;
    let mut line = Vec::new();
    let mut finish = |b: &mut Builder, rec: &mut Record, spill: &mut bool| {
        let r = std::mem::take(rec);
        if r.props.is_empty() && !r.anomaly {
            return;
        }
        let mut seen = std::collections::HashSet::new();
        let dup = !r.props.iter().all(|(k, _)| seen.insert(k.as_str()));
        let incomplete = r.get("Path").is_none() || r.get("Attributes").is_none();
        let bad = r.anomaly || dup || incomplete;
        if bad || *spill {
            b.hidden += 1;
            *spill = bad;
            return;
        }
        match item_of(&r, ordinal, enc) {
            Item::Hidden => b.hidden += 1,
            Item::Entry(e, converted) => {
                b.converted += u32::from(converted);
                b.add(e);
                progress.tick(b.count());
            }
        }
        ordinal += 1;
    };
    loop {
        cancel.check()?;
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        if line.is_empty() {
            finish(&mut b, &mut rec, &mut spill);
            if b.full() {
                return Ok(b.finish(Format::SevenZip));
            }
            continue;
        }
        if line.starts_with(b"Enter password") {
            // 목록(헤더)까지 암호화된 압축은 암호 없이 목록을 볼 수 없다.
            return Err(io::Error::other(crate::i18n::pick(
                "암호로 보호된 목록을 가진 압축은 지원하지 않습니다",
                "Password-protected archive listings are unsupported",
            )));
        }
        match parse_prop(&line) {
            Some(p) => rec.props.push(p),
            None => {
                // 값에 개행이 들어 있어 이어지는 줄이다.
                rec.anomaly = true;
                if let Some((_, v)) = rec.props.last_mut() {
                    v.push(b'\n');
                    v.extend_from_slice(&line);
                }
            }
        }
    }
    finish(&mut b, &mut rec, &mut spill);
    Ok(b.finish(Format::SevenZip))
}

fn list_args(path: &Path) -> Vec<std::ffi::OsString> {
    ["l", "-slt", "-ba", "-bd", "-sccUTF-8", "--"]
        .into_iter()
        .map(tools::arg)
        .chain([tools::arg(path.as_os_str())])
        .collect()
}

pub fn build(
    path: &Path,
    tools: &Tools,
    cancel: &Cancel,
    progress: &mut Progress,
    max_entries: usize,
    enc: NameEncoding,
) -> io::Result<ArchiveIndex> {
    let program = tools.resolve(Tool::SevenZip)?;
    let reader = ToolReader::spawn(Tool::SevenZip, &program, &list_args(path), cancel, true)?;
    let index = parse(
        BufReader::with_capacity(64 * 1024, reader),
        cancel,
        progress,
        max_entries,
        enc,
    )
    .map_err(|e| {
        if tools::is_tool_failure(&e)
            || e.kind() == io::ErrorKind::Interrupted
            || e.to_string().contains("암호로 보호된")
            || e.to_string().contains("Password-protected")
        {
            e
        } else {
            invalid_archive()
        }
    })?;
    // 목록이 비면(열 수 없는 파일) 형식 오류로 본다.
    if index.is_empty() && index.hidden == 0 {
        return Err(invalid_archive());
    }
    Ok(index)
}

/// 항목 하나의 내용을 읽는다. 읽다가 버리면 자식을 죽이고 거둔다.
pub fn open_entry(
    path: &Path,
    tools: &Tools,
    e: &ArcEntry,
    cancel: &Cancel,
) -> io::Result<Box<dyn Read + Send>> {
    let raw = e.raw.as_ref().ok_or_else(invalid_archive)?;
    let program = tools.resolve(Tool::SevenZip)?;
    // `-spd`로 이름의 `*`·`?`를 와일드카드로 해석하지 않게 하고, `--` 뒤에 개별 인자로 넘긴다.
    let mut args: Vec<std::ffi::OsString> = ["e", "-so", "-y", "-bd", "-spd", "-sccUTF-8", "--"]
        .into_iter()
        .map(tools::arg)
        .collect();
    args.push(tools::arg(path.as_os_str()));
    args.push(tools::arg(crate::fs::platform::os_str(raw)?));
    let reader = ToolReader::spawn(Tool::SevenZip, &program, &args, cancel, false)?;
    Ok(Box::new(Verified::new(reader, e.size, None)))
}
