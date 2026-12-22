//! P2d D1-1: 원격↔원격 복사·이동. 임시 sshd 두 개(서로 다른 설정·포트·루트 디렉터리)로 시험한다.
//! sshd가 없으면 건너뛴다. 이 시험이 띄운 ssh/sshd 프로세스만 정리한다.
#[path = "common/sshd.rs"]
mod sshd;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    app::{AppState, Dialog, Effect, update},
    config::RemoteConfig,
    event::AppEvent,
    input::profile,
    ops::{self, Job, JobEvent, JobKind, JobReply, JobSpec, JobSummary, JobVfs},
    sftp::{self, ConnectSpec, RemoteVfs, Target},
    ui,
    vfs::{self, Cancel, Location, Vfs, VfsRef},
};
use sshd::Sshd;
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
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
    let cfg = h.remote_config();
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
fn between(a: &Conn, b: &Conn) -> JobVfs {
    JobVfs {
        src: remote(a),
        dst: remote(b),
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
        n += k as u64;
    }
}
fn hash_of(p: &Path) -> (u64, u64) {
    fnv(fs::File::open(p).unwrap())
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
fn leftovers(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".sel-part"))
        .collect();
    v.sort();
    v
}
fn spec(kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> JobSpec {
    JobSpec {
        kind,
        sources,
        dest: Some(dest),
    }
}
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
                let ask = matches!(e, JobEvent::AskConflict { .. } | JobEvent::AskError { .. });
                match answer(&e, &job) {
                    Some(r) if ask => job.replies.send(r).unwrap(),
                    _ if ask => panic!("답이 없는 질문: {e:?}"),
                    _ => (),
                }
            }
            _ => (),
        }
    }
}
fn quiet(_: &JobEvent, _: &Job) -> Option<JobReply> {
    None
}
/// 서버 두 개와 각자의 루트 디렉터리(서로 다른 임시 디렉터리).
struct Pair {
    ha: Sshd,
    hb: Sshd,
    ra: tempfile::TempDir,
    rb: tempfile::TempDir,
}
fn pair() -> Option<Pair> {
    let ha = Sshd::start()?;
    let hb = Sshd::start()?;
    assert_ne!(ha.port, hb.port);
    Some(Pair {
        ha,
        hb,
        ra: tempdir().unwrap(),
        rb: tempdir().unwrap(),
    })
}
impl Pair {
    fn a(&self) -> PathBuf {
        self.ra.path().canonicalize().unwrap()
    }
    fn b(&self) -> PathBuf {
        self.rb.path().canonicalize().unwrap()
    }
}
fn children_of(pid: u32) -> Vec<u32> {
    let mut out = vec![];
    for e in fs::read_dir("/proc").unwrap().flatten() {
        let Ok(p) = e.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(format!("/proc/{p}/stat")) else {
            continue;
        };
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
fn wait_clean(dir: &Path, what: &str) {
    let until = Instant::now() + Duration::from_secs(5);
    while !leftovers(dir).is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20))
    }
    assert!(leftovers(dir).is_empty(), "{what}: {:?}", leftovers(dir));
}

