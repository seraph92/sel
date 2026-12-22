//! 가짜 SFTP 서버(소켓 쌍)로 악의적·비정상 응답을 시험한다. sshd가 필요 없다.
use sel::{
    config::RemoteConfig,
    sftp::{
        RemoteVfs, Target,
        session::{Session, is_conn_lost},
        wire::{self, Packet, ty},
    },
    vfs::{Cancel, Vfs},
};
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::Arc,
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
fn cfg() -> RemoteConfig {
    RemoteConfig {
        request_timeout_secs: 10,
        ..Default::default()
    }
}
fn start(cfg: RemoteConfig, script: impl FnOnce(UnixStream) + Send + 'static) -> io::Result<Fake> {
    let (client, server) = UnixStream::pair()?;
    let h = thread::spawn(move || script(server));
    let sock = client.try_clone()?;
    let session = Session::start(
        Box::new(client.try_clone()?),
        Box::new(client),
        None,
        Default::default(),
        cfg,
        &Cancel::new(),
        Duration::from_secs(5),
    );
    let session = match session {
        Ok(s) => s,
        Err(e) => {
            let _ = sock.shutdown(Shutdown::Both);
            let _ = h.join();
            return Err(e);
        }
    };
    session.set_home("/".into());
    Ok(Fake {
        vfs: Arc::new(RemoteVfs::new(
            1,
            Target::parse("fake").unwrap(),
            "fake".into(),
            session,
        )),
        sock,
        server: Some(h),
    })
}
fn start_ok(script: impl FnOnce(UnixStream) + Send + 'static) -> Fake {
    start(cfg(), script).unwrap()
}

