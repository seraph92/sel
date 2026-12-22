//! SFTP v3(draft-ietf-secsh-filexfer-02) 패킷 인코딩·디코딩. 모든 파싱은 방어적이며 패닉하지 않는다.
use crate::text::sanitize_display;
use std::io::{self, Read};

/// 패킷 길이 상한(길이 필드 제외).
pub const MAX_PACKET: usize = 4 << 20;
/// 서버가 준 파일 이름 상한(바이트).
pub const MAX_NAME: usize = 1024;
/// 핸들 상한(표준은 256바이트).
pub const MAX_HANDLE: usize = 256;

pub mod ty {
    pub const INIT: u8 = 1;
    pub const VERSION: u8 = 2;
    pub const OPEN: u8 = 3;
    pub const CLOSE: u8 = 4;
    pub const READ: u8 = 5;
    pub const WRITE: u8 = 6;
    pub const SETSTAT: u8 = 9;
    pub const LSTAT: u8 = 7;
    pub const FSTAT: u8 = 8;
    pub const OPENDIR: u8 = 11;
    pub const READDIR: u8 = 12;
    pub const REMOVE: u8 = 13;
    pub const MKDIR: u8 = 14;
    pub const RMDIR: u8 = 15;
    pub const REALPATH: u8 = 16;
    pub const STAT: u8 = 17;
    pub const RENAME: u8 = 18;
    pub const READLINK: u8 = 19;
    pub const EXTENDED: u8 = 200;
    pub const STATUS: u8 = 101;
    pub const HANDLE: u8 = 102;
    pub const DATA: u8 = 103;
    pub const NAME: u8 = 104;
    pub const ATTRS: u8 = 105;
}
pub const FXF_READ: u32 = 1;
pub const FXF_WRITE: u32 = 2;
pub const FXF_CREAT: u32 = 8;
pub const FXF_TRUNC: u32 = 0x10;
pub const ATTR_SIZE: u32 = 1;
pub const ATTR_UIDGID: u32 = 2;
pub const ATTR_PERMISSIONS: u32 = 4;
pub const ATTR_ACMODTIME: u32 = 8;
pub const ATTR_EXTENDED: u32 = 0x8000_0000;

pub mod status {
    pub const OK: u32 = 0;
    pub const EOF: u32 = 1;
    pub const NO_SUCH_FILE: u32 = 2;
    pub const PERMISSION_DENIED: u32 = 3;
    pub const FAILURE: u32 = 4;
    pub const BAD_MESSAGE: u32 = 5;
    pub const NO_CONNECTION: u32 = 6;
    pub const CONNECTION_LOST: u32 = 7;
    pub const OP_UNSUPPORTED: u32 = 8;
}

fn bad(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

/// 길이 접두 패킷을 만든다. `finish`가 길이 필드를 채운다.
pub struct Packet(Vec<u8>);
impl Packet {
    pub fn new(ty: u8) -> Self {
        Self(vec![0, 0, 0, 0, ty])
    }
    pub fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    pub fn string(&mut self, s: &[u8]) -> &mut Self {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s);
        self
    }
    pub fn finish(mut self) -> Vec<u8> {
        let len = (self.0.len() - 4) as u32;
        self.0[..4].copy_from_slice(&len.to_be_bytes());
        self.0
    }
}

/// 경계를 검사하는 읽기 커서.
pub struct Cursor<'a> {
    buf: &'a [u8],
}
impl<'a> Cursor<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf }
    }
    pub fn remaining(&self) -> usize {
        self.buf.len()
    }
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.buf.len() {
            return Err(bad(crate::i18n::pick(
                "패킷이 잘렸습니다",
                "Truncated packet",
            )));
        }
        let (head, tail) = self.buf.split_at(n);
        self.buf = tail;
        Ok(head)
    }
    pub fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    /// 길이는 남은 바이트 이내여야 한다.
    pub fn string(&mut self) -> io::Result<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
}

