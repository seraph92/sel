"""cargo build 후 python3 tests/pty_remote_edit.py 실행.
사용자 권한 임시 sshd 2개에 실제 PTY 로 접속해 (1) 서버 A→서버 B 복사/이동, (2) 원격 파일 편집(F4)을
확인한다. 편집기는 환경변수 EDITOR/VISUAL 에 지정한 시험용 스크립트다. sshd 가 없으면 건너뜀을 출력하고
성공(0)으로 끝난다. 이 스크립트가 띄운 sshd 와 그 자식만 종료한다."""
import hashlib
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pty_sftp import KEYGEN, SSHD, Session, children, start_sshd, wait_gone  # noqa: E402

EDITOR = """#!/bin/sh
f="$1"
echo "$f" >> "$SEL_EDIT_LOG"
case "$(basename "$f")" in
  noop*) ;;
  conflict*) printf '서버가 바뀜\\n' >> "$SEL_REMOTE_DIR/$(basename "$f")"; printf '내 편집\\n' >> "$f" ;;
  *) printf '추가한 줄\\n' >> "$f" ;;
esac
"""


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


def squeeze(s):
    return s.screen.text().replace(" ", "")


def goto(s, files, name):
    s.send(b"\x1b[H", 0.2)
    for _ in range(1 + sorted(files).index(name)):
        s.send(b"\x1b[B", 0.12)


