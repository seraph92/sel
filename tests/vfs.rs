//! VFS 일반 경로 시험. 압축·원격 구현 없이 인메모리 `MemVfs`로 검증한다.
mod common;
use common::memvfs::MemVfs;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers as M};
use ratatui::{Terminal, backend::TestBackend};
use sel::{
    action::Action,
    app::*,
    event::AppEvent,
    fs::{entry::*, listing},
    input::profile,
    ops::{self, JobEvent, JobKind, JobReply, JobSpec, JobVfs},
    text::display_width,
    ui,
    vfs::{self, *},
};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, mpsc},
    time::Duration,
};
use tempfile::tempdir;

fn state(keys: &str, a: &Path, b: &Path) -> AppState {
    let mut s = AppState::new(
        [a.into(), b.into()],
        profile::load(Some(keys.into())).unwrap(),
    );
    update(&mut s, AppEvent::Input(Event::Resize(100, 30)));
    s
}
fn press(s: &mut AppState, k: KeyCode, m: M) -> Vec<Effect> {
    update(s, AppEvent::Input(Event::Key(KeyEvent::new(k, m))))
}
fn key(s: &mut AppState, k: KeyCode) -> Vec<Effect> {
    press(s, k, M::NONE)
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
/// `LoadDir` 효과를 실행기(main.rs)와 같은 방식으로 처리하고 결과를 상태에 반영한다.
fn run_load(s: &mut AppState, effect: Effect) {
    let Effect::LoadDir { panel, path, r#gen } = effect else {
        panic!("LoadDir가 아닙니다")
    };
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
        update(s, event);
    }
}
fn load(s: &mut AppState, panel: usize, loc: Location) {
    let e = s.panels[panel].load_at(panel, loc);
    run_load(s, e)
}
fn local(path: &Path) -> Location {
    Location {
        vfs: VfsRef::local(),
        path: path.into(),
    }
}
fn names(s: &AppState, panel: usize) -> Vec<String> {
    s.panels[panel]
        .visible()
        .map(|e| e.display.clone())
        .collect()
}
/// 작업 효과를 실행하고 완료까지의 모든 이벤트를 `update`에 넘긴다. 반환값은 그때 나온 효과다.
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
        let event = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let AppEvent::Job(e) = &event else { continue };
        let finished = matches!(e, JobEvent::Done { .. } | JobEvent::Cancelled { .. });
        if let Some(reply) = answer(e) {
            if matches!(reply, JobReply::Cancel) {
                job.cancel()
            } else {
                job.replies.send(reply).unwrap()
            }
        }
        out.extend(update(s, event));
        if finished {
            // 목록 새로고침 요청은 실행기처럼 바로 처리한다.
            let (loads, rest): (Vec<_>, Vec<_>) = out
                .into_iter()
                .partition(|e| matches!(e, Effect::LoadDir { .. }));
            for e in loads {
                run_load(s, e)
            }
            return rest;
        }
    }
}
fn no_questions(e: &JobEvent) -> Option<JobReply> {
    match e {
        JobEvent::AskConflict { .. } | JobEvent::AskError { .. } => panic!("{e:?}"),
        _ => None,
    }
}
fn refresh(s: &mut AppState, panel: usize) {
    let path = s.panels[panel].cwd.clone();
    let e = s.panels[panel].load(panel, path);
    run_load(s, e)
}
fn single(mut effects: Vec<Effect>) -> Effect {
    assert_eq!(effects.len(), 1);
    effects.pop().unwrap()
}

// ───────── 정렬 · `..` · 디렉터리 우선 ─────────

#[test]
fn listing_sort_dotdot_and_directories_first() {
    let l = tempdir().unwrap();
    let r = tempdir().unwrap();
    let mut s = state("classic", l.path(), r.path());
    let m = MemVfs::new(VfsKind::Remote, 11, "서버");
    for (name, size) in [("b.txt", 3), ("A.txt", 1), ("c", 2)] {
        m.add_file(&format!("/d/{name}"), &vec![b'x'; size]);
    }
    m.add_dir("/d/dir2");
    m.add_dir("/d/Dir1");
    load(&mut s, 0, m.location("/d"));
    assert_eq!(names(&s, 0), ["..", "Dir1", "dir2", "A.txt", "b.txt", "c"]);
    let dotdot = s.panels[0].entry(0);
    assert!(matches!(dotdot.kind, EntryKind::Dir));
    assert_eq!(
        (dotdot.mode, dotdot.uid, dotdot.gid),
        (0, Entry::UNKNOWN_ID, Entry::UNKNOWN_ID)
    );
    // 크기 정렬(작은 것부터)과 역순. 디렉터리는 항상 먼저 온다.
    s.panels[0].sort.key = SortKey::Size;
    let e = s.panels[0].load(0, "/d".into());
    run_load(&mut s, e);
    assert_eq!(names(&s, 0), ["..", "Dir1", "dir2", "A.txt", "c", "b.txt"]);
    s.panels[0].sort.reverse = true;
    let e = s.panels[0].load(0, "/d".into());
    run_load(&mut s, e);
    assert_eq!(names(&s, 0), ["..", "dir2", "Dir1", "b.txt", "c", "A.txt"]);
}

#[test]
fn list_note_reaches_status_line() {
    let l = tempdir().unwrap();
    let mut s = state("classic", l.path(), l.path());
    let m = MemVfs::new(VfsKind::Archive, 12, "a.zip");
    m.add_file("/x", b"1");
    m.set_note("항목이 많아 일부만 표시");
    load(&mut s, 0, m.location("/"));
    assert_eq!(status(&s), "항목이 많아 일부만 표시");
    // 오래된 세대의 안내는 무시한다.
    let g = s.panels[0].load_gen;
    s.status = None;
    update(
        &mut s,
        AppEvent::ListNote {
            panel: 0,
            r#gen: g - 1,
            note: "오래됨".into(),
        },
    );
    assert!(s.status.is_none());
}

#[test]
fn load_failure_is_reported() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let l = tempdir().unwrap();
    let mut s = state("classic", l.path(), l.path());
    let m = MemVfs::new(VfsKind::Remote, 13, "서버");
    load(&mut s, 0, m.location("/없는곳"));
    assert!(status(&s).contains("디렉터리 읽기 실패"));
    // 실패하면 위치는 그대로다.
    assert!(s.panels[0].vfs.is_local());
    assert_eq!(s.panels[0].cwd, l.path());
}

// ───────── 허용 조합 표 ─────────

