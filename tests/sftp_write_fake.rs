//! B4: 가짜 SFTP 서버(소켓 쌍)로 쓰기 응답 오류, rename 방식, 연속 시간 초과, 취소 지연을 시험한다. sshd 불필요.
use sel::{
    config::RemoteConfig,
    sftp::{
        RemoteVfs, Target,
        session::{Session, is_conn_lost},
        wire::{self, Packet, ty},
    },
    vfs::{self, Cancel, CreateOpts, Vfs},
};
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct Fake {
    vfs: Arc<RemoteVfs>,
    sock: UnixStream,
    server: Option<JoinHandle<()>>,
}
impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.sock.shutdown(Shutdown::Both);
        if let Some(h) = self.server.take() {
            let _ = h.join();
        }
    }
}
fn cfg(timeout: u64, inflight: usize) -> RemoteConfig {
    RemoteConfig {
        request_timeout_secs: timeout,
        inflight,
        read_chunk_kib: 4,
        ..Default::default()
    }
}
fn start(cfg: RemoteConfig, script: impl FnOnce(UnixStream) + Send + 'static) -> Fake {
    let (client, server) = UnixStream::pair().unwrap();
    let h = thread::spawn(move || script(server));
    let sock = client.try_clone().unwrap();
    let session = Session::start(
        Box::new(client.try_clone().unwrap()),
        Box::new(client),
        None,
        Default::default(),
        cfg,
        &Cancel::new(),
        Duration::from_secs(5),
    )
    .unwrap();
    session.set_home("/".into());
    Fake {
        vfs: Arc::new(RemoteVfs::new(
            1,
            Target::parse("fake").unwrap(),
            "fake".into(),
            session,
        )),
        sock,
        server: Some(h),
    }
}

