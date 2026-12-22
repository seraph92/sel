"""cargo build 후 python3 tests/pty_sftp.py 실행.
사용자 권한 임시 sshd 를 띄우고 실제 PTY 에서 sel 로 접속/탐색/다운로드/F3/읽기 전용 거절/접속 취소/연결 끊기를 확인한다.
sshd 가 없으면 건너뜀을 출력하고 성공(0)으로 끝난다. 이 스크립트가 띄운 sshd 와 ssh 자식만 종료한다.
SEL_TEST_EXTERNAL_PAGER=1 로 실행하면 외부 뷰어와 임시 파일 정리도 검사한다.
화면은 아주 작은 VT 해석기(커서 이동과 글자 출력만)로 재구성해 글자 단위로 검사한다."""
import fcntl
import os
import re
import select
import shutil
import struct
import subprocess
import tempfile
import termios
import time
import unicodedata
import socket
import sys
from pathlib import Path

ROWS, COLS = 30, 110


class Screen:
    def __init__(self):
        self.grid = [[" "] * COLS for _ in range(ROWS)]
        self.r = self.c = 0
        self.rest = b""

    def feed(self, data: bytes):
        text = (self.rest + data).decode("utf-8", "ignore")
        self.rest = b""
        i = 0
        while i < len(text):
            ch = text[i]
            if ch == "\x1b":
                m = re.match(r"\x1b\[([0-9;?]*)([A-Za-z])", text[i:])
                if m:
                    args, cmd = m.group(1), m.group(2)
                    if cmd == "H":
                        a = [int(x) if x else 1 for x in args.split(";")] if args else [1, 1]
                        self.r, self.c = a[0] - 1, (a[1] if len(a) > 1 else 1) - 1
                    elif cmd == "J" and args in ("2", "3"):
                        self.grid = [[" "] * COLS for _ in range(ROWS)]
                    i += m.end()
                    continue
                m = re.match(r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)", text[i:])
                i += m.end() if m else 1
                continue
            i += 1
            if ch in "\r":
                self.c = 0
            elif ch == "\n":
                self.r = min(self.r + 1, ROWS - 1)
            elif ch >= " ":
                w = 2 if unicodedata.east_asian_width(ch) in "WF" else 1
                if self.r < ROWS and self.c < COLS:
                    # 두 칸 문자를 덮어쓰면 이전 문자의 뒷칸도 공백으로 복구한다.
                    if self.c + w < COLS and self.grid[self.r][self.c + w] == "":
                        self.grid[self.r][self.c + w] = " "
                    self.grid[self.r][self.c] = ch
                    if w == 2 and self.c + 1 < COLS:
                        self.grid[self.r][self.c + 1] = ""
                self.c += w

    def text(self):
        return "\n".join("".join(row) for row in self.grid)


class Session:
    def __init__(self, args, env):
        self.master, self.slave = os.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
        self.proc = subprocess.Popen(["target/debug/sel", *args], stdin=self.slave, stdout=self.slave,
                                     stderr=self.slave, env={**os.environ, "SEL_LANGUAGE":"ko", **env})
        self.screen = Screen()

    def pump(self, seconds=0.3):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if select.select([self.master], [], [], 0.05)[0]:
                self.screen.feed(os.read(self.master, 65536))

    def send(self, data: bytes, wait=0.4):
        time.sleep(0.08)
        os.write(self.master, data)
        self.pump(wait)

    def wait_for(self, needle, timeout=5):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            self.pump(0.1)
            if needle in self.screen.text():
                return
        raise AssertionError((needle, self.screen.text()))

    def close(self):
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait()
        os.close(self.master)
        os.close(self.slave)



SSHD = "/usr/sbin/sshd"
KEYGEN = "/usr/bin/ssh-keygen"


def sftp_server():
    for p in ("/usr/lib/openssh/sftp-server", "/usr/libexec/openssh/sftp-server", "/usr/libexec/sftp-server"):
        if os.path.exists(p):
            return p
    return "internal-sftp"


def start_sshd(d: Path):
    for k in ("host_key", "user_key"):
        subprocess.run([KEYGEN, "-q", "-t", "ed25519", "-N", "", "-f", str(d / k)], check=True)
    shutil.copy(d / "user_key.pub", d / "authorized_keys")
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
                (d / "ssh_config").write_text(
                    f"Host selhost\n  HostName 127.0.0.1\n  Port {port}\n  User {user}\n  IdentityFile {d}/user_key\n"
                    f"  IdentitiesOnly yes\n  UserKnownHostsFile {d}/known_hosts\n  GlobalKnownHostsFile /dev/null\n"
                    f"  StrictHostKeyChecking no\n  ConnectTimeout 5\n")
                return proc
            except OSError:
                time.sleep(0.05)
        proc.kill()
        proc.wait()
    return None


