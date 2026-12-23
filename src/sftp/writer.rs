//! SFTP 쓰기 파이프라인. `.<이름>.sel-part` 임시 파일에 WRITE를 연속 전송하고
//! 응답은 비동기로 회수하며, `commit`에서 최종 이름으로 확정한다.
use super::{
    session::{Pending, Session, expect_attrs, expect_ok, path_bytes},
    wire::{self, Reply, ty},
};
use crate::vfs::{Cancel, CreateOpts, Writer};
use std::{
    collections::VecDeque,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::UNIX_EPOCH,
};

pub(super) const POSIX_RENAME: &[u8] = b"posix-rename@openssh.com";

/// 최종 이름으로 바꾼다. `posix-rename@openssh.com`이 광고되면 원자적으로 교체하고,
/// 아니면 대상이 있을 때 지운 뒤 RENAME 한다.
pub(super) fn rename_replace(
    session: &Arc<Session>,
    cancel: &Cancel,
    from: &Path,
    to: &Path,
) -> io::Result<()> {
    if session.posix_rename {
        let reply = session.call(cancel, ty::EXTENDED, |p| {
            p.string(POSIX_RENAME)
                .string(&path_bytes(from))
                .string(&path_bytes(to));
        })?;
        return expect_ok(reply);
    }
    let exists = session
        .call(cancel, ty::LSTAT, |p| {
            p.string(&path_bytes(to));
        })
        .and_then(expect_attrs)
        .is_ok();
    if exists {
        expect_ok(session.call(cancel, ty::REMOVE, |p| {
            p.string(&path_bytes(to));
        })?)?;
    }
    expect_ok(session.call(cancel, ty::RENAME, |p| {
        p.string(&path_bytes(from)).string(&path_bytes(to));
    })?)
}

/// `Write::write_all`은 `Interrupted`를 만나면 같은 쓰기를 무한히 다시 시도하므로
/// 취소는 다른 종류의 오류로 바꿔 돌려준다.
fn uninterruptible(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::Interrupted {
        io::Error::other(crate::i18n::pick("작업 취소", "Operation canceled"))
    } else {
        e
    }
}

pub(super) struct RemoteWriter {
    session: Arc<Session>,
    handle: Vec<u8>,
    handle_open: bool,
    partial: PathBuf,
    dst: PathBuf,
    opts: CreateOpts,
    chunk: usize,
    inflight: usize,
    offset: u64,
    queue: VecDeque<Pending>,
    failed: bool,
    committed: bool,
    cancel: Cancel,
}

impl RemoteWriter {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        session: Arc<Session>,
        handle: Vec<u8>,
        partial: PathBuf,
        dst: PathBuf,
        opts: CreateOpts,
        chunk: usize,
        inflight: usize,
        cancel: Cancel,
    ) -> Self {
        Self {
            session,
            handle,
            handle_open: true,
            partial,
            dst,
            opts,
            chunk: chunk.max(1),
            inflight: inflight.max(1),
            offset: 0,
            queue: VecDeque::new(),
            failed: false,
            committed: false,
            cancel,
        }
    }
    fn check(&mut self, reply: io::Result<Reply>) -> io::Result<()> {
        let r = reply.and_then(expect_ok).map_err(uninterruptible);
        if r.is_err() {
            self.failed = true
        }
        r
    }
    /// 이미 도착한 응답을 앞에서부터 회수한다(기다리지 않는다).
    fn drain_ready(&mut self) -> io::Result<()> {
        while let Some(reply) = self.queue.front().and_then(Pending::try_take) {
            self.queue.pop_front();
            self.check(reply)?
        }
        Ok(())
    }
    /// 가장 오래된 응답 하나를 기다린다.
    fn reap_one(&mut self) -> io::Result<()> {
        let Some(p) = self.queue.pop_front() else {
            return Ok(());
        };
        let reply = p.wait(&self.cancel);
        self.check(reply)
    }
    fn failed_error() -> io::Error {
        io::Error::other(crate::i18n::pick(
            "이전 쓰기 오류로 중단되었습니다",
            "Stopped after a previous write error",
        ))
    }
}

impl Write for RemoteWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.failed {
            return Err(Self::failed_error());
        }
        if let Err(e) = self.cancel.check() {
            self.failed = true;
            return Err(uninterruptible(e));
        }
        // 앞선 쓰기의 실패는 여기서 보고한다(그 이후 데이터는 보내지 않는다).
        self.drain_ready()?;
        for piece in buf.chunks(self.chunk) {
            while self.queue.len() >= self.inflight {
                self.reap_one()?;
            }
            let (handle, offset) = (&self.handle, self.offset);
            let sent = self.session.start_req(ty::WRITE, |p| {
                p.string(handle).u64(offset).string(piece);
            });
            match sent {
                Ok(p) => self.queue.push_back(p),
                Err(e) => {
                    self.failed = true;
                    return Err(uninterruptible(e));
                }
            }
            self.offset += piece.len() as u64;
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Writer for RemoteWriter {
    fn commit(mut self: Box<Self>) -> io::Result<()> {
        if self.failed {
            return Err(Self::failed_error());
        }
        while !self.queue.is_empty() {
            self.reap_one()?;
        }
        self.handle_open = false;
        let handle = self.handle.clone();
        let reply = self.session.call(&self.cancel, ty::CLOSE, |p| {
            p.string(&handle);
        });
        self.check(reply)?;
        // 권한·수정 시각은 최선을 다해 적용한다(실패해도 내용 성공이 우선).
        let perm = self.opts.mode & 0o777;
        let mtime = self
            .opts
            .mtime
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs().min(u64::from(u32::MAX)) as u32);
        if perm != 0 || mtime.is_some() {
            let partial = self.partial.clone();
            let _ = self.session.call(&self.cancel, ty::SETSTAT, |p| {
                p.string(&path_bytes(&partial));
                match (perm != 0, mtime) {
                    (true, Some(t)) => wire::attrs_perm_mtime(p, perm, t),
                    (true, None) => wire::attrs_perm(p, perm),
                    (false, Some(t)) => {
                        p.u32(wire::ATTR_ACMODTIME).u32(t).u32(t);
                    }
                    (false, None) => unreachable!(),
                }
            });
        }
        rename_replace(&self.session, &self.cancel, &self.partial, &self.dst)?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for RemoteWriter {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        // 중단: 남은 요청은 버리고 핸들을 닫은 뒤 임시 파일을 지운다. 응답은 기다리지 않는다
        // (같은 연결 안에서 요청은 순서대로 처리된다). 연결이 끊겼으면 서버에 잔재가 남을 수 있다.
        self.queue.clear();
        if self.handle_open {
            let handle = std::mem::take(&mut self.handle);
            let _ = self.session.start_req(ty::CLOSE, |p| {
                p.string(&handle);
            });
        }
        let partial = self.partial.clone();
        let _ = self.session.start_req(ty::REMOVE, |p| {
            p.string(&path_bytes(&partial));
        });
    }
}
