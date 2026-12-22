use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use sel::{
    app::*,
    event::AppEvent,
    fs::listing,
    input::profile,
    ops::{
        mv::{Renamer, System},
        *,
    },
};
use std::{
    fs, io,
    os::unix::fs::{MetadataExt, symlink},
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use tempfile::tempdir;
fn spec(kind: JobKind, sources: Vec<PathBuf>, dest: &Path) -> JobSpec {
    JobSpec {
        kind,
        sources,
        dest: Some(dest.into()),
    }
}
fn run(
    s: JobSpec,
    r: impl Renamer,
    mut answer: impl FnMut(JobEvent) -> JobReply,
) -> (JobSummary, bool) {
    let (tx, rx) = mpsc::channel();
    let j = spawn_with(s, tx, r);
    loop {
        if let AppEvent::Job(e) = rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            match e {
                JobEvent::Done { summary } => return (summary, false),
                JobEvent::Cancelled { summary } => return (summary, true),
                JobEvent::AskConflict { .. } | JobEvent::AskError { .. } => {
                    j.replies.send(answer(e)).unwrap()
                }
                _ => (),
            }
        }
    }
}
fn no(e: JobEvent) -> JobReply {
    panic!("{e:?}")
}
#[test]
fn marked_copy_and_link_delete() {
    let src = tempdir().unwrap();
    let dst = tempdir().unwrap();
    let name = "한 글 '$";
    let file = src.path().join(name);
    fs::write(&file, "내용").unwrap();
    let sub = src.path().join("폴더");
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("nested"), "x").unwrap();
    let link = src.path().join("링크");
    symlink(&file, &link).unwrap();
    let mut s = AppState::new(
        [src.path().into(), dst.path().into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    s.panels[0].set_source(listing::list(src.path(), Default::default(), false).unwrap());
    let mut key = |k| {
        update(
            &mut s,
            AppEvent::Input(Event::Key(KeyEvent::new(k, KeyModifiers::NONE))),
        )
    };
    key(KeyCode::Char('+'));
    key(KeyCode::Enter);
    key(KeyCode::F(5));
    key(KeyCode::Enter);
    let Effect::StartJob(job) = key(KeyCode::Enter).pop().unwrap() else {
        panic!()
    };
    assert_eq!(job.sources.len(), 3);
    assert_eq!(run(job, System, no).0.success, 4);
    let target = dst.path().join(name);
    assert_eq!(fs::read_to_string(&target).unwrap(), "내용");
    assert_eq!(
        fs::metadata(&file).unwrap().modified().unwrap(),
        fs::metadata(&target).unwrap().modified().unwrap()
    );
    assert!(dst.path().join("폴더/nested").exists());
    assert_eq!(fs::read_link(dst.path().join("링크")).unwrap(), file);
    s.dialog = None;
    s.job = None;
    update(
        &mut s,
        AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE))),
    );
    assert!(matches!(s.dialog, Some(Dialog::Confirm { yes: false, .. })));
    run(
        spec(JobKind::Delete, vec![link, target], dst.path()),
        System,
        no,
    );
    assert!(file.exists());
    assert!(!src.path().join("링크").is_symlink())
}
#[test]
fn conflict_replies() {
    for (answer, count, overwrite, cancel) in [
        (0, 2, true, false),
        (1, 2, false, false),
        (2, 1, true, false),
        (3, 1, false, false),
        (4, 1, false, true),
        (5, 2, false, false),
    ] {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        let mut sources = vec![];
        for name in ["a", "b"] {
            sources.push(src.path().join(name));
            fs::write(src.path().join(name), "new").unwrap();
            fs::write(dst.path().join(name), "old").unwrap()
        }
        let mut calls = 0;
        let (_, stopped) = run(spec(JobKind::Copy, sources, dst.path()), System, |e| {
            assert!(matches!(e, JobEvent::AskConflict { .. }));
            calls += 1;
            match answer {
                0 => JobReply::Overwrite,
                1 => JobReply::Skip,
                2 => JobReply::OverwriteAll,
                3 => JobReply::SkipAll,
                4 => JobReply::Cancel,
                _ => JobReply::Rename(format!("새{calls}").into()),
            }
        });
        assert_eq!(calls, count);
        assert_eq!(stopped, cancel);
        for name in ["a", "b"] {
            assert_eq!(
                fs::read_to_string(dst.path().join(name)).unwrap(),
                if overwrite { "new" } else { "old" }
            )
        }
        if answer == 5 {
            assert!(dst.path().join("새2").exists())
        }
    }
}
#[test]
fn safety() {
    let d = tempdir().unwrap();
    let src = d.path().join("dir");
    fs::create_dir(&src).unwrap();
    let alias = d.path().join("link");
    symlink(&src, &alias).unwrap();
    for kind in [JobKind::Copy, JobKind::Move] {
        assert_eq!(
            run(
                spec(kind, vec![src.clone()], &alias.join("child")),
                System,
                no
            )
            .0
            .failed,
            1
        )
    }
    let f = src.join("f");
    fs::write(&f, "ok").unwrap();
    assert_eq!(
        run(spec(JobKind::Copy, vec![f.clone()], &src), System, no)
            .0
            .failed,
        1
    );
    assert_eq!(
        run(spec(JobKind::MkDir, vec![], &src.join("a/b/c")), System, no)
            .0
            .success,
        1
    );
    assert_eq!(
        run(
            spec(JobKind::Rename, vec![f.clone()], &src.join("a")),
            System,
            no
        )
        .0
        .failed,
        1
    );
    assert_eq!(
        run(
            spec(JobKind::Rename, vec![f], &src.join("다른 이름")),
            System,
            no
        )
        .0
        .success,
        1
    );
}
struct Cross;
impl Renamer for Cross {
    fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(libc::EXDEV))
    }
}
#[test]
fn moves() {
    let d = tempdir().unwrap();
    let a = d.path().join("a");
    let b = d.path().join("b");
    fs::write(&a, "ok").unwrap();
    let ino = fs::metadata(&a).unwrap().ino();
    run(spec(JobKind::Move, vec![a.clone()], &b), System, no);
    assert_eq!(fs::metadata(&b).unwrap().ino(), ino);
    let part = d.path().join(".a.sel-part");
    fs::write(&part, "기존").unwrap();
    assert_eq!(
        run(spec(JobKind::Move, vec![b.clone()], &a), Cross, |_| {
            JobReply::SkipError
        })
        .0
        .failed,
        1
    );
    assert!(b.exists());
    assert_eq!(fs::read_to_string(&part).unwrap(), "기존");
    fs::remove_file(part).unwrap();
    run(spec(JobKind::Move, vec![b.clone()], &a), Cross, no);
    assert!(!b.exists());
    assert_eq!(fs::read_to_string(a).unwrap(), "ok");
}
#[test]
fn cancel_copy() {
    let d = tempdir().unwrap();
    let a = d.path().join("a");
    let b = d.path().join("b");
    fs::File::create(&a).unwrap().set_len(128 << 20).unwrap();
    let (tx, rx) = mpsc::channel();
    let j = spawn(spec(JobKind::Copy, vec![a], &b), tx);
    let part = d.path().join(".b.sel-part");
    let start = std::time::Instant::now();
    while !part.exists() {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::yield_now()
    }
    j.cancel();
    while !matches!(
        rx.recv_timeout(Duration::from_secs(3)).unwrap(),
        AppEvent::Job(JobEvent::Cancelled { .. })
    ) {}
    assert!(!part.exists() && !b.exists())
}
#[test]
fn changed_target_requires_new_approval() {
    let d = tempdir().unwrap();
    let src = d.path().join("src");
    let dst = d.path().join("dst");
    fs::create_dir(&dst).unwrap();
    let file = dst.join("src");
    fs::write(&src, "원본").unwrap();
    fs::write(&file, "이전").unwrap();
    let (summary, _) = run(
        spec(JobKind::Copy, vec![src], &dst),
        System,
        |event| match event {
            JobEvent::AskConflict { .. } => {
                fs::rename(&file, d.path().join("이전")).unwrap();
                fs::write(&file, "교체").unwrap();
                JobReply::Overwrite
            }
            JobEvent::AskError { .. } => JobReply::SkipError,
            _ => panic!(),
        },
    );
    assert_eq!(summary.failed, 1);
    assert_eq!(fs::read_to_string(file).unwrap(), "교체");
    assert!(!dst.join(".src.sel-part").exists());
}
