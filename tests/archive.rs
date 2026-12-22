//! 압축 파일 탐색·해제 시험(P2b-02 §8). 악성 샘플은 모두 이 파일이 바이트로 직접 조립한다.
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use flate2::{Compression, write::DeflateEncoder, write::GzEncoder};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    action::Action,
    app::*,
    archive::{self, ArchiveVfs, Classified, index::IndexCache},
    config::ArchiveConfig,
    event::AppEvent,
    fs::listing,
    input::profile,
    ops::{self, JobEvent, JobKind, JobReply, JobSpec, JobVfs},
    ui,
    vfs::{self, *},
};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use tempfile::tempdir;

// ───────── 샘플 조립 ─────────

#[derive(Clone)]
struct Z {
    name: Vec<u8>,
    data: Vec<u8>,
    deflate: bool,
    flags: u16,
    method: Option<u16>,
    /// 선언할 원본 크기(기본은 실제 크기)
    declared: Option<u32>,
    mode: Option<u32>,
    dir: bool,
}
impl Z {
    fn file(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.as_bytes().to_vec(),
            data: data.to_vec(),
            deflate: false,
            flags: 0x800,
            method: None,
            declared: None,
            mode: Some(0o100644),
            dir: false,
        }
    }
    fn dir(name: &str) -> Self {
        let mut z = Self::file(name, b"");
        z.dir = true;
        z.mode = Some(0o040755);
        z
    }
    fn deflated(mut self) -> Self {
        self.deflate = true;
        self
    }
    fn raw_name(mut self, name: &[u8]) -> Self {
        self.name = name.to_vec();
        self
    }
}
fn crc(data: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(data);
    c.sum()
}
fn zip_bytes(entries: &[Z]) -> Vec<u8> {
    let (mut out, mut central) = (vec![], vec![]);
    let (date, time) = ((44u16 << 9) | (5 << 5) | 6, 12u16 << 11);
    for z in entries {
        let comp = if z.deflate {
            let mut e = DeflateEncoder::new(vec![], Compression::fast());
            e.write_all(&z.data).unwrap();
            e.finish().unwrap()
        } else {
            z.data.clone()
        };
        let method = z.method.unwrap_or(if z.deflate { 8 } else { 0 });
        let size = z.declared.unwrap_or(z.data.len() as u32);
        let offset = out.len() as u32;
        let mut common = vec![];
        common.extend(method.to_le_bytes());
        common.extend(time.to_le_bytes());
        common.extend(date.to_le_bytes());
        common.extend(crc(&z.data).to_le_bytes());
        common.extend((comp.len() as u32).to_le_bytes());
        common.extend(size.to_le_bytes());
        common.extend((z.name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(20u16.to_le_bytes());
        out.extend(z.flags.to_le_bytes());
        out.extend(&common);
        out.extend(&z.name);
        out.extend(&comp);
        central.extend(b"PK\x01\x02");
        central.extend(((3u16 << 8) | 20).to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(z.flags.to_le_bytes());
        central.extend(&common);
        central.extend(0u16.to_le_bytes()); // 주석
        central.extend(0u16.to_le_bytes()); // 디스크
        central.extend(0u16.to_le_bytes()); // 내부 속성
        central.extend((z.mode.unwrap_or(0) << 16).to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend(&z.name);
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06");
    out.extend([0u8; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[derive(Clone)]
struct T {
    name: Vec<u8>,
    data: Vec<u8>,
    kind: u8,
    link: Vec<u8>,
    mode: u32,
    /// 헤더에 적을 크기(기본은 실제 크기)
    declared: Option<u64>,
}
impl T {
    fn file(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.as_bytes().to_vec(),
            data: data.to_vec(),
            kind: b'0',
            link: vec![],
            mode: 0o644,
            declared: None,
        }
    }
    fn dir(name: &str) -> Self {
        let mut t = Self::file(name, b"");
        t.kind = b'5';
        t.mode = 0o755;
        t
    }
    fn link(name: &str, target: &str) -> Self {
        let mut t = Self::file(name, b"");
        t.kind = b'2';
        t.link = target.as_bytes().to_vec();
        t
    }
    fn kind(mut self, k: u8) -> Self {
        self.kind = k;
        self
    }
}
fn header(t: &T) -> [u8; 512] {
    let mut h = [0u8; 512];
    let put =
        |h: &mut [u8; 512], at: usize, bytes: &[u8]| h[at..at + bytes.len()].copy_from_slice(bytes);
    assert!(t.name.len() <= 100);
    put(&mut h, 0, &t.name);
    put(&mut h, 100, format!("{:07o}\0", t.mode).as_bytes());
    put(&mut h, 108, b"0000000\0");
    put(&mut h, 116, b"0000000\0");
    let size = t.declared.unwrap_or(t.data.len() as u64);
    put(&mut h, 124, format!("{size:011o}\0").as_bytes());
    put(
        &mut h,
        136,
        format!("{:011o}\0", 1_700_000_000u64).as_bytes(),
    );
    put(&mut h, 148, b"        ");
    h[156] = t.kind;
    put(&mut h, 157, &t.link);
    put(&mut h, 257, b"ustar\0");
    put(&mut h, 263, b"00");
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    put(&mut h, 148, format!("{sum:06o}\0 ").as_bytes());
    h
}
fn tar_bytes(entries: &[T]) -> Vec<u8> {
    let mut out = vec![];
    for t in entries {
        out.extend(header(t));
        out.extend(&t.data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend([0u8; 1024]);
    out
}
fn gz(data: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(vec![], Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}
fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, bytes).unwrap();
    p
}

fn cfg() -> ArchiveConfig {
    ArchiveConfig::default()
}
fn open_with(path: &Path, cfg: ArchiveConfig) -> std::io::Result<Arc<ArchiveVfs>> {
    archive::open(path, true, cfg, &Cancel::new(), &|_| ())
}
fn open(path: &Path) -> Arc<ArchiveVfs> {
    open_with(path, cfg()).unwrap()
}
fn names_in(a: &ArchiveVfs, dir: &str) -> Vec<String> {
    let mut v: Vec<_> = a
        .list(Path::new(dir), &Cancel::new())
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.display)
        .collect();
    v.sort();
    v
}
fn read_all(a: &ArchiveVfs, path: &str) -> std::io::Result<Vec<u8>> {
    let mut out = vec![];
    a.open_read(Path::new(path))?.read_to_end(&mut out)?;
    Ok(out)
}
fn err_text(e: &std::io::Error) -> String {
    sel::error::describe(e)
}

/// 복사(=해제)를 끝까지 실행한다. 질문에는 `answer`로 답한다.
struct Run {
    summary: ops::JobSummary,
    rejected: Vec<String>,
    asked: Vec<String>,
    cancelled: bool,
}
fn extract(
    a: &Arc<ArchiveVfs>,
    sources: &[impl AsRef<Path>],
    dest: &Path,
    mut answer: impl FnMut(&JobEvent) -> Option<JobReply>,
) -> Run {
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: sources.iter().map(|p| p.as_ref().to_path_buf()).collect(),
            dest: Some(dest.into()),
        },
        JobVfs {
            src: VfsRef::new(a.clone()),
            dst: VfsRef::local(),
        },
        tx,
    );
    let mut run = Run {
        summary: Default::default(),
        rejected: vec![],
        asked: vec![],
        cancelled: false,
    };
    loop {
        let AppEvent::Job(e) = rx.recv_timeout(Duration::from_secs(60)).unwrap() else {
            continue;
        };
        match &e {
            JobEvent::Done { summary } => {
                run.summary = *summary;
                return run;
            }
            JobEvent::Cancelled { summary } => {
                run.summary = *summary;
                run.cancelled = true;
                return run;
            }
            JobEvent::Rejected(m) => run.rejected.push(m.clone()),
            JobEvent::AskConflict { dst, .. } => run.asked.push(format!("충돌 {}", dst.display())),
            JobEvent::AskError { error, .. } => run.asked.push(error.clone()),
            _ => (),
        }
        match answer(&e) {
            Some(JobReply::Cancel) => job.cancel(),
            Some(r) => {
                let _ = job.replies.send(r);
            }
            None => (),
        }
    }
}
fn skip_all(e: &JobEvent) -> Option<JobReply> {
    match e {
        JobEvent::AskConflict { .. } => Some(JobReply::Skip),
        JobEvent::AskError { .. } => Some(JobReply::SkipError),
        _ => None,
    }
}
fn tree(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        let mut items: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let p = e.path();
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            let m = fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                out.push(format!("{rel}/"));
                walk(base, &p, out)
            } else {
                out.push(rel)
            }
        }
    }
    let mut out = vec![];
    walk(dir, dir, &mut out);
    out
}

// ───────── AppState 구동 ─────────

fn state(a: &Path, b: &Path) -> AppState {
    let mut s = AppState::new(
        [a.into(), b.into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut s, AppEvent::Input(Event::Resize(100, 30)));
    s
}
fn key(s: &mut AppState, k: KeyCode) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, M::NONE))))
}
fn type_text(s: &mut AppState, text: &str) {
    for c in text.chars() {
        key(s, KeyCode::Char(c));
    }
}
fn status(s: &AppState) -> String {
    s.status
        .as_ref()
        .map(|(m, _)| m.clone())
        .unwrap_or_default()
}
/// 실행기(main.rs)처럼 효과를 처리한다. 작업·대화형 효과는 돌려준다.
fn drive(s: &mut AppState, effects: Vec<Effect>) -> Vec<Effect> {
    let mut rest = vec![];
    let mut queue = effects;
    while !queue.is_empty() {
        let mut next = vec![];
        for effect in queue {
            match effect {
                Effect::LoadDir { panel, path, r#gen } => {
                    let (tx, rx) = mpsc::channel();
                    let p = &s.panels[panel];
                    if p.pending_vfs.is_local() {
                        listing::spawn(tx, panel, path, r#gen, p.sort, p.resolve)
                    } else {
                        vfs::load::spawn(
                            tx,
                            panel,
                            p.pending_vfs.clone(),
                            path,
                            r#gen,
                            p.sort,
                            p.resolve,
                        )
                    }
                    for event in rx {
                        next.extend(update(s, event));
                    }
                }
                Effect::OpenArchive {
                    panel,
                    path,
                    r#gen,
                    by_ext,
                } => {
                    let (tx, rx) = mpsc::channel();
                    let cancel = s.panels[panel].open_cancel.clone().unwrap();
                    archive::spawn_open(tx, panel, path, r#gen, by_ext, s.config.archive, cancel);
                    loop {
                        let event = rx.recv_timeout(Duration::from_secs(30)).unwrap();
                        let done = matches!(event, AppEvent::Opened { .. });
                        next.extend(update(s, event));
                        if done {
                            break;
                        }
                    }
                }
                other => rest.push(other),
            }
        }
        queue = next;
    }
    rest
}
fn run_job(
    s: &mut AppState,
    effect: Effect,
    mut answer: impl FnMut(&JobEvent) -> Option<JobReply>,
) -> Vec<Effect> {
    let (tx, rx) = mpsc::channel();
    let job = match effect {
        Effect::StartJob(spec) => ops::spawn(spec, tx),
        Effect::StartJobVfs { spec, vfs } => ops::spawn_vfs(spec, vfs, tx),
        _ => panic!("작업 효과가 아닙니다"),
    };
    let mut out = vec![];
    loop {
        let event = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        let AppEvent::Job(e) = &event else { continue };
        let finished = matches!(e, JobEvent::Done { .. } | JobEvent::Cancelled { .. });
        if let Some(r) = answer(e) {
            job.replies.send(r).unwrap()
        }
        out.extend(update(s, event));
        if finished {
            return drive(s, out);
        }
    }
}
fn names(s: &AppState, panel: usize) -> Vec<String> {
    s.panels[panel]
        .visible()
        .map(|e| e.display.clone())
        .collect()
}
fn cursor_to(s: &mut AppState, panel: usize, name: &str) {
    s.panels[panel].cursor = names(s, panel).iter().position(|n| n == name).unwrap();
}
fn load_local(s: &mut AppState, panel: usize, path: &Path) {
    let e = s.panels[panel].load_at(
        panel,
        Location {
            vfs: VfsRef::local(),
            path: path.into(),
        },
    );
    drive(s, vec![e]);
}
fn enter_archive(s: &mut AppState, panel: usize, file: &str) {
    cursor_to(s, panel, file);
    let e = key(s, KeyCode::Enter);
    drive(s, e);
}
/// 넓은 글자 사이의 빈 칸 때문에 `contains`가 어긋나므로 공백을 모두 지운 화면 문자열.
fn flat(s: &AppState) -> String {
    screen(s).chars().filter(|c| !c.is_whitespace()).collect()
}
fn has(s: &AppState, needle: &str) -> bool {
    flat(s).contains(
        &needle
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>(),
    )
}
fn screen(s: &AppState) -> String {
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    let b = t.backend().buffer().clone();
    (0..30)
        .map(|y| {
            (0..100)
                .map(|x| b[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ───────── 1. 목록 ─────────

fn sample_entries_zip() -> Vec<u8> {
    zip_bytes(&[
        Z::file("루트 파일.txt", "본문".as_bytes()),
        Z::dir("기획/"),
        Z::file("기획/초안 1.txt", b"draft").deflated(),
        // 디렉터리 항목 없이 하위 항목만 있다
        Z::file("암묵/하위/깊은 파일.md", b"deep"),
    ])
}
fn sample_entries_tar() -> Vec<u8> {
    tar_bytes(&[
        T::file("루트 파일.txt", "본문".as_bytes()),
        T::dir("기획/"),
        T::file("기획/초안 1.txt", b"draft"),
        T::file("암묵/하위/깊은 파일.md", b"deep"),
    ])
}
fn each_format(dir: &Path) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("zip", write(dir, "샘플 압축.zip", &sample_entries_zip())),
        ("jar", write(dir, "a.JAR", &sample_entries_zip())),
        ("tar", write(dir, "샘플.tar", &sample_entries_tar())),
        (
            "tar.gz",
            write(dir, "샘플.tar.gz", &gz(&sample_entries_tar())),
        ),
        ("tgz", write(dir, "샘플.tgz", &gz(&sample_entries_tar()))),
    ]
}

#[test]
fn lists_nested_implicit_and_korean_names_for_every_format() {
    let d = tempdir().unwrap();
    for (label, path) in each_format(d.path()) {
        let a = open(&path);
        assert_eq!(
            names_in(&a, "/"),
            ["기획", "루트 파일.txt", "암묵"],
            "{label}"
        );
        assert_eq!(names_in(&a, "/기획"), ["초안 1.txt"], "{label}");
        assert_eq!(names_in(&a, "/암묵"), ["하위"], "{label}");
        assert_eq!(names_in(&a, "/암묵/하위"), ["깊은 파일.md"], "{label}");
        // 암묵적 디렉터리는 크기 0, 시각 없음
        let e = a.stat(Path::new("/암묵")).unwrap();
        assert!(
            e.directory() && e.size == 0 && e.modified.is_none(),
            "{label}"
        );
        assert_eq!(
            read_all(&a, "/기획/초안 1.txt").unwrap(),
            b"draft",
            "{label}"
        );
        assert_eq!(
            read_all(&a, "/루트 파일.txt").unwrap(),
            "본문".as_bytes(),
            "{label}"
        );
        assert_eq!(
            a.label(Path::new("/기획")),
            format!("{}:/기획", path.file_name().unwrap().to_string_lossy())
        );
        assert!(a.canonical(Path::new("/기획/../기획/.")).unwrap() == Path::new("/기획"));
        assert_eq!(
            a.canonical(Path::new("/없음")).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        assert!(
            !a.caps().write
                && !a.caps().remove
                && !a.caps().rename
                && !a.caps().mkdir
                && !a.caps().exec
        );
    }
}

#[test]
fn extension_classification_and_unsupported_formats() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    for (n, ok) in [
        ("a.zip", true),
        ("A.ZIP", true),
        ("a.jar", true),
        ("a.tar", true),
        ("a.tar.gz", true),
        ("a.TGZ", true),
        ("a.docx", false),
        ("a", false),
    ] {
        assert_eq!(
            matches!(archive::classify(Path::new(n)), Classified::Supported(_)),
            ok,
            "{n}"
        );
    }
    for (n, ext) in [("a.bz2", ".bz2"), ("a.xz", ".xz"), ("a.gz", ".gz")] {
        assert_eq!(
            archive::classify(Path::new(n)),
            Classified::Unsupported(ext),
            "{n}"
        );
    }
    assert_eq!(
        archive::unsupported_message(".7z"),
        "지원하지 않는 압축 형식입니다(.7z)"
    );
}

#[test]
fn duplicate_names_last_wins_and_directory_beats_file() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let t = write(
        d.path(),
        "dup.tar",
        &tar_bytes(&[
            T::file("f", b"old"),
            T::file("f", b"newer"),
            T::dir("x/"),
            T::file("x", b"file"),
            T::file("y", b"file"),
            T::file("y/inner", b"i"),
        ]),
    );
    let a = open(&t);
    assert_eq!(read_all(&a, "/f").unwrap(), b"newer");
    assert!(a.stat(Path::new("/x")).unwrap().directory());
    assert!(a.stat(Path::new("/y")).unwrap().directory());
    assert_eq!(names_in(&a, "/y"), ["inner"]);
    assert!(a.note().unwrap().contains("충돌"));
}

// ───────── 2. zip-slip ─────────

#[test]
fn zip_slip_names_are_hidden_and_never_written() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let evil = [
        "../x",
        "a/../../x",
        "/abs/path",
        "C:\\x",
        "a\\..\\..\\x",
        "..\\up",
    ];
    let mut zs: Vec<Z> = evil.iter().map(|n| Z::file(n, b"evil")).collect();
    zs.push(Z::file("nul\0name", b"evil"));
    zs.push(Z::file("ok.txt", b"fine"));
    let z = write(d.path(), "slip.zip", &zip_bytes(&zs));
    let a = open(&z);
    assert_eq!(names_in(&a, "/"), ["ok.txt"]);
    assert_eq!(a.index().hidden as usize, evil.len() + 1);
    assert!(a.note().unwrap().contains("안전하지 않은 항목 7개 숨김"));
    // 같은 이름을 tar로도
    let mut ts: Vec<T> = ["../x", "a/../../x", "/abs/path", "C:\\drive"]
        .iter()
        .map(|n| T::file(n, b"evil"))
        .collect();
    ts.push(T::file("ok.txt", b"fine"));
    let t = write(d.path(), "slip.tar", &tar_bytes(&ts));
    let b = open(&t);
    // tar에서는 `\`가 구분자가 아니므로 `C:\drive`는 드라이브 접두 규칙으로만 걸러진다
    assert_eq!(names_in(&b, "/"), ["ok.txt"]);
    assert_eq!(b.index().hidden, 4);
    // 해제해도 목적지 밖에 아무것도 생기지 않는다
    for (arc, label) in [(&a, "zip"), (&b, "tar")] {
        let base = tempdir().unwrap();
        let dest = base.path().join("dest");
        fs::create_dir(&dest).unwrap();
        let before = tree(base.path());
        let run = extract(arc, &["/ok.txt"], &dest, no_q);
        assert_eq!(run.summary.success, 1, "{label}");
        assert_eq!(fs::read(dest.join("ok.txt")).unwrap(), b"fine");
        let after = tree(base.path());
        assert_eq!(after.len(), before.len() + 1, "{label} {after:?}");
        assert!(!base.path().join("x").exists() && !base.path().join("abs").exists());
    }
}
fn no_q(e: &JobEvent) -> Option<JobReply> {
    match e {
        JobEvent::AskConflict { .. } | JobEvent::AskError { .. } => {
            panic!("예상하지 못한 질문: {e:?}")
        }
        _ => None,
    }
}

// ───────── 3·4. 링크 ─────────

#[test]
fn archive_symlinks_are_skipped_and_cannot_escape() {
    let base = tempdir().unwrap();
    let outside = base.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let dest = base.path().join("dest");
    fs::create_dir(&dest).unwrap();
    let t = write(
        base.path(),
        "link.tar",
        &tar_bytes(&[
            T::link("link", outside.to_str().unwrap()),
            T::file("link/evil.txt", b"evil"),
            T::link("etc", "/etc"),
            T::link("rel", "../outside"),
            T::file("plain.txt", b"ok"),
            T::file("hard", b"").kind(b'1'),
            T::file("fifo", b"").kind(b'6'),
        ]),
    );
    let a = open(&t);
    // 링크 위에 놓인 항목은 링크를 디렉터리로 바꿔 아무것도 따라가지 않는다
    assert!(a.stat(Path::new("/link")).unwrap().directory());
    let run = extract(
        &a,
        &["/link", "/etc", "/rel", "/plain.txt", "/hard", "/fifo"],
        &dest,
        no_q,
    );
    assert_eq!(
        fs::read_dir(&outside).unwrap().count(),
        0,
        "목적지 밖에 파일이 생겼습니다"
    );
    assert!(!dest.join("etc").exists() && !dest.join("rel").exists());
    assert_eq!(fs::read(dest.join("link/evil.txt")).unwrap(), b"evil");
    assert!(
        !fs::symlink_metadata(dest.join("link"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(fs::read(dest.join("plain.txt")).unwrap(), b"ok");
    assert_eq!(
        run.summary.links, 4,
        "링크·특수 항목 4개(etc, rel, hard, fifo)"
    );
    assert_eq!(run.summary.failed, 0);
}

#[test]
fn existing_destination_symlinks_are_not_followed() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let base = tempdir().unwrap();
    let outside = base.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("target.txt"), "원래").unwrap();
    let dest = base.path().join("dest");
    fs::create_dir(&dest).unwrap();
    symlink(&outside, dest.join("d")).unwrap();
    symlink(outside.join("target.txt"), dest.join("file.txt")).unwrap();
    let t = write(
        base.path(),
        "f.tar",
        &tar_bytes(&[
            T::file("d/inner.txt", b"x"),
            T::file("file.txt", "새것".as_bytes()),
        ]),
    );
    let a = open(&t);
    let run = extract(&a, &["/d", "/file.txt"], &dest, |e| match e {
        JobEvent::AskConflict { .. } => Some(JobReply::Overwrite),
        JobEvent::AskError { .. } => Some(JobReply::SkipError),
        _ => None,
    });
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
    assert_eq!(
        fs::read_to_string(outside.join("target.txt")).unwrap(),
        "원래"
    );
    // 디렉터리 링크 아래에는 쓰지 않는다
    assert!(fs::symlink_metadata(dest.join("d")).unwrap().is_symlink());
    assert!(
        run.asked.iter().any(|m| m.contains("종류가 달라")),
        "{:?}",
        run.asked
    );
    // 파일 링크는 링크 자체가 교체된다
    assert!(
        !fs::symlink_metadata(dest.join("file.txt"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(dest.join("file.txt")).unwrap(), "새것");
}

// ───────── 5. 크기 위조 ─────────

fn assert_clean(dest: &Path) {
    for p in tree(dest) {
        assert!(!p.contains("sel-part"), "임시 파일이 남았습니다: {p}");
    }
}

#[test]
fn forged_sizes_fail_and_leave_no_partial_files() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    // zip: 선언보다 실제가 길다 / 짧다 / deflate 폭주
    let mut longer = Z::file("longer.bin", &[b'a'; 4096]);
    longer.declared = Some(10);
    let mut shorter = Z::file("shorter.bin", &[b'b'; 10]);
    shorter.declared = Some(4096);
    let mut bomb = Z::file("bomb.bin", &vec![0u8; 1 << 20]).deflated();
    bomb.declared = Some(100);
    let good = Z::file("good.txt", b"good");
    let z = write(
        d.path(),
        "forged.zip",
        &zip_bytes(&[longer, shorter, bomb, good]),
    );
    let a = open(&z);
    for name in ["longer.bin", "shorter.bin", "bomb.bin"] {
        let e = read_all(&a, &format!("/{name}")).unwrap_err();
        assert!(!err_text(&e).is_empty());
        assert!(
            err_text(&e).contains("선언") || err_text(&e).contains("체크섬"),
            "{name}: {}",
            err_text(&e)
        );
    }
    let dest = tempdir().unwrap();
    let run = extract(
        &a,
        &["/longer.bin", "/shorter.bin", "/bomb.bin", "/good.txt"],
        dest.path(),
        skip_all,
    );
    assert_eq!(run.summary.failed, 3);
    assert_eq!(run.summary.success, 1);
    assert_eq!(tree(dest.path()), ["good.txt"]);
    // tar: 헤더 크기가 실제보다 작다(남는 데이터가 다음 헤더로 읽힌다) / 더 크다(끝이 잘린다)
    let mut small = T::file("small.bin", &[b'x'; 2048]);
    small.declared = Some(5);
    let t = write(
        d.path(),
        "small.tar",
        &tar_bytes(&[small, T::file("after.txt", b"after")]),
    );
    // 남는 데이터가 다음 헤더로 읽혀 체크섬이 맞지 않으므로 색인 단계에서 걸러진다
    let err = open_with(&t, cfg()).err().unwrap();
    assert_eq!(err_text(&err), "압축 파일이 아니거나 손상되었습니다");
    let mut big = T::file("big.bin", &[b'y'; 600]);
    big.declared = Some(1 << 30);
    let t = write(d.path(), "big.tar", &tar_bytes(&[big]));
    // 끝이 잘린 tar는 색인 단계에서 걸러진다
    let err = open_with(&t, cfg()).err().unwrap();
    assert_eq!(err_text(&err), "압축 파일이 아니거나 손상되었습니다");
    // tar.gz에서는 읽는 중 오류가 되고 부분 파일은 남지 않는다
    let mut big = T::file("big.bin", &[b'y'; 600]);
    big.declared = Some(1 << 20);
    let t = write(
        d.path(),
        "big.tar.gz",
        &gz(&tar_bytes(&[big, T::file("z.txt", b"z")])),
    );
    match open_with(&t, cfg()) {
        Err(e) => assert_eq!(err_text(&e), "압축 파일이 아니거나 손상되었습니다"),
        Ok(a) => {
            let dest = tempdir().unwrap();
            let run = extract(&a, &["/big.bin"], dest.path(), skip_all);
            assert!(run.summary.failed + run.rejected.len() as u64 > 0);
            assert_clean(dest.path());
            assert!(!dest.path().join("big.bin").exists());
        }
    }
}

// ───────── 6. 폭탄·상한 ─────────

#[test]
fn bombs_stop_at_limits_with_a_message() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let z = write(
        d.path(),
        "bomb.zip",
        &zip_bytes(&[
            Z::file("zeros.bin", &vec![0u8; 8 << 20]).deflated(),
            Z::file("small.txt", b"s"),
        ]),
    );
    assert!(
        fs::metadata(&z).unwrap().len() < 100_000,
        "고압축이어야 합니다"
    );
    // 파일당 상한
    let c = ArchiveConfig {
        max_file_bytes: 1 << 20,
        ..cfg()
    };
    let a = open_with(&z, c).unwrap();
    let e = read_all(&a, "/zeros.bin").unwrap_err();
    assert!(err_text(&e).contains("해제 상한"), "{}", err_text(&e));
    let dest = tempdir().unwrap();
    let run = extract(&a, &["/zeros.bin", "/small.txt"], dest.path(), skip_all);
    assert_eq!(run.summary.failed, 1);
    assert!(
        run.asked.iter().any(|m| m.contains("해제 상한")),
        "{:?}",
        run.asked
    );
    assert_eq!(tree(dest.path()), ["small.txt"]);
    // 총량 상한은 시작 전에 선언 크기의 합으로 거절한다(아무것도 만들지 않는다)
    let c = ArchiveConfig {
        max_extract_bytes: 1 << 20,
        ..cfg()
    };
    let a = open_with(&z, c).unwrap();
    let dest = tempdir().unwrap();
    let run = extract(&a, &["/zeros.bin", "/small.txt"], dest.path(), no_q);
    assert!(
        run.rejected.iter().any(|m| m.contains("총량")),
        "{:?}",
        run.rejected
    );
    assert!(tree(dest.path()).is_empty());
    // 실행 중 실제 바이트 검사: 선언 합은 통과하지만 중간에 상한을 넘으면 작업을 중단한다
    let many: Vec<Z> = (0..8)
        .map(|i| Z::file(&format!("f{i}"), &vec![1u8; 300_000]))
        .collect();
    let z = write(d.path(), "many.zip", &zip_bytes(&many));
    let c = ArchiveConfig {
        max_extract_bytes: 1_000_000,
        ..cfg()
    };
    let a = open_with(&z, c).unwrap();
    let dest = tempdir().unwrap();
    let srcs: Vec<String> = (0..8).map(|i| format!("/f{i}")).collect();
    let refs: Vec<&str> = srcs.iter().map(String::as_str).collect();
    let run = extract(&a, &refs, dest.path(), no_q);
    assert!(
        run.rejected.iter().any(|m| m.contains("총량")),
        "{:?}",
        run.rejected
    );
    assert!(tree(dest.path()).is_empty(), "{:?}", tree(dest.path()));
}

// ───────── 7. 항목 수 상한 ─────────

#[test]
fn entry_limit_truncates_with_a_note() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let files: Vec<T> = (0..50)
        .map(|i| T::file(&format!("f{i:02}"), b"x"))
        .collect();
    let t = write(d.path(), "many.tar", &tar_bytes(&files));
    let c = ArchiveConfig {
        max_entries: 5,
        ..cfg()
    };
    let a = open_with(&t, c).unwrap();
    let out = a.list(Path::new("/"), &Cancel::new()).unwrap();
    assert_eq!(out.entries.len(), 5);
    assert!(
        out.note
            .unwrap()
            .contains("항목이 많아 일부만 표시(상한 5)")
    );
    // 잘린 압축을 복사하면 완료 요약에 안내가 붙는다
    let dest = tempdir().unwrap();
    let mut s = state(d.path(), dest.path());
    s.config.archive.max_entries = 5;
    load_local(&mut s, 0, d.path());
    load_local(&mut s, 1, dest.path());
    enter_archive(&mut s, 0, "many.tar");
    s.active = 0;
    s.panels[0].marked.insert("f00".into());
    let e = key(&mut s, KeyCode::F(5));
    assert!(e.is_empty());
    let e = key(&mut s, KeyCode::Enter);
    assert!(e.is_empty());
    let effect = key(&mut s, KeyCode::Char('y')).pop().expect("복사 시작");
    run_job(&mut s, effect, no_q);
    assert!(
        status(&s).contains("항목이 많아 일부만 표시(상한 5)"),
        "{}",
        status(&s)
    );
    assert!(dest.path().join("f00").exists());
}

// ───────── 8. 암호화·미지원 방식 ─────────

#[test]
fn encrypted_and_unsupported_methods_are_listed_but_unreadable() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let mut enc = Z::file("secret.txt", b"cipher");
    enc.flags |= 1;
    let mut odd = Z::file("odd.bin", b"data");
    odd.method = Some(12);
    let z = write(
        d.path(),
        "x.zip",
        &zip_bytes(&[enc, odd, Z::file("plain.txt", b"p")]),
    );
    let a = open(&z);
    assert_eq!(names_in(&a, "/"), ["odd.bin", "plain.txt", "secret.txt"]);
    let entries = a.list(Path::new("/"), &Cancel::new()).unwrap().entries;
    let flagged: Vec<_> = entries
        .iter()
        .filter(|e| e.unreadable())
        .map(|e| e.display.clone())
        .collect();
    assert_eq!(flagged.len(), 2, "{flagged:?}");
    assert_eq!(
        err_text(&a.open_read(Path::new("/secret.txt")).err().unwrap()),
        "암호화된 항목은 지원하지 않습니다"
    );
    assert_eq!(
        err_text(&a.open_read(Path::new("/odd.bin")).err().unwrap()),
        "지원하지 않는 압축 방식(method 12)"
    );
    assert_eq!(read_all(&a, "/plain.txt").unwrap(), b"p");
    // 화면: 이름 앞 '!'
    let dest = tempdir().unwrap();
    let mut s = state(d.path(), dest.path());
    load_local(&mut s, 0, d.path());
    enter_archive(&mut s, 0, "x.zip");
    let text = screen(&s);
    assert!(
        text.contains("!secret.txt") && text.contains("!odd.bin"),
        "{text}"
    );
    assert!(!text.contains("!plain.txt"));
    // 복사하면 해당 항목만 실패 메시지와 함께 건너뛴다
    let run = extract(&a, &["/secret.txt", "/plain.txt"], dest.path(), skip_all);
    assert_eq!(run.summary.failed, 1);
    assert_eq!(run.summary.success, 1);
    assert!(
        run.asked
            .iter()
            .any(|m| m == "암호화된 항목은 지원하지 않습니다"),
        "{:?}",
        run.asked
    );
}

// ───────── 9. read_batch 단일 스캔 ─────────

#[test]
fn tar_gz_batch_is_one_scan_in_archive_order() {
    let d = tempdir().unwrap();
    let files: Vec<T> = (0..30)
        .map(|i| T::file(&format!("dir/f{i:02}.txt"), format!("내용 {i}").as_bytes()))
        .collect();
    let t = write(d.path(), "b.tar.gz", &gz(&tar_bytes(&files)));
    let a = open(&t);
    assert_eq!(a.stream_opens(), 0);
    // 요청은 뒤섞인 순서, 호출은 압축 안의 순서
    let items: Vec<PathBuf> = [20, 3, 11, 29, 0]
        .iter()
        .map(|i| PathBuf::from(format!("/dir/f{i:02}.txt")))
        .collect();
    let mut seen = vec![];
    a.read_batch(&items, &Cancel::new(), &mut |i, r| {
        let mut s = String::new();
        r.read_to_string(&mut s)?;
        seen.push((i, s));
        Ok(())
    })
    .unwrap();
    assert_eq!(a.stream_opens(), 1);
    let order: Vec<usize> = seen.iter().map(|(i, _)| *i).collect();
    assert_eq!(order, [4, 1, 2, 0, 3]);
    assert_eq!(seen[0].1, "내용 0");
    assert_eq!(seen[4].1, "내용 29");
    // 폴더 복사도 스캔은 한 번이다
    let dest = tempdir().unwrap();
    let before = a.stream_opens();
    let run = extract(&a, &["/dir"], dest.path(), no_q);
    assert_eq!(a.stream_opens(), before + 1);
    assert_eq!(run.summary.success, 31);
    assert_eq!(
        fs::read_to_string(dest.path().join("dir/f07.txt")).unwrap(),
        "내용 7"
    );
}

#[test]
fn conflict_dialog_inside_batch_callback() {
    let d = tempdir().unwrap();
    let t = write(
        d.path(),
        "c.tar.gz",
        &gz(&tar_bytes(&[
            T::file("a.txt", b"A-new"),
            T::file("b.txt", b"B-new"),
            T::file("c.txt", b"C-new"),
        ])),
    );
    let a = open(&t);
    let dest = tempdir().unwrap();
    for n in ["a", "b", "c"] {
        fs::write(dest.path().join(format!("{n}.txt")), format!("{n}-old")).unwrap();
    }
    let mut n = 0;
    let run = extract(
        &a,
        &["/a.txt", "/b.txt", "/c.txt"],
        dest.path(),
        |e| match e {
            JobEvent::AskConflict { .. } => {
                n += 1;
                Some(match n {
                    1 => JobReply::Overwrite,
                    2 => JobReply::Skip,
                    _ => JobReply::OverwriteAll,
                })
            }
            _ => None,
        },
    );
    assert_eq!(run.asked.len(), 3);
    assert_eq!(
        fs::read_to_string(dest.path().join("a.txt")).unwrap(),
        "A-new"
    );
    assert_eq!(
        fs::read_to_string(dest.path().join("b.txt")).unwrap(),
        "b-old"
    );
    assert_eq!(
        fs::read_to_string(dest.path().join("c.txt")).unwrap(),
        "C-new"
    );
    assert_eq!((run.summary.success, run.summary.skipped), (2, 1));
    // 중단하면 남은 항목을 쓰지 않는다
    for n in ["a", "b", "c"] {
        fs::write(dest.path().join(format!("{n}.txt")), format!("{n}-old")).unwrap();
    }
    let run = extract(&a, &["/a.txt", "/b.txt", "/c.txt"], dest.path(), |e| {
        matches!(e, JobEvent::AskConflict { .. }).then_some(JobReply::Cancel)
    });
    assert!(run.cancelled);
    assert_eq!(
        fs::read_to_string(dest.path().join("a.txt")).unwrap(),
        "a-old"
    );
    assert_clean(dest.path());
}

// ───────── 10. 손상·불일치 ─────────

#[test]
fn corrupt_mismatched_and_empty_files_report_errors() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let zip = sample_entries_zip();
    let tgz = gz(&sample_entries_tar());
    let tar = sample_entries_tar();
    let msg = "압축 파일이 아니거나 손상되었습니다";
    let cases: Vec<(&str, PathBuf)> = vec![
        ("빈 파일", write(d.path(), "empty.zip", b"")),
        (
            "텍스트",
            write(d.path(), "text.zip", b"hello world, not an archive"),
        ),
        (
            "zip 절단",
            write(d.path(), "cut.zip", &zip[..zip.len() / 2]),
        ),
        (
            "tgz 절단",
            write(d.path(), "cut.tar.gz", &tgz[..tgz.len() - 20]),
        ),
        (
            "tar 절단",
            write(d.path(), "cut.tar", &tar[..tar.len().min(1100) - 700]),
        ),
        ("확장자 zip, 내용 gz", write(d.path(), "lie.zip", &tgz)),
        ("확장자 tgz, 내용 zip", write(d.path(), "lie.tgz", &zip)),
        ("확장자 tar, 내용 zip", write(d.path(), "lie.tar", &zip)),
        (
            "gz지만 tar가 아님",
            write(
                d.path(),
                "plain.tar.gz",
                &gz(b"just some text, definitely not a tar archive at all......"),
            ),
        ),
    ];
    for (label, path) in &cases {
        let e = open_with(path, cfg())
            .err()
            .unwrap_or_else(|| panic!("{label}: 열렸습니다"));
        assert_eq!(err_text(&e), msg, "{label}");
    }
    // 앱: 위치는 그대로이고 오류가 안내된다
    let dest = tempdir().unwrap();
    let mut s = state(d.path(), dest.path());
    load_local(&mut s, 0, d.path());
    for (label, path) in &cases {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        enter_archive(&mut s, 0, &name);
        assert!(s.panels[0].vfs.is_local(), "{label}");
        assert_eq!(s.panels[0].cwd, d.path(), "{label}");
        assert!(!s.panels[0].loading, "{label}");
        assert_eq!(status(&s), msg, "{label}");
        assert!(s.panels[0].open_cancel.is_none());
    }
    // 디렉터리가 아닌 일반 파일을 cd로 열려 해도 같다
    type_text(&mut s, "cd cut.zip");
    let e = key(&mut s, KeyCode::Enter);
    drive(&mut s, e);
    assert!(s.panels[0].vfs.is_local());
    assert_eq!(status(&s), msg);
}

// ───────── 11. 색인 취소 ─────────

/// 취소를 시험할 만큼 오래 걸리는 tar.gz(400 MiB의 0). 시험끼리 한 번만 만든다.
fn big_tar_gz() -> PathBuf {
    static BIG: std::sync::OnceLock<(tempfile::TempDir, PathBuf)> = std::sync::OnceLock::new();
    BIG.get_or_init(|| {
        let dir = tempdir().unwrap();
        let path = dir.path().join("huge.tar.gz");
        let mut enc = GzEncoder::new(fs::File::create(&path).unwrap(), Compression::fast());
        let size = 400u64 << 20;
        let mut t = T::file("zeros.bin", b"");
        t.declared = Some(size);
        enc.write_all(&header(&t)).unwrap();
        let chunk = vec![0u8; 1 << 20];
        for _ in 0..(size >> 20) {
            enc.write_all(&chunk).unwrap();
        }
        enc.write_all(&[0u8; 1024]).unwrap();
        enc.finish().unwrap();
        (dir, path)
    })
    .1
    .clone()
}

#[test]
fn indexing_can_be_cancelled_quickly() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let path = big_tar_gz();
    // 취소하지 않으면 시간이 꽤 걸리는 크기인지 확인한다
    let started = Instant::now();
    archive::open_in(
        &IndexCache::new(),
        &path,
        true,
        cfg(),
        &Cancel::new(),
        &|_| (),
    )
    .unwrap();
    let full = started.elapsed();
    assert!(
        full > Duration::from_millis(300),
        "표본이 너무 작습니다({full:?})"
    );
    let (tx, rx) = mpsc::channel();
    let cancel = Cancel::new();
    archive::spawn_open(tx, 0, path, 1, true, cfg(), cancel.clone());
    std::thread::sleep(Duration::from_millis(40));
    let t0 = Instant::now();
    cancel.cancel();
    loop {
        if let AppEvent::Opened { result, .. } = rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            assert!(result.is_err());
            break;
        }
    }
    let took = t0.elapsed();
    assert!(
        took < Duration::from_millis(100),
        "취소 후 종료까지 {took:?}"
    );
}

