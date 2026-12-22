"""cargo build 후 python3 tests/pty_archive.py 실행.
한글·공백 이름이 든 zip 과 tar.gz 를 실제 PTY 에서 진입/탐색/F3/복사/나가기까지 확인한다.
SEL_TEST_EXTERNAL_PAGER=1 로 실행하면 외부 뷰어와 임시 파일 정리도 검사한다.
화면은 아주 작은 VT 해석기(커서 이동과 글자 출력만)로 재구성해 글자 단위로 검사한다."""
import fcntl
import os
import re
import select
import shutil
import struct
import subprocess
import tarfile
import tempfile
import termios
import time
import unicodedata
import zipfile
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


def make(root: Path, kind: str):
    src = root / "원본 폴더"
    dst = root / "대상 폴더"
    src.mkdir()
    dst.mkdir()
    work = root / "work"
    (work / "폴더 하나").mkdir(parents=True)
    (work / "빈 폴더").mkdir()
    (work / "폴더 하나" / "파일 둘.txt").write_text("본문 하나\n둘째 줄\n")
    (work / "영문.txt").write_text("english\n")
    (work / "링크").symlink_to("/etc/passwd")
    name = "한글 압축." + kind
    if kind == "zip":
        with zipfile.ZipFile(src / name, "w", zipfile.ZIP_DEFLATED) as z:
            for p in sorted(work.rglob("*")):
                if p.is_symlink():
                    info = zipfile.ZipInfo(str(p.relative_to(work)))
                    info.create_system = 3
                    info.external_attr = 0o120777 << 16
                    z.writestr(info, os.readlink(p))
                else:
                    z.write(p, str(p.relative_to(work)))
    else:
        with tarfile.open(src / name, "w:gz") as t:
            for p in sorted(work.rglob("*")):
                t.add(p, arcname=str(p.relative_to(work)), recursive=False)
    (src / "일반.txt").write_text("plain\n")
    return src, dst, name


def scenario(kind: str, logs: list):
    root = Path(tempfile.mkdtemp(prefix="sel-pty-archive-"))
    try:
        src, dst, name = make(root, kind)
        state = root / "state"
        state.mkdir()
        viewed = root / "viewed.txt"
        pager = root / "pager.sh"
        pager.write_text(f'#!/bin/sh\ncp "$1" "{viewed}"\nls -ld "$(dirname "$1")" >> "{root}/stage-perm.txt"\necho "$1" > "{root}/stage-path.txt"\n')
        pager.chmod(0o755)
        cwd_file = root / "cwd.txt"
        cfg = root / "viewer.toml"
        internal = os.environ.get("SEL_TEST_EXTERNAL_PAGER") != "1"
        cfg.write_text(f"[viewer]\ninternal={str(internal).lower()}\n")
        s = Session(["--keys", "classic", "--config", str(cfg), "--cwd-file", str(cwd_file), str(src), str(dst)],
                    {"XDG_STATE_HOME": str(state), "PAGER": str(pager), "TERM": "xterm-256color"})
        try:
            s.wait_for("classic")
            # 진입
            # 이름에 공백이 있어 `cd`(인자 1개 규칙)가 아니라 커서를 옮겨 Enter 로 연다.
            s.send(b"\x1b[B", 0.2)
            s.send(b"\x1b[B", 0.2)
            s.send(b"\r", 0.8)
            s.wait_for(f"{name}:/")
            screen = s.screen.text()
            assert "[압축]" in screen, screen
            for expected in ("폴더 하나", "빈 폴더", "영문.txt", "링크"):
                assert expected in screen, (expected, screen)
            logs.append(f"[{kind}] 진입 후 제목/배지/목록 확인")
            # 압축 안 이동과 F3 보기
            s.send(b"\x1b[B", 0.2)
            s.send(b"\x1b[B", 0.2)
            s.send(b"\r", 0.6)
            s.wait_for(f"{name}:/폴더 하나")
            assert "파일 둘.txt" in s.screen.text(), s.screen.text()
            s.send(b"\x1b[B", 0.3)  # 아래: '..' → 파일
            s.send(b"\x1bOR", 1.2)  # F3
            if internal:
                s.wait_for("둘째 줄")
                assert "UTF-8" in s.screen.text()
                assert not viewed.exists()
                s.send(b"q")
                s.wait_for("[압축]")
                logs.append("F3 내장 뷰어 본문과 패널 복귀 확인")
            else:
                end = time.monotonic() + 5
                while not viewed.exists() and time.monotonic() < end:
                    s.pump(0.2)
                assert viewed.read_text() == "본문 하나\n둘째 줄\n", viewed.read_text() if viewed.exists() else "뷰어 미실행"
                staged = Path((root / "stage-path.txt").read_text().strip())
                assert "drwx------" in (root / "stage-perm.txt").read_text(), (root / "stage-perm.txt").read_text()
                s.pump(0.8)
                assert not staged.exists() and not staged.parent.exists(), "뷰어 종료 후 임시 디렉터리가 남았습니다"
                logs.append(f"[{kind}] F3: 뷰어가 본문을 받았고 0700 임시 디렉터리는 종료 후 삭제됨")
            # 복사(=해제): 파일 하나
            s.send(b"\x1b[15~", 0.5)  # F5
            s.send(b"\r", 0.5)      # 대상 확인
            s.send(b"\r", 1.0)      # 복사 확인(기본 예)
            copied = dst / "파일 둘.txt"
            assert copied.read_text() == "본문 하나\n둘째 줄\n", list(dst.iterdir())
            # 위로 올라가 전체 표시(+) 후 복사: 폴더·빈 폴더·파일·링크
            s.send("cd ..\r".encode(), 0.6)
            s.wait_for(f"{name}:/")
            s.send(b"+", 0.3)
            s.send(b"\x1b[15~", 0.5)  # F5
            s.send(b"\r", 0.5)
            s.send(b"\r", 1.2)
            assert (dst / "폴더 하나" / "파일 둘.txt").read_text() == "본문 하나\n둘째 줄\n"
            assert (dst / "빈 폴더").is_dir()
            assert (dst / "영문.txt").read_text() == "english\n"
            assert not (dst / "링크").exists() and not (dst / "링크").is_symlink(), "링크가 해제되었습니다"
            assert "링크·특수 항목 1개 건너뜀" in s.screen.text(), s.screen.text()
            logs.append(f"[{kind}] 복사: 폴더/빈 폴더/파일 해제, 링크는 건너뜀 + 요약 문구 확인")
            # 나가기: '..' 로 루트를 벗어나면 로컬 디렉터리, 커서는 압축 파일에
            s.send(b"\x1b[H", 0.2)
            s.send(b"\r", 0.8)
            end = time.monotonic() + 3
            while "[압축]" in s.screen.text().split("\n")[0][:COLS // 2] and time.monotonic() < end:
                s.pump(0.2)
            top = s.screen.text().split("\n")[0]
            assert "원본 폴더" in top and "[압축]" not in top[: COLS // 2], top
            assert name in s.screen.text()
            logs.append(f"[{kind}] 나가기: 제목이 로컬 경로로 복귀, 압축 파일이 목록에 보임")
            s.send(b"\x1b0", 0.6)
            assert s.proc.wait(timeout=3) == 0
            assert cwd_file.read_bytes() == str(src).encode(), cwd_file.read_bytes()
            logs.append(f"[{kind}] 종료 후 --cwd-file = 로컬 원본 폴더")
        finally:
            s.close()
    finally:
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    logs = []
    for kind in ("zip", "tar.gz"):
        scenario(kind, logs)
    print("\n".join(logs))
    print("OK")
