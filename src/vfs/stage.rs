//! 압축·원격 파일을 외부 뷰어에 넘기기 위한 임시 스테이징 디렉터리.
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
/// 보기용으로 꺼낼 수 있는 최대 크기(B2에서 `[archive]` 설정으로 옮긴다).
pub const VIEW_MAX_BYTES: u64 = 64 << 20;
static COUNTER: AtomicU64 = AtomicU64::new(0);
/// `sel-<pid>-<n>` 형식의 0700 디렉터리. 버려질 때 통째로 삭제한다.
#[derive(Debug)]
pub struct StageDir {
    path: PathBuf,
}
/// `$XDG_RUNTIME_DIR`, `$TMPDIR`, 운영체제 임시 폴더 순으로 선택한다.
pub fn base_dir() -> PathBuf {
    [
        std::env::var_os("XDG_RUNTIME_DIR"),
        std::env::var_os("TMPDIR"),
    ]
    .into_iter()
    .flatten()
    .map(PathBuf::from)
    .find(|p| p.is_dir())
    .unwrap_or_else(std::env::temp_dir)
}
impl StageDir {
    pub fn create() -> io::Result<Self> {
        Self::create_in(&base_dir())
    }
    pub fn create_in(base: &Path) -> io::Result<Self> {
        let pid = std::process::id();
        for _ in 0..100 {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("sel-{pid}-{n}"));
            match crate::fs::platform::directory(0o700).create(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other(crate::i18n::pick(
            "임시 디렉터리를 만들 수 없습니다",
            "Cannot create temporary directory",
        )))
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// 지우지 않고 보존한다. 시작 때의 낡은 디렉터리 정리(`cleanup_stale`) 대상이 되지 않도록
    /// `sel-keep-<pid>-<n>`으로 이름을 바꾸고 새 경로를 돌려준다(바꾸지 못하면 원래 경로).
    pub fn keep(self) -> PathBuf {
        let this = std::mem::ManuallyDrop::new(self);
        let name = this.path.file_name().unwrap_or_default().to_string_lossy();
        let kept = this
            .path
            .with_file_name(format!("sel-keep-{}", name.trim_start_matches("sel-")));
        match fs::rename(&this.path, &kept) {
            Ok(()) => kept,
            Err(_) => this.path.clone(),
        }
    }
}
impl Drop for StageDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
#[cfg(windows)]
pub fn cleanup_stale(_: &Path) -> usize {
    0
}
#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // /proc이 없는 환경에서는 판단할 수 없으므로 살아 있는 것으로 보고 건드리지 않는다.
    !Path::new("/proc/self").exists() || Path::new("/proc").join(pid.to_string()).exists()
}
/// 시작할 때 한 번 호출한다. 내 소유이면서 PID가 죽은 `sel-*` 디렉터리만 지운다.
/// 지운 개수를 돌려준다.
#[cfg(unix)]
pub fn cleanup_stale(base: &Path) -> usize {
    let Ok(me) = fs::metadata("/proc/self").map(|m| m.uid()).or_else(|_| {
        fs::metadata(base).map(|m| m.uid()) // /proc이 없으면 아래 alive()가 항상 true다
    }) else {
        return 0;
    };
    let Ok(items) = fs::read_dir(base) else {
        return 0;
    };
    let mut removed = 0;
    for item in items.flatten() {
        let name = item.file_name();
        let Some(rest) = name.to_str().and_then(|n| n.strip_prefix("sel-")) else {
            continue;
        };
        let Some((pid, n)) = rest.split_once('-') else {
            continue;
        };
        let (Ok(pid), Ok(_)) = (pid.parse::<u32>(), n.parse::<u64>()) else {
            continue;
        };
        let path = item.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_dir() || meta.uid() != me || alive(pid) {
            continue;
        }
        if fs::remove_dir_all(&path).is_ok() {
            removed += 1
        }
    }
    removed
}