#[derive(Clone, Copy, Debug)]
enum K {
    L,
    A,
    R,
}
struct Setup {
    s: AppState,
    _dirs: [tempfile::TempDir; 2],
    mems: [Option<MemVfs>; 2],
    paths: [PathBuf; 2],
}
fn panel_location(k: K, i: usize, dirs: &[tempfile::TempDir; 2]) -> (Location, Option<MemVfs>) {
    match k {
        K::L => (local(dirs[i].path()), None),
        K::A => {
            let m = MemVfs::new(VfsKind::Archive, 100 + i as u64, "압축.zip");
            (m.location("/s"), Some(m))
        }
        K::R => {
            let m = MemVfs::new(VfsKind::Remote, 200 + i as u64, "서버");
            (m.location("/s"), Some(m))
        }
    }
}
fn setup(src: K, dst: K) -> Setup {
    let dirs = [tempdir().unwrap(), tempdir().unwrap()];
    let mut s = state("classic", dirs[0].path(), dirs[1].path());
    let mut mems = [None, None];
    let mut paths = [PathBuf::new(), PathBuf::new()];
    for (i, k) in [src, dst].into_iter().enumerate() {
        let (mut loc, mem) = panel_location(k, i, &dirs);
        if let Some(m) = &mem {
            // 원본 패널에는 파일, 대상 패널에는 빈 폴더를 둔다.
            if i == 0 {
                m.add_file("/s/a.txt", "내용".as_bytes());
            } else {
                loc = m.location("/d");
                m.add_dir("/d");
            }
        } else if i == 0 {
            fs::write(dirs[0].path().join("a.txt"), "내용").unwrap();
        }
        paths[i] = loc.path.clone();
        load(&mut s, i, loc);
        mems[i] = mem;
    }
    s.panels[0].cursor = 1;
    Setup {
        s,
        _dirs: dirs,
        mems,
        paths,
    }
}
fn content_at(t: &Setup, side: usize, name: &str) -> Option<Vec<u8>> {
    match &t.mems[side] {
        Some(m) => m.read(&format!("{}/{name}", t.paths[side].display())),
        None => fs::read(t.paths[side].join(name)).ok(),
    }
}

#[test]
fn allowed_combinations_table() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    use K::*;
    let a = vfs::msg::COPY_TO_ARCHIVE;
    let mv_a = vfs::msg::no_move(VfsKind::Archive);
    // (원본, 대상, 복사 결과, 이동 결과)  Ok = 허용, Err = 시작 전 거절 메시지
    type Expect<'a> = Result<(), &'a str>;
    let table: [(K, K, Expect, Expect); 9] = [
        (L, L, Ok(()), Ok(())),
        (L, A, Err(a), Err(a)),
        (L, R, Ok(()), Ok(())),
        (A, L, Ok(()), Err(mv_a)),
        (A, A, Err(a), Err(a)),
        (A, R, Ok(()), Err(mv_a)),
        (R, L, Ok(()), Ok(())),
        (R, A, Err(a), Err(a)),
        (R, R, Ok(()), Ok(())),
    ];
    for (src, dst, copy, mv) in table {
        for (is_move, expect) in [(false, copy), (true, mv)] {
            let mut t = setup(src, dst);
            let s = &mut t.s;
            key(s, KeyCode::F(if is_move { 6 } else { 5 }));
            let case = format!("{src:?}→{dst:?} {}", if is_move { "이동" } else { "복사" });
            match expect {
                Err(message) => {
                    assert!(s.dialog.is_none(), "{case}: 대화상자가 열렸습니다");
                    assert_eq!(status(s), message, "{case}");
                    continue;
                }
                Ok(()) => assert!(matches!(s.dialog, Some(Dialog::Input { .. })), "{case}"),
            }
            let first = key(s, KeyCode::Enter);
            let effects = if is_move {
                first
            } else {
                assert!(matches!(s.dialog, Some(Dialog::Confirm { .. })), "{case}");
                key(s, KeyCode::Enter)
            };
            let effect = single(effects);
            let both_local = matches!((src, dst), (L, L));
            assert_eq!(matches!(effect, Effect::StartJob(_)), both_local, "{case}");
            assert_eq!(
                matches!(effect, Effect::StartJobVfs { .. }),
                !both_local,
                "{case}"
            );
            run_job(&mut t.s, effect, no_questions);
            assert_eq!(
                content_at(&t, 1, "a.txt").as_deref(),
                Some("내용".as_bytes()),
                "{case}"
            );
            assert_eq!(content_at(&t, 0, "a.txt").is_none(), is_move, "{case}");
        }
    }
}

#[test]
fn same_remote_connection_is_still_rejected() {
    let l = tempdir().unwrap();
    let mut s = state("classic", l.path(), l.path());
    let m = MemVfs::new(VfsKind::Remote, 21, "서버");
    m.add_file("/s/a", b"1");
    m.add_dir("/d");
    load(&mut s, 0, m.location("/s"));
    load(&mut s, 1, m.location("/d"));
    s.panels[0].cursor = 1;
    key(&mut s, KeyCode::F(5));
    assert!(matches!(s.dialog, Some(Dialog::Input { .. })));
}

// ───────── 읽기 전용 거절 ─────────

#[test]
fn read_only_vfs_rejects_changes() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let l = tempdir().unwrap();
    for kind in [VfsKind::Archive, VfsKind::Remote] {
        let mut s = state("classic", l.path(), l.path());
        let m = MemVfs::new(kind, 31, "x");
        m.read_only();
        m.add_file("/s/a", b"1");
        load(&mut s, 0, m.location("/s"));
        load(&mut s, 1, local(l.path()));
        s.panels[0].cursor = 1;
        let readonly = vfs::msg::readonly(kind);
        for (k, m_, expected) in [
            (KeyCode::F(8), M::NONE, readonly),
            (KeyCode::F(6), M::SHIFT, readonly),
            (KeyCode::F(7), M::NONE, readonly),
            (KeyCode::F(6), M::NONE, vfs::msg::no_move(kind)),
        ] {
            s.status = None;
            press(&mut s, k, m_);
            assert!(s.dialog.is_none(), "{kind:?} {k:?}");
            assert_eq!(status(&s), expected, "{kind:?} {k:?}");
        }
        // 압축형(읽기 전용) 대상으로의 복사
        let mut s = state("classic", l.path(), l.path());
        fs::write(l.path().join("f"), "x").unwrap();
        load(&mut s, 0, local(l.path()));
        load(&mut s, 1, m.location("/s"));
        s.panels[0].cursor = 1;
        key(&mut s, KeyCode::F(5));
        assert!(s.dialog.is_none());
        assert_eq!(
            status(&s),
            if kind == VfsKind::Archive {
                vfs::msg::COPY_TO_ARCHIVE
            } else {
                vfs::msg::COPY_TO_READONLY
            }
        );
    }
}

