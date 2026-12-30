//! 실제 sshd(사용자 권한, 임시 디렉터리)에 접속하는 통합 시험. sshd가 없으면 건너뛴다.
#[path = "common/sshd.rs"]
mod sshd;
use sel::{
    app::{AppState, update},
    config::RemoteConfig,
    event::AppEvent,
    fs::entry::{EntryKind, SortSpec},
    input::profile,
    ops::{self, JobEvent, JobKind, JobSpec, JobVfs},
    sftp::{self, ConnectSpec, RemoteVfs, Target, session::SSH_SPAWNS},
    vfs::{self, Cancel, Vfs, VfsRef},
};
use sshd::Sshd;
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
use tempfile::tempdir;

/// 시험이 끝나면 연결(ssh 자식)을 확실히 닫는다.
struct Conn {
    vfs: Arc<RemoteVfs>,
    start: PathBuf,
}
impl Drop for Conn {
    fn drop(&mut self) {
        sftp::disconnect(self.vfs.id());
        self.vfs.close();
    }
}
fn open(h: &Sshd, target: &str) -> Result<Conn, String> {
    open_with(h.remote_config(), target)
}
fn open_with(cfg: RemoteConfig, target: &str) -> Result<Conn, String> {
    let spec = ConnectSpec {
        target: Target::parse(target).map_err(str::to_owned)?,
        identity: None,
    };
    let (vfs, start) = sftp::connect(&spec, &cfg, &Cancel::new())?;
    Ok(Conn { vfs, start })
}
fn names(v: &RemoteVfs, dir: &Path) -> Vec<String> {
    let mut n: Vec<_> = v
        .list(dir, &Cancel::new())
        .unwrap()
        .entries
        .iter()
        .map(|e| e.name.to_string_lossy().into_owned())
        .collect();
    n.sort();
    n
}
fn fnv(mut r: impl Read) -> (u64, u64) {
    let (mut h, mut n) = (0xcbf29ce484222325u64, 0u64);
    let mut buf = vec![0; 1 << 16];
    loop {
        let k = r.read(&mut buf).unwrap();
        if k == 0 {
            return (h, n);
        }
        for b in &buf[..k] {
            h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        }
        n += k as u64
    }
}
fn big_file(path: &Path, mib: usize) {
    let mut f = fs::File::create(path).unwrap();
    let mut x = 0x9e3779b97f4a7c15u64;
    let mut block = vec![0u8; 1 << 20];
    for _ in 0..mib {
        for c in block.chunks_mut(8) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            c.copy_from_slice(&x.to_le_bytes()[..c.len()]);
        }
        f.write_all(&block).unwrap();
    }
}

#[test]
fn home_listing_matches_local_directory() {
    let Some(h) = Sshd::start() else { return };
    let c = open(&h, "selhost").unwrap();
    let home = std::env::home_dir().unwrap().canonicalize().unwrap();
    assert_eq!(c.start, home);
    assert_eq!(c.vfs.home(), home);
    let mut local: Vec<_> = fs::read_dir(&home)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    local.sort();
    assert_eq!(names(&c.vfs, &home), local);
    assert_eq!(c.vfs.label(&home), format!("selhost:{}", home.display()));
}

