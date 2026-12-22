"""cargo build 후 python3 tests/pty_peek.py 실행 (실제 target/debug/sel 을 PTY 하네스로 구동).
Phase 2e 서브셸 화면 오버레이(ShellPeek) 통합 검증. 하네스는 tests/pty_subshell.py 의 Session 을 재사용한다.
기대값은 이 파일 안에 직접 적은 것이다(에뮬레이터가 만든 격자를 신뢰하지 않는다).
이 스크립트가 띄운 sel 과 그 자손 프로세스만 정리한다."""
import fcntl
import os
import shutil
import signal
import struct
import sys
import termios
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pty_subshell as ps  # noqa: E402
from pty_subshell import CTRL_RB, ENTER_ALT, LEAVE_ALT, PROMPT, F10, Session, proc_table, alive, cmdline  # noqa: E402

F12 = b"\x1b[24~"
CONFIG = '[keys]\n"f12" = "shell_peek"\n'


def compact(s):
    return "".join(s.split())


def sess(**kw):
    return Session(config=CONFIG, **kw)


def has(s, needle):
    return compact(needle) in compact(s.screen.text())


def open_peek(s, expect, timeout=6.0):
    s.send(F12, 0.1)
    s.wait_screen("서브셸 화면 (읽기 전용", timeout)
    s.wait_screen(expect, timeout)


def close_peek(s):
    """아무 키로 닫고 패널(제목 경로)이 다시 보이는지 확인한다."""
    s.send(b"x", 0.3)
    s.wait_screen("1도움말 2찾기")
    end = time.monotonic() + 3
    while has(s, "서브셸 화면 (읽기 전용") and time.monotonic() < end:
        s.pump(0.05)
    assert not has(s, "서브셸 화면 (읽기 전용"), s.screen.text()


def t1_no_shell_message(logs):
    s = sess()
    try:
        s.send(F12, 0.3)
        s.wait_screen("서브셸이 실행 중이 아닙니다")
        assert not has(s, "서브셸 화면 (읽기 전용")
        logs.append("1. 서브셸 미실행: 오버레이 대신 '서브셸이 실행 중이 아닙니다. Ctrl+]로 시작하세요' 안내")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t2_echo_cd_clear(logs):
    s = sess()
    try:
        (s.root / "dir with space").mkdir()
        s.enter()
        s.run("echo PEEKOUT$((20+22))", b"PEEKOUT42\r\n")
        s.run("cd '" + str(s.root / "dir with space") + "'", PROMPT)
        s.run("printf 'A\\tB\\n한글 ok\\n'", b"ok\r\n")
        s.leave()
        open_peek(s, "PEEKOUT42")
        assert has(s, "echo PEEKOUT$((20+22))")  # 입력한 명령도 화면에 있다
        assert has(s, "A B") or has(s, "AB")
        assert has(s, "한글 ok"), s.screen.text()
        assert has(s, "SELPROMPT>")
        # 아무 키로 닫힘(그 키는 패널로 전달되지 않는다: 명령줄이 비어 있다)
        close_peek(s)
        assert "x" not in s.screen.text().split("\n")[ps.ROWS - 1][:3]
        # clear 후에는 이전 출력이 오버레이에 없다
        s.enter()
        s.run("clear", PROMPT)
        s.pump(0.3)
        s.leave()
        open_peek(s, "SELPROMPT>")
        assert not has(s, "PEEKOUT42 ")  # 위쪽 줄에서 사라졌다
        close_peek(s)
        logs.append("2. echo/cd/한글/탭/clear: 오버레이 텍스트가 셸 화면과 일치(clear 후 이전 출력 사라짐), 아무 키로 닫힘")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t3_ctrl_bracket_switch(logs):
    s = sess()
    try:
        s.enter()
        s.run("echo SWITCHME", b"SWITCHME\r\n")
        s.leave()
        open_peek(s, "SWITCHME")
        at = s.mark()
        s.send(CTRL_RB, 0.2)
        s.wait_raw(LEAVE_ALT, at)  # 서브셸 화면으로 전환
        s.run("echo BACKIN", b"BACKIN\r\n")
        s.leave()
        assert not has(s, "서브셸 화면 (읽기 전용")
        s.send(F10, 0.3)
        s.finish()
        logs.append("3. 오버레이에서 Ctrl+] : 오버레이를 닫고 서브셸 화면으로 전환, 다시 Ctrl+] 로 패널 복귀")
    finally:
        s.close()


