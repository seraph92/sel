use super::*;
impl Worker {
    pub(super) fn remove(&mut self, node: &Node) -> io::Result<bool> {
        let mut ok = node.complete;
        for child in &node.children {
            ok &= self.remove(child)?
        }
        if !ok {
            return Ok(false);
        }
        let path = &node.path;
        self.progress(path, false);
        let src = self.vfs.src.clone();
        let removed = self
            .attempt(path, |_| {
                let (entry, id) = src.stat_id(path)?;
                if !plan::same(&node.meta, &plan::Meta { entry, id }) {
                    return Err(invalid(crate::i18n::pick(
                        "원본이 변경되었습니다",
                        "Source changed",
                    )));
                }
                if node.meta.is_dir() {
                    src.remove_dir(path)
                } else {
                    src.remove_file(path)
                }
            })?
            .is_some();
        if removed {
            self.summary.success += 1;
            self.bytes += node.bytes
        }
        Ok(removed)
    }
}
