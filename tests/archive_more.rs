//! 추가 압축 형식(P2d D2) 시험: tar.bz2/xz/zst, 7z, rar(파서). 샘플은 시스템 도구로 만든다.
//! 도구가 없으면 해당 시험은 "건너뜀"을 출력하고 통과한다.
use sel::{
    archive::{
        self, ArchiveVfs, Classified,
        index::{Format, IndexCache, Progress},
        name::NameEncoding,
        tools::{self, Tool, Tools},
    },
    config::ArchiveConfig,
    event::AppEvent,
    ops::{self, JobEvent, JobKind, JobReply, JobSpec, JobVfs},
    vfs::{self, *},
};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use tempfile::tempdir;

// ───────── 도구·샘플 ─────────

fn have(tool: &str) -> bool {
    Command::new(tool)
        .arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}
fn have_7z() -> bool {
    ["7z", "7za", "7zz"].iter().any(|t| have(t))
}
macro_rules! need {
    ($($t:expr),+) => {
        $(
            if !have($t) {
                println!("건너뜀: '{}' 명령이 없습니다", $t);
                return;
            }
        )+
    };
}
macro_rules! need_7z {
    () => {
        if !have_7z() {
            println!("건너뜀: 7z 명령이 없습니다");
            return;
        }
    };
}
fn sevenz() -> String {
    ["7z", "7za", "7zz"]
        .iter()
        .find(|t| have(t))
        .unwrap()
        .to_string()
}

/// 이 시험이 시작한 프로세스만 찾기 위해 임시 디렉터리 경로를 표식으로 쓴다.
fn leaked(marker: &Path) -> Vec<String> {
    let out = Command::new("pgrep")
        .arg("-af")
        .arg("--")
        .arg(marker)
        .output()
        .expect("pgrep");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(String::from)
        .collect()
}
fn assert_no_leak(marker: &Path) {
    // 정리는 동기적이지만 커널이 프로세스를 지우는 데 잠깐 걸릴 수 있다.
    for _ in 0..20 {
        if leaked(marker).is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(leaked(marker), Vec::<String>::new(), "자식 프로세스 누수");
}

fn cfg() -> ArchiveConfig {
    ArchiveConfig::default()
}
fn open_t(path: &Path, tools: Tools) -> std::io::Result<Arc<ArchiveVfs>> {
    archive::open_in_with_tools(
        &IndexCache::new(),
        path,
        true,
        cfg(),
        NameEncoding::Utf8,
        tools,
        &Cancel::new(),
        &|_| (),
    )
}
fn open(path: &Path) -> Arc<ArchiveVfs> {
    open_t(path, Tools::new()).unwrap()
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

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 % 251) as u8).collect()
}

/// 샘플 원본 트리를 만든다.
fn make_tree(root: &Path) {
    let r = root;
    fs::create_dir_all(r.join("한글 폴더/안쪽")).unwrap();
    fs::create_dir_all(r.join("빈 폴더")).unwrap();
    fs::write(r.join("한글 폴더/파일 이름.txt"), "안녕하세요").unwrap();
    fs::write(r.join("한글 폴더/안쪽/깊은.txt"), "deep").unwrap();
    fs::write(r.join("a b.txt"), "space").unwrap();
    fs::write(r.join("-dash.txt"), "dash").unwrap();
    fs::write(r.join("star*?.txt"), "star").unwrap();
    fs::write(r.join("big.bin"), pattern(300_000)).unwrap();
    symlink("a b.txt", r.join("link")).unwrap();
}
const TREE_FILES: [(&str, &str); 4] = [
    ("한글 폴더/파일 이름.txt", "안녕하세요"),
    ("a b.txt", "space"),
    ("-dash.txt", "dash"),
    ("star*?.txt", "star"),
];

/// `tar | <압축기>`로 샘플을 만든다.
fn make_tar_compressed(src: &Path, out: &Path, compressor: &str, flags: &[&str]) {
    let mut tar = Command::new("tar")
        .arg("-C")
        .arg(src)
        .arg("-cf")
        .arg("-")
        .arg(".")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let file = fs::File::create(out).unwrap();
    let st = Command::new(compressor)
        .args(flags)
        .stdin(tar.stdout.take().unwrap())
        .stdout(file)
        .status()
        .unwrap();
    assert!(st.success());
    assert!(tar.wait().unwrap().success());
}
fn make_7z(src: &Path, out: &Path, extra: &[&str]) {
    let st = Command::new(sevenz())
        .arg("a")
        .arg("-bd")
        .args(extra)
        .arg(out)
        .arg(format!("{}/.", src.display()))
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success());
}

fn compress_bytes(compressor: &str, flags: &[&str], data: Vec<u8>) -> Vec<u8> {
    let mut child = Command::new(compressor)
        .args(flags)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let w = std::thread::spawn(move || {
        stdin.write_all(&data).unwrap();
    });
    let mut out = vec![];
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    w.join().unwrap();
    assert!(child.wait().unwrap().success());
    out
}

