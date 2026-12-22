//! P2d D1-2: 원격 파일 편집(F4). 실제 sshd(사용자 권한)와 앱 상태 기계(`update`)를 함께 구동한다.
//! 편집기는 인자로 받은 파일에 한 줄을 덧붙이는 테스트용 스크립트다. sshd가 없으면 건너뛴다.
#[path = "common/sshd.rs"]
mod sshd;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use sel::{
    app::{AppState, Dialog, Effect, update},
    config::RemoteConfig,
    event::AppEvent,
    input::profile,
    ops::{self, JobEvent, JobReply},
    sftp::{self, ConnectSpec, RemoteVfs, Target},
    vfs::{self, Cancel, Location, Vfs, VfsRef},
};
use sshd::Sshd;
use std::{
    collections::VecDeque,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use tempfile::tempdir;

struct Conn {
    vfs: Arc<RemoteVfs>,
}
impl Drop for Conn {
    fn drop(&mut self) {
        sftp::disconnect(self.vfs.id());
        self.vfs.close();
    }
}
fn open(h: &Sshd) -> Conn {
    let cfg: RemoteConfig = h.remote_config();
    let spec = ConnectSpec {
        target: Target::parse("selhost").unwrap(),
        identity: None,
    };
    let (vfs, _) = sftp::connect(&spec, &cfg, &Cancel::new()).unwrap();
    Conn { vfs }
}
fn script(dir: &Path) -> PathBuf {
    let p = dir.join("editor.sh");
    fs::write(
        &p,
        "#!/bin/sh\n\
         case \"$SEL_T_MODE\" in\n\
           append) printf '\\n추가한 줄\\n' >> \"$1\" ;;\n\
           noop) : ;;\n\
           touch) touch \"$1\" ;;\n\
           fail) exit 3 ;;\n\
         esac\n\
         if [ -n \"$SEL_T_TOUCH\" ]; then printf '서버 쪽 변경\\n' >> \"$SEL_T_TOUCH\"; fi\n\
         if [ -n \"$SEL_T_KILL\" ]; then kill -9 $SEL_T_KILL 2>/dev/null; sleep 0.5; fi\n\
         exit 0\n",
    )
    .unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}
struct Drv {
    st: AppState,
    conn: Conn,
    dir: PathBuf,
    editor: PathBuf,
    env: Vec<(&'static str, String)>,
    /// 작업 중 오류 질문에 대한 답
    on_error: JobReply,
    /// 실행한 편집기 경로
    edited: Vec<PathBuf>,
    _keep: tempfile::TempDir,
}
fn drv(h: &Sshd, files: &[(&str, &str)]) -> Drv {
    let root = tempdir().unwrap();
    let dir = root.path().canonicalize().unwrap();
    let remote = dir.join("서버");
    fs::create_dir(&remote).unwrap();
    for (n, c) in files {
        fs::write(remote.join(n), c).unwrap();
    }
    let editor = script(&dir);
    let conn = open(h);
    let mut st = AppState::new(
        [dir.clone(), dir.clone()],
        profile::load(Some("classic".into())).unwrap(),
    );
    update(&mut st, AppEvent::Input(Event::Resize(100, 30)));
    st.panels[0].set_location(Location {
        vfs: VfsRef::new(conn.vfs.clone()),
        path: remote.clone(),
    });
    let mut d = Drv {
        st,
        conn,
        dir: remote,
        editor,
        env: vec![],
        on_error: JobReply::Abort,
        edited: vec![],
        _keep: root,
    };
    d.reload();
    d
}
impl Drv {
    fn reload(&mut self) {
        let out = self.conn.vfs.list(&self.dir, &Cancel::new()).unwrap();
        let entries = vfs::finish_listing(out.entries, Default::default(), vfs::synthetic_dotdot());
        let g = self.st.panels[0].load_gen;
        self.st.panels[0].receive(g, Ok(entries));
    }
    fn cursor_to(&mut self, name: &str) {
        let i = (0..self.st.panels[0].visible_len())
            .position(|i| self.st.panels[0].entry(i).name == name)
            .unwrap();
        self.st.panels[0].cursor = i;
    }
    fn key(&mut self, k: KeyCode) {
        let e = update(
            &mut self.st,
            AppEvent::Input(Event::Key(KeyEvent::new(k, KeyModifiers::NONE))),
        );
        self.pump(e)
    }
    fn mode(&mut self, m: &str) {
        self.env.retain(|(k, _)| *k != "SEL_T_MODE");
        self.env.push(("SEL_T_MODE", m.into()));
    }
    fn status(&self) -> String {
        self.st
            .status
            .as_ref()
            .map(|(m, _)| m.clone())
            .unwrap_or_default()
    }
    fn dialog_text(&self) -> String {
        match &self.st.dialog {
            Some(Dialog::Confirm { lines, .. }) | Some(Dialog::Error { lines, .. }) => {
                lines.join(" / ")
            }
            Some(_) => "(다른 대화상자)".into(),
            None => String::new(),
        }
    }
    /// 효과를 실행기처럼 끝까지 처리한다.
    fn pump(&mut self, effects: Vec<Effect>) {
        let mut q: VecDeque<Effect> = effects.into();
        while let Some(e) = q.pop_front() {
            match e {
                Effect::StartJobVfs { spec, vfs } => {
                    let (tx, rx) = mpsc::channel();
                    let job = ops::spawn_vfs(spec, vfs, tx);
                    loop {
                        let ev = rx
                            .recv_timeout(Duration::from_secs(30))
                            .expect("작업 이벤트");
                        let AppEvent::Job(je) = ev else { continue };
                        let finished =
                            matches!(je, JobEvent::Done { .. } | JobEvent::Cancelled { .. });
                        let ask = matches!(je, JobEvent::AskError { .. });
                        let reply = match self.on_error {
                            JobReply::Abort => JobReply::Abort,
                            JobReply::SkipError => JobReply::SkipError,
                            _ => JobReply::Abort,
                        };
                        q.extend(update(&mut self.st, AppEvent::Job(je)));
                        if ask {
                            job.replies.send(reply).unwrap();
                        }
                        if finished {
                            break;
                        }
                    }
                }
                Effect::OpenEditor(path) => {
                    self.edited.push(path.clone());
                    let mut cmd = Command::new(&self.editor);
                    cmd.arg(&path).envs(self.env.iter().map(|(k, v)| (*k, v)));
                    let label = format!("편집 {}", path.display());
                    let result = match cmd.status() {
                        Ok(s) => Ok(format!("종료 코드 {}", s.code().unwrap_or(-1))),
                        Err(e) => Err(format!("실행 실패: {}", sel::error::describe(&e))),
                    };
                    q.extend(update(
                        &mut self.st,
                        AppEvent::InteractiveDone { label, result },
                    ));
                }
                Effect::EditCheck { vfs, path } => {
                    let result = match vfs.stat_follow(&path) {
                        Ok(e) => Ok(Some((e.modified, e.size))),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                        Err(e) => Err(format!(
                            "서버의 파일 상태를 확인하지 못했습니다: {}",
                            sel::error::describe(&e)
                        )),
                    };
                    q.extend(update(&mut self.st, AppEvent::EditChecked { result }));
                }
                _ => (),
            }
        }
    }
    fn remote(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}
fn temp_dir_gone(d: &Drv) -> bool {
    d.edited
        .iter()
        .all(|p| !p.exists() && !p.parent().unwrap().exists())
}
fn no_partials(dir: &Path) {
    let left: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".sel-part"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn saving_an_edited_korean_named_file_updates_the_server_keeps_the_mode_and_removes_the_temp() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let mut d = drv(&h, &[("한글 파일.txt", "처음 내용\n"), ("other", "x")]);
    fs::set_permissions(d.remote("한글 파일.txt"), fs::Permissions::from_mode(0o640)).unwrap();
    d.reload();
    d.cursor_to("한글 파일.txt");
    d.mode("append");
    d.key(KeyCode::F(4));
    assert_eq!(d.edited.len(), 1);
    assert!(d.edited[0].ends_with("한글 파일.txt"));
    // 저장/버리기 질문, 기본은 저장
    let q = d.dialog_text();
    assert!(
        q.contains("'한글 파일.txt'")
            && q.contains("수정되었습니다")
            && q.contains("저장하시겠습니까?"),
        "{q}"
    );
    // 질문 중에는 서버가 아직 그대로다.
    assert_eq!(
        fs::read_to_string(d.remote("한글 파일.txt")).unwrap(),
        "처음 내용\n"
    );
    d.key(KeyCode::Enter);
    assert_eq!(
        fs::read_to_string(d.remote("한글 파일.txt")).unwrap(),
        "처음 내용\n\n추가한 줄\n"
    );
    assert_eq!(
        fs::metadata(d.remote("한글 파일.txt"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o640
    );
    assert!(d.st.dialog.is_none(), "{}", d.dialog_text());
    assert!(d.st.edit.is_none());
    assert!(temp_dir_gone(&d));
    no_partials(&d.dir);
    assert_eq!(d.status(), "원격 파일을 저장했습니다");
    assert_eq!(fs::read_to_string(d.remote("other")).unwrap(), "x");
}

#[test]
fn an_unchanged_file_asks_nothing_and_discarding_leaves_the_server_untouched() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let mut d = drv(&h, &[("a.txt", "원래\n")]);
    let before = fs::metadata(d.remote("a.txt")).unwrap().modified().unwrap();
    d.cursor_to("a.txt");
    d.mode("noop");
    d.key(KeyCode::F(4));
    assert!(d.st.dialog.is_none(), "변경이 없으면 질문하지 않는다");
    assert!(d.st.edit.is_none() && temp_dir_gone(&d));
    assert!(d.status().contains("변경되지 않았습니다"), "{}", d.status());
    // 내용 해시가 같으면 시각만 바뀌어도... 시각이 바뀌면 변경으로 본다(계약: 셋 중 하나라도 다르면).
    std::thread::sleep(Duration::from_millis(1100));
    d.mode("touch");
    d.key(KeyCode::F(4));
    assert!(matches!(d.st.dialog, Some(Dialog::Confirm { .. })));
    d.key(KeyCode::Char('n'));
    assert!(d.st.dialog.is_none() && d.st.edit.is_none());
    // 내용을 바꾸고 버린다.
    d.mode("append");
    d.key(KeyCode::F(4));
    assert!(matches!(d.st.dialog, Some(Dialog::Confirm { .. })));
    d.key(KeyCode::Esc);
    assert!(d.st.dialog.is_none() && d.st.edit.is_none());
    assert!(d.status().contains("버렸습니다"), "{}", d.status());
    assert_eq!(fs::read_to_string(d.remote("a.txt")).unwrap(), "원래\n");
    assert_eq!(
        fs::metadata(d.remote("a.txt")).unwrap().modified().unwrap(),
        before
    );
    assert!(temp_dir_gone(&d));
    no_partials(&d.dir);
}

#[test]
fn a_server_side_change_during_editing_asks_again_defaulting_to_no_and_keeps_the_edit() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let mut d = drv(&h, &[("공유.txt", "v1\n")]);
    d.cursor_to("공유.txt");
    d.mode("append");
    d.env
        .push(("SEL_T_TOUCH", d.remote("공유.txt").display().to_string()));
    d.key(KeyCode::F(4));
    d.key(KeyCode::Enter); // 저장
    let q = d.dialog_text();
    assert!(
        q.contains("서버의 파일이 편집 중에 변경되었습니다") && q.contains("덮어쓰시겠습니까?"),
        "{q}"
    );
    // 기본은 아니오: Enter는 덮어쓰지 않는다.
    let Some(Dialog::Confirm { yes, .. }) = &d.st.dialog else {
        panic!()
    };
    assert!(!yes);
    d.key(KeyCode::Enter);
    assert_eq!(
        fs::read_to_string(d.remote("공유.txt")).unwrap(),
        "v1\n서버 쪽 변경\n",
        "서버 쪽 변경이 그대로 남아야 한다"
    );
    // 편집한 내용은 보존되고 경로가 안내된다.
    let q = d.dialog_text();
    assert!(q.contains("보존했습니다"), "{q}");
    let kept = PathBuf::from(q.rsplit(" / ").next().unwrap());
    assert!(kept.ends_with("공유.txt"), "{kept:?}");
    assert!(fs::read_to_string(&kept).unwrap().contains("추가한 줄"));
    assert!(
        kept.parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("sel-keep-")
    );
    let _ = fs::remove_dir_all(kept.parent().unwrap());
    // 이번에는 덮어쓰기를 허락한다.
    d.dialog_close();
    d.reload();
    d.cursor_to("공유.txt");
    d.env.retain(|(k, _)| *k != "SEL_T_TOUCH");
    d.env
        .push(("SEL_T_TOUCH", d.remote("공유.txt").display().to_string()));
    d.key(KeyCode::F(4));
    d.key(KeyCode::Enter);
    assert!(d.dialog_text().contains("덮어쓰시겠습니까?"));
    d.key(KeyCode::Char('y'));
    let got = fs::read_to_string(d.remote("공유.txt")).unwrap();
    assert!(
        got.ends_with("\n추가한 줄\n") && !got.ends_with("서버 쪽 변경\n"),
        "{got}"
    );
    assert!(d.st.edit.is_none() && temp_dir_gone(&d));
    no_partials(&d.dir);
}
impl Drv {
    fn dialog_close(&mut self) {
        self.st.dialog = None;
    }
}

#[test]
fn editor_launch_failure_and_oversized_files_never_reach_the_save_question() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let mut d = drv(&h, &[("a.txt", "내용\n"), ("큰.bin", "0123456789")]);
    // 편집기를 실행하지 못한다.
    d.cursor_to("a.txt");
    d.editor = d.dir.join("없는-편집기");
    d.key(KeyCode::F(4));
    assert!(d.st.dialog.is_none(), "{}", d.dialog_text());
    assert!(d.status().starts_with("실행 실패"), "{}", d.status());
    assert!(d.st.edit.is_none() && temp_dir_gone(&d));
    assert_eq!(fs::read_to_string(d.remote("a.txt")).unwrap(), "내용\n");
    // 크기 상한
    d.st.config.remote.edit_max_bytes = 5;
    d.cursor_to("큰.bin");
    d.st.status = None;
    d.edited.clear();
    d.key(KeyCode::F(4));
    assert!(d.edited.is_empty() && d.st.job.is_none() && d.st.edit.is_none());
    assert!(
        d.status().contains("너무 커서 편집할 수 없습니다")
            && d.status().contains("edit_max_bytes"),
        "{}",
        d.status()
    );
    // 상한과 같은 크기는 허용한다.
    d.st.config.remote.edit_max_bytes = 10;
    d.editor = script(&d.dir);
    d.mode("append");
    d.key(KeyCode::F(4));
    assert_eq!(d.edited.len(), 1);
    assert!(matches!(d.st.dialog, Some(Dialog::Confirm { .. })));
    d.key(KeyCode::Char('n'));
    // 압축 파일 안의 파일은 여전히 편집할 수 없다는 안내(상수)가 남아 있다.
    assert!(vfs::msg::EDIT.contains("압축"));
}

#[test]
fn when_the_connection_drops_before_saving_the_edit_is_kept_and_its_path_reported() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let mut d = drv(&h, &[("끊김.txt", "원본\n")]);
    d.cursor_to("끊김.txt");
    d.mode("append");
    // 편집기가 끝나기 전에 이 시험의 sshd 연결 자식들을 종료한다(리스너는 남긴다).
    let victims = children(h.pid());
    d.env.push((
        "SEL_T_KILL",
        victims
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(" "),
    ));
    assert!(!victims.is_empty());
    d.key(KeyCode::F(4));
    assert!(
        matches!(d.st.dialog, Some(Dialog::Confirm { .. })),
        "{}",
        d.dialog_text()
    );
    d.key(KeyCode::Enter); // 저장 시도
    let q = d.dialog_text();
    assert!(q.contains("보존했습니다"), "{q}");
    assert!(
        q.contains("끊겼습니다") || q.contains("확인하지 못했습니다"),
        "{q}"
    );
    let kept = PathBuf::from(q.rsplit(" / ").next().unwrap());
    let text = fs::read_to_string(&kept).unwrap();
    assert!(text.contains("추가한 줄"), "{text}");
    assert_eq!(fs::read_to_string(d.remote("끊김.txt")).unwrap(), "원본\n");
    assert!(d.st.edit.is_none());
    assert!(d.st.status.is_some());
    fs::remove_dir_all(kept.parent().unwrap()).unwrap();
}
fn children(pid: u32) -> Vec<u32> {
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
            out.push(p);
            out.extend(children(p));
        }
    }
    out
}