#[test]
fn esc_cancels_opening_and_keeps_the_location() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    symlink(big_tar_gz(), d.path().join("huge.tar.gz")).unwrap();
    let dest = tempdir().unwrap();
    let mut s = state(d.path(), dest.path());
    load_local(&mut s, 0, d.path());
    cursor_to(&mut s, 0, "huge.tar.gz");
    let mut effects = key(&mut s, KeyCode::Enter);
    let Some(Effect::OpenArchive {
        panel,
        path,
        r#gen,
        by_ext,
    }) = effects.pop()
    else {
        panic!("OpenArchive가 아닙니다")
    };
    assert!(s.panels[0].loading && s.panels[0].open_cancel.is_some());
    let (tx, rx) = mpsc::channel();
    let cancel = s.panels[panel].open_cancel.clone().unwrap();
    archive::spawn_open(tx, panel, path, r#gen, by_ext, s.config.archive, cancel);
    // 진행 중 화면 문구
    assert!(has(&s, "압축 색인 중… 0개"), "{}", screen(&s));
    std::thread::sleep(Duration::from_millis(30));
    let t0 = Instant::now();
    key(&mut s, KeyCode::Esc);
    assert!(s.panels[0].open_cancel.is_none() && !s.panels[0].loading);
    assert_eq!(status(&s), "취소");
    // 늦게 도착하는 결과는 무시된다
    loop {
        let ev = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let done = matches!(ev, AppEvent::Opened { .. });
        update(&mut s, ev);
        if done {
            break;
        }
    }
    assert!(t0.elapsed() < Duration::from_millis(150));
    assert!(s.panels[0].vfs.is_local());
    assert_eq!(s.panels[0].cwd, d.path());
}

