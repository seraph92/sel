"""cargo build 후 python3 tests/pty.py 실행. 커서 질의에는 응답하지 않는다."""
import fcntl
import os
import re
import select
import struct
import subprocess
import termios
import tempfile
from pathlib import Path
import time
import atexit
import shutil

# 실제 사용자 홈의 히스토리 파일을 건드리지 않도록 상태 디렉터리를 임시로 지정한다.
STATE = tempfile.mkdtemp(prefix="sel-pty-state-")
atexit.register(shutil.rmtree, STATE, True)
os.environ["XDG_STATE_HOME"] = STATE


def check(args, keys, **env):
    master, slave = os.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
    original = termios.tcgetattr(slave)
    proc = subprocess.Popen(["target/debug/sel", *args], stdin=slave, stdout=slave, stderr=slave, env={**os.environ, "SEL_LANGUAGE":"ko", **env})
    data = bytearray()

    def read_until(marker):
        start = len(data)
        end = time.monotonic() + 1.5
        while marker not in data[start:]:
            assert select.select([master], [], [], max(0, end - time.monotonic()))[0], (marker,data[-200:])
            data.extend(os.read(master, 65536))
            assert b"\x1b[6n" not in data, data[-300:]

    try:
        read_until(b"classic")
        for key, marker in keys:
            time.sleep(0.08)
            os.write(master, key)
            read_until(marker)
            if marker == b"classic":
                assert not termios.tcgetattr(slave)[3] & termios.ICANON
        assert proc.wait(timeout=1) == 0
        # 종료 뒤에 나오는 stderr(예: --cwd-file 경고)까지 읽는다. 마커 직후 반환하면 경쟁이 생긴다.
        while select.select([master], [], [], 0.05)[0]:
            chunk = os.read(master, 65536)
            if not chunk:
                break
            data.extend(chunk)
        assert original == termios.tcgetattr(slave)
        if "NO_COLOR" in env or env.get("TERM") == "dumb":
            for codes in re.findall(rb"\x1b\[([0-9;]*)m", data):
                # 39/49/59는 색을 입히지 않고 기본색으로 되돌리는 코드라 무색 모드에서도 나올 수 있다.
                assert all(c in (b"", b"0", b"1", b"7", b"22", b"27", b"39", b"49", b"59") for c in codes.split(b";")), codes

        return bytes(data)
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


