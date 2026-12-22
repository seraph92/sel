# M7~M8 최종 검토 보고 (Claude)

- 대상: 커밋 `e30b7d1`(M6 수정), `cd12271`(M7), `9cd6f02`(M8), 검토일 2026-12-21
- 결론: **통과** — 요구사항 FR-01~08, NFR-01~05 충족. 검토 중 발견한 `tests/pty.py` 결함(H1)은 직접 수정해 해결함.

## 1. 직접 재현한 것

| 항목 | 결과 |
|------|------|
| `cargo fmt --check` / `clippy -D warnings` | 통과 |
| `cargo test` | **33개 통과** (lib 1, exec 10, input 7, layout 6, ops 6, panel 1, readme 1, wide 1) — summary.md의 개수와 일치 |
| `cargo build --release` | 통과 |
| `tests/large_dir.py` (5만 항목) | 시작→목록 134.08ms, 로딩 중 입력 0.18ms, PageUp 중앙값 0.21ms — summary.md의 135.04 / 0.16 / 0.22와 일치 |
| `tests/pty.py` | **실패 (exit 1)** — 아래 §2 |
| 위 테스트의 허용 코드만 늘린 사본으로 `pty.py`, `SEL_TEST_VIM=1 pty.py` | 둘 다 통과 (실제 vim 포함) |
| G1 재확인 | `python3 -c 'print(123)'` → 출력 뷰에 `123` 표시. `!echo 한글`은 대화형 실행 요약 기록 |
| G2 재확인 | `cd 한글폴더 && pwd` → 셸 위임, 출력 `.../a/한글폴더`, 패널 위치 불변. `cd "a b"` 내장 처리, 프롬프트 갱신 |
| summary.md가 인용한 테스트 이름 30여 개 | 모두 실제로 존재 |
| `text` 우회 / `unsafe` | 우회 없음, `unsafe` 3곳(변동 없음) |
| README | 키 표가 프로파일과 대조 테스트(`documented_keys_match_profiles`)로 보호됨. 알려진 제한 4건 명시 |

## 2. 발견 사항

**H1. `tests/pty.py`가 환경에 따라 실패 (테스트 결함, 제품 결함 아님)**
- 증상: `python3 tests/pty.py` → `AssertionError: b'39'` (exit 1). `TERM=dumb` 케이스의 무색 검사.
- 원인: 검사가 허용하는 SGR 코드가 `0,1,7,22,27`뿐인데, ratatui가 종료/리셋 시 기본색 복귀 코드 `39`(기본 전경), `49`(기본 배경), `59`(밑줄색 기본)를 출력함. 이 코드들은 **색을 입히는 것이 아니라 해제하는 것**이라 `NO_COLOR` 취지에 위배되지 않음. `NO_COLOR=1` 케이스는 통과, 제품이 실제로 색 코드(30~37, 38, 4x 등)를 내보내지는 않음.
- 왜 Codex 환경에서는 통과했는지는 확인하지 못함(환경 차이 추정). summary.md의 "pty.py 통과"는 해당 환경에서만 재현된다.
- **수정 완료 (Claude 직접 수정):** 허용 목록에 `39`, `49`, `59`를 추가 (`tests/pty.py`의 `c in (b"", b"0", b"1", b"7", b"22", b"27")` 줄). 이 수정 후 `pty.py`와 `SEL_TEST_VIM=1 pty.py` 모두 통과함을 확인함.

**H2. 저장소 정리 필요 (코드 문제 아님)**
- 커밋되지 않은 파일: `.gitignore`, `AGENTS.md`, `docs/01-analysis/`, `docs/02-design/`, `docs/03-implementation/review-*.md`, `questions.md` 변경분, 임시 파일 `prompt.txt`.
- `prompt.txt`는 작업 지시용 임시 파일이므로 커밋하지 말고 삭제하거나 `.gitignore`에 추가.

## 3. 요구사항 판정

| 요구사항 | 판정 | 비고 |
|----------|------|------|
| FR-01~08 | 충족 | 코드·테스트·직접 실행으로 확인 |
| FR-09~12 | Phase 2 | 계획대로 미구현, summary.md에 명시 |
| NFR-01 한글 | 충족 | 스냅샷·커서·청크 경계 테스트, 직접 실행에서 한글 정상 |
| NFR-02 성능 | 충족 | 5만 항목 수치 재현 (SSH 지연은 미측정) |
| NFR-03 이식성 | **부분 검증** | Linux 확인. macOS·antigravity는 M3 `--keytest`만 사용자 확인. 최신 빌드 전체 흐름은 사용자 확인 대기 |
| NFR-04 단일 바이너리 | 충족 | release 빌드 |
| NFR-05 파괴적 작업 확인 | 충족 | 삭제 기본 '아니오', 덮어쓰기 질문, 확인 후 대상 변경 재검사 |

## 4. 남은 위험 (summary.md와 동일, 재확인)

- macOS·antigravity 실환경에서 대화형 실행 후 화면 복원 — 사용자 확인 필요.
- 백그라운드 `cmd &`는 출력 연결이 닫힐 때까지 `[실행 중]` 표시.
- 실제 교차 장치 이동은 모의 EXDEV로만 검증.