// ───────── 12. F3 보기(Stage) ─────────

#[test]
fn view_stages_a_file_and_cleans_up() {
    let d = tempdir().unwrap();
    let tgz = write(
        d.path(),
        "v.tar.gz",
        &gz(&tar_bytes(&[
            T::dir("d/"),
            T::file("d/보기 파일.txt", "본문".as_bytes()),
        ])),
    );
    let zip = write(
        d.path(),
        "v.zip",
        &zip_bytes(&[Z::file("보기 파일.txt", "본문".as_bytes()).deflated()]),
    );
    for (archive_file, inner) in [(tgz, true), (zip, false)] {
        let dest = tempdir().unwrap();
        let mut s = state(d.path(), dest.path());
        load_local(&mut s, 0, d.path());
        enter_archive(
            &mut s,
            0,
            archive_file.file_name().unwrap().to_str().unwrap(),
        );
        assert_eq!(s.panels[0].vfs.kind(), VfsKind::Archive);
        if inner {
            cursor_to(&mut s, 0, "d");
            let e = key(&mut s, KeyCode::Enter);
            drive(&mut s, e);
        }
        cursor_to(&mut s, 0, "보기 파일.txt");
        let effect = key(&mut s, KeyCode::F(3)).pop().expect("Stage 작업");
        let dir = s.stage.as_ref().unwrap().path().to_owned();
        let effects = run_job(&mut s, effect, |e| {
            assert!(!matches!(e, JobEvent::AskError { .. }), "{e:?}");
            None
        });
        let [Effect::OpenPager(path)] = effects.as_slice() else {
            panic!("뷰어가 열리지 않았습니다")
        };
        assert_eq!(fs::read_to_string(path).unwrap(), "본문");
        assert!(dir.exists());
        update(
            &mut s,
            AppEvent::InteractiveDone {
                label: "보기".into(),
                result: Ok("종료 코드 0".into()),
            },
        );
        assert!(
            s.stage.is_none() && !dir.exists(),
            "뷰어 종료 후 임시 디렉터리가 남았습니다"
        );
    }
}

