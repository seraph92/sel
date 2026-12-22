"""cargo build 후 python3 tests/pty_archive_more.py 실행.
.tar.xz 와 .7z(시스템 도구 xz/7z 필요)를 실제 PTY 에서 진입/탐색/F3/복사(해제)/나가기까지 확인한다.
pty_archive.py 의 시나리오(진입→F3→복사→나가기)를 그대로 쓰고 샘플 생성만 바꾼다.
도구가 없는 형식은 건너뛴다."""
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import pty_archive as base  # noqa: E402


def sevenz():
    for name in ("7z", "7za", "7zz"):
        if shutil.which(name):
            return name
    return None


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
    if kind == "tar.xz":
        tar = subprocess.Popen(["tar", "-C", str(work), "-cf", "-", "."], stdout=subprocess.PIPE)
        with open(src / name, "wb") as out:
            subprocess.run(["xz", "-c"], stdin=tar.stdout, stdout=out, check=True)
        tar.wait()
    elif kind == "7z":
        subprocess.run([sevenz(), "a", "-bd", "-snl", str(src / name), f"{work}/."],
                       check=True, stdout=subprocess.DEVNULL)
    else:
        raise ValueError(kind)
    (src / "일반.txt").write_text("plain\n")
    return src, dst, name


def leaked():
    out = subprocess.run(["pgrep", "-af", "sel-pty-archive-"], capture_output=True, text=True).stdout
    # pgrep 자신과 이 스크립트는 제외
    return [l for l in out.splitlines() if "pgrep" not in l and "pty_archive_more" not in l]


if __name__ == "__main__":
    base.make = make
    logs = []
    kinds = []
    if shutil.which("xz") and shutil.which("tar"):
        kinds.append("tar.xz")
    else:
        logs.append("건너뜀: xz/tar 없음")
    if sevenz():
        kinds.append("7z")
    else:
        logs.append("건너뜀: 7z 없음")
    for kind in kinds:
        base.scenario(kind, logs)
    assert not leaked(), leaked()
    logs.append("자식 프로세스 누수 없음")
    print("\n".join(logs))
    print("OK")
