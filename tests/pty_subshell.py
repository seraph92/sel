"""cargo build 후 python3 tests/pty_subshell.py 실행 (실제 target/debug/sel 을 PTY 하네스로 구동).
Phase 2c PTY 서브셸의 통합 10항목을 실제 터미널 바이트/termios/프로세스 상태로 검증한다.
셸별 확인(bash 필수, zsh/fish/dash 는 설치된 것만)과 프로세스 잔재 0 점검도 포함한다.
이 스크립트가 띄운 sel 과 그 자손 프로세스만 정리한다(다른 프로세스는 건드리지 않는다)."""
import codecs
import fcntl
import os
import re
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unicodedata
from pathlib import Path

ROWS, COLS = 30, 110
SEL = os.environ.get("SEL_BIN", "target/debug/sel")
ENTER_ALT = b"\x1b[?1049h"
LEAVE_ALT = b"\x1b[?1049l"
CTRL_RB = b"\x1d"  # Ctrl+]
F10 = b"\x1b[21~"
PROMPT = b"SELPROMPT> "


class Screen:
    """커서 이동과 글자 출력만 해석하는 작은 VT 해석기."""

    def __init__(self):
        self.grid = [[" "] * COLS for _ in range(ROWS)]
        self.r = self.c = 0
        self.rest = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")("ignore")

    def feed(self, data: bytes):
        text = self.rest + self.decoder.decode(data)
        self.rest = ""
        i = 0
        while i < len(text):
            ch = text[i]
            if ch == "\x1b":
                m = re.match(r"\x1b\[([0-9;?]*)([A-Za-z])", text[i:])
                if m:
                    args, cmd = m.group(1), m.group(2)
                    if cmd == "H":
                        a = [int(x) if x else 1 for x in args.split(";")] if args else [1, 1]
                        self.r, self.c = min(a[0] - 1, ROWS - 1), (a[1] if len(a) > 1 else 1) - 1
                    elif cmd == "J" and args in ("2", "3"):
                        self.grid = [[" "] * COLS for _ in range(ROWS)]
                    i += m.end()
                    continue
                m = re.match(r"\x1b\][^\x07\x1b]*(\x07|\x1b\\)", text[i:])
                if m:
                    i += m.end()
                    continue
                if re.fullmatch(r"\x1b(\[[0-9;?]*|\][^\x07\x1b]*)?", text[i:]):
                    self.rest = text[i:]  # 청크 경계에서 잘린 시퀀스는 다음 입력과 이어 해석한다
                    break
                i += 1
                continue
            i += 1
            if ch == "\r":
                self.c = 0
            elif ch == "\n":
                self.r = min(self.r + 1, ROWS - 1)
            elif ch >= " ":
                w = 2 if unicodedata.east_asian_width(ch) in "WF" else 1
                if self.r < ROWS and self.c < COLS:
                    self.grid[self.r][self.c] = ch
                    if w == 2 and self.c + 1 < COLS:
                        self.grid[self.r][self.c + 1] = ""
                self.c += w

    def text(self):
        return "\n".join("".join(row) for row in self.grid)


def proc_table():
    """pid -> (ppid, state, sid)."""
    table = {}
    for name in os.listdir("/proc"):
        if not name.isdigit():
            continue
        try:
            stat = Path(f"/proc/{name}/stat").read_text()
        except OSError:
            continue
        rest = stat[stat.rindex(")") + 2:].split()
        table[int(name)] = (int(rest[1]), rest[0], int(rest[3]))
    return table


def descendants(pid):
    table = proc_table()
    found, todo = set(), [pid]
    while todo:
        cur = todo.pop()
        for p, (pp, _, _) in table.items():
            if pp == cur and p not in found:
                found.add(p)
                todo.append(p)
    return found


def alive(pid):
    try:
        state = Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return False
    return state[state.rindex(")") + 2] != "Z"


def wait_gone(pids, timeout=4.0):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if not any(alive(p) for p in pids):
            return True
        time.sleep(0.05)
    return False


def cmdline(pid):
    try:
        return Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace").strip()
    except OSError:
        return ""