#[test]
fn view_limit_comes_from_config_and_errors_clean_up() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let z = write(
        d.path(),
        "big.zip",
        &zip_bytes(&[
            Z::file("big.txt", &vec![b'a'; 5000]),
            Z::file("bad.txt", b"zzzz"),
        ]),
    );
    let dest = tempdir().unwrap();
    let mut s = state(d.path(), dest.path());
    s.config.archive.view_max_bytes = 1000;
    load_local(&mut s, 0, d.path());
    enter_archive(&mut s, 0, "big.zip");
    assert_eq!(s.panels[0].vfs.limits().unwrap().view_max_bytes, 1000);
    cursor_to(&mut s, 0, "big.txt");
    let effects = key(&mut s, KeyCode::F(3));
    assert!(effects.is_empty());
    assert_eq!(status(&s), vfs::msg::TOO_BIG);
    assert!(s.stage.is_none());
    let _ = z;
}

// ───────── 13. 읽기 전용 거절 ─────────

#[test]
fn read_only_rejections_have_exact_messages() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    write(d.path(), "r.zip", &zip_bytes(&[Z::file("a.txt", b"a")]));
    let local_dir = tempdir().unwrap();
    fs::write(local_dir.path().join("l.txt"), "l").unwrap();
    let mut s = state(d.path(), local_dir.path());
    load_local(&mut s, 0, d.path());
    load_local(&mut s, 1, local_dir.path());
    enter_archive(&mut s, 0, "r.zip");
    cursor_to(&mut s, 0, "a.txt");
    let ro = "압축 파일 안에서는 변경할 수 없습니다(읽기 전용)";
    let mv = "압축 파일 안의 항목은 이동할 수 없습니다. 복사를 사용하세요";
    for (k, m) in [
        (KeyCode::F(8), ro),
        (KeyCode::F(6), mv),
        (KeyCode::F(7), ro),
    ] {
        s.status = None;
        key(&mut s, k);
        assert_eq!(status(&s), m, "{k:?}");
        assert!(s.dialog.is_none());
    }
    // 이름 변경은 팔레트로만 닿는다
    key(&mut s, KeyCode::Esc);
    type_text(&mut s, "9");
    type_text(&mut s, "Rename");
    s.status = None;
    key(&mut s, KeyCode::Enter);
    assert_eq!(status(&s), ro);
    s.status = None;
    key(&mut s, KeyCode::F(4));
    assert_eq!(status(&s), vfs::msg::EDIT);
    // 압축 패널로 복사
    s.active = 1;
    cursor_to(&mut s, 1, "l.txt");
    s.status = None;
    key(&mut s, KeyCode::F(5));
    assert_eq!(status(&s), "압축 파일 안으로는 복사할 수 없습니다");
    assert!(s.dialog.is_none());
}

