"""cargo build 후 python3 tests/pty_sftp_auth.py 실행.
실제 PTY 에서 sel 로 SSH 대화형 인증(SSH_ASKPASS 브리지)을 확인한다. 이 환경에서는 계정 암호 인증을 쓸 수 없어
패스프레이즈가 걸린 키로 검증한다(시험 값은 가짜). 확인 항목: 올바른 패스프레이즈 접속, 마스킹 화면, 틀린 3회 실패 문구,
Esc 취소와 자식·소켓 정리, 호스트 키 yes/no, 설정이 꺼져 있을 때 기존 동작, 암호가 화면·명령줄·환경·파일 어디에도 없음.
sshd 가 없으면 건너뜀을 출력하고 성공(0)으로 끝난다. 이 스크립트가 띄운 sshd 와 ssh 자식만 종료한다."""
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_sftp import KEYGEN, SSHD, Session, children, sftp_server, wait_gone  # noqa: E402
import socket  # noqa: E402

# 실행 때마다 만든 가짜 값(소스·명령줄에 값이 남지 않게 한다).
PASS = "pty-Fake-" + os.urandom(6).hex()
WRONG = "pty-Wrong-" + os.urandom(6).hex()


def bridge_dirs():
    bases = {os.environ.get("XDG_RUNTIME_DIR") or "", tempfile.gettempdir()}
    out = []
    for b in bases:
        if b and os.path.isdir(b):
            out += [str(Path(b) / n) for n in os.listdir(b) if n.startswith("sel-askpass-")]
    return out


def traces(needle: str, dirs):
    b = needle.encode()
    hits = []
    for pid in filter(str.isdigit, os.listdir("/proc")):
        for f in ("cmdline", "environ"):
            try:
                if b in Path(f"/proc/{pid}/{f}").read_bytes():
                    hits.append(f"/proc/{pid}/{f}")
            except OSError:
                pass
    for d in dirs:
        for p in Path(d).rglob("*"):
            try:
                if p.is_file() and b in p.read_bytes():
                    hits.append(str(p))
            except OSError:
                pass
    return hits


def ssh_children(pid):
    return children(pid)


def start_sshd(d: Path):
    subprocess.run([KEYGEN, "-q", "-t", "ed25519", "-N", "", "-f", str(d / "host_key")], check=True)
    subprocess.run([KEYGEN, "-q", "-t", "ed25519", "-N", PASS, "-f", str(d / "pass_key")], check=True)
    shutil.copy(d / "pass_key.pub", d / "authorized_keys")
    user = os.environ.get("USER") or subprocess.run(["id", "-un"], capture_output=True, text=True).stdout.strip()
    for _ in range(5):
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        (d / "sshd_config").write_text(
            f"Port {port}\nListenAddress 127.0.0.1\nHostKey {d}/host_key\nPidFile {d}/sshd.pid\n"
            f"AuthorizedKeysFile {d}/authorized_keys\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n"
            f"PubkeyAuthentication yes\nUsePAM no\nStrictModes no\nLogLevel ERROR\nSubsystem sftp {sftp_server()}\n")
        proc = subprocess.Popen([SSHD, "-D", "-e", "-f", str(d / "sshd_config")], stdin=subprocess.DEVNULL,
                                stdout=subprocess.DEVNULL, stderr=open(d / "sshd.log", "w"))
        end = time.monotonic() + 5
        while time.monotonic() < end and proc.poll() is None:
            try:
                socket.create_connection(("127.0.0.1", port), timeout=0.2).close()
                (d / "known_hosts_none").write_text("")
                (d / "known_hosts_ask").write_text("")

                def host(alias, strict, hosts):
                    return (f"Host {alias}\n  HostName 127.0.0.1\n  Port {port}\n  User {user}\n"
                            f"  IdentityFile {d}/pass_key\n  IdentitiesOnly yes\n  IdentityAgent none\n"
                            f"  UserKnownHostsFile {d}/{hosts}\n  GlobalKnownHostsFile /dev/null\n"
                            f"  StrictHostKeyChecking {strict}\n  ConnectTimeout 5\n")
                (d / "ssh_config").write_text(host("selpass", "no", "known_hosts_none") + "\n" +
                                              host("selask", "ask", "known_hosts_ask"))
                return proc
            except OSError:
                time.sleep(0.05)
        proc.kill()
        proc.wait()
    return None


