"""설정에 언어가 없는 기본 영어 화면과 양방향 전환을 실제 PTY로 확인한다."""
from pty_subshell import Session, F10


def switch(config, initial, query, digit, expected):
    s = Session(config=config, sel_env={"SEL_LANGUAGE": ""})
    try:
        s.wait_screen(initial)
        s.send(b"\x1b9")
        s.send(query.encode())
        s.send(b"\r")
        s.wait_screen("Language / 언어")
        s.send(b"l")
        s.wait_screen("2  한국어")
        s.send(digit + b"\r")
        s.wait_screen(expected)
        s.send(F10)
        s.finish()
        return (s.root / "config.toml").read_text()
    finally:
        s.close()


if __name__ == "__main__":
    ko = switch("# keep\n", "Name", "settings", b"2", "언어 설정을 저장했습니다")
    assert 'language = "ko"' in ko and "# keep" in ko
    en = switch(ko, "이름", "언어", b"1", "Language saved")
    assert 'language = "en"' in en and "# keep" in en
    print("언어 변경과 재시작 검증 통과")