#[test]
fn writable_remote_supports_mkdir_rename_delete() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let l = tempdir().unwrap();
    let mut s = state("classic", l.path(), l.path());
    let m = MemVfs::new(VfsKind::Remote, 32, "서버");
    m.add_file("/s/a.txt", b"1");
    load(&mut s, 0, m.location("/s"));
    s.panels[0].cursor = 1;
    // 새 폴더
    key(&mut s, KeyCode::F(7));
    type_text(&mut s, "새 폴더");
    let effect = single(key(&mut s, KeyCode::Enter));
    assert!(matches!(effect, Effect::StartJobVfs { .. }));
    run_job(&mut s, effect, no_questions);
    assert!(m.exists("/s/새 폴더"));
    // 이름 변경
    s.panels[0].cursor = names(&s, 0).iter().position(|n| n == "a.txt").unwrap();
    press(&mut s, KeyCode::F(6), M::SHIFT);
    // 입력란에 기존 이름이 채워져 있다.
    for _ in 0..16 {
        key(&mut s, KeyCode::Backspace);
    }
    type_text(&mut s, "b.txt");
    let effect = single(key(&mut s, KeyCode::Enter));
    run_job(&mut s, effect, no_questions);
    assert!(m.exists("/s/b.txt") && !m.exists("/s/a.txt"));
    // 삭제
    let index = names(&s, 0).iter().position(|n| n == "b.txt").unwrap();
    s.panels[0].cursor = index;
    key(&mut s, KeyCode::F(8));
    let effect = single(key(&mut s, KeyCode::Char('y')));
    run_job(&mut s, effect, no_questions);
    assert!(!m.exists("/s/b.txt") && m.exists("/s/새 폴더"));
    assert!(status(&s).starts_with("완료"));
}

// ───────── 비로컬 가드 ─────────

fn remote_panel() -> (AppState, MemVfs, tempfile::TempDir) {
    let l = tempdir().unwrap();
    let mut s = state("classic", l.path(), l.path());
    let m = MemVfs::new(VfsKind::Remote, 41, "서버");
    m.add_file("/s/a.txt", b"1");
    m.add_file_with("/s/run.sh", b"#!/bin/sh", 0o755, None, None);
    m.add_dir("/s/sub");
    load(&mut s, 0, m.location("/s"));
    s.panels[0].cursor = 1;
    (s, m, l)
}

#[test]
fn shell_search_edit_and_enter_are_blocked_with_reason() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let (mut s, _m, _l) = remote_panel();
    for line in ["ls -l", "!ls", "echo hi | cat"] {
        s.cmdline = CmdLine::default();
        s.status = None;
        type_text(&mut s, line);
        let effects = key(&mut s, KeyCode::Enter);
        assert!(effects.is_empty(), "{line}");
        assert_eq!(status(&s), vfs::msg::SHELL, "{line}");
        // 명령줄은 그대로 남는다.
        assert_eq!(s.cmdline.text, line);
        assert!(s.running.is_none());
    }
    s.cmdline = CmdLine::default();
    s.status = None;
    for (k, m_) in [(KeyCode::F(2), M::NONE), (KeyCode::Char('f'), M::CONTROL)] {
        assert!(press(&mut s, k, m_).is_empty());
        assert!(s.dialog.is_none());
        assert_eq!(status(&s), vfs::msg::FIND);
        s.status = None;
    }
    // F4 편집(파일 위에서)
    s.panels[0].cursor = 2;
    assert!(matches!(
        key(&mut s, KeyCode::F(4)).as_slice(),
        [Effect::StartJobVfs { .. }]
    ));
    (s.job, s.dialog) = (None, None);
    // 파일 Enter(일반 파일, 실행 파일 모두)
    for cursor in [2, 3] {
        s.status = None;
        s.panels[0].cursor = cursor;
        assert!(key(&mut s, KeyCode::Enter).is_empty(), "{cursor}");
        assert_eq!(status(&s), vfs::msg::ENTER_FILE, "{cursor}");
    }
    // 디렉터리 Enter는 그 VFS 안에서 들어간다.
    s.panels[0].cursor = names(&s, 0).iter().position(|n| n == "sub").unwrap();
    let effect = single(key(&mut s, KeyCode::Enter));
    run_load(&mut s, effect);
    assert_eq!(s.panels[0].cwd, Path::new("/s/sub"));
    assert!(!s.panels[0].vfs.is_local());
}

#[test]
fn local_panel_keeps_shell_find_and_enter() {
    let l = tempdir().unwrap();
    fs::write(l.path().join("a.txt"), "x").unwrap();
    let mut s = state("classic", l.path(), l.path());
    load(&mut s, 0, local(l.path()));
    type_text(&mut s, "echo hi");
    assert!(matches!(
        key(&mut s, KeyCode::Enter).as_slice(),
        [Effect::RunCapture { .. }]
    ));
    s.running = None;
    key(&mut s, KeyCode::F(2));
    assert!(matches!(s.dialog, Some(Dialog::Find(_))));
    s.dialog = None;
    s.panels[0].cursor = 1;
    assert!(matches!(
        key(&mut s, KeyCode::F(4)).as_slice(),
        [Effect::OpenEditor(_)]
    ));
    assert!(matches!(
        key(&mut s, KeyCode::F(3)).as_slice(),
        [Effect::OpenPager(_)]
    ));
}

#[test]
fn filter_sort_marks_history_palette_work_in_nonlocal() {
    let (mut s, m, _l) = remote_panel();
    m.add_file("/s/.숨김", b"h");
    m.add_file("/s/banana", b"bb");
    let e = s.panels[0].load(0, "/s".into());
    run_load(&mut s, e);
    // 숨김 전환(목록을 다시 요청하고 비로컬 VFS를 유지한다)
    assert!(!names(&s, 0).contains(&".숨김".to_string()));
    let e = single(press(&mut s, KeyCode::Char('.'), M::ALT));
    assert!(matches!(&e, Effect::LoadDir { panel: 0, .. }));
    assert!(!s.panels[0].pending_vfs.is_local());
    run_load(&mut s, e);
    assert!(names(&s, 0).contains(&".숨김".to_string()));
    // 빠른 필터
    press(&mut s, KeyCode::Char('s'), M::CONTROL);
    type_text(&mut s, "ban");
    assert_eq!(names(&s, 0), ["..", "banana"]);
    key(&mut s, KeyCode::Esc);
    assert_eq!(names(&s, 0).len(), 6);
    // 정렬 전환은 비로컬 목록을 다시 요청한다
    let e = single(press(&mut s, KeyCode::F(5), M::CONTROL));
    assert!(matches!(s.panels[0].sort.key, SortKey::Size));
    run_load(&mut s, e);
    // 전체 선택 / 해제
    type_text(&mut s, "+");
    key(&mut s, KeyCode::Enter);
    assert!(s.panels[0].marked.len() >= 4);
    type_text(&mut s, "-");
    key(&mut s, KeyCode::Enter);
    assert!(s.panels[0].marked.is_empty());
    // 히스토리, 팔레트
    press(&mut s, KeyCode::Char('h'), M::ALT);
    assert!(matches!(s.dialog, Some(Dialog::History(_))));
    key(&mut s, KeyCode::Esc);
    key(&mut s, KeyCode::F(9));
    assert!(matches!(s.dialog, Some(Dialog::Palette(_))));
    key(&mut s, KeyCode::Esc);
    // 새로고침도 같은 VFS
    let e = single(press(&mut s, KeyCode::Char('r'), M::CONTROL));
    run_load(&mut s, e);
    assert_eq!(s.panels[0].vfs.id, m.vref().id);
}

