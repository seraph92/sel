use super::{FindEvent, Worker};
use crate::text;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

impl Worker {
    pub(super) fn content(&mut self, rel: &Path) -> io::Result<()> {
        // 열기 전 링크로 바뀌거나 FIFO로 교체되어도 따라가거나 대기하지 않는다.
        let mut opts = File::options();
        #[cfg(unix)]
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(
            &mut opts,
            crate::fs::platform::OPEN_REPARSE_POINT,
        );
        let file = opts.read(true).open(self.spec.root.join(rel))?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() > self.spec.content_max_bytes {
            return Ok(());
        }
        let mut file = file.take(self.spec.content_max_bytes);
        let mut prefix = Vec::with_capacity(8192);
        file.by_ref().take(8192).read_to_end(&mut prefix)?;
        if prefix.contains(&0) {
            self.batch.push(FindEvent::Binary);
            self.checkpoint();
            return Ok(());
        }
        let mut reader = BufReader::new(prefix.as_slice().chain(file));
        let mut bytes = Vec::new();
        let mut line_no = 0;
        let mut found = 0;
        while found < 20 && !self.full() && !self.cancelled() {
            bytes.clear();
            if reader.read_until(b'\n', &mut bytes)? == 0 {
                break;
            }
            line_no += 1;
            if line_no % 1000 == 0 {
                self.checkpoint()
            }
            let line = String::from_utf8_lossy(&bytes);
            let line = line.trim_end_matches(['\r', '\n']);
            if !self.matcher.is_match(line) {
                continue;
            }
            let clean = if line.is_ascii() && !line.bytes().any(|b| b.is_ascii_control()) {
                std::borrow::Cow::Borrowed(line)
            } else {
                std::borrow::Cow::Owned(text::sanitize_display(line))
            };
            let at = self.matcher.anchor(&clean);
            let snippet = text::match_window(&clean, at, 80);
            self.hit(rel.to_owned(), false, Some((line_no, snippet)));
            found += 1;
        }
        Ok(())
    }
}
