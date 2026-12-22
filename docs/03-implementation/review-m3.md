# M3 검토 보고 (Claude)

- 대상: 커밋 `b440642` (M0~M3), 검토일 2026-12-21
- 결론: **조건부 통과** — 설계 대비 기능 충족. 아래 "M4 착수 전 수정" 2건은 반영 후 진행.

## 1. 확인한 것

| 항목 | 결과 |
|------|------|
| `cargo fmt --check` / `clippy -D warnings` / `cargo test` | 통과 (테스트 9개) |
| 프로파일 3종 키 매핑 vs 02-keybindings §3 | 일치 (`ctrl+i/m/h/j/[` 금지, chord 중복 검사 포함) |
| Esc-prefix 동작 (타임아웃, 비숫자 키, classic 의미 폴백) | 설계와 일치 |
| 수정자 없는 문자/한글 → 명령줄, `+ - *`는 명령줄이 비었을 때만 액션 | 일치 |
| `Ctrl+C`는 종료하지 않음 | 일치 |
| `text` 모듈 우회 (`len()`/`chars().count()`로 폭 계산) | 없음 (grep 확인) |
| `unsafe` | 없음 |
| 의존성 | 01-architecture §2 목록 내 |
| `--keytest` | 원시 이벤트·KeyChord·Action·환경변수 표시, 3초 힌트, 토큰류 값 마스킹 확인 |
| 한글 렌더링 | 의사 터미널 실행에서 한글 파일명이 셀 단위로 배치됨 확인 (스냅샷 테스트도 통과) |
| 정상 종료 시 화면/커서 복원 | 확인 (alt screen 이탈, 커서 표시) |

## 2. 발견 사항

### M4 착수 전 수정 (필수)

**F1. 커서 위치 응답이 없는 터미널에서 시작 실패 (NFR-03 위험)**
- 재현: 의사 터미널에서 커서 위치 질의(`ESC[6n`)에 응답하지 않으면 약 2초 지연 후 `Error: The cursor position could not be read within a normal duration`로 종료(exit 1). 응답을 주면 정상 동작(exit 0).
- 원인: ratatui `Terminal::new`가 시작 시 커서 위치를 질의함. `src/main.rs`의 `Terminal::new(...)`.
- 영향: 일반 터미널은 응답하므로 평소엔 문제없으나, 응답하지 않는 중계형/IDE 터미널(antigravity remote 가능성)에서 **아예 실행되지 않을 수 있음**. 실제 antigravity에서의 재현 여부는 **미확인**.
- 요청: 커서 위치 질의 없이 시작하도록 변경 (예: 고정 viewport + 터미널 크기 사용, 리사이즈는 직접 처리). 질의 무응답 의사 터미널 테스트로 검증.

**F2. `Dialog`가 구조체 하나로 구현됨 (설계 이탈, 미기록)**
- 설계(01-architecture §5)는 `Option<Dialog>` 열거형으로 Confirm/Input/Progress/Conflict/Error/Help/Palette를 구분. 현재는 `{ help, query, selected }` 구조체라 M5에서 대화상자를 붙이려면 구조 변경 필요.
- 요청: M4 시작 시 `Dialog`를 열거형으로 정리하고(도움말/팔레트 우선), 기록 의무에 따라 `deviations.md`에 M3 시점의 이탈로 남길 것.

### M4에서 함께 처리

**F3. 시간 정렬 방향**: 현재 오래된 파일이 먼저. 기본을 **최신 먼저**로 하고 `ReverseSort`로 뒤집기. (설계에 명시가 없던 부분 — 본 보고서가 결정.)

**F4. 목록 읽기 오류 처리**: 항목 하나의 `lstat` 등이 실패하면(`NotFound` 제외) 디렉터리 전체 읽기가 실패함 (`fs/listing.rs`의 `item?`, `Err(e) => return Err(e)`). 실패 항목만 건너뛰고 나머지는 보여줄 것.

**F5. 빈/실패 패널에서 `Enter`**: 항목이 없는 상태에서 커서 0 + `Enter`가 상위로 이동함 (`app.rs`의 `p.cursor == 0` 판정). `entries`가 비어 있으면 무시하도록.

### 개선 권고 (필수 아님)

**F6. 입력 지연**: 메인 루프가 `recv_timeout(25ms)`로 먼저 블록한 뒤 입력을 확인해, 키 입력이 최대 25ms 지연됨. 입력 `poll(타임아웃)`을 기준으로 하고 채널은 비운 뒤 처리하는 구성이 더 반응적.

**F7. 가독성**: 여러 문장을 한 줄에 몰아쓴 부분이 많고, `app.rs`/`main.rs`에 함수 중간 `use`가 있음. 파일 상단으로 모으고 공개 API에 짧은 문서 주석 추가. 동작 변경 없이 정리 가능.

## 3. 사용자 검증 대기 (Codex/Claude가 대신할 수 없음)

- macOS 터미널에서 `cargo run -- --keytest --keys mac`
- antigravity remote에서 `cargo run -- --keytest --keys remote` (F1 항목과 연관: 시작이 되는지 먼저 확인)
- 결과(어떤 키가 도달하지 않는지)를 받으면 `profiles/*.toml` 조정.