#[test]
fn mirror_and_swap_carry_the_whole_location() {
    let (mut s, m, l) = remote_panel();
    // 미러: 반대 패널이 같은 VFS 위치로 이동한다.
    let e = single(press(&mut s, KeyCode::Char('o'), M::ALT));
    let Effect::LoadDir {
        panel, ref path, ..
    } = e
    else {
        panic!()
    };
    assert_eq!((panel, path.as_path()), (1, Path::new("/s")));
    assert_eq!(s.panels[1].pending_vfs.id, m.vref().id);
    run_load(&mut s, e);
    assert!(!s.panels[1].vfs.is_local());
    // 교환
    load(&mut s, 1, local(l.path()));
    press(&mut s, KeyCode::Char('u'), M::CONTROL);
    assert!(s.panels[0].vfs.is_local());
    assert_eq!(s.panels[1].vfs.id, m.vref().id);
    assert_eq!(s.panels[1].cwd, Path::new("/s"));
}

// ───────── cd 확장 ─────────

#[test]
fn cd_resolves_inside_the_active_vfs() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let (mut s, m, _l) = remote_panel();
    let run_cd = |s: &mut AppState, line: &str| -> Vec<Effect> {
        s.cmdline = CmdLine::default();
        type_text(s, line);
        key(s, KeyCode::Enter)
    };
    let e = single(run_cd(&mut s, "cd sub"));
    let Effect::LoadDir { ref path, .. } = e else {
        panic!()
    };
    assert_eq!(path, Path::new("/s/sub"));
    assert_eq!(s.panels[0].pending_vfs.id, m.vref().id);
    run_load(&mut s, e);
    assert_eq!(s.panels[0].cwd, Path::new("/s/sub"));
    // cd - 는 이전 위치(VFS 포함)
    let e = single(run_cd(&mut s, "cd -"));
    run_load(&mut s, e);
    assert_eq!(s.panels[0].cwd, Path::new("/s"));
    assert!(!s.panels[0].vfs.is_local());
    // 인자 없는 cd 는 그 VFS 의 시작 위치
    let e = single(run_cd(&mut s, "cd"));
    run_load(&mut s, e);
    assert_eq!(s.panels[0].cwd, Path::new("/home"));
    m.add_dir("/home/x");
    let e = single(run_cd(&mut s, "cd ~/x"));
    run_load(&mut s, e);
    assert_eq!(s.panels[0].cwd, Path::new("/home/x"));
    // 존재하지 않는 곳은 오류만 알리고 위치를 유지한다
    let e = single(run_cd(&mut s, "cd 없음"));
    run_load(&mut s, e);
    assert_eq!(s.panels[0].cwd, Path::new("/home/x"));
    assert!(status(&s).contains("디렉터리 읽기 실패"));
}

#[test]
fn cd_to_archive_opens_it_and_dir_named_zip_is_a_directory() {
    let l = tempdir().unwrap();
    fs::write(l.path().join("a.zip"), "x").unwrap();
    fs::create_dir(l.path().join("폴더.zip")).unwrap();
    let mut s = state("classic", l.path(), l.path());
    load(&mut s, 0, local(l.path()));
    // B2: 로컬 압축 파일로의 cd 는 안내가 아니라 실제로 연다
    type_text(&mut s, "cd a.zip");
    assert!(matches!(
        key(&mut s, KeyCode::Enter).as_slice(),
        [Effect::OpenArchive { .. }]
    ));
    // 디렉터리인 .zip 이름은 일반 디렉터리처럼 들어간다
    type_text(&mut s, "cd 폴더.zip");
    assert!(matches!(
        key(&mut s, KeyCode::Enter).as_slice(),
        [Effect::LoadDir { .. }]
    ));
}

// ───────── 새 액션 ─────────

#[test]
fn new_actions_are_reachable_from_every_palette() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let l = tempdir().unwrap();
    for name in ["classic", "mac", "remote"] {
        let mut s = state(name, l.path(), l.path());
        key(&mut s, KeyCode::Esc);
        type_text(&mut s, "9");
        let actions = s.dialog.as_ref().unwrap().actions();
        for a in [Action::Connect, Action::Disconnect, Action::OpenAsArchive] {
            assert!(actions.contains(&a), "{name} {a:?}");
        }
        key(&mut s, KeyCode::Esc);
        for query in ["연결 끊기", "OpenAsArchive", "압축 파일로"] {
            key(&mut s, KeyCode::Esc);
            type_text(&mut s, "9");
            type_text(&mut s, query);
            assert_eq!(
                s.dialog.as_ref().unwrap().actions().len(),
                1,
                "{name} {query}"
            );
            // 실제 동작은 마일스톤별 전용 테스트가 검증한다(여기서는 도달 가능성만).
            key(&mut s, KeyCode::Esc); // 팔레트 닫기
        }
    }
}

// ───────── Stage(보기용 임시 파일) ─────────

fn stage_dirs() -> Vec<PathBuf> {
    let base = vfs::stage::base_dir();
    let prefix = format!("sel-{}-", std::process::id());
    fs::read_dir(base)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
        .collect()
}

#[test]
fn stage_success_opens_pager_and_cleans_after_viewer() {
    let (mut s, m, _l) = remote_panel();
    m.add_file("/s/한글 문서.txt", "본문".as_bytes());
    refresh(&mut s, 0);
    let index = names(&s, 0)
        .iter()
        .position(|n| n == "한글 문서.txt")
        .unwrap();
    s.panels[0].cursor = index;
    let effect = single(key(&mut s, KeyCode::F(3)));
    let Effect::StartJobVfs { ref spec, ref vfs } = effect else {
        panic!()
    };
    assert_eq!(spec.kind, JobKind::Stage);
    assert!(vfs.src.id == m.vref().id && vfs.dst.is_local());
    let dir = s.stage.as_ref().unwrap().path().to_owned();
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o7777,
        0o700
    );
    assert!(dir.starts_with(vfs::stage::base_dir()));
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&format!("sel-{}-", std::process::id()))
    );
    assert!(matches!(s.dialog, Some(Dialog::Progress)));
    let effects = run_job(&mut s, effect, no_questions);
    let [Effect::OpenPager(path)] = effects.as_slice() else {
        panic!("{}", effects.len())
    };
    assert_eq!(path.parent().unwrap(), dir);
    assert_eq!(fs::read_to_string(path).unwrap(), "본문");
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // 뷰어가 끝나기 전에는 남아 있고, 끝나면 지워진다.
    assert!(dir.exists());
    update(
        &mut s,
        AppEvent::InteractiveDone {
            label: "보기".into(),
            result: Ok("종료 코드 0".into()),
        },
    );
    assert!(s.stage.is_none() && !dir.exists());
    assert!(s.dialog.is_none());
}