class Session:
    def __init__(self, shell="/bin/bash", sel_env=None, config="", keys="classic", work_dirs=2):
        self.root = Path(tempfile.mkdtemp(prefix="sel-pty-sub-"))
        self.home = self.root / "home"
        self.state = self.root / "state"
        self.left = self.root / "left"
        self.right = self.root / "right"
        for d in (self.home, self.state, self.left, self.right):
            d.mkdir()
        (self.home / ".bashrc").write_text("PS1='SELPROMPT> '\nHISTFILE=$HOME/.bash_history\nHISTCONTROL=\n")
        (self.home / ".zshrc").write_text("PS1='SELPROMPT> '\n")
        (self.home / ".profile").write_text("")
        cfg = self.root / "config.toml"
        cfg.write_text(config)
        env = {k: v for k, v in os.environ.items()
               if k not in ("SEL_SUBSHELL", "SEL_CWD_FILE", "PROMPT_COMMAND", "BASH_ENV", "ENV", "XDG_CONFIG_HOME")}
        env.update({"HOME": str(self.home), "XDG_STATE_HOME": str(self.state), "SHELL": shell,
                    "TERM": "xterm-256color", "LANG": "C.UTF-8"})
        env.update(sel_env or {})
        self.master, self.slave = os.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
        self.original = termios.tcgetattr(self.slave)
        self.proc = subprocess.Popen([SEL, "--keys", keys, "--config", str(cfg), str(self.left), str(self.right)],
                                     stdin=self.slave, stdout=self.slave, stderr=self.slave, env={"SEL_LANGUAGE":"ko", **env})
        self.raw = bytearray()
        self.screen = Screen()
        self.seen_pids = {self.proc.pid}
        self.entered = False
        self.wait_raw(b"classic" if keys == "classic" else keys.encode(), 0)

    # --- 입출력 ---
    def pump(self, seconds=0.2):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if select.select([self.master], [], [], 0.03)[0]:
                try:
                    data = os.read(self.master, 65536)
                except OSError:
                    return
                self.raw.extend(data)
                self.screen.feed(data)

    def mark(self):
        return len(self.raw)

    def wait_raw(self, marker: bytes, since: int, timeout=6.0):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            self.pump(0.05)
            at = self.raw.find(marker, since)
            if at >= 0:
                return at + len(marker)
        raise AssertionError((marker, bytes(self.raw[since:])[-600:]))

    def wait_re(self, pattern: bytes, since: int, timeout=6.0):
        end = time.monotonic() + timeout
        rx = re.compile(pattern)
        while time.monotonic() < end:
            self.pump(0.05)
            m = rx.search(bytes(self.raw[since:]))
            if m:
                return m
        raise AssertionError((pattern, bytes(self.raw[since:])[-600:]))

    def wait_screen(self, needle: str, timeout=6.0):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            self.pump(0.05)
            # 공백 차이(ratatui 는 바뀐 칸만 보냄)에 둔감하게 비교한다.
            if "".join(needle.split()) in "".join(self.screen.text().split()):
                return
        raise AssertionError((needle, self.screen.text()))

    def send(self, data: bytes, settle=0.15):
        time.sleep(0.05)
        os.write(self.master, data)
        self.pump(settle)

    def lflag(self):
        return termios.tcgetattr(self.slave)[3]

    def assert_raw_terminal(self):
        assert not self.lflag() & termios.ICANON, "raw 모드가 아닙니다"
        assert not self.lflag() & termios.ECHO, "echo 가 켜져 있습니다"

    # --- 서브셸 동작 ---
    def enter(self, expect_prompt=True):
        """Ctrl+] 로 진입하고 일반 화면 전환(?1049l)과 프롬프트를 확인한다. 진입 시점 이후 인덱스를 돌려준다."""
        at = self.mark()
        self.send(CTRL_RB, 0.1)
        self.wait_raw(LEAVE_ALT, at)
        if expect_prompt and not self.entered:
            self.wait_raw(PROMPT, at)
        self.entered = True
        self.snap()
        return at

    def leave(self):
        at = self.mark()
        self.send(CTRL_RB, 0.1)
        self.wait_raw(ENTER_ALT, at)
        self.pump(0.3)
        return at

    def run(self, command: str, marker: bytes, since=None, timeout=6.0):
        at = self.mark() if since is None else since
        self.send(command.encode() + b"\r", 0.05)
        return self.wait_raw(marker, at, timeout)

    def shell_pid(self):
        kids = [p for p in descendants(self.proc.pid) if proc_table().get(p, (0,))[0] == self.proc.pid]
        return kids[0] if kids else None

    def snap(self):
        self.seen_pids |= descendants(self.proc.pid)

    def finish(self, expect_code=0):
        """sel 종료를 확인하고 터미널 복원과 프로세스 잔재 0 을 검사한다."""
        assert self.proc.wait(timeout=6) == expect_code
        while select.select([self.master], [], [], 0.1)[0]:
            try:
                self.raw.extend(os.read(self.master, 65536))
            except OSError:
                break
        assert termios.tcgetattr(self.slave) == self.original, "종료 뒤 termios 가 원래와 다릅니다"
        assert bytes(self.raw).rstrip().endswith(LEAVE_ALT + b"\x1b[?25h") or LEAVE_ALT in self.raw[-40:], bytes(self.raw[-60:])
        leftover = [p for p in self.seen_pids if alive(p)]
        assert wait_gone(leftover, 4), f"남은 프로세스: {[(p, cmdline(p)) for p in leftover if alive(p)]}"

    def close(self):
        self.snap()
        if self.proc.poll() is None:
            self.proc.kill()  # 이 스크립트가 띄운 sel 만 종료한다
            self.proc.wait()
        os.close(self.master)
        os.close(self.slave)
        stray = [p for p in self.seen_pids if alive(p)]
        if stray and not wait_gone(stray, 4):
            for p in stray:
                if alive(p):
                    try:
                        os.kill(p, signal.SIGKILL)  # 이 세션이 시작한 PID 만
                    except OSError:
                        pass
            raise AssertionError(f"세션 종료 뒤 남은 프로세스가 있었습니다(강제 정리함): {stray}")
        shutil.rmtree(self.root, ignore_errors=True)


