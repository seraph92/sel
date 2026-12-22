//! B4: 실제 sshd(사용자 권한)로 시험하는 SFTP 쓰기·작업·끊김·재연결. sshd가 없으면 건너뛴다.
#[path = "common/sshd.rs"]
mod sshd;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::{AppState, Effect, update},
    config::RemoteConfig,
    event::AppEvent,
    input::profile,
    ops::{self, Job, JobEvent, JobKind, JobReply, JobSpec, JobSummary, JobVfs},
    sftp::{self, ConnectSpec, RemoteVfs, Target},
    ui,
    vfs::{self, Cancel, CreateOpts, Location, Vfs, VfsRef},
};
use sshd::Sshd;
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime},
};
use tempfile::tempdir;

struct Conn {
    vfs: Arc<RemoteVfs>,
    spec: ConnectSpec,
    cfg: RemoteConfig,
}
impl Drop for Conn {
    fn drop(&mut self) {
        sftp::disconnect(self.vfs.id());
        self.vfs.close();
    }
}
fn open(h: &Sshd) -> Conn {
    open_with(h, h.remote_config())
}
fn open_with(h: &Sshd, cfg: RemoteConfig) -> Conn {
    let _ = h;
    let spec = ConnectSpec {
        target: Target::parse("selhost").unwrap(),
        identity: None,
    };
    let (vfs, _) = sftp::connect(&spec, &cfg, &Cancel::new()).unwrap();
    Conn { vfs, spec, cfg }
}
fn remote(c: &Conn) -> VfsRef {
    VfsRef::new(c.vfs.clone())
}
fn up(c: &Conn) -> JobVfs {
    JobVfs {
        src: VfsRef::local(),
        dst: remote(c),
    }
}
fn down(c: &Conn) -> JobVfs {
    JobVfs {
        src: remote(c),
        dst: VfsRef::local(),
    }
}
fn same(c: &Conn) -> JobVfs {
    JobVfs {
        src: remote(c),
        dst: remote(c),
    }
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
fn hash_of(p: &Path) -> (u64, u64) {
    fnv(fs::File::open(p).unwrap())
}
fn leftovers(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".sel-part"))
        .collect();
    v.sort();
    v
}

/// 작업 이벤트를 끝까지 소비한다. `answer`가 응답을 돌려주면 질문에 답한다. 질문에 답이 없으면 실패한다.
fn run(
    spec: JobSpec,
    vfs: JobVfs,
    mut answer: impl FnMut(&JobEvent, &Job) -> Option<JobReply>,
) -> Result<JobSummary, JobSummary> {
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(spec, vfs, tx);
    loop {
        match rx
            .recv_timeout(Duration::from_secs(90))
            .expect("작업 이벤트")
        {
            AppEvent::Job(JobEvent::Done { summary }) => return Ok(summary),
            AppEvent::Job(JobEvent::Cancelled { summary }) => return Err(summary),
            AppEvent::Job(e) => {
                if let Some(r) = answer(&e, &job)
                    && matches!(e, JobEvent::AskConflict { .. } | JobEvent::AskError { .. })
                {
                    job.replies.send(r).unwrap();
                } else if matches!(e, JobEvent::AskConflict { .. } | JobEvent::AskError { .. }) {
                    panic!("답이 없는 질문: {e:?}")
                }
            }
            _ => (),
        }
    }
}
fn quiet(_: &JobEvent, _: &Job) -> Option<JobReply> {
    None
}
fn spec(kind: JobKind, sources: Vec<PathBuf>, dest: Option<PathBuf>) -> JobSpec {
    JobSpec {
        kind,
        sources,
        dest,
    }
}