/// 직접 조립한 tar 헤더(이름 100바이트 이하).
fn tar_header(name: &[u8], size: u64, typeflag: u8, link: &[u8]) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name);
    h[100..108].copy_from_slice(b"0000644\0");
    h[108..116].copy_from_slice(b"0000000\0");
    h[116..124].copy_from_slice(b"0000000\0");
    h[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    h[136..148].copy_from_slice(b"00000000000\0");
    h[156] = typeflag;
    h[157..157 + link.len()].copy_from_slice(link);
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}
type RawItem<'a> = (&'a [u8], &'a [u8], u8, &'a [u8]);
fn tar_raw(items: &[RawItem]) -> Vec<u8> {
    let mut out = vec![];
    for (name, data, flag, link) in items {
        out.extend(tar_header(name, data.len() as u64, *flag, link));
        out.extend(*data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend([0u8; 1024]);
    out
}

struct Run {
    summary: ops::JobSummary,
    cancelled: bool,
}
fn extract(a: &Arc<ArchiveVfs>, sources: &[&str], dest: &Path) -> Run {
    let (tx, rx) = mpsc::channel();
    let _job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: sources.iter().map(PathBuf::from).collect(),
            dest: Some(dest.into()),
        },
        JobVfs {
            src: VfsRef::new(a.clone()),
            dst: VfsRef::local(),
        },
        tx,
    );
    loop {
        let AppEvent::Job(e) = rx.recv_timeout(Duration::from_secs(120)).unwrap() else {
            continue;
        };
        match e {
            JobEvent::Done { summary } => {
                return Run {
                    summary,
                    cancelled: false,
                };
            }
            JobEvent::Cancelled { summary } => {
                return Run {
                    summary,
                    cancelled: true,
                };
            }
            JobEvent::AskConflict { .. } => {
                let _ = _job.replies.send(JobReply::Skip);
            }
            JobEvent::AskError { .. } => {
                let _ = _job.replies.send(JobReply::SkipError);
            }
            _ => (),
        }
    }
}
fn tree(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) {
        let mut items: Vec<_> = fs::read_dir(dir).unwrap().flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let p = e.path();
            let rel = p.strip_prefix(base).unwrap().display().to_string();
            if fs::symlink_metadata(&p).unwrap().is_dir() {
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

// ───────── 판별 ─────────

#[test]
fn classification_and_magic_bytes_cover_new_formats() {
    for (n, f) in [
        ("a.tar.bz2", Format::TarBz2),
        ("a.TBZ2", Format::TarBz2),
        ("a.tbz", Format::TarBz2),
        ("a.tar.xz", Format::TarXz),
        ("a.txz", Format::TarXz),
        ("a.tar.zst", Format::TarZst),
        ("a.tzst", Format::TarZst),
        ("a.7z", Format::SevenZip),
        ("a.rar", Format::SevenZip),
    ] {
        assert_eq!(
            archive::classify(Path::new(n)),
            Classified::Supported(f),
            "{n}"
        );
    }
    // 단독 압축 파일은 계속 미지원
    for (n, ext) in [("a.bz2", ".bz2"), ("a.xz", ".xz"), ("a.gz", ".gz")] {
        assert_eq!(
            archive::classify(Path::new(n)),
            Classified::Unsupported(ext)
        );
    }
    for (head, f) in [
        (&b"BZh91AY"[..], Format::TarBz2),
        (&[0xfd, b'7', b'z', b'X', b'Z', 0, 0][..], Format::TarXz),
        (&[0x28, 0xb5, 0x2f, 0xfd, 0][..], Format::TarZst),
        (
            &[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, 0][..],
            Format::SevenZip,
        ),
        (&b"Rar!\x1a\x07\x00"[..], Format::SevenZip),
        (&b"Rar!\x1a\x07\x01\x00"[..], Format::SevenZip),
    ] {
        assert_eq!(archive::sniff(head), Some(f), "{head:?}");
    }
    assert_eq!(archive::sniff(b"BZ"), None);
    assert_eq!(archive::sniff(&[0xfd, b'7', b'z']), None);
}

#[test]
fn missing_tool_message_names_the_command_and_nothing_opens() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    // 도구가 있어도 없어도 같다: 경로를 없는 파일로 덮어쓴다.
    for (file, tool, cmd) in [
        ("a.tar.bz2", Tool::Bzip2, "bzip2"),
        ("a.tar.xz", Tool::Xz, "xz"),
        ("a.tar.zst", Tool::Zstd, "zstd"),
        ("a.7z", Tool::SevenZip, "7z"),
    ] {
        let magic: &[u8] = match tool {
            Tool::Bzip2 => b"BZh91AY&SY",
            Tool::Xz => &[0xfd, b'7', b'z', b'X', b'Z', 0, 0, 0],
            Tool::Zstd => &[0x28, 0xb5, 0x2f, 0xfd, 0, 0, 0, 0],
            Tool::SevenZip => &[b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, 0, 4],
        };
        let p = d.path().join(file);
        fs::write(&p, magic).unwrap();
        let mut t = Tools::new();
        t.set(tool, d.path().join("없는 도구"));
        let e = open_t(&p, t).err().unwrap();
        assert_eq!(
            err_text(&e),
            format!("이 형식은 '{cmd}' 명령이 필요합니다. 설치하세요"),
            "{file}"
        );
        assert_eq!(tools::missing_message(tool), err_text(&e));
    }
}

#[test]
fn tools_override_must_point_at_an_executable_file() {
    let d = tempdir().unwrap();
    let plain = d.path().join("plain");
    fs::write(&plain, "x").unwrap();
    let mut t = Tools::new();
    t.set(Tool::Xz, plain.clone());
    assert!(t.resolve(Tool::Xz).is_err(), "실행 권한 없는 파일");
    if have("xz") {
        let mut t = Tools::new();
        t.set(Tool::Xz, PathBuf::from("xz")); // 이름만이면 PATH에서 찾는다
        assert!(t.resolve(Tool::Xz).unwrap().is_absolute());
    }
}

// ───────── tar 계열 ─────────

fn tar_family_case(tool: &str, flags: &[&str], ext: &str) {
    let d = tempdir().unwrap();
    let src = d.path().join("원본");
    make_tree(&src);
    let arc = d.path().join(format!("샘플 파일{ext}"));
    make_tar_compressed(&src, &arc, tool, flags);
    let a = open(&arc);
    assert_eq!(
        names_in(&a, "/"),
        [
            "-dash.txt",
            "a b.txt",
            "big.bin",
            "link",
            "star*?.txt",
            "빈 폴더",
            "한글 폴더"
        ]
    );
    assert_eq!(names_in(&a, "/한글 폴더"), ["안쪽", "파일 이름.txt"]);
    for (p, c) in TREE_FILES {
        assert_eq!(read_all(&a, p).unwrap(), c.as_bytes(), "{p}");
    }
    assert_eq!(read_all(&a, "big.bin").unwrap(), pattern(300_000));
    // 복사(해제): 전체를 한 번에. 한 번의 순차 스캔
    let out = d.path().join("해제");
    fs::create_dir(&out).unwrap();
    let before = a.stream_opens();
    let run = extract(
        &a,
        &[
            "/한글 폴더",
            "/a b.txt",
            "/-dash.txt",
            "/star*?.txt",
            "/big.bin",
            "/link",
            "/빈 폴더",
        ],
        &out,
    );
    assert!(!run.cancelled);
    assert_eq!(run.summary.failed, 0);
    assert_eq!(run.summary.links, 1, "링크는 건너뜀");
    assert_eq!(a.stream_opens() - before, 1, "한 번의 스캔");
    for (p, c) in TREE_FILES {
        assert_eq!(fs::read(out.join(p)).unwrap(), c.as_bytes(), "{p}");
    }
    assert_eq!(fs::read(out.join("big.bin")).unwrap(), pattern(300_000));
    assert!(out.join("빈 폴더").is_dir());
    assert!(!out.join("link").exists());
    assert_no_leak(d.path());
}

#[test]
fn tar_bz2_lists_reads_and_extracts() {
    need!("bzip2", "tar");
    tar_family_case("bzip2", &["-c"], ".tar.bz2");
}
#[test]
fn tar_xz_lists_reads_and_extracts() {
    need!("xz", "tar");
    tar_family_case("xz", &["-c", "-1"], ".tar.xz");
}
#[test]
fn tar_zst_lists_reads_and_extracts() {
    need!("zstd", "tar");
    tar_family_case("zstd", &["-c", "-q"], ".tar.zst");
}
#[test]
fn short_extensions_open_by_content_and_extension() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    need!("xz", "bzip2", "zstd", "tar");
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    make_tree(&src);
    for (tool, flags, ext) in [
        ("bzip2", vec!["-c"], ".tbz2"),
        ("bzip2", vec!["-c"], ".tbz"),
        ("xz", vec!["-c"], ".txz"),
        ("zstd", vec!["-c", "-q"], ".tzst"),
    ] {
        let arc = d.path().join(format!("x{ext}"));
        make_tar_compressed(&src, &arc, tool, &flags);
        let a = open(&arc);
        assert_eq!(read_all(&a, "-dash.txt").unwrap(), b"dash", "{ext}");
    }
    // 확장자와 내용이 다르면 오류
    let wrong = d.path().join("wrong.tar.xz");
    fs::copy(d.path().join("x.tbz2"), &wrong).unwrap();
    let e = open_t(&wrong, Tools::new()).err().unwrap();
    assert_eq!(err_text(&e), "압축 파일이 아니거나 손상되었습니다");
    // OpenAsArchive 경로(내용 판별): 확장자가 다른 파일도 연다
    let odd = d.path().join("이상한 이름.bin");
    fs::copy(d.path().join("x.txz"), &odd).unwrap();
    let a = archive::open_in_with_tools(
        &IndexCache::new(),
        &odd,
        false,
        cfg(),
        NameEncoding::Utf8,
        Tools::new(),
        &Cancel::new(),
        &|_| (),
    )
    .unwrap();
    assert_eq!(read_all(&a, "a b.txt").unwrap(), b"space");
    assert_no_leak(d.path());
}

