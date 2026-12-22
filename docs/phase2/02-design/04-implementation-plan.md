# P2-04. Phase 2a 구현 계획 및 Codex 인수 가이드

- 상태: **승인됨 (2026-12-21)**
- 구현 담당: Codex / 검토: Claude / 단계 종료: 사용자

---

## 1. 규칙 (MVP 규칙 계승 + 추가)

1. `AGENTS.md`와 `docs/phase2/02-design/01~03`이 계약이다. MVP 계약(`docs/02-design/`)은 유지되며, Phase 2a 문서가 명시적으로 바꾼 부분만 예외다(§2).
2. **무설정 호환(NFR-06)**: 모든 마일스톤에서 **기존 테스트 전체(작성 시점 36개)가 의미 변경 없이 통과**해야 한다. 접근자 도입 등으로 코드를 고칠 수밖에 없을 때는 테스트의 **기대값**을 바꾸지 말고 접근 방법만 바꾼다. 기대값을 바꿔야 하면 `deviations.md`에 기록하고 보고한다.
3. 마일스톤 완료 조건: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `python3 tests/pty.py`, 해당 시 `SEL_TEST_VIM=1 python3 tests/pty.py` 모두 통과 + `progress.md`에 결과(테스트 개수, 측정 수치)를 기록.
4. 화면 문자열 폭 계산은 `src/text` 모듈만 사용. 새 `unsafe`는 두지 않는다(필요하면 보고).
5. 의존성 추가는 원칙적으로 없다(표준 라이브러리, 기존 crate로 구현). 필요하면 `questions.md`에 사유를 적고 승인 후 추가.
6. 위치: 구현 기록은 `docs/phase2/03-implementation/`(`progress.md`, `deviations.md`, `questions.md`, `summary.md`)에 쓴다.
7. 사용자 확인 지점: **A2, A5, A9** 종료 시 멈추고 보고.

## 2. MVP 계약에서 의도적으로 바뀌는 부분

| MVP 문서 | 변경 | 이유 |
|----------|------|------|
| 01-architecture §5 `PanelState.entries: Vec<Entry>` | 인덱스 목록 + `source` | 필터 성능(P2-02 §2.2) |
| 01-architecture §5 `Action` 32개 | 36개 (`QuickFilter, Find, History, ReloadConfig`) | FR-09, FR-13, FR-12 |
| 02-keybindings §8 힌트 `slots` 문자열 | 액션 이름(문자열도 허용) | 키 덮어쓰기와 힌트 일치 |
| 03-ui-layout §3 색 상수 | `Theme` 런타임 값 | 사용자 테마 |
| 04-operations §5.1 `OutputLog` 평문 줄 | `StyledLine` | ANSI 색 |
| 04-operations §4.3 캡처 종료 판정(EOF 기준) | 셸 종료 기준 + 유예 | 백그라운드 명령 |
| 01-analysis(MVP) "ANSI 제거" 제한 | 색 표시 | FR-14 |

## 3. 마일스톤

각 항목: **작업 → 수용 기준(요약; 상세는 해당 설계 문서의 수용 기준 절)**.

### A0. 리팩터링 기반 (동작 불변)
- 작업: `Theme` 구조체 도입(내장 `default`와 `mono`, 값은 MVP 색과 동일), `terminal_style()` 값 비교 방식 삭제, UI 전체를 `s.theme` 기반으로 전환. `PanelState`를 `source + entries(인덱스)`로 변경하고 접근자 도입(필터 도입 전이므로 동작은 동일). `Action`/`Dialog`는 건드리지 않음.
- 수용: 기존 테스트 전체(작성 시점 36개)·`pty.py` 통과, 화면 스냅샷(`snapshot`, `layout`) 불변, 5만 항목 성능(`tests/large_dir.py`) MVP 수치 대비 악화 없음(±20%).

### A1. 설정 로더 + 키 덮어쓰기 (P2-01 §1~4)
- 작업: `src/config.rs`, `--config`, `--check-config`, `--init-config`, 사용자 키 합성(`Keymap::with_user`), 검증과 경고(이름 제안 포함), 시작 시 경고 대화상자, 힌트 바 파생(내장 프로파일 `slots`를 액션 형식으로 이전), `ReloadConfig` 액션, `Action` 4개 추가와 신규 기본 키.
- 수용: P2-01 §7의 1~5, 9~11. 신규 키가 3개 프로파일에서 충돌 없음(`profiles` 테스트 확장). `Esc 2`=Find.

### A2. 테마 ⛳ 사용자 확인
- 작업: 역할 전체, `light` 내장 테마, `[theme.*]` 파싱·상속·색 문법, 256색/16색 강등, 가독성 가드, `--theme`, `SEL_THEME`, `NO_COLOR` 우선.
- 수용: P2-01 §7의 6~8. 사용자가 실제 터미널에서 테마를 바꿔 보며 확인.