#[test]
fn stage_cancel_removes_temp_dir() {
    let (mut s, m, _l) = remote_panel();
    m.add_file("/s/big.bin", &vec![7u8; 1 << 20]);
    refresh(&mut s, 0);
    m.slow_ms.store(30, Ordering::SeqCst);
    s.panels[0].cursor = names(&s, 0).iter().position(|n| n == "big.bin").unwrap();
    let effect = single(key(&mut s, KeyCode::F(3)));
    let dir = s.stage.as_ref().unwrap().path().to_owned();
    let mut asked = false;
    let effects = run_job(&mut s, effect, |e| {
        if matches!(e, JobEvent::Progress { done_bytes, .. } if *done_bytes > 0) && !asked {
            asked = true;
            return Some(JobReply::Cancel);
        }
        None
    });
    assert!(asked);
    assert!(effects.is_empty(), "취소했는데 뷰어가 열립니다");
    assert!(s.stage.is_none() && !dir.exists());
    assert!(s.job.is_none());
}

#[test]
fn stage_error_removes_temp_dir() {
    let (mut s, m, _l) = remote_panel();
    m.add_file("/s/bad.txt", b"x");
    m.fail_reads_of("/s/bad.txt");
    refresh(&mut s, 0);
    s.panels[0].cursor = names(&s, 0).iter().position(|n| n == "bad.txt").unwrap();
    let effect = single(key(&mut s, KeyCode::F(3)));
    let dir = s.stage.as_ref().unwrap().path().to_owned();
    let mut asked = 0;
    let effects = run_job(&mut s, effect, |e| match e {
        JobEvent::AskError { .. } => {
            asked += 1;
            Some(JobReply::SkipError)
        }
        _ => None,
    });
    assert_eq!(asked, 1);
    assert!(effects.is_empty());
    assert!(s.stage.is_none() && !dir.exists());
}

#[test]
fn stage_is_removed_when_app_state_is_dropped() {
    let (mut s, m, _l) = remote_panel();
    m.add_file("/s/q.txt", b"x");
    refresh(&mut s, 0);
    s.panels[0].cursor = names(&s, 0).iter().position(|n| n == "q.txt").unwrap();
    let effect = single(key(&mut s, KeyCode::F(3)));
    let dir = s.stage.as_ref().unwrap().path().to_owned();
    assert!(dir.exists());
    drop(effect);
    drop(s);
    assert!(!dir.exists());
    assert!(stage_dirs().iter().all(|d| *d != dir));
}

#[test]
fn stage_rejects_big_files_before_starting() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let (mut s, m, _l) = remote_panel();
    m.add_file_with(
        "/s/huge.iso",
        b"",
        0o644,
        None,
        Some(vfs::stage::VIEW_MAX_BYTES + 1),
    );
    m.add_file_with(
        "/s/edge.bin",
        b"",
        0o644,
        None,
        Some(vfs::stage::VIEW_MAX_BYTES),
    );
    refresh(&mut s, 0);
    s.panels[0].cursor = names(&s, 0).iter().position(|n| n == "huge.iso").unwrap();
    assert!(key(&mut s, KeyCode::F(3)).is_empty());
    assert_eq!(status(&s), vfs::msg::TOO_BIG);
    assert!(s.stage.is_none() && s.job.is_none() && s.dialog.is_none());
    // 상한과 같은 크기는 시작한다
    s.panels[0].cursor = names(&s, 0).iter().position(|n| n == "edge.bin").unwrap();
    assert!(matches!(
        key(&mut s, KeyCode::F(3)).as_slice(),
        [Effect::StartJobVfs { .. }]
    ));
    s.stage = None;
}

#[test]
fn cleanup_removes_only_dead_pid_leftovers() {
    let base = tempdir().unwrap();
    let mk = |name: &str| fs::create_dir(base.path().join(name)).unwrap();
    mk("sel-999999999-0"); // 죽은 PID
    mk("sel-999999998-12"); // 죽은 PID
    mk("sel-1-5"); // 살아 있는 PID(init)
    let mine = format!("sel-{}-77", std::process::id());
    mk(&mine); // 자기 자신
    mk("sel-abc-1"); // 형식 불일치
    mk("sel-999999997"); // 형식 불일치
    mk("other-999999999-0"); // 접두사 불일치
    std::os::unix::fs::symlink(
        base.path().join("sel-1-5"),
        base.path().join("sel-999999996-0"),
    )
    .unwrap();
    fs::write(base.path().join("sel-999999995-0"), "파일").unwrap();
    fs::write(base.path().join("sel-999999999-0/안쪽"), "x").unwrap();
    assert_eq!(vfs::stage::cleanup_stale(base.path()), 2);
    let left: std::collections::BTreeSet<_> = fs::read_dir(base.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let expected: std::collections::BTreeSet<_> = [
        "sel-1-5",
        &mine,
        "sel-abc-1",
        "sel-999999997",
        "other-999999999-0",
        "sel-999999996-0",
        "sel-999999995-0",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(left, expected);
}

#[test]
fn stage_dir_is_private_and_unique() {
    let base = tempdir().unwrap();
    let a = vfs::stage::StageDir::create_in(base.path()).unwrap();
    let b = vfs::stage::StageDir::create_in(base.path()).unwrap();
    assert_ne!(a.path(), b.path());
    assert_eq!(
        fs::metadata(a.path()).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let pa = a.path().to_owned();
    fs::write(pa.join("f"), "x").unwrap();
    drop(a);
    assert!(!pa.exists() && b.path().exists());
}

// ───────── 취소 · 쓰기 중단 · read_batch ─────────

#[test]
fn cancelled_download_leaves_no_partial_file() {
    let d = tempdir().unwrap();
    let m = MemVfs::new(VfsKind::Remote, 51, "서버");
    m.add_file("/s/big", &vec![1u8; 2 << 20]);
    m.slow_ms.store(20, Ordering::SeqCst);
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: vec!["/s/big".into()],
            dest: Some(d.path().into()),
        },
        JobVfs {
            src: m.vref(),
            dst: VfsRef::local(),
        },
        tx,
    );
    let part = d.path().join(".big.sel-part");
    let start = std::time::Instant::now();
    while !part.exists() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::yield_now()
    }
    job.cancel();
    loop {
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            AppEvent::Job(JobEvent::Cancelled { .. }) => break,
            AppEvent::Job(JobEvent::Done { .. }) => panic!("취소되지 않았습니다"),
            _ => (),
        }
    }
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
}

#[test]
fn cancelled_upload_aborts_remote_writer() {
    let d = tempdir().unwrap();
    fs::write(d.path().join("big"), vec![2u8; 8 << 20]).unwrap();
    let m = MemVfs::new(VfsKind::Remote, 52, "서버");
    m.add_dir("/d");
    m.slow_write_ms.store(40, Ordering::SeqCst);
    let (tx, rx) = mpsc::channel();
    let job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: vec![d.path().join("big")],
            dest: Some("/d".into()),
        },
        JobVfs {
            src: VfsRef::local(),
            dst: m.vref(),
        },
        tx,
    );
    // 쓰기가 시작될 때까지(임시 항목이 보일 때까지) 기다렸다가 취소한다.
    let start = std::time::Instant::now();
    while !m.paths().iter().any(|p| p.ends_with(".mem-part")) {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::yield_now()
    }
    job.cancel();
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            AppEvent::Job(JobEvent::Cancelled { .. }) => break,
            AppEvent::Job(JobEvent::Done { .. }) => panic!("취소되지 않았습니다"),
            _ => (),
        }
    }
    assert!(!m.exists("/d/big"));
    assert!(
        m.paths().iter().all(|p| !p.ends_with(".mem-part")),
        "{:?}",
        m.paths()
    );
    assert_eq!(m.aborted_writers.load(Ordering::SeqCst), 1);
    assert_eq!(m.committed_writers.load(Ordering::SeqCst), 0);
}