// ---- 서버 쪽 도우미 ----
fn handshake(s: &mut UnixStream, exts: &[&str]) {
    let (t, _) = wire::read_packet(s).unwrap();
    assert_eq!(t, ty::INIT);
    let mut p = Packet::new(ty::VERSION);
    p.u32(3);
    for e in exts {
        p.string(e.as_bytes()).string(b"1");
    }
    s.write_all(&p.finish()).unwrap();
}
/// `(타입, ID, 나머지 본문)`. 연결이 닫히면 `None`.
fn req(s: &mut UnixStream) -> Option<(u8, u32, Vec<u8>)> {
    let (t, body) = wire::read_packet(s).ok()?;
    let id = u32::from_be_bytes(body[..4].try_into().unwrap());
    Some((t, id, body[4..].to_vec()))
}
fn send(s: &mut UnixStream, p: Packet) {
    let _ = s.write_all(&p.finish());
}
fn status(s: &mut UnixStream, id: u32, code: u32, msg: &str) {
    let mut p = Packet::new(ty::STATUS);
    p.u32(id).u32(code).string(msg.as_bytes()).string(b"");
    send(s, p)
}
fn handle(s: &mut UnixStream, id: u32, h: &[u8]) {
    let mut p = Packet::new(ty::HANDLE);
    p.u32(id).string(h);
    send(s, p)
}
fn attrs(s: &mut UnixStream, id: u32, perm: u32, size: u64) {
    let mut p = Packet::new(ty::ATTRS);
    p.u32(id)
        .u32(wire::ATTR_SIZE | wire::ATTR_PERMISSIONS)
        .u64(size)
        .u32(perm);
    send(s, p)
}
fn first_string(body: &[u8]) -> Vec<u8> {
    let n = u32::from_be_bytes(body[..4].try_into().unwrap()) as usize;
    body[4..4 + n].to_vec()
}
fn opts() -> CreateOpts {
    CreateOpts {
        mode: 0o644,
        mtime: Some(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
    }
}

#[test]
fn a_failed_write_status_is_reported_by_a_later_write_or_commit_and_nothing_more_is_sent() {
    let (log_tx, log_rx) = mpsc::channel::<String>();
    let f = start(cfg(10, 4), move |mut s| {
        handshake(&mut s, &[]);
        let mut writes = 0;
        while let Some((t, id, body)) = req(&mut s) {
            match t {
                ty::OPEN => {
                    log_tx
                        .send(format!(
                            "OPEN {}",
                            String::from_utf8_lossy(&first_string(&body))
                        ))
                        .unwrap();
                    handle(&mut s, id, b"H")
                }
                ty::WRITE => {
                    writes += 1;
                    log_tx.send("WRITE".into()).unwrap();
                    // 세 번째 쓰기부터 실패한다(앞의 둘은 성공).
                    if writes >= 3 {
                        status(&mut s, id, 4, "disk full")
                    } else {
                        status(&mut s, id, 0, "")
                    }
                }
                ty::CLOSE => {
                    log_tx.send("CLOSE".into()).unwrap();
                    status(&mut s, id, 0, "")
                }
                ty::REMOVE => {
                    log_tx
                        .send(format!(
                            "REMOVE {}",
                            String::from_utf8_lossy(&first_string(&body))
                        ))
                        .unwrap();
                    status(&mut s, id, 0, "")
                }
                _ => status(&mut s, id, 8, ""),
            }
        }
    });
    let mut w = f.vfs.create(Path::new("/d/파일.txt"), opts()).unwrap();
    // 청크 4 KiB, 창 4. 100개를 보내는 동안 실패가 보고되어야 한다.
    let chunk = vec![7u8; 4096];
    let mut failed_at = None;
    for i in 0..100 {
        match w.write_all(&chunk) {
            Ok(()) => {}
            Err(e) => {
                failed_at = Some((i, e));
                break;
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    let commit_err = if failed_at.is_none() {
        Some(w.commit().unwrap_err())
    } else {
        // 이후 쓰기는 더 보내지 않고 오류를 돌려준다.
        assert!(w.write_all(&chunk).is_err());
        drop(w);
        None
    };
    let err = failed_at.map(|(_, e)| e).or(commit_err).unwrap();
    assert!(
        sel::error::describe(&err).contains("disk full"),
        "{}",
        sel::error::describe(&err)
    );
    drop(f); // 서버 스레드 종료
    let log: Vec<String> = log_rx.try_iter().collect();
    let writes = log.iter().filter(|l| *l == "WRITE").count();
    // 실패(3번째) 이후 창(4)과 보고 지연을 고려해도 100개를 모두 보내지는 않는다.
    assert!(writes < 20, "실패 뒤에도 계속 보냄: {writes}");
    assert_eq!(log[0], "OPEN /d/.파일.txt.sel-part", "{log:?}");
    assert!(
        log.iter().any(|l| l == "REMOVE /d/.파일.txt.sel-part"),
        "중단 시 임시 파일을 지워야 한다: {log:?}"
    );
}

#[test]
fn failure_of_the_last_write_is_reported_by_commit_and_final_name_is_not_created() {
    let (log_tx, log_rx) = mpsc::channel::<String>();
    let f = start(cfg(10, 8), move |mut s| {
        handshake(&mut s, &["posix-rename@openssh.com"]);
        while let Some((t, id, body)) = req(&mut s) {
            match t {
                ty::OPEN => handle(&mut s, id, b"H"),
                // 응답을 늦춰 commit 이 기다리는 동안 실패가 도착하게 한다.
                ty::WRITE => {
                    thread::sleep(Duration::from_millis(100));
                    status(&mut s, id, 3, "")
                }
                ty::EXTENDED => {
                    log_tx.send("EXTENDED".into()).unwrap();
                    status(&mut s, id, 0, "")
                }
                ty::REMOVE => {
                    log_tx
                        .send(format!(
                            "REMOVE {}",
                            String::from_utf8_lossy(&first_string(&body))
                        ))
                        .unwrap();
                    status(&mut s, id, 0, "")
                }
                _ => status(&mut s, id, 0, ""),
            }
        }
    });
    let mut w = f.vfs.create(Path::new("/d/a"), opts()).unwrap();
    w.write_all("조금".as_bytes()).unwrap();
    let e = w.commit().unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::PermissionDenied, "{e}");
    drop(f);
    let log: Vec<String> = log_rx.try_iter().collect();
    assert!(
        !log.contains(&"EXTENDED".to_owned()),
        "rename 하면 안 된다: {log:?}"
    );
    assert!(log.contains(&"REMOVE /d/.a.sel-part".to_owned()), "{log:?}");
}

/// 서버가 받은 요청 종류와 (필요하면) 첫 문자열을 기록하며 모두 성공으로 응답한다.
fn recording_server(
    exts: &'static [&'static str],
    dst_exists: bool,
    log: Arc<Mutex<Vec<String>>>,
) -> impl FnOnce(UnixStream) + Send {
    move |mut s| {
        handshake(&mut s, exts);
        while let Some((t, id, body)) = req(&mut s) {
            let name = |t: u8| match t {
                ty::OPEN => "OPEN",
                ty::WRITE => "WRITE",
                ty::CLOSE => "CLOSE",
                ty::SETSTAT => "SETSTAT",
                ty::LSTAT => "LSTAT",
                ty::REMOVE => "REMOVE",
                ty::RENAME => "RENAME",
                ty::EXTENDED => "EXTENDED",
                ty::MKDIR => "MKDIR",
                ty::RMDIR => "RMDIR",
                _ => "?",
            };
            let arg = String::from_utf8_lossy(&first_string(&body)).into_owned();
            log.lock().unwrap().push(format!("{} {arg}", name(t)));
            match t {
                ty::OPEN => handle(&mut s, id, b"H"),
                ty::LSTAT if dst_exists => attrs(&mut s, id, 0o100644, 3),
                ty::LSTAT => status(&mut s, id, 2, ""),
                _ => status(&mut s, id, 0, ""),
            }
        }
    }
}

#[test]
fn commit_uses_posix_rename_when_advertised_and_remove_then_rename_otherwise() {
    // 확장이 광고되면 한 번의 원자적 교체
    let log = Arc::new(Mutex::new(vec![]));
    let f = start(
        cfg(10, 4),
        recording_server(&["posix-rename@openssh.com"], true, log.clone()),
    );
    let mut w = f.vfs.create(Path::new("/d/a.txt"), opts()).unwrap();
    w.write_all(b"data").unwrap();
    w.commit().unwrap();
    drop(f);
    let l = log.lock().unwrap().clone();
    let kinds: Vec<&str> = l.iter().map(|x| x.split(' ').next().unwrap()).collect();
    assert_eq!(
        kinds,
        ["OPEN", "WRITE", "CLOSE", "SETSTAT", "EXTENDED"],
        "{l:?}"
    );
    assert_eq!(l[0], "OPEN /d/.a.txt.sel-part");
    assert_eq!(l[3], "SETSTAT /d/.a.txt.sel-part");
    assert_eq!(l[4], "EXTENDED posix-rename@openssh.com");
    // 광고가 없고 대상이 있으면 REMOVE 후 RENAME
    let log = Arc::new(Mutex::new(vec![]));
    let f = start(cfg(10, 4), recording_server(&[], true, log.clone()));
    let mut w = f.vfs.create(Path::new("/d/a.txt"), opts()).unwrap();
    w.write_all(b"data").unwrap();
    w.commit().unwrap();
    drop(f);
    let l = log.lock().unwrap().clone();
    let kinds: Vec<&str> = l.iter().map(|x| x.split(' ').next().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "OPEN", "WRITE", "CLOSE", "SETSTAT", "LSTAT", "REMOVE", "RENAME"
        ],
        "{l:?}"
    );
    assert_eq!(l[5], "REMOVE /d/a.txt");
    // 대상이 없으면 RENAME 만
    let log = Arc::new(Mutex::new(vec![]));
    let f = start(cfg(10, 4), recording_server(&[], false, log.clone()));
    let mut w = f.vfs.create(Path::new("/d/b.txt"), opts()).unwrap();
    w.write_all(b"data").unwrap();
    w.commit().unwrap();
    drop(f);
    let l = log.lock().unwrap().clone();
    let kinds: Vec<&str> = l.iter().map(|x| x.split(' ').next().unwrap()).collect();
    assert_eq!(
        kinds,
        ["OPEN", "WRITE", "CLOSE", "SETSTAT", "LSTAT", "RENAME"],
        "{l:?}"
    );
}

#[test]
fn dropping_an_uncommitted_writer_closes_and_removes_the_part_file() {
    let log = Arc::new(Mutex::new(vec![]));
    let f = start(cfg(10, 4), recording_server(&[], false, log.clone()));
    let mut w = f.vfs.create(Path::new("/d/c.txt"), opts()).unwrap();
    w.write_all(b"data").unwrap();
    drop(w);
    // 서버가 요청을 처리할 때까지 잠시 기다린다.
    let until = Instant::now() + Duration::from_secs(3);
    while log.lock().unwrap().len() < 4 && Instant::now() < until {
        thread::sleep(Duration::from_millis(10))
    }
    drop(f);
    let l = log.lock().unwrap().clone();
    assert_eq!(
        l.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "OPEN /d/.c.txt.sel-part",
            "WRITE H",
            "CLOSE H",
            "REMOVE /d/.c.txt.sel-part"
        ]
    );
}