def children(pid: int):
    out = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True).stdout.split()
    return [int(x) for x in out]


def wait_gone(pid_list, timeout=3):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if not any(Path(f"/proc/{p}").exists() for p in pid_list):
            return True
        time.sleep(0.05)
    return False


def scenario(logs: list):
    root = Path(tempfile.mkdtemp(prefix="sel-pty-sftp-"))
    sshd = None
    try:
        if not (os.path.exists(SSHD) and os.path.exists(KEYGEN)):
            logs.append("skipped: sshd 또는 ssh-keygen 이 없습니다")
            return
        sshd = start_sshd(root)
        if sshd is None:
            logs.append("skipped: sshd 를 기동하지 못했습니다")
            return
        remote = root / "원격 폴더"
        (remote / "하위 폴더").mkdir(parents=True)
        (remote / "한글 파일.txt").write_text("원격 본문\n둘째 줄\n")
        (remote / "with space.txt").write_text("space\n")
        (remote / "하위 폴더" / "안쪽.txt").write_text("안쪽 본문\n")
        (remote / "링크").symlink_to("한글 파일.txt")
        dst = root / "내려받기"
        dst.mkdir()
        local = root / "로컬"
        local.mkdir()
        cfg = root / "config.toml"
        internal = os.environ.get("SEL_TEST_EXTERNAL_PAGER") != "1"
        cfg.write_text(f'[viewer]\ninternal={str(internal).lower()}\n[remote]\nssh_config = "{root}/ssh_config"\nconnect_timeout_secs = 5\n\n'
                       f'[[remote.bookmarks]]\nname = "임시 서버"\ntarget = "selhost"\npath = "{remote}"\n')
        state = root / "state"
        state.mkdir()
        viewed = root / "viewed.txt"
        pager = root / "pager.sh"
        pager.write_text(f'#!/bin/sh\ncp "$1" "{viewed}"\nls -ld "$(dirname "$1")" >> "{root}/stage-perm.txt"\necho "$1" > "{root}/stage-path.txt"\n')
        pager.chmod(0o755)
        cwd_file = root / "cwd.txt"
        s = Session(["--keys", "classic", "--config", str(cfg), "--cwd-file", str(cwd_file), str(local), str(dst)],
                    {"XDG_STATE_HOME": str(state), "PAGER": str(pager), "TERM": "xterm-256color"})
        try:
            s.wait_for("classic")
            # Ctrl+K: 접속 대화상자와 즐겨찾기
            s.send(b"\x0b", 0.5)
            s.wait_for("임시 서버")
            assert "연결" in s.screen.text()
            logs.append("Ctrl+K: 접속 대화상자에 즐겨찾기 '임시 서버' 표시")
            s.send(b"\r", 0.3)
            s.wait_for("[SFTP]", timeout=15)
            s.pump(0.5)
            screen = s.screen.text()
            top = screen.split("\n")[0]
            assert "selhost:" in top and "원격 폴더" in top and "[SFTP]" in top, top
            for expected in ("하위 폴더", "한글 파일.txt", "with space.txt", "링크"):
                assert expected in screen, (expected, screen)
            ssh_pids = children(s.proc.pid)
            assert len(ssh_pids) == 1, ssh_pids
            logs.append(f"접속: 제목 '{top[:60].strip()}', 배지 [SFTP], 목록(한글/공백/링크) 확인, ssh 자식 1개")
            # 하위 폴더 진입 → F3 → 돌아오기
            s.send(b"\x1b[B", 0.2)
            s.send(b"\r", 0.8)
            s.wait_for("안쪽.txt")
            assert "하위 폴더" in s.screen.text().split("\n")[0]
            s.send(b"\x1b[B", 0.3)
            s.send(b"\x1bOR", 1.5)  # F3
            if internal:
                s.wait_for("안쪽 본문")
                assert "UTF-8" in s.screen.text()
                assert not viewed.exists()
                s.send(b"q")
                s.wait_for("[SFTP]")
                logs.append("F3 내장 뷰어 본문과 패널 복귀 확인")
            else:
                end = time.monotonic() + 8
                while not viewed.exists() and time.monotonic() < end:
                    s.pump(0.2)
                assert viewed.read_text() == "안쪽 본문\n", viewed.read_text() if viewed.exists() else "뷰어 미실행"
                staged = Path((root / "stage-path.txt").read_text().strip())
                assert "drwx------" in (root / "stage-perm.txt").read_text()
                s.pump(0.8)
                assert not staged.exists() and not staged.parent.exists(), "뷰어 종료 후 임시 디렉터리가 남았습니다"
                logs.append("이동 + F3: 원격 파일이 임시로 내려져 뷰어가 본문을 받음, 0700 임시 디렉터리는 종료 후 삭제")
            s.send(b"\x1b[H", 0.2)
            s.send(b"\r", 0.8)  # '..' 로 상위
            s.wait_for("한글 파일.txt")
            # 다운로드: 한글 파일.txt (커서: .. / 하위 폴더 / with space / 한글)
            for _ in range(3):
                s.send(b"\x1b[B", 0.2)
            s.send(b"\x1b[15~", 0.6)  # F5
            s.send(b"\r", 0.5)  # 대상 확인
            s.send(b"\r", 1.5)  # 복사 확인
            end = time.monotonic() + 8
            while not (dst / "한글 파일.txt").exists() and time.monotonic() < end:
                s.pump(0.2)
            assert (dst / "한글 파일.txt").read_text() == "원격 본문\n둘째 줄\n", list(dst.iterdir())
            assert [p.name for p in dst.iterdir()] == ["한글 파일.txt"], list(dst.iterdir())
            logs.append("F5 다운로드: 한글 이름 파일이 내용 그대로 대상 폴더에 생김(.sel-part 잔재 없음)")
            # B4: 쓰기가 켜졌으므로 삭제/새 폴더는 대화상자가 열리고 Esc로 닫으면 원격 파일은 그대로다
            for key in (b"\x1b[19~", b"\x1b[18~"):  # F8, F7
                s.send(key, 0.5)
                assert "읽기 전용 연결입니다" not in s.screen.text(), s.screen.text()
                s.send(b"\x1b", 0.4)
                s.pump(0.2)
            assert (remote / "한글 파일.txt").exists()
            logs.append("F8/F7: 대화상자가 열리고 Esc로 취소, 원격 파일 불변(deviations #22)")
            # 연결 끊기: 팔레트
            s.send(b"\x1b[20~", 0.4)  # F9
            s.send("Disconnect".encode(), 0.3)
            s.send(b"\r", 0.8)
            s.pump(0.5)
            top = s.screen.text().split("\n")[0]
            assert "[SFTP]" not in top and "로컬" in top, top
            assert wait_gone(ssh_pids), "연결 끊기 뒤에도 ssh 가 남아 있습니다"
            assert children(s.proc.pid) == []
            logs.append("Disconnect: 패널이 마지막 로컬 위치로 복귀, ssh 자식 종료 확인")
            # cd sftp:// 로 접속한 채 종료하면 ssh 가 남지 않는다
            # 경로에 공백이 있으면 기존 cd 규칙대로 따옴표가 필요하다.
            s.send(f'cd "sftp://selhost{remote}"\r'.encode(), 0.5)
            s.wait_for("[SFTP]", timeout=15)
            ssh2 = children(s.proc.pid)
            assert len(ssh2) == 1, ssh2
            logs.append("cd sftp://selhost/경로: 접속 성공")
            s.send(b"\x1b0", 0.6)
            assert s.proc.wait(timeout=5) == 0
            assert wait_gone(ssh2), "종료 뒤에도 ssh 가 남아 있습니다"
            assert cwd_file.read_bytes() == str(local).encode(), cwd_file.read_bytes()
            logs.append("종료: ssh 자식 정리, --cwd-file = 마지막 로컬 위치")
        finally:
            s.close()
        # 접속 취소(Esc): 응답 없는 주소
        s = Session(["--keys", "classic", "--config", str(cfg), str(local), str(dst)],
                    {"XDG_STATE_HOME": str(state), "TERM": "xterm-256color"})
        try:
            s.wait_for("classic")
            s.send(b"cd sftp://10.255.255.1\r", 0.8)
            screen = s.screen.text()
            started = time.monotonic()
            if "접속 중" in screen:
                kids = children(s.proc.pid)
                s.send(b"\x1b", 0.3)
                took = time.monotonic() - started
                assert "접속 중" not in s.screen.text(), s.screen.text()
                assert wait_gone(kids, 1), "취소 뒤 ssh 가 남았습니다"
                logs.append(f"접속 중 Esc: 취소됨, ssh 종료 확인")
            else:
                logs.append("접속 중 Esc: 네트워크가 즉시 실패해 취소 경로는 건너뜀")
            s.send(b"\x1b0", 0.6)
        finally:
            s.close()
        # 잘못된 대상은 ssh 를 띄우지 않는다
        s = Session(["--keys", "classic", "--config", str(cfg), str(local), str(dst)],
                    {"XDG_STATE_HOME": str(state), "TERM": "xterm-256color"})
        try:
            s.wait_for("classic")
            s.send(b"cd sftp://-oProxyCommand=touch@host\r", 0.6)
            assert "접속 대상 형식이 올바르지 않습니다" in s.screen.text(), s.screen.text()
            assert children(s.proc.pid) == []
            logs.append("잘못된 대상(-oProxyCommand…): 형식 오류 안내, ssh 미실행")
            s.send(b"\x1b0", 0.6)
        finally:
            s.close()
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