#[test]
fn writer_drop_aborts_and_commit_publishes() {
    let m = MemVfs::new(VfsKind::Remote, 53, "서버");
    m.add_dir("/d");
    let before = m.paths();
    let mut w = m
        .create(
            Path::new("/d/x"),
            CreateOpts {
                mode: 0o600,
                mtime: None,
            },
        )
        .unwrap();
    w.write_all(b"abc").unwrap();
    assert!(
        m.paths().iter().any(|p| p.ends_with(".mem-part")),
        "쓰는 동안 임시 항목이 보여야 합니다"
    );
    assert!(!m.exists("/d/x"));
    drop(w);
    assert_eq!(m.paths(), before);
    assert_eq!(m.aborted_writers.load(Ordering::SeqCst), 1);
    let mut w = m.create(Path::new("/d/x"), CreateOpts::default()).unwrap();
    w.write_all(b"abc").unwrap();
    w.prepare().unwrap();
    w.commit().unwrap();
    assert_eq!(m.read("/d/x").unwrap(), b"abc");
    assert!(m.paths().iter().all(|p| !p.ends_with(".mem-part")));
    assert_eq!(m.committed_writers.load(Ordering::SeqCst), 1);
}

#[test]
fn read_batch_is_counted_and_cancellable() {
    let m = MemVfs::new(VfsKind::Archive, 54, "a.tar.gz");
    m.add_file("/a", b"1");
    m.add_file("/b", b"22");
    let cancel = Cancel::new();
    let mut got = vec![];
    m.read_batch(&["/a".into(), "/b".into()], &cancel, &mut |i, r| {
        let mut v = vec![];
        std::io::Read::read_to_end(r, &mut v)?;
        got.push((i, v));
        Ok(())
    })
    .unwrap();
    assert_eq!(got, [(0, b"1".to_vec()), (1, b"22".to_vec())]);
    assert_eq!(m.batch_calls.load(Ordering::SeqCst), 1);
    cancel.cancel();
    let err = m
        .read_batch(&["/a".into()], &cancel, &mut |_, _| Ok(()))
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
    assert_eq!(m.batch_calls.load(Ordering::SeqCst), 2);
}

// ───────── 복사 규칙 ─────────

#[test]
fn links_are_skipped_outside_local_and_reported() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let (mut s, m, l) = remote_panel();
    m.add_symlink("/s/link", "a.txt");
    let dest = tempdir().unwrap();
    load(&mut s, 1, local(dest.path()));
    let e = s.panels[0].load(0, "/s".into());
    run_load(&mut s, e);
    type_text(&mut s, "+");
    key(&mut s, KeyCode::Enter);
    key(&mut s, KeyCode::F(5));
    key(&mut s, KeyCode::Enter);
    let effect = single(key(&mut s, KeyCode::Enter));
    run_job(&mut s, effect, no_questions);
    assert_eq!(fs::read(dest.path().join("a.txt")).unwrap(), b"1");
    assert!(dest.path().join("run.sh").exists());
    assert!(dest.path().join("sub").is_dir());
    assert!(
        !dest.path().join("link").exists() && dest.path().join("link").symlink_metadata().is_err()
    );
    assert!(status(&s).contains("링크 1개 건너뜀"), "{}", status(&s));
    drop(l);
}

#[test]
fn local_to_local_links_message_is_unchanged() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let d = tempdir().unwrap();
    let (a, b) = (d.path().join("a"), d.path().join("b"));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(a.join("f"), "x").unwrap();
    std::os::unix::fs::symlink("f", a.join("l")).unwrap();
    let mut s = state("classic", &a, &b);
    load(&mut s, 0, local(&a));
    type_text(&mut s, "+");
    key(&mut s, KeyCode::Enter);
    key(&mut s, KeyCode::F(5));
    key(&mut s, KeyCode::Enter);
    let effect = single(key(&mut s, KeyCode::Enter));
    assert!(matches!(effect, Effect::StartJob(_)));
    run_job(&mut s, effect, no_questions);
    assert_eq!(status(&s), "완료 · 성공 2 건너뜀 0 실패 0");
    assert_eq!(fs::read_link(b.join("l")).unwrap(), Path::new("f"));
}

#[test]
fn permissions_and_mtime_are_applied_without_setid() {
    let d = tempdir().unwrap();
    let f = d.path().join("prog");
    fs::write(&f, "x").unwrap();
    fs::set_permissions(&f, fs::Permissions::from_mode(0o4755)).unwrap();
    let mtime = fs::metadata(&f).unwrap().modified().unwrap();
    let m = MemVfs::new(VfsKind::Remote, 61, "서버");
    m.add_dir("/d");
    let (tx, rx) = mpsc::channel();
    let _job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Copy,
            sources: vec![f.clone()],
            dest: Some("/d".into()),
        },
        JobVfs {
            src: VfsRef::local(),
            dst: m.vref(),
        },
        tx,
    );
    wait_done(&rx);
    let (mode, time) = m.meta("/d/prog").unwrap();
    assert_eq!(mode, 0o755);
    assert_eq!(time, Some(mtime));
}
fn wait_done(rx: &mpsc::Receiver<AppEvent>) -> ops::JobSummary {
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            AppEvent::Job(JobEvent::Done { summary }) => return summary,
            AppEvent::Job(JobEvent::Cancelled { .. }) => panic!("취소됨"),
            AppEvent::Job(e @ (JobEvent::AskConflict { .. } | JobEvent::AskError { .. })) => {
                panic!("{e:?}")
            }
            _ => (),
        }
    }
}

#[test]
fn conflicts_work_across_vfs() {
    let d = tempdir().unwrap();
    let f = d.path().join("a");
    fs::write(&f, "새것").unwrap();
    for (reply, expect) in [(JobReply::Overwrite, "새것"), (JobReply::Skip, "옛것")] {
        let m = MemVfs::new(VfsKind::Remote, 62, "서버");
        m.add_file("/d/a", "옛것".as_bytes());
        let (tx, rx) = mpsc::channel();
        let job = ops::spawn_vfs(
            JobSpec {
                kind: JobKind::Copy,
                sources: vec![f.clone()],
                dest: Some("/d".into()),
            },
            JobVfs {
                src: VfsRef::local(),
                dst: m.vref(),
            },
            tx,
        );
        let mut asked = 0;
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                AppEvent::Job(JobEvent::AskConflict { dst, .. }) => {
                    assert_eq!(dst, Path::new("/d/a"));
                    asked += 1;
                    job.replies
                        .send(match reply {
                            JobReply::Overwrite => JobReply::Overwrite,
                            _ => JobReply::Skip,
                        })
                        .unwrap()
                }
                AppEvent::Job(JobEvent::Done { .. }) => break,
                _ => (),
            }
        }
        assert_eq!(asked, 1);
        assert_eq!(m.read("/d/a").unwrap(), expect.as_bytes());
        assert!(m.paths().iter().all(|p| !p.ends_with(".mem-part")));
    }
}