def settle_title(s, text, timeout=6.0):
    s.wait_screen(text, timeout)


# ---------------------------------------------------------------- 시나리오


def t1_enter_command_return(logs):
    s = Session()
    try:
        s.send(b"", 0.3)
        assert str(s.left) in s.screen.text().split("\n")[0], s.screen.text().split("\n")[0]
        s.assert_raw_terminal()
        at = s.enter()
        s.assert_raw_terminal()
        s.run("echo $((6*7))", b"42\r\n", since=at)
        s.run("echo S$SEL_SUBSHELL", b"S1\r\n")
        back = s.leave()
        s.assert_raw_terminal()
        # 패널 화면으로 복귀: 마우스·붙여넣기 해제와 SGR 리셋이 나가고 패널 제목이 다시 그려진다
        tail = bytes(s.raw[back:])
        for seq in (b"\x1b[?1000l", b"\x1b[?1002l", b"\x1b[?1006l", b"\x1b[?2004l", b"\x1b[0m"):
            assert seq in tail, seq
        assert tail.index(b"\x1b[?2004l") < tail.index(ENTER_ALT)
        s.wait_screen(str(s.left))
        assert "classic" in s.screen.text()
        # 반복해도 같은 셸로 들어간다
        s.enter()
        s.run("echo $$", b"\r\n")
        pid1 = s.shell_pid()
        s.leave()
        s.enter()
        assert s.shell_pid() == pid1
        s.leave()
        logs.append("1. Ctrl+] 진입/명령/복귀: 일반 화면 전환(?1049l)+프롬프트, echo 출력 42, 복귀 시 모드 해제 시퀀스와 패널 제목, 반복 진입해도 같은 셸(PID 유지), raw 모드 유지")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t2_state_persists(logs):
    s = Session()
    try:
        s.enter()
        s.run("export FOO=bar1", b"SELPROMPT> ")
        s.run("FOO2=local; echo HIST", b"HIST\r\n")
        s.leave()
        s.enter()
        s.run("echo F-$FOO-$((1+1))", b"F-bar1-2\r\n")
        s.run("history | grep -c '^ *[0-9]* *export FOO=bar1$'", b"1\r\n")
        # 위 화살표로 히스토리 접근
        at = s.mark()
        s.send(b"\x1b[A", 0.3)
        s.wait_raw(b"history | grep", at)
        s.send(b"\x15", 0.1)
        s.leave()
        logs.append("2. 환경변수/히스토리 유지: export 후 복귀·재진입해도 $FOO 유지, history 에 export 줄 1건, 위 화살표로 히스토리 호출")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t3_cwd_sync(logs):
    s = Session()
    try:
        s.enter()
        s.run("cd /tmp", b"SELPROMPT> ")
        s.leave()
        s.wait_screen("/tmp")
        top = s.screen.text().split("\n")[0]
        assert "/tmp" in top and str(s.left) not in top, top
        # 패널에서 다른 디렉터리로 이동 → 진입하면 셸이 그 디렉터리
        target = s.right
        sub = target / "한글 it's dir"
        sub.mkdir()
        s.send(f'cd "{sub}"\r'.encode(), 0.5)
        s.wait_screen("it's dir")
        at = s.enter()
        s.wait_raw(b"cd -- ", at)
        s.run("pwd", str(sub).encode() + b"\r\n")
        # 한가하지 않으면 cd 를 주입하지 않는다
        s.send(b"sleep 311\r", 0.2)
        s.leave()
        s.send(f'cd "{s.left}"\r'.encode(), 0.5)
        at = s.mark()
        s.send(CTRL_RB, 0.5)
        s.wait_raw(LEAVE_ALT, at)
        s.pump(0.5)
        assert b"cd -- " not in bytes(s.raw[at:]), bytes(s.raw[at:])[-300:]
        s.send(b"\x03", 0.3)
        s.wait_raw(PROMPT, at)
        s.run("pwd", str(sub).encode() + b"\r\n")
        # 복귀하면 셸의 디렉터리(sub)가 패널 경로
        s.leave()
        s.wait_screen("it's dir")
        logs.append("3. cwd 동기화: 셸 cd /tmp → 복귀 시 패널 제목 /tmp, 패널 이동(공백·작은따옴표·한글 경로) → 진입 시 pwd 일치, 셸이 한가하지 않으면 cd 미주입")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t4_job_control(logs):
    s = Session()
    try:
        s.enter()
        shell = s.shell_pid()
        at = s.run("sleep 321", b"sleep 321\r\n")
        for _ in range(50):
            kids = [p for p in descendants(shell) if "sleep 321" in cmdline(p)]
            if kids:
                break
            time.sleep(0.05)
        assert kids, "sleep 이 시작되지 않음"
        s.snap()
        s.send(b"\x03", 0.2)
        s.wait_raw(PROMPT, at + 5)
        assert wait_gone(kids, 3), "Ctrl+C 가 sleep 을 중단하지 못함"
        assert s.proc.poll() is None and alive(shell)
        # Ctrl+Z / fg
        at = s.run("sleep 322", b"sleep 322\r\n")
        for _ in range(50):
            kids = [p for p in descendants(shell) if "sleep 322" in cmdline(p)]
            if kids:
                break
            time.sleep(0.05)
        s.send(b"\x1a", 0.2)
        s.wait_raw(b"Stopped", at)
        state = Path(f"/proc/{kids[0]}/stat").read_text()
        assert state[state.rindex(")") + 2] == "T", state
        at = s.mark()
        s.send(b"fg\r", 0.3)
        s.wait_raw(b"sleep 322", at)
        time.sleep(0.2)
        state = Path(f"/proc/{kids[0]}/stat").read_text()
        assert state[state.rindex(")") + 2] in "SR", state
        s.send(b"\x03", 0.2)
        s.wait_raw(PROMPT, at + 5)
        assert wait_gone(kids, 3)
        s.run("echo ALIVE$((2+3))", b"ALIVE5\r\n")
        logs.append("4. 작업 제어: sleep 중 Ctrl+C 로 sleep 만 종료(sel/셸 생존), Ctrl+Z → Stopped(상태 T), fg 로 재개(상태 S) 후 Ctrl+C")
        s.leave()
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t5_resize(logs):
    s = Session()
    try:
        s.enter()
        s.run("stty size", b"30 110\r\n")
        fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
        time.sleep(0.5)
        s.run("stty size", b"40 120\r\n")
        # 패널 화면에 있는 동안 바뀐 크기도 다음 진입 때 반영된다
        s.leave()
        fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 35, 100, 0, 0))
        time.sleep(0.3)
        s.enter()
        s.run("stty size", b"35 100\r\n")
        logs.append("5. 창 크기: TIOCSWINSZ 변경 후 stty size 가 30x110 → 40x120, 패널 중 변경한 35x100 도 다음 진입에 반영")
        s.leave()
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t6_exit_and_restart(logs):
    s = Session()
    try:
        s.enter()
        s.run("export GONE=1", b"SELPROMPT> ")
        s.run("echo $$", b"\r\n")
        shell1 = s.shell_pid()
        at = s.mark()
        s.send(b"exit 3\r", 0.2)
        s.wait_raw(ENTER_ALT, at)
        s.wait_screen("서브셸이 종료되었습니다(종료 코드 3)")
        s.assert_raw_terminal()
        assert wait_gone([shell1], 3)
        assert s.shell_pid() is None
        s.enter()
        shell2 = s.shell_pid()
        assert shell2 and shell2 != shell1
        s.run("echo G[${GONE-unset}]", b"G[unset]\r\n")
        # Ctrl+D 로도 끝난다(종료 코드 0)
        at = s.mark()
        s.send(b"\x04", 0.2)
        s.wait_raw(ENTER_ALT, at)
        s.wait_screen("서브셸이 종료되었습니다(종료 코드 0)")
        logs.append("6. exit/Ctrl+D: 패널 복귀 + '서브셸이 종료되었습니다(종료 코드 3/0)', 셸 프로세스 소멸, 다음 Ctrl+] 은 새 셸(PID 변경, 환경변수 초기화)")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t7_quit(logs):
    # (a) 한가한 셸 + 백그라운드 작업: 확인 없이 종료, 잔재 0
    s = Session()
    try:
        s.enter()
        at = s.mark()
        s.send(b"sleep 331 & echo BG=$!\r", 0.1)
        m = s.wait_re(rb"BG=(\d+)\r\n", at)
        bg = int(m.group(1))
        assert alive(bg)
        s.run("echo READY$((1+1))", b"READY2\r\n")
        shell = s.shell_pid()
        s.snap()
        s.leave()
        time.sleep(0.2)
        s.send(F10, 0.3)
        assert "서브셸에서 실행 중인 작업" not in s.screen.text()
        s.finish()
        assert wait_gone([bg, shell], 4), "백그라운드 작업/셸이 남음"
        logs.append("7a. 한가한 셸(sleep 331 &)에서 F10: 확인 없이 종료, 백그라운드 sleep 과 셸 모두 소멸")
    finally:
        s.close()
    # (b) 포그라운드 작업 실행 중: 확인 문구 → 아니오 → 다시 → 예
    s = Session()
    try:
        s.enter()
        shell = s.shell_pid()
        s.send(b"sleep 332\r", 0.3)
        time.sleep(0.2)
        kids = [p for p in descendants(shell) if "sleep 332" in cmdline(p)]
        assert kids
        s.snap()
        s.leave()
        time.sleep(0.2)
        s.send(F10, 0.4)
        s.wait_screen("서브셸에서 실행 중인 작업이 있습니다. 종료하면 중단됩니다")
        s.send(b"n", 0.3)
        assert "서브셸에서 실행 중인 작업" not in s.screen.text()
        assert s.proc.poll() is None and alive(shell) and all(alive(k) for k in kids)
        s.send(F10, 0.4)
        s.wait_screen("서브셸에서 실행 중인 작업이 있습니다")
        s.send(b"y", 0.3)
        s.finish()
        assert wait_gone(kids + [shell], 4), "종료 뒤 sleep/셸이 남음"
        logs.append("7b. 셸에서 sleep 332 실행 중 F10: 확인 대화상자(서브셸에서 실행 중인 작업이 있습니다), 아니오=유지, 예=종료 후 sleep/셸 소멸")
    finally:
        s.close()