#[test]
fn an_upload_that_fails_mid_save_keeps_the_temp_file_and_the_original_server_content() {
    sel::i18n::initialize(sel::i18n::Language::Korean);
    let Some(h) = Sshd::start() else { return };
    let mut d = drv(&h, &[("잠긴곳.txt", "원래\n")]);
    d.cursor_to("잠긴곳.txt");
    d.mode("append");
    // 편집기가 끝난 뒤 서버 폴더를 쓸 수 없게 만든다(편집기 대신 시험이 질문 직전에 바꾼다).
    d.key(KeyCode::F(4));
    assert!(matches!(d.st.dialog, Some(Dialog::Confirm { .. })));
    fs::set_permissions(&d.dir, fs::Permissions::from_mode(0o500)).unwrap();
    d.on_error = JobReply::Abort;
    d.key(KeyCode::Enter);
    fs::set_permissions(&d.dir, fs::Permissions::from_mode(0o700)).unwrap();
    let q = d.dialog_text();
    assert!(q.contains("보존했습니다"), "{q}");
    let kept = PathBuf::from(q.rsplit(" / ").next().unwrap());
    assert!(fs::read_to_string(&kept).unwrap().contains("추가한 줄"));
    assert_eq!(
        fs::read_to_string(d.remote("잠긴곳.txt")).unwrap(),
        "원래\n"
    );
    no_partials(&d.dir);
    assert!(d.st.edit.is_none());
    fs::remove_dir_all(kept.parent().unwrap()).unwrap();
}