#[test]
fn upload_small_large_and_korean_names_match_by_hash_with_mode_and_mtime() {
    let Some(h) = Sshd::start() else { return };
    let src = tempdir().unwrap();
    let s = src.path().canonicalize().unwrap();
    let dst = tempdir().unwrap();
    let d = dst.path().canonicalize().unwrap();
    fs::write(s.join("작은 파일.txt"), "안녕 원격\n").unwrap();
    fs::write(s.join("empty"), "").unwrap();
    big_file(&s.join("큰 파일.bin"), 24);
    fs::set_permissions(s.join("큰 파일.bin"), fs::Permissions::from_mode(0o640)).unwrap();
    let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    fs::File::options()
        .write(true)
        .open(s.join("작은 파일.txt"))
        .unwrap()
        .set_modified(t)
        .unwrap();
    let c = open(&h);
    let files = ["작은 파일.txt", "empty", "큰 파일.bin"];
    let sum = run(
        spec(
            JobKind::Copy,
            files.iter().map(|f| s.join(f)).collect(),
            Some(d.clone()),
        ),
        up(&c),
        quiet,
    )
    .unwrap();
    assert_eq!((sum.success, sum.failed), (3, 0));
    for f in files {
        assert_eq!(hash_of(&s.join(f)), hash_of(&d.join(f)), "{f}");
    }
    assert!(leftovers(&d).is_empty(), "{:?}", leftovers(&d));
    let mode = fs::metadata(d.join("큰 파일.bin"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o640);
    let got = fs::metadata(d.join("작은 파일.txt"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(got, t, "mtime 이 보존되어야 한다");
}

#[test]
fn upload_conflicts_overwrite_skip_and_replace_atomically() {
    let Some(h) = Sshd::start() else { return };
    let src = tempdir().unwrap();
    let s = src.path().canonicalize().unwrap();
    let dst = tempdir().unwrap();
    let d = dst.path().canonicalize().unwrap();
    fs::write(s.join("a.txt"), "새 내용").unwrap();
    fs::write(d.join("a.txt"), "옛 내용").unwrap();
    let c = open(&h);
    let job = |reply: JobReply| {
        let mut asked = 0;
        let r = run(
            spec(JobKind::Copy, vec![s.join("a.txt")], Some(d.clone())),
            up(&c),
            |e, _| {
                matches!(e, JobEvent::AskConflict { .. }).then(|| {
                    asked += 1;
                    match &reply {
                        JobReply::Overwrite => JobReply::Overwrite,
                        _ => JobReply::Skip,
                    }
                })
            },
        )
        .unwrap();
        (r, asked)
    };
    let (r, asked) = job(JobReply::Skip);
    assert_eq!((asked, r.skipped, r.success), (1, 1, 0));
    assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "옛 내용");
    let (r, asked) = job(JobReply::Overwrite);
    assert_eq!((asked, r.success), (1, 1));
    assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "새 내용");
    assert!(leftovers(&d).is_empty());

    // 원자적 교체: commit 전에는 옛 내용이 그대로이고 임시 파일만 보인다.
    fs::write(d.join("b.txt"), "옛 b").unwrap();
    let mut w = c
        .vfs
        .create(
            &d.join("b.txt"),
            CreateOpts {
                mode: 0o644,
                mtime: None,
            },
        )
        .unwrap();
    w.write_all(&vec![b'x'; 300_000]).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while !d.join(".b.txt.sel-part").exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10))
    }
    assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "옛 b");
    assert!(d.join(".b.txt.sel-part").exists());
    w.commit().unwrap();
    assert_eq!(fs::metadata(d.join("b.txt")).unwrap().len(), 300_000);
    assert!(leftovers(&d).is_empty());
}