// ---- 서버 쪽 도우미 ----
fn handshake(s: &mut UnixStream) {
    let (t, _) = wire::read_packet(s).unwrap();
    assert_eq!(t, ty::INIT);
    let mut p = Packet::new(ty::VERSION);
    p.u32(3);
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
fn status(s: &mut UnixStream, id: u32, code: u32) {
    let mut p = Packet::new(ty::STATUS);
    p.u32(id).u32(code).string(b"").string(b"");
    send(s, p)
}
fn handle(s: &mut UnixStream, id: u32, h: &[u8]) {
    let mut p = Packet::new(ty::HANDLE);
    p.u32(id).string(h);
    send(s, p)
}
fn data(s: &mut UnixStream, id: u32, d: &[u8]) {
    let mut p = Packet::new(ty::DATA);
    p.u32(id).string(d);
    send(s, p)
}
fn attrs_bytes(p: &mut Packet, perm: u32, size: u64) {
    p.u32(wire::ATTR_SIZE | wire::ATTR_PERMISSIONS)
        .u64(size)
        .u32(perm);
}
fn attrs(s: &mut UnixStream, id: u32, perm: u32, size: u64) {
    let mut p = Packet::new(ty::ATTRS);
    p.u32(id);
    attrs_bytes(&mut p, perm, size);
    send(s, p)
}
fn names(s: &mut UnixStream, id: u32, list: &[(&[u8], u32)]) {
    let mut p = Packet::new(ty::NAME);
    p.u32(id).u32(list.len() as u32);
    for (n, perm) in list {
        p.string(n).string(b"long");
        attrs_bytes(&mut p, *perm, 5);
    }
    send(s, p)
}
fn path_of(body: &[u8]) -> Vec<u8> {
    let n = u32::from_be_bytes(body[..4].try_into().unwrap()) as usize;
    body[4..4 + n].to_vec()
}
fn list(f: &Fake) -> io::Result<sel::vfs::ListOut> {
    f.vfs.list(Path::new("/d"), &Cancel::new())
}
/// OPENDIR 하나를 받고 이후 READDIR마다 `on_readdir`로 응답한다.
fn dir_server(
    mut on_readdir: impl FnMut(&mut UnixStream, u32, usize) -> bool + Send + 'static,
) -> impl FnOnce(UnixStream) + Send {
    move |mut s| {
        handshake(&mut s);
        let mut n = 0;
        while let Some((t, id, _)) = req(&mut s) {
            match t {
                ty::OPENDIR => handle(&mut s, id, b"H"),
                ty::READDIR => {
                    n += 1;
                    if !on_readdir(&mut s, id, n) {
                        return;
                    }
                }
                ty::CLOSE => status(&mut s, id, 0),
                _ => status(&mut s, id, wire::status::OP_UNSUPPORTED),
            }
        }
    }
}

#[test]
fn hostile_names_are_ignored() {
    let long = vec![b'x'; 2000];
    let f = start_ok(dir_server(move |s, id, n| {
        if n == 1 {
            names(
                s,
                id,
                &[
                    (b"../x", 0o100644),
                    (b"a/b", 0o100644),
                    (b"ok", 0o100644),
                    (b".", 0o040755),
                    (b"..", 0o040755),
                    (b"", 0o100644),
                    (b"a\0b", 0o100644),
                    (&long, 0o100644),
                    (b"/abs", 0o100644),
                    (b"fine \xed\x95\x9c\xea\xb8\x80", 0o100644),
                ],
            )
        } else {
            status(s, id, wire::status::EOF)
        }
        true
    }));
    let out = list(&f).unwrap();
    let mut got: Vec<_> = out
        .entries
        .iter()
        .map(|e| e.name.to_string_lossy().into_owned())
        .collect();
    got.sort();
    assert_eq!(got, ["fine 한글", "ok"]);
}

#[test]
fn endless_valid_names_stop_at_max_entries() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut c = cfg();
    c.max_entries = 1000;
    let f = start(
        c,
        dir_server(|s, id, n| {
            let owned: Vec<String> = (0..100).map(|i| format!("f{n}_{i}")).collect();
            let list: Vec<(&[u8], u32)> = owned.iter().map(|o| (o.as_bytes(), 0o100644)).collect();
            names(s, id, &list);
            n < 100_000
        }),
    )
    .unwrap();
    let started = Instant::now();
    let out = list(&f).unwrap();
    assert_eq!(out.entries.len(), 1000);
    assert_eq!(out.note.as_deref(), Some("항목이 많아 일부만 표시"));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn endless_ignored_names_terminate() {
    let mut c = cfg();
    c.max_entries = 100;
    let f = start(
        c,
        dir_server(|s, id, n| {
            let list: Vec<(&[u8], u32)> = (0..1000).map(|_| (&b"a/b"[..], 0o100644)).collect();
            names(s, id, &list);
            n < 100_000
        }),
    )
    .unwrap();
    let out = list(&f).unwrap();
    assert!(out.entries.is_empty());
    assert!(out.note.is_some());
}

#[test]
fn endless_empty_name_replies_are_an_error() {
    let f = start_ok(dir_server(|s, id, _| {
        names(s, id, &[]);
        true
    }));
    assert!(list(&f).is_err());
}

#[test]
fn huge_declared_lengths_do_not_allocate_or_panic() {
    for bogus in [u32::MAX, 4 * 1024 * 1024 + 1, 0] {
        let f = start_ok(move |mut s| {
            handshake(&mut s);
            let _ = req(&mut s);
            let mut raw = bogus.to_be_bytes().to_vec();
            raw.extend([ty::DATA, 0, 0, 0, 1]);
            let _ = s.write_all(&raw);
            // 연결은 열어 둔 채 기다린다.
            while req(&mut s).is_some() {}
        });
        let e = list(&f).err().expect("오류여야 한다");
        assert!(is_conn_lost(&e), "{bogus}: {e}");
        assert!(f.vfs.is_lost());
    }
}

#[test]
fn bogus_name_count_and_truncated_attrs_are_errors() {
    // NAME 개수 위조
    let f = start_ok(dir_server(|s, id, _| {
        let mut p = Packet::new(ty::NAME);
        p.u32(id).u32(u32::MAX);
        send(s, p);
        true
    }));
    assert!(list(&f).is_err());
    // 속성이 잘린 NAME
    let f = start_ok(dir_server(|s, id, _| {
        let mut p = Packet::new(ty::NAME);
        p.u32(id).u32(1).string(b"x").string(b"l");
        p.u32(wire::ATTR_SIZE | wire::ATTR_PERMISSIONS).u32(1);
        send(s, p);
        true
    }));
    assert!(list(&f).is_err());
}

#[test]
fn unknown_packet_types_and_stray_ids_are_ignored() {
    let f = start_ok(dir_server(|s, id, n| {
        // 모르는 타입과 등록되지 않은 ID의 응답이 섞여도 무시한다.
        let mut junk = Packet::new(250);
        junk.u32(id).u32(1);
        send(s, junk);
        status(s, 424242, 0);
        let mut ext = Packet::new(201);
        ext.u32(id).string(b"x");
        send(s, ext);
        if n == 1 {
            names(s, id, &[(b"ok", 0o100644)])
        } else {
            status(s, id, wire::status::EOF)
        }
        true
    }));
    assert_eq!(list(&f).unwrap().entries.len(), 1);
}

#[test]
fn bad_handshakes_are_rejected() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    // VERSION 대신 STATUS
    let e = start(cfg(), |mut s| {
        let _ = wire::read_packet(&mut s);
        status(&mut s, 0, 0);
        thread::sleep(Duration::from_millis(200));
    });
    assert!(e.is_err());
    // 버전 4
    let e = start(cfg(), |mut s| {
        let _ = wire::read_packet(&mut s);
        let mut p = Packet::new(ty::VERSION);
        p.u32(4);
        send(&mut s, p);
        thread::sleep(Duration::from_millis(200));
    });
    assert!(e.err().unwrap().to_string().contains("버전"));
    // 서버가 바로 닫음
    assert!(start(cfg(), |_s| ()).is_err());
    // 쓰레기 바이트
    let e = start(cfg(), |mut s| {
        let _ = wire::read_packet(&mut s);
        let _ = s.write_all(b"Welcome to my server!\r\n");
        thread::sleep(Duration::from_millis(200));
    });
    assert!(e.is_err());
}

