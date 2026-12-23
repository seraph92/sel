//! SFTP(ssh `-s sftp` 서브시스템) 클라이언트. 프로토콜은 `wire`, 연결은 `session`, VFS는 `vfs`에 있다.
#[cfg(unix)]
pub mod askpass;
mod auth;
#[cfg(windows)]
pub mod askpass {
    pub use super::auth::*;
}
pub mod session;
pub mod target;
pub mod vfs;
pub mod wire;
mod writer;
use crate::{
    config::RemoteConfig,
    event::AppEvent,
    text::{sanitize_display, truncate_end},
    vfs::{Cancel, VfsId, VfsRef},
};
use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::Sender,
    },
};
pub use target::Target;
pub use vfs::RemoteVfs;

/// 접속 요청 한 건. 대상은 이미 검증을 마친 값이다.
#[derive(Clone, Debug)]
pub struct ConnectSpec {
    pub target: Target,
    pub identity: Option<PathBuf>,
}

static REGISTRY: LazyLock<Mutex<HashMap<String, Arc<RemoteVfs>>>> = LazyLock::new(Default::default);
static NEXT_CONN: AtomicU64 = AtomicU64::new(1);

fn registry() -> std::sync::MutexGuard<'static, HashMap<String, Arc<RemoteVfs>>> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

fn find_live(key: &str) -> Option<Arc<RemoteVfs>> {
    registry().get(key).filter(|v| !v.is_lost()).cloned()
}

/// 연결을 만들거나(같은 대상이 살아 있으면 공유해) 시작 경로와 함께 돌려준다.
pub fn connect(
    spec: &ConnectSpec,
    cfg: &RemoteConfig,
    cancel: &Cancel,
) -> Result<(Arc<RemoteVfs>, PathBuf), String> {
    connect_with(spec, cfg, cancel, None)
}

/// `connect`에 대화형 인증을 붙인다. `auth`가 없거나 `cfg.interactive_auth`가 꺼져 있으면 `connect`와 같다.
pub fn connect_with(
    spec: &ConnectSpec,
    cfg: &RemoteConfig,
    cancel: &Cancel,
    auth: Option<&askpass::Interactive>,
) -> Result<(Arc<RemoteVfs>, PathBuf), String> {
    spec.target
        .validate()
        .map_err(|_| crate::i18n::message(target::INVALID_TARGET).to_owned())?;
    // 다른 ssh 설정 파일을 쓰면 같은 별칭도 다른 서버일 수 있으므로 키에 포함한다.
    let key = format!(
        "{}|{}",
        spec.target.key(spec.identity.as_deref()),
        cfg.ssh_config
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    let (vfs, fresh) = match find_live(&key) {
        Some(v) => (v, false),
        None => {
            // 같은 대상을 동시에 다시 연결하는 두 요청이 서로의 세션을 닫지 않게 직렬화한다.
            // 대상(키)별로 잠가 서로 다른 서버에 접속하는 요청은 기다리지 않게 한다.
            static LOCKS: LazyLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> =
                LazyLock::new(Default::default);
            let lock = LOCKS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(key.clone())
                .or_default()
                .clone();
            let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(v) = find_live(&key) {
                (v, false)
            } else {
                let lost = registry().get(&key).cloned();
                let session = session::connect_with(
                    &spec.target,
                    spec.identity.as_deref(),
                    cfg,
                    cancel,
                    auth,
                )?;
                let home = match crate::vfs::Vfs::canonical(
                    &RemoteVfs::new(0, spec.target.clone(), key.clone(), session.clone()),
                    std::path::Path::new("."),
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        session.shutdown();
                        return Err(crate::localized!(
                            format,
                            "원격 홈 디렉터리를 확인할 수 없습니다: {}",
                            "Cannot determine remote home directory: {}",
                            crate::error::describe(&e)
                        ));
                    }
                };
                session.set_home(home);
                if cancel.is_cancelled() {
                    session.shutdown();
                    return Err(crate::i18n::pick("취소", "Cancel").into());
                }
                match lost {
                    // 끊긴 연결: 같은 `RemoteVfs`(같은 VFS ID)에 새 세션을 끼운다.
                    // 이 연결을 쓰는 패널과 진행 중 작업이 그대로 새 세션을 쓴다.
                    Some(old) => {
                        old.rebind(session);
                        (old, false)
                    }
                    None => {
                        let id = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
                        let vfs = Arc::new(RemoteVfs::new(
                            id,
                            spec.target.clone(),
                            key.clone(),
                            session,
                        ));
                        (vfs, true)
                    }
                }
            }
        }
    };
    let start = match &spec.target.path {
        Some(p) => crate::vfs::Vfs::canonical(&*vfs, p).unwrap_or_else(|_| p.clone()),
        None => crate::vfs::Vfs::home(&*vfs),
    };
    if cancel.is_cancelled() {
        if fresh {
            vfs.close()
        }
        return Err(crate::i18n::pick("취소", "Cancel").into());
    }
    if fresh {
        registry().insert(key, vfs.clone());
    }
    Ok((vfs, start))
}

