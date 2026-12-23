//! 로컬 파일시스템 VFS. 목록·메타 조회는 `fs::listing`의 기존 경로를 그대로 쓴다.
use super::*;
use crate::fs::listing;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::{ffi::OsString, fs};
pub struct LocalVfs;
/// 대상 이름 옆의 임시 파일 경로(`.이름.sel-part`).
pub fn partial_path(dst: &Path) -> io::Result<PathBuf> {
    let mut name = OsString::from(".");
    name.push(dst.file_name().ok_or_else(|| {
        io::Error::other(crate::i18n::pick(
            "파일 이름이 필요합니다",
            "Filename required",
        ))
    })?);
    name.push(".sel-part");
    Ok(dst.with_file_name(name))
}
fn name_of(path: &Path) -> OsString {
    path.file_name().unwrap_or(path.as_os_str()).to_owned()
}
struct LocalWriter {
    file: fs::File,
    partial: PathBuf,
    dst: PathBuf,
    opts: CreateOpts,
    committed: bool,
}
impl Write for LocalWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.file.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
impl Writer for LocalWriter {
    fn prepare(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        if self.opts.mode & 0o7777 != 0 {
            self.file
                .set_permissions(fs::Permissions::from_mode(self.opts.mode & 0o7777))?;
        }
        if let Some(t) = self.opts.mtime {
            self.file.set_modified(t)?;
        }
        self.file.sync_all()
    }
    fn commit(mut self: Box<Self>) -> io::Result<()> {
        fs::rename(&self.partial, &self.dst)?;
        self.committed = true;
        Ok(())
    }
}
impl Drop for LocalWriter {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.partial);
        }
    }
}
impl Vfs for LocalVfs {
    fn id(&self) -> VfsId {
        VfsId(0)
    }
    fn kind(&self) -> VfsKind {
        VfsKind::Local
    }
    fn caps(&self) -> Caps {
        Caps::ALL
    }
    fn label(&self, path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }
    fn list(&self, dir: &Path, cancel: &Cancel) -> io::Result<ListOut> {
        Ok(ListOut {
            entries: listing::read_entries(dir, true, Some(cancel))?,
            note: None,
        })
    }
    fn stat(&self, path: &Path) -> io::Result<Entry> {
        listing::entry(path, name_of(path))
    }
    fn stat_follow(&self, path: &Path) -> io::Result<Entry> {
        Ok(listing::build(path, name_of(path), &fs::metadata(path)?))
    }
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        crate::fs::platform::canonical(path)
    }
    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(fs::File::open(path)?))
    }
    fn create(&self, path: &Path, opts: CreateOpts) -> io::Result<Box<dyn Writer>> {
        let partial = partial_path(path)?;
        let file = fs::File::create_new(&partial)?;
        Ok(Box::new(LocalWriter {
            file,
            partial,
            dst: path.to_owned(),
            opts,
            committed: false,
        }))
    }
    fn mkdir(&self, path: &Path, mode: u32) -> io::Result<()> {
        crate::fs::platform::directory(mode).create(path)
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileTypeExt;
            if path.symlink_metadata()?.file_type().is_symlink_dir() {
                return fs::remove_dir(path);
            }
        }
        fs::remove_file(path)
    }
    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
    fn readlink(&self, path: &Path) -> io::Result<PathBuf> {
        fs::read_link(path)
    }
    fn symlink(&self, target: &Path, link: &Path) -> io::Result<()> {
        #[cfg(unix)]
        {
            symlink(target, link)
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            if link
                .parent()
                .is_some_and(|parent| parent.join(target).is_dir())
            {
                symlink_dir(target, link)
            } else {
                symlink_file(target, link)
            }
        }
    }
    fn stat_id(&self, path: &Path) -> io::Result<(Entry, Option<FileId>)> {
        let m = fs::symlink_metadata(path)?;
        Ok((
            listing::build(path, name_of(path), &m),
            #[cfg(unix)]
            Some((m.dev(), m.ino())),
            #[cfg(windows)]
            None,
        ))
    }
    fn set_mode(&self, path: &Path, mode: u32) -> io::Result<()> {
        #[cfg(unix)]
        {
            fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
        }
        #[cfg(windows)]
        {
            let _ = (path, mode);
            Ok(())
        }
    }
    fn home(&self) -> PathBuf {
        std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"))
    }
}