fn content(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 % 251) as u8).collect()
}
/// 파일 하나를 서빙한다. `chunk`는 응답 한 번에 보낼 최대 바이트, `report_size`가 거짓이면 FSTAT이 실패한다.
fn file_server(
    data_: Vec<u8>,
    report_size: u64,
    short: impl Fn(u64) -> usize + Send + 'static,
    use_fstat: bool,
) -> impl FnOnce(UnixStream) + Send {
    move |mut s| {
        handshake(&mut s);
        while let Some((t, id, body)) = req(&mut s) {
            match t {
                ty::OPEN => handle(&mut s, id, b"F"),
                8 if use_fstat => attrs(&mut s, id, 0o100644, report_size),
                8 => status(&mut s, id, wire::status::FAILURE),
                ty::READ => {
                    let h = u32::from_be_bytes(body[..4].try_into().unwrap()) as usize;
                    let off = u64::from_be_bytes(body[4 + h..12 + h].try_into().unwrap());
                    let len = u32::from_be_bytes(body[12 + h..16 + h].try_into().unwrap()) as usize;
                    if off as usize >= data_.len() {
                        status(&mut s, id, wire::status::EOF)
                    } else {
                        let n = len.min(short(off)).min(data_.len() - off as usize);
                        data(&mut s, id, &data_[off as usize..off as usize + n])
                    }
                }
                ty::CLOSE => status(&mut s, id, 0),
                _ => status(&mut s, id, wire::status::OP_UNSUPPORTED),
            }
        }
    }
}
fn read_all(f: &Fake) -> io::Result<Vec<u8>> {
    let mut v = vec![];
    f.vfs.open_read(Path::new("/f"))?.read_to_end(&mut v)?;
    Ok(v)
}

#[test]
fn short_data_replies_are_requested_again_in_order() {
    let want = content(300_000);
    for use_fstat in [true, false] {
        let f = start_ok(file_server(
            want.clone(),
            want.len() as u64,
            |off| 1 + (off as usize % 777) + 500,
            use_fstat,
        ));
        assert_eq!(read_all(&f).unwrap(), want, "fstat={use_fstat}");
    }
}

#[test]
fn file_smaller_than_reported_size_ends_at_eof() {
    let want = content(100);
    let f = start_ok(file_server(want.clone(), 1 << 20, |_| usize::MAX, true));
    assert_eq!(read_all(&f).unwrap(), want);
    let f = start_ok(file_server(vec![], 0, |_| usize::MAX, true));
    assert!(read_all(&f).unwrap().is_empty());
}

