//! SFTP 위에 구현한 VFS. 탐색·읽기(B3)와 쓰기·삭제·이름 변경·폴더 만들기(B4)를 제공한다.
use super::{
    session::{Pending, Session, expect_attrs, expect_handle, expect_name, expect_ok, path_bytes},
    target::Target,
    wire::{self, Attrs, MAX_NAME, Reply, status, ty},
    writer::{RemoteWriter, rename_replace},
};
use crate::{
    fs::entry::{Entry, EntryKind},
    text::sanitize_display,
    vfs::{Cancel, Caps, CreateOpts, ListOut, Vfs, VfsId, VfsKind, Writer},
};
use std::{
    collections::VecDeque,
    ffi::OsString,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, UNIX_EPOCH},
};

/// 링크 항목을 한 번에 조회하는 창 크기(READLINK+STAT 쌍).
const LINK_WINDOW: usize = 32;
/// 무시된 항목을 포함해 `max_entries`보다 이만큼 더 받으면 목록을 중단한다.
const IGNORED_SLACK: usize = 10_000;

pub struct RemoteVfs {
    id: VfsId,
    target: Target,
    key: String,
    /// 재연결하면 같은 `RemoteVfs`(같은 VFS ID)에 새 세션을 끼운다. 패널·진행 중 작업은 그대로 이어진다.
    session: Mutex<Arc<Session>>,
}

fn protocol(msg: &'static str) -> io::Error {
    io::Error::other(msg)
}

/// 서버가 준 이름이 안전한지 확인해 `OsString`으로 바꾼다.
fn safe_name(name: Vec<u8>) -> Option<OsString> {
    let bad = name.is_empty()
        || name.len() > MAX_NAME
        || name.iter().any(|&b| b == b'/' || b == 0)
        || name == b"."
        || name == b"..";
    if bad {
        return None;
    }
    let part = crate::fs::platform::os_str(&name).ok()?;
    #[cfg(windows)]
    if !crate::fs::platform::valid_component(part) {
        return None;
    }
    Some(part.to_owned())
}

fn build_entry(name: OsString, a: &Attrs) -> Entry {
    let kind = match a.file_type() {
        Some(0o040000) => EntryKind::Dir,
        Some(0o120000) => EntryKind::Symlink {
            target_is_dir: false,
            broken: false,
        },
        Some(0o100000) | None => EntryKind::File,
        Some(_) => EntryKind::Other,
    };
    let mode = a.perm.unwrap_or(0) & 0o177777;
    let (uid, gid) = a.uid_gid.unwrap_or((Entry::UNKNOWN_ID, Entry::UNKNOWN_ID));
    Entry {
        display: sanitize_display(&name.to_string_lossy()),
        is_exec: matches!(kind, EntryKind::File) && mode & 0o111 != 0,
        size: a.size.unwrap_or(0),
        modified: a
            .mtime
            .map(|t| UNIX_EPOCH + Duration::from_secs(u64::from(t))),
        kind,
        name,
        mode,
        uid,
        gid,
        target: None,
    }
}