### A3. 매처 + 빠른 필터 (P2-02 §1~2)
- 작업: `src/search/matcher.rs`(문법, 초성, 스마트 케이스, 정규화), 빠른 필터 입력 모드·표시·키 처리, 가려진 마크 표시와 작업 확인 문구.
- 수용: P2-02 §6의 1~4, 11(필터 부분). 5만 항목 측정값을 progress.md에 숫자로 기록.

### A4. 재귀 이름 검색 (P2-02 §3, §5)
- 작업: `FindSpec/FindEvent`, 워커(스택 기반 순회, 링크 비추적, 제외 폴더, 취소, 배치 이벤트), `Dialog::Find`, 결과 이동.
- 수용: P2-02 §6의 5, 6, 7, 9, 10, 11(검색 부분).

### A5. 내용 검색 ⛳ 사용자 확인
- 작업: `FindMode::Content`(바이너리 판정, 크기 제한, 줄 단위 매칭, 스니펫).
- 수용: P2-02 §6의 8. 사용자가 실제 프로젝트 디렉터리에서 검색해 사용성 확인. *(범위가 부담되면 A5를 Phase 2a 말미로 미루고 A6 이후를 먼저 진행해도 된다 — 사용자 승인 필요.)*

### A6. 명령 히스토리 (P2-03 §1)
- 수용: P2-03 §1.3. 권한 테스트 포함.

### A7. ANSI 색 출력 + 출력 뷰 성능 (P2-03 §2)
- 작업: `StyledLine/Run`, SGR 파서(청크 경계 상태 보존), `wrap_styled`, 줄바꿈 캐시와 증분 갱신, `output_view` 구간 렌더링, `force_color` 환경 설정.
- 수용: P2-03 §2.5 전부. MVP 출력 테스트 의미 불변.

### A8. 백그라운드 명령 + cwd 전달 + 대화형 목록 설정 (P2-03 §3~5)
- 작업: 셸 종료 기준 판정과 유예, `BgOutput`, `bg:N`, 종료 확인, `--cwd-file`/`SEL_CWD_FILE`, `Classifier` 설정 반영.
- 수용: P2-03 §3.3, §4.4, §5 수용 기준.

### A9. 최종 검증과 인수 ⛳ 사용자 확인
- 작업: README에 설정 파일·테마·키 덮어쓰기·검색·필터·히스토리·cwd 래퍼·백그라운드 설명 추가(셸 래퍼 예시 포함, MVP "알려진 제한"에서 해소된 항목 갱신), `docs/phase2/03-implementation/summary.md`(FR-09a~c, FR-12a~d, FR-13~17, NFR-06~11 상태 표와 수용 기준 체크리스트), 최종 점검 실행 기록, 신규 키(`ctrl+d`, `alt+h`, `f2` 등)의 사용자 실환경 검증 절차 수록.
- 수용: 요구사항 전부 [구현됨 / 부분 / 미구현] 근거 명시, 미구현 숨기지 않음.

## 4. 요구사항 ↔ 마일스톤

| 요구사항 | 마일스톤 |
|----------|----------|
| FR-12a, 12b, 12d | A1 |
| FR-12c | A0, A2 |
| FR-09a | A3 |
| FR-09b | A4 |
| FR-09c | A5 |
| FR-13 | A6 |
| FR-14 | A7 |
| FR-15, FR-16, FR-17 | A8 |
| NFR-06 | 모든 마일스톤(회귀 테스트) |
| NFR-07 | A1, A2 |
| NFR-08 | A3 |
| NFR-09 | A4, A5 |
| NFR-10 | A6 |
| NFR-11 | A3~A7 |

## 5. 위험과 대응

| 위험 | 대응 |
|------|------|
| A0 리팩터링이 MVP 동작을 깨뜨림 | A0를 독립 커밋·독립 검증, 스냅샷/성능 회귀 기준 명시 |
| 인덱스 기반 `entries` 변경 범위가 큼 | 접근자를 먼저 도입한 뒤 내부 표현을 바꾸는 2단 커밋 |
| 힌트 형식 이전 시 화면 변화 | 내장 프로파일의 힌트 스냅샷을 이전 전후 비교 |
| 검색 이벤트 폭주 | 배치 전송, 채널 제한, id 필터 |
| 백그라운드 판정이 MVP 취소 동작과 충돌 | `cancel_group`, `force_stop_and_quit_confirmation` 테스트를 판정 변경 전에 먼저 보강 |
| 신규 기본 키 충돌(IDE/macOS) | 사용자 `--keytest` 검증, 팔레트 접근 보장, 사용자 덮어쓰기로 즉시 회피 가능 |

## 6. Codex에 줄 첫 프롬프트 (제안, 사용자 승인 후 prompt.txt로 작성)

> `AGENTS.md`와 `docs/phase2/01-analysis/analysis.md`, `docs/phase2/02-design/01~04`를 모두 읽고 A0부터 A2까지 구현하라. 기존 테스트 전체(작성 시점 36개)는 기대값 변경 없이 통과해야 한다. 설계와 달라져야 하면 코드 전에 `docs/phase2/03-implementation/deviations.md`에 기록하라. A2 종료 시 멈추고 보고하라.