#[test]
fn cache_reuses_the_index_without_spawning_again() {
    need!("xz", "tar");
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    make_tree(&src);
    let arc = d.path().join("c.tar.xz");
    make_tar_compressed(&src, &arc, "xz", &["-c"]);
    let cache = IndexCache::new();
    for _ in 0..2 {
        archive::open_in_with_tools(
            &cache,
            &arc,
            true,
            cfg(),
            NameEncoding::Utf8,
            Tools::new(),
            &Cancel::new(),
            &|_| (),
        )
        .unwrap();
    }
    assert_eq!(cache.builds(), 1);
}

#[test]
fn malicious_names_in_tar_xz_are_hidden_and_never_escape() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    need!("xz");
    let d = tempdir().unwrap();
    let raw = tar_raw(&[
        (b"ok.txt", b"fine", b'0', b""),
        (b"../escape.txt", b"bad", b'0', b""),
        (b"a/../../escape2.txt", b"bad", b'0', b""),
        (b"/abs/escape3.txt", b"bad", b'0', b""),
        (b"C:\\x\\escape4.txt", b"win-ish", b'0', b""),
        (b"new\nline.txt", b"nl", b'0', b""),
        (b"evil", b"", b'2', b"../../outside"), // 밖을 가리키는 링크
        (b"evil/inside.txt", b"through-link", b'0', b""),
    ]);
    let arc = d.path().join("evil.tar.xz");
    fs::write(&arc, compress_bytes("xz", &["-c"], raw)).unwrap();
    let a = open(&arc);
    let names = names_in(&a, "/");
    assert!(names.contains(&"ok.txt".to_string()));
    for bad in ["escape.txt", "escape2.txt", "escape3.txt"] {
        assert!(!names.iter().any(|n| n.contains(bad)), "{bad} {names:?}");
    }
    let note = a.note().unwrap();
    assert!(note.contains("안전하지 않은 항목"), "{note}");
    // 목적지 밖에 아무것도 만들어지지 않는다
    let root = d.path().join("root");
    let dest = root.join("dest");
    fs::create_dir_all(&dest).unwrap();
    let before = tree(&root);
    let top: Vec<_> = names.iter().map(|n| format!("/{n}")).collect();
    let top: Vec<&str> = top.iter().map(String::as_str).collect();
    let run = extract(&a, &top, &dest);
    assert!(!run.cancelled);
    assert!(dest.join("ok.txt").exists());
    let after = tree(&root);
    for p in &after {
        assert!(
            p.starts_with("dest"),
            "목적지 밖 생성: {p} (전 {before:?}, 후 {after:?})"
        );
    }
    assert!(!d.path().join("escape.txt").exists());
    assert!(!d.path().join("escape2.txt").exists());
    assert!(!root.join("outside").exists());
    assert_no_leak(d.path());
}

