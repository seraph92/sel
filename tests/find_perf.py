"""release 실행 파일로 5만 파일 검색의 첫 화면과 키 응답을 측정한다."""
import fcntl
import os
from pathlib import Path
import select
import struct
import subprocess
import tempfile
import termios
import time


def measure(root, config):
    master, slave = os.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 120, 0, 0))
    proc = subprocess.Popen(
        ["target/release/sel", "--keys", "classic", "--config", config, root, root],
        stdin=slave, stdout=slave, stderr=slave,
    )

    def until(marker):
        data = bytearray()
        deadline = time.monotonic() + 4
        while marker not in data:
            assert select.select([master], [], [], max(0, deadline - time.monotonic()))[0], data[-300:]
            data.extend(os.read(master, 65536))
        return data

    try:
        until(b"classic")
        os.write(master, b"\x1bOQ")
        until(b"Ctrl+B")
        start = time.monotonic()
        os.write(master, b"z")
        until(b"report")
        first = time.monotonic()
        os.write(master, "힣".encode())
        until("힣".encode())
        response = time.monotonic() - first
        print(f"5만 파일 첫 결과 {(first-start)*1000:.2f} ms, 질의 수정 {response*1000:.2f} ms")
        os.write(master, b"\x1b")
        time.sleep(0.1)
        os.write(master, b"\x1b0")
        assert proc.wait(timeout=3) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


with tempfile.TemporaryDirectory() as tmp:
    config = Path(tmp) / "config.toml"
    config.write_text("[search]\nmax_results=60000\n")
    tree = Path(tmp) / "tree"
    for i in range(500):
        folder = tree / str(i)
        folder.mkdir(parents=True)
        for j in range(100):
            (folder / f"zreport{j:03}").touch()
    measure(tree, config)