def t4_live_refresh(logs):
    s = sess()
    try:
        s.enter()
        s.send(b"sleep 1.2; echo LATEOUT$((7*6))\r", 0.1)
        s.leave()  # 셸은 아직 sleep 중
        open_peek(s, "sleep")
        start = time.monotonic()
        s.wait_screen("LATEOUT42", 6)  # 키를 누르지 않아도 100ms 주기로 갱신된다
        took = time.monotonic() - start
        assert took < 3.0, took
        close_peek(s)
        logs.append(f"4. 백그라운드 출력: 오버레이가 열린 채 셸이 1.2초 뒤 출력한 LATEOUT42 가 키 입력 없이 반영됨({took:.2f}s)")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t5_colors_and_ls(logs):
    s = sess()
    try:
        (s.left / "plainfile.txt").write_text("x")
        (s.left / "subdir").mkdir()
        s.enter()
        s.run(f"cd {s.left}", PROMPT)
        s.run("ls --color=always", b"subdir", timeout=6)
        s.run("printf '\\033[1;31mREDBOLD\\033[0m \\033[38;5;200mIDX\\033[0m \\033[38;2;1;2;3mRGB\\033[0m\\n'", b"RGB")
        s.leave()
        at = s.mark()
        open_peek(s, "plainfile.txt")
        assert has(s, "subdir") and has(s, "REDBOLD IDX RGB")
        raw = bytes(s.raw[at:])
        # 색이 오버레이에 SGR 로 전달된다(빨강=31/ANSI 1, 256색 200, 트루컬러 1;2;3)
        assert b"38;5;1m" in raw or b"31m" in raw, raw[-400:]
        assert b"38;5;200m" in raw, raw[-400:]
        assert b"38;2;1;2;3m" in raw, raw[-400:]
        close_peek(s)
        logs.append("5. ls --color / SGR(굵은 빨강, 256색, 트루컬러): 파일 이름이 오버레이에 있고 색 SGR 이 출력됨")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t6_vim(logs):
    if not shutil.which("vim"):
        logs.append("6. vim: 설치되어 있지 않아 건너뜀")
        return
    s = sess()
    try:
        f = s.root / "long.txt"
        f.write_text("".join(f"LINE-{n:03d} body\n" for n in range(1, 200)))
        s.enter()
        s.run(f"vim -u NONE -N -n -i NONE {f}", b"LINE-001", timeout=8)
        s.pump(0.5)
        s.leave()
        open_peek(s, "LINE-010 body")
        # 30행 화면 중 아래 25행이 보인다: 6~29행째 본문 + 상태 줄
        assert has(s, "LINE-020 body") and has(s, "LINE-028 body"), s.screen.text()
        assert not has(s, "LINE-001 body"), "위쪽 행은 잘려야 한다"
        assert has(s, "long.txt")  # 상태 줄
        # vim 이 대체 화면이므로 셸 프롬프트의 echo 줄은 보이지 않는다
        assert not has(s, "vim -u NONE")
        close_peek(s)
        # 종료하면 일반 화면(셸)이 복원된다
        s.enter()
        at = s.mark()
        s.send(b":q!\r", 0.3)
        s.wait_raw(PROMPT, at, timeout=6)
        s.run("echo AFTERVIM", b"AFTERVIM\r\n")
        s.leave()
        open_peek(s, "AFTERVIM")
        assert has(s, "vim -u NONE"), "일반 화면 복원 후에는 명령 줄이 보여야 한다"
        assert not has(s, "LINE-020 body")
        close_peek(s)
        logs.append("6. vim: 대체 화면의 본문 줄(LINE-010~028)·상태 줄이 오버레이에 보이고 위쪽 행은 잘림, 종료 후 일반 화면(셸 명령 줄) 복원")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t7_less_htop(logs):
    for prog in ("less", "htop"):
        if not shutil.which(prog):
            logs.append(f"7. {prog}: 설치되어 있지 않아 건너뜀")
            continue
        s = sess()
        try:
            f = s.root / "less.txt"
            f.write_text("".join(f"LESS-{n:03d} text\n" for n in range(1, 120)))
            s.enter()
            if prog == "less":
                s.run(f"less {f}", b"LESS-001", timeout=8)
                expect, quit_key = "LESS-010 text", b"q"
            else:
                s.send(b"TERM=xterm htop\r", 0.1)
                s.wait_re(rb"PID", 0, 8)
                expect, quit_key = "PID", b"q"
            s.pump(0.5)
            s.leave()
            open_peek(s, expect)
            if prog == "less":
                assert has(s, "LESS-020 text") and not has(s, "LESS-001 text")
            else:
                assert has(s, "Command") or has(s, "CPU"), s.screen.text()
            close_peek(s)
            s.enter()
            at = s.mark()
            s.send(quit_key, 0.3)
            s.wait_raw(PROMPT, at, timeout=6)
            s.leave()
            logs.append(f"7. {prog}: 실행 중 화면의 핵심 텍스트({expect})가 오버레이에 보이고 종료 후 프롬프트 복원")
            s.send(F10, 0.3)
            s.finish()
        finally:
            s.close()