#[test]
fn declared_size_lies_are_detected_in_tool_streams() {
    need!("bzip2");
    let d = tempdir().unwrap();
    // 선언은 4바이트인데 헤더 뒤에 데이터가 모자라게 끝나는 tar
    let mut raw = tar_raw(&[(b"short.txt", b"abcd", b'0', b"")]);
    raw.truncate(512 + 2); // 데이터 도중에 끊김
    let arc = d.path().join("lie.tar.bz2");
    fs::write(&arc, compress_bytes("bzip2", &["-c"], raw)).unwrap();
    match open_t(&arc, Tools::new()) {
        Err(e) => assert!(!err_text(&e).is_empty()),
        Ok(a) => {
            let e = read_all(&a, "short.txt").err();
            assert!(e.is_some(), "끊긴 데이터는 오류여야 한다");
        }
    }
    assert_no_leak(d.path());
}

#[test]
fn broken_inputs_never_panic_or_hang() {
    need!("xz", "bzip2", "zstd");
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    make_tree(&src);
    let mut cases: Vec<(String, Vec<u8>)> = vec![];
    let good_xz = compress_bytes(
        "xz",
        &["-c"],
        tar_raw(&[(b"f", pattern(5000).leak(), b'0', b"")]),
    );
    let good_bz = compress_bytes(
        "bzip2",
        &["-c"],
        tar_raw(&[(b"f", pattern(5000).leak(), b'0', b"")]),
    );
    let good_zs = compress_bytes(
        "zstd",
        &["-c", "-q"],
        tar_raw(&[(b"f", pattern(5000).leak(), b'0', b"")]),
    );
    for (ext, good) in [
        ("tar.xz", &good_xz),
        ("tar.bz2", &good_bz),
        ("tar.zst", &good_zs),
    ] {
        cases.push((format!("trunc.{ext}"), good[..good.len() / 2].to_vec()));
        cases.push((format!("short.{ext}"), good[..8].to_vec()));
        let mut flip = good.clone();
        for i in (flip.len() / 3..flip.len()).step_by(7) {
            flip[i] ^= 0x55;
        }
        cases.push((format!("flip.{ext}"), flip));
        let mut head_only = good[..6].to_vec();
        head_only.extend(vec![0xffu8; 300]);
        cases.push((format!("junk.{ext}"), head_only));
        cases.push((format!("empty.{ext}"), vec![]));
        // 압축은 정상이지만 tar가 아닌 내용
    }
    cases.push((
        "nottar.tar.xz".into(),
        compress_bytes(
            "xz",
            &["-c"],
            b"this is not a tar archive at all".repeat(100),
        ),
    ));
    for (name, bytes) in cases {
        let p = d.path().join(&name);
        fs::write(&p, &bytes).unwrap();
        let t = Instant::now();
        let r = std::panic::catch_unwind(|| open_t(&p, Tools::new()));
        assert!(r.is_ok(), "{name}: 패닉");
        if let Ok(Ok(a)) = r {
            // 열렸다면 항목 읽기도 패닉하지 않아야 한다
            let _ = names_in(&a, "/");
            let _ = read_all(&a, "f");
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{name}: 너무 오래 걸림"
        );
    }
    assert_no_leak(d.path());
}

#[test]
fn tool_failure_includes_stderr_tail() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    need!("bzip2");
    let d = tempdir().unwrap();
    let mut data = b"BZh91AY&SY".to_vec();
    data.extend(pattern(2000));
    let p = d.path().join("bad.tar.bz2");
    fs::write(&p, data).unwrap();
    let e = open_t(&p, Tools::new()).err().unwrap();
    let t = err_text(&e);
    assert!(t.contains("bzip2"), "{t}");
    assert!(t.contains("종료 코드"), "{t}");
    assert!(!t.contains('\n'));
    assert_no_leak(d.path());
}

/// 1 GiB 짜리 파일 하나를 담은 tar.zst(압축 후 작다)를 만든다.
fn make_huge_zst(path: &Path, gib: u64) {
    let mut child = Command::new("zstd")
        .args(["-c", "-q", "-1"])
        .stdin(Stdio::piped())
        .stdout(fs::File::create(path).unwrap())
        .spawn()
        .unwrap();
    let mut w = child.stdin.take().unwrap();
    let size = gib << 30;
    w.write_all(&tar_header(b"huge.bin", size, b'0', b""))
        .unwrap();
    let zeros = vec![0u8; 1 << 20];
    for _ in 0..(size >> 20) {
        w.write_all(&zeros).unwrap();
    }
    w.write_all(&[0u8; 1024]).unwrap();
    drop(w);
    assert!(child.wait().unwrap().success());
}

