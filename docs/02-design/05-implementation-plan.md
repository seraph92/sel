# 05. 구현 계획 및 Codex 인수 가이드

- 상태: **승인됨 (2026-12-21)**
- 대상: 구현 담당 Codex. 설계 담당 Claude는 구현 결과를 이 문서의 수용 기준으로 검토한다.

---

## 1. Codex 작업 규칙

1. **설계 문서가 계약이다.** `docs/02-design/01~04`를 먼저 모두 읽는다. 문서와 다르게 구현해야 하면 (a) 코드를 바꾸지 말고 (b) 이유와 대안을 `docs/03-implementation/deviations.md`에 기록한 뒤 사용자에게 보고한다.
2. **마일스톤 순서대로** 진행한다. 각 마일스톤은 독립적으로 빌드·테스트 통과 상태여야 한다.
3. 마일스톤 종료 조건(§3)의 **모든 테스트가 통과**하고 `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`가 깨끗해야 완료다.
4. `text` 모듈 우회 금지 (NFR-01). 화면 폭 계산에 `len()`/`chars().count()` 사용 금지. 리뷰 시 grep으로 확인한다.
5. `unsafe`는 `libc` 시그널/프로세스 그룹 호출에 한정하고 주석으로 이유를 남긴다.
6. 의존성은 01-architecture §2 목록 내에서만 추가한다. 목록 밖 crate가 필요하면 보고 후 승인.
7. 커밋은 마일스톤 단위(또는 더 작게)로 한다. 커밋 메시지는 한국어/영어 무관, 마일스톤 번호 포함.
8. 모르는 점은 추측으로 구현하지 말고 `docs/03-implementation/questions.md`에 질문으로 남긴다.
9. 사용자 확인이 필요한 구현 단계 종료 시점은 마일스톤 **M3, M6, M8**이다 (§3). 그 외는 연속 진행해도 된다.

## 2. 디렉터리/파일 규약

```
docs/
  01-analysis/       # 분석 산출물 (완료)
  02-design/         # 설계 산출물 (본 문서 포함)
  03-implementation/ # (Codex가 작성) deviations.md, questions.md, 마일스톤별 완료 보고
  04-test/           # (후속 단계) 테스트 결과, 키 검증 결과
profiles/            # classic.toml, mac.toml, remote.toml
src/                 # 01-architecture §3 구조
tests/               # 통합 테스트 (ops, 한글 스냅샷 등)
```

## 3. 마일스톤

각 항목: **목표 → 작업 → 수용 기준**. FR/NFR은 분석 문서 ID.

### M0. 프로젝트 골격
- 작업: 의존성 추가, 모듈 빈 파일 생성, `main.rs`에서 터미널 초기화/복원(raw + alt screen), panic hook, `q`가 아닌 임시 종료키(`Ctrl+Q`)로 종료되는 빈 화면, CLI 파싱(`--keys`, `--keytest`, `--ambiguous-wide`, `-h`, `-V`).
- 수용: `cargo build` 성공. 실행 시 빈 화면이 뜨고 종료 후 터미널이 정상 복원된다. `-V`, `-h` 출력.

### M1. `text` 모듈 (NFR-01)
- 작업: 03-ui-layout §2.2 API 전부 구현.
- 수용: 03-ui-layout §2.4 테스트 표 **전부** 단위 테스트로 통과. 특히 반쪽 문자 금지, NFC, ambiguous-wide.

### M2. `fs` 모듈 + 단일 패널 렌더링 (FR-02, FR-03)
- 작업: `Entry`, 디렉터리 읽기(워커, gen 검사), 정렬, 숨김 필터, 권한 문자열, 크기/시각 포맷(`999.9K`, `MM-DD HH:MM`), `ui/panel` 위젯, 열 제거 규칙.
- 수용: `TestBackend` 스냅샷에서 한글/이모지/결합문자 파일명 행의 셀 폭이 패널 폭과 일치. 5만 개 항목 디렉터리 로딩 중 UI 응답 유지(로딩 표시).

### M3. 듀얼 페인 + 입력/키맵 + keytest (FR-01, 07, 08, NFR-03)  ⛳ 사용자 확인 지점
- 작업: 두 패널, 커서/스크롤, `Tab`, 디렉터리 진입/상위(커서 복원), `KeyChord`, `Keymap`, 프로파일 3종 TOML 내장·로드, 자동 감지, Esc-prefix, 명령 팔레트, 힌트 바, 도움말, `--keytest`.
- 수용: 02-keybindings §9 전부. 사용자가 실제로 `--keytest`를 mac/antigravity remote에서 돌려 도달하지 않는 키를 보고할 수 있다. **→ 사용자 확인 후 M4 진행** (키 검증 결과에 따라 `remote.toml`/`mac.toml` 수정).