#[test]
fn mkdir_remove_rename_and_setmode_send_the_expected_requests() {
    let log = Arc::new(Mutex::new(vec![]));
    let f = start(
        cfg(10, 4),
        recording_server(&["posix-rename@openssh.com"], true, log.clone()),
    );
    f.vfs.mkdir(Path::new("/d/새"), 0o777).unwrap();
    f.vfs.remove_file(Path::new("/d/f")).unwrap();
    f.vfs.remove_dir(Path::new("/d/새")).unwrap();
    f.vfs.rename(Path::new("/d/a"), Path::new("/d/b")).unwrap();
    f.vfs.set_mode(Path::new("/d/새"), 0o40755).unwrap();
    assert!(f.vfs.caps().write && f.vfs.caps().remove && f.vfs.caps().rename && f.vfs.caps().mkdir);
    assert!(!f.vfs.caps().exec);
    drop(f);
    let l = log.lock().unwrap().clone();
    assert_eq!(l[0], "MKDIR /d/새");
    assert_eq!(l[1], "REMOVE /d/f");
    assert_eq!(l[2], "RMDIR /d/새");
    assert_eq!(l[3], "EXTENDED posix-rename@openssh.com");
    assert_eq!(l[4], "SETSTAT /d/새");
}

#[test]
fn three_consecutive_timeouts_mark_the_connection_lost() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let f = start(cfg(1, 4), |mut s| {
        handshake(&mut s, &[]);
        // 아무 요청에도 응답하지 않는다.
        while req(&mut s).is_some() {}
    });
    let (tx, rx) = mpsc::channel();
    f.vfs.session().watch(move |why| {
        let _ = tx.send(why.to_owned());
    });
    let started = Instant::now();
    for i in 0..3 {
        let e = f.vfs.stat(Path::new("/x")).unwrap_err();
        if i < 2 {
            assert!(!is_conn_lost(&e), "{i}: {e}");
            assert!(!f.vfs.is_lost());
        } else {
            assert!(is_conn_lost(&e), "{e}");
        }
    }
    assert!(f.vfs.is_lost());
    assert!(started.elapsed() < Duration::from_secs(6));
    let why = rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(why.contains("연속 시간 초과"), "{why}");
    // 한 번 끊긴 뒤의 요청은 즉시 끊김 오류
    let t = Instant::now();
    assert!(is_conn_lost(&f.vfs.stat(Path::new("/x")).unwrap_err()));
    assert!(t.elapsed() < Duration::from_millis(100));
}

