# P2c-02 구현 계획

## 공통 규칙
- 기존 테스트 파일 수정 금지(예외: `Action::ALL` 길이 단언 39→40 — 사전 승인, tests/input.rs 의 해당 값 한 곳). 동결 시그니처 유지(`docs/phase2b/02-design/01-vfs.md` §0).
- `unsafe`는 `src/pty.rs` 에서만 새로 허용(SAFETY 주석 필수), 기존 3곳 불변. 새 의존성 금지(`libc` 는 기존).
- 완료 조건: fmt, clippy -D warnings, cargo test, `tests/pty.py`, `SEL_TEST_VIM=1 tests/pty.py`, `tests/pty_subshell.py`, release `large_dir.py` ±20%, 테스트 후 셸/ssh 프로세스 누수 0.
- 문서: README(키 표 `Subshell` 행, `[subshell]` 설정, 한계), `AGENTS.md` 의 unsafe 규칙 문구 갱신, `docs/phase2c/03-implementation/{progress,deviations,questions,summary}.md`.

## 마일스톤
- **C0 PTY 계층**: `src/pty.rs` + 단위 테스트(생성/크기/그룹/정리). 아직 UI 연결 없음.
- **C1 서브셸 상태 기계와 중계**: `src/subshell.rs`, 액션/키(`ctrl+]` 별칭)/팔레트/README 표, 중계 루프, 복귀·종료·정리, 터미널 복원, `[subshell]` 설정, cwd 동기화, 종료 확인 연동. `tests/pty_subshell.py` 10항목. 수용: 분석 §4 전부.
- **C2 최종 검증과 문서**: 반복 테스트, 누수 점검, summary.md, 사용자 확인 절차.