#[test]
fn directory_trees_move_between_vfs() {
    let d = tempdir().unwrap();
    let src = d.path().join("트리");
    fs::create_dir_all(src.join("안/깊이")).unwrap();
    fs::write(src.join("안/깊이/f"), "깊은 내용").unwrap();
    fs::write(src.join("g"), "g").unwrap();
    let m = MemVfs::new(VfsKind::Remote, 63, "서버");
    m.add_dir("/d");
    let (tx, rx) = mpsc::channel();
    let _job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Move,
            sources: vec![src.clone()],
            dest: Some("/d".into()),
        },
        JobVfs {
            src: VfsRef::local(),
            dst: m.vref(),
        },
        tx,
    );
    let summary = wait_done(&rx);
    assert_eq!((summary.failed, summary.skipped), (0, 0));
    assert_eq!(m.read("/d/트리/안/깊이/f").unwrap(), "깊은 내용".as_bytes());
    assert!(!src.exists(), "이동 후 원본이 남았습니다");
    // 원격 → 로컬 이동(복사 후 원본 삭제)
    let back = tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let _job = ops::spawn_vfs(
        JobSpec {
            kind: JobKind::Move,
            sources: vec!["/d/트리".into()],
            dest: Some(back.path().into()),
        },
        JobVfs {
            src: m.vref(),
            dst: VfsRef::local(),
        },
        tx,
    );
    wait_done(&rx);
    assert_eq!(fs::read_to_string(back.path().join("트리/g")).unwrap(), "g");
    assert!(!m.exists("/d/트리") && m.exists("/d"));
}

// ───────── 위치 · last_local · 표시 ─────────

#[test]
fn last_local_and_cwd_file_path() {
    let a = tempdir().unwrap();
    let b = tempdir().unwrap();
    let mut s = state("classic", a.path(), b.path());
    assert_eq!(s.panels[0].last_local, a.path());
    assert_eq!(s.panels[0].cwd_file_path(), a.path());
    let sub = a.path().join("하위");
    fs::create_dir(&sub).unwrap();
    load(&mut s, 0, local(&sub));
    assert_eq!(s.panels[0].last_local, sub);
    let m = MemVfs::new(VfsKind::Archive, 71, "a.zip");
    m.add_file("/x", b"1");
    load(&mut s, 0, m.location("/"));
    let p = &s.panels[0];
    assert!(p.local_path().is_none());
    assert_eq!(p.last_local, sub);
    assert_eq!(
        p.cwd_file_path(),
        sub,
        "비로컬에서는 마지막 로컬 위치를 기록해야 합니다"
    );
    // 파일에도 그대로 기록된다
    let out = a.path().join("cwd.txt");
    sel::cwd_file::write(&out, p.cwd_file_path()).unwrap();
    assert_eq!(fs::read(&out).unwrap(), sub.as_os_str().as_encoded_bytes());
    // set_location 도 같은 규칙을 따른다
    let mut p = PanelState::default();
    p.set_location(local(a.path()));
    p.set_location(m.location("/"));
    assert_eq!(p.last_local, a.path());
    assert_eq!(p.location().path, Path::new("/"));
    assert_eq!(p.label(), "a.zip:/");
}

fn row(t: &Terminal<TestBackend>, y: u16, width: u16) -> String {
    let b = t.backend().buffer();
    let mut x = 0;
    let mut row = String::new();
    while x < width {
        let s = b[(x, y)].symbol();
        row.push_str(s);
        x += display_width(s).max(1) as u16
    }
    row
}
#[test]
fn panel_title_and_badge_use_text_widths() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let m = MemVfs::new(VfsKind::Archive, 81, "보고서.zip");
    m.add_dir("/아주/긴/경로/이름/기획/초안");
    let r = MemVfs::new(VfsKind::Remote, 82, "user@host");
    r.add_dir("/srv/데이터");
    let theme = ui::theme::Theme::for_terminal();
    for width in 30..=100u16 {
        for (mem, path, badge, tail) in [
            (&m, "/아주/긴/경로/이름/기획/초안", "[압축]", "초안"),
            (&m, "/", "[압축]", "보고서.zip:/"),
            (&r, "/srv/데이터", "[SFTP]", "데이터"),
        ] {
            let mut p = PanelState::default();
            p.set_location(mem.location(path));
            let mut t = Terminal::new(TestBackend::new(width, 10)).unwrap();
            t.draw(|f| ui::panel::draw(f, f.area(), &p, true, &theme))
                .unwrap();
            let top = row(&t, 0, width);
            assert_eq!(display_width(&top), width as usize, "{width} {top}");
            assert!(
                top.starts_with('┌') && top.ends_with(&format!("{badge}┐")),
                "{width} {top}"
            );
            assert!(top.contains(tail), "{width} {top}");
            if width == 30 && tail == "초안" {
                assert!(top.contains('…'), "긴 제목은 앞을 생략해야 합니다: {top}");
            }
        }
    }
}

#[test]
fn local_panel_title_is_unchanged() {
    let d = tempdir().unwrap();
    let mut p = PanelState::default();
    p.load(0, d.path().into());
    assert!(p.receive(
        1,
        listing::list(d.path(), p.sort, false).map_err(|e| e.to_string())
    ));
    let theme = ui::theme::Theme::for_terminal();
    for width in [30u16, 60, 100] {
        let mut t = Terminal::new(TestBackend::new(width, 10)).unwrap();
        t.draw(|f| ui::panel::draw(f, f.area(), &p, true, &theme))
            .unwrap();
        let top = row(&t, 0, width);
        let w = width as usize - 2;
        let title =
            sel::text::truncate_start(&d.path().to_string_lossy(), w, sel::text::ellipsis());
        let expected = format!("┌{title}{}┐", "─".repeat(w - display_width(&title)));
        assert_eq!(top, expected);
        assert!(!top.contains('['));
    }
}

