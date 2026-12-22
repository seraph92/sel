//! 테스트 전용 인메모리 VFS. 압축·원격 구현 전에 VFS 일반 경로를 검증하는 데 쓴다.
use sel::{
    fs::entry::{Entry, EntryKind},
    text::sanitize_display,
    vfs::*,
};
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};
#[derive(Clone)]
enum Node {
    Dir,
    File {
        data: Vec<u8>,
        /// 데이터와 다른 크기를 보고하고 싶을 때(큰 파일 거절 시험).
        size: Option<u64>,
        mode: u32,
        mtime: Option<SystemTime>,
    },
    Link(PathBuf),
}
pub struct Inner {
    id: u64,
    kind: VfsKind,
    label: String,
    caps: Mutex<Caps>,
    home: PathBuf,
    tree: Mutex<BTreeMap<PathBuf, Node>>,
    failing: Mutex<HashSet<PathBuf>>,
    note: Mutex<Option<String>>,
    /// 64 KiB 읽을 때마다 쉬는 시간(ms). 취소 시험용.
    pub slow_ms: AtomicU64,
    /// 쓰기 호출마다 쉬는 시간(ms). 쓰기 중 취소 시험용.
    pub slow_write_ms: AtomicU64,
    pub batch_calls: AtomicUsize,
    pub aborted_writers: AtomicUsize,
    pub committed_writers: AtomicUsize,
}
fn norm(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in path.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::ParentDir => {
                out.pop();
            }
            _ => (),
        }
    }
    out
}
fn name_of(path: &Path) -> std::ffi::OsString {
    path.file_name().unwrap_or(path.as_os_str()).to_owned()
}
impl MemVfs {
    pub fn new(kind: VfsKind, id: u64, label: &str) -> MemVfs {
        let me = Inner {
            id,
            kind,
            label: label.into(),
            caps: Mutex::new(match kind {
                VfsKind::Archive => Caps::default(),
                _ => Caps {
                    write: true,
                    remove: true,
                    rename: true,
                    mkdir: true,
                    exec: false,
                },
            }),
            home: "/home".into(),
            tree: Mutex::new(BTreeMap::from([(PathBuf::from("/"), Node::Dir)])),
            failing: Default::default(),
            note: Default::default(),
            slow_ms: AtomicU64::new(0),
            slow_write_ms: AtomicU64::new(0),
            batch_calls: AtomicUsize::new(0),
            aborted_writers: AtomicUsize::new(0),
            committed_writers: AtomicUsize::new(0),
        };
        me.add_dir("/home");
        MemVfs(Arc::new(me))
    }
    pub fn vref(&self) -> VfsRef {
        VfsRef::new(Arc::new(self.clone()))
    }
    pub fn location(&self, path: &str) -> Location {
        Location {
            vfs: self.vref(),
            path: path.into(),
        }
    }
}
/// 상태를 `Arc`로 공유하는 핸들. 쓰기 핸들이 원본을 잡아야 해서 필요하다.
#[derive(Clone)]
pub struct MemVfs(pub Arc<Inner>);
impl std::ops::Deref for MemVfs {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}
impl Inner {
    pub fn set_caps(&self, caps: Caps) {
        *self.caps.lock().unwrap() = caps
    }
    pub fn read_only(&self) {
        self.set_caps(Caps::default())
    }
    pub fn set_note(&self, note: &str) {
        *self.note.lock().unwrap() = Some(note.into())
    }
    pub fn fail_reads_of(&self, path: &str) {
        self.failing.lock().unwrap().insert(norm(Path::new(path)));
    }
    pub fn add_dir(&self, path: &str) {
        let path = norm(Path::new(path));
        let mut t = self.tree.lock().unwrap();
        for a in path.ancestors() {
            t.entry(a.to_owned()).or_insert(Node::Dir);
        }
    }
    pub fn add_file(&self, path: &str, data: &[u8]) {
        self.add_file_with(path, data, 0o644, None, None)
    }
    pub fn add_file_with(
        &self,
        path: &str,
        data: &[u8],
        mode: u32,
        mtime: Option<SystemTime>,
        size: Option<u64>,
    ) {
        let path = norm(Path::new(path));
        self.add_dir(path.parent().unwrap().to_str().unwrap());
        self.tree.lock().unwrap().insert(
            path,
            Node::File {
                data: data.to_vec(),
                size,
                mode,
                mtime,
            },
        );
    }
    pub fn add_symlink(&self, path: &str, target: &str) {
        let path = norm(Path::new(path));
        self.add_dir(path.parent().unwrap().to_str().unwrap());
        self.tree
            .lock()
            .unwrap()
            .insert(path, Node::Link(target.into()));
    }
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        match self.tree.lock().unwrap().get(&norm(Path::new(path)))? {
            Node::File { data, .. } => Some(data.clone()),
            _ => None,
        }
    }
    pub fn meta(&self, path: &str) -> Option<(u32, Option<SystemTime>)> {
        match self.tree.lock().unwrap().get(&norm(Path::new(path)))? {
            Node::File { mode, mtime, .. } => Some((*mode, *mtime)),
            _ => None,
        }
    }
    pub fn exists(&self, path: &str) -> bool {
        self.tree
            .lock()
            .unwrap()
            .contains_key(&norm(Path::new(path)))
    }
    /// 트리의 모든 경로(디렉터리 포함). 임시 항목이 남았는지 확인할 때 쓴다.
    pub fn paths(&self) -> Vec<String> {
        self.tree
            .lock()
            .unwrap()
            .keys()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }
    fn entry(&self, t: &BTreeMap<PathBuf, Node>, path: &Path, follow: bool) -> io::Result<Entry> {
        let path = norm(path);
        let mut node = t
            .get(&path)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let mut target = None;
        let mut linked: Option<(bool, bool)> = None;
        if let Node::Link(to) = node {
            let resolved = t.get(&norm(&path.parent().unwrap().join(to)));
            linked = Some((matches!(resolved, Some(Node::Dir)), resolved.is_none()));
            target = Some(to.to_string_lossy().into_owned());
            if follow {
                node = resolved.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            }
        }
        let name = name_of(&path);
        let (kind, size, mode, modified) = match node {
            Node::Dir => (EntryKind::Dir, 0, 0o755, None),
            Node::File {
                data,
                size,
                mode,
                mtime,
            } => (
                EntryKind::File,
                size.unwrap_or(data.len() as u64),
                *mode,
                *mtime,
            ),
            Node::Link(_) => {
                let (target_is_dir, broken) = linked.unwrap();
                (
                    EntryKind::Symlink {
                        target_is_dir,
                        broken,
                    },
                    0,
                    0o777,
                    None,
                )
            }
        };
        Ok(Entry {
            display: sanitize_display(&name.to_string_lossy()),
            name,
            kind,
            size,
            modified,
            mode,
            is_exec: matches!(node, Node::File { .. }) && mode & 0o111 != 0,
            uid: Entry::UNKNOWN_ID,
            gid: Entry::UNKNOWN_ID,
            target: if follow { None } else { target },
        })
    }
}
struct MemReader {
    data: Vec<u8>,
    at: usize,
    delay: Duration,
}
impl Read for MemReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.delay.is_zero() {
            std::thread::sleep(self.delay)
        }
        let n = buf.len().min(self.data.len() - self.at).min(64 << 10);
        buf[..n].copy_from_slice(&self.data[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
struct MemWriter {
    vfs: Arc<Inner>,
    temp: PathBuf,
    dst: PathBuf,
    data: Vec<u8>,
    mode: u32,
    mtime: Option<SystemTime>,
    done: bool,
}
impl Write for MemWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let delay = self.vfs.slow_write_ms.load(Ordering::SeqCst);
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay))
        }
        self.data.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Writer for MemWriter {
    fn commit(mut self: Box<Self>) -> io::Result<()> {
        let mut t = self.vfs.tree.lock().unwrap();
        t.remove(&self.temp);
        t.insert(
            self.dst.clone(),
            Node::File {
                data: std::mem::take(&mut self.data),
                size: None,
                mode: if self.mode == 0 { 0o644 } else { self.mode },
                mtime: self.mtime,
            },
        );
        self.done = true;
        self.vfs.committed_writers.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
impl Drop for MemWriter {
    fn drop(&mut self) {
        if !self.done {
            self.vfs.tree.lock().unwrap().remove(&self.temp);
            self.vfs.aborted_writers.fetch_add(1, Ordering::SeqCst);
        }
    }
}
impl Vfs for MemVfs {
    fn id(&self) -> VfsId {
        VfsId(self.0.id)
    }
    fn kind(&self) -> VfsKind {
        self.0.kind
    }
    fn caps(&self) -> Caps {
        *self.0.caps.lock().unwrap()
    }
    fn label(&self, path: &Path) -> String {
        format!("{}:{}", self.0.label, path.display())
    }
    fn list(&self, dir: &Path, cancel: &Cancel) -> io::Result<ListOut> {
        let t = self.0.tree.lock().unwrap();
        let dir = norm(dir);
        match t.get(&dir) {
            Some(Node::Dir) => (),
            Some(_) => return Err(io::Error::from(io::ErrorKind::NotADirectory)),
            None => return Err(io::Error::from(io::ErrorKind::NotFound)),
        }
        let mut entries = vec![];
        for path in t.keys() {
            cancel.check()?;
            if path.parent() == Some(dir.as_path()) && *path != dir {
                entries.push(self.0.entry(&t, path, false)?)
            }
        }
        Ok(ListOut {
            entries,
            note: self.0.note.lock().unwrap().clone(),
        })
    }
    fn stat(&self, path: &Path) -> io::Result<Entry> {
        self.0.entry(&self.0.tree.lock().unwrap(), path, false)
    }
    fn stat_follow(&self, path: &Path) -> io::Result<Entry> {
        self.0.entry(&self.0.tree.lock().unwrap(), path, true)
    }
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        let path = norm(path);
        if self.0.tree.lock().unwrap().contains_key(&path) {
            Ok(path)
        } else {
            Err(io::Error::from(io::ErrorKind::NotFound))
        }
    }
    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        let path = norm(path);
        if self.0.failing.lock().unwrap().contains(&path) {
            return Err(io::Error::other("읽기 오류(시험용)"));
        }
        match self.0.tree.lock().unwrap().get(&path) {
            Some(Node::File { data, .. }) => Ok(Box::new(MemReader {
                data: data.clone(),
                at: 0,
                delay: Duration::from_millis(self.0.slow_ms.load(Ordering::SeqCst)),
            })),
            Some(_) => Err(io::Error::from(io::ErrorKind::IsADirectory)),
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }
    fn read_batch(
        &self,
        items: &[PathBuf],
        cancel: &Cancel,
        f: &mut dyn FnMut(usize, &mut dyn Read) -> io::Result<()>,
    ) -> io::Result<()> {
        self.0.batch_calls.fetch_add(1, Ordering::SeqCst);
        for (i, path) in items.iter().enumerate() {
            cancel.check()?;
            let mut r = self.open_read(path)?;
            f(i, &mut r)?;
        }
        Ok(())
    }
    fn create(&self, path: &Path, opts: CreateOpts) -> io::Result<Box<dyn Writer>> {
        if !self.caps().write {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let dst = norm(path);
        let parent = dst.parent().unwrap();
        let mut t = self.0.tree.lock().unwrap();
        if !matches!(t.get(parent), Some(Node::Dir)) {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        let mut temp_name = std::ffi::OsString::from(".");
        temp_name.push(name_of(&dst));
        temp_name.push(".mem-part");
        let temp = parent.join(temp_name);
        if t.contains_key(&temp) {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        t.insert(
            temp.clone(),
            Node::File {
                data: vec![],
                size: None,
                mode: 0,
                mtime: None,
            },
        );
        Ok(Box::new(MemWriter {
            vfs: self.0.clone(),
            temp,
            dst,
            data: vec![],
            mode: opts.mode,
            mtime: opts.mtime,
            done: false,
        }))
    }
    fn mkdir(&self, path: &Path, _mode: u32) -> io::Result<()> {
        if !self.caps().mkdir {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let path = norm(path);
        let mut t = self.0.tree.lock().unwrap();
        if t.contains_key(&path) {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        if !matches!(t.get(path.parent().unwrap()), Some(Node::Dir)) {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        t.insert(path, Node::Dir);
        Ok(())
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        if !self.caps().remove {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let mut t = self.0.tree.lock().unwrap();
        match t.get(&norm(path)) {
            Some(Node::Dir) => Err(io::Error::from(io::ErrorKind::IsADirectory)),
            Some(_) => {
                t.remove(&norm(path));
                Ok(())
            }
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }
    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        if !self.caps().remove {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let path = norm(path);
        let mut t = self.0.tree.lock().unwrap();
        if t.keys()
            .any(|p| p.parent() == Some(path.as_path()) && *p != path)
        {
            return Err(io::Error::from(io::ErrorKind::DirectoryNotEmpty));
        }
        match t.get(&path) {
            Some(Node::Dir) => {
                t.remove(&path);
                Ok(())
            }
            Some(_) => Err(io::Error::from(io::ErrorKind::NotADirectory)),
            None => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        if !self.caps().rename {
            return Err(io::Error::from(io::ErrorKind::Unsupported));
        }
        let (from, to) = (norm(from), norm(to));
        let mut t = self.0.tree.lock().unwrap();
        let node = t
            .remove(&from)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        t.insert(to, node);
        Ok(())
    }
    fn readlink(&self, path: &Path) -> io::Result<PathBuf> {
        match self.0.tree.lock().unwrap().get(&norm(path)) {
            Some(Node::Link(to)) => Ok(to.clone()),
            _ => Err(io::Error::from(io::ErrorKind::InvalidInput)),
        }
    }
    fn home(&self) -> PathBuf {
        self.0.home.clone()
    }
}