impl RemoteVfs {
    pub fn new(id: u64, target: Target, key: String, session: Arc<Session>) -> Self {
        // 짝수 ID: 압축 VFS의 ID(홀수)와 겹치지 않는다.
        Self {
            id: VfsId(0xC0DE_0000_0000_0000 | (id << 1)),
            target,
            key,
            session: Mutex::new(session),
        }
    }
    pub fn target(&self) -> &Target {
        &self.target
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn session(&self) -> Arc<Session> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn is_lost(&self) -> bool {
        self.session().is_lost()
    }
    pub fn close(&self) {
        self.session().shutdown()
    }
    /// 끊긴 연결을 새 세션으로 교체한다(재연결). 이전 세션은 정리한다.
    pub fn rebind(&self, session: Arc<Session>) {
        let old = std::mem::replace(
            &mut *self.session.lock().unwrap_or_else(|e| e.into_inner()),
            session,
        );
        old.shutdown();
    }
    /// 이 스레드에 지정된 작업 취소 토큰(없으면 취소되지 않음).
    fn never() -> Cancel {
        crate::vfs::current_cancel()
    }
    fn path_call(&self, cancel: &Cancel, t: u8, path: &Path) -> io::Result<Reply> {
        self.session().call(cancel, t, |p| {
            p.string(&path_bytes(path));
        })
    }
    fn close_handle(&self, handle: Vec<u8>) {
        // 응답은 기다리지 않는다(버려진 요청은 늦은 응답이 무시된다).
        let _ = self.session().start_req(ty::CLOSE, |p| {
            p.string(&handle);
        });
    }
    /// 링크 항목의 대상 문자열과 `target_is_dir`/`broken`을 파이프라인으로 채운다.
    fn resolve_links(
        &self,
        links: &mut [(PathBuf, &mut Entry)],
        cancel: &Cancel,
    ) -> io::Result<()> {
        for chunk in links.chunks_mut(LINK_WINDOW) {
            let mut reqs: Vec<(Pending, Pending)> = vec![];
            for (path, _) in chunk.iter() {
                let rl = self.session().start_req(ty::READLINK, |p| {
                    p.string(&path_bytes(path));
                })?;
                let st = self.session().start_req(ty::STAT, |p| {
                    p.string(&path_bytes(path));
                })?;
                reqs.push((rl, st));
            }
            for ((_, entry), (rl, st)) in chunk.iter_mut().zip(reqs) {
                if let Reply::Name(v) = rl.wait(cancel)?
                    && let Some(first) = v.into_iter().next()
                {
                    entry.target = Some(sanitize_display(&String::from_utf8_lossy(&first.name)));
                }
                match st.wait(cancel)? {
                    Reply::Attrs(a) => {
                        entry.kind = EntryKind::Symlink {
                            target_is_dir: a.file_type() == Some(0o040000),
                            broken: false,
                        }
                    }
                    Reply::Status {
                        code: status::NO_SUCH_FILE,
                        ..
                    } => {
                        entry.kind = EntryKind::Symlink {
                            target_is_dir: false,
                            broken: true,
                        }
                    }
                    _ => (),
                }
            }
        }
        Ok(())
    }
    fn stat_with(&self, path: &Path, t: u8) -> io::Result<Entry> {
        let cancel = Self::never();
        let attrs = expect_attrs(self.path_call(&cancel, t, path)?)?;
        let name = path.file_name().unwrap_or(path.as_os_str()).to_owned();
        let mut entry = build_entry(name, &attrs);
        if t == ty::LSTAT && matches!(entry.kind, EntryKind::Symlink { .. }) {
            self.resolve_links(&mut [(path.to_owned(), &mut entry)], &cancel)?;
        }
        Ok(entry)
    }
}

struct HandleGuard<'a> {
    vfs: &'a RemoteVfs,
    handle: Option<Vec<u8>>,
}
impl Drop for HandleGuard<'_> {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            self.vfs.close_handle(h)
        }
    }
}

