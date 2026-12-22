//! 압축 원본의 복사(=해제). 계획 단계에서 아카이브 순서 목록을 만들고
//! `Vfs::read_batch` 한 번으로 모든 파일을 받아 콜백 안에서 대상 파일을 쓴다.
use super::*;
use crate::vfs::CreateOpts;
use plan::Meta;
use std::io::{Read, Write};

struct Task {
    src: PathBuf,
    dst: PathBuf,
    entry: Entry,
    /// 이 작업이 만들 수 있는 가장 바깥 디렉터리(정규화됨). 모든 대상은 이 아래여야 한다.
    root: PathBuf,
}

impl Worker {
    /// 대상 경로의 부모가 실제로 `root` 아래의 디렉터리인지 확인한다(심볼릭 링크 탈출 방어).
    fn inside(&self, dst: &Path, root: &Path) -> io::Result<()> {
        let parent = dst.parent().ok_or_else(|| {
            invalid(crate::i18n::pick(
                "잘못된 대상입니다",
                "Invalid destination",
            ))
        })?;
        if self.vfs.dst.canonical(parent)?.starts_with(root) {
            Ok(())
        } else {
            Err(invalid(crate::i18n::pick(
                "대상 경로가 목적지 밖을 가리켜 해제하지 않았습니다",
                "Skipped extraction outside the destination",
            )))
        }
    }
    pub(super) fn extract(&mut self, jobs: Vec<(Node, PathBuf)>) -> io::Result<()> {
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        let mut tasks = vec![];
        let mut dirs: Vec<(PathBuf, u32)> = vec![];
        for (node, dst) in &jobs {
            let parent = dst.parent().ok_or_else(|| {
                invalid(crate::i18n::pick(
                    "잘못된 대상입니다",
                    "Invalid destination",
                ))
            })?;
            let root = dstv.canonical(parent)?;
            self.prepare(node, dst, &root, &mut tasks, &mut dirs)?;
        }
        let items: Vec<PathBuf> = tasks.iter().map(|t| t.src.clone()).collect();
        let token = self.token.clone();
        srcv.read_batch(&items, &token, &mut |i, reader| {
            self.extract_one(&tasks[i], reader)
        })?;
        // 디렉터리 권한은 내용을 다 채운 뒤 안쪽부터 적용한다.
        for (dir, mode) in dirs.iter().rev() {
            let _ = dstv.set_mode(dir, *mode);
        }
        Ok(())
    }
    fn prepare(
        &mut self,
        node: &Node,
        dst: &Path,
        root: &Path,
        tasks: &mut Vec<Task>,
        dirs: &mut Vec<(PathBuf, u32)>,
    ) -> io::Result<()> {
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        let m = &node.meta;
        self.check()?;
        if m.is_symlink() || (!m.is_dir() && !m.is_file()) {
            // 링크·특수 항목은 해제하지 않고 요약에 센다.
            self.summary.skipped += 1;
            self.summary.links += 1;
            return Ok(());
        }
        if m.is_file() {
            let ok = self.attempt(&node.path, |_| srcv.check_readable(&node.path))?;
            if ok.is_some() {
                tasks.push(Task {
                    src: node.path.clone(),
                    dst: dst.to_owned(),
                    entry: m.entry.clone(),
                    root: root.to_owned(),
                });
            }
            return Ok(());
        }
        let created = self.attempt(dst, |w| {
            w.inside(dst, root)?;
            match existing(&dstv, dst)? {
                Some(e) if e.is_dir() => Ok(false),
                // 심볼릭 링크는 따라가지 않는다. 종류가 다르면 거절한다.
                Some(_) => Err(invalid(crate::i18n::pick(
                    "종류가 달라 덮어쓸 수 없습니다",
                    "Cannot overwrite a different file type",
                ))),
                None => {
                    dstv.mkdir(dst, 0o777)?;
                    Ok(true)
                }
            }
        })?;
        let Some(created) = created else {
            return Ok(());
        };
        for child in &node.children {
            let name = child
                .path
                .file_name()
                .ok_or_else(|| invalid(crate::i18n::pick("잘못된 이름", "Invalid name")))?;
            self.prepare(child, &dst.join(name), root, tasks, dirs)?;
        }
        if created {
            let mode = m.entry.mode & 0o777;
            dirs.push((dst.to_owned(), if mode == 0 { 0o755 } else { mode }));
        }
        self.summary.success += 1;
        Ok(())
    }
    fn extract_one(&mut self, t: &Task, reader: &mut dyn Read) -> io::Result<()> {
        self.check()?;
        self.progress(&t.src, false);
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        let node = Node {
            path: t.src.clone(),
            meta: Meta {
                entry: t.entry.clone(),
                id: None,
            },
            children: vec![],
            complete: true,
            count: 1,
            bytes: t.entry.size,
        };
        let mut dst = t.dst.clone();
        let approved = match self.attempt(&t.src, |w| w.conflict(&node, &mut dst))? {
            None => return Ok(()),
            Some(copy::Target::Skip) => {
                self.summary.skipped += 1;
                return Ok(());
            }
            Some(target) => target,
        };
        let limits = srcv.limits();
        let mode = t.entry.mode & 0o777;
        let opts = CreateOpts {
            mode: if mode == 0 { 0o644 } else { mode },
            mtime: t.entry.modified,
        };
        let before = self.bytes;
        let mut fatal = false;
        let result = (|| -> io::Result<()> {
            self.inside(&dst, &t.root)?;
            let mut writer = dstv.create(&dst, opts)?;
            let mut buf = vec![0; 256 * 1024];
            let mut file_bytes = 0u64;
            loop {
                self.check()?;
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                file_bytes += n as u64;
                self.bytes += n as u64;
                if let Some(l) = limits {
                    if file_bytes > l.max_file_bytes {
                        return Err(io::Error::other(crate::localized!(
                            format,
                            "파일 하나의 해제 상한({})을 넘어 중단했습니다",
                            "Per-file extraction limit exceeded ({})",
                            crate::archive::human(l.max_file_bytes)
                        )));
                    }
                    if self.bytes > l.max_extract_bytes {
                        fatal = true;
                        return Err(io::Error::other(crate::localized!(
                            format,
                            "해제 총량 상한({})을 넘어 작업을 중단했습니다",
                            "Total extraction limit exceeded ({})",
                            crate::archive::human(l.max_extract_bytes)
                        )));
                    }
                }
                writer.write_all(&buf[..n])?;
                self.progress(&t.src, false);
            }
            writer.prepare()?;
            self.check()?;
            approved.verify(&dstv, &dst)?;
            // 쓰다 만 파일은 `writer`가 버려질 때 지워진다.
            writer.commit()
        })();
        match result {
            Ok(()) => self.summary.success += 1,
            Err(e) => {
                self.bytes = before;
                if fatal {
                    return Err(e);
                }
                self.check()?;
                if !self.ignore
                    && let JobReply::SkipAllErrors = self.ask(JobEvent::AskError {
                        path: t.src.clone(),
                        error: crate::error::describe(&e),
                    })?
                {
                    self.ignore = true
                }
                self.summary.failed += 1;
            }
        }
        Ok(())
    }
}
