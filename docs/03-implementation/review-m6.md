# M4~M6 검토 보고 (Claude)

- 대상: 커밋 `bd3a5a2`~`b611a8c` (M3 수정, M4, M5, M6), 검토일 2026-12-21
- 결론: **조건부 통과** — 핵심 흐름은 설계대로 동작. 사용성 결함 2건(G1, G2)은 M7 시작 시 수정.

## 1. 확인한 것

| 항목 | 방법 | 결과 |
|------|------|------|
| fmt / clippy `-D warnings` / test | 직접 실행 | 통과, Rust 테스트 24개 (exec 8, input 7, ops 6, panel 1, wide 1, lib 1) |
| `tests/pty.py` | 직접 실행 | 통과 (exit 0) |
| `text` 우회 / `unsafe` | grep | 우회 없음. `unsafe`는 `libc::kill`, `libc::signal` 3곳, 모두 주석 있음 |
| Ctrl+O 전환 | 의사 터미널(자체 VT 에뮬레이터) 실행 | 명령 실행 시 출력 뷰 자동 전환 → Ctrl+O로 패널 → 다시 Ctrl+O로 출력 복귀 정상 |
| 한글 출력 | `echo 한글 테스트` | 출력 뷰에 정상 표시, 제목에 `[종료 코드 0]` |
| Ctrl+C | `sleep 30` 실행 중 Ctrl+C | 약 0.6초 내 종료, `[시그널 2]` 표시 |
| stdout/stderr 순서, 종료 코드 | `sh -c 'echo out; echo err >&2; exit 3'`, 없는 명령 | `out`, `err` 순서 보존, 종료 코드 3 / 127 |
| 복사 | 한글+공백 파일, 반대 패널로 F5 → 확인 | 정상 복사 |
| 삭제 기본 포커스 | F8 후 Enter | 파일 유지 (기본 '아니오') |
| 편집기 연동 | `it's $x.txt`(따옴표·달러) 위에서 F4 → vim → `:q` | 파일 열림, 복귀 후 패널·커서·화면 정상 |
| 종료 | Esc 0 | exit 0 |
| 구현 품질 | 코드 읽기 | 임시 파일(.sel-part) + 확인 후 대상 변경 재검사, 프로세스 그룹 신호 단계화(INT→TERM→KILL), 교차 FS 이동 trait 추상화, Interactive 복귀 Drop 가드 등 설계 의도에 부합 |

## 2. 발견 사항

### M7 시작 시 수정 (필수)

**G1. 대화형으로 실행된 명령의 출력이 복귀 후 사라짐**
- 재현: `python3 -c 'print(123)'` → `[대화형 실행: ... (종료 코드 0)]` 한 줄만 남고 `123`은 볼 수 없음. `!echo visible?`도 동일.
- 원인: 대화형 판정 목록의 `python3`가 인자와 무관하게 대화형이고, 대화형 실행은 `pause_after=false`라 화면이 즉시 복귀됨.
- 결정(설계 04 §4.1 수정 반영 완료): ① `!` 접두 실행은 `pause_after=true`. ② `python python3 node irb ipython psql mysql sqlite3`는 **인자 없이 단독 입력할 때만** 대화형, 인자가 있으면 Capture. 나머지 목록(vim, less, top, ssh 등)은 현행 유지.

**G2. `cd a && ls` 같은 복합 명령이 잘못 처리됨**
- 재현: `cd 한글폴더 && pwd` → "디렉터리 읽기 실패: No such file or directory". `cd` 뒤 전체(`한글폴더 && pwd`)를 경로로 해석함.
- 결정(설계 04 §4.2 수정 반영 완료): `cd` 단독 또는 `cd <인자 하나>`에 셸 메타문자가 없을 때만 내장 처리, 그 외는 셸에 위임.

### 제한 사항 (수정 불필요, M8 README에 명시)

**G3. 백그라운드 실행(`cmd &`)**: 자식이 출력 파이프를 계속 잡고 있어 백그라운드 프로세스가 끝날 때까지 `[실행 중]`으로 표시됨 (`sleep 3 &`는 약 3초 후 종료 표시). Ctrl+C로 중단 가능. 장시간 백그라운드 작업은 `nohup ... >/dev/null 2>&1 &`처럼 출력 연결을 끊어야 함.

**G4. progress.md가 이미 밝힌 제한 재확인**: 실제 macOS·antigravity에서 M4~M6은 미검증, 개행 없는 매우 긴 비ASCII 출력의 갱신 지연, 최종 검사와 rename 사이의 외부 변경은 원자적으로 막지 않음. M8 요약에 그대로 반영할 것.

## 3. 사용자 검증 권장 (실환경)

- macOS / antigravity remote에서 `Ctrl+O` 전환, `vim` 실행 후 복귀, 한글 파일 복사·삭제.
- 특히 antigravity에서 Interactive 실행 후 복귀 시 화면이 깨지지 않는지(IDE 터미널은 alt screen 전환 처리가 터미널마다 다름).