#[test]
fn a_successful_reply_resets_the_timeout_streak() {
    let f = start(cfg(1, 4), |mut s| {
        handshake(&mut s, &[]);
        let mut n = 0;
        while let Some((_, id, _)) = req(&mut s) {
            n += 1;
            // 1,2번째 무응답 → 3번째 응답 → 4,5번째 무응답 → 6번째 응답
            if n % 3 == 0 {
                attrs(&mut s, id, 0o100644, 1)
            }
        }
    });
    for round in 0..2 {
        assert!(f.vfs.stat(Path::new("/x")).is_err(), "{round}");
        assert!(f.vfs.stat(Path::new("/x")).is_err(), "{round}");
        assert!(f.vfs.stat(Path::new("/x")).is_ok(), "{round}");
        assert!(!f.vfs.is_lost());
    }
}

#[test]
fn watch_fires_once_on_loss_and_never_on_user_close() {
    let f = start(cfg(5, 4), |mut s| {
        handshake(&mut s, &[]);
        while req(&mut s).is_some() {}
    });
    let (tx, rx) = mpsc::channel();
    f.vfs.session().watch({
        let tx = tx.clone();
        move |why| {
            let _ = tx.send(why.to_owned());
        }
    });
    // 두 번째 등록은 무시된다
    f.vfs.session().watch(move |why| {
        let _ = tx.send(format!("두번째 {why}"));
    });
    let _ = f.sock.shutdown(Shutdown::Both);
    let first = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(!first.starts_with("두번째"), "{first}");
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    // 사용자가 닫으면 알리지 않는다
    let g = start(cfg(5, 4), |mut s| {
        handshake(&mut s, &[]);
        while req(&mut s).is_some() {}
    });
    let (tx, rx) = mpsc::channel();
    g.vfs.session().watch(move |why| {
        let _ = tx.send(why.to_owned());
    });
    g.vfs.close();
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn cancelling_a_blocked_read_or_write_takes_effect_within_100ms() {
    // 서버가 READ/WRITE 에 응답하지 않는다(OPEN/FSTAT 만 응답).
    let f = start(cfg(30, 2), |mut s| {
        handshake(&mut s, &[]);
        while let Some((t, id, _)) = req(&mut s) {
            match t {
                ty::OPEN => handle(&mut s, id, b"H"),
                ty::FSTAT => attrs(&mut s, id, 0o100644, 1 << 30),
                _ => (),
            }
        }
    });
    for write in [false, true] {
        let cancel = Cancel::new();
        let (done_tx, done_rx) = mpsc::channel();
        let vfs = f.vfs.clone();
        let c = cancel.clone();
        thread::spawn(move || {
            // 작업 스레드가 시작할 때 토큰을 지정한다(ops 엔진과 같은 방식).
            vfs::set_current_cancel(c);
            let r = if write {
                let mut w = vfs
                    .create(Path::new("/d/w"), CreateOpts::default())
                    .unwrap();
                // 창(2)이 차면 응답을 기다리며 막힌다.
                let chunk = vec![1u8; 4096];
                let mut out = Ok(());
                for _ in 0..10 {
                    if let Err(e) = w.write_all(&chunk) {
                        out = Err(e);
                        break;
                    }
                }
                out.map(|_| 0)
            } else {
                let mut r = vfs.open_read(Path::new("/d/r")).unwrap();
                r.read(&mut [0u8; 16])
            };
            let _ = done_tx.send((Instant::now(), r));
        });
        thread::sleep(Duration::from_millis(300));
        assert!(done_rx.try_recv().is_err(), "아직 막혀 있어야 한다");
        let at = Instant::now();
        cancel.cancel();
        let (end, r) = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("취소 후 반환");
        let took = end.saturating_duration_since(at);
        eprintln!(
            "{} 취소 반영: {took:?}",
            if write { "쓰기" } else { "읽기" }
        );
        assert!(r.is_err());
        assert!(took < Duration::from_millis(100), "{took:?}");
        if !write {
            assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Interrupted);
        }
    }
}