#[test]
fn names_hidden_files_and_symlinks_are_shown() {
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(root.join("한글 파일.txt"), "내용").unwrap();
    fs::write(root.join("with space.txt"), "x").unwrap();
    fs::write(root.join(".hidden"), "h").unwrap();
    fs::create_dir(root.join("하위 폴더")).unwrap();
    symlink("한글 파일.txt", root.join("to_file")).unwrap();
    symlink("하위 폴더", root.join("to_dir")).unwrap();
    symlink("없는 대상", root.join("broken")).unwrap();
    let c = open(&h, &format!("selhost{}", root.display())).unwrap();
    assert_eq!(c.start, root);
    let out = c.vfs.list(&root, &Cancel::new()).unwrap();
    assert!(out.note.is_none());
    let get = |n: &str| out.entries.iter().find(|e| e.name == n).unwrap();
    assert!(matches!(get("한글 파일.txt").kind, EntryKind::File));
    assert_eq!(get("한글 파일.txt").size, "내용".len() as u64);
    assert!(get("한글 파일.txt").modified.is_some());
    assert!(matches!(get(".hidden").kind, EntryKind::File));
    assert!(matches!(get("with space.txt").kind, EntryKind::File));
    assert!(matches!(get("하위 폴더").kind, EntryKind::Dir));
    assert!(matches!(
        get("to_file").kind,
        EntryKind::Symlink {
            target_is_dir: false,
            broken: false
        }
    ));
    assert_eq!(get("to_file").target.as_deref(), Some("한글 파일.txt"));
    assert!(matches!(
        get("to_dir").kind,
        EntryKind::Symlink {
            target_is_dir: true,
            broken: false
        }
    ));
    assert!(matches!(
        get("broken").kind,
        EntryKind::Symlink { broken: true, .. }
    ));
    assert_eq!(get("broken").target.as_deref(), Some("없는 대상"));
    assert_eq!(get("to_file").size_label(), "<LINK>");
    // stat / stat_follow / readlink / canonical
    let l = c.vfs.stat(&root.join("to_dir")).unwrap();
    assert!(matches!(
        l.kind,
        EntryKind::Symlink {
            target_is_dir: true,
            ..
        }
    ));
    assert!(c.vfs.stat_follow(&root.join("to_dir")).unwrap().directory());
    assert_eq!(
        c.vfs.readlink(&root.join("to_file")).unwrap(),
        PathBuf::from("한글 파일.txt")
    );
    assert_eq!(
        c.vfs.canonical(&root.join("to_dir")).unwrap(),
        root.join("하위 폴더")
    );
    assert_eq!(
        c.vfs.stat(&root.join("없음")).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    // 쓰기 계열은 B4에서 켜졌다(B3의 읽기 전용 거절 단언을 교체: deviations #22).
    assert!(c.vfs.caps().write && c.vfs.caps().remove && !c.vfs.caps().exec);
}

#[test]
fn download_small_and_large_files_match_by_hash() {
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(root.join("작은 파일.txt"), "안녕\n").unwrap();
    fs::write(root.join("empty"), "").unwrap();
    big_file(&root.join("big.bin"), 40);
    // 청크 경계에 걸치는 크기들
    for n in [1usize, 32767, 32768, 32769, 65536 * 3 + 5] {
        fs::write(root.join(format!("n{n}")), vec![7u8; n]).unwrap();
    }
    let c = open(&h, &format!("selhost{}", root.display())).unwrap();
    let mut out = vec![];
    let mut prefix = vec![];
    c.vfs
        .open_prefix(&root.join("big.bin"), 65536)
        .unwrap()
        .read_to_end(&mut prefix)
        .unwrap();
    assert_eq!(prefix.len(), 65536);
    c.vfs
        .open_read(&root.join("작은 파일.txt"))
        .unwrap()
        .read_to_end(&mut out)
        .unwrap();
    assert_eq!(out, "안녕\n".as_bytes());
    assert_eq!(
        c.vfs
            .open_read(&root.join("empty"))
            .unwrap()
            .read_to_end(&mut vec![])
            .unwrap(),
        0
    );
    for n in [1usize, 32767, 32768, 32769, 65536 * 3 + 5] {
        let mut v = vec![];
        c.vfs
            .open_read(&root.join(format!("n{n}")))
            .unwrap()
            .read_to_end(&mut v)
            .unwrap();
        assert_eq!(v, vec![7u8; n], "{n}");
    }
    let started = Instant::now();
    let remote = fnv(c.vfs.open_read(&root.join("big.bin")).unwrap());
    let secs = started.elapsed().as_secs_f64();
    let local = fnv(fs::File::open(root.join("big.bin")).unwrap());
    assert_eq!(remote, local);
    assert_eq!(remote.1, 40 << 20);
    eprintln!("다운로드 40 MiB: {secs:.2}초 ({:.0} MiB/s)", 40.0 / secs);
    // 존재하지 않는 파일과 디렉터리 읽기
    assert!(c.vfs.open_read(&root.join("없음")).is_err());
}

#[test]
fn download_with_unusual_chunk_and_window_settings() {
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    big_file(&root.join("f.bin"), 3);
    let want = fnv(fs::File::open(root.join("f.bin")).unwrap());
    for (kib, inflight) in [(4, 1), (4, 32), (128, 1), (128, 32), (33, 5)] {
        let mut cfg = h.remote_config();
        cfg.read_chunk_kib = kib.clamp(4, 128);
        cfg.inflight = inflight;
        cfg.ssh_config = Some(h.config.clone());
        let c = open_with(cfg, &format!("selhost{}", root.display())).unwrap();
        assert_eq!(fnv(c.vfs.open_read(&root.join("f.bin")).unwrap()), want);
    }
}

fn drain_job(
    rx: &mpsc::Receiver<AppEvent>,
    mut on: impl FnMut(&JobEvent),
) -> Result<ops::JobSummary, ops::JobSummary> {
    loop {
        match rx.recv_timeout(Duration::from_secs(60)).unwrap() {
            AppEvent::Job(JobEvent::Done { summary }) => return Ok(summary),
            AppEvent::Job(JobEvent::Cancelled { summary }) => return Err(summary),
            AppEvent::Job(e @ (JobEvent::AskConflict { .. } | JobEvent::AskError { .. })) => {
                panic!("{e:?}")
            }
            AppEvent::Job(e) => on(&e),
            _ => (),
        }
    }
}

#[test]
fn copy_engine_downloads_tree_skips_links_and_cancel_cleans_partial_files() {
    let Some(h) = Sshd::start() else { return };
    let src = tempdir().unwrap();
    let root = src.path().canonicalize().unwrap();
    fs::create_dir_all(root.join("트리/안쪽 폴더")).unwrap();
    fs::write(root.join("트리/a.txt"), "a").unwrap();
    fs::write(root.join("트리/안쪽 폴더/한글.txt"), "한글").unwrap();
    symlink("a.txt", root.join("트리/link")).unwrap();
    big_file(&root.join("huge.bin"), 96);
    let c = open(&h, &format!("selhost{}", root.display())).unwrap();
    let dst = tempdir().unwrap();
    let vfs = JobVfs {
        src: VfsRef::new(c.vfs.clone()),
        dst: VfsRef::local(),
    };
    // 정상 복사
    let (tx, rx) = mpsc::channel();
    let _job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: vec![root.join("트리")],
            dest: Some(dst.path().to_owned()),
        },
        vfs.clone(),
        tx,
    );
    let summary = drain_job(&rx, |_| ()).unwrap();
    assert_eq!(summary.failed, 0);
    assert_eq!(summary.links, 1, "링크는 건너뛴다");
    assert_eq!(
        fs::read_to_string(dst.path().join("트리/a.txt")).unwrap(),
        "a"
    );
    assert_eq!(
        fs::read_to_string(dst.path().join("트리/안쪽 폴더/한글.txt")).unwrap(),
        "한글"
    );
    assert!(!dst.path().join("트리/link").exists());
    assert!(
        fs::symlink_metadata(dst.path().join("트리/link")).is_err(),
        "링크를 만들지 않는다"
    );
    // 큰 파일 도중 취소
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: vec![root.join("huge.bin")],
            dest: Some(dst.path().to_owned()),
        },
        vfs,
        tx,
    );
    let mut cancelled_at = None;
    let result = drain_job(&rx, |e| {
        if let JobEvent::Progress { done_bytes, .. } = e
            && cancelled_at.is_none()
            && *done_bytes > 1 << 20
        {
            cancelled_at = Some(Instant::now());
            job.cancel()
        }
    });
    assert!(result.is_err(), "취소로 끝나야 한다");
    assert!(
        !dst.path().join("huge.bin").exists(),
        "최종 파일이 없어야 한다"
    );
    let leftovers: Vec<_> = fs::read_dir(dst.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        leftovers,
        vec![std::ffi::OsString::from("트리")],
        "{leftovers:?}"
    );
}