/// 패킷 하나를 읽는다: `(타입, 본문)`. 길이 0 또는 상한 초과는 오류다.
pub fn read_packet(r: &mut dyn Read) -> io::Result<(u8, Vec<u8>)> {
    let mut len = [0; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len == 0 || len > MAX_PACKET {
        return Err(bad(crate::i18n::pick(
            "SFTP 패킷 길이가 올바르지 않습니다",
            "Invalid SFTP packet length",
        )));
    }
    let mut ty = [0; 1];
    r.read_exact(&mut ty)?;
    let mut body = Vec::new();
    let got = r.take(len as u64 - 1).read_to_end(&mut body)?;
    if got != len - 1 {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    Ok((ty[0], body))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attrs {
    pub size: Option<u64>,
    pub uid_gid: Option<(u32, u32)>,
    pub perm: Option<u32>,
    pub mtime: Option<u32>,
}
impl Attrs {
    pub fn parse(c: &mut Cursor) -> io::Result<Self> {
        let flags = c.u32()?;
        let mut a = Self::default();
        if flags & ATTR_SIZE != 0 {
            a.size = Some(c.u64()?)
        }
        if flags & ATTR_UIDGID != 0 {
            a.uid_gid = Some((c.u32()?, c.u32()?))
        }
        if flags & ATTR_PERMISSIONS != 0 {
            a.perm = Some(c.u32()?)
        }
        if flags & ATTR_ACMODTIME != 0 {
            let _atime = c.u32()?;
            a.mtime = Some(c.u32()?)
        }
        if flags & ATTR_EXTENDED != 0 {
            let n = c.u32()? as usize;
            // 확장 속성은 읽고 버린다. 쌍마다 최소 8바이트이므로 개수는 남은 길이로 제한한다.
            if n > c.remaining() / 8 {
                return Err(bad(crate::i18n::pick(
                    "확장 속성 개수가 올바르지 않습니다",
                    "Invalid extended attribute count",
                )));
            }
            for _ in 0..n {
                c.string()?;
                c.string()?;
            }
        }
        Ok(a)
    }
    /// 형식 비트(`S_IFMT`).
    pub fn file_type(&self) -> Option<u32> {
        self.perm.map(|p| p & 0o170000)
    }
}

#[derive(Debug)]
pub struct NameEntry {
    pub name: Vec<u8>,
    pub attrs: Attrs,
}

#[derive(Debug)]
pub enum Reply {
    Status { code: u32, message: String },
    Handle(Vec<u8>),
    Data(Vec<u8>),
    Name(Vec<NameEntry>),
    Attrs(Attrs),
}

/// 응답 패킷을 해석한다: `(요청 ID, 응답)`. 알 수 없는 타입은 `Ok(None)`으로 무시한다.
pub fn parse_reply(ty_: u8, body: &[u8]) -> io::Result<Option<(u32, Reply)>> {
    if !(ty::STATUS..=ty::ATTRS).contains(&ty_) {
        return Ok(None);
    }
    let mut c = Cursor::new(body);
    let id = c.u32()?;
    let reply = match ty_ {
        ty::STATUS => {
            let code = c.u32()?;
            // 메시지·언어 태그는 없을 수도 있다(구버전 서버).
            let message = c
                .string()
                .map(|m| sanitize_display(&String::from_utf8_lossy(&m[..m.len().min(512)])))
                .unwrap_or_default();
            Reply::Status { code, message }
        }
        ty::HANDLE => {
            let h = c.string()?;
            if h.len() > MAX_HANDLE {
                return Err(bad(crate::i18n::pick(
                    "핸들이 너무 깁니다",
                    "Handle too long",
                )));
            }
            Reply::Handle(h.to_vec())
        }
        ty::DATA => Reply::Data(c.string()?.to_vec()),
        ty::NAME => {
            let count = c.u32()? as usize;
            // 항목마다 최소 이름(4)+긴 이름(4)+속성 플래그(4)바이트가 필요하다.
            if count > c.remaining() / 12 {
                return Err(bad(crate::i18n::pick(
                    "항목 개수가 올바르지 않습니다",
                    "Invalid entry count",
                )));
            }
            let mut v = Vec::with_capacity(count);
            for _ in 0..count {
                let name = c.string()?.to_vec();
                let _long = c.string()?;
                let attrs = Attrs::parse(&mut c)?;
                v.push(NameEntry { name, attrs })
            }
            Reply::Name(v)
        }
        _ => Reply::Attrs(Attrs::parse(&mut c)?),
    };
    Ok(Some((id, reply)))
}

/// `VERSION` 본문: 버전과 확장 이름 목록.
pub fn parse_version(body: &[u8]) -> io::Result<(u32, Vec<String>)> {
    let mut c = Cursor::new(body);
    let version = c.u32()?;
    let mut exts = vec![];
    while c.remaining() > 0 {
        let name = c.string()?;
        let _data = c.string()?;
        if exts.len() < 64 {
            exts.push(String::from_utf8_lossy(name).into_owned())
        }
    }
    Ok((version, exts))
}

/// 상태 코드를 오류로 바꾼다. `EOF`와 `OK`는 호출 측이 먼저 처리한다.
pub fn status_error(code: u32, message: &str) -> io::Error {
    use io::ErrorKind as K;
    let with = |text: &str| {
        if message.is_empty() {
            text.to_owned()
        } else {
            format!("{text}: {message}")
        }
    };
    match code {
        status::NO_SUCH_FILE => io::Error::from(K::NotFound),
        status::PERMISSION_DENIED => io::Error::from(K::PermissionDenied),
        status::FAILURE => io::Error::other(with(crate::i18n::pick(
            "원격 서버에서 작업에 실패했습니다",
            "Remote operation failed",
        ))),
        status::BAD_MESSAGE => io::Error::other(with(crate::i18n::pick(
            "원격 서버가 요청을 이해하지 못했습니다",
            "Server did not understand the request",
        ))),
        status::NO_CONNECTION | status::CONNECTION_LOST => {
            super::session::conn_lost(&with(crate::i18n::pick(
                "서버가 연결 끊김을 알렸습니다",
                "Server reported a disconnect",
            )))
        }
        status::OP_UNSUPPORTED => io::Error::other(with(crate::i18n::pick(
            "원격 서버가 지원하지 않는 동작입니다",
            "Operation unsupported by server",
        ))),
        status::EOF => io::Error::from(K::UnexpectedEof),
        _ => io::Error::other(with(crate::i18n::pick(
            "원격 서버 오류",
            "Remote server error",
        ))),
    }
}

/// 권한만 담은 속성(MKDIR/OPEN/SETSTAT용).
pub fn attrs_perm(p: &mut Packet, perm: u32) {
    p.u32(ATTR_PERMISSIONS).u32(perm);
}
/// 권한과 수정 시각(초)을 담은 속성.
pub fn attrs_perm_mtime(p: &mut Packet, perm: u32, mtime: u32) {
    p.u32(ATTR_PERMISSIONS | ATTR_ACMODTIME)
        .u32(perm)
        .u32(mtime)
        .u32(mtime);
}

pub fn init_packet() -> Vec<u8> {
    let mut p = Packet::new(ty::INIT);
    p.u32(3);
    p.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Drip<'a>(&'a [u8]);
    impl Read for Drip<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() || buf.is_empty() {
                return Ok(0);
            }
            buf[0] = self.0[0];
            self.0 = &self.0[1..];
            Ok(1)
        }
    }
    fn status_packet(id: u32, code: u32, msg: &str) -> Vec<u8> {
        let mut p = Packet::new(ty::STATUS);
        p.u32(id).u32(code).string(msg.as_bytes()).string(b"");
        p.finish()
    }
    #[test]
    fn fragmented_input_reassembles() {
        let bytes = status_packet(7, 2, "없음");
        let (t, body) = read_packet(&mut Drip(&bytes)).unwrap();
        assert_eq!(t, ty::STATUS);
        let (id, Reply::Status { code, message }) = parse_reply(t, &body).unwrap().unwrap() else {
            panic!()
        };
        assert_eq!((id, code, message.as_str()), (7, 2, "없음"));
    }
    #[test]
    fn oversized_and_zero_lengths_are_errors() {
        for len in [0u32, MAX_PACKET as u32 + 1, u32::MAX] {
            let mut bytes = len.to_be_bytes().to_vec();
            bytes.extend([101, 0, 0, 0, 0]);
            assert!(read_packet(&mut &bytes[..]).is_err(), "{len}");
        }
        // 선언보다 짧게 끊긴 패킷
        let mut p = status_packet(1, 0, "x");
        p.truncate(p.len() - 3);
        assert!(read_packet(&mut &p[..]).is_err());
    }
    #[test]
    fn max_packet_length_is_accepted_without_overallocation() {
        let mut bytes = (MAX_PACKET as u32).to_be_bytes().to_vec();
        bytes.push(103);
        bytes.extend(vec![0u8; 100]);
        // 길이만 크고 내용이 모자라면 오류(큰 버퍼를 미리 잡지 않는다)
        assert!(read_packet(&mut &bytes[..]).is_err());
    }
    #[test]
    fn unknown_types_are_ignored_not_fatal() {
        assert!(parse_reply(0, &[0; 8]).unwrap().is_none());
        assert!(parse_reply(250, &[0; 8]).unwrap().is_none());
    }
    #[test]
    fn string_bounds_are_checked() {
        // HANDLE: 길이 필드가 남은 바이트보다 크다
        let mut body = 1u32.to_be_bytes().to_vec();
        body.extend(1000u32.to_be_bytes());
        body.extend([1, 2, 3]);
        assert!(parse_reply(ty::HANDLE, &body).is_err());
        // DATA 길이 u32::MAX
        let mut body = 1u32.to_be_bytes().to_vec();
        body.extend(u32::MAX.to_be_bytes());
        assert!(parse_reply(ty::DATA, &body).is_err());
        // 너무 긴 핸들
        let mut p = Packet::new(ty::HANDLE);
        p.u32(1).string(&[7; 300]);
        let bytes = p.finish();
        assert!(parse_reply(ty::HANDLE, &bytes[5..]).is_err());
        // NAME 개수가 본문 크기를 넘는다
        let mut body = 1u32.to_be_bytes().to_vec();
        body.extend(u32::MAX.to_be_bytes());
        assert!(parse_reply(ty::NAME, &body).is_err());
        // 확장 속성 개수 위조
        let mut body = 1u32.to_be_bytes().to_vec();
        body.extend(ATTR_EXTENDED.to_be_bytes());
        body.extend(u32::MAX.to_be_bytes());
        assert!(parse_reply(ty::ATTRS, &body).is_err());
        // 속성이 잘림
        let mut body = 1u32.to_be_bytes().to_vec();
        body.extend((ATTR_SIZE | ATTR_PERMISSIONS).to_be_bytes());
        body.extend([0; 8]);
        assert!(parse_reply(ty::ATTRS, &body).is_err());
    }
    #[test]
    fn name_and_attrs_roundtrip() {
        let mut p = Packet::new(ty::NAME);
        p.u32(5).u32(1);
        p.string("한글 파일.txt".as_bytes())
            .string(b"-rw-r--r-- ...");
        p.u32(ATTR_SIZE | ATTR_UIDGID | ATTR_PERMISSIONS | ATTR_ACMODTIME)
            .u64(1234)
            .u32(1000)
            .u32(100)
            .u32(0o100644)
            .u32(11)
            .u32(22);
        let bytes = p.finish();
        let Some((5, Reply::Name(v))) = parse_reply(ty::NAME, &bytes[5..]).unwrap() else {
            panic!()
        };
        assert_eq!(v[0].name, "한글 파일.txt".as_bytes());
        assert_eq!(v[0].attrs.size, Some(1234));
        assert_eq!(v[0].attrs.mtime, Some(22));
        assert_eq!(v[0].attrs.file_type(), Some(0o100000));
    }
    #[test]
    fn status_codes_map_to_kinds() {
        assert_eq!(
            status_error(status::NO_SUCH_FILE, "").kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            status_error(status::PERMISSION_DENIED, "").kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(super::super::session::is_conn_lost(&status_error(
            status::CONNECTION_LOST,
            ""
        )));
    }
    #[test]
    fn version_parsing() {
        let mut body = 3u32.to_be_bytes().to_vec();
        for s in ["posix-rename@openssh.com", "1"] {
            body.extend((s.len() as u32).to_be_bytes());
            body.extend(s.as_bytes());
        }
        let (v, e) = parse_version(&body).unwrap();
        assert_eq!(
            (v, e.as_slice()),
            (3, &["posix-rename@openssh.com".to_string()][..])
        );
        assert!(parse_version(&[0, 0, 0]).is_err());
    }
}