def t8_resize_and_repeat(logs):
    s = sess()
    try:
        s.enter()
        s.run("echo RESIZED1", b"RESIZED1\r\n")
        s.leave()
        open_peek(s, "RESIZED1")
        # 오버레이가 열린 채 창 크기 변경(SIGWINCH 는 sel 에만 보낸다)
        for rows, cols in ((40, 120), (24, 80), (14, 62), (30, 110)):
            fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
            s.proc.send_signal(signal.SIGWINCH)
            s.pump(0.3)
            assert s.proc.poll() is None, "크기 변경 뒤 sel 이 죽었습니다"
        # 너무 작은 크기에서도 크래시 없음
        fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 8, 40, 0, 0))
        s.proc.send_signal(signal.SIGWINCH)
        s.pump(0.3)
        assert s.proc.poll() is None
        fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 110, 0, 0))
        s.proc.send_signal(signal.SIGWINCH)
        s.pump(0.3)
        s.send(b"x", 0.3)
        # 서브셸 안에서 바뀐 크기는 에뮬레이터 크기에 반영된다
        fcntl.ioctl(s.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 26, 90, 0, 0))
        time.sleep(0.2)
        s.enter()
        s.run("stty size", b"26 90\r\n")
        s.run("echo AFTERRESIZE", b"AFTERRESIZE\r\n")
        s.leave()
        open_peek(s, "AFTERRESIZE")
        close_peek(s)
        # 반복 열기/닫기
        for _ in range(15):
            open_peek(s, "AFTERRESIZE")
            close_peek(s)
        logs.append("8. 크기 변경: 오버레이 열린 채 40x120/24x80/14x62/8x40 변경에도 sel 생존, 변경된 크기로 오버레이 정상, 15회 반복 열기/닫기")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def t9_shell_exit_while_open_and_quit(logs):
    s = sess()
    try:
        s.enter()
        s.run("echo ALIVE", b"ALIVE\r\n")
        s.send(b"exit\r", 0.5)
        s.wait_screen("서브셸이 종료되었습니다")
        s.send(F12, 0.3)
        s.wait_screen("서브셸이 실행 중이 아닙니다")
        logs.append("9. 셸 종료 뒤 오버레이 요청: 안내만 표시, 크래시 없음")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def main():
    if not Path(ps.SEL).exists():
        sys.exit(f"{ps.SEL} 가 없습니다. 먼저 cargo build 하세요")
    before = set(proc_table())
    logs = []
    for t in (t1_no_shell_message, t2_echo_cd_clear, t3_ctrl_bracket_switch, t4_live_refresh,
              t5_colors_and_ls, t6_vim, t7_less_htop, t8_resize_and_repeat,
              t9_shell_exit_while_open_and_quit):
        started = time.monotonic()
        t(logs)
        print(f"[ok] {t.__name__} ({time.monotonic() - started:.1f}s)", flush=True)
    print("\n".join(logs))
    time.sleep(0.5)
    stray = [(p, cmdline(p)) for p in proc_table() if p not in before and alive(p)
             and ("sel-pty-sub-" in cmdline(p) or "SELPROMPT" in cmdline(p))]
    assert not stray, stray
    print("OK")


if __name__ == "__main__":
    main()