#[test]
fn permission_errors_have_korean_messages() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("잠김")).unwrap();
    fs::write(root.join("잠김/x"), "x").unwrap();
    fs::write(root.join("비밀.txt"), "s").unwrap();
    fs::set_permissions(root.join("잠김"), fs::Permissions::from_mode(0o0)).unwrap();
    fs::set_permissions(root.join("비밀.txt"), fs::Permissions::from_mode(0o0)).unwrap();
    let enforced = fs::read_dir(root.join("잠김")).is_err();
    let c = open(&h, &format!("selhost{}", root.display())).unwrap();
    if enforced {
        let e = c
            .vfs
            .list(&root.join("잠김"), &Cancel::new())
            .err()
            .expect("목록 실패");
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(sel::error::describe(&e), "접근 권한이 없습니다");
        let e = c
            .vfs
            .open_read(&root.join("비밀.txt"))
            .err()
            .expect("읽기 실패");
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
    } else {
        sshd::skip("권한이 강제되지 않는 계정이라 권한 오류 시험을 건너뜁니다");
    }
    // 복구해야 임시 디렉터리를 지울 수 있다.
    fs::set_permissions(root.join("잠김"), fs::Permissions::from_mode(0o755)).unwrap();
    // 존재하지 않는 디렉터리
    let e = c
        .vfs
        .list(&root.join("없음"), &Cancel::new())
        .err()
        .unwrap();
    assert_eq!(sel::error::describe(&e), "파일이나 디렉터리가 없습니다");
}