impl Vfs for RemoteVfs {
    fn id(&self) -> VfsId {
        self.id
    }
    fn kind(&self) -> VfsKind {
        VfsKind::Remote
    }
    fn caps(&self) -> Caps {
        Caps {
            write: true,
            remove: true,
            rename: true,
            mkdir: true,
            exec: false,
        }
    }
    fn label(&self, path: &Path) -> String {
        format!("{}:{}", self.target.display(), path.display())
    }
    fn list(&self, dir: &Path, cancel: &Cancel) -> io::Result<ListOut> {
        let handle = expect_handle(self.path_call(cancel, ty::OPENDIR, dir)?)?;
        let guard = HandleGuard {
            vfs: self,
            handle: Some(handle.clone()),
        };
        let max = self.session().cfg.max_entries;
        let mut entries: Vec<Entry> = vec![];
        let mut seen = 0usize;
        let mut note = None;
        'outer: loop {
            cancel.check()?;
            let reply = self.session().call(cancel, ty::READDIR, |p| {
                p.string(&handle);
            })?;
            let names = match reply {
                Reply::Name(n) => n,
                Reply::Status {
                    code: status::EOF, ..
                } => break,
                Reply::Status { code, message } => return Err(wire::status_error(code, &message)),
                _ => {
                    return Err(protocol(crate::i18n::pick(
                        "원격 서버의 응답이 예상과 다릅니다",
                        "Unexpected server response",
                    )));
                }
            };
            if names.is_empty() {
                return Err(protocol(crate::i18n::pick(
                    "원격 서버가 빈 목록 응답을 반복했습니다",
                    "Repeated empty directory listings",
                )));
            }
            for n in names {
                seen += 1;
                if seen > max.saturating_add(IGNORED_SLACK) {
                    note = Some(
                        crate::i18n::pick("항목이 많아 일부만 표시", "Showing partial results")
                            .to_owned(),
                    );
                    break 'outer;
                }
                let Some(name) = safe_name(n.name) else {
                    continue;
                };
                if entries.len() >= max {
                    note = Some(
                        crate::i18n::pick("항목이 많아 일부만 표시", "Showing partial results")
                            .to_owned(),
                    );
                    break 'outer;
                }
                entries.push(build_entry(name, &n.attrs));
            }
        }
        drop(guard);
        let mut links: Vec<(PathBuf, &mut Entry)> = entries
            .iter_mut()
            .filter(|e| matches!(e.kind, EntryKind::Symlink { .. }))
            .map(|e| (dir.join(&e.name), e))
            .collect();
        if !links.is_empty() {
            self.resolve_links(&mut links, cancel)?;
        }
        Ok(ListOut { entries, note })
    }
    fn stat(&self, path: &Path) -> io::Result<Entry> {
        self.stat_with(path, ty::LSTAT)
    }
    fn stat_follow(&self, path: &Path) -> io::Result<Entry> {
        self.stat_with(path, ty::STAT)
    }
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        let mut names = expect_name(self.path_call(&Self::never(), ty::REALPATH, path)?)?;
        if names.is_empty() {
            return Err(protocol(crate::i18n::pick(
                "원격 서버가 경로를 돌려주지 않았습니다",
                "Server returned no path",
            )));
        }
        let name = names.swap_remove(0).name;
        if name.contains(&0) {
            return Err(protocol(crate::i18n::pick(
                "원격 서버가 올바르지 않은 경로를 돌려주었습니다",
                "Server returned an invalid path",
            )));
        }
        Ok(PathBuf::from(crate::fs::platform::os_str(&name)?))
    }
    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        self.open_prefix(path, u64::MAX)
    }
    fn open_prefix(&self, path: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
        let cancel = Self::never();
        let session = self.session();
        let handle = expect_handle(session.call(&cancel, ty::OPEN, |p| {
            p.string(&path_bytes(path)).u32(wire::FXF_READ).u32(0);
        })?)?;
        // 크기를 알면 그 이후 오프셋은 요청하지 않는다(알 수 없으면 EOF까지).
        let size = session
            .call(&cancel, ty::FSTAT, |p| {
                p.string(&handle);
            })
            .ok()
            .and_then(|r| expect_attrs(r).ok())
            .and_then(|a| a.size);
        let size = if limit == u64::MAX {
            size
        } else {
            Some(size.unwrap_or(limit).min(limit))
        };
        let (chunk, inflight) = session.transfer_params();
        let chunk = chunk as u32;
        Ok(Box::new(RemoteReader {
            session,
            handle,
            size,
            chunk,
            inflight,
            next: 0,
            queue: VecDeque::new(),
            buf: vec![],
            pos: 0,
            done: false,
            failed: false,
            cancel,
        }))
    }
    fn create(&self, path: &Path, opts: CreateOpts) -> io::Result<Box<dyn Writer>> {
        let cancel = Self::never();
        let session = self.session();
        let partial = crate::vfs::local::partial_path(path)?;
        // 쓰기 도중에도 열려 있도록 소유자 쓰기 비트를 더하고, 최종 권한은 commit에서 적용한다.
        let perm = if opts.mode & 0o777 == 0 {
            0o644
        } else {
            (opts.mode & 0o777) | 0o200
        };
        let handle = expect_handle(session.call(&cancel, ty::OPEN, |p| {
            p.string(&path_bytes(&partial))
                .u32(wire::FXF_WRITE | wire::FXF_CREAT | wire::FXF_TRUNC);
            wire::attrs_perm(p, perm);
        })?)?;
        let (chunk, inflight) = session.transfer_params();
        Ok(Box::new(RemoteWriter::new(
            session,
            handle,
            partial,
            path.to_owned(),
            opts,
            chunk,
            inflight,
            cancel,
        )))
    }
    fn mkdir(&self, path: &Path, mode: u32) -> io::Result<()> {
        let perm = if mode & 0o777 == 0 {
            0o755
        } else {
            mode & 0o777
        };
        expect_ok(self.session().call(&Self::never(), ty::MKDIR, |p| {
            p.string(&path_bytes(path));
            wire::attrs_perm(p, perm);
        })?)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        expect_ok(self.path_call(&Self::never(), ty::REMOVE, path)?)
    }
    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        expect_ok(self.path_call(&Self::never(), ty::RMDIR, path)?)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        rename_replace(&self.session(), &Self::never(), from, to)
    }
    fn set_mode(&self, path: &Path, mode: u32) -> io::Result<()> {
        let perm = mode & 0o777;
        if perm == 0 {
            return Ok(());
        }
        expect_ok(self.session().call(&Self::never(), ty::SETSTAT, |p| {
            p.string(&path_bytes(path));
            wire::attrs_perm(p, perm);
        })?)
    }
    fn is_lost(&self) -> bool {
        RemoteVfs::is_lost(self)
    }
    fn server_label(&self) -> Option<String> {
        Some(self.target.display())
    }
    fn readlink(&self, path: &Path) -> io::Result<PathBuf> {
        let mut names = expect_name(self.path_call(&Self::never(), ty::READLINK, path)?)?;
        if names.is_empty() {
            return Err(protocol(crate::i18n::pick(
                "원격 서버가 링크 대상을 돌려주지 않았습니다",
                "Server returned no link target",
            )));
        }
        let name = names.swap_remove(0).name;
        if name.contains(&0) {
            return Err(protocol(crate::i18n::pick(
                "원격 서버가 올바르지 않은 경로를 돌려주었습니다",
                "Server returned an invalid path",
            )));
        }
        Ok(PathBuf::from(crate::fs::platform::os_str(&name)?))
    }
    fn home(&self) -> PathBuf {
        self.session().home()
    }
}