def t8_shell_killed(logs):
    # (a) 서브셸 화면에서 외부 SIGKILL
    s = Session()
    try:
        s.enter()
        shell = s.shell_pid()
        at = s.mark()
        os.kill(shell, signal.SIGKILL)  # 이 세션이 띄운 셸
        s.wait_raw(ENTER_ALT, at)
        s.wait_screen("서브셸이 종료되었습니다(신호 9)")
        s.assert_raw_terminal()
        tail = bytes(s.raw[at:])
        assert b"\x1b[?2004l" in tail and b"\x1b[0m" in tail
        assert wait_gone([shell], 3)
        # 패널은 계속 동작한다(Ctrl+] 로 새 셸)
        s.enter()
        s.run("echo NEW$((3+4))", b"NEW7\r\n")
        # (b) 패널 화면이 보이는 동안 SIGKILL
        s.leave()
        shell2 = s.shell_pid()
        os.kill(shell2, signal.SIGKILL)
        s.wait_screen("서브셸이 종료되었습니다(신호 9)")
        assert wait_gone([shell2], 3)
        s.assert_raw_terminal()
        logs.append("8. 셸 SIGKILL: 서브셸 화면/패널 화면 두 경우 모두 패널 안내 '(신호 9)', raw 모드 유지, 모드 해제 시퀀스 전송, 종료 후 termios 가 시작 때와 동일")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t9_fullscreen(logs):
    data = s_file = None
    for prog, label in (("less", "less"), ("vim", "vim")):
        if not shutil.which(prog):
            logs.append(f"9. {label}: 설치되어 있지 않아 건너뜀")
            continue
        s = Session()
        try:
            f = s.root / "long.txt"
            f.write_text("".join(f"line{n:03d} body\n" for n in range(1, 200)))
            s.enter()
            if prog == "less":
                cmd = f"less {f}"
            else:
                cmd = f"vim -u NONE -N -n -i NONE {f}"
            s.run(cmd, b"line001", timeout=8)
            s.pump(0.5)
            s.leave()
            s.wait_screen(str(s.left))
            # 패널 화면에서 지나가는 시간 동안 그대로 두고 재진입 → 재그림(SIGWINCH)
            at = s.mark()
            s.send(CTRL_RB, 0.3)
            s.wait_raw(LEAVE_ALT, at)
            s.wait_raw(b"line001", at, timeout=5)
            s.pump(0.3)
            # 종료
            at = s.mark()
            s.send(b"q" if prog == "less" else b":q!\r", 0.3)
            s.wait_raw(PROMPT, at, timeout=6)
            s.run("echo AFTER$((4+4))", b"AFTER8\r\n")
            logs.append(f"9. {label}: 실행 → Ctrl+] 패널 → Ctrl+] 재진입 시 SIGWINCH 로 재그림(본문 'line001' 다시 출력), 종료 후 프롬프트에서 명령 정상")
            s.leave()
            s.send(F10, 0.3)
            s.finish()
        finally:
            s.close()