#[test]
fn connection_errors_are_translated() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let msg = |alias: &str| {
        open(&h, alias)
            .err()
            .unwrap_or_else(|| panic!("{alias}는 실패해야 합니다"))
    };
    let m = msg("selbadkey");
    assert!(m.starts_with("인증에 실패했습니다"), "{m}");
    assert!(m.contains("ssh-add") && m.contains("interactive_auth = true"));
    let m = msg("selwrongkey");
    assert!(m.starts_with("호스트 키를 확인할 수 없습니다"), "{m}");
    assert!(m.contains("'ssh selwrongkey'"));
    let m = msg("selunknown");
    assert!(m.starts_with("호스트 키를 확인할 수 없습니다"), "{m}");
    let m = msg("selnohost");
    assert!(m.starts_with("호스트 이름을 찾을 수 없습니다"), "{m}");
    let m = msg("selclosed");
    assert!(m.starts_with("서버에 연결할 수 없습니다("), "{m}");
    assert!(m.to_lowercase().contains("refused"), "{m}");
    // 메시지에는 제어문자가 없다
    assert!(![m].iter().any(|s| s.chars().any(char::is_control)));
}

#[test]
fn missing_sftp_subsystem_is_reported() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start_with(false) else {
        return;
    };
    let m = open(&h, "selhost").err().expect("실패해야 합니다");
    assert!(m.starts_with("원격 서버가 SFTP를 제공하지 않습니다"), "{m}");
}

#[test]
fn injection_targets_are_rejected_before_ssh_runs() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let canary = tempdir().unwrap();
    let flag = canary.path().join("pwned");
    let before = SSH_SPAWNS.load(Ordering::SeqCst);
    let bad = [
        format!("-oProxyCommand=touch {}", flag.display()),
        format!("-oProxyCommand=touch${{IFS}}{}@host", flag.display()),
        "-v@host".to_owned(),
        "host -oProxyCommand=id".to_owned(),
        "us er@host".to_owned(),
        "host\n-oFoo".to_owned(),
        "ho\0st".to_owned(),
        format!("host;touch {}", flag.display()),
        format!("$(touch {})@host", flag.display()),
    ];
    let cfg = RemoteConfig::default();
    for b in &bad {
        assert!(Target::parse(b).is_err(), "{b:?}");
    }
    // 파서를 우회해 필드를 직접 채운 값도 ssh 실행 전에 거절된다.
    for (user, host) in [
        (None, format!("-oProxyCommand=touch {}", flag.display())),
        (Some("-v".to_owned()), "host".to_owned()),
        (Some("a b".to_owned()), "host".to_owned()),
        (None, "ho st".to_owned()),
        (None, "host\0".to_owned()),
        (None, "-host".to_owned()),
    ] {
        let spec = ConnectSpec {
            target: Target {
                user,
                host,
                port: None,
                path: None,
            },
            identity: None,
        };
        let e = sftp::connect(&spec, &cfg, &Cancel::new()).err().unwrap();
        assert_eq!(e, "접속 대상 형식이 올바르지 않습니다");
        assert!(sftp::session::connect(&spec.target, None, &cfg, &Cancel::new()).is_err());
    }
    assert_eq!(
        SSH_SPAWNS.load(Ordering::SeqCst),
        before,
        "ssh 프로세스가 만들어지면 안 된다"
    );
    assert!(!flag.exists());
}

#[test]
fn closing_connections_leaves_no_ssh_processes() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let c = open(&h, "selhost").unwrap();
    let pid = c.vfs.session().pid().expect("ssh pid");
    assert!(Path::new(&format!("/proc/{pid}")).exists());
    // 같은 대상은 연결을 공유한다.
    let again = open(&h, "selhost").unwrap();
    assert!(Arc::ptr_eq(&c.vfs, &again.vfs));
    assert_eq!(again.vfs.session().pid(), Some(pid));
    let vfs = c.vfs.clone();
    drop(c);
    drop(again);
    // 종료는 별도 스레드에서 kill + wait 하므로 잠시 기다린다.
    let until = Instant::now() + Duration::from_secs(5);
    while Path::new(&format!("/proc/{pid}")).exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !Path::new(&format!("/proc/{pid}")).exists(),
        "ssh가 남아 있다"
    );
    // 닫힌 뒤의 요청은 연결 끊김 오류다.
    let e = vfs.stat(Path::new("/")).unwrap_err();
    assert!(sftp::session::is_conn_lost(&e), "{e}");
    assert!(sel::error::describe(&e).starts_with("연결이 끊겼습니다"));
}