#[test]
fn over_long_and_empty_data_are_errors() {
    let f = start_ok(|mut s| {
        handshake(&mut s);
        while let Some((t, id, _)) = req(&mut s) {
            match t {
                ty::OPEN => handle(&mut s, id, b"F"),
                8 => status(&mut s, id, wire::status::FAILURE),
                ty::READ => data(&mut s, id, &vec![1; 1 << 20]),
                _ => status(&mut s, id, 0),
            }
        }
    });
    assert!(read_all(&f).is_err());
    let f = start_ok(|mut s| {
        handshake(&mut s);
        while let Some((t, id, _)) = req(&mut s) {
            match t {
                ty::OPEN => handle(&mut s, id, b"F"),
                8 => status(&mut s, id, wire::status::FAILURE),
                ty::READ => data(&mut s, id, b""),
                _ => status(&mut s, id, 0),
            }
        }
    });
    assert!(read_all(&f).is_err());
}

#[test]
fn connection_dropped_mid_read_is_an_error_not_eof() {
    let f = start_ok(|mut s| {
        handshake(&mut s);
        let mut reads = 0;
        while let Some((t, id, _)) = req(&mut s) {
            match t {
                ty::OPEN => handle(&mut s, id, b"F"),
                8 => status(&mut s, id, wire::status::FAILURE),
                ty::READ => {
                    reads += 1;
                    if reads > 3 {
                        return; // 소켓을 닫는다
                    }
                    data(&mut s, id, &vec![5; 32768])
                }
                _ => status(&mut s, id, 0),
            }
        }
    });
    let started = Instant::now();
    let e = read_all(&f).expect_err("끊김은 오류여야 한다(EOF로 오인 금지)");
    assert!(is_conn_lost(&e), "{e}");
    assert!(started.elapsed() < Duration::from_secs(3));
    // 이후 호출도 즉시 연결 끊김 오류
    assert!(is_conn_lost(&f.vfs.stat(Path::new("/x")).unwrap_err()));
}

#[test]
fn out_of_order_replies_are_matched_by_request_id() {
    let want = content(8 * 4096);
    let mut c = cfg();
    c.read_chunk_kib = 4;
    c.inflight = 8;
    let data_ = want.clone();
    let f = start(c, move |mut s| {
        handshake(&mut s);
        loop {
            let Some((t, id, body)) = req(&mut s) else {
                return;
            };
            match t {
                ty::OPEN => handle(&mut s, id, b"F"),
                8 => attrs(&mut s, id, 0o100644, data_.len() as u64),
                ty::READ => {
                    // 8개를 모은 뒤 거꾸로 답한다.
                    let mut batch = vec![(id, body)];
                    while batch.len() < 8 {
                        let (t, id, body) = req(&mut s).unwrap();
                        assert_eq!(t, ty::READ);
                        batch.push((id, body));
                    }
                    for (id, body) in batch.into_iter().rev() {
                        let off = u64::from_be_bytes(body[5..13].try_into().unwrap()) as usize;
                        data(&mut s, id, &data_[off..off + 4096]);
                    }
                }
                _ => status(&mut s, id, 0),
            }
        }
    })
    .unwrap();
    assert_eq!(read_all(&f).unwrap(), want);
}