#[test]
fn aborted_writers_and_cancelled_uploads_remove_the_part_file() {
    let Some(h) = Sshd::start() else { return };
    let src = tempdir().unwrap();
    let s = src.path().canonicalize().unwrap();
    let dst = tempdir().unwrap();
    let d = dst.path().canonicalize().unwrap();
    let c = open(&h);
    // Drop = 중단
    let mut w = c
        .vfs
        .create(&d.join("x.txt"), CreateOpts::default())
        .unwrap();
    w.write_all("조금".as_bytes()).unwrap();
    drop(w);
    let wait_clean = |what: &str| {
        let until = Instant::now() + Duration::from_secs(5);
        while !leftovers(&d).is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20))
        }
        assert!(leftovers(&d).is_empty(), "{what}: {:?}", leftovers(&d));
    };
    wait_clean("Drop");
    assert!(!d.join("x.txt").exists());
    // 큰 파일 업로드 도중 작업 취소
    big_file(&s.join("huge.bin"), 96);
    let mut cancelled = None;
    let r = run(
        spec(JobKind::Copy, vec![s.join("huge.bin")], Some(d.clone())),
        up(&c),
        |e, job| {
            if let JobEvent::Progress { done_bytes, .. } = e
                && cancelled.is_none()
                && *done_bytes > 2 << 20
            {
                cancelled = Some(Instant::now());
                job.cancel()
            }
            None
        },
    );
    assert!(r.is_err(), "취소로 끝나야 한다");
    wait_clean("취소");
    assert!(!d.join("huge.bin").exists());
}

#[test]
fn remote_mkdir_recursive_delete_rename_and_same_connection_move() {
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let r = dir.path().canonicalize().unwrap();
    let c = open(&h);
    // mkdir(한글, 중첩 경로)
    let s = run(
        spec(JobKind::MkDir, vec![], Some(r.join("새 폴더/안쪽"))),
        same(&c),
        quiet,
    )
    .unwrap();
    assert_eq!(s.success, 1);
    assert!(r.join("새 폴더/안쪽").is_dir());
    // 트리를 만들고 재귀 삭제(링크 포함: 링크는 따라가지 않고 링크만 지운다)
    fs::create_dir_all(r.join("트리/a/b")).unwrap();
    fs::write(r.join("트리/a/b/f.txt"), "1").unwrap();
    fs::write(r.join("트리/g.txt"), "2").unwrap();
    fs::write(r.join("밖.txt"), "남아야 함").unwrap();
    symlink(r.join("밖.txt"), r.join("트리/ln")).unwrap();
    let s = run(
        spec(JobKind::Delete, vec![r.join("트리")], None),
        same(&c),
        quiet,
    )
    .unwrap();
    assert_eq!(s.failed, 0);
    assert!(!r.join("트리").exists());
    assert_eq!(fs::read_to_string(r.join("밖.txt")).unwrap(), "남아야 함");
    // 이름 변경
    fs::write(r.join("old 이름.txt"), "n").unwrap();
    let s = run(
        spec(
            JobKind::Rename,
            vec![r.join("old 이름.txt")],
            Some(r.join("새 이름.txt")),
        ),
        same(&c),
        quiet,
    )
    .unwrap();
    assert_eq!(s.success, 1);
    assert!(r.join("새 이름.txt").exists() && !r.join("old 이름.txt").exists());
    // 이미 있는 이름으로 변경은 거절(질문 없이 작업 거절)
    fs::write(r.join("다른.txt"), "d").unwrap();
    let res = run(
        spec(
            JobKind::Rename,
            vec![r.join("새 이름.txt")],
            Some(r.join("다른.txt")),
        ),
        same(&c),
        quiet,
    )
    .unwrap();
    assert_eq!(res.success, 0);
    assert_eq!(fs::read_to_string(r.join("다른.txt")).unwrap(), "d");
    // 같은 연결 안 이동(폴더 통째로 rename)
    fs::create_dir_all(r.join("이동 원본/하위")).unwrap();
    fs::write(r.join("이동 원본/하위/f"), "m").unwrap();
    fs::create_dir(r.join("목적지")).unwrap();
    let s = run(
        spec(
            JobKind::Move,
            vec![r.join("이동 원본")],
            Some(r.join("목적지")),
        ),
        same(&c),
        quiet,
    )
    .unwrap();
    assert_eq!(s.failed, 0);
    assert_eq!(
        fs::read_to_string(r.join("목적지/이동 원본/하위/f")).unwrap(),
        "m"
    );
    assert!(!r.join("이동 원본").exists());
}