### M4. 마크/정렬/숨김/보기 옵션 (Q7, Q8)
- 작업: 마크 토글/전체/해제/반전, 마크 합계 표시, 정렬 3종+역순, 숨김 토글, 새로고침.
- 수용: 마크가 재정렬·새로고침 후에도 이름 기준으로 유지된다. 정렬 규칙(디렉터리 우선, NFC, 대소문자 무시) 단위 테스트.

### M5. 파일 작업 (FR-04, NFR-05)
- 작업: 04-operations §1~3 전부 — Job 워커, plan, Copy/Move/Delete/Rename/MkDir, 대화상자(Input/Confirm/Progress/Conflict/Error), 취소, 안전 검사.
- 수용: 04-operations §7의 1~7번 통합 테스트 통과.

### M6. 명령 실행 + Ctrl+O (FR-05, FR-06)  ⛳ 사용자 확인 지점
- 작업: 04-operations §4~5 — `cd` 내장, Capture/Interactive, 프로세스 그룹 취소, `OutputLog`(ANSI 제거, UTF-8 경계, `\r` 처리), Output 뷰, `View`/`Edit`, 실행 파일 Enter.
- 수용: 04-operations §7의 7~12번. 사용자가 실제 사용성(Ctrl+O 전환 흐름)을 확인한다. **→ 사용자 확인 후 M7 진행**.

### M7. 마감: 정보 줄, 명령줄 편집, 오류/리사이즈, 성능 (NFR-02)
- 작업: 정보 줄, 명령줄 grapheme 편집 및 수평 스크롤, 리사이즈, 작은 터미널 처리, `NO_COLOR`, 오류 메시지 정리, 대용량 디렉터리 성능 점검.
- 수용: 03-ui-layout §4 전부. 터미널 크기 60×12~200×60 무작위 리사이즈 퍼즈 테스트에서 패닉 없음.

### M8. 최종 검증 및 인수  ⛳ 사용자 확인 지점
- 작업: README 갱신(설치, 실행, 키 프로파일 표, 알려진 제한), 전체 테스트 통합, `docs/03-implementation/summary.md`에 요구사항별 구현 상태 표(FR-01~08, NFR-01~05) 작성.
- 수용: 분석 문서 §2 요구사항 중 MVP 대상(FR-01~08)이 모두 "구현됨"이며, 미구현/제한 사항이 명시된다.

## 4. 요구사항 ↔ 마일스톤 매핑

| 요구사항 | 마일스톤 |
|----------|----------|
| FR-01 | M3 |
| FR-02, FR-03 | M2, M3 |
| FR-04 | M5 |
| FR-05 | M6 |
| FR-06 | M6 |
| FR-07, FR-08 | M3 |
| NFR-01 | M1 (+ 모든 UI 마일스톤의 스냅샷) |
| NFR-02 | M2, M5, M6, M7 |
| NFR-03 | M3 (keytest), M8 (사용자 검증) |
| NFR-05 | M5 |
| FR-09~12 | Phase 2 (확장 지점만 유지) |

## 5. 알려진 위험 및 설계 차원의 대응

| 위험 | 대응 |
|------|------|
| ratatui 2셀 문자 렌더링 어긋남 | M1·M2에서 스냅샷 테스트로 조기 검증. 문제가 있으면 panel을 셀 단위로 직접 그리기(`Buffer::set_stringn`) |
| `crossterm`의 수정자 조합(`Shift+F6`, `Ctrl+F3`) 미전달 | 해당 키는 classic 프로파일의 **보조** 키이며 Rename/정렬은 Esc-prefix와 팔레트로 항상 도달 가능 |
| Interactive 실행 중 입력 스레드와 자식의 stdin 경쟁 | 실행 전 입력 소스를 **반드시 정지**하고 잔여 이벤트 큐를 비움 |
| 교차 FS 이동 테스트 어려움 | `fs::rename` 실패를 주입 가능한 trait로 추상화(`trait Renamer`)해 단위 테스트 |
| 터미널별 `Esc` 지연/합성 | prefix 타임아웃을 상수로 두고 `--keytest`에서 관찰 |

## 6. Phase 2 후보 (참고, MVP 범위 밖)

PTY 서브셸 상주 방식의 Ctrl+O(C안), 파일 검색/필터(FR-09), 압축 탐색(FR-10), SSH/SFTP·즐겨찾기(FR-11), 사용자 TOML 키맵·테마(FR-12), 명령 히스토리, 종료 시 cwd를 셸에 전달하는 wrapper, ANSI 색 출력 표시, 대화형 명령 목록 설정화.

## 7. Codex에 전달할 첫 프롬프트 (제안)

> 이 저장소(`sel`)의 `docs/02-design/` 문서 5개를 모두 읽고, `05-implementation-plan.md`의 마일스톤 M0부터 순서대로 구현하라. 설계와 다르게 구현해야 하는 경우 코드를 바꾸지 말고 `docs/03-implementation/deviations.md`에 기록하고 보고하라. M3, M6, M8 종료 시점에서는 멈추고 사용자 확인을 받아라. 각 마일스톤은 `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`가 모두 통과해야 완료다.