#[test]
fn symlink_entries_are_resolved_in_a_batch() {
    let f = start_ok(|mut s| {
        handshake(&mut s);
        let mut sent = false;
        while let Some((t, id, body)) = req(&mut s) {
            match t {
                ty::OPENDIR => handle(&mut s, id, b"H"),
                ty::READDIR if !sent => {
                    sent = true;
                    names(
                        &mut s,
                        id,
                        &[
                            (b"to_dir", 0o120777),
                            (b"to_file", 0o120777),
                            (b"dead", 0o120777),
                            (b"plain", 0o100644),
                        ],
                    )
                }
                ty::READDIR => status(&mut s, id, wire::status::EOF),
                ty::READLINK => {
                    let p = path_of(&body);
                    let target: &[u8] = match p.as_slice() {
                        b"/d/to_dir" => b"somedir",
                        b"/d/to_file" => b"file.txt",
                        _ => b"missing",
                    };
                    names(&mut s, id, &[(target, 0)])
                }
                ty::STAT => match path_of(&body).as_slice() {
                    b"/d/to_dir" => attrs(&mut s, id, 0o040755, 0),
                    b"/d/to_file" => attrs(&mut s, id, 0o100644, 3),
                    _ => status(&mut s, id, wire::status::NO_SUCH_FILE),
                },
                _ => status(&mut s, id, 0),
            }
        }
    });
    let out = list(&f).unwrap();
    let get = |n: &str| out.entries.iter().find(|e| e.name == n).unwrap();
    use sel::fs::entry::EntryKind::Symlink;
    assert!(matches!(
        get("to_dir").kind,
        Symlink {
            target_is_dir: true,
            broken: false
        }
    ));
    assert!(matches!(
        get("to_file").kind,
        Symlink {
            target_is_dir: false,
            broken: false
        }
    ));
    assert!(matches!(get("dead").kind, Symlink { broken: true, .. }));
    assert_eq!(get("to_dir").target.as_deref(), Some("somedir"));
    assert_eq!(get("dead").target.as_deref(), Some("missing"));
}

#[test]
fn control_characters_in_names_are_sanitized_for_display() {
    let f = start_ok(dir_server(|s, id, n| {
        if n == 1 {
            names(s, id, &[(b"a\x1b[31mred\x07\nb", 0o100644)])
        } else {
            status(s, id, wire::status::EOF)
        }
        true
    }));
    let out = list(&f).unwrap();
    let e = &out.entries[0];
    assert!(!e.display.chars().any(char::is_control), "{:?}", e.display);
    // 원본 바이트 이름은 보존된다(경로 구분자만 없으면 된다).
    assert!(e.name.as_encoded_bytes().contains(&0x1b));
}

#[test]
fn cancel_interrupts_a_silent_server_within_100ms_ticks() {
    let f = start_ok(|mut s| {
        handshake(&mut s);
        while req(&mut s).is_some() {} // 응답하지 않는다
    });
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let t = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        c2.cancel();
        Instant::now()
    });
    let e = f.vfs.list(Path::new("/d"), &cancel).err().unwrap();
    let returned = Instant::now();
    let at = t.join().unwrap();
    assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    assert!(
        returned.saturating_duration_since(at) < Duration::from_millis(250),
        "{:?}",
        returned.saturating_duration_since(at)
    );
}

#[test]
fn request_timeout_is_reported() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let mut c = cfg();
    c.request_timeout_secs = 1;
    let f = start(c, |mut s| {
        handshake(&mut s);
        while req(&mut s).is_some() {}
    })
    .unwrap();
    let started = Instant::now();
    let e = f.vfs.stat(Path::new("/x")).unwrap_err();
    assert!(sel::error::describe(&e).contains("시간 초과"), "{e}");
    let t = started.elapsed();
    assert!(
        t >= Duration::from_millis(900) && t < Duration::from_secs(3),
        "{t:?}"
    );
}

#[test]
fn status_codes_become_io_errors() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let f = start_ok(|mut s| {
        handshake(&mut s);
        while let Some((_, id, body)) = req(&mut s) {
            match path_of(&body).as_slice() {
                b"/nf" => status(&mut s, id, wire::status::NO_SUCH_FILE),
                b"/perm" => status(&mut s, id, wire::status::PERMISSION_DENIED),
                b"/fail" => status(&mut s, id, wire::status::FAILURE),
                _ => status(&mut s, id, wire::status::BAD_MESSAGE),
            }
        }
    });
    let kind = |p: &str| f.vfs.stat(Path::new(p)).unwrap_err();
    assert_eq!(kind("/nf").kind(), io::ErrorKind::NotFound);
    assert_eq!(kind("/perm").kind(), io::ErrorKind::PermissionDenied);
    assert!(sel::error::describe(&kind("/fail")).contains("실패"));
    assert!(sel::error::describe(&kind("/other")).contains("이해하지 못"));
}