#[test]
fn download_move_and_upload_move_copy_then_delete_the_source() {
    let Some(h) = Sshd::start() else { return };
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let (ra, rb) = (
        a.path().canonicalize().unwrap(),
        b.path().canonicalize().unwrap(),
    );
    fs::create_dir_all(ra.join("폴더/하위")).unwrap();
    fs::write(ra.join("폴더/하위/파일.txt"), "내용").unwrap();
    fs::write(ra.join("단일.txt"), "단일").unwrap();
    symlink("단일.txt", ra.join("폴더/링크")).unwrap();
    let c = open(&h);
    // 로컬 → 원격 이동: 링크는 건너뛰므로 폴더는 비지 않아 원본에 남는다
    let s = run(
        spec(
            JobKind::Move,
            vec![ra.join("폴더"), ra.join("단일.txt")],
            Some(rb.clone()),
        ),
        up(&c),
        quiet,
    )
    .unwrap();
    assert_eq!(s.links, 1);
    assert_eq!(
        fs::read_to_string(rb.join("폴더/하위/파일.txt")).unwrap(),
        "내용"
    );
    assert_eq!(fs::read_to_string(rb.join("단일.txt")).unwrap(), "단일");
    assert!(!ra.join("단일.txt").exists());
    assert!(!ra.join("폴더/하위").exists());
    assert!(
        fs::symlink_metadata(ra.join("폴더/링크")).is_ok(),
        "건너뛴 링크는 원본에 남는다"
    );
    // 원격 → 로컬 이동
    let c2 = tempdir().unwrap();
    let rc = c2.path().canonicalize().unwrap();
    let s = run(
        spec(JobKind::Move, vec![rb.join("단일.txt")], Some(rc.clone())),
        down(&c),
        quiet,
    )
    .unwrap();
    assert_eq!(s.success, 1);
    assert_eq!(fs::read_to_string(rc.join("단일.txt")).unwrap(), "단일");
    assert!(!rb.join("단일.txt").exists());
}

