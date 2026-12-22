//! 통합 시험용 임시 sshd 하네스. 사용자 권한으로 임시 디렉터리에서 기동하고, 끝나면 자기가 띄운 PID만 종료한다.
//! 필요한 프로그램이 없으면 `Sshd::start`가 `None`을 돌려주며 건너뛴 이유를 stderr에 남긴다.
#![allow(dead_code)]
use std::{
    fs,
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

const SSHD: &str = "/usr/sbin/sshd";
const KEYGEN: &str = "/usr/bin/ssh-keygen";

pub struct Sshd {
    pub dir: TempDir,
    child: Child,
    pub port: u16,
    /// 클라이언트용 ssh_config(`[remote] ssh_config`로 주입).
    pub config: PathBuf,
    pub user: String,
}

fn keygen(path: &Path) -> bool {
    Command::new(KEYGEN)
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "sel-test", "-f"])
        .arg(path)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn sftp_server() -> String {
    [
        "/usr/lib/openssh/sftp-server",
        "/usr/libexec/openssh/sftp-server",
        "/usr/libexec/sftp-server",
    ]
    .into_iter()
    .find(|p| Path::new(p).exists())
    .unwrap_or("internal-sftp")
    .to_owned()
}

/// 포트를 고른 뒤 sshd 가 바인드하기까지 사이에 같은 프로세스의 다른 테스트가 같은 포트를 받아
/// 서로의 sshd 를 자기 것으로 오인하는 경쟁을 막는다. 이미 배정한 포트는 다시 주지 않는다.
fn free_port() -> u16 {
    use std::{collections::HashSet, sync::Mutex};
    static USED: Mutex<Option<HashSet<u16>>> = Mutex::new(None);
    let mut used = USED.lock().unwrap_or_else(|e| e.into_inner());
    let used = used.get_or_insert_with(HashSet::new);
    loop {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        if used.insert(port) {
            return port;
        }
    }
}

pub fn skip(reason: &str) {
    eprintln!("skipped: {reason}");
}

impl Sshd {
    /// `subsystem`이 거짓이면 SFTP 서브시스템 없이 기동한다.
    pub fn start_with(subsystem: bool) -> Option<Self> {
        if !Path::new(SSHD).exists() || !Path::new(KEYGEN).exists() {
            skip("sshd 또는 ssh-keygen이 없습니다");
            return None;
        }
        if Command::new("ssh").arg("-V").output().is_err() {
            skip("ssh 클라이언트가 없습니다");
            return None;
        }
        let dir = tempfile::tempdir().ok()?;
        let d = dir.path();
        for key in ["host_key", "user_key", "other_key", "other_host_key"] {
            if !keygen(&d.join(key)) {
                skip("ssh-keygen 실패");
                return None;
            }
        }
        fs::copy(d.join("user_key.pub"), d.join("authorized_keys")).ok()?;
        let user = std::env::var("USER")
            .ok()
            .filter(|u| !u.is_empty())
            .or_else(|| {
                Command::new("id")
                    .arg("-un")
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            })?;
        for attempt in 0..5 {
            let port = free_port();
            let sub = if subsystem {
                format!("Subsystem sftp {}", sftp_server())
            } else {
                String::new()
            };
            let cfg = format!(
                "Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/host_key\nPidFile {d}/sshd.pid\n\
                 AuthorizedKeysFile {d}/authorized_keys\nPasswordAuthentication no\n\
                 KbdInteractiveAuthentication no\nPubkeyAuthentication yes\nUsePAM no\nStrictModes no\n\
                 LogLevel ERROR\n{sub}\n",
                d = d.display()
            );
            fs::write(d.join("sshd_config"), cfg).ok()?;
            let log = fs::File::create(d.join("sshd.log")).ok()?;
            let mut child = Command::new(SSHD)
                .args(["-D", "-e", "-f"])
                .arg(d.join("sshd_config"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(log)
                .spawn()
                .ok()?;
            let until = Instant::now() + Duration::from_secs(5);
            let mut ready = false;
            while Instant::now() < until {
                if child.try_wait().ok().flatten().is_some() {
                    break;
                }
                if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    ready = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            if !ready {
                let _ = child.kill();
                let _ = child.wait();
                if attempt == 4 {
                    skip(&format!(
                        "sshd를 기동하지 못했습니다: {}",
                        fs::read_to_string(d.join("sshd.log")).unwrap_or_default()
                    ));
                }
                continue;
            }
            let pubkey = |name: &str| {
                fs::read_to_string(d.join(format!("{name}.pub")))
                    .unwrap_or_default()
                    .split_whitespace()
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            // 다른 호스트 키를 이 주소의 키로 등록해 두면 호스트 키 불일치가 된다.
            fs::write(
                d.join("known_hosts_wrong"),
                format!("[127.0.0.1]:{port} {}\n", pubkey("other_host_key")),
            )
            .ok()?;
            fs::write(d.join("known_hosts_empty"), "").ok()?;
            // 엄격 검사용은 다른 별칭이 호스트 키를 추가하지 못하게 따로 둔다.
            fs::write(d.join("known_hosts_unknown"), "").ok()?;
            let common = |alias: &str, host: &str, key: &str, strict: &str, hosts: &str| {
                format!(
                    "Host {alias}\n  HostName {host}\n  Port {port}\n  User {user}\n  IdentityFile {d}/{key}\n  \
                     IdentitiesOnly yes\n  UserKnownHostsFile {d}/{hosts}\n  GlobalKnownHostsFile /dev/null\n  \
                     StrictHostKeyChecking {strict}\n  ConnectTimeout 5\n",
                    d = d.display(),
                )
            };
            let client = [
                common(
                    "selhost",
                    "127.0.0.1",
                    "user_key",
                    "no",
                    "known_hosts_empty",
                ),
                common(
                    "selbadkey",
                    "127.0.0.1",
                    "other_key",
                    "no",
                    "known_hosts_empty",
                ),
                common(
                    "selwrongkey",
                    "127.0.0.1",
                    "user_key",
                    "yes",
                    "known_hosts_wrong",
                ),
                common(
                    "selunknown",
                    "127.0.0.1",
                    "user_key",
                    "yes",
                    "known_hosts_unknown",
                ),
                common(
                    "selnohost",
                    "no-such-host.invalid",
                    "user_key",
                    "no",
                    "known_hosts_empty",
                ),
                common(
                    "selclosed",
                    "127.0.0.1",
                    "user_key",
                    "no",
                    "known_hosts_empty",
                )
                .replace(&format!("Port {port}"), &format!("Port {}", free_port())),
            ]
            .join("\n");
            let config = d.join("ssh_config");
            fs::write(&config, client).ok()?;
            return Some(Self {
                dir,
                child,
                port,
                config,
                user,
            });
        }
        None
    }
    pub fn start() -> Option<Self> {
        Self::start_with(true)
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    /// 이 sshd를 가리키는 `[remote]` 설정.
    pub fn remote_config(&self) -> sel::config::RemoteConfig {
        sel::config::RemoteConfig {
            ssh_config: Some(self.config.clone()),
            connect_timeout_secs: 5,
            request_timeout_secs: 20,
            ..Default::default()
        }
    }
}
impl Drop for Sshd {
    fn drop(&mut self) {
        // 자기가 띄운 sshd만 종료한다.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
