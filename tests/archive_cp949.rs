//! CP949 압축 이름 복원(B6) 시험. zip/tar 샘플은 모두 이 파일이 바이트로 직접 조립한다(EFS 비트 없음).
use flate2::Crc;
use sel::{
    archive::{
        self, ArchiveVfs, cp949,
        index::IndexCache,
        name::{NameEncoding, decode_entry_name, normalize_name},
    },
    config::ArchiveConfig,
    event::AppEvent,
    ops::{self, JobEvent, JobKind, JobReply, JobSpec, JobVfs},
    vfs::*,
};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Duration,
};
use tempfile::tempdir;

// ───────── 샘플 조립 ─────────

/// "한글.txt"의 CP949 바이트
const HANGUL_TXT: &[u8] = &[0xC7, 0xD1, 0xB1, 0xDB, 0x2E, 0x74, 0x78, 0x74];
/// "자료"
const JARYO: &[u8] = &[0xC0, 0xDA, 0xB7, 0xE1];
/// "문서.md"
const MUNSEO_MD: &[u8] = &[0xB9, 0xAE, 0xBC, 0xAD, 0x2E, 0x6D, 0x64];

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// 저장(무압축) zip. 일반 목적 비트는 항상 0(UTF-8 플래그 없음).
fn zip_of(items: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    for (i, (name, data)) in items.iter().enumerate() {
        let mut crc = Crc::new();
        crc.update(data);
        let offset = out.len() as u32;
        let dir = name.ends_with(b"/");
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&[10, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        out.extend_from_slice(&crc.sum().to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&[0x14, 0x03, 10, 0, 0, 0, 0, 0, 0, 0, 0x21, 0]);
        central.extend_from_slice(&crc.sum().to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 8]);
        let mode: u32 = if dir { 0o040755 } else { 0o100644 };
        central.extend_from_slice(&(mode << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
        let _ = i;
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    out.extend_from_slice(&(items.len() as u16).to_le_bytes());
    out.extend_from_slice(&(items.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn tar_of(items: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut out = vec![];
    for (name, data) in items {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name);
        let dir = name.ends_with(b"/");
        let mode = if dir { b"0000755\0" } else { b"0000644\0" };
        h[100..108].copy_from_slice(mode);
        h[108..116].copy_from_slice(b"0000000\0");
        h[116..124].copy_from_slice(b"0000000\0");
        h[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
        h[136..148].copy_from_slice(b"00000000000\0");
        h[148..156].copy_from_slice(b"        ");
        h[156] = if dir { b'5' } else { b'0' };
        h[257..263].copy_from_slice(b"ustar\0");
        h[263..265].copy_from_slice(b"00");
        let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
        h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&h);
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.extend_from_slice(&[0; 1024]);
    out
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, bytes).unwrap();
    p
}

fn open_enc(path: &Path, enc: NameEncoding) -> Arc<ArchiveVfs> {
    archive::open_with_encoding(
        path,
        true,
        ArchiveConfig::default(),
        enc,
        &Cancel::new(),
        &|_| (),
    )
    .unwrap()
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
fn raw_names_in(a: &ArchiveVfs, dir: &str) -> Vec<Vec<u8>> {
    let mut v: Vec<_> = a
        .list(Path::new(dir), &Cancel::new())
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.name.as_bytes().to_vec())
        .collect();
    v.sort();
    v
}
fn read_all(a: &ArchiveVfs, path: &str) -> Vec<u8> {
    let mut out = vec![];
    a.open_read(Path::new(path))
        .unwrap()
        .read_to_end(&mut out)
        .unwrap();
    out
}
fn extract_all(a: &Arc<ArchiveVfs>, sources: &[&str], dest: &Path) -> ops::JobSummary {
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(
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
        let AppEvent::Job(e) = rx.recv_timeout(Duration::from_secs(30)).unwrap() else {
            continue;
        };
        match e {
            JobEvent::Done { summary } => return summary,
            JobEvent::Cancelled { summary } => return summary,
            JobEvent::AskConflict { .. } => {
                let _ = job.replies.send(JobReply::Skip);
            }
            JobEvent::AskError { .. } => {
                let _ = job.replies.send(JobReply::SkipError);
            }
            _ => (),
        }
    }
}
fn dir_names(dir: &Path) -> Vec<Vec<u8>> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().as_bytes().to_vec())
        .collect();
    v.sort();
    v
}

/// 두 형식(zip, tar)에 같은 항목을 담아 돌려준다.
fn both(d: &Path, items: &[(&[u8], &[u8])]) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("zip", write(d, "s.zip", &zip_of(items))),
        ("tar", write(d, "s.tar", &tar_of(items))),
    ]
}

// ───────── 디코더·표 ─────────

#[test]
fn decoder_known_values_and_failures() {
    assert_eq!(cp949::decode(HANGUL_TXT).as_deref(), Some("한글.txt"));
    assert_eq!(cp949::decode(&[0xA4, 0xA1]).as_deref(), Some("ㄱ")); // 자모
    assert_eq!(cp949::decode(&[0xF9, 0xD3]).as_deref(), Some("漢")); // 한자
    assert_eq!(cp949::decode(&[0xA1, 0xE0]).as_deref(), Some("□")); // 특수문자
    assert_eq!(cp949::decode(&[0xA3, 0xC1]).as_deref(), Some("Ａ")); // 전각
    assert_eq!(cp949::decode(&[0x81, 0x41]).as_deref(), Some("갂")); // 확장 영역
    for bad in [
        &[0xC7][..],         // 선두만(잘림)
        &[b'a', b'b', 0xB1], // 끝이 잘림
        &[0xC7, 0x20],       // 후행 바이트 범위 밖
        &[0xFE, 0xFE],       // 매핑 없는 쌍
        &[0x80],             // 0x80 단독
        &[0xFF],             // 0xFF 단독
        &[0x80, 0x41],       // 선두 범위 밖
        &[0xC7, 0xFF],       // 후행 0xFF
        &[0xC7, 0xD1, 0xC7], // 뒤에 선두만 남음
    ] {
        assert_eq!(cp949::decode(bad), None, "{bad:02X?}");
    }
}

#[test]
fn table_integrity() {
    let mut mapped = 0usize;
    let mut seen = HashSet::new();
    let mut hangul = 0usize;
    for lead in 0x81u8..=0xFE {
        for trail in 0x41u8..=0xFE {
            let Some(s) = cp949::decode(&[lead, trail]) else {
                continue;
            };
            mapped += 1;
            // (c) 유효한 char 한 개이고 서로 다른 쌍이 같은 문자가 되지 않는다.
            let mut it = s.chars();
            let c = it.next().unwrap();
            assert!(it.next().is_none(), "{lead:02X}{trail:02X}");
            assert!(c as u32 > 0x7F, "{lead:02X}{trail:02X}");
            assert!(seen.insert(c), "중복 매핑 {lead:02X}{trail:02X} -> {c}");
            // 구분자가 새로 생기지 않는다.
            assert!(
                !matches!(c, '/' | '\\' | '\0' | '.'),
                "{lead:02X}{trail:02X}"
            );
            if (0xB0..=0xC8).contains(&lead) && trail >= 0xA1 {
                assert!(('가'..='힣').contains(&c), "{lead:02X}{trail:02X} {c}");
                hangul += 1;
            }
        }
    }
    assert_eq!(mapped, 17048, "(a) 항목 수");
    assert_eq!(mapped, cp949::MAPPED);
    assert_eq!(hangul, 2350, "(b) 한글 완성형");
    // 0xFF 단독 선두/후행은 어떤 조합도 매핑되지 않는다.
    for b in 0..=255u8 {
        assert_eq!(cp949::decode(&[0xFF, b]), None);
        assert_eq!(cp949::decode(&[0xC7, 0xFF]), None);
    }
}

// ───────── 이름 해석 ─────────

#[test]
fn name_resolution_rules() {
    let utf8 = "한글.txt".as_bytes();
    // UTF-8이거나 플래그가 있으면 어떤 모드든 그대로
    for mode in [NameEncoding::Auto, NameEncoding::Utf8, NameEncoding::Cp949] {
        assert_eq!(decode_entry_name(utf8, false, mode), (utf8.into(), false));
        assert_eq!(
            decode_entry_name(HANGUL_TXT, true, mode),
            (HANGUL_TXT.into(), false)
        );
    }
    let (n, c) = decode_entry_name(HANGUL_TXT, false, NameEncoding::Auto);
    assert_eq!((&*n, c), ("한글.txt".as_bytes(), true));
    let (n, c) = decode_entry_name(HANGUL_TXT, false, NameEncoding::Cp949);
    assert_eq!((&*n, c), ("한글.txt".as_bytes(), true));
    assert_eq!(
        decode_entry_name(HANGUL_TXT, false, NameEncoding::Utf8),
        (HANGUL_TXT.into(), false)
    );
    // 변환 불가는 원시 보존
    assert_eq!(
        decode_entry_name(b"\xff\xfe.txt", false, NameEncoding::Auto),
        (b"\xff\xfe.txt"[..].into(), false)
    );
    // NFC 정규화하지 않는다: 호환 자모는 그대로 남는다.
    let (n, _) = decode_entry_name(&[0xA4, 0xA1], false, NameEncoding::Auto);
    assert_eq!(&*n, "ㄱ".as_bytes());
}

#[test]
fn conversion_never_creates_separators_or_traversal() {
    // 변환된 모든 한 글자 이름은 안전 규칙을 그대로 통과한다(구분자·NUL·`..`이 새로 생기지 않는다).
    for lead in 0x81u8..=0xFE {
        for trail in 0x41u8..=0xFE {
            let pair = [lead, trail];
            let (n, converted) = decode_entry_name(&pair, false, NameEncoding::Auto);
            if converted {
                for zip in [true, false] {
                    let p = normalize_name(&n, zip).unwrap();
                    assert_eq!(p.components().count(), 1, "{lead:02X}{trail:02X}");
                }
            }
        }
    }
    // 역슬래시가 후행 바이트인 쌍은 표에 없어 변환되지 않는다(원시 보존 → zip 규칙 적용)
    for lead in 0x81u8..=0xFE {
        assert_eq!(cp949::decode(&[lead, b'\\']), None);
        assert_eq!(cp949::decode(&[lead, b'/']), None);
    }
}

// ───────── 통합 ─────────

#[test]
fn auto_lists_hangul_and_extracts_utf8_names_for_zip_and_tar() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let items: Vec<(Vec<u8>, &[u8])> = vec![
        (cat(&[JARYO, b"/"]), b""),
        (cat(&[JARYO, b"/", MUNSEO_MD]), b"nested"),
        (HANGUL_TXT.to_vec(), b"hello"),
    ];
    let refs: Vec<(&[u8], &[u8])> = items.iter().map(|(n, c)| (n.as_slice(), *c)).collect();
    for (label, path) in both(d.path(), &refs) {
        let a = open_enc(&path, NameEncoding::Auto);
        assert_eq!(names_in(&a, "/"), ["자료", "한글.txt"], "{label}");
        assert_eq!(names_in(&a, "/자료"), ["문서.md"], "{label}");
        // 읽기는 이름 변환의 영향을 받지 않는다(zip_index/ordinal 사용)
        assert_eq!(read_all(&a, "/한글.txt"), b"hello", "{label}");
        assert_eq!(read_all(&a, "/자료/문서.md"), b"nested", "{label}");
        // 색인에 변환 개수가 안내된다(자료, 자료/문서.md, 한글.txt 모두 CP949)
        let note = a.index().note().unwrap();
        assert!(
            note.contains("이름 3개를 CP949로 해석했습니다"),
            "{label} {note}"
        );
        // 해제하면 올바른 UTF-8 이름의 파일이 만들어진다
        let out = tempdir().unwrap();
        let s = extract_all(&a, &["/한글.txt", "/자료"], out.path());
        assert_eq!(s.failed, 0, "{label}");
        assert_eq!(
            dir_names(out.path()),
            ["자료".as_bytes(), "한글.txt".as_bytes()],
            "{label}"
        );
        assert_eq!(fs::read(out.path().join("한글.txt")).unwrap(), b"hello");
        assert_eq!(
            fs::read(out.path().join("자료/문서.md")).unwrap(),
            b"nested"
        );
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn cp949_mode_converts_like_auto() {
    let d = tempdir().unwrap();
    for (label, path) in both(d.path(), &[(HANGUL_TXT, b"x")]) {
        let a = open_enc(&path, NameEncoding::Cp949);
        assert_eq!(names_in(&a, "/"), ["한글.txt"], "{label}");
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn utf8_mode_keeps_raw_bytes() {
    let d = tempdir().unwrap();
    for (label, path) in both(d.path(), &[(HANGUL_TXT, b"raw")]) {
        let a = open_enc(&path, NameEncoding::Utf8);
        assert_eq!(raw_names_in(&a, "/"), [HANGUL_TXT.to_vec()], "{label}");
        assert!(a.index().note().is_none(), "{label}");
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn utf8_mode_extraction_keeps_raw_name() {
    let d = tempdir().unwrap();
    let path = write(d.path(), "u.zip", &zip_of(&[(HANGUL_TXT, b"raw")]));
    let a = open_enc(&path, NameEncoding::Utf8);
    let out = tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let src = PathBuf::from(std::ffi::OsStr::from_bytes(
        &[b"/".as_slice(), HANGUL_TXT].concat(),
    ));
    let job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: vec![src],
            dest: Some(out.path().into()),
        },
        JobVfs {
            src: VfsRef::new(a.clone()),
            dst: VfsRef::local(),
        },
        tx,
    );
    loop {
        let AppEvent::Job(e) = rx.recv_timeout(Duration::from_secs(30)).unwrap() else {
            continue;
        };
        if matches!(e, JobEvent::Done { .. } | JobEvent::Cancelled { .. }) {
            break;
        }
        if matches!(e, JobEvent::AskConflict { .. } | JobEvent::AskError { .. }) {
            let _ = job.replies.send(JobReply::Skip);
        }
    }
    assert_eq!(dir_names(out.path()), [HANGUL_TXT.to_vec()]);
}

#[test]
fn utf8_names_are_never_converted() {
    let d = tempdir().unwrap();
    let name = "이미 유니코드.txt".as_bytes();
    for (label, path) in both(d.path(), &[(name, b"u")]) {
        for enc in [NameEncoding::Auto, NameEncoding::Utf8, NameEncoding::Cp949] {
            let a = open_enc(&path, enc);
            assert_eq!(names_in(&a, "/"), ["이미 유니코드.txt"], "{label} {enc:?}");
            assert!(a.index().note().is_none(), "{label} {enc:?}");
        }
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn undecodable_names_keep_raw_bytes_without_panic() {
    let d = tempdir().unwrap();
    let broken: &[u8] = b"\xff\xfe.txt";
    let truncated: &[u8] = b"ab\xc7"; // 선두 바이트로 끝남
    let unmapped: &[u8] = b"\xfe\xfe.bin";
    let items = [(broken, &b"1"[..]), (truncated, b"2"), (unmapped, b"3")];
    for (label, path) in both(d.path(), &items) {
        for enc in [NameEncoding::Auto, NameEncoding::Cp949] {
            let a = open_enc(&path, enc);
            let mut want = vec![broken.to_vec(), truncated.to_vec(), unmapped.to_vec()];
            want.sort();
            assert_eq!(raw_names_in(&a, "/"), want, "{label} {enc:?}");
            assert!(a.index().note().is_none(), "{label} {enc:?}");
        }
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn zip_slip_attempts_inside_cp949_names_stay_hidden() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let items: Vec<(Vec<u8>, &[u8])> = vec![
        (cat(&[JARYO, b"/../../evil.txt"]), b"x"), // 변환 후 `..`
        (cat(&[b"/", HANGUL_TXT]), b"x"),          // 절대 경로
        (cat(&[b"C:", HANGUL_TXT]), b"x"),         // 드라이브
        (cat(&[b"..", b"/", HANGUL_TXT]), b"x"),
        (HANGUL_TXT.to_vec(), b"ok"),
    ];
    let refs: Vec<(&[u8], &[u8])> = items.iter().map(|(n, c)| (n.as_slice(), *c)).collect();
    // 역슬래시 우회는 zip에서만 구분자다(tar는 이름의 일부).
    let bs = cat(&[JARYO, b"\\..\\evil2.txt"]);
    let zip_refs: Vec<(&[u8], &[u8])> = refs
        .iter()
        .cloned()
        .chain([(bs.as_slice(), &b"x"[..])])
        .collect();
    let mut cases = both(d.path(), &refs);
    cases[0].1 = write(d.path(), "s2.zip", &zip_of(&zip_refs));
    for (label, path) in cases {
        let a = open_enc(&path, NameEncoding::Auto);
        assert_eq!(names_in(&a, "/"), ["한글.txt"], "{label}");
        let note = a.index().note().unwrap();
        assert!(note.contains("숨김"), "{label} {note}");
        let out = tempdir().unwrap();
        let sub = out.path().join("dest");
        fs::create_dir(&sub).unwrap();
        extract_all(&a, &["/한글.txt"], &sub);
        assert_eq!(dir_names(out.path()), [b"dest".to_vec()], "{label}");
        assert_eq!(dir_names(&sub), ["한글.txt".as_bytes()], "{label}");
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn duplicates_after_conversion_follow_last_wins() {
    let d = tempdir().unwrap();
    // 한 항목은 이미 UTF-8 "한글.txt", 다른 항목은 CP949 로 같은 이름이 된다.
    let utf8 = "한글.txt".as_bytes();
    let path = write(
        d.path(),
        "dup.zip",
        &zip_of(&[(utf8, b"first"), (HANGUL_TXT, b"second")]),
    );
    let a = open_enc(&path, NameEncoding::Auto);
    assert_eq!(names_in(&a, "/"), ["한글.txt"]);
    assert_eq!(read_all(&a, "/한글.txt"), b"second");
    let path = write(
        d.path(),
        "dup2.zip",
        &zip_of(&[(HANGUL_TXT, b"first"), (utf8, b"second")]),
    );
    let a = open_enc(&path, NameEncoding::Auto);
    assert_eq!(read_all(&a, "/한글.txt"), b"second");
}

#[test]
fn index_cache_key_includes_name_encoding() {
    let d = tempdir().unwrap();
    let path = write(d.path(), "k.zip", &zip_of(&[(HANGUL_TXT, b"k")]));
    let cache = IndexCache::new();
    let c = Cancel::new();
    let open = |enc| {
        archive::open_in_with_encoding(
            &cache,
            &path,
            true,
            ArchiveConfig::default(),
            enc,
            &c,
            &|_| (),
        )
        .unwrap()
    };
    let a = open(NameEncoding::Auto);
    assert_eq!(cache.builds(), 1);
    let b = open(NameEncoding::Utf8);
    assert_eq!(cache.builds(), 2, "모드가 다르면 다시 만든다");
    assert_eq!(names_in(&a, "/"), ["한글.txt"]);
    assert_eq!(raw_names_in(&b, "/"), [HANGUL_TXT.to_vec()]);
    open(NameEncoding::Auto);
    open(NameEncoding::Utf8);
    assert_eq!(cache.builds(), 2, "같은 모드는 캐시를 쓴다");
    // 기존 진입점(`open_in`)은 utf8 모드와 같은 키를 쓴다
    archive::open_in(&cache, &path, true, ArchiveConfig::default(), &c, &|_| ()).unwrap();
    assert_eq!(cache.builds(), 2);
}

// ───────── 설정 ─────────

#[test]
fn config_parses_name_encoding_and_warns_on_bad_values() {
    let d = tempdir().unwrap();
    let default = sel::config::load(None).config.archive_name_encoding;
    assert_eq!(default, NameEncoding::Auto);
    for (v, want) in [
        ("auto", NameEncoding::Auto),
        ("utf8", NameEncoding::Utf8),
        ("cp949", NameEncoding::Cp949),
    ] {
        let p = write(
            d.path(),
            "ok.toml",
            format!("[archive]\nname_encoding = \"{v}\"\n").as_bytes(),
        );
        let l = sel::config::load(Some(&p));
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert_eq!(l.config.archive_name_encoding, want);
    }
    for bad in [
        "name_encoding = \"euc-kr\"",
        "name_encoding = 3",
        "name_encoding = \"\"",
    ] {
        let p = write(
            d.path(),
            "bad.toml",
            format!("[archive]\n{bad}\nmax_entries = 10\n").as_bytes(),
        );
        let l = sel::config::load(Some(&p));
        let warned: Vec<_> = l.warnings.iter().map(|w| w.path.as_str()).collect();
        assert_eq!(warned, ["archive.name_encoding"], "{bad}");
        assert!(!l.warnings[0].fatal);
        assert_eq!(l.config.archive_name_encoding, NameEncoding::Auto, "{bad}");
        assert_eq!(l.config.archive.max_entries, 10, "다른 항목은 적용된다");
    }
    let sample = include_str!("../src/config.sample.toml");
    assert!(sample.contains("# name_encoding = \"auto\""));
}
