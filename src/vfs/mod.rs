//! 파일시스템 접근을 한 계층으로 모은 VFS. 로컬은 `LocalVfs`, 압축·원격은 이후 단계에서 구현한다.
pub mod load;
pub mod local;
pub mod stage;
use crate::fs::entry::{Entry, EntryKind, SortKey, SortSpec};
pub use local::LocalVfs;
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VfsKind {
    Local,
    Archive,
    Remote,
}
/// 같은 위치인지 비교하는 식별자. 로컬은 고정값이다.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct VfsId(pub u64);
#[derive(Clone, Copy, Default, Debug)]
pub struct Caps {
    /// 새 파일 만들기(복사 대상이 될 수 있음)
    pub write: bool,
    pub remove: bool,
    /// 이름 변경·같은 VFS 안 이동
    pub rename: bool,
    pub mkdir: bool,
    /// 셸 명령 실행·재귀 검색·편집기 실행(로컬만)
    pub exec: bool,
}
impl Caps {
    pub const ALL: Self = Self {
        write: true,
        remove: true,
        rename: true,
        mkdir: true,
        exec: true,
    };
}
/// 작업 취소 플래그. 여러 곳에서 복제해 공유한다.
#[derive(Clone, Default, Debug)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self(flag)
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    /// 취소되었으면 `ErrorKind::Interrupted`를 돌려준다.
    pub fn check(&self) -> io::Result<()> {
        if self.is_cancelled() {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                crate::i18n::pick("작업 취소", "Operation canceled"),
            ))
        } else {
            Ok(())
        }
    }
}
thread_local! {
    static CURRENT_CANCEL: std::cell::RefCell<Cancel> = std::cell::RefCell::new(Cancel::new());
}
/// 이 스레드가 하는 VFS 호출에 적용할 취소 토큰을 정한다. `Vfs` 메서드 시그니처에는
/// 취소 토큰이 없으므로(예: `open_read`), 작업 스레드가 시작할 때 한 번 지정하면
/// 원격 VFS가 읽기·쓰기 대기 중에도 100ms 안에 취소를 확인한다.
pub fn set_current_cancel(cancel: Cancel) {
    CURRENT_CANCEL.with(|c| *c.borrow_mut() = cancel)
}
/// 이 스레드에 지정된 취소 토큰(없으면 취소되지 않는 새 토큰).
pub fn current_cancel() -> Cancel {
    CURRENT_CANCEL.with(|c| c.borrow().clone())
}
pub struct ListOut {
    /// `..` 없음, 정렬·숨김 필터 없음
    pub entries: Vec<Entry>,
    /// "항목이 많아 일부만 표시" 같은 안내
    pub note: Option<String>,
}
#[derive(Clone, Copy, Default)]
pub struct CreateOpts {
    pub mode: u32,
    pub mtime: Option<SystemTime>,
}
/// 임시 이름으로 쓰고 `commit`에서 최종 이름으로 확정한다.
/// `Drop`은 중단(abort)으로 취급해 임시 파일을 지운다.
pub trait Writer: Write + Send {
    /// 확정 직전 마무리(권한·시각 적용, 동기화). 기본은 아무것도 하지 않는다.
    fn prepare(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn commit(self: Box<Self>) -> io::Result<()>;
}
/// 로컬 파일 식별자(dev, ino). 같은 파일 판정에만 쓴다.
pub type FileId = (u64, u64);
fn unsupported<T>() -> io::Result<T> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}
pub trait Vfs: Send + Sync + 'static {
    fn id(&self) -> VfsId;
    fn kind(&self) -> VfsKind;
    fn caps(&self) -> Caps;
    /// 패널 제목·명령줄 앞부분에 쓰는 표시 문자열.
    fn label(&self, path: &Path) -> String;
    fn list(&self, dir: &Path, cancel: &Cancel) -> io::Result<ListOut>;
    /// 링크를 따르지 않는 조회(lstat).
    fn stat(&self, path: &Path) -> io::Result<Entry>;
    /// 링크를 따라간 결과가 필요할 때.
    fn stat_follow(&self, path: &Path) -> io::Result<Entry>;
    /// 절대 경로 정규화.
    fn canonical(&self, path: &Path) -> io::Result<PathBuf>;
    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>>;
    fn open_prefix(&self, path: &Path, limit: u64) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(self.open_read(path)?.take(limit)))
    }
    /// 여러 파일을 읽는다. 기본 구현은 `open_read` 반복이다.
    /// `f(i, reader)`는 `items[i]`의 내용을 받는다. 호출 순서는 구현이 정한다.
    fn read_batch(
        &self,
        items: &[PathBuf],
        cancel: &Cancel,
        f: &mut dyn FnMut(usize, &mut dyn Read) -> io::Result<()>,
    ) -> io::Result<()> {
        for (i, path) in items.iter().enumerate() {
            cancel.check()?;
            let mut reader = self.open_read(path)?;
            f(i, &mut reader)?;
        }
        Ok(())
    }
    fn create(&self, path: &Path, opts: CreateOpts) -> io::Result<Box<dyn Writer>>;
    fn mkdir(&self, path: &Path, mode: u32) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    fn remove_dir(&self, path: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn readlink(&self, path: &Path) -> io::Result<PathBuf>;
    /// 로컬 전용: 심볼릭 링크 만들기.
    fn symlink(&self, _target: &Path, _link: &Path) -> io::Result<()> {
        unsupported()
    }
    /// `stat`과 함께 같은 파일 판정용 식별자를 돌려준다. 식별자가 없으면 `None`.
    fn stat_id(&self, path: &Path) -> io::Result<(Entry, Option<FileId>)> {
        Ok((self.stat(path)?, None))
    }
    /// 권한 비트 변경(디렉터리 내용을 채운 뒤 적용). 지원하지 않으면 Unsupported.
    fn set_mode(&self, _path: &Path, _mode: u32) -> io::Result<()> {
        unsupported()
    }
    /// 읽기 전에 항목을 읽을 수 있는지 미리 확인한다(암호화·미지원 방식·상한 등).
    fn check_readable(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
    /// 압축 해제 상한과 보기 상한. 압축 VFS만 돌려준다.
    fn limits(&self) -> Option<crate::config::ArchiveConfig> {
        None
    }
    /// 완료 요약에 덧붙일 안내(숨김·상한 등).
    fn note(&self) -> Option<String> {
        None
    }
    /// VFS 루트에서 `..`로 나갈 때 돌아갈 로컬 파일(압축 파일 자신).
    fn exit_to(&self) -> Option<PathBuf> {
        None
    }
    /// 연결이 끊겼는가(원격만).
    fn is_lost(&self) -> bool {
        false
    }
    /// 확인 대화상자에 보일 서버 표시(`user@host`). 원격만 돌려준다.
    fn server_label(&self) -> Option<String> {
        None
    }
    /// `cd`만 입력했을 때 이동할 시작 위치.
    fn home(&self) -> PathBuf {
        PathBuf::from("/")
    }
}
#[derive(Clone)]
pub struct VfsRef {
    pub id: VfsId,
    pub vfs: Arc<dyn Vfs>,
}
impl VfsRef {
    pub fn new(vfs: Arc<dyn Vfs>) -> Self {
        Self { id: vfs.id(), vfs }
    }
    pub fn local() -> Self {
        static LOCAL: OnceLock<VfsRef> = OnceLock::new();
        LOCAL
            .get_or_init(|| VfsRef::new(Arc::new(LocalVfs)))
            .clone()
    }
    pub fn is_local(&self) -> bool {
        self.vfs.kind() == VfsKind::Local
    }
}
impl Default for VfsRef {
    fn default() -> Self {
        Self::local()
    }
}
impl PartialEq for VfsRef {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl std::fmt::Debug for VfsRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VfsRef({:?}, {:?})", self.id, self.vfs.kind())
    }
}
impl std::ops::Deref for VfsRef {
    type Target = dyn Vfs;
    fn deref(&self) -> &Self::Target {
        &*self.vfs
    }
}
/// 이벤트·작업에 위치를 값으로 넘길 때 쓴다.
#[derive(Clone, Debug)]
pub struct Location {
    pub vfs: VfsRef,
    pub path: PathBuf,
}
/// 정렬, 디렉터리 우선, `..` 삽입을 한 번만 구현한다. `parent`는 `..` 항목으로 쓸 값이다.
pub fn finish_listing(mut entries: Vec<Entry>, sort: SortSpec, parent: Entry) -> Vec<Entry> {
    entries.sort_by_cached_key(|e| {
        let key = match sort.key {
            SortKey::Name | SortKey::Time => 0,
            SortKey::Size => e.size,
        };
        (
            key,
            if matches!(sort.key, SortKey::Time) {
                Some(std::cmp::Reverse(e.modified))
            } else {
                None
            },
            e.display.to_lowercase(),
            e.name.clone(),
        )
    });
    if sort.reverse {
        entries.reverse()
    }
    entries.sort_by_key(|e| !e.directory());
    entries.insert(0, parent);
    entries
}
/// 이름만 `..`인 합성 디렉터리. 알 수 없는 값은 센티넬로 채운다.
pub fn synthetic_dotdot() -> Entry {
    Entry {
        name: "..".into(),
        display: "..".into(),
        kind: EntryKind::Dir,
        size: 0,
        modified: None,
        mode: 0,
        is_exec: false,
        uid: Entry::UNKNOWN_ID,
        gid: Entry::UNKNOWN_ID,
        target: None,
    }
}
/// `..` 항목: 로컬은 부모의 실제 메타, 그 외는 합성 디렉터리.
pub fn dotdot(vfs: &dyn Vfs, dir: &Path) -> io::Result<Entry> {
    if vfs.kind() == VfsKind::Local {
        let mut e = vfs.stat(dir.parent().unwrap_or(dir))?;
        e.name = "..".into();
        e.display = "..".into();
        Ok(e)
    } else {
        Ok(synthetic_dotdot())
    }
}
/// 로컬 전용 기능을 막을 때 상태 줄에 보일 메시지.
pub mod msg {
    use super::VfsKind;
    pub const SHELL: &str =
        "압축/원격 위치에서는 명령을 실행할 수 없습니다. 로컬 패널로 이동하세요";
    pub const FIND: &str = "이 위치에서는 검색할 수 없습니다(로컬 디렉터리 전용)";
    pub const EDIT: &str = "압축 파일 안의 파일은 편집할 수 없습니다. 복사한 뒤 편집하세요";
    pub const ENTER_FILE: &str = "복사하거나 F3으로 보세요";
    pub const TOO_BIG: &str = "파일이 너무 커서 볼 수 없습니다. 복사한 뒤 여세요";
    pub const NOT_CONNECTED: &str = "이 기능은 아직 연결되지 않았습니다";
    pub const COPY_TO_ARCHIVE: &str = "압축 파일 안으로는 복사할 수 없습니다";
    /// P2d부터 원격↔원격 복사·이동이 허용되어 쓰이지 않는다(기존 테스트의 참조를 위해 남긴다).
    pub const REMOTE_TO_REMOTE: &str =
        "원격 위치끼리는 복사할 수 없습니다. 로컬 패널을 거쳐 복사하세요";
    pub const COPY_TO_READONLY: &str = "이 위치로는 복사할 수 없습니다(읽기 전용)";
    pub fn readonly(kind: VfsKind) -> &'static str {
        match kind {
            VfsKind::Archive => crate::i18n::pick(
                "압축 파일 안에서는 변경할 수 없습니다(읽기 전용)",
                "Archive contents are read-only",
            ),
            VfsKind::Remote => crate::i18n::pick("읽기 전용 연결입니다", "Read-only connection"),
            _ => crate::i18n::pick(
                "이 위치에서는 변경할 수 없습니다(읽기 전용)",
                "Read-only location",
            ),
        }
    }
    pub fn no_move(kind: VfsKind) -> &'static str {
        match kind {
            VfsKind::Archive => crate::i18n::pick(
                "압축 파일 안의 항목은 이동할 수 없습니다. 복사를 사용하세요",
                "Cannot move archive entries. Use Copy.",
            ),
            _ => crate::i18n::pick(
                "이 위치의 항목은 이동할 수 없습니다(읽기 전용). 복사를 사용하세요",
                "Cannot move from a read-only location. Use Copy.",
            ),
        }
    }
}
/// 복사·이동을 시작하기 전에 허용 조합 표(P2b-01 §3)를 검사한다.
pub fn copy_guard(src: &VfsRef, dst: &VfsRef, is_move: bool) -> Result<(), &'static str> {
    let (s, d) = (src.kind(), dst.kind());
    if d == VfsKind::Archive {
        return Err(crate::i18n::message(msg::COPY_TO_ARCHIVE));
    }
    // 원격↔원격(P2d): 같은 연결 안의 이동은 서버 쪽 이름 변경, 그 외에는 로컬을 거치지 않는
    // 스트리밍 중계(읽기 → 쓰기)로 복사하고, 이동은 복사가 모두 성공한 항목만 원본을 지운다.
    if !dst.caps().write {
        return Err(crate::i18n::message(msg::COPY_TO_READONLY));
    }
    if is_move && !src.caps().remove {
        return Err(msg::no_move(s));
    }
    Ok(())
}