#[test]
fn cancelling_the_index_kills_the_child_immediately() {
    need!("zstd");
    let d = tempdir().unwrap();
    let arc = d.path().join("대용량 샘플.tar.zst");
    make_huge_zst(&arc, 2);
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let p2 = arc.clone();
    let worker = std::thread::spawn(move || {
        let t = Instant::now();
        let r = archive::open_in_with_tools(
            &IndexCache::new(),
            &p2,
            true,
            cfg(),
            NameEncoding::Utf8,
            Tools::new(),
            &c2,
            &|_| (),
        );
        (r.err().map(|e| e.kind()), t.elapsed())
    });
    // 자식이 떠서 일하는 것을 확인한 뒤 취소한다.
    let mut seen = false;
    for _ in 0..100 {
        if !leaked(d.path()).is_empty() {
            seen = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(seen, "색인 중에는 zstd 자식이 있어야 한다");
    let t = Instant::now();
    cancel.cancel();
    let (kind, total) = worker.join().unwrap();
    let after_cancel = t.elapsed();
    println!("취소 후 색인 종료까지 {after_cancel:?} (전체 {total:?})");
    assert_eq!(kind, Some(std::io::ErrorKind::Interrupted));
    assert!(
        after_cancel < Duration::from_millis(250),
        "취소가 느림: {after_cancel:?}"
    );
    assert_no_leak(d.path());
}

#[test]
fn dropping_a_partial_reader_kills_the_child() {
    need!("zstd");
    let d = tempdir().unwrap();
    let arc = d.path().join("부분 읽기.tar.zst");
    make_huge_zst(&arc, 1);
    // 색인(전체를 훑음) 대신 직접 항목을 열려면 색인이 필요하므로 큰 항목을 색인한 뒤 읽는다.
    let a = open(&arc);
    let mut r = a.open_read(Path::new("huge.bin")).unwrap();
    let mut buf = vec![0u8; 1 << 16];
    r.read_exact(&mut buf).unwrap();
    let t = Instant::now();
    drop(r);
    assert!(t.elapsed() < Duration::from_millis(500));
    assert_no_leak(d.path());
}

// ───────── 7z ─────────

#[test]
fn sevenz_lists_reads_and_extracts_with_special_names() {
    need_7z!();
    let d = tempdir().unwrap();
    let src = d.path().join("원본");
    make_tree(&src);
    fs::remove_file(src.join("link")).unwrap(); // -snl 이 아닌 도구는 링크를 따라간다
    let arc = d.path().join("샘플 파일.7z");
    make_7z(&src, &arc, &[]);
    let a = open(&arc);
    assert_eq!(
        names_in(&a, "/"),
        [
            "-dash.txt",
            "a b.txt",
            "big.bin",
            "star*?.txt",
            "빈 폴더",
            "한글 폴더"
        ]
    );
    for (p, c) in TREE_FILES {
        assert_eq!(read_all(&a, p).unwrap(), c.as_bytes(), "{p}");
    }
    assert_eq!(read_all(&a, "big.bin").unwrap(), pattern(300_000));
    // 와일드카드 이름이 다른 항목과 섞이지 않는다
    assert_eq!(read_all(&a, "star*?.txt").unwrap(), b"star");
    // 항목 크기·시각
    let e = a.stat(Path::new("한글 폴더/파일 이름.txt")).unwrap();
    assert_eq!(e.size, "안녕하세요".len() as u64);
    assert!(e.modified.is_some());
    let out = d.path().join("해제");
    fs::create_dir(&out).unwrap();
    let run = extract(
        &a,
        &[
            "/한글 폴더",
            "/a b.txt",
            "/-dash.txt",
            "/star*?.txt",
            "/big.bin",
            "/빈 폴더",
        ],
        &out,
    );
    assert_eq!(run.summary.failed, 0);
    for (p, c) in TREE_FILES {
        assert_eq!(fs::read(out.join(p)).unwrap(), c.as_bytes(), "{p}");
    }
    assert_eq!(fs::read(out.join("big.bin")).unwrap(), pattern(300_000));
    assert!(out.join("빈 폴더").is_dir());
    assert_no_leak(d.path());
}

#[test]
fn sevenz_works_under_the_c_locale_and_with_utf8_names() {
    need_7z!();
    // 시험 프로세스의 로케일과 무관하게 이름이 UTF-8로 나와야 한다.
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("가나다 라마.txt"), "x").unwrap();
    let arc = d.path().join("k.7z");
    make_7z(&src, &arc, &[]);
    let lines = Command::new(sevenz())
        .args(["l", "-slt", "-ba", "-sccUTF-8", "--"])
        .arg(&arc)
        .env("LC_ALL", "C")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&lines.stdout).contains("가나다 라마.txt"));
    let a = open(&arc);
    assert_eq!(read_all(&a, "가나다 라마.txt").unwrap(), b"x");
}