// ───────── 14. 색인 캐시 ─────────

#[test]
fn index_cache_is_shared_and_invalidated_by_changes() {
    let d = tempdir().unwrap();
    let p = write(d.path(), "c.zip", &zip_bytes(&[Z::file("a.txt", b"a")]));
    let cache = IndexCache::new();
    let c = Cancel::new();
    let a = archive::open_in(&cache, &p, true, cfg(), &c, &|_| ()).unwrap();
    let b = archive::open_in(&cache, &p, true, cfg(), &c, &|_| ()).unwrap();
    assert_eq!(cache.builds(), 1);
    assert!(Arc::ptr_eq(a.index(), b.index()));
    assert_eq!(a.id(), b.id());
    // 파일이 바뀌면(크기) 새로 색인한다
    fs::write(
        &p,
        zip_bytes(&[Z::file("a.txt", b"a"), Z::file("b.txt", b"b")]),
    )
    .unwrap();
    let n = archive::open_in(&cache, &p, true, cfg(), &c, &|_| ()).unwrap();
    assert_eq!(cache.builds(), 2);
    assert_ne!(n.id(), a.id());
    assert_eq!(names_in(&n, "/"), ["a.txt", "b.txt"]);
    // 다섯 번째 압축이 들어오면 가장 오래된 것이 밀려난다
    for i in 0..5 {
        let q = write(
            d.path(),
            &format!("q{i}.zip"),
            &zip_bytes(&[Z::file("x", &[i])]),
        );
        archive::open_in(&cache, &q, true, cfg(), &c, &|_| ()).unwrap();
    }
    assert_eq!(cache.builds(), 7);
    archive::open_in(&cache, &p, true, cfg(), &c, &|_| ()).unwrap();
    assert_eq!(cache.builds(), 8);
    // 양쪽 패널에서 같은 압축을 열면 같은 색인을 쓴다(전역 캐시)
    let dest = tempdir().unwrap();
    let mut s = state(d.path(), dest.path());
    load_local(&mut s, 0, d.path());
    load_local(&mut s, 1, d.path());
    enter_archive(&mut s, 0, "c.zip");
    enter_archive(&mut s, 1, "c.zip");
    assert_eq!(s.panels[0].vfs, s.panels[1].vfs);
}