#[test]
fn unwritable_destination_reports_a_korean_permission_error() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    if fs::metadata("/proc/self")
        .map(|m| std::os::unix::fs::MetadataExt::uid(&m))
        .unwrap_or(1)
        == 0
    {
        eprintln!("skipped: root 는 권한 검사를 받지 않는다");
        return;
    }
    let Some(h) = Sshd::start() else { return };
    let src = tempdir().unwrap();
    let s = src.path().canonicalize().unwrap();
    let dst = tempdir().unwrap();
    let d = dst.path().canonicalize().unwrap();
    fs::create_dir(d.join("잠김")).unwrap();
    fs::set_permissions(d.join("잠김"), fs::Permissions::from_mode(0o500)).unwrap();
    fs::write(s.join("a.txt"), "a").unwrap();
    let c = open(&h);
    let mut errors = vec![];
    let r = run(
        spec(JobKind::Copy, vec![s.join("a.txt")], Some(d.join("잠김"))),
        up(&c),
        |e, _| {
            if let JobEvent::AskError { error, .. } = e {
                errors.push(error.clone());
            }
            Some(JobReply::Abort)
        },
    );
    fs::set_permissions(d.join("잠김"), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(r.is_err() || !errors.is_empty());
    assert!(
        errors.iter().any(|e| e.contains("접근 권한이 없습니다")),
        "{errors:?}"
    );
    assert!(!d.join("잠김/a.txt").exists());
    // mkdir 도 같은 메시지
    fs::set_permissions(d.join("잠김"), fs::Permissions::from_mode(0o500)).unwrap();
    let e = c.vfs.mkdir(&d.join("잠김/새"), 0o755).unwrap_err();
    fs::set_permissions(d.join("잠김"), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(sel::error::describe(&e), "접근 권한이 없습니다");
}

// ───────── 끊김·재연결 ─────────
fn children_of(pid: u32) -> Vec<u32> {
    let mut out = vec![];
    for e in fs::read_dir("/proc").unwrap().flatten() {
        let Ok(p) = e.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(format!("/proc/{p}/stat")) else {
            continue;
        };
        // "pid (comm) S ppid ..." — comm 에 공백·괄호가 있을 수 있으므로 마지막 ')' 뒤를 본다.
        let rest = &stat[stat.rfind(')').unwrap() + 2..];
        if rest.split(' ').nth(1).and_then(|v| v.parse::<u32>().ok()) == Some(pid) {
            out.push(p)
        }
    }
    out
}
fn descendants(pid: u32) -> Vec<u32> {
    let mut all = vec![];
    let mut todo = children_of(pid);
    while let Some(p) = todo.pop() {
        all.push(p);
        todo.extend(children_of(p));
    }
    all
}
/// 이 시험이 띄운 sshd 의 연결별 자식 프로세스만 강제 종료한다(리스너는 남겨 재연결을 허용).
fn kill_connections(h: &Sshd) -> Vec<u32> {
    let pids = descendants(h.pid());
    for p in &pids {
        let _ = std::process::Command::new("kill")
            .args(["-9", &p.to_string()])
            .status();
    }
    pids
}
fn gone(pid: u32) -> bool {
    // 좀비도 "없음"으로 본다.
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|s| s[s.rfind(')').unwrap() + 2..].starts_with('Z'))
        .unwrap_or(true)
}
fn wait_gone(pids: &[u32]) -> bool {
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if pids.iter().all(|&p| gone(p)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    false
}

#[test]
fn connection_lost_during_upload_flows_to_error_question_and_retry_succeeds_after_reconnect() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let src = tempdir().unwrap();
    let s = src.path().canonicalize().unwrap();
    let dst = tempdir().unwrap();
    let d = dst.path().canonicalize().unwrap();
    big_file(&s.join("큰.bin"), 64);
    let c = open(&h);
    let old_pid = c.vfs.session().pid().unwrap();
    let id = c.vfs.id();
    // 끊김 알림(앱의 ConnLost 이벤트와 같은 경로)
    let (ltx, lrx) = mpsc::channel();
    c.vfs.session().watch(move |why| {
        let _ = ltx.send((Instant::now(), why.to_owned()));
    });
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(
        spec(JobKind::Copy, vec![s.join("큰.bin")], Some(d.clone())),
        up(&c),
        tx,
    );
    let mut killed = None;
    let mut killed_pids = vec![];
    let mut first_error = None;
    let mut retries_without_reconnect = 0;
    let mut reconnected = false;
    let deadline = Instant::now() + Duration::from_secs(90);
    let summary = loop {
        assert!(Instant::now() < deadline, "시간 초과");
        match rx.recv_timeout(Duration::from_secs(60)).unwrap() {
            AppEvent::Job(JobEvent::Progress { done_bytes, .. })
                if killed.is_none() && done_bytes > 3 << 20 =>
            {
                killed = Some(Instant::now());
                killed_pids = kill_connections(&h);
                assert!(!killed_pids.is_empty());
            }
            AppEvent::Job(JobEvent::AskError { error, .. }) => {
                assert!(
                    error.starts_with("연결이 끊겼습니다"),
                    "오류 질문 문구: {error}"
                );
                first_error.get_or_insert(Instant::now());
                if retries_without_reconnect < 2 {
                    // 재연결 전의 재시도는 계속 실패해야 한다.
                    retries_without_reconnect += 1;
                    job.replies.send(JobReply::Retry).unwrap();
                } else if !reconnected {
                    // 재연결: 같은 대상으로 Connect 를 다시 실행한 것과 같다.
                    let (v2, _) = sftp::connect(&c.spec, &c.cfg, &Cancel::new()).unwrap();
                    assert!(
                        Arc::ptr_eq(&v2, &c.vfs),
                        "같은 연결 객체에 새 세션을 끼운다"
                    );
                    assert_eq!(v2.id(), id);
                    assert_ne!(v2.session().pid().unwrap(), old_pid);
                    reconnected = true;
                    job.replies.send(JobReply::Retry).unwrap();
                } else {
                    panic!("재연결 뒤에도 실패: {error}")
                }
            }
            AppEvent::Job(JobEvent::Done { summary }) => break summary,
            AppEvent::Job(JobEvent::Cancelled { .. }) => panic!("취소되면 안 된다"),
            _ => (),
        }
    };
    assert!(reconnected && retries_without_reconnect == 2);
    assert_eq!((summary.success, summary.failed), (1, 0), "{summary:?}");
    assert_eq!(hash_of(&s.join("큰.bin")), hash_of(&d.join("큰.bin")));
    assert!(leftovers(&d).is_empty(), "{:?}", leftovers(&d));
    // 끊김 알림은 종료 직후 도착한다.
    let (at, why) = lrx.recv_timeout(Duration::from_secs(3)).expect("끊김 알림");
    eprintln!(
        "끊김 감지: 종료 후 {:?}, 질문까지 {:?}, 이유: {why}",
        at.saturating_duration_since(killed.unwrap()),
        first_error
            .unwrap()
            .saturating_duration_since(killed.unwrap())
    );
    assert!(at.saturating_duration_since(killed.unwrap()) < Duration::from_secs(2));
    // 정리: 재연결 전 세션(old_pid)과 죽인 sshd 자식들은 남지 않는다.
    drop(c);
    let mut all = killed_pids;
    all.push(old_pid);
    assert!(wait_gone(&all), "프로세스가 남았다: {all:?}");
}

