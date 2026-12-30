use super::*;
use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn completion(dir: &Path, word: &str, c: &Cancel) -> Lines {
    let prefix = &word[..word.rfind(std::path::is_separator).map_or(0, |i| i + 1)];
    let part = &word[prefix.len()..];
    let base = dir.join(prefix);
    let mut options = vec![];
    for e in fs::read_dir(base).map_err(|e| e.to_string())? {
        c.check().map_err(|e| e.to_string())?;
        let e = e.map_err(|e| e.to_string())?;
        let Ok(name) = e.file_name().into_string() else {
            continue;
        };
        if name.chars().any(char::is_control) || cfg!(windows) && name.contains(['%', '"', '!']) {
            continue;
        }
        if text::nfc(&name).starts_with(&text::nfc(part)) {
            let suffix = if e.path().is_dir() {
                std::path::MAIN_SEPARATOR_STR
            } else {
                ""
            };
            options.push(format!("{prefix}{name}{suffix}"));
        }
    }
    options.sort();
    Ok(Report {
        paths: options.iter().map(|v| Some(PathBuf::from(v))).collect(),
        lines: options,
    })
}

pub(super) fn clipboard(value: &str) -> Lines {
    let programs: &[(&str, &[&str])] = if cfg!(windows) {
        &[(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::InputEncoding=[Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())",
            ],
        )]
    } else if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    };
    for (exe, args) in programs {
        if let Ok(mut p) = Command::new(exe)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            let ok = p.stdin.take().unwrap().write_all(value.as_bytes()).is_ok();
            if p.wait().is_ok_and(|s| s.success()) && ok {
                return Ok(
                    vec![pick("클립보드에 복사했습니다", "Copied to clipboard").into()].into(),
                );
            }
        }
    }
    Err(pick(
        "클립보드를 사용할 수 없습니다. Linux는 wl-copy, xclip 또는 xsel이 필요합니다",
        "Clipboard unavailable. Linux needs wl-copy, xclip or xsel",
    )
    .into())
}
fn absent(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "{} · {}",
                path.display(),
                pick("이미 존재합니다", "Already exists")
            ),
        )),
    }
}
pub(super) fn trash(root: &Path, paths: &[PathBuf]) -> io::Result<Vec<String>> {
    crate::fs::platform::directory(0o700)
        .recursive(true)
        .create(root)?;
    let resolved = root.canonicalize()?;
    let mut lines = vec![];
    for (i, path) in paths.iter().enumerate() {
        let original = path
            .to_str()
            .filter(|_| path.is_absolute())
            .ok_or(io::ErrorKind::InvalidInput)?;
        if resolved.starts_with(path.canonicalize()?) || path.starts_with(root) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let slot = root.join(format!(
            "{}-{}-{i}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
            std::process::id()
        ));
        crate::fs::platform::directory(0o700).create(&slot)?;
        let meta = slot.join("path");
        let result = fs::write(&meta, original).and_then(|_| fs::rename(path, slot.join("item")));
        if let Err(e) = result {
            let _ = fs::remove_file(meta);
            let _ = fs::remove_dir(slot);
            return Err(io::Error::other(format!(
                "{i}/{} · {original} · {e}",
                paths.len()
            )));
        }
        lines.push(format!("✓ {original}"));
    }
    Ok(lines)
}
pub(super) fn trashed(root: &Path) -> Lines {
    let mut slots = vec![];
    match fs::read_dir(root) {
        Ok(list) => {
            for e in list.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir())
                    && e.path().join("item").symlink_metadata().is_ok()
                {
                    slots.push(e.path())
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    slots.sort_unstable();
    let mut r = Report::default();
    for slot in slots.into_iter().rev() {
        if let Ok(path) = fs::read_to_string(slot.join("path")) {
            r.lines.push(path);
            r.paths.push(Some(slot));
        }
    }
    Ok(r)
}
pub(super) fn restore(slot: &Path, original: &Path) -> io::Result<Vec<String>> {
    let meta = slot.join("path");
    if !original.is_absolute() || Path::new(&fs::read_to_string(&meta)?) != original {
        return Err(io::ErrorKind::InvalidData.into());
    }
    absent(original)?;
    fs::rename(slot.join("item"), original)?;
    fs::remove_file(meta)?;
    fs::remove_dir(slot)?;
    Ok(vec![format!("✓ {}", original.display())])
}
struct Reader<'a>(fs::File, &'a Cancel);
impl Read for Reader<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.1.is_cancelled() {
            return Err(io::Error::other(pick("취소", "Cancelled")));
        }
        self.0.read(b)
    }
}
pub(super) fn pack(
    dir: &Path,
    paths: Vec<PathBuf>,
    dest: &Path,
    zip: bool,
    c: &Cancel,
) -> io::Result<Vec<String>> {
    absent(dest)?;
    let tmp = crate::vfs::local::partial_path(dest)?;
    let file = crate::fs::platform::private_file()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result = (|| -> io::Result<()> {
        let mut queue = paths;
        let mut items = vec![];
        while let Some(path) = queue.pop() {
            c.check()?;
            if path == tmp {
                continue;
            }
            let entry = VfsRef::local().stat(&path)?;
            if matches!(entry.kind, EntryKind::Dir) {
                for e in fs::read_dir(&path)? {
                    queue.push(e?.path())
                }
            } else if !matches!(entry.kind, EntryKind::File) {
                return Err(io::Error::other(format!(
                    "{} · {}",
                    path.display(),
                    pick(
                        "링크·특수 파일 제외 후 다시 선택하세요",
                        "Exclude links and special files"
                    )
                )));
            }
            items.push((path, entry));
        }
        let relative = |path: &Path| -> io::Result<PathBuf> {
            Ok(path.strip_prefix(dir).map_err(io::Error::other)?.to_owned())
        };
        if zip {
            let mut out = zip::ZipWriter::new(file);
            for (path, e) in items {
                c.check()?;
                let name = relative(&path)?;
                let name = name
                    .to_str()
                    .ok_or(io::ErrorKind::InvalidData)?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let opts =
                    zip::write::SimpleFileOptions::default().large_file(e.size >= u32::MAX as u64);
                if e.directory() {
                    out.add_directory(format!("{name}/"), opts)?;
                } else {
                    out.start_file(name, opts)?;
                    io::copy(&mut Reader(fs::File::open(path)?, c), &mut out)?;
                }
            }
            out.finish()?.sync_all()?;
        } else {
            let mut out = tar::Builder::new(file);
            out.follow_symlinks(false);
            for (path, e) in items {
                c.check()?;
                let name = relative(&path)?;
                if e.directory() {
                    out.append_dir(name, path)?
                } else {
                    let file = fs::File::open(path)?;
                    let mut h = tar::Header::new_gnu();
                    h.set_metadata(&file.metadata()?);
                    let size = h.size()?;
                    let mut reader = Reader(file, c).take(size);
                    out.append_data(&mut h, name, &mut reader)?;
                    if reader.limit() != 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                }
            }
            out.into_inner()?.sync_all()?;
        }
        c.check()?;
        fs::hard_link(&tmp, dest)
    })();
    let cleanup = fs::remove_file(tmp);
    result?;
    cleanup?;
    Ok(vec![format!("✓ {}", dest.display())])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trash_restore_refuses_collision() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("bin");
        let path = d.path().join("가.txt");
        fs::write(&path, b"original").unwrap();
        trash(&dir, std::slice::from_ref(&path)).unwrap();
        assert!(!path.exists());
        let slot = trashed(&dir).unwrap().paths.remove(0).unwrap();
        fs::write(&path, b"new").unwrap();
        assert!(restore(&slot, &path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        fs::remove_file(&path).unwrap();
        restore(&slot, &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert!(trashed(&dir).unwrap().lines.is_empty());
    }
    #[test]
    fn archives_roundtrip_and_clean_cancel() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let source = dir.join("folder");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("한글"), "content").unwrap();
        for zip in [true, false] {
            let dest = dir.join(if zip { "result.zip" } else { "result.tar" });
            let c = Cancel::new();
            c.cancel();
            assert!(pack(dir, vec![source.clone()], &dest, zip, &c).is_err());
            assert!(!dest.exists() && !crate::vfs::local::partial_path(&dest).unwrap().exists());
            pack(dir, vec![source.clone()], &dest, zip, &Cancel::new()).unwrap();
            assert!(pack(dir, vec![source.clone()], &dest, zip, &Cancel::new()).is_err());
            let file = fs::File::open(&dest).unwrap();
            let mut data = String::new();
            if zip {
                zip::ZipArchive::new(file)
                    .unwrap()
                    .by_name("folder/한글")
                    .unwrap()
                    .read_to_string(&mut data)
                    .unwrap();
            } else {
                let mut archive = tar::Archive::new(file);
                for entry in archive.entries().unwrap() {
                    let mut entry = entry.unwrap();
                    if entry.header().entry_type().is_file() {
                        entry.read_to_string(&mut data).unwrap();
                    }
                }
            }
            assert_eq!(data, "content");
        }
    }
}