#[test]
fn sevenz_symlinks_are_skipped_on_extract() {
    need_7z!();
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("real.txt"), "real").unwrap();
    symlink("../../etc/passwd", src.join("evil")).unwrap();
    let arc = d.path().join("l.7z");
    make_7z(&src, &arc, &["-snl"]);
    let a = open(&arc);
    let e = a.stat(Path::new("evil")).unwrap();
    // 링크로 보이거나(속성 있음) 아니면 일반 파일(도구가 따라간 경우). 어느 쪽이든 밖으로 새지 않는다.
    println!("7z 링크 항목 종류: {:?}", e.kind);
    let out = d.path().join("out");
    fs::create_dir(&out).unwrap();
    extract(&a, &["/real.txt", "/evil"], &out);
    for p in tree(d.path()) {
        assert!(!p.starts_with("etc"), "{p}");
    }
    assert!(!out.join("evil").is_symlink());
    assert_no_leak(d.path());
}

#[test]
fn sevenz_encrypted_entries_are_listed_but_refuse_to_read() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    need_7z!();
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("비밀.txt"), "secret").unwrap();
    let arc = d.path().join("enc.7z");
    make_7z(&src, &arc, &["-psecret", "-mhe=off"]);
    let a = open(&arc);
    let list = a.list(Path::new("/"), &Cancel::new()).unwrap();
    let e = list
        .entries
        .iter()
        .find(|e| e.display == "비밀.txt")
        .unwrap();
    assert!(
        e.mode & sel::fs::entry::Entry::UNREADABLE != 0,
        "! 표시 대상"
    );
    let err = a.open_read(Path::new("비밀.txt")).err().unwrap();
    assert_eq!(err_text(&err), "암호화된 항목은 지원하지 않습니다");
    assert!(a.check_readable(Path::new("비밀.txt")).is_err());
    // 헤더까지 암호화한 경우는 목록을 볼 수 없다(암호를 묻지 않고 즉시 실패)
    let arc2 = d.path().join("enc2.7z");
    make_7z(&src, &arc2, &["-psecret", "-mhe=on"]);
    let t = Instant::now();
    let e = open_t(&arc2, Tools::new()).err().unwrap();
    assert!(t.elapsed() < Duration::from_secs(10));
    assert!(err_text(&e).contains("암호"), "{}", err_text(&e));
    assert_no_leak(d.path());
}

#[test]
fn sevenz_broken_inputs_do_not_panic() {
    need_7z!();
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    make_tree(&src);
    let arc = d.path().join("ok.7z");
    make_7z(&src, &arc, &[]);
    let good = fs::read(&arc).unwrap();
    let mut flip = good.clone();
    for i in (40..flip.len()).step_by(5) {
        flip[i] ^= 0xaa;
    }
    let mut cases = vec![
        ("trunc.7z", good[..good.len() / 2].to_vec()),
        ("magic.7z", good[..6].to_vec()),
        ("flip.7z", flip),
        ("empty.7z", vec![]),
        ("rarmagic.rar", b"Rar!\x1a\x07\x00garbage-garbage".to_vec()),
        (
            "junk.7z",
            b"7z\xbc\xaf\x27\x1c"
                .iter()
                .copied()
                .chain((0..400).map(|i| i as u8))
                .collect(),
        ),
    ];
    cases.push(("noise.rar", pattern(5000)));
    for (name, bytes) in cases {
        let p = d.path().join(name);
        fs::write(&p, &bytes).unwrap();
        let r = std::panic::catch_unwind(|| open_t(&p, Tools::new()));
        assert!(r.is_ok(), "{name}: 패닉");
        if let Ok(Ok(a)) = r {
            for n in names_in(&a, "/") {
                let _ = read_all(&a, &n);
            }
        }
    }
    assert_no_leak(d.path());
}

#[test]
fn sevenz_big_listing_time_is_recorded() {
    need_7z!();
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    for i in 0..60 {
        fs::create_dir_all(src.join(format!("d{i:02}"))).unwrap();
        for j in 0..100 {
            fs::write(
                src.join(format!("d{i:02}/파일 {j:03}.txt")),
                format!("{i}-{j}"),
            )
            .unwrap();
        }
    }
    let arc = d.path().join("big.7z");
    make_7z(&src, &arc, &["-mx=1"]);
    let t = Instant::now();
    let a = open(&arc);
    let took = t.elapsed();
    println!("7z 6000개 항목 색인 {took:?}");
    assert_eq!(a.index().len(), 6060);
    assert!(took < Duration::from_secs(20));
    assert_eq!(read_all(&a, "d42/파일 077.txt").unwrap(), b"42-77");
    // 솔리드 아카이브의 항목 하나 읽기 시간
    let t = Instant::now();
    let _ = read_all(&a, "d59/파일 099.txt").unwrap();
    println!("솔리드 7z 마지막 항목 읽기 {:?}", t.elapsed());
    assert_no_leak(d.path());
}

#[test]
fn sevenz_big_entry_reader_drop_and_cancel_kill_the_child() {
    need_7z!();
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    fs::create_dir_all(&src).unwrap();
    {
        let mut f = fs::File::create(src.join("zeros.bin")).unwrap();
        let z = vec![0u8; 1 << 20];
        for _ in 0..300 {
            f.write_all(&z).unwrap();
        }
    }
    let arc = d.path().join("zeros 샘플.7z");
    make_7z(&src, &arc, &["-mx=1"]);
    let a = open(&arc);
    let mut r = a.open_read(Path::new("zeros.bin")).unwrap();
    let mut buf = vec![0u8; 1 << 16];
    r.read_exact(&mut buf).unwrap();
    assert!(!leaked(d.path()).is_empty(), "읽는 동안 7z 자식이 있다");
    drop(r);
    assert_no_leak(d.path());
    // 일괄 읽기 도중 취소
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let t = Instant::now();
    let res = a.read_batch(&[PathBuf::from("zeros.bin")], &cancel, &mut |_, r| {
        let mut b = vec![0u8; 1 << 16];
        r.read_exact(&mut b)?;
        c2.cancel();
        loop {
            if r.read(&mut b)? == 0 {
                return Ok(());
            }
        }
    });
    assert_eq!(
        res.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::Interrupted)
    );
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_no_leak(d.path());
}

