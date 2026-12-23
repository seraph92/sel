mod content;
pub mod matcher;

use crate::event::AppEvent;
use matcher::Matcher;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum FindMode {
    #[default]
    Name,
    Content,
}
#[derive(Clone, Debug)]
pub struct FindSpec {
    pub root: PathBuf,
    pub query: String,
    pub mode: FindMode,
    pub include_hidden: bool,
    pub exclude_dirs: Vec<String>,
    pub max_results: usize,
    pub content_max_bytes: u64,
}
#[derive(Debug)]
pub enum FindEvent {
    Binary,
    Hit {
        rel: PathBuf,
        is_dir: bool,
        line: Option<(u64, String)>,
    },
    Progress {
        scanned: u64,
    },
    Finished {
        scanned: u64,
        hits: u64,
        truncated: bool,
    },
    Error {
        path: PathBuf,
        message: String,
    },
    Batch(Vec<FindEvent>),
}
pub struct FindHandle {
    cancel: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}
impl FindHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
    pub fn is_finished(&self) -> bool {
        self.thread.is_finished()
    }
}
impl Drop for FindHandle {
    fn drop(&mut self) {
        self.cancel()
    }
}
pub fn spawn(spec: FindSpec, tx: Sender<AppEvent>, id: u64) -> FindHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let thread = thread::spawn(move || {
        let mut worker = Worker {
            matcher: Matcher::new(&spec.query),
            spec,
            tx,
            id,
            flag,
            batch: vec![],
            last: Instant::now(),
            scanned: 0,
            hits: 0,
        };
        worker.walk();
    });
    FindHandle { cancel, thread }
}
struct Worker {
    matcher: Matcher,
    spec: FindSpec,
    tx: Sender<AppEvent>,
    id: u64,
    flag: Arc<AtomicBool>,
    batch: Vec<FindEvent>,
    last: Instant,
    scanned: u64,
    hits: usize,
}
impl Worker {
    fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }
    fn full(&self) -> bool {
        self.hits >= self.spec.max_results
    }
    fn send(&self, event: FindEvent) {
        if self.tx.send(AppEvent::Find { id: self.id, event }).is_err() {
            self.flag.store(true, Ordering::Relaxed)
        }
    }
    fn flush(&mut self) {
        self.batch.push(FindEvent::Progress {
            scanned: self.scanned,
        });
        let events = std::mem::take(&mut self.batch);
        self.send(FindEvent::Batch(events));
        self.last = Instant::now();
    }
    fn checkpoint(&mut self) {
        if self.batch.len() >= 100 || self.last.elapsed() >= Duration::from_millis(50) {
            self.flush()
        }
    }
    fn error(&mut self, path: PathBuf, e: std::io::Error) {
        self.batch.push(FindEvent::Error {
            path,
            message: crate::error::describe(&e),
        });
        self.checkpoint()
    }
    fn hit(&mut self, rel: PathBuf, is_dir: bool, line: Option<(u64, String)>) {
        self.hits += 1;
        self.batch.push(FindEvent::Hit { rel, is_dir, line });
        self.checkpoint();
    }
    fn walk(&mut self) {
        let paths = self.spec.query.contains('/');
        let mut stack = vec![PathBuf::new()];
        while let Some(dir) = stack.pop() {
            if self.cancelled() {
                return;
            }
            if self.full() {
                break;
            }
            let items = match fs::read_dir(self.spec.root.join(&dir)) {
                Ok(list) => list,
                Err(e) => {
                    self.error(dir, e);
                    continue;
                }
            };
            for item in items {
                if self.cancelled() {
                    return;
                }
                if self.full() {
                    break;
                }
                self.checkpoint();
                let item = match item {
                    Ok(v) => v,
                    Err(e) => {
                        self.error(dir.clone(), e);
                        continue;
                    }
                };
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    let meta = match item.metadata() {
                        Ok(m) => m,
                        Err(e) => {
                            self.error(dir.join(item.file_name()), e);
                            continue;
                        }
                    };
                    let attrs = meta.file_attributes();
                    if attrs & 0x400 != 0 || !self.spec.include_hidden && attrs & 2 != 0 {
                        continue;
                    }
                }
                let name = item.file_name();
                if !self.spec.include_hidden && name.as_encoded_bytes().starts_with(b".") {
                    continue;
                }
                self.scanned += 1;
                let rel = dir.join(&name);
                let kind = match item.file_type() {
                    Ok(v) => v,
                    Err(e) => {
                        self.error(rel, e);
                        continue;
                    }
                };
                if kind.is_dir() && !self.spec.exclude_dirs.iter().any(|n| name == n.as_str()) {
                    stack.push(rel.clone())
                }
                if self.spec.mode == FindMode::Name {
                    let target = if paths { rel.as_os_str() } else { &name };
                    if self.matcher.is_match(&target.to_string_lossy()) {
                        self.hit(rel, kind.is_dir(), None)
                    }
                } else if kind.is_file()
                    && let Err(e) = self.content(&rel)
                {
                    self.error(rel, e)
                }
            }
        }
        if !self.cancelled() {
            self.flush();
            self.send(FindEvent::Finished {
                scanned: self.scanned,
                hits: self.hits as u64,
                truncated: self.full(),
            });
        }
    }
}
