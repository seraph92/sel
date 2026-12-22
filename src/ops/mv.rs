use crate::vfs::VfsRef;
use std::{io, path::Path};
pub trait Renamer: Send + 'static {
    fn rename(&self, src: &Path, dst: &Path) -> io::Result<()>;
}
pub struct System;
impl Renamer for System {
    fn rename(&self, src: &Path, dst: &Path) -> io::Result<()> {
        std::fs::rename(src, dst)
    }
}
/// 같은 VFS 안의 이름 변경을 `Vfs::rename`으로 처리한다.
pub struct VfsRenamer(pub VfsRef);
impl Renamer for VfsRenamer {
    fn rename(&self, src: &Path, dst: &Path) -> io::Result<()> {
        self.0.rename(src, dst)
    }
}