def t10_nested(logs):
    s = Session(sel_env={"SEL_SUBSHELL": "1"})
    try:
        s.send(b"", 0.3)
        at = s.mark()
        s.send(CTRL_RB, 0.5)
        s.wait_screen("이미 서브셸 안에서 실행 중입니다")
        assert LEAVE_ALT not in bytes(s.raw[at:]), "중첩 거절인데 화면이 전환됨"
        assert descendants(s.proc.pid) == set(), "셸이 시작됨"
        s.assert_raw_terminal()
        logs.append("10. SEL_SUBSHELL=1 환경: Ctrl+] 은 '이미 서브셸 안에서 실행 중입니다' 안내만 하고 화면 전환·셸 기동 없음")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()
    # 서브셸 안에서 실제로 sel 을 실행해도 같은 거절이 나온다
    s = Session()
    try:
        s.enter()
        at = s.run(f"{os.path.abspath(SEL)} --keys classic --config /dev/null {s.left} {s.right}", b"classic")
        time.sleep(0.4)
        # 안쪽 sel 의 Ctrl+] 은 바깥 중계기가 가로채므로 팔레트로 Subshell 을 실행한다.
        s.send(b"\x1b[20~", 0.3)
        s.send("서브셸".encode(), 0.3)
        at = s.mark()
        s.send(b"\r", 0.5)
        s.wait_screen("이미 서브셸 안에서 실행 중입니다")
        s.send(F10, 0.5)
        s.wait_raw(PROMPT, at)
        logs.append("10b. 서브셸 안에서 실행한 sel 도 팔레트 '서브셸'을 거절하고(바깥 중계기는 Ctrl+] 자체를 가로챔), F10 으로 나오면 바깥 셸 프롬프트로 복귀")
        s.leave()
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t11_pushback_and_prefix(logs):
    """Ctrl+] 앞 바이트는 셸로, 뒤 바이트는 패널 입력으로."""
    s = Session()
    try:
        s.enter()
        os.write(s.master, b"echo AB\x1dxyz")
        s.pump(0.6)
        s.wait_screen("xyz")  # 패널 명령줄로 되돌아온 입력
        s.send(b"\x15", 0.1)  # 패널 명령줄 비우기
        at = s.mark()
        s.send(CTRL_RB, 0.3)
        s.wait_raw(LEAVE_ALT, at)
        s.wait_raw(b"echo AB", at)  # 앞 바이트는 셸 입력줄에 들어가 있었다(보류 출력 재생)
        s.send(b"\r", 0.2)
        s.wait_raw(b"AB\r\n", at)
        s.leave()
        logs.append("11. 같은 입력 덩어리의 'echo AB' + Ctrl+] + 'xyz': 앞은 셸 입력줄에 전달(재진입 후 Enter 로 AB 출력), 뒤 'xyz'는 패널 명령줄 입력으로 복구")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t12_config(logs):
    # 설정: sync_cwd=false, cd_on_enter=false, shell 지정
    s = Session(config='[subshell]\nshell = "/bin/sh"\ncd_on_enter = false\nsync_cwd = false\nbuffer_kib = 64\n')
    try:
        s.enter(expect_prompt=False)
        s.run("echo SH$0-$((1+1))", b"SH")  # 지정한 셸
        s.run("echo X$((5+5))", b"X10\r\n")
        s.run("cd /tmp", b"cd /tmp\r\n")
        s.run("echo Y$((1+7))", b"Y8\r\n")
        s.leave()
        top = s.screen.text().split("\n")[0]
        assert str(s.left) in top and "┌/tmp─" not in top, top
        # cd_on_enter=false: 패널 이동해도 주입 없음
        s.send(f'cd "{s.right}"\r'.encode(), 0.4)
        at = s.mark()
        s.send(CTRL_RB, 0.5)
        s.wait_raw(LEAVE_ALT, at)
        assert b"cd -- " not in bytes(s.raw[at:])
        logs.append("12. [subshell] shell=/bin/sh, cd_on_enter=false, sync_cwd=false: 지정한 셸로 기동, 복귀 시 패널 불변, 진입 시 cd 주입 없음")
        s.leave()
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t13_buffer_replay(logs):
    """패널 화면 동안 셸이 낸 출력은 재진입 때 재생된다(한도 안에서)."""
    s = Session()
    try:
        s.enter()
        s.send(b"sleep 1; echo LATE$((20+22))\r", 0.1)
        s.leave()
        at0 = s.mark()
        time.sleep(1.6)
        s.pump(0.3)
        assert b"LATE42" not in bytes(s.raw[at0:]), "패널 화면 동안 셸 출력이 화면에 섞임"
        at = s.mark()
        s.send(CTRL_RB, 0.3)
        s.wait_raw(LEAVE_ALT, at)
        s.wait_raw(b"LATE42\r\n", at)
        logs.append("13. 패널 화면 동안 셸이 낸 출력(LATE42)은 버퍼에 보관되었다가 재진입 때 재생됨(패널 화면에는 섞이지 않음)")
        s.leave()
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t14_start_failure(logs):
    s = Session(config='[subshell]\nshell = "/nonexistent/shell"\n')
    try:
        s.send(b"", 0.3)
        at = s.mark()
        s.send(CTRL_RB, 0.6)
        s.wait_screen("서브셸을 시작하지 못했습니다")
        assert LEAVE_ALT not in bytes(s.raw[at:]), "시작 실패인데 화면이 전환됨"
        assert descendants(s.proc.pid) == set()
        s.assert_raw_terminal()
        s.send(b"\r", 0.3)  # 오류 대화상자 닫기
        s.send(F10, 0.3)
        s.finish()
        logs.append("14. 셸 시작 실패([subshell] shell 이 없는 경로): 오류 대화상자 '서브셸을 시작하지 못했습니다', 화면 전환·자식 프로세스 없음, raw 유지, 종료 후 termios 동일")
    finally:
        s.close()


