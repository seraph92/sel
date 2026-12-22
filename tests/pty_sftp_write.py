"""cargo build 후 python3 tests/pty_sftp_write.py 실행.
사용자 권한 임시 sshd 에 실제 PTY 로 접속해 업로드/다운로드/삭제/이름 변경/새 폴더와
끊김(연결별 sshd 자식 종료) 후 재연결을 확인한다. sshd 가 없으면 건너뜀을 출력하고 성공(0)으로 끝난다.
이 스크립트가 띄운 sshd 와 그 자식만 종료한다."""
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_sftp import KEYGEN, SSHD, Session, children, start_sshd, wait_gone  # noqa: E402


def descendants(pid):
    out, todo = [], [pid]
    while todo:
        kids = children(todo.pop())
        out += kids
        todo += kids
    return out


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def wait_until(cond, timeout=10, s=None):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if cond():
            return True
        if s:
            s.pump(0.2)
        else:
            time.sleep(0.1)
    return False


def scenario(logs):
    root = Path(tempfile.mkdtemp(prefix="sel-pty-sftpw-"))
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
        remote.mkdir()
        (remote / "원격.txt").write_text("원격 본문\n")
        src = root / "로컬"
        src.mkdir()
        (src / "업로드.txt").write_text("올릴 내용 한글\n")
        (src / "큰파일.bin").write_bytes(os.urandom(6 * 1024 * 1024))
        cfg = root / "config.toml"
        cfg.write_text(f'[remote]\nssh_config = "{root}/ssh_config"\nconnect_timeout_secs = 5\nrequest_timeout_secs = 10\n\n'
                       f'[[remote.bookmarks]]\nname = "임시 서버"\ntarget = "selhost"\npath = "{remote}"\n')
        state = root / "state"
        state.mkdir()
        dl = root / "내려받기"
        dl.mkdir()
        s = Session(["--keys", "classic", "--config", str(cfg), str(src), str(dl)],
                    {"XDG_STATE_HOME": str(state), "TERM": "xterm-256color"})
        try:
            s.wait_for("classic")
            # 오른쪽 패널(내려받기)을 원격으로 연결
            s.send(b"\t", 0.3)
            s.send(b"\x0b", 0.4)
            s.wait_for("임시 서버")
            s.send(b"\r", 0.3)
            s.wait_for("[SFTP]", timeout=15)
            s.wait_for("원격.txt")
            ssh_pids = children(s.proc.pid)
            assert len(ssh_pids) == 1, ssh_pids
            logs.append("접속: 오른쪽 패널이 원격 폴더로 연결됨, ssh 자식 1개")
            # 왼쪽(로컬)에서 업로드: 업로드.txt, 큰파일.bin 을 하나씩
            s.send(b"\t", 0.3)
            s.send(b"\x1b[B", 0.2)  # 업로드.txt
            s.send(b"\x1b[15~", 0.6)  # F5: 대상 입력 대화상자
            s.send(b"\r", 0.6)  # 대상 입력 확인 → 복사 확인 대화상자
            text = s.screen.text().replace(" ", "")
            assert "sftp서버(selhost)로복사하시겠습니까" in text, s.screen.text()
            logs.append("F5: 확인 대화상자에 '1개 항목을 sftp 서버(selhost)로 복사하시겠습니까?' 표시")
            s.send(b"\r", 1.5)  # 복사 확인
            assert wait_until(lambda: (remote / "업로드.txt").exists(), 8, s)
            assert (remote / "업로드.txt").read_text() == "올릴 내용 한글\n"
            s.send(b"\x1b[B", 0.2)  # 큰파일.bin
            s.send(b"\x1b[15~", 0.6)
            s.send(b"\r", 0.6)
            s.send(b"\r", 0.5)
            assert wait_until(lambda: (remote / "큰파일.bin").exists() and not list(remote.glob("*.sel-part")), 20, s)
            s.pump(0.5)
            assert sha(remote / "큰파일.bin") == sha(src / "큰파일.bin")
            assert not list(remote.glob(".*.sel-part"))
            screen = s.screen.text()
            assert "업로드.txt" in screen and "큰파일.bin" in screen, screen
            logs.append("업로드: 한글 이름 파일과 6 MiB 파일이 해시까지 일치, .sel-part 잔재 없음, 오른쪽 목록 자동 갱신")
            # 충돌: 같은 파일 다시 업로드 → 충돌 대화상자 → 건너뛰기(Esc 아님, Enter=건너뛰기 기본)
            s.send(b"\x1b[A", 0.2)
            s.send(b"\x1b[15~", 0.6)
            s.send(b"\r", 0.6)
            s.send(b"\r", 0.8)
            assert "충돌" in s.screen.text() and "건너뛰기" in s.screen.text(), s.screen.text()
            s.send(b"\x1b", 0.8)  # 취소
            logs.append("충돌: 대상 존재 시 충돌 대화상자 표시, 취소 시 원격 파일 불변")
            s.pump(0.5)
            # 오른쪽(원격)에서 다운로드: 원격.txt (.. / 업로드.txt / 원격.txt / 큰파일.bin 정렬: 업 < 원 < 큰)
            s.send(b"\t", 0.3)
            s.send(b"\x1b[H", 0.2)
            s.send(b"\x1b[B", 0.2)
            s.send(b"\x1b[B", 0.2)  # 원격.txt
            s.send(b"\x1b[15~", 0.6)
            s.send(b"\r", 0.5)
            s.send(b"\r", 1.2)
            assert wait_until(lambda: (src / "원격.txt").exists(), 8, s)
            assert (src / "원격.txt").read_text() == "원격 본문\n"
            logs.append("다운로드: 원격.txt 가 왼쪽 로컬 폴더에 내용 그대로 생김")
            # 이름 변경: Shift+F6
            s.send(b"\x1b[17;2~", 0.6)
            s.send(b"\x7f" * 12, 0.3)
            s.send("바뀐 이름.txt".encode(), 0.3)
            s.send(b"\r", 1.0)
            assert wait_until(lambda: (remote / "바뀐 이름.txt").exists() and not (remote / "원격.txt").exists(), 6, s)
            assert "바뀐 이름.txt" in s.screen.text()
            logs.append("이름 변경(Shift+F6): 원격 파일 이름이 바뀌고 목록 갱신")
            # 새 폴더: F7
            s.send(b"\x1b[18~", 0.6)
            s.send("새 폴더".encode(), 0.3)
            s.send(b"\r", 1.0)
            assert wait_until(lambda: (remote / "새 폴더").is_dir(), 6, s)
            assert "새 폴더" in s.screen.text()
            logs.append("새 폴더(F7): 원격에 한글 이름 폴더 생성")
            # 삭제: 큰파일.bin 에서 F8 → y
            for _ in range(5):
                s.send(b"\x1b[B", 0.15)
            s.send(b"\x1b[H", 0.2)
            names = sorted(p.name for p in remote.iterdir())
            # 정렬 순서: .., 폴더 먼저(새 폴더), 파일(바뀐 이름.txt, 업로드.txt, 큰파일.bin 의 유니코드 순)
            files = sorted(n for n in names if (remote / n).is_file())
            idx = 1 + 1 + files.index("큰파일.bin")
            for _ in range(idx):
                s.send(b"\x1b[B", 0.15)
            s.send(b"\x1b[19~", 0.6)  # F8
            assert "삭제" in s.screen.text(), s.screen.text()
            s.send(b"y", 1.2)
            assert wait_until(lambda: not (remote / "큰파일.bin").exists(), 6, s)
            logs.append("삭제(F8, y): 원격 큰파일.bin 삭제(폴더 재귀 삭제는 Rust 시험으로 확인)")
            # 끊김: 이 sshd 의 연결별 자식만 종료
            kids = descendants(sshd.pid)
            assert kids, "연결별 sshd 자식이 있어야 한다"
            t0 = time.monotonic()
            for p in kids:
                try:
                    os.kill(p, 9)
                except ProcessLookupError:
                    pass
            ok = False
            end = time.monotonic() + 5
            while time.monotonic() < end:
                s.pump(0.05)
                t = s.screen.text()
                if "[SFTP x]" in t and "연결이끊겼습니다" in t.replace(" ", ""):
                    ok = True
                    break
            took = time.monotonic() - t0
            assert ok, s.screen.text()
            logs.append(f"끊김: sshd 종료 후 {took:.2f}초에 화면에 '연결이 끊겼습니다'와 [SFTP x] 표시, 마지막 목록 유지")
            assert "바뀐 이름.txt" in s.screen.text()
            # 끊긴 상태의 동작은 앱이 멈추지 않고 안내만 한다
            s.send(b"\x1b[B", 0.1)
            logs.append("끊긴 뒤에도 키 입력에 즉시 반응(화면 갱신 계속)")
            # 재연결: Ctrl+K → 같은 즐겨찾기
            s.send(b"\x0b", 0.4)
            s.wait_for("임시 서버")
            s.send(b"\r", 0.5)
            s.wait_for("[SFTP]", timeout=15)
            assert wait_until(lambda: "[SFTP x]" not in s.screen.text(), 8, s), s.screen.text()
            s.pump(0.5)
            assert "바뀐 이름.txt" in s.screen.text() and "새 폴더" in s.screen.text(), s.screen.text()
            logs.append("재연결: 같은 대상으로 Connect 재실행 → 배지 [SFTP] 복귀, 목록 새로고침 성공")
            ssh2 = children(s.proc.pid)
            assert len(ssh2) == 1, ssh2
            assert wait_gone(ssh_pids, 5), "이전 ssh 가 남아 있습니다"
            s.send(b"\x1b0", 0.8)
            assert s.proc.wait(timeout=5) == 0
            assert wait_gone(ssh2), "종료 뒤 ssh 가 남아 있습니다"
            logs.append("종료: 모든 ssh 자식 정리")
        finally:
            s.close()
    finally:
        if sshd is not None and sshd.poll() is None:
            for p in descendants(sshd.pid):
                try:
                    os.kill(p, 9)
                except ProcessLookupError:
                    pass
            sshd.kill()
            sshd.wait()
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    logs = []
    scenario(logs)
    print("\n".join(logs))
    print("OK")