struct Req {
    off: u64,
    len: u32,
    pending: Pending,
}

/// 오프셋 순서대로 응답을 소비하는 파이프라인 읽기. 창 크기만큼의 READ를 미리 보내 둔다.
struct RemoteReader {
    session: Arc<Session>,
    handle: Vec<u8>,
    size: Option<u64>,
    chunk: u32,
    inflight: usize,
    next: u64,
    queue: VecDeque<Req>,
    buf: Vec<u8>,
    pos: usize,
    done: bool,
    failed: bool,
    /// 작업 취소 토큰. 응답을 기다리는 동안 20ms마다 확인한다.
    cancel: Cancel,
}
impl RemoteReader {
    fn request(&self, off: u64, len: u32) -> io::Result<Req> {
        let pending = self.session.start_req(ty::READ, |p| {
            p.string(&self.handle).u64(off).u32(len);
        })?;
        Ok(Req { off, len, pending })
    }
    fn fill(&mut self) -> io::Result<()> {
        while self.queue.len() < self.inflight && !self.size.is_some_and(|s| self.next >= s) {
            let len = self.size.map_or(self.chunk, |n| {
                (n - self.next).min(self.chunk.into()) as u32
            });
            let req = self.request(self.next, len)?;
            self.next += u64::from(len);
            self.queue.push_back(req);
        }
        let Some(req) = self.queue.pop_front() else {
            self.done = true;
            return Ok(());
        };
        match req.pending.wait(&self.cancel)? {
            Reply::Data(d) => {
                if d.len() > req.len as usize {
                    return Err(protocol(crate::i18n::pick(
                        "원격 서버가 요청보다 많은 데이터를 보냈습니다",
                        "Server sent more data than requested",
                    )));
                }
                if d.is_empty() {
                    return Err(protocol(crate::i18n::pick(
                        "원격 서버가 빈 데이터를 돌려주었습니다",
                        "Server sent empty data",
                    )));
                }
                let got = d.len() as u32;
                // 부분 응답: 부족분을 다시 요청하고 순서를 유지하려고 큐 맨 앞에 둔다.
                if got < req.len && !self.size.is_some_and(|s| req.off + u64::from(got) >= s) {
                    let again = self.request(req.off + u64::from(got), req.len - got)?;
                    self.queue.push_front(again);
                }
                self.buf = d;
                self.pos = 0;
                Ok(())
            }
            Reply::Status {
                code: status::EOF, ..
            } => {
                // 이후 오프셋의 응답은 모두 EOF이거나 의미가 없다.
                self.queue.clear();
                self.done = true;
                Ok(())
            }
            Reply::Status { code, message } => Err(wire::status_error(code, &message)),
            _ => Err(protocol(crate::i18n::pick(
                "원격 서버의 응답이 예상과 다릅니다",
                "Unexpected server response",
            ))),
        }
    }
}
impl Read for RemoteReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.failed {
            return Err(io::Error::other(crate::i18n::pick(
                "이전 읽기 오류로 중단되었습니다",
                "Stopped after a previous read error",
            )));
        }
        while self.pos >= self.buf.len() {
            if self.done {
                return Ok(0);
            }
            if let Err(e) = self.fill() {
                self.failed = true;
                return Err(e);
            }
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}
impl Drop for RemoteReader {
    fn drop(&mut self) {
        // 남은 요청은 버리고(늦은 응답 무시) 핸들만 닫는다.
        self.queue.clear();
        let handle = std::mem::take(&mut self.handle);
        let _ = self.session.start_req(ty::CLOSE, |p| {
            p.string(&handle);
        });
    }
}

#[allow(dead_code)]
fn assert_send_sync() {
    fn is<T: Send + Sync>() {}
    is::<RemoteVfs>();
}