/// 워커 스레드에서 접속하고 `Opened`로 결과를 돌려준다.
pub fn spawn_connect(
    tx: Sender<AppEvent>,
    panel: usize,
    spec: ConnectSpec,
    generation: u64,
    cfg: RemoteConfig,
    cancel: Cancel,
) {
    // 대화형 인증이 켜진 접속만 질문을 앱 이벤트로 받는다.
    let auth = (cfg!(unix) && cfg.interactive_auth).then(|| askpass::Interactive {
        prompter: Arc::new({
            let tx = tx.clone();
            move |req| {
                let _ = tx.send(AppEvent::AskPass(req));
            }
        }),
        program: None,
    });
    std::thread::spawn(move || {
        let result = connect_with(&spec, &cfg, &cancel, auth.as_ref()).map(|(v, path)| {
            // 연결이 끊기면 앱에 알린다(세션마다 한 번만 등록된다).
            let id = crate::vfs::Vfs::id(&*v);
            let notify = tx.clone();
            v.session().watch(move |reason| {
                let _ = notify.send(AppEvent::ConnLost {
                    id,
                    reason: reason.to_owned(),
                });
            });
            (VfsRef::new(v), path)
        });
        let _ = tx.send(AppEvent::Opened {
            panel,
            r#gen: generation,
            result,
            note: None,
        });
    });
}

/// 연결 번호(VFS ID)로 연결을 닫는다. 그 연결을 쓰던 요청은 연결 끊김 오류를 받는다.
pub fn disconnect(id: VfsId) {
    let found: Vec<Arc<RemoteVfs>> = {
        let mut reg = registry();
        let keys: Vec<String> = reg
            .iter()
            .filter(|(_, v)| crate::vfs::Vfs::id(&***v) == id)
            .map(|(k, _)| k.clone())
            .collect();
        keys.iter().filter_map(|k| reg.remove(k)).collect()
    };
    for v in found {
        v.close()
    }
}

/// 앱 종료 때 모든 ssh 자식을 정리한다.
pub fn close_all() {
    let all: Vec<_> = registry().drain().map(|(_, v)| v).collect();
    for v in all {
        v.close()
    }
}

/// ssh stderr(와 핸드셰이크 오류)를 사용자용 한국어 메시지로 바꾼다.
pub fn interpret_error(stderr: &str, target: &Target, err: &io::Error) -> String {
    interpret_error_in(stderr, target, err, false)
}
/// `interpret_error`와 같되, 대화형 인증 접속이면 인증 실패 문구가 달라진다.
pub fn interpret_error_in(
    stderr: &str,
    target: &Target,
    err: &io::Error,
    interactive: bool,
) -> String {
    let last = stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| truncate_end(&sanitize_display(l), 160, "…"))
        .unwrap_or_default();
    let with_detail = |msg: String| {
        if last.is_empty() {
            msg
        } else {
            format!("{msg} (ssh: {last})")
        }
    };
    let has = |p: &str| stderr.contains(p);
    if has("Permission denied") && interactive {
        with_detail(
            crate::i18n::pick(
                "인증에 실패했습니다: 입력한 암호/응답이 올바르지 않습니다",
                "Authentication failed. Incorrect password or response.",
            )
            .into(),
        )
    } else if cfg!(windows) && has("Permission denied") {
        with_detail(
            crate::i18n::pick(
                "Windows에서는 OpenSSH 키 또는 ssh-agent로 인증합니다. 등록된 키를 확인하세요.",
                "Windows requires an OpenSSH key or ssh-agent. Check the registered key.",
            )
            .into(),
        )
    } else if has("Permission denied") {
        with_detail(
            crate::i18n::pick("인증에 실패했습니다. 키가 에이전트에 등록되어 있는지(ssh-add) 확인하세요. 암호 입력은 [remote] interactive_auth = true로 켜세요.", "Authentication failed. Set interactive_auth = true under [remote] or check your SSH key (ssh-add, identity).").into(),
        )
    } else if has("Host key verification failed")
        || has("REMOTE HOST IDENTIFICATION HAS CHANGED")
        || has("host key for")
    {
        with_detail(crate::localized!(
            format,
            "호스트 키를 확인할 수 없습니다. 터미널에서 'ssh {}'으로 한 번 접속해 키를 등록하거나 변경 내용을 확인하세요",
            "Cannot verify host key. Run 'ssh {}' in a terminal to register or verify the key.",
            target.display()
        ))
    } else if has("Could not resolve hostname") {
        with_detail(crate::i18n::pick("호스트 이름을 찾을 수 없습니다", "Host not found").into())
    } else if has("Connection refused")
        || has("No route to host")
        || has("timed out")
        || has("Network is unreachable")
        || has("Connection closed by")
    {
        crate::localized!(
            format,
            "서버에 연결할 수 없습니다({last})",
            "Cannot connect to server ({last})"
        )
    } else if has("subsystem request failed") || (last.is_empty() && is_eof_like(err)) {
        with_detail(
            crate::i18n::pick(
                "원격 서버가 SFTP를 제공하지 않습니다",
                "Server does not support SFTP",
            )
            .into(),
        )
    } else if last.is_empty() {
        crate::localized!(
            format,
            "접속 실패: {}",
            "Connection failed: {}",
            crate::error::describe(err)
        )
    } else {
        crate::localized!(format, "접속 실패: {last}", "Connection failed: {last}")
    }
}
fn is_eof_like(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
    )
}