def t15_terminal_vanishes(logs):
    """서브셸 중계 중 터미널이 사라져도(마스터 닫힘) sel 은 오류로 끝나고 셸·작업이 남지 않는다."""
    s = Session()
    try:
        s.enter()
        shell = s.shell_pid()
        s.send(b"sleep 351 & echo BG=$!\r", 0.3)
        m = s.wait_re(rb"BG=(\d+)\r\n", s.mark() - 400)
        bg = int(m.group(1))
        s.send(b"sleep 352\r", 0.3)
        s.snap()
        pids = [p for p in s.seen_pids if p != s.proc.pid] + [bg]
        os.close(s.master)
        s.master = os.open("/dev/null", os.O_RDONLY)  # close() 가 닫을 자리 표시
        code = s.proc.wait(timeout=8)
        assert code != 0, code
        assert wait_gone(pids + [shell], 5), [(p, cmdline(p)) for p in pids if alive(p)]
        logs.append(f"15. 서브셸 중계 중 터미널(마스터)이 닫힘: sel 이 종료 코드 {code} 로 끝나고 셸·sleep 351&·sleep 352 가 모두 정리됨(고아 0)")
    finally:
        s.close()


def smoke_shell(path, logs):
    name = os.path.basename(path)
    s = Session(shell=path)
    try:
        at = s.enter(expect_prompt=False)
        s.run("echo SM$((6*7))", b"SM42\r\n", timeout=10)
        s.run("cd /tmp", b"\r\n")
        s.run("echo T$((1+2))", b"T3\r\n")
        s.leave()
        s.wait_screen("/tmp")
        top = s.screen.text().split("\n")[0]
        assert "/tmp" in top, top
        target = s.right
        s.send(f'cd "{target}"\r'.encode(), 0.5)
        at = s.enter(expect_prompt=False)
        s.run("pwd", str(target).encode() + b"\r\n", timeout=8)
        at = s.mark()
        s.send(b"exit 5\r", 0.3)
        s.wait_raw(ENTER_ALT, at)
        s.wait_screen("서브셸이 종료되었습니다(종료 코드 5)")
        s.assert_raw_terminal()
        s.send(F10, 0.3)
        s.finish()
        logs.append(f"셸 확인 [{name}]: 진입/명령(42)/복귀/셸 cd → 패널 이동/패널 이동 → 셸 pwd 일치/exit 5 안내/터미널 복원/잔재 0 모두 통과")
    finally:
        s.close()