#[test]
fn edit_max_bytes_is_configurable_with_a_warning_and_default_for_bad_values() {
    let d = tempdir().unwrap();
    let write = |name: &str, body: &str| {
        let p = d.path().join(name);
        fs::write(&p, body).unwrap();
        p
    };
    let ok = sel::config::load(Some(&write(
        "ok.toml",
        "[remote]\nedit_max_bytes = 1048576\n",
    )));
    assert!(ok.warnings.is_empty(), "{:?}", ok.warnings);
    assert_eq!(ok.config.remote.edit_max_bytes, 1 << 20);
    assert_eq!(RemoteConfig::default().edit_max_bytes, 16 << 20);
    for bad in [
        "edit_max_bytes = 0",
        "edit_max_bytes = -5",
        "edit_max_bytes = \"큼\"",
    ] {
        let l = sel::config::load(Some(&write(
            "bad.toml",
            &format!("[remote]\n{bad}\ninflight = 4\n"),
        )));
        let warned: Vec<_> = l.warnings.iter().map(|w| w.path.as_str()).collect();
        assert_eq!(warned, ["remote.edit_max_bytes"], "{bad}");
        assert_eq!(l.config.remote.edit_max_bytes, 16 << 20, "{bad}");
        assert_eq!(l.config.remote.inflight, 4, "다른 항목은 적용된다");
    }
    assert!(include_str!("../src/config.sample.toml").contains("# edit_max_bytes"));
}

#[test]
fn no_ssh_or_sshd_process_started_by_the_edit_tests_survives() {
    let Some(h) = Sshd::start() else { return };
    let mut d = drv(&h, &[("a.txt", "1\n")]);
    d.cursor_to("a.txt");
    d.mode("append");
    d.key(KeyCode::F(4));
    d.key(KeyCode::Enter);
    let ssh = d.conn.vfs.session().pid().unwrap();
    let mut all = children(h.pid());
    all.push(ssh);
    let listener = h.pid();
    drop(d);
    let until = Instant::now() + Duration::from_secs(8);
    let gone = |p: &u32| {
        fs::read_to_string(format!("/proc/{p}/stat"))
            .map(|s| s[s.rfind(')').unwrap() + 2..].starts_with('Z'))
            .unwrap_or(true)
    };
    while Instant::now() < until && !all.iter().all(gone) {
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(all.iter().all(gone), "남은 프로세스: {all:?}");
    drop(h);
    assert!(
        gone(&listener) || {
            std::thread::sleep(Duration::from_millis(300));
            gone(&listener)
        }
    );
}
