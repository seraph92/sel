"""cargo build 후 python3 tests/pty_profile.py 실행 (실제 target/debug/sel 을 PTY 하네스로 구동).
Phase 2f 실행 중 키 프로파일 변경 통합 검증. 하네스는 tests/pty_subshell.py 의 Session 을 재사용한다
(HOME, XDG_STATE_HOME, --config 모두 임시 디렉터리). 사용자의 실제 설정 파일은 읽기 전용 stat 으로만 비교한다."""
import hashlib
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pty_subshell as ps  # noqa: E402
from pty_subshell import F10, Session, proc_table, alive, cmdline  # noqa: E402

CTRL_K = b"\x0b"
CTRL_X = b"\x18"
ESC9 = b"\x1b9"


def compact(s):
    return "".join(s.split())


def has(s, needle):
    return compact(needle) in compact(s.screen.text())


def real_config_state():
    p = Path.home() / ".config/sel/config.toml"
    if not p.exists():
        return None
    st = p.stat()
    return (st.st_mtime_ns, st.st_size, hashlib.sha256(p.read_bytes()).hexdigest())


def open_dialog(s):
    s.send(ESC9, 0.2)
    s.send("키 프로파일".encode(), 0.2)
    s.send(b"\r", 0.2)
    s.wait_screen("이번 실행에만 적용")


def t1_switch_and_back(logs):
    s = Session(config="[general]\nambiguous_wide = false  # 내 주석\n", keys="classic")
    cfg = s.root / "config.toml"
    try:
        s.send(CTRL_K, 0.3)
        s.wait_screen("연결")
        s.send(b"\x1b", 0.3)
        s.send(CTRL_X, 0.3)
        assert not has(s, "명령 히스토리"), s.screen.text()
        open_dialog(s)
        assert has(s, "NC/MC호환") and has(s, "원격개발터미널") and "●" in s.screen.text()
        s.send(b"\x1b[B\x1b[B", 0.2)
        s.send(b"\r", 0.3)
        s.wait_screen("[remote]")
        s.wait_screen("키 프로파일을 remote로 바꿨습니다")
        assert cfg.read_text() == "[general]\nambiguous_wide = false  # 내 주석\n"  # Enter 는 저장하지 않는다
        # remote: ctrl+k 무동작, ctrl+x = 히스토리
        s.send(CTRL_K, 0.3)
        assert not has(s, "user@host"), s.screen.text()
        s.send(CTRL_X, 0.3)
        s.wait_screen("명령 히스토리")
        s.send(b"\x1b", 0.3)
        logs.append("1. classic -> remote(Enter): 상태줄 [remote], ctrl+k 무동작, ctrl+x 히스토리, 파일 불변")
        # ReloadConfig 뒤에도 유지
        s.send(ESC9, 0.2)
        s.send("설정 다시".encode(), 0.2)
        s.send(b"\r", 0.4)
        s.wait_screen("설정을 다시 읽었습니다")
        assert has(s, "[remote]")
        logs.append("2. 설정 다시 읽기 뒤에도 [remote] 유지")
        # 다시 classic 으로, s 저장
        open_dialog(s)
        s.send(b"1", 0.2)
        s.send(b"s", 0.3)
        s.wait_screen("[classic]")
        s.wait_screen("저장했습니다")
        assert has(s, "--keys/SEL_KEYS") , s.screen.text()
        text = cfg.read_text()
        assert text == "[general]\nkeys = \"classic\"\nambiguous_wide = false  # 내 주석\n", repr(text)
        s.send(CTRL_K, 0.3)
        s.wait_screen("연결")
        s.send(b"\x1b", 0.3)
        logs.append("3. remote -> classic(s): 임시 --config 에 keys 한 줄만 추가, 주석 보존, --keys 우선 안내 표시")
        # 취소
        open_dialog(s)
        s.send(b"3", 0.2)
        s.send(b"\x1b", 0.3)
        assert has(s, "[classic]") and not has(s, "이번 실행에만 적용")
        assert cfg.read_text() == text
        logs.append("4. Esc 취소: 프로파일과 파일 모두 불변")
        s.send(F10, 0.3)
        s.finish()
    finally:
        s.close()


def main():
    if not Path(ps.SEL).exists():
        sys.exit(f"{ps.SEL} 가 없습니다. 먼저 cargo build 하세요")
    before = set(proc_table())
    real = real_config_state()
    logs = []
    for t in (t1_switch_and_back,):
        started = time.monotonic()
        t(logs)
        print(f"[ok] {t.__name__} ({time.monotonic() - started:.1f}s)", flush=True)
    print("\n".join(logs))
    assert real_config_state() == real, "사용자 실제 설정 파일이 바뀌었습니다"
    print("사용자 설정 파일 불변:", "없음" if real is None else "해시 동일")
    time.sleep(0.5)
    stray = [(p, cmdline(p)) for p in proc_table() if p not in before and alive(p)
             and ("sel-pty-sub-" in cmdline(p) or "SELPROMPT" in cmdline(p))]
    assert not stray, stray
    print("OK")


if __name__ == "__main__":
    main()