#[test]
fn killing_the_server_marks_the_connection_lost_without_hanging() {
    let Some(h) = Sshd::start() else { return };
    let c = open(&h, "selhost").unwrap();
    let pid = c.vfs.session().pid().unwrap();
    // 우리가 띄운 ssh 클라이언트만 강제 종료한다.
    let _ = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status();
    let started = Instant::now();
    let e = c.vfs.stat(Path::new("/")).unwrap_err();
    assert!(sftp::session::is_conn_lost(&e), "{e}");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(c.vfs.is_lost());
}

#[test]
fn cancelling_a_connect_attempt_kills_ssh_quickly() {
    let Some(h) = Sshd::start() else { return };
    // 블랙홀 주소(연결 시도가 멈춘다). 네트워크가 막혀 있으면 곧바로 실패하므로 둘 다 허용한다.
    let mut cfg = h.remote_config();
    cfg.connect_timeout_secs = 30;
    let spec = ConnectSpec {
        target: Target::parse("10.255.255.1").unwrap(),
        identity: None,
    };
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        c2.cancel();
        Instant::now()
    });
    let started = Instant::now();
    let r = sftp::connect(&spec, &cfg, &cancel);
    let done = Instant::now();
    let cancelled_at = canceller.join().unwrap();
    assert!(r.is_err());
    if started.elapsed() > Duration::from_millis(600) {
        // 취소가 실제로 작동한 경우: 취소 후 100ms(+여유) 안에 반환
        assert!(
            done.saturating_duration_since(cancelled_at) < Duration::from_millis(400),
            "취소 후 {:?}",
            done.saturating_duration_since(cancelled_at)
        );
        assert_eq!(r.err().unwrap(), "취소");
    }
}

#[test]
fn fifty_thousand_entries_list_without_blocking_the_ui() {
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let big = root.join("많은 파일");
    fs::create_dir(&big).unwrap();
    for i in 0..50_000 {
        fs::write(big.join(format!("파일 {i:05}.txt")), "").unwrap();
    }
    let c = open(&h, &format!("selhost{}", root.display())).unwrap();
    // 1) VFS 직접 호출 총 시간
    let t = Instant::now();
    let out = c.vfs.list(&big, &Cancel::new()).unwrap();
    let total = t.elapsed();
    assert_eq!(out.entries.len(), 50_000);
    assert!(out.note.is_none());
    eprintln!(
        "원격 5만 항목 list(): {:.0} ms",
        total.as_secs_f64() * 1000.0
    );
    // 2) 앱 경로: 목록은 워커 스레드, UI 스레드의 이벤트 처리 지연을 잰다.
    let mut s = AppState::new(
        [root.clone(), root.clone()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(
        &mut s,
        AppEvent::Input(crossterm::event::Event::Resize(120, 30)),
    );
    let loc = vfs::Location {
        vfs: VfsRef::new(c.vfs.clone()),
        path: big.clone(),
    };
    let effect = s.panels[0].load_at(0, loc);
    let sel::app::Effect::LoadDir { panel, path, r#gen } = effect else {
        panic!()
    };
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    vfs::load::spawn(
        tx,
        panel,
        s.panels[0].pending_vfs.clone(),
        path,
        r#gen,
        SortSpec::default(),
        false,
    );
    let mut worst = Duration::ZERO;
    let mut first_list = None;
    let mut inputs = 0;
    while first_list.is_none() {
        // 로딩 중 키 입력 처리 시간
        let t = Instant::now();
        update(
            &mut s,
            AppEvent::Input(crossterm::event::Event::Key(
                crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Down,
                    crossterm::event::KeyModifiers::NONE,
                ),
            )),
        );
        worst = worst.max(t.elapsed());
        inputs += 1;
        while let Ok(ev) = rx.recv_timeout(Duration::from_millis(5)) {
            let is_loaded = matches!(ev, AppEvent::DirLoaded { .. });
            let t = Instant::now();
            update(&mut s, ev);
            worst = worst.max(t.elapsed());
            if is_loaded {
                first_list = Some(started.elapsed());
                break;
            }
        }
    }
    assert_eq!(s.panels[0].visible_len(), 50_001);
    eprintln!(
        "원격 5만 항목: 첫 목록 {:.0} ms, 로딩 중 입력 {inputs}회, UI 스레드 최대 이벤트 처리 {:.2} ms",
        first_list.unwrap().as_secs_f64() * 1000.0,
        worst.as_secs_f64() * 1000.0
    );
    assert!(worst < Duration::from_millis(50), "UI 반응 {worst:?}");
}