def scenario(logs: list):
    root = Path(tempfile.mkdtemp(prefix="sel-pty-auth-"))
    sshd = None
    try:
        if not (os.path.exists(SSHD) and os.path.exists(KEYGEN)):
            logs.append("skipped: sshd 또는 ssh-keygen 이 없습니다")
            return
        sshd = start_sshd(root)
        if sshd is None:
            logs.append("skipped: sshd 를 기동하지 못했습니다")
            return
        local = root / "로컬"
        local.mkdir()
        home = root / "home"
        home.mkdir()
        state = root / "state"
        state.mkdir()

        def config(interactive: bool):
            cfg = root / f"config-{int(interactive)}.toml"
            cfg.write_text(f'[remote]\nssh_config = "{root}/ssh_config"\nconnect_timeout_secs = 5\n'
                           + ("" if interactive else "interactive_auth = false\n"))
            return cfg

        def sel(interactive: bool):
            return Session(["--keys", "classic", "--config", str(config(interactive)), str(local), str(local)],
                           {"XDG_STATE_HOME": str(state), "HOME": str(home), "TERM": "xterm-256color"})

        def connect(s, alias):
            s.send(f"cd sftp://{alias}\r".encode(), 0.5)

        # 1. 올바른 패스프레이즈
        s = sel(True)
        try:
            s.wait_for("classic")
            connect(s, "selpass")
            s.wait_for("passphrase", timeout=10)
            screen = s.screen.text()
            assert "인증 대기" in screen and "원격 인증" in screen, screen
            s.send(PASS.encode(), 0.5)
            screen = s.screen.text()
            assert "●" * len(PASS) in screen, screen
            assert PASS not in screen and PASS[:6] not in screen, "화면에 입력 글자가 보입니다"
            s.send(b"\r", 0.3)
            s.wait_for("[SFTP]", timeout=15)
            assert PASS not in s.screen.text()
            kids = ssh_children(s.proc.pid)
            assert len(kids) == 1, kids
            assert bridge_dirs() == [], bridge_dirs()
            hits = traces(PASS, [root, tempfile.gettempdir()])
            # 이 스크립트 자신의 소스에는 값이 있으나 임시 위치가 아니다.
            assert hits == [], hits
            logs.append("올바른 패스프레이즈: 접속 성공, 입력 중 화면은 ●만 표시, 접속 뒤 소켓 디렉터리 없음")
            logs.append("흔적 검사: 모든 /proc/*/cmdline·environ 과 임시 디렉터리·상태 폴더 파일에서 패스프레이즈 0건")
            s.send(b"\x1b0", 0.8)
            assert s.proc.wait(timeout=5) == 0
            assert wait_gone(kids)
            hist = list(state.rglob("*"))
            assert all(PASS.encode() not in p.read_bytes() for p in hist if p.is_file())
        finally:
            s.close()
        # 2. 틀린 패스프레이즈 3회
        s = sel(True)
        try:
            s.wait_for("classic")
            connect(s, "selpass")
            for _ in range(3):
                s.wait_for("passphrase", timeout=10)
                s.send(WRONG.encode(), 0.3)
                s.send(b"\r", 0.6)
            s.pump(1.0)
            screen = s.screen.text()
            assert "인증에 실패했습니다: 입력한 암호/응답이 올바르지 않습니다" in screen, screen
            assert WRONG not in screen
            assert "원격 인증" not in screen
            assert ssh_children(s.proc.pid) == [] and bridge_dirs() == []
            logs.append("틀린 3회: '인증에 실패했습니다: 입력한 암호/응답이 올바르지 않습니다' 표시, 자식·소켓 없음")
            assert traces(WRONG, [root, tempfile.gettempdir()]) == []
            s.send(b"\x1b0", 0.6)
        finally:
            s.close()
        # 3. Esc 취소
        s = sel(True)
        try:
            s.wait_for("classic")
            connect(s, "selpass")
            s.wait_for("passphrase", timeout=10)
            kids = ssh_children(s.proc.pid)
            s.send(b"abc", 0.2)
            s.send(b"\x1b", 0.8)
            screen = s.screen.text()
            assert "원격 인증" not in screen and "[SFTP]" not in screen.split("\n")[0], screen
            assert wait_gone(kids, 3), "취소 뒤 ssh 가 남았습니다"
            assert bridge_dirs() == []
            logs.append("Esc 취소: 대화상자 닫힘, ssh 자식·소켓 디렉터리 정리")
            s.send(b"\x1b0", 0.6)
        finally:
            s.close()
        # 4. 설정이 꺼져 있으면 기존 동작
        s = sel(False)
        try:
            s.wait_for("classic")
            connect(s, "selpass")
            s.pump(2.0)
            screen = s.screen.text()
            assert "원격 인증" not in screen, screen
            assert "인증에 실패했습니다" in screen and "입력한 암호/응답" not in screen, screen
            assert bridge_dirs() == []
            logs.append("interactive_auth=false: 대화상자 없이 기존 BatchMode 인증 실패 안내")
            s.send(b"\x1b0", 0.6)
        finally:
            s.close()
        # 5. 호스트 키 yes/no
        s = sel(True)
        try:
            s.wait_for("classic")
            connect(s, "selask")
            s.wait_for("yes/no", timeout=10)
            screen = s.screen.text()
            assert "fingerprint" in screen and "[아니오]" in screen, screen
            s.send(b"n", 0.8)
            s.pump(1.0)
            assert "호스트 키를 확인할 수 없습니다" in s.screen.text(), s.screen.text()
            assert (root / "known_hosts_ask").read_text() == "", "자동 수락 금지"
            connect(s, "selask")
            s.wait_for("yes/no", timeout=10)
            s.send(b"y", 0.8)
            s.wait_for("passphrase", timeout=10)
            s.send(PASS.encode() + b"\r", 0.5)
            s.wait_for("[SFTP]", timeout=15)
            assert "ssh-ed25519" in (root / "known_hosts_ask").read_text()
            kids = ssh_children(s.proc.pid)
            logs.append("호스트 키: n → 실패·미등록, y → 등록 후 패스프레이즈 접속")
            s.send(b"\x1b0", 0.8)
            assert s.proc.wait(timeout=5) == 0
            assert wait_gone(kids)
        finally:
            s.close()
        assert traces(PASS, [root, tempfile.gettempdir()]) == []
        assert bridge_dirs() == []
    finally:
        if sshd is not None and sshd.poll() is None:
            sshd.kill()  # 이 스크립트가 띄운 sshd 만 종료한다
            sshd.wait()
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    logs = []
    scenario(logs)
    print("\n".join(logs))
    print("OK")
