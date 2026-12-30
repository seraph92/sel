//! 파일 작업은 한 워커에서 실행하며 질문과 응답만 UI와 교환한다.
//! 엔진은 `JobVfs`를 통해 파일시스템에 접근한다. 로컬↔로컬은 `LocalVfs`가 처리한다.
mod copy;
mod extract;
pub mod mv;
mod plan;
mod remove;
use crate::event::AppEvent;
use crate::fs::entry::{Entry, EntryKind};
use crate::vfs::{Cancel, VfsRef};
use plan::Node;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant, SystemTime},
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Copy,
    Move,
    Delete,
    Rename,
    MkDir,
    /// 압축·원격 파일 하나를 뷰어용 임시 파일로 꺼낸다(`sources[0]` → `dest`).
    Stage,
    /// 편집용으로 원격 파일 하나를 꺼낸다(상한 바이트). `Stage`와 같지만 상한이 설정값이다.
    Edit(u64),
    /// 편집한 임시 파일(`sources[0]`)을 원격 `dest`에 원자적으로 교체해 올린다(충돌 질문 없음).
    Save,
}
#[derive(Debug)]
pub struct JobSpec {
    pub kind: JobKind,
    pub sources: Vec<PathBuf>,
    pub dest: Option<PathBuf>,
}
/// 작업의 원본·대상 VFS. 삭제·이름 변경·새 폴더는 `src`만 쓴다.
#[derive(Clone, Debug)]
pub struct JobVfs {
    pub src: VfsRef,
    pub dst: VfsRef,
}
impl JobVfs {
    pub fn local() -> Self {
        Self {
            src: VfsRef::local(),
            dst: VfsRef::local(),
        }
    }
}
#[derive(Debug, Default, Clone, Copy)]
pub struct JobSummary {
    pub success: u64,
    pub skipped: u64,
    pub failed: u64,
    /// 링크라서 건너뛴 항목 수(`skipped`에도 포함된다).
    pub links: u64,
}
#[derive(Debug)]
pub struct MetaBrief {
    pub size: u64,
    pub modified: Option<SystemTime>,
}
impl From<&fs::Metadata> for MetaBrief {
    fn from(m: &fs::Metadata) -> Self {
        Self {
            size: m.len(),
            modified: m.modified().ok(),
        }
    }
}
impl From<&Entry> for MetaBrief {
    fn from(e: &Entry) -> Self {
        Self {
            size: e.size,
            modified: e.modified,
        }
    }
}
#[derive(Debug)]
pub enum JobEvent {
    Planned {
        files: u64,
        dirs: u64,
        bytes: u64,
    },
    Progress {
        done_files: u64,
        done_bytes: u64,
        current: PathBuf,
    },
    AskConflict {
        src: PathBuf,
        dst: PathBuf,
        src_meta: MetaBrief,
        dst_meta: MetaBrief,
    },
    AskError {
        path: PathBuf,
        error: String,
    },
    Rejected(String),
    /// 편집용으로 꺼내기 직전에 확인한 서버 쪽 상태(저장 직전 충돌 비교용).
    Fetched {
        modified: Option<SystemTime>,
        size: u64,
    },
    Done {
        summary: JobSummary,
    },
    Cancelled {
        summary: JobSummary,
    },
}
#[derive(Debug)]
pub enum JobReply {
    Overwrite,
    OverwriteAll,
    Skip,
    SkipAll,
    Rename(OsString),
    Cancel,
    Retry,
    SkipError,
    SkipAllErrors,
    Abort,
}
pub struct Job {
    paused: Arc<AtomicBool>,
    pub replies: Sender<JobReply>,
    cancel: Arc<AtomicBool>,
}
impl Job {
    pub fn pause(&self, p: bool) {
        self.paused.store(p, Ordering::Release)
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
        let _ = self.replies.send(JobReply::Cancel);
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel()
    }
}
/// 로컬↔로컬 작업. 일반 엔진을 로컬 `JobVfs`로 호출하는 얇은 래퍼다.
pub fn spawn(spec: JobSpec, tx: Sender<AppEvent>) -> Job {
    spawn_with(spec, tx, mv::System)
}
pub fn spawn_with(spec: JobSpec, tx: Sender<AppEvent>, renamer: impl mv::Renamer) -> Job {
    spawn_engine(spec, JobVfs::local(), tx, renamer)
}
/// 압축·원격이 하나라도 낀 작업.
pub fn spawn_vfs(spec: JobSpec, vfs: JobVfs, tx: Sender<AppEvent>) -> Job {
    let renamer = mv::VfsRenamer(vfs.src.clone());
    spawn_engine(spec, vfs, tx, renamer)
}
fn spawn_engine(
    spec: JobSpec,
    vfs: JobVfs,
    tx: Sender<AppEvent>,
    renamer: impl mv::Renamer,
) -> Job {
    let (replies, rx) = mpsc::channel();
    let job = Job {
        paused: Arc::default(),
        replies,
        cancel: Arc::default(),
    };
    let paused = job.paused.clone();
    let cancel = job.cancel.clone();
    std::thread::spawn(move || {
        // 원격 VFS의 읽기·쓰기 대기가 작업 취소를 100ms 안에 알아차리도록 토큰을 지정한다.
        crate::vfs::set_current_cancel(Cancel::from_flag(cancel.clone()));
        let mut worker = Worker {
            paused,
            tx,
            rx,
            token: Cancel::from_flag(cancel.clone()),
            cancel,
            vfs,
            summary: JobSummary::default(),
            overwrite: None,
            ignore: false,
            bytes: 0,
            last: None,
        };
        let result = worker.run(spec, &renamer);
        if let Err(e) = result
            && !worker.stopped()
        {
            worker.summary.failed += 1;
            worker.send(JobEvent::Rejected(crate::error::describe(&e)))
        }
        let summary = worker.summary;
        worker.send(if worker.stopped() {
            JobEvent::Cancelled { summary }
        } else {
            JobEvent::Done { summary }
        })
    });
    job
}
struct Worker {
    paused: Arc<AtomicBool>,
    tx: Sender<AppEvent>,
    rx: Receiver<JobReply>,
    cancel: Arc<AtomicBool>,
    token: Cancel,
    vfs: JobVfs,
    summary: JobSummary,
    overwrite: Option<bool>,
    ignore: bool,
    bytes: u64,
    last: Option<Instant>,
}
fn invalid(s: &str) -> io::Error {
    io::Error::other(s)
}
pub fn valid_name(name: &std::ffi::OsStr) -> bool {
    #[cfg(windows)]
    if !crate::fs::platform::valid_component(name) {
        return false;
    }
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .as_encoded_bytes()
            .iter()
            .any(|c| matches!(c, 0 | b'/'))
}
fn existing(vfs: &VfsRef, path: &Path) -> io::Result<Option<plan::Meta>> {
    match vfs.stat_id(path) {
        Ok((entry, id)) => Ok(Some(plan::Meta { entry, id })),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
/// 폴더가 이미 있으면 통과하고 없으면 상위부터 만든다(`create_dir_all`과 같은 규칙).
fn mkdir_all(vfs: &VfsRef, path: &Path) -> io::Result<()> {
    match vfs.stat_follow(path) {
        Ok(e) if e.directory() => return Ok(()),
        Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        mkdir_all(vfs, parent)?
    }
    match vfs.mkdir(path, 0o777) {
        Err(e)
            if e.kind() == io::ErrorKind::AlreadyExists
                && vfs.stat_follow(path).is_ok_and(|e| e.directory()) =>
        {
            Ok(())
        }
        other => other,
    }
}
impl Worker {
    fn send(&self, event: JobEvent) {
        if self.tx.send(AppEvent::Job(event)).is_err() {
            self.cancel.store(true, Ordering::Release)
        }
    }
    fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
    fn check(&self) -> io::Result<()> {
        while self.paused.load(Ordering::Acquire) && !self.stopped() {
            std::thread::sleep(Duration::from_millis(40));
        }
        if self.stopped() {
            Err(invalid(crate::i18n::pick(
                "작업 취소",
                "Operation canceled",
            )))
        } else {
            Ok(())
        }
    }
    fn ask(&self, event: JobEvent) -> io::Result<JobReply> {
        self.check()?;
        self.send(event);
        let reply = self.rx.recv().unwrap_or(JobReply::Abort);
        if matches!(reply, JobReply::Abort | JobReply::Cancel) {
            self.cancel.store(true, Ordering::Release)
        }
        self.check()?;
        Ok(reply)
    }
    fn attempt<T>(
        &mut self,
        path: &Path,
        mut op: impl FnMut(&mut Self) -> io::Result<T>,
    ) -> io::Result<Option<T>> {
        loop {
            self.check()?;
            match op(self) {
                Ok(v) => return Ok(Some(v)),
                Err(e) => {
                    self.check()?;
                    if !self.ignore {
                        match self.ask(JobEvent::AskError {
                            path: path.into(),
                            error: crate::error::describe(&e),
                        })? {
                            JobReply::Retry => continue,
                            JobReply::SkipAllErrors => self.ignore = true,
                            _ => (),
                        }
                    }
                    self.summary.failed += 1;
                    return Ok(None);
                }
            }
        }
    }
    fn progress(&mut self, path: &Path, force: bool) {
        if force
            || self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(40))
        {
            self.last = Some(Instant::now());
            self.send(JobEvent::Progress {
                done_files: self.summary.success + self.summary.skipped + self.summary.failed,
                done_bytes: self.bytes,
                current: path.into(),
            })
        }
    }
    fn run(&mut self, spec: JobSpec, renamer: &dyn mv::Renamer) -> io::Result<()> {
        let dest = spec.dest.as_deref();
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        if matches!(spec.kind, JobKind::Stage | JobKind::Edit(_) | JobKind::Save) {
            let src = spec.sources.first().ok_or_else(|| {
                invalid(crate::i18n::pick(
                    "작업 대상이 없습니다",
                    "No items selected",
                ))
            })?;
            let dest = dest.ok_or_else(|| {
                invalid(crate::i18n::pick(
                    "대상을 입력하세요",
                    "Enter a destination",
                ))
            })?;
            return match spec.kind {
                JobKind::Edit(max) => self.stage(src, dest, Some(max)),
                JobKind::Save => self.save(src, dest),
                _ => self.stage(src, dest, None),
            };
        }
        if spec.kind == JobKind::MkDir {
            let path = dest.ok_or_else(|| {
                invalid(crate::i18n::pick(
                    "대상 폴더가 필요합니다",
                    "Destination directory required",
                ))
            })?;
            if existing(&srcv, path)?.is_some() {
                return Err(invalid(crate::i18n::pick(
                    "이미 존재하는 이름입니다",
                    "Already exists",
                )));
            }
            if self.attempt(path, |_| mkdir_all(&srcv, path))?.is_some() {
                self.summary.success += 1
            }
            return Ok(());
        }
        let targets = plan::targets(self, &spec)?;
        if spec.kind == JobKind::Rename {
            let src = &spec.sources[0];
            let dst = &targets[0];
            if src != dst
                && self
                    .attempt(src, |_| {
                        if existing(&srcv, dst)?.is_some() {
                            return Err(invalid(crate::i18n::pick(
                                "이미 존재하는 이름입니다",
                                "Already exists",
                            )));
                        }
                        renamer.rename(src, dst)
                    })?
                    .is_some()
            {
                self.summary.success += 1
            }
            return Ok(());
        }
        let mut jobs = vec![];
        let mut totals = plan::Totals::default();
        for (path, dst) in spec.sources.iter().zip(targets) {
            if let Some(node) = self.scan(path, &mut totals)? {
                jobs.push((node, dst))
            }
        }
        let extracting = spec.kind == JobKind::Copy && srcv.kind() == crate::vfs::VfsKind::Archive;
        if extracting
            && let Some(l) = srcv.limits()
            && totals.bytes > l.max_extract_bytes
        {
            // 선언 크기의 합이 상한을 넘으면 아무것도 만들지 않고 거절한다.
            return Err(io::Error::other(crate::localized!(
                format,
                "해제할 총량({})이 상한({})을 넘어 거절했습니다",
                "Extraction size ({}) exceeds the limit ({})",
                crate::archive::human(totals.bytes),
                crate::archive::human(l.max_extract_bytes)
            )));
        }
        self.send(JobEvent::Planned {
            files: totals.files,
            dirs: totals.dirs,
            bytes: totals.bytes,
        });
        if extracting {
            self.extract(jobs)?;
            let last = spec.sources.last().cloned().unwrap_or_default();
            self.progress(&last, true);
            return Ok(());
        }
        // 같은 VFS 안의 이동만 이름 변경을 쓰고, 그 외에는 복사한 뒤 원본을 지운다.
        let how = if spec.kind != JobKind::Move {
            copy::Move::No
        } else if srcv.id == dstv.id {
            copy::Move::Rename(renamer)
        } else {
            copy::Move::CopyDelete
        };
        for (node, dst) in jobs {
            self.check()?;
            if spec.kind == JobKind::Delete {
                self.remove(&node)?;
            } else {
                self.transfer(&node, &dst, how)?;
            }
            self.progress(&node.path, true)
        }
        Ok(())
    }
}