#[test]
fn lost_connection_shows_state_in_the_app_and_reconnect_refreshes_every_panel() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let r = dir.path().canonicalize().unwrap();
    fs::write(r.join("a.txt"), "a").unwrap();
    let c = open(&h);
    let pid = c.vfs.session().pid().unwrap();
    let vref = remote(&c);
    let mut st = AppState::new(
        [r.clone(), r.clone()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut st, AppEvent::Input(Event::Resize(100, 30)));
    for p in st.panels.iter_mut() {
        p.set_location(Location {
            vfs: vref.clone(),
            path: r.clone(),
        });
    }
    let screen = |st: &AppState| {
        let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
        t.draw(|f| ui::draw(f, st)).unwrap();
        t.backend()
            .buffer()
            .content
            .chunks(100)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    };
    // 마지막 목록(연결이 살아 있을 때 받은 것)을 채운다.
    for p in st.panels.iter_mut() {
        let list = c.vfs.list(&r, &Cancel::new()).unwrap().entries;
        let entries = vfs::finish_listing(list, Default::default(), vfs::synthetic_dotdot());
        let generation = p.load_gen;
        p.receive(generation, Ok(entries));
    }
    assert!(screen(&st).contains("[SFTP]"));
    let (ntx, nrx) = mpsc::channel();
    c.vfs.session().watch(move |why| {
        let _ = ntx.send(why.to_owned());
    });
    let killed = kill_connections(&h);
    let why = nrx.recv_timeout(Duration::from_secs(3)).expect("끊김 알림");
    // 앱 처리 시간(UI 반응)
    let t0 = Instant::now();
    let fx = update(
        &mut st,
        AppEvent::ConnLost {
            id: vref.id,
            reason: why.clone(),
        },
    );
    let draw = screen(&st);
    let handled = t0.elapsed();
    eprintln!("ConnLost 처리+그리기: {handled:?}");
    assert!(handled < Duration::from_millis(50), "{handled:?}");
    assert!(fx.is_empty());
    let compact: String = draw.split_whitespace().collect();
    assert!(draw.contains("[SFTP x]"), "{draw}");
    assert!(compact.contains("연결이끊겼습니다"), "{draw}");
    // 마지막 목록은 유지된다
    assert!(draw.contains("a.txt"), "{draw}");
    for p in &st.panels {
        assert!(p.error.as_deref().unwrap().starts_with("연결이 끊겼습니다"));
    }
    // 키 입력도 즉시 처리된다
    let t0 = Instant::now();
    update(
        &mut st,
        AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE))),
    );
    assert!(t0.elapsed() < Duration::from_millis(50));
    // 끊긴 연결에 대한 새로고침은 끊김 오류로 끝난다
    let e = c.vfs.list(&r, &Cancel::new()).err().unwrap();
    assert!(sftp::session::is_conn_lost(&e));
    // 재연결: Opened 가 오면 접속한 패널은 시작 경로로, 다른 패널은 자기 경로로 새로고침한다.
    let generation = match st.panels[0].connect(
        0,
        ConnectSpec {
            target: Target::parse("selhost").unwrap(),
            identity: None,
        },
    ) {
        Effect::Connect { r#gen, .. } => r#gen,
        _ => unreachable!(),
    };
    let (v, p) = sftp::connect(&c.spec, &c.cfg, &Cancel::new()).unwrap();
    let eff = update(
        &mut st,
        AppEvent::Opened {
            panel: 0,
            r#gen: generation,
            result: Ok((VfsRef::new(v), p)),
            note: None,
        },
    );
    let loads: Vec<usize> = eff
        .iter()
        .filter_map(|e| match e {
            Effect::LoadDir { panel, .. } => Some(*panel),
            _ => None,
        })
        .collect();
    assert_eq!(loads, vec![0, 1], "두 패널이 모두 새로고침되어야 한다");
    assert!(!c.vfs.is_lost());
    assert_eq!(c.vfs.list(&r, &Cancel::new()).unwrap().entries.len(), 1);
    let _ = (pid, killed);
    drop(c);
}

