#![cfg(windows)]
use sel::{
    archive,
    event::AppEvent,
    exec,
    fs::listing,
    ops::{self, JobEvent, JobKind, JobSpec},
    vfs::{Cancel, Vfs},
};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::mpsc,
    time::Duration,
};

fn job(kind: JobKind, src: &Path, dst: Option<&Path>) {
    let (tx, rx) = mpsc::channel();
    let _job = ops::spawn(
        JobSpec {
            kind,
            sources: vec![src.to_owned()],
            dest: dst.map(Path::to_owned),
        },
        tx,
    );
    loop {
        if let AppEvent::Job(event) = rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            match event {
                JobEvent::Done { summary } => {
                    assert_eq!(summary.failed, 0);
                    assert!(summary.success > 0);
                    return;
                }
                JobEvent::AskError { .. }
                | JobEvent::AskConflict { .. }
                | JobEvent::Cancelled { .. } => panic!("{event:?}"),
                _ => (),
            }
        }
    }
}
#[test]
fn file_manager_roundtrip() {
    let root = tempfile::tempdir().unwrap();
    let left = root.path().join("자료 모음");
    let right = root.path().join("right");
    fs::create_dir(&left).unwrap();
    fs::create_dir(&right).unwrap();
    let source = left.join("한글.txt");
    fs::write(&source, "내용").unwrap();
    fs::write(left.join("tool.EXE"), "").unwrap();
    let entries = listing::list(&left, Default::default(), false).unwrap();
    assert!(entries.iter().any(|e| e.is_exec && e.name == "tool.EXE"));
    job(JobKind::Copy, &source, Some(&right));
    let copy = right.join("한글.txt");
    let renamed = right.join("새 이름.txt");
    job(JobKind::Rename, &copy, Some(&renamed));
    job(JobKind::Move, &renamed, Some(&left));
    let moved = left.join("새 이름.txt");
    assert_eq!(fs::read_to_string(&moved).unwrap(), "내용");
    job(JobKind::Delete, &moved, None);
    assert!(!moved.exists() && source.exists());
    let path = root.path().join("cwd");
    sel::cwd_file::write(&path, &left).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), left.to_str().unwrap());
}
#[test]
fn paths_and_archive() {
    for name in [
        "nul.txt",
        "C:foo",
        "..\\escape",
        "folder/aux",
        "file:stream",
        "dir/.. ",
        "a/COM1.log",
        "LPT9",
        "dir/a.",
    ] {
        assert!(
            archive::name::normalize_name(name.as_bytes(), false).is_err(),
            "{name}"
        );
    }
    assert!(archive::name::normalize_name(b"\xff", false).is_err());
    assert_eq!(
        sel::sftp::session::path_bytes(&Path::new("/home").join("me").join("한글")).as_ref(),
        "/home/me/한글".as_bytes()
    );
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("한글.zip");
    let mut z = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    z.start_file("문서/글.txt", zip::write::SimpleFileOptions::default())
        .unwrap();
    z.write_all(b"hello").unwrap();
    drop(z.finish().unwrap());
    let arc = archive::open(&path, true, Default::default(), &Cancel::new(), &|_| {}).unwrap();
    let mut contents = String::new();
    arc.open_read(Path::new("/문서/글.txt"))
        .unwrap()
        .read_to_string(&mut contents)
        .unwrap();
    assert_eq!(contents, "hello");
}
#[test]
fn command_line() {
    assert_eq!(
        exec::builtin_cd(r#"cd /d "D:\My Files""#),
        Some(r"D:\My Files")
    );
    assert_eq!(exec::builtin_cd(r"cd ..\한글"), Some(r"..\한글"));
    let d = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::sync_channel(32);
    let _token = exec::capture::spawn(
        1,
        "echo SEL_WINDOWS_OK".into(),
        d.path().into(),
        (80, 24),
        tx,
    );
    let mut output = vec![];
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            AppEvent::CmdOutput { chunk, .. } => output.extend(chunk),
            AppEvent::CmdExited { status, .. } => {
                assert_eq!(status, Some(0));
                break;
            }
            AppEvent::CmdError { message, .. } => panic!("{message}"),
            _ => (),
        }
    }
    assert!(String::from_utf8_lossy(&output).contains("SEL_WINDOWS_OK"));
}