#[test]
fn info_line_shows_unknown_owner_as_question_marks() {
    let (mut s, _m, _l) = remote_panel();
    s.panels[0].cursor = 2; // a.txt
    let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
    t.draw(|f| ui::draw(f, &s)).unwrap();
    let info = row(&t, 27, 100);
    assert!(info.contains("?:?") && info.contains("a.txt"), "{info}");
    // 프롬프트도 VFS 표시 문자열을 쓴다
    let prompt = row(&t, 28, 100);
    assert!(prompt.starts_with("서버:/s$"), "{prompt}");
    // 로컬 패널은 기존 uid:gid 숫자 표시
    let l = tempdir().unwrap();
    fs::write(l.path().join("f"), "x").unwrap();
    let mut s = state("classic", l.path(), l.path());
    load(&mut s, 0, local(l.path()));
    s.panels[0].cursor = 1;
    t.draw(|f| ui::draw(f, &s)).unwrap();
    let uid = fs::metadata(l.path().join("f")).unwrap().uid();
    assert!(
        row(&t, 27, 100).contains(&format!("{uid}:")),
        "{}",
        row(&t, 27, 100)
    );
}

// ───────── LocalVfs ≡ 기존 fs::listing / ops ─────────

#[test]
fn vfs_local_listing_matches_fs_listing() {
    let d = tempdir().unwrap();
    for (name, size) in [("b.txt", 3), ("A.txt", 1), (".숨김", 2), ("한글", 5)] {
        fs::write(d.path().join(name), vec![b'x'; size]).unwrap();
    }
    fs::create_dir(d.path().join("폴더")).unwrap();
    std::os::unix::fs::symlink("b.txt", d.path().join("링크")).unwrap();
    std::os::unix::fs::symlink("없음", d.path().join("깨짐")).unwrap();
    let vfs = VfsRef::local();
    assert_eq!(vfs.kind(), VfsKind::Local);
    assert!(vfs.caps().write && vfs.caps().exec);
    for key in [SortKey::Name, SortKey::Size, SortKey::Time] {
        for reverse in [false, true] {
            let sort = SortSpec { key, reverse };
            let old = listing::list(d.path(), sort, true).unwrap();
            let out = vfs.list(d.path(), &Cancel::new()).unwrap();
            assert!(out.note.is_none());
            let new = finish_listing(out.entries, sort, dotdot(&*vfs, d.path()).unwrap());
            let view = |v: &[Entry]| {
                v.iter()
                    .map(|e| {
                        (
                            e.name.clone(),
                            e.size,
                            e.mode,
                            e.uid,
                            e.gid,
                            e.directory(),
                            e.target.clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(view(&old), view(&new));
        }
    }
    let e = vfs.stat(&d.path().join("링크")).unwrap();
    assert!(matches!(e.kind, EntryKind::Symlink { broken: false, .. }));
    assert!(matches!(
        vfs.stat(&d.path().join("깨짐")).unwrap().kind,
        EntryKind::Symlink { broken: true, .. }
    ));
    assert!(matches!(
        vfs.stat_follow(&d.path().join("링크")).unwrap().kind,
        EntryKind::File
    ));
    assert!(vfs.stat_follow(&d.path().join("깨짐")).is_err());
    assert_eq!(
        vfs.stat(&d.path().join("없음.txt")).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    let (e, id) = vfs.stat_id(&d.path().join("b.txt")).unwrap();
    let md = fs::metadata(d.path().join("b.txt")).unwrap();
    assert_eq!((e.size, id), (3, Some((md.dev(), md.ino()))));
    assert_eq!(
        vfs.canonical(&d.path().join("폴더/..")).unwrap(),
        d.path().canonicalize().unwrap()
    );
    assert_eq!(vfs.label(Path::new("/a/b")), "/a/b");
    // 취소는 목록을 중단한다
    let c = Cancel::new();
    c.cancel();
    assert_eq!(
        vfs.list(d.path(), &c).err().map(|e| e.kind()),
        Some(std::io::ErrorKind::Interrupted)
    );
}

#[test]
fn vfs_local_writer_uses_partial_name_and_cleans_up() {
    let d = tempdir().unwrap();
    let vfs = VfsRef::local();
    let dst = d.path().join("결과");
    let mut w = vfs
        .create(
            &dst,
            CreateOpts {
                mode: 0o640,
                mtime: None,
            },
        )
        .unwrap();
    w.write_all(b"abc").unwrap();
    assert!(d.path().join(".결과.sel-part").exists() && !dst.exists());
    assert!(
        vfs.create(&dst, CreateOpts::default()).is_err(),
        "임시 파일이 이미 있으면 거절해야 합니다"
    );
    drop(w);
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    let mut w = vfs
        .create(
            &dst,
            CreateOpts {
                mode: 0o640,
                mtime: None,
            },
        )
        .unwrap();
    w.write_all(b"abc").unwrap();
    w.prepare().unwrap();
    w.commit().unwrap();
    assert_eq!(fs::read(&dst).unwrap(), b"abc");
    assert_eq!(
        fs::metadata(&dst).unwrap().permissions().mode() & 0o7777,
        0o640
    );
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
}

#[test]
fn vfs_local_jobs_equal_legacy_spawn() {
    let run = |wrapper: bool| {
        let d = tempdir().unwrap();
        let (src, dst) = (d.path().join("src"), d.path().join("dst"));
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir(&dst).unwrap();
        fs::write(src.join("sub/f"), "내용").unwrap();
        fs::write(src.join("g"), "g").unwrap();
        fs::set_permissions(src.join("g"), fs::Permissions::from_mode(0o4750)).unwrap();
        fs::set_permissions(src.join("sub"), fs::Permissions::from_mode(0o500)).unwrap();
        std::os::unix::fs::symlink("g", src.join("l")).unwrap();
        let spec = JobSpec {
            kind: JobKind::Copy,
            sources: vec![src.join("sub"), src.join("g"), src.join("l")],
            dest: Some(dst.clone()),
        };
        let (tx, rx) = mpsc::channel();
        let _job = if wrapper {
            ops::spawn(spec, tx)
        } else {
            ops::spawn_vfs(spec, JobVfs::local(), tx)
        };
        let summary = wait_done(&rx);
        fs::set_permissions(src.join("sub"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::set_permissions(dst.join("sub"), fs::Permissions::from_mode(0o700)).unwrap();
        let info = |p: PathBuf| {
            let m = fs::symlink_metadata(&p).unwrap();
            (m.mode() & 0o7777, m.is_symlink(), m.len())
        };
        (
            (
                summary.success,
                summary.skipped,
                summary.failed,
                summary.links,
            ),
            ["g", "l", "sub/f"].map(|n| info(dst.join(n))),
            fs::read_to_string(dst.join("sub/f")).unwrap(),
        )
    };
    let (a, b) = (run(true), run(false));
    assert_eq!(a, b);
    assert_eq!(a.0, (4, 0, 0, 0));
    assert_eq!(
        a.1[0].0, 0o4750,
        "로컬↔로컬은 모든 권한 비트를 보존해야 합니다"
    );
}

#[test]
fn cancel_token_reports_interrupted() {
    let c = Cancel::new();
    assert!(c.check().is_ok());
    let c2 = c.clone();
    c2.cancel();
    assert!(c.is_cancelled());
    assert_eq!(
        c.check().unwrap_err().kind(),
        std::io::ErrorKind::Interrupted
    );
    assert_eq!(VfsRef::default().id, VfsRef::local().id);
}