def main():
    logs = []
    if not Path(SEL).exists():
        sys.exit(f"{SEL} 가 없습니다. 먼저 cargo build 하세요")
    before = {p for p in proc_table()}
    for t in (t1_enter_command_return, t2_state_persists, t3_cwd_sync, t4_job_control, t5_resize,
              t6_exit_and_restart, t7_quit, t8_shell_killed, t9_fullscreen, t10_nested,
              t11_pushback_and_prefix, t12_config, t13_buffer_replay, t14_start_failure,
              t15_terminal_vanishes):
        started = time.monotonic()
        t(logs)
        print(f"[ok] {t.__name__} ({time.monotonic() - started:.1f}s)", flush=True)
    for shell in ("bash", "zsh", "fish", "dash"):
        path = shutil.which(shell)
        if not path:
            logs.append(f"셸 확인 [{shell}]: 설치되어 있지 않아 건너뜀")
            continue
        smoke_shell(path, logs)
        print(f"[ok] shell {shell}", flush=True)
    print("\n".join(logs))
    # 이 스크립트가 시작한 것으로 보이는 잔재가 없는지(셸/sleep/less/vim 중 우리 임시 디렉터리를 쓰는 것)
    time.sleep(0.5)
    stray = [(p, cmdline(p)) for p in proc_table() if p not in before and alive(p)
             and ("sel-pty-sub-" in cmdline(p) or "SELPROMPT" in cmdline(p))]
    assert not stray, stray
    print("OK")


if __name__ == "__main__":
    main()
