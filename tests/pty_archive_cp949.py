"""cargo build 후 python3 tests/pty_archive_cp949.py 실행.
UTF-8 플래그가 없는 CP949 이름의 zip 을 실제 PTY 에서 열어 한글 목록·안내·해제 결과를 확인한다.
화면 재구성 도구는 tests/pty_archive.py 의 것을 재사용한다."""
import os
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_archive import COLS, Session  # noqa: E402

# (자리 표시 이름, 실제 CP949 바이트). 길이가 같아야 파일 안에서 바이트 치환이 된다.
NAMES = {
    "AAAA.txt": "한글.txt".encode("cp949"),
    "BBBB/": "자료/".encode("cp949"),
    "BBBB/CCCCCCC": "자료/문서.md".encode("cp949"),
}


def make_zip(path: Path):
    for ph, raw in NAMES.items():
        assert len(ph.encode()) == len(raw), (ph, raw)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as z:
        z.writestr("BBBB/", b"")
        z.writestr("BBBB/CCCCCCC", "문서 본문\n".encode())
        z.writestr("AAAA.txt", "한글 본문\n".encode())
    data = path.read_bytes()
    for ph, raw in sorted(NAMES.items(), key=lambda kv: -len(kv[0])):
        data = data.replace(ph.encode(), raw)
    path.write_bytes(data)
    with zipfile.ZipFile(path) as z:  # 플래그 비트가 꺼져 있는지 확인(cp437 로 읽힘)
        assert all(not (i.flag_bits & 0x800) for i in z.infolist())


def main():
    root = Path(tempfile.mkdtemp(prefix="sel-pty-cp949-"))
    try:
        src, dst, state = root / "src", root / "dst", root / "state"
        for d in (src, dst, state):
            d.mkdir()
        make_zip(src / "cp949.zip")
        s = Session(["--keys", "classic", str(src), str(dst)],
                    {"XDG_STATE_HOME": str(state), "TERM": "xterm-256color"})
        try:
            s.wait_for("classic")
            s.send(b"\x1b[B", 0.2)  # '..' → cp949.zip
            s.send(b"\r", 0.8)
            s.wait_for("cp949.zip:/")
            screen = s.screen.text()
            for expected in ("자료", "한글.txt"):
                assert expected in screen, (expected, screen)
            assert "이름 3개를 CP949로 해석했습니다" in screen, screen
            print("목록: 자료, 한글.txt 가 올바른 한글로 보이고 안내 '이름 3개를 CP949로 해석했습니다' 표시")
            s.send(b"\x1b[B", 0.2)  # 자료
            s.send(b"\x1b[B", 0.2)  # 한글.txt
            s.send(b"\x1b[15~", 0.5)  # F5
            s.send(b"\r", 0.5)
            s.send(b"\r", 1.0)
            out = dst / "한글.txt"
            assert out.read_text() == "한글 본문\n", sorted(p.name for p in dst.iterdir())
            assert [p.name for p in dst.iterdir()] == ["한글.txt"]
            print("해제: dst/한글.txt 가 올바른 UTF-8 이름과 내용으로 생성됨")
            s.send(b"\x1b0", 0.6)
            assert s.proc.wait(timeout=3) == 0
        finally:
            s.close()
        # utf8 모드: 변환하지 않고 원시 바이트 이름을 보존한다.
        cfg = root / "utf8.toml"
        cfg.write_text('[archive]\nname_encoding = "utf8"\n')
        dst2 = root / "dst2"
        dst2.mkdir()
        s = Session(["--keys", "classic", "--config", str(cfg), str(src), str(dst2)],
                    {"XDG_STATE_HOME": str(state), "TERM": "xterm-256color"})
        try:
            s.wait_for("classic")
            s.send(b"\x1b[B", 0.2)
            s.send(b"\r", 0.8)
            s.wait_for("cp949.zip:/")
            screen = s.screen.text()
            assert "한글.txt" not in screen and "CP949로 해석" not in screen, screen
            print("utf8 모드: 변환 없음(원시 이름 유지, 안내 없음)")
            s.send(b"\x1b0", 0.6)
            s.proc.wait(timeout=3)
        finally:
            s.close()
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("OK")


if __name__ == "__main__":
    main()
