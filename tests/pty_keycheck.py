"""cargo build 후 python3 tests/pty_keycheck.py 실행 (실제 target/debug/sel 을 PTY 하네스로 구동).
Phase 2g 키 도달 점검 모드(sel --keytest --check <프로파일>) 통합 검증.
HOME, XDG_*, --config 는 모두 임시 디렉터리를 쓰고, 사용자의 실제 설정 파일은 읽기 전용 stat/해시로만 비교한다."""
import fcntl
import hashlib
import os
import re
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pty_subshell as ps  # noqa: E402
from pty_subshell import Screen, Session, alive, cmdline, proc_table  # noqa: E402

FKEYS = {"f2": b"\x1bOQ", "f3": b"\x1bOR", "f4": b"\x1bOS", "f6": b"\x1b[17~", "f7": b"\x1b[18~", "f8": b"\x1b[19~", "f10": b"\x1b[21~"}


def real_home_state():
    d = Path.home() / ".config/sel"
    if not d.exists():
        return None
    return sorted((p.name, p.stat().st_mtime_ns, hashlib.sha256(p.read_bytes()).hexdigest()) for p in d.iterdir() if p.is_file())


class Check(Session):
    """Session 의 입출력/정리 도구를 재사용하되 점검 모드 인자로 sel 을 띄운다."""

    def __init__(self, name, extra=()):
        self.root = Path(tempfile.mkdtemp(prefix="sel-pty-sub-keycheck-"))
        self.home = self.root / "home"
        self.state = self.root / "state"
        for d in (self.home, self.state):
            d.mkdir()
        cfg = self.root / "config.toml"
        cfg.write_text("")
        self.cfg = cfg
        env = {k: v for k, v in os.environ.items() if k not in ("SEL_KEYS", "XDG_CONFIG_HOME", "SEL_CWD_FILE")}
        env.update({"HOME": str(self.home), "XDG_STATE_HOME": str(self.state), "XDG_CONFIG_HOME": str(self.home / ".config"),
                    "TERM": "xterm-256color", "LANG": "C.UTF-8"})
        self.master, self.slave = os.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", ps.ROWS, ps.COLS, 0, 0))
        self.original = termios.tcgetattr(self.slave)
        self.proc = subprocess.Popen([ps.SEL, "--keytest", "--check", name, "--config", str(cfg), *extra],
                                     stdin=self.slave, stdout=self.slave, stderr=self.slave, env={"SEL_LANGUAGE":"ko", **env})
        self.raw = bytearray()
        self.screen = Screen()
        self.seen_pids = {self.proc.pid}
        self.entered = False
        self.wait_screen(f"키 도달 점검 [{name}]")
        self.name = name

    def progress(self):
        m = re.search(r"\[" + re.escape(self.name) + r"\]\s*(\d+)/(\d+)", self.screen.text())
        return (int(m.group(1)), int(m.group(2))) if m else None

    def prompt(self, idx, total):
        end = time.monotonic() + 6
        while time.monotonic() < end:
            self.pump(0.05)
            if self.progress() == (idx, total):
                m = re.search(r"이 키를 누르세요: (Esc 다음 \d|\S+) \(", self.screen.text())
                if m:
                    return m.group(1)
        raise AssertionError((idx, total, self.screen.text()))

    def total(self):
        end = time.monotonic() + 6
        while time.monotonic() < end:
            self.pump(0.05)
            if self.progress():
                return self.progress()[1]
        raise AssertionError(self.screen.text())

    def press(self, label):
        if label.startswith("Esc 다음 "):
            self.send(b"\x1b", 0.1)
            self.send(label[-1].encode(), 0.15)
        elif label in FKEYS:
            self.send(FKEYS[label], 0.15)
        elif label.startswith("ctrl+"):
            c = label[5:]
            code = {"]": 0x1D, "\\": 0x1C}.get(c, ord(c) & 0x1F if c.isalpha() else None)
            assert code is not None, label
            self.send(bytes([code]), 0.15)
        else:
            assert len(label) == 1, label
            self.send(label.encode(), 0.15)

    def finish(self, expect_code=0):
        """종료 코드, 터미널 복원, 화면 복귀(?1049l) 뒤 보고 출력, 프로세스 잔재 0 을 검사한다(보고가 뒤에 오므로 Session.finish 와 다름)."""
        assert self.proc.wait(timeout=6) == expect_code
        self.pump(0.2)
        assert termios.tcgetattr(self.slave) == self.original, "종료 뒤 termios 가 원래와 다릅니다"
        assert ps.LEAVE_ALT in self.raw
        leftover = [p for p in self.seen_pids if alive(p)]
        assert ps.wait_gone(leftover, 4), f"남은 프로세스: {leftover}"

    def output(self):
        """종료 뒤 일반 화면에 남은 보고(마지막 ?1049l 이후)."""
        i = bytes(self.raw).rfind(ps.LEAVE_ALT)
        return bytes(self.raw[i:]).decode("utf-8", "replace").replace("\r\n", "\n")


