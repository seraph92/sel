"""cargo build --release 후 실행하는 실제 디렉터리 및 PTY 응답 측정."""
import fcntl
import os
import select
import statistics
import struct
import subprocess
import tempfile
import termios
import time
from pathlib import Path


def measure(left, right):
    master, slave = os.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 120, 0, 0))
    start = time.monotonic()
    proc = subprocess.Popen(["target/release/sel", "--keys", "classic", left, right],
                            stdin=slave, stdout=slave, stderr=slave)

    def wait_for(marker):
        buf = bytearray()
        while marker not in buf:
            assert select.select([master], [], [], 10)[0], buf[-200:]
            buf.extend(os.read(master, 65536))
        return buf

    try:
        first = wait_for(b"classic")
        assert b"entry00000" not in first
        sent = time.monotonic()
        os.write(master, b"Z")
        typed = wait_for(b"Z")
        response = time.monotonic() - sent
        assert b"entry00000" not in typed
        os.write(master, b"\x7f")
        wait_for(b"entry00000")
        loaded = time.monotonic() - start
        os.write(master, b"\x1b[F")
        wait_for(b"entry49999")
        time.sleep(0.05)
        while select.select([master], [], [], 0)[0]:
            os.read(master, 65536)
        times = []
        for _ in range(100):
            sent = time.monotonic()
            os.write(master, b"\x1b[5~")
            wait_for(b"\x1b[?25h")
            times.append((time.monotonic() - sent) * 1000)
        os.write(master, b"\x1b0")
        assert proc.wait(timeout=3) == 0
        print(f"시작부터 목록 표시 {loaded*1000:.2f} ms, 로딩 중 입력 {response*1000:.2f} ms")
        print(f"PageUp 100회 중앙값 {statistics.median(times):.2f} ms, "
              f"95백분위 {sorted(times)[94]:.2f} ms, 최대 {max(times):.2f} ms")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


with tempfile.TemporaryDirectory() as left, tempfile.TemporaryDirectory() as right:
    for i in range(50000):
        (Path(left) / f"entry{i:05}").touch()
    measure(left, right)