// ───────── 15. 나가기와 커서 복원, 화면 ─────────

#[test]
fn leaving_the_archive_restores_the_cursor_and_title_shows_badge() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    fs::write(d.path().join("a.txt"), "a").unwrap();
    write(
        d.path(),
        "보고서 최종.zip",
        &zip_bytes(&[
            Z::dir("기획/"),
            Z::dir("기획/초안/"),
            Z::file("기획/초안/메모.txt", b"m"),
        ]),
    );
    fs::write(d.path().join("z.txt"), "z").unwrap();
    let other = tempdir().unwrap();
    let mut s = state(d.path(), other.path());
    load_local(&mut s, 0, d.path());
    enter_archive(&mut s, 0, "보고서 최종.zip");
    assert_eq!(s.panels[0].label(), "보고서 최종.zip:/");
    assert_eq!(names(&s, 0), ["..", "기획"]);
    assert!(
        has(&s, "보고서 최종.zip:/") && has(&s, "[압축]"),
        "{}",
        screen(&s)
    );
    // 내부 이동
    enter_archive(&mut s, 0, "기획");
    enter_archive(&mut s, 0, "초안");
    assert_eq!(s.panels[0].label(), "보고서 최종.zip:/기획/초안");
    assert!(has(&s, "보고서 최종.zip:/기획/초안"));
    // 위로
    let e = key(&mut s, KeyCode::PageUp);
    let _ = e;
    s.panels[0].cursor = 0;
    let e = key(&mut s, KeyCode::Enter);
    drive(&mut s, e);
    assert_eq!(s.panels[0].label(), "보고서 최종.zip:/기획");
    s.panels[0].cursor = 0;
    let e = key(&mut s, KeyCode::Enter);
    drive(&mut s, e);
    assert_eq!(s.panels[0].label(), "보고서 최종.zip:/");
    // 압축 루트에서 `..`: 압축이 있던 로컬 디렉터리로, 커서는 그 압축 파일에
    s.panels[0].cursor = 0;
    let e = key(&mut s, KeyCode::Enter);
    drive(&mut s, e);
    assert!(s.panels[0].vfs.is_local());
    assert_eq!(s.panels[0].cwd, d.path());
    let cur = s.panels[0].get_entry(s.panels[0].cursor).unwrap();
    assert_eq!(cur.display, "보고서 최종.zip");
    assert!(!has(&s, "[압축]"));
    // 다시 들어가 Ctrl+PgUp(상위)으로도 나온다
    enter_archive(&mut s, 0, "보고서 최종.zip");
    let e = update(
        &mut s,
        AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::PageUp, M::CONTROL))),
    );
    drive(&mut s, e);
    assert!(s.panels[0].vfs.is_local());
    // `cd -`는 압축으로 돌아간다
    type_text(&mut s, "cd -");
    let e = key(&mut s, KeyCode::Enter);
    drive(&mut s, e);
    assert_eq!(s.panels[0].vfs.kind(), VfsKind::Archive);
}