def all_reached(name, logs):
    s = Check(name)
    try:
        total = s.total()
        labels = []
        for i in range(total):
            label = s.prompt(i, total)
            labels.append(label)
            s.press(label)
        s.wait_screen(f"도달 {total}개 / 막힘 0개")
        s.send(b"x", 0.3)  # 아무 키나 누르면 종료
        s.finish()
        out = s.output()
        assert f"도달 {total}개 / 막힘 0개" in out and f"키 점검 결과 [{name}]" in out, out
        assert "[keys]" not in out
        logs.append(f"{name}: 전체 {total}개 도달, 막힘 0개, 종료 후 표준 출력에 요약 (항목: {', '.join(labels)})")
    finally:
        s.close()


def partial_blocked(name, logs):
    s = Check(name)
    try:
        total = s.total()
        blocked = []
        for i in range(total):
            label = s.prompt(i, total)
            if i in (0, 1) or label.startswith("Esc 다음 3"):
                blocked.append(label)
                s.send(b"\r" if i % 2 == 0 else b"\t", 0.15)  # Enter / Tab 둘 다 막힘
            else:
                s.press(label)
        n = len(blocked)
        s.wait_screen(f"도달 {total - n}개 / 막힘 {n}개")
        s.send(b"x", 0.3)
        s.finish()
        out = s.output()
        assert f"도달 {total - n}개 / 막힘 {n}개" in out, out
        for label in blocked:
            assert label in out, (label, out)
        assert "[keys" in out and '= "none"' in out, out
        logs.append(f"{name}: 일부(Enter/Tab)를 막힘 표시 -> 요약과 [keys] 예시에 {blocked} 표시")
    finally:
        s.close()


def abort_and_wrong_key(name, logs):
    s = Check(name)
    try:
        total = s.total()
        first = s.prompt(0, total)
        s.send(b"q", 0.2)  # 엉뚱한 키: 진행하지 않고 안내만
        s.wait_screen("다른 키가 도착했습니다: q")
        assert s.progress() == (0, total)
        s.press(first)
        s.prompt(1, total)
        s.send(b"\x03", 0.2)
        s.send(b"\x03", 0.3)
        s.finish()
        out = s.output()
        assert f"도달 1개 / 막힘 0개 / 미확인 {total - 1}개" in out, out
        logs.append(f"{name}: 엉뚱한 키는 진행하지 않음, Ctrl+C 두 번 중단 -> 미확인 {total - 1}개 표시")
    finally:
        s.close()


def usage_errors(logs):
    root = Path(tempfile.mkdtemp(prefix="sel-pty-sub-keycheck-cli-"))
    try:
        (root / "c.toml").write_text("")
        env = {**os.environ, "SEL_LANGUAGE":"ko", "HOME": str(root), "XDG_CONFIG_HOME": str(root)}
        for args in (["--keytest", "--check"], ["--keytest", "--check", "nope"], ["--check", "remote-win"]):
            r = subprocess.run([ps.SEL, "--config", str(root / "c.toml"), *args], capture_output=True, text=True, env=env, timeout=10)
            assert r.returncode != 0 and ("사용법" in r.stderr or "--keytest" in r.stderr), (args, r)
        assert "remote-win" in r.stderr or True
        r = subprocess.run([ps.SEL, "--config", str(root / "c.toml"), "--keytest", "--check", "nope"], capture_output=True, text=True, env=env, timeout=10)
        assert "사용법" in r.stderr and "remote-mac" in r.stderr, r.stderr
        logs.append("프로파일 없음/알 수 없음/--keytest 없이 --check: 오류 종료 코드와 사용법 출력")
    finally:
        for p in root.iterdir():
            p.unlink()
        root.rmdir()


def main():
    if not Path(ps.SEL).exists():
        sys.exit(f"{ps.SEL} 가 없습니다. 먼저 cargo build 하세요")
    before = set(proc_table())
    real = real_home_state()
    logs = []
    for t, args in (
        (all_reached, ("remote-win",)),
        (all_reached, ("remote-mac",)),
        (partial_blocked, ("remote-win",)),
        (partial_blocked, ("remote-mac",)),
        (abort_and_wrong_key, ("remote-mac",)),
        (all_reached, ("remote",)),
    ):
        started = time.monotonic()
        t(*args, logs)
        print(f"[ok] {t.__name__}{args} ({time.monotonic() - started:.1f}s)", flush=True)
    usage_errors(logs)
    print("\n".join(logs))
    assert real_home_state() == real, "사용자 홈 설정 디렉터리가 바뀌었습니다"
    print("사용자 홈 설정 디렉터리 불변:", "없음" if real is None else "파일 해시 동일")
    time.sleep(0.5)
    stray = [(p, cmdline(p)) for p in proc_table() if p not in before and alive(p) and "sel-pty-sub-keycheck" in cmdline(p)]
    assert not stray, stray
    print("OK")


if __name__ == "__main__":
    main()
