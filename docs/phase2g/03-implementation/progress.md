# Phase 2g 진행

| 항목 | 상태 |
|---|---|
| 프로파일 `remote-win`, `remote-mac`(키마다 근거 주석) | 완료 |
| 구두점 키(`keys_when_cmdline_empty`), 명령줄에 글자가 있으면 문자 입력 | 완료 |
| 예약 키 상수 `src/input/reserved.rs` + 프로파일이 쓰지 않음을 검사하는 테스트 | 완료 |
| 프로파일 변경 대화상자 5개 항목, `1~5` 안내 | 완료 |
| `--keys`/`SEL_KEYS`/`[general] keys`/저장에서 새 이름 인식, 도움말 사용법 | 완료 |
| 점검 모드 `sel --keytest --check <프로파일>`(상태 기계 + TUI + 종료 후 보고) | 완료 |
| README(프로파일 표 5개, 환경별 가이드, 점검 사용법, 추정의 한계) | 완료 |
| PTY `tests/pty_keycheck.py` | 완료 |

## 미구현·제한
- 예약 키 표는 추정이다. 실제 호스트 동작은 사용자 PC의 `--keytest --check`로만 확정할 수 있다(Linux 개발 환경에서 검증 불가).
- 점검 결과를 설정 파일에 자동 저장하지 않는다(설계: 화면 출력만).
- 자동 감지로 `remote-win`/`remote-mac`을 고르지 않는다(Q4).
- `.`·`/` 첫 글자 충돌(Q1), `remote-win`의 F2~F4 도달 미확인(Q2).