// ───────── 진입 경로 ─────────

#[test]
fn enter_cd_and_open_as_archive_open_archives() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let z = zip_bytes(&[Z::file("안 파일.txt", b"in")]);
    write(d.path(), "a.zip", &z);
    write(d.path(), "문서.docx", &z);
    write(d.path(), "x.xz", b"\xfd7zXZ\x00");
    write(d.path(), "plain.txt", b"hello");
    let other = tempdir().unwrap();
    let mut s = state(d.path(), other.path());
    load_local(&mut s, 0, d.path());
    // docx는 Enter로 열지 않는다
    cursor_to(&mut s, 0, "문서.docx");
    assert!(key(&mut s, KeyCode::Enter).is_empty());
    assert!(s.panels[0].vfs.is_local());
    // 미지원 형식 안내
    cursor_to(&mut s, 0, "x.xz");
    s.status = None;
    assert!(key(&mut s, KeyCode::Enter).is_empty());
    assert_eq!(status(&s), "지원하지 않는 압축 형식입니다(.xz)");
    // OpenAsArchive는 내용(매직 바이트)으로 연다
    cursor_to(&mut s, 0, "문서.docx");
    key(&mut s, KeyCode::Char('9')); // 팔레트가 아닌 명령줄 입력이므로 지운다
    s.cmdline = Default::default();
    let effect = {
        // 팔레트에서 선택하는 경로를 그대로 따른다
        let mut ev = vec![];
        ev.extend(key(&mut s, KeyCode::Esc));
        type_text(&mut s, "9");
        type_text(&mut s, "OpenAsArchive");
        ev.extend(key(&mut s, KeyCode::Enter));
        ev
    };
    drive(&mut s, effect);
    assert_eq!(s.panels[0].vfs.kind(), VfsKind::Archive);
    assert_eq!(names(&s, 0), ["..", "안 파일.txt"]);
    // 일반 텍스트 파일은 내용이 압축이 아니라 오류
    let e = key(&mut s, KeyCode::PageUp);
    let _ = e;
    s.panels[0].cursor = 0;
    let e = key(&mut s, KeyCode::Enter);
    drive(&mut s, e);
    cursor_to(&mut s, 0, "plain.txt");
    let e = s.panels[0].open_archive(0, d.path().join("plain.txt"), false);
    drive(&mut s, vec![e]);
    assert_eq!(status(&s), "압축 파일이 아니거나 손상되었습니다");
    // cd 로 진입
    type_text(&mut s, "cd a.zip");
    let e = key(&mut s, KeyCode::Enter);
    drive(&mut s, e);
    assert_eq!(s.panels[0].vfs.kind(), VfsKind::Archive);
    assert_eq!(s.panels[0].label(), "a.zip:/");
    // 압축 안에서는 셸 명령이 막힌다
    type_text(&mut s, "ls");
    key(&mut s, KeyCode::Enter);
    assert_eq!(status(&s), vfs::msg::SHELL);
    // 압축 안의 파일 Enter 는 안내만
    s.cmdline = Default::default();
    cursor_to(&mut s, 0, "안 파일.txt");
    key(&mut s, KeyCode::Enter);
    assert_eq!(status(&s), vfs::msg::ENTER_FILE);
    let _ = Action::OpenAsArchive;
}