#[test]
fn copy_between_two_servers_matches_by_hash_including_dirs_korean_names_and_mode() {
    let Some(p) = pair() else { return };
    let (a, b) = (p.a(), p.b());
    fs::create_dir_all(a.join("묶음/하위")).unwrap();
    fs::write(a.join("묶음/한글 이름.txt"), "안녕 서버 B\n").unwrap();
    fs::write(a.join("묶음/하위/empty"), "").unwrap();
    big_file(&a.join("묶음/큰.bin"), 24);
    fs::set_permissions(a.join("묶음/큰.bin"), fs::Permissions::from_mode(0o640)).unwrap();
    fs::create_dir(b.join("받는곳")).unwrap();
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let sum = run(
        spec(JobKind::Copy, vec![a.join("묶음")], b.join("받는곳")),
        between(&ca, &cb),
        quiet,
    )
    .unwrap();
    assert_eq!((sum.failed, sum.skipped), (0, 0), "{sum:?}");
    for f in ["한글 이름.txt", "하위/empty", "큰.bin"] {
        assert_eq!(
            hash_of(&a.join("묶음").join(f)),
            hash_of(&b.join("받는곳/묶음").join(f)),
            "{f}"
        );
    }
    let mode = fs::metadata(b.join("받는곳/묶음/큰.bin"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o640);
    // 복사이므로 원본은 그대로다.
    assert!(a.join("묶음/큰.bin").exists());
    assert!(leftovers(&b.join("받는곳/묶음")).is_empty());
}

#[test]
fn move_between_two_servers_deletes_the_source_only_after_a_full_copy() {
    let Some(p) = pair() else { return };
    let (a, b) = (p.a(), p.b());
    fs::create_dir_all(a.join("옮길")).unwrap();
    fs::write(a.join("옮길/가.txt"), "가").unwrap();
    big_file(&a.join("옮길/나.bin"), 8);
    fs::write(a.join("단일.txt"), "단일").unwrap();
    fs::create_dir(b.join("대상")).unwrap();
    let want = hash_of(&a.join("옮길/나.bin"));
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let sum = run(
        spec(
            JobKind::Move,
            vec![a.join("옮길"), a.join("단일.txt")],
            b.join("대상"),
        ),
        between(&ca, &cb),
        quiet,
    )
    .unwrap();
    assert_eq!(sum.failed, 0, "{sum:?}");
    assert_eq!(hash_of(&b.join("대상/옮길/나.bin")), want);
    assert_eq!(fs::read_to_string(b.join("대상/단일.txt")).unwrap(), "단일");
    assert!(!a.join("옮길").exists() && !a.join("단일.txt").exists());
    // 대상에 쓸 수 없으면(읽기 전용 디렉터리) 원본은 지우지 않는다.
    fs::write(a.join("남을.txt"), "남아야 함").unwrap();
    fs::create_dir(b.join("잠김")).unwrap();
    fs::set_permissions(b.join("잠김"), fs::Permissions::from_mode(0o500)).unwrap();
    let mut asked = 0;
    let sum = run(
        spec(JobKind::Move, vec![a.join("남을.txt")], b.join("잠김")),
        between(&ca, &cb),
        |e, _| {
            matches!(e, JobEvent::AskError { .. }).then(|| {
                asked += 1;
                JobReply::SkipError
            })
        },
    )
    .unwrap();
    fs::set_permissions(b.join("잠김"), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!((asked, sum.failed), (1, 1), "{sum:?}");
    assert_eq!(fs::read_to_string(a.join("남을.txt")).unwrap(), "남아야 함");
    assert!(!b.join("잠김/남을.txt").exists());
}

#[test]
fn copy_inside_one_server_streams_and_still_asks_about_existing_targets() {
    let Some(h) = Sshd::start() else { return };
    let r = tempdir().unwrap();
    let r = r.path().canonicalize().unwrap();
    fs::create_dir_all(r.join("원본")).unwrap();
    fs::create_dir_all(r.join("사본")).unwrap();
    big_file(&r.join("원본/큰.bin"), 16);
    fs::write(r.join("원본/한글.txt"), "내용").unwrap();
    let c = open(&h);
    let same = || JobVfs {
        src: remote(&c),
        dst: remote(&c),
    };
    let sum = run(
        spec(
            JobKind::Copy,
            vec![r.join("원본/큰.bin"), r.join("원본/한글.txt")],
            r.join("사본"),
        ),
        same(),
        quiet,
    )
    .unwrap();
    assert_eq!((sum.success, sum.failed), (2, 0), "{sum:?}");
    assert_eq!(
        hash_of(&r.join("원본/큰.bin")),
        hash_of(&r.join("사본/큰.bin"))
    );
    // 크기·시각이 같은 같은 이름이 다른 폴더에 있어도 "같은 파일" 오류가 아니라 덮어쓰기 질문이다.
    let mut conflicts = 0;
    let sum = run(
        spec(JobKind::Copy, vec![r.join("원본/한글.txt")], r.join("사본")),
        same(),
        |e, _| {
            matches!(e, JobEvent::AskConflict { .. }).then(|| {
                conflicts += 1;
                JobReply::Overwrite
            })
        },
    )
    .unwrap();
    assert_eq!((conflicts, sum.success, sum.failed), (1, 1, 0), "{sum:?}");
    // 자기 자신 위로의 복사는 거절한다.
    let mut errors = vec![];
    let sum = run(
        spec(JobKind::Copy, vec![r.join("원본/한글.txt")], r.join("원본")),
        same(),
        |e, _| match e {
            JobEvent::AskError { error, .. } => {
                errors.push(error.clone());
                Some(JobReply::SkipError)
            }
            _ => None,
        },
    );
    let failed = match sum {
        Ok(s) | Err(s) => s.failed,
    };
    assert_eq!(failed, 1, "{errors:?}");
    assert_eq!(fs::read_to_string(r.join("원본/한글.txt")).unwrap(), "내용");
    // 같은 연결의 이동은 서버 쪽 이름 변경이다.
    let sum = run(
        spec(
            JobKind::Move,
            vec![r.join("사본/한글.txt")],
            r.join("원본/옮김.txt"),
        ),
        same(),
        quiet,
    )
    .unwrap();
    assert_eq!(sum.failed, 0);
    assert!(r.join("원본/옮김.txt").exists() && !r.join("사본/한글.txt").exists());
}

#[test]
fn cancelling_a_server_to_server_copy_removes_the_part_files_on_both_sides() {
    let Some(p) = pair() else { return };
    let (a, b) = (p.a(), p.b());
    big_file(&a.join("huge.bin"), 96);
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let mut cancelled = false;
    let r = run(
        spec(JobKind::Copy, vec![a.join("huge.bin")], b.clone()),
        between(&ca, &cb),
        |e, job| {
            if let JobEvent::Progress { done_bytes, .. } = e
                && !cancelled
                && *done_bytes > 2 << 20
            {
                cancelled = true;
                job.cancel()
            }
            None
        },
    );
    assert!(r.is_err(), "취소로 끝나야 한다");
    wait_clean(&a, "원본 쪽");
    wait_clean(&b, "대상 쪽");
    assert!(!b.join("huge.bin").exists());
    assert!(a.join("huge.bin").exists(), "원본은 그대로");
}

#[test]
fn losing_the_destination_server_mid_copy_asks_then_a_reconnect_retry_completes_with_matching_hash()
{
    let Some(p) = pair() else { return };
    let (a, b) = (p.a(), p.b());
    big_file(&a.join("큰.bin"), 64);
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let old_pid = cb.vfs.session().pid().unwrap();
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(
        spec(JobKind::Copy, vec![a.join("큰.bin")], b.clone()),
        between(&ca, &cb),
        tx,
    );
    let (mut killed, mut reconnected, mut retries) = (vec![], false, 0);
    let deadline = Instant::now() + Duration::from_secs(90);
    let summary = loop {
        assert!(Instant::now() < deadline, "시간 초과");
        match rx.recv_timeout(Duration::from_secs(60)).unwrap() {
            AppEvent::Job(JobEvent::Progress { done_bytes, .. })
                if killed.is_empty() && done_bytes > 3 << 20 =>
            {
                killed = kill_connections(&p.hb);
                assert!(!killed.is_empty());
            }
            AppEvent::Job(JobEvent::AskError { error, .. }) => {
                assert!(error.starts_with("연결이 끊겼습니다"), "{error}");
                if retries < 2 {
                    retries += 1;
                    job.replies.send(JobReply::Retry).unwrap();
                } else if !reconnected {
                    let (v2, _) = sftp::connect(&cb.spec, &cb.cfg, &Cancel::new()).unwrap();
                    assert!(Arc::ptr_eq(&v2, &cb.vfs));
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
    assert!(reconnected);
    assert_eq!((summary.success, summary.failed), (1, 0), "{summary:?}");
    assert_eq!(hash_of(&a.join("큰.bin")), hash_of(&b.join("큰.bin")));
    assert!(a.join("큰.bin").exists());
    // 끊긴 쪽이 남긴 임시 파일은 재시도가 같은 이름으로 덮어써 정리된다.
    wait_clean(&b, "재시도 뒤");
    drop((ca, cb));
    let mut all = killed;
    all.push(old_pid);
    assert!(wait_gone(&all), "프로세스가 남았다: {all:?}");
}

#[test]
fn losing_the_source_server_mid_copy_aborts_cleanly_and_keeps_the_source() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(p) = pair() else { return };
    let (a, b) = (p.a(), p.b());
    big_file(&a.join("큰.bin"), 64);
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let mut killed = vec![];
    let mut asked = 0;
    let r = run(
        spec(JobKind::Copy, vec![a.join("큰.bin")], b.clone()),
        between(&ca, &cb),
        |e, _| match e {
            JobEvent::Progress { done_bytes, .. } if killed.is_empty() && *done_bytes > 3 << 20 => {
                killed = kill_connections(&p.ha);
                None
            }
            JobEvent::AskError { error, .. } => {
                asked += 1;
                assert!(error.starts_with("연결이 끊겼습니다"), "{error}");
                Some(JobReply::Abort)
            }
            _ => None,
        },
    );
    assert!(asked >= 1 && !killed.is_empty());
    let sum = match r {
        Ok(s) | Err(s) => s,
    };
    assert_eq!(sum.success, 0, "{sum:?}");
    assert!(a.join("큰.bin").exists());
    assert!(!b.join("큰.bin").exists());
    // 쓰던 쪽(B)은 살아 있으므로 임시 파일이 남지 않는다.
    wait_clean(&b, "원본 끊김");
    drop((ca, cb));
    assert!(wait_gone(&killed));
}

fn press(st: &mut AppState, k: KeyCode) -> Vec<Effect> {
    update(
        st,
        AppEvent::Input(Event::Key(KeyEvent::new(k, KeyModifiers::NONE))),
    )
}
fn load_panel(st: &mut AppState, panel: usize, c: &Conn, dir: &Path) {
    st.panels[panel].set_location(Location {
        vfs: remote(c),
        path: dir.to_path_buf(),
    });
    let out = c.vfs.list(dir, &Cancel::new()).unwrap();
    let entries = vfs::finish_listing(out.entries, Default::default(), vfs::synthetic_dotdot());
    let g = st.panels[panel].load_gen;
    st.panels[panel].receive(g, Ok(entries));
}
fn screen(st: &AppState) -> String {
    let mut t = Terminal::new(TestBackend::new(110, 30)).unwrap();
    t.draw(|f| ui::draw(f, st)).unwrap();
    let text: String = t
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    text.split_whitespace().collect()
}

#[test]
fn ui_confirmation_names_both_servers_and_the_copy_runs_through_the_app() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(p) = pair() else { return };
    let (a, b) = (p.a(), p.b());
    fs::write(a.join("a.txt"), "ui 복사").unwrap();
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let mut st = AppState::new(
        [a.clone(), b.clone()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut st, AppEvent::Input(Event::Resize(110, 30)));
    load_panel(&mut st, 0, &ca, &a);
    load_panel(&mut st, 1, &cb, &b);
    st.panels[0].cursor = 1;
    press(&mut st, KeyCode::F(5));
    assert!(matches!(st.dialog, Some(Dialog::Input { .. })));
    press(&mut st, KeyCode::Enter);
    assert!(matches!(st.dialog, Some(Dialog::Confirm { .. })));
    let text = screen(&st);
    assert!(
        text.contains("sftp서버(") && text.contains(")에서서버("),
        "{text}"
    );
    assert!(text.contains("1개항목을복사하시겠습니까?"), "{text}");
    let effects = press(&mut st, KeyCode::Enter);
    let [Effect::StartJobVfs { spec, vfs }] = effects.as_slice() else {
        panic!("작업 효과가 하나여야 한다")
    };
    assert_eq!(spec.kind, JobKind::Copy);
    assert!(!vfs.src.is_local() && !vfs.dst.is_local() && vfs.src.id != vfs.dst.id);
    let sum = run(
        JobSpec {
            kind: spec.kind,
            sources: spec.sources.clone(),
            dest: spec.dest.clone(),
        },
        vfs.clone(),
        quiet,
    )
    .unwrap();
    assert_eq!(sum.success, 1);
    assert_eq!(fs::read_to_string(b.join("a.txt")).unwrap(), "ui 복사");
    // 같은 서버 안 복사는 "안에서"로 표시한다.
    let mut st = AppState::new(
        [a.clone(), a.clone()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut st, AppEvent::Input(Event::Resize(110, 30)));
    load_panel(&mut st, 0, &ca, &a);
    load_panel(&mut st, 1, &ca, &a);
    st.panels[0].cursor = 1;
    press(&mut st, KeyCode::F(5));
    press(&mut st, KeyCode::Enter);
    assert!(screen(&st).contains(")안에서"));
}

#[test]
fn no_process_started_by_these_tests_survives() {
    let Some(p) = pair() else { return };
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let pids: Vec<u32> = [
        ca.vfs.session().pid().unwrap(),
        cb.vfs.session().pid().unwrap(),
    ]
    .into_iter()
    .chain(descendants(p.ha.pid()))
    .chain(descendants(p.hb.pid()))
    .collect();
    let listeners = [p.ha.pid(), p.hb.pid()];
    assert!(pids.len() >= 4);
    drop((ca, cb));
    assert!(wait_gone(&pids), "남은 프로세스: {pids:?}");
    drop(p);
    assert!(wait_gone(&listeners), "sshd 리스너가 남았다");
}

/// 회귀: 원격 디렉터리 이동은 하위 항목을 지울 때 바뀌는 디렉터리 시각 때문에
/// '원본이 변경되었습니다'로 실패하면 안 된다(디렉터리가 오래되었을 때 항상 재현).
#[test]
fn moving_an_old_remote_directory_is_not_reported_as_changed() {
    let Some(p) = pair() else { return };
    let (a, b) = (p.a(), p.b());
    fs::create_dir_all(a.join("묵은/속")).unwrap();
    fs::write(a.join("묵은/속/파일.txt"), "내용").unwrap();
    fs::create_dir(b.join("대상")).unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let (ca, cb) = (open(&p.ha), open(&p.hb));
    let sum = run(
        spec(JobKind::Move, vec![a.join("묵은")], b.join("대상")),
        between(&ca, &cb),
        quiet,
    )
    .unwrap();
    assert_eq!(sum.failed, 0, "{sum:?}");
    assert_eq!(
        fs::read_to_string(b.join("대상/묵은/속/파일.txt")).unwrap(),
        "내용"
    );
    assert!(!a.join("묵은").exists());
}