#[test]
fn copy_confirmation_names_the_sftp_server_and_remote_copy_rules_are_enforced() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let dir = tempdir().unwrap();
    let r = dir.path().canonicalize().unwrap();
    fs::create_dir(r.join("로컬")).unwrap();
    fs::create_dir(r.join("원격")).unwrap();
    fs::write(r.join("로컬/f.txt"), "1").unwrap();
    let c = open(&h);
    let mut st = AppState::new(
        [r.join("로컬"), r.join("원격")],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut st, AppEvent::Input(Event::Resize(100, 30)));
    st.panels[1].set_location(Location {
        vfs: remote(&c),
        path: r.join("원격"),
    });
    // 로컬 목록 적재(테스트에서는 이펙트를 직접 실행하지 않으므로 항목을 채운다)
    let entries = vfs::finish_listing(
        vec![vfs::LocalVfs.stat(&r.join("로컬/f.txt")).unwrap()],
        Default::default(),
        vfs::synthetic_dotdot(),
    );
    let g = st.panels[0].load_gen;
    st.panels[0].receive(g, Ok(entries));
    st.panels[0].cursor = 1;
    update(
        &mut st,
        AppEvent::Input(Event::Key(KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE))),
    );
    update(
        &mut st,
        AppEvent::Input(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        ))),
    );
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| ui::draw(f, &st)).unwrap();
    let text: String = t
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    let compact: String = text.split_whitespace().collect();
    let want = "1개항목을sftp서버(selhost)로복사하시겠습니까?";
    assert!(compact.contains(want), "{compact}");
    // 원격↔원격: P2d부터 복사와 이동 모두 허용
    let a = remote(&c);
    let other = a.clone();
    assert_eq!(vfs::copy_guard(&a, &other, false), Ok(()));
    assert_eq!(vfs::copy_guard(&a, &other, true), Ok(()));
}

#[test]
fn no_ssh_or_sshd_process_started_by_these_tests_survives() {
    let Some(h) = Sshd::start() else { return };
    let c = open(&h);
    let ssh_pid = c.vfs.session().pid().unwrap();
    let sshd_children = descendants(h.pid());
    assert!(!sshd_children.is_empty(), "연결별 sshd 자식이 있어야 한다");
    drop(c);
    let mut all = sshd_children;
    all.push(ssh_pid);
    assert!(wait_gone(&all), "연결을 닫았는데 남은 프로세스: {all:?}");
    let listener = h.pid();
    drop(h);
    assert!(wait_gone(&[listener]), "sshd 리스너가 남았다");
}