// ───────── 복사(=해제) 규칙 ─────────

#[test]
fn extraction_applies_modes_times_and_creates_empty_dirs() {
    let d = tempdir().unwrap();
    let mut setuid = Z::file("tools/run.sh", b"#!/bin/sh\n");
    setuid.mode = Some(0o104755);
    let mut sticky_dir = Z::dir("tools/");
    sticky_dir.mode = Some(0o041777);
    let mut ro = Z::file("ro.txt", b"ro");
    ro.mode = Some(0o100400);
    let mut nomode = Z::file("nomode.txt", b"n");
    nomode.mode = None;
    let z = write(
        d.path(),
        "m.zip",
        &zip_bytes(&[sticky_dir, setuid, ro, nomode, Z::dir("빈 폴더/")]),
    );
    let a = open(&z);
    let dest = tempdir().unwrap();
    let run = extract(
        &a,
        &["/tools", "/ro.txt", "/nomode.txt", "/빈 폴더"],
        dest.path(),
        no_q,
    );
    assert_eq!(run.summary.failed, 0);
    let mode = |p: &str| {
        fs::metadata(dest.path().join(p))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777
    };
    assert_eq!(mode("tools/run.sh"), 0o755, "setuid 제거");
    assert_eq!(mode("tools"), 0o777, "sticky 제거");
    assert_eq!(mode("ro.txt"), 0o400);
    assert_eq!(mode("nomode.txt"), 0o644);
    assert_eq!(mode("빈 폴더"), 0o755);
    assert!(dest.path().join("빈 폴더").is_dir());
    // 2024-05-06 12:00:00(현지) 근처의 시각이 적용된다
    let m = fs::metadata(dest.path().join("ro.txt"))
        .unwrap()
        .modified()
        .unwrap();
    let year = chrono::DateTime::<chrono::Local>::from(m)
        .format("%Y-%m-%d")
        .to_string();
    assert_eq!(year, "2024-05-06");
}

#[test]
fn cancelling_extraction_removes_partial_file() {
    let d = tempdir().unwrap();
    let z = write(
        d.path(),
        "p.zip",
        &zip_bytes(&[
            Z::file("a.bin", &vec![7u8; 64 << 20]).deflated(),
            Z::file("b.bin", b"b"),
        ]),
    );
    let a = open(&z);
    let dest = tempdir().unwrap();
    let mut cancelled = false;
    let run = extract(&a, &["/a.bin", "/b.bin"], dest.path(), |e| {
        if matches!(e, JobEvent::Progress { done_bytes, .. } if *done_bytes > 0) && !cancelled {
            cancelled = true;
            return Some(JobReply::Cancel);
        }
        None
    });
    assert!(run.cancelled || !cancelled);
    assert_clean(dest.path());
    assert!(!dest.path().join("a.bin").exists() || run.summary.success > 0);
}

#[test]
fn non_utf8_names_keep_raw_bytes_on_extraction() {
    use std::os::unix::ffi::OsStrExt;
    let d = tempdir().unwrap();
    let z = write(
        d.path(),
        "raw.zip",
        &zip_bytes(&[Z::file("x", b"cp949-ish").raw_name(b"\xb0\xa1\xb3\xaa.txt")]),
    );
    let a = open(&z);
    let entries = a.list(Path::new("/"), &Cancel::new()).unwrap().entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name.as_bytes(), b"\xb0\xa1\xb3\xaa.txt");
    assert!(entries[0].display.contains('\u{fffd}'));
    let dest = tempdir().unwrap();
    let src = PathBuf::from("/").join(&entries[0].name);
    let run = extract(&a, &[src], dest.path(), skip_all);
    assert_eq!(run.summary.success, 1);
    assert_eq!(
        fs::read(
            dest.path()
                .join(std::ffi::OsStr::from_bytes(b"\xb0\xa1\xb3\xaa.txt"))
        )
        .unwrap(),
        b"cp949-ish"
    );
}

// ───────── [archive] 설정 ─────────

#[test]
fn archive_config_parses_and_warns() {
    let d = tempdir().unwrap();
    let ok = write(
        d.path(),
        "ok.toml",
        b"[archive]\nmax_entries = 10\nmax_extract_bytes = 2000\nmax_file_bytes = 1000\nview_max_bytes = 500\n",
    );
    let l = sel::config::load(Some(&ok));
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    assert_eq!(
        l.config.archive,
        ArchiveConfig {
            max_entries: 10,
            max_extract_bytes: 2000,
            max_file_bytes: 1000,
            view_max_bytes: 500
        }
    );
    let bad = write(
        d.path(),
        "bad.toml",
        "[archive]\nmax_entries = 0\nmax_extract_bytes = -5\nmax_file_bytes = \"큼\"\nview_max_bytes = 7\nmystery = 1\n".as_bytes(),
    );
    let l = sel::config::load(Some(&bad));
    let warned: Vec<_> = l.warnings.iter().map(|w| w.path.clone()).collect();
    for k in [
        "archive.max_entries",
        "archive.max_extract_bytes",
        "archive.max_file_bytes",
        "archive.mystery",
    ] {
        assert!(warned.contains(&k.to_string()), "{k} {warned:?}");
    }
    assert!(!warned.contains(&"archive.view_max_bytes".to_string()));
    let defaults = ArchiveConfig::default();
    assert_eq!(l.config.archive.max_entries, defaults.max_entries);
    assert_eq!(
        l.config.archive.max_extract_bytes,
        defaults.max_extract_bytes
    );
    assert_eq!(l.config.archive.max_file_bytes, defaults.max_file_bytes);
    assert_eq!(l.config.archive.view_max_bytes, 7);
    assert_eq!(defaults.max_entries, 200_000);
    assert_eq!(defaults.max_extract_bytes, 8 << 30);
    assert_eq!(defaults.max_file_bytes, 4 << 30);
    assert_eq!(defaults.view_max_bytes, 64 << 20);
    // 예제 설정에 섹션이 주석으로 들어 있다
    let sample = include_str!("../src/config.sample.toml");
    for k in [
        "# [archive]",
        "# max_entries",
        "# max_extract_bytes",
        "# max_file_bytes",
        "# view_max_bytes",
    ] {
        assert!(sample.contains(k), "{k}");
    }
}