if __name__ == "__main__":
    check(["--keys", "classic"], [(b"z", b"z"), (b"\x1b0", b"?1049l")])
    check(["--keys", "classic", "--keytest"], [(b"\x03", b"ctrl+c"), (b"\x03", b"?1049l")])
    if os.environ.get("SEL_TEST_VIM"):
        os.environ["TERM"] = "vt100"
        check(["--keys", "classic"], [
            (b"vim --cmd 'set t_u7= t_RV=' -Nu NONE -i NONE -n -c 'echo 123456'\r", b"123456\x1b"),
            (b":qa!\r", b"classic"),
            (b"z", b"z"),
            (b"\x1b0", b"?1049l"),
        ])

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        name = "한 글 '$"
        target = root / name
        target.write_text("#!/bin/sh\necho RUN_OK\n")
        target.chmod(0o755)
        tool = root / ".tool"
        tool.write_text('#!/bin/sh\nprintf "%s\\n" "$1" >> .args\n')
        tool.chmod(0o755)
        args = ["--keys", "classic", tmp, tmp]
        check(args, [
            (b"\x1b[F", name[-1:].encode()),
            (b"\x1bOR", b"RUN_OK"),
            (b"\x1bOS", b"0x"),
            (b"q", b"classic"),
            (b"\x1b0", b"?1049l"),
        ], PAGER=str(tool))
        assert not (root / ".args").exists()
        cfg = root / ".viewer.toml"
        cfg.write_text("[viewer]\ninternal=false\n")
        check(args + ["--config", str(cfg)], [
            (b"\x1b[F", name[-1:].encode()),
            (b"\x1bOR", b"classic"),
            (b"\x1bOS", b"classic"),
            (b"\r", "Enter를 누르면".encode()),
            (b"\r", b"classic"),
            (b"\x1b0", b"?1049l"),
        ], PAGER=str(tool), VISUAL=str(tool))
        assert (root / ".args").read_text().splitlines() == [str(target)] * 2
        check(args, [
            (b"!true\r", b"classic"),
            (b"z", b"z"),
            (b"\x1b0", b"?1049l"),
        ], SHELL=str(root / "없는셸"))

    with tempfile.TemporaryDirectory() as tmp:
        config = Path(tmp) / "theme.toml"
        config.write_text('[theme.mine]\npanel.fg = "#ffff00"\n')
        for env in [{"NO_COLOR": "1", "TERM":"xterm-256color"}, {"TERM": "dumb"}]:
            check(["--keys", "classic", "--config", str(config), "--theme", "mine"], [(b"\x1b0", b"?1049l")], **env)
            # 무색 모드에서는 출력의 ANSI 색을 버리고 굵게만 반영한다(check가 SGR 코드를 검사).
            check(["--keys", "classic"], [
                (b"printf '\\033[31mred\\033[1;44mB\\033[0m\\n'\r", b"0]"),
                (b"\x1b0", b"?1049l"),
            ], **env)

    check(["--keys", "classic"], [
        (b"!echo ready\r", "Enter를 누르면".encode()),
        (b"\r", b"classic"),
        (b"python3 -c 'print(12345+1)'\r", b"12346"),
        (b"\x1b0", b"?1049l"),
    ])

    # 명령 히스토리: 실행한 명령이 0600 파일에 한 줄씩 저장되고 공백 시작 명령은 제외된다.
    fresh = Path(STATE) / "fresh"
    history = fresh / "sel" / "history"
    check(["--keys", "classic"], [
        (b"echo hist\r", b"0]"),
        (b" echo hidden\r", b"0]"),
        (b"\x1b0", b"?1049l"),
    ], XDG_STATE_HOME=str(fresh))
    assert history.read_text().splitlines() == ["echo hist"], history.read_text()
    assert oct(history.stat().st_mode & 0o777) == "0o600"
    assert oct(history.parent.stat().st_mode & 0o777) == "0o700"

    # --cwd-file / SEL_CWD_FILE: 정상 종료 때만 활성 패널 경로를 원시 바이트로 기록한다.
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        left = root / "한 글 폴더"
        right = root / "오른쪽"
        left.mkdir()
        right.mkdir()
        out = root / "cwd.txt"
        base = ["--keys", "classic"]
        check(base + ["--cwd-file", str(out), str(left), str(right)], [(b"\x1b0", b"?1049l")])
        assert out.read_bytes() == str(left).encode(), out.read_bytes()
        check(base + ["--cwd-file", str(out), str(left), str(right)], [(b"\t", b"\x1b["), (b"\x1b0", b"?1049l")])
        assert out.read_bytes() == str(right).encode(), out.read_bytes()
        env_out = root / "env.txt"
        check(base + [str(left), str(right)], [(b"\x1b0", b"?1049l")], SEL_CWD_FILE=str(env_out))
        assert env_out.read_bytes() == str(left).encode()
        # 옵션이 환경변수보다 우선한다.
        env_out.unlink()
        check(base + ["--cwd-file", str(out), str(right), str(left)], [(b"\x1b0", b"?1049l")], SEL_CWD_FILE=str(env_out))
        assert out.read_bytes() == str(right).encode() and not env_out.exists()
        # 옵션이 없으면 파일을 만들지 않는다.
        before = sorted(p.name for p in root.iterdir())
        saved = os.environ.pop("SEL_CWD_FILE", None)
        check(base + [str(left), str(right)], [(b"\x1b0", b"?1049l")])
        assert sorted(p.name for p in root.iterdir()) == before
        assert not any(p.name.startswith(".") for p in left.iterdir())
        # 쓸 수 없는 경로여도 정상 종료하고 경고만 출력한다.
        data = check(base + ["--cwd-file", "/proc/x/cwd", str(left), str(right)], [(b"\x1b0", b"?1049l")])
        assert "경로를 기록하지 못했습니다".encode() in data, data[-300:]
        # 비정상 종료(SIGKILL)에서는 기존 파일이 바뀌지 않는다.
        out.write_bytes(b"keep")
        master, slave = os.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 100, 0, 0))
        proc = subprocess.Popen(["target/debug/sel", *base, "--cwd-file", str(out), str(left), str(right)],
                                stdin=slave, stdout=slave, stderr=slave)
        try:
            end = time.monotonic() + 3
            buf = bytearray()
            while b"classic" not in buf and time.monotonic() < end:
                if select.select([master], [], [], 0.2)[0]:
                    buf.extend(os.read(master, 65536))
            proc.kill()
            proc.wait()
        finally:
            os.close(master)
            os.close(slave)
        assert out.read_bytes() == b"keep"

    # 백그라운드 명령: 곧 종료로 전이하고 bg:1이 표시되며, 종료 시 확인을 거친다.
    check(["--keys", "classic"], [
        (b"sleep 2 &\r", b"bg:1"),
        (b"\x1b0", "[아".encode()),
        (b"y", b"?1049l"),
    ])