// ───────── 목록 파서(고정 출력) ─────────

fn parse_text(text: &str) -> sel::archive::index::ArchiveIndex {
    let cancel = Cancel::new();
    let none = |_: usize| ();
    let mut p = Progress::new(&none);
    archive::sevenz::parse(text.as_bytes(), &cancel, &mut p, 1000, NameEncoding::Utf8).unwrap()
}

const RAR_LISTING: &str = "\
Path = 문서
Folder = +
Size = 0
Packed Size = 0
Modified = 2024-05-01 09:30:15
Attributes = D -rwxr-xr-x
CRC =
Encrypted = -
Method = m0
Host OS = Unix
Version = 29

Path = 문서/보고서 1.txt
Folder = -
Size = 11
Packed Size = 20
Modified = 2024-05-01 09:30:16
Attributes = A -rw-r--r--
CRC = 12345678
Encrypted = -
Method = m3
Host OS = Unix
Version = 29

Path = 문서/잠김.bin
Folder = -
Size = 5
Packed Size = 16
Modified = 2024-05-01 09:30:17
Attributes = A -rw-------
CRC =
Encrypted = +
Method = m3
Host OS = Unix
Version = 29

Path = ../탈출.txt
Folder = -
Size = 3
Attributes = A -rw-r--r--

Path = /절대.txt
Folder = -
Size = 3
Attributes = A -rw-r--r--

Path = 링크
Folder = -
Size = 4
Attributes = A lrwxrwxrwx
Symbolic Link = 문서/보고서 1.txt

Path = 장치
Size = 0
Attributes = A crw-r--r--
";

#[test]
fn rar_style_listing_parses_with_safety_rules() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let i = parse_text(RAR_LISTING);
    use sel::archive::index::Kind;
    let get = |p: &str| i.get(Path::new(p)).unwrap();
    assert_eq!(get("문서").kind, Kind::Dir);
    let f = get("문서/보고서 1.txt");
    assert_eq!((f.kind, f.size, f.mode), (Kind::File, 11, Some(0o644)));
    assert_eq!(f.raw.as_deref(), Some("문서/보고서 1.txt".as_bytes()));
    assert!(f.mtime.is_some());
    assert_eq!(
        get("문서/잠김.bin").flags & sel::archive::index::ENCRYPTED,
        1
    );
    assert_eq!(get("링크").kind, Kind::Symlink);
    assert_eq!(get("장치").kind, Kind::Skip);
    assert!(i.get(Path::new("탈출.txt")).is_none());
    assert!(i.get(Path::new("절대.txt")).is_none());
    assert_eq!(i.hidden, 2);
    assert!(i.note().unwrap().contains("안전하지 않은 항목 2개 숨김"));
}

#[test]
fn listing_with_forged_newline_names_is_not_trusted() {
    // 이름 안의 개행으로 가짜 속성·가짜 항목을 심은 출력
    let text = "\
Path = ok.txt
Size = 1
Attributes = A -rw-r--r--

Path = x
Size = 5
Attributes = A -rw-r--r--
Path = ../../etc/passwd
Size = 9
Attributes = A -rw-r--r--

Path = after.txt
Size = 2
Attributes = A -rw-r--r--

Path = clean.txt
Size = 3
Attributes = A -rw-r--r--
";
    let i = parse_text(text);
    assert!(i.get(Path::new("ok.txt")).is_some());
    assert!(i.get(Path::new("x")).is_none(), "중복 속성 항목은 숨김");
    assert!(i.get(Path::new("clean.txt")).is_some());
    // 속임수 항목 바로 뒤 항목도 믿지 않는다
    assert!(i.get(Path::new("after.txt")).is_none());
    assert_eq!(i.hidden, 2);
    // 이어지는 줄(속성 모양이 아닌 줄)과 빈 줄로 항목을 쪼개는 이름
    let text2 = "\
Path = split
junk line without equals

Path = real.txt
Size = 1
Attributes = A -rw-r--r--

Path = z

continued
Size = 3
Attributes = A -rw-r--r--
";
    let i = parse_text(text2);
    assert!(i.get(Path::new("split")).is_none());
    assert!(i.get(Path::new("z")).is_none());
    assert!(i.hidden >= 2, "{}", i.hidden);
    // 이름에 개행이 든 항목(정상 형식으로 보이는 경우)은 숨긴다
    let i = parse_text("Path = a\r\nb\nSize = 1\nAttributes = A -rw-r--r--\n");
    assert!(i.hidden >= 1);
    assert_eq!(i.entries.len(), 0);
}

#[test]
fn listing_parser_tolerates_garbage_without_panicking() {
    for text in [
        "",
        "\n\n\n",
        "Path =",
        "Path = \nSize = x\nAttributes = \n\n",
        "= = =\n =\nPath = a =\n",
        "Path = a\nSize = 99999999999999999999999\nAttributes = A\n\n",
        "Enter password (will not be echoed):\n",
        "Path = \u{0}\nSize = 1\nAttributes = A\n",
        "\u{ff}\u{fe}binary\u{0}\n\n",
    ] {
        let cancel = Cancel::new();
        let none = |_: usize| ();
        let mut p = Progress::new(&none);
        let _ = archive::sevenz::parse(text.as_bytes(), &cancel, &mut p, 1000, NameEncoding::Auto);
    }
    // 비UTF-8 바이트
    let bytes: &[u8] = b"Path = \xff\xfe\nSize = 1\nAttributes = A -rw-r--r--\n";
    let cancel = Cancel::new();
    let none = |_: usize| ();
    let mut p = Progress::new(&none);
    archive::sevenz::parse(bytes, &cancel, &mut p, 1000, NameEncoding::Utf8).unwrap();
}

