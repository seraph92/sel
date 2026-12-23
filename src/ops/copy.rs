use super::*;
use crate::vfs::{CreateOpts, local::partial_path, stage::VIEW_MAX_BYTES};
use plan::{Meta, same};
use std::io::{Read, Write};
/// 이동 방식. 같은 VFS 안이면 이름 변경, 다른 VFS 사이면 복사한 뒤 원본 삭제.
#[derive(Clone, Copy)]
pub(super) enum Move<'a> {
    No,
    Rename(&'a dyn mv::Renamer),
    CopyDelete,
}
struct Partial {
    vfs: VfsRef,
    path: PathBuf,
}
impl Partial {
    fn disarm(&mut self) {
        self.path.clear()
    }
}
impl Drop for Partial {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = self.vfs.remove_file(&self.path);
        }
    }
}
// 확인을 기다리거나 복사하는 동안 다른 프로세스가 대상을 교체할 수 있다.
pub(super) enum Target {
    New,
    Existing(Meta),
    Skip,
}
impl Target {
    pub(super) fn verify(&self, vfs: &VfsRef, path: &Path) -> io::Result<()> {
        match (self, existing(vfs, path)?) {
            (Self::New, None) => Ok(()),
            (Self::Existing(old), Some(now))
                if same(old, &now)
                    && old.modified() == now.modified()
                    && old.len() == now.len() =>
            {
                Ok(())
            }
            _ => Err(invalid(crate::i18n::pick(
                "확인 후 대상이 변경되었습니다. 작업을 다시 시작하세요",
                "Destination changed after confirmation. Retry the operation.",
            ))),
        }
    }
}
const TOO_BIG_EDIT: &str = "파일이 너무 커서 편집할 수 없습니다([remote] edit_max_bytes 상한)";
/// 식별자가 없는 VFS(원격)에서는 크기·시각이 같아도 다른 위치일 수 있으므로 경로로 확인한다.
fn same_place(vfs: &VfsRef, a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    matches!((vfs.canonical(a), vfs.canonical(b)), (Ok(x), Ok(y)) if x == y)
}
impl Worker {
    pub(super) fn conflict(&mut self, node: &Node, dst: &mut PathBuf) -> io::Result<Target> {
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        loop {
            let Some(m) = existing(&dstv, dst)? else {
                return Ok(Target::New);
            };
            if srcv.id == dstv.id
                && same(&node.meta, &m)
                && (node.meta.id.is_some() || same_place(&srcv, &node.path, dst))
            {
                return Err(invalid(crate::i18n::pick(
                    "원본과 대상이 같은 파일입니다",
                    "Source and destination are the same file",
                )));
            }
            // 압축 원본의 파일이 기존 심볼릭 링크를 만나면 링크를 따라가지 않고 링크 자체를 교체한다.
            let replace_link = srcv.kind() == crate::vfs::VfsKind::Archive
                && m.is_symlink()
                && node.meta.is_file();
            if !replace_link && !m.same_type(&node.meta) {
                return Err(invalid(crate::i18n::pick(
                    "종류가 달라 덮어쓸 수 없습니다",
                    "Cannot overwrite a different file type",
                )));
            }
            if m.is_dir() {
                return Ok(Target::Existing(m));
            }
            if let Some(yes) = self.overwrite {
                return Ok(if yes {
                    Target::Existing(m)
                } else {
                    Target::Skip
                });
            }
            match self.ask(JobEvent::AskConflict {
                src: node.path.clone(),
                dst: dst.clone(),
                src_meta: (&node.meta.entry).into(),
                dst_meta: (&m.entry).into(),
            })? {
                JobReply::Overwrite => return Ok(Target::Existing(m)),
                JobReply::OverwriteAll => {
                    self.overwrite = Some(true);
                    return Ok(Target::Existing(m));
                }
                JobReply::SkipAll => {
                    self.overwrite = Some(false);
                    return Ok(Target::Skip);
                }
                JobReply::Rename(name) if valid_name(&name) => {
                    dst.set_file_name(name);
                }
                _ => return Ok(Target::Skip),
            }
        }
    }
    /// 원본을 읽어 대상에 쓴다. `before_commit`은 확정 직전에 호출한다.
    fn copy_stream(
        &mut self,
        src: &Path,
        dst: &Path,
        opts: CreateOpts,
        progress_path: &Path,
        before_commit: &mut dyn FnMut(&Self) -> io::Result<()>,
    ) -> io::Result<()> {
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        let mut reader = srcv.open_read(src)?;
        let mut writer = dstv.create(dst, opts)?;
        let mut buf = vec![0; 1024 * 1024];
        loop {
            self.check()?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            self.bytes += n as u64;
            self.progress(progress_path, false);
        }
        writer.prepare()?;
        self.check()?;
        before_commit(self)?;
        writer.commit()
    }
    fn copy_leaf(&mut self, node: &Node, dst: &Path, approved: &Target) -> io::Result<()> {
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        if node.meta.is_symlink() {
            let path = partial_path(dst)?;
            dstv.symlink(&srcv.readlink(&node.path)?, &path)?;
            let mut guard = Partial {
                vfs: dstv.clone(),
                path,
            };
            self.check()?;
            approved.verify(&dstv, dst)?;
            dstv.rename(&guard.path, dst)?;
            guard.disarm();
            return Ok(());
        }
        // 원본이 열린 뒤에 바뀌지 않았는지 확인한다.
        let local = srcv.is_local() && dstv.is_local();
        let mode = node.meta.entry.mode;
        let opts = CreateOpts {
            // 로컬↔로컬은 모든 비트를 보존한다. 그 외에는 setuid 등을 제거한다.
            mode: if local {
                mode & 0o7777
            } else if mode & 0o777 == 0 {
                0o644
            } else {
                mode & 0o777
            },
            mtime: node.meta.modified(),
        };
        let (entry, id) = srcv.stat_id(&node.path)?;
        if !same(&node.meta, &Meta { entry, id }) {
            return Err(invalid(crate::i18n::pick(
                "원본이 변경되었습니다",
                "Source changed",
            )));
        }
        self.copy_stream(&node.path, dst, opts, &node.path, &mut |w| {
            approved.verify(&w.vfs.dst, dst)
        })
    }
    /// 보기용 임시 파일로 꺼낸다. 충돌 확인 없이 `dest`에 쓴다.
    /// `edit_max`가 있으면 편집용(상한이 설정값이고 서버 쪽 상태를 알린다).
    pub(super) fn stage(
        &mut self,
        src: &Path,
        dest: &Path,
        edit_max: Option<u64>,
    ) -> io::Result<()> {
        let entry = self.vfs.src.stat_follow(src)?;
        if entry.directory() {
            return Err(invalid(crate::i18n::pick(
                "폴더는 보기용으로 꺼낼 수 없습니다",
                "Cannot extract a directory for viewing",
            )));
        }
        let view_max = edit_max.unwrap_or_else(|| {
            self.vfs
                .src
                .limits()
                .map_or(VIEW_MAX_BYTES, |l| l.view_max_bytes)
        });
        if entry.size > view_max {
            return Err(invalid(if edit_max.is_some() {
                crate::i18n::message(TOO_BIG_EDIT)
            } else {
                crate::i18n::message(crate::vfs::msg::TOO_BIG)
            }));
        }
        if edit_max.is_some() {
            self.send(JobEvent::Fetched {
                modified: entry.modified,
                size: entry.size,
            });
        }
        self.send(JobEvent::Planned {
            files: 1,
            dirs: 0,
            bytes: entry.size,
        });
        let opts = CreateOpts {
            mode: 0o600,
            mtime: None,
        };
        let done = self.attempt(src, |w| {
            w.bytes = 0;
            if let Some(max) = edit_max {
                // 꺼내는 동안 서버의 파일이 커졌을 때를 대비해 읽는 양도 제한한다.
                w.copy_limited(src, dest, opts, max)
            } else {
                w.copy_stream(src, dest, opts, src, &mut |_| Ok(()))
            }
        })?;
        if done.is_some() {
            self.summary.success += 1
        }
        Ok(())
    }
    fn copy_limited(
        &mut self,
        src: &Path,
        dst: &Path,
        opts: CreateOpts,
        max: u64,
    ) -> io::Result<()> {
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        let mut reader = srcv.open_read(src)?;
        let mut writer = dstv.create(dst, opts)?;
        let mut buf = vec![0; 1024 * 1024];
        let mut total = 0u64;
        loop {
            self.check()?;
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > max {
                return Err(invalid(crate::i18n::message(TOO_BIG_EDIT)));
            }
            writer.write_all(&buf[..n])?;
            self.bytes += n as u64;
            self.progress(src, false);
        }
        writer.prepare()?;
        self.check()?;
        writer.commit()
    }
    /// 편집한 임시 파일을 원격에 올린다. 대상이 이미 있어도 묻지 않고 원자적으로 교체하며
    /// 기존 권한을 유지한다(저장 직전 충돌 확인은 앱이 이미 마쳤다).
    pub(super) fn save(&mut self, src: &Path, dest: &Path) -> io::Result<()> {
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        let size = srcv.stat_follow(src)?.size;
        self.send(JobEvent::Planned {
            files: 1,
            dirs: 0,
            bytes: size,
        });
        // 링크를 거쳐 열었다면 링크가 아니라 실제 파일을 교체한다.
        let target = dstv.canonical(dest).unwrap_or_else(|_| dest.to_owned());
        let done = self.attempt(&target, |w| {
            let mode = match dstv.stat_follow(&target) {
                Ok(e) if e.mode & 0o777 != 0 => e.mode & 0o777,
                Ok(_) => 0o644,
                Err(e) if e.kind() == io::ErrorKind::NotFound => 0o644,
                Err(e) => return Err(e),
            };
            w.bytes = 0;
            let opts = CreateOpts { mode, mtime: None };
            w.copy_stream(src, &target, opts, &target, &mut |_| Ok(()))
        })?;
        if done.is_some() {
            self.summary.success += 1
        }
        Ok(())
    }
    pub(super) fn transfer(&mut self, node: &Node, target: &Path, how: Move) -> io::Result<bool> {
        self.check()?;
        let (srcv, dstv) = (self.vfs.src.clone(), self.vfs.dst.clone());
        let path = &node.path;
        self.progress(path, false);
        let m = &node.meta;
        let moving = !matches!(how, Move::No);
        if !m.is_dir() && !m.is_file() && !m.is_symlink() && !moving {
            self.summary.skipped += 1;
            return Ok(false);
        }
        // 링크는 로컬↔로컬에서만 다시 만든다. 그 외 조합은 건너뛰고 요약에 센다.
        if m.is_symlink()
            && !(srcv.is_local() && dstv.is_local())
            && !matches!(how, Move::Rename(_))
        {
            self.summary.skipped += 1;
            self.summary.links += 1;
            return Ok(false);
        }
        let mut dst = target.to_owned();
        let approved = match self.attempt(path, |w| {
            let (entry, id) = srcv.stat_id(path)?;
            if !same(m, &Meta { entry, id }) {
                return Err(invalid(crate::i18n::pick(
                    "원본이 변경되었습니다",
                    "Source changed",
                )));
            }
            w.conflict(node, &mut dst)
        })? {
            None => return Ok(false),
            Some(Target::Skip) => {
                self.summary.skipped += node.count;
                return Ok(false);
            }
            Some(target) => target,
        };
        if let Move::Rename(r) = how
            && node.complete
            && !(m.is_dir() && dstv.stat_follow(&dst).is_ok_and(|e| e.directory()))
        {
            match self.attempt(path, |_| {
                approved.verify(&dstv, &dst)?;
                match r.rename(path, &dst) {
                    Ok(()) => Ok(true),
                    Err(e) if e.kind() == io::ErrorKind::CrossesDevices => Ok(false),
                    Err(e) => Err(e),
                }
            })? {
                Some(true) => {
                    self.summary.success += node.count;
                    self.bytes += node.bytes;
                    return Ok(true);
                }
                None => return Ok(false),
                Some(false) => (),
            }
        }
        if m.is_dir() {
            let Some(created) = self.attempt(&dst, |_| {
                approved.verify(&dstv, &dst)?;
                if let Some(meta) = existing(&dstv, &dst)? {
                    if !meta.is_dir() {
                        return Err(invalid(crate::i18n::pick(
                            "대상 폴더가 변경되었습니다",
                            "Destination directory changed",
                        )));
                    }
                    Ok(false)
                } else {
                    dstv.mkdir(&dst, 0o777)?;
                    Ok(true)
                }
            })?
            else {
                return Ok(false);
            };
            let mut ok = node.complete;
            for child in &node.children {
                ok &= self.transfer(child, &dst.join(child.path.file_name().unwrap()), how)?;
            }
            if created {
                let mode = m.entry.mode;
                let local = srcv.is_local() && dstv.is_local();
                let applied = self.attempt(&dst, |_| match dstv.set_mode(&dst, mode) {
                    // 권한을 바꿀 수 없는 VFS는 기본 권한으로 둔다(로컬은 항상 성공).
                    Err(e) if !local && e.kind() == io::ErrorKind::Unsupported => Ok(()),
                    other => other,
                })?;
                if applied.is_none() {
                    ok = false
                }
            }
            if !ok {
                return Ok(false);
            }
        } else if m.is_file() || m.is_symlink() {
            let before = self.bytes;
            if self
                .attempt(path, |w| {
                    w.bytes = before;
                    w.copy_leaf(node, &dst, &approved)
                })?
                .is_none()
            {
                self.bytes = before;
                return Ok(false);
            }
        } else {
            self.summary.skipped += 1;
            return Ok(false);
        }
        if moving
            && self
                .attempt(path, |_| {
                    let (entry, id) = srcv.stat_id(path)?;
                    if !same(m, &Meta { entry, id }) {
                        return Err(invalid(crate::i18n::pick(
                            "원본이 변경되었습니다",
                            "Source changed",
                        )));
                    }
                    if m.is_dir() {
                        srcv.remove_dir(path)
                    } else {
                        srcv.remove_file(path)
                    }
                })?
                .is_none()
        {
            return Ok(false);
        }
        self.summary.success += 1;
        Ok(true)
    }
}