def scenario(logs):
    root = Path(tempfile.mkdtemp(prefix="sel-pty-redit-"))
    sshds = []
    try:
        if not (os.path.exists(SSHD) and os.path.exists(KEYGEN)):
            logs.append("skipped: sshd 또는 ssh-keygen 이 없습니다")
            return
        dirs = {}
        for tag in ("A", "B"):
            d = root / f"server{tag}"
            d.mkdir()
            p = start_sshd(d)
            if p is None:
                logs.append("skipped: sshd 를 기동하지 못했습니다")
                return
            sshds.append(p)
            dirs[tag] = d
        ra, rb = root / "A 홈", root / "B 홈"
        ra.mkdir()
        rb.mkdir()
        files = ["가나.bin", "noop.txt", "conflict.txt", "한글 편집.txt", "버릴것.txt"]
        (ra / "가나.bin").write_bytes(os.urandom(5 * 1024 * 1024))
        for n in files[1:]:
            (ra / n).write_text("원래 내용\n")
        # 두 서버를 한 ssh 설정에 합친다(별칭 selA, selB).
        cfgtxt = ""
        for tag in ("A", "B"):
            t = (dirs[tag] / "ssh_config").read_text().replace("Host selhost", f"Host sel{tag}")
            cfgtxt += t.replace("known_hosts", f"known_hosts{tag}") + "\n"
        (root / "ssh_config").write_text(cfgtxt)
        cfg = root / "config.toml"
        cfg.write_text(f'[remote]\nssh_config = "{root}/ssh_config"\nconnect_timeout_secs = 5\nrequest_timeout_secs = 10\n\n'
                       f'[[remote.bookmarks]]\nname = "서버 A"\ntarget = "selA"\npath = "{ra}"\n\n'
                       f'[[remote.bookmarks]]\nname = "서버 B"\ntarget = "selB"\npath = "{rb}"\n')
        editor = root / "editor.sh"
        editor.write_text(EDITOR)
        editor.chmod(0o755)
        log = root / "edit.log"
        log.write_text("")
        state = root / "state"
        state.mkdir()
        s = Session(["--keys", "classic", "--config", str(cfg), str(root), str(root)],
                    {"XDG_STATE_HOME": str(state), "TERM": "xterm-256color", "VISUAL": str(editor),
                     "EDITOR": str(editor), "SEL_EDIT_LOG": str(log), "SEL_REMOTE_DIR": str(ra)})
        try:
            s.wait_for("classic")
            s.send(b"\x0b", 0.4)  # 왼쪽 패널 → 서버 A
            s.wait_for("서버 A")
            s.send(b"\r", 0.3)
            s.wait_for("[SFTP]", timeout=15)
            s.wait_for("가나.bin")
            s.send(b"\t", 0.3)
            s.send(b"\x0b", 0.4)  # 오른쪽 패널 → 서버 B
            s.wait_for("서버 B")
            s.send(b"\x1b[B", 0.2)
            s.send(b"\r", 0.3)
            s.wait_for("[SFTP]", timeout=15)
            s.send(b"\t", 0.3)
            logs.append("접속: 왼쪽=서버 A, 오른쪽=서버 B(서로 다른 sshd/포트/폴더)")
            # 1) 서버 A → 서버 B 복사(F5)
            goto(s, files, "가나.bin")
            s.send(b"\x1b[15~", 0.6)
            s.send(b"\r", 0.6)
            t = squeeze(s)
            assert "에서서버(" in t and "1개항목을복사하시겠습니까" in t, s.screen.text()
            logs.append("F5: 확인 대화상자에 'sftp 서버(A)에서 서버(B)로' 방향 표시")
            s.send(b"\r", 1.0)
            assert wait_until(lambda: (rb / "가나.bin").exists() and not list(rb.glob(".*.sel-part")), 25, s)
            s.pump(0.5)
            assert sha(ra / "가나.bin") == sha(rb / "가나.bin")
            assert (ra / "가나.bin").exists()
            logs.append("A→B 복사: 5 MiB 파일 해시 일치, 원본 유지, .sel-part 잔재 없음")
            # 이동(F6): 한글 편집.txt 는 이후 편집 시험에 쓰므로 버릴것.txt 를 옮긴다.
            goto(s, files, "버릴것.txt")
            s.send(b"\x1b[17~", 0.6)
            s.send(b"\r", 1.5)
            assert wait_until(lambda: (rb / "버릴것.txt").exists() and not (ra / "버릴것.txt").exists(), 10, s)
            assert (rb / "버릴것.txt").read_text() == "원래 내용\n"
            files.remove("버릴것.txt")
            logs.append("A→B 이동(F6): 대상에 생기고 원본 삭제됨")
            # 2) 원격 편집: 한글 이름 파일
            s.send(b"\x1b[H", 0.2)
            s.pump(0.5)
            goto(s, files, "한글 편집.txt")
            s.send(b"\x1b[14~", 1.5)  # F4
            s.wait_for("서버에 저장하시겠습니까", timeout=10)
            t = squeeze(s)
            assert "'한글편집.txt'" in t and "수정되었습니다" in t and "[저장]버리기" in t, s.screen.text()
            assert (ra / "한글 편집.txt").read_text() == "원래 내용\n"
            logs.append("F4: 한글 이름 파일 편집 후 '수정되었습니다. 저장하시겠습니까? [저장] 버리기' 표시, 서버는 아직 원본")
            s.send(b"\r", 1.5)
            assert wait_until(lambda: (ra / "한글 편집.txt").read_text() == "원래 내용\n추가한 줄\n", 8, s)
            tmp = Path(log.read_text().splitlines()[0])
            assert not tmp.exists() and not tmp.parent.exists(), tmp
            logs.append("저장: 서버 내용 갱신, 임시 파일·폴더 삭제")
            # 변경 없음
            n0 = len(log.read_text().splitlines())
            goto(s, files, "noop.txt")
            s.send(b"\x1b[14~", 1.5)
            assert len(log.read_text().splitlines()) == n0 + 1
            assert "저장하시겠습니까" not in s.screen.text(), s.screen.text()
            assert (ra / "noop.txt").read_text() == "원래 내용\n"
            logs.append("변경 없음: 편집기만 열고 닫으면 저장 질문 없음")
            # 서버 쪽 충돌: Enter(저장) → 덮어쓰기 질문(기본 아니오) → Enter → 보존 안내
            goto(s, files, "conflict.txt")
            s.send(b"\x1b[14~", 1.5)
            s.wait_for("서버에 저장하시겠습니까", timeout=10)
            s.send(b"\r", 1.2)
            s.wait_for("덮어쓰시겠습니까", timeout=10)
            assert "서버의파일이편집중에변경되었습니다" in squeeze(s)
            s.send(b"\r", 1.0)  # 기본 아니오
            t = squeeze(s)
            assert "보존했습니다" in t and "sel-keep-" in t, s.screen.text()
            assert (ra / "conflict.txt").read_text() == "원래 내용\n서버가 바뀜\n"
            kept = Path(log.read_text().splitlines()[-1])
            kept_dir = next(p for p in kept.parent.parent.glob("sel-keep-*") if (p / "conflict.txt").exists())
            assert "내 편집" in (kept_dir / "conflict.txt").read_text()
            shutil.rmtree(kept_dir)
            s.send(b"\r", 0.5)
            logs.append("충돌: 서버 쪽 변경 시 '덮어쓰시겠습니까?'(기본 아니오) → 아니오면 서버 유지, 편집본은 sel-keep-* 에 보존되고 경로 안내")
            # 종료
            s.send(b"\x1b0", 0.8)
            assert s.proc.wait(timeout=5) == 0
            logs.append("종료: 정상(종료 코드 0)")
        finally:
            s.close()
        for p in sshds:
            kids = descendants(p.pid)
            assert wait_gone(kids, 5), f"연결 자식이 남았습니다: {kids}"
    finally:
        for p in sshds:
            if p.poll() is None:
                for k in descendants(p.pid):
                    try:
                        os.kill(k, 9)
                    except ProcessLookupError:
                        pass
                p.kill()
                p.wait()
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    logs = []
    scenario(logs)
    print("\n".join(logs))
    print("OK")