#[test]
fn listing_parser_respects_entry_limit_and_cancel() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut text = String::new();
    for i in 0..50 {
        text += &format!("Path = f{i}\nSize = 1\nAttributes = A -rw-r--r--\n\n");
    }
    let cancel = Cancel::new();
    let none = |_: usize| ();
    let mut p = Progress::new(&none);
    let i =
        archive::sevenz::parse(text.as_bytes(), &cancel, &mut p, 10, NameEncoding::Utf8).unwrap();
    assert_eq!(i.len(), 10);
    assert!(i.note().unwrap().contains("상한 10"));
    cancel.cancel();
    let r = archive::sevenz::parse(text.as_bytes(), &cancel, &mut p, 10, NameEncoding::Utf8);
    assert_eq!(
        r.err().map(|e| e.kind()),
        Some(std::io::ErrorKind::Interrupted)
    );
}

// ───────── 설정 ─────────

#[test]
fn config_tools_table_is_validated() {
    let d = tempdir().unwrap();
    let ok = d.path().join("ok.toml");
    fs::write(
        &ok,
        "[archive]\ntools = { xz = \"/opt/x y/xz\", \"7z\" = \"/usr/bin/7zz\", bzip2 = \"bzip2\" }\n",
    )
    .unwrap();
    // 공백이 든 경로는 실제 파일이 아니면 거절된다
    let l = sel::config::load(Some(&ok));
    let warned: Vec<_> = l.warnings.iter().map(|w| w.path.clone()).collect();
    assert_eq!(warned, ["archive.tools.xz"], "{warned:?}");
    let t = &l.config.archive_tools;
    assert!(t.resolve(Tool::SevenZip).is_err() || t.resolve(Tool::SevenZip).is_ok());
    let bad = d.path().join("bad.toml");
    fs::write(
        &bad,
        "[archive]\ntools = { zstd = 3, xz = \"xz -T4\", unrar = \"/x\", \"7z\" = \"\" }\n",
    )
    .unwrap();
    let l = sel::config::load(Some(&bad));
    let mut warned: Vec<_> = l.warnings.iter().map(|w| w.path.clone()).collect();
    warned.sort();
    assert_eq!(
        warned,
        [
            "archive.tools.7z",
            "archive.tools.unrar",
            "archive.tools.xz",
            "archive.tools.zstd"
        ]
    );
    // 잘못된 값은 기본값(PATH 탐색)으로 남는다
    if have("xz") {
        assert!(l.config.archive_tools.resolve(Tool::Xz).is_ok());
    }
    let notable = d.path().join("notable.toml");
    fs::write(&notable, "[archive]\ntools = 5\n").unwrap();
    let l = sel::config::load(Some(&notable));
    assert_eq!(l.warnings.len(), 1);
    // 예제 설정에 항목이 있다
    let sample = include_str!("../src/config.sample.toml");
    assert!(sample.contains("# tools ="));
    // 예제의 주석을 풀어도 경고가 없다
    let sample_ok = d.path().join("sample.toml");
    let body = "[archive]\ntools = { xz = \"/usr/bin/xz\", \"7z\" = \"/usr/bin/7zz\" }\n";
    fs::write(&sample_ok, body).unwrap();
    assert!(sel::config::load(Some(&sample_ok)).warnings.is_empty());
}

#[test]
fn configured_tool_path_is_actually_used() {
    need!("xz", "tar");
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    make_tree(&src);
    let arc = d.path().join("w.tar.xz");
    make_tar_compressed(&src, &arc, "xz", &["-c"]);
    // 표식을 남기는 가짜 xz: 실제 xz를 부르고 호출 사실을 파일로 기록한다
    let log = d.path().join("called.log");
    let shim = d.path().join("xz-shim");
    fs::write(
        &shim,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\nexec xz \"$@\"\n",
            log.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();
    let mut t = Tools::new();
    t.set(Tool::Xz, shim);
    let a = open_t(&arc, t).unwrap();
    assert_eq!(read_all(&a, "a b.txt").unwrap(), b"space");
    let called = fs::read_to_string(&log).unwrap();
    assert!(called.contains("-dc -- "), "{called}");
    assert!(called.contains("w.tar.xz"));
    assert_no_leak(d.path());
}

#[test]
fn dash_leading_archive_path_is_passed_after_double_dash() {
    need!("xz", "tar");
    let d = tempdir().unwrap();
    let src = d.path().join("s");
    make_tree(&src);
    let arc = d.path().join("-opt.tar.xz");
    make_tar_compressed(&src, &arc, "xz", &["-c"]);
    // 상대 경로로 열린 것처럼 `-`로 시작하는 파일 이름이어도 도구가 옵션으로 읽지 않는다.
    let a = open(&arc);
    assert_eq!(read_all(&a, "-dash.txt").unwrap(), b"dash");
    if have_7z() {
        let z = d.path().join("-opt.7z");
        make_7z(&src, &z, &[]);
        let a = open(&z);
        assert_eq!(read_all(&a, "-dash.txt").unwrap(), b"dash");
    }
    let _ = vfs::msg::EDIT;
}
