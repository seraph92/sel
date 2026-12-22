# Phase 2e 설계와 달라진 점 / 기존 단언 수정

## 수정한 기존 테스트 단언(사전 승인 3곳, 그 외 기존 테스트는 무수정)
`Action::ShellPeek`(라벨 `서브셸 화면 보기`) 추가로 액션이 41개가 되고, 팔레트에서 `서브셸`을 검색하면 두 항목이 나온다.
1. `tests/input.rs:53` — `assert_eq!(Action::ALL.len(), 40)` → `41`.
2. `tests/subshell_unit.rs:280` — `assert_eq!(Action::ALL.len(), 40)` → `41`.
3. `tests/subshell_unit.rs:295` (`subshell_is_reachable_from_the_palette`) — 팔레트 `서브셸` 검색 기대값 `[Action::Subshell]` → `[Action::Subshell, Action::ShellPeek]`.
   이어지는 Enter 단언은 첫 항목(`Subshell`)을 실행하므로 그대로다.

## 설계와 달라진 점
1. **오버레이 행 선택**: 설계는 "행 수가 넘치면 아래쪽 행 우선"이다. 그대로 구현하면 출력이 위쪽에만 있는 화면(셸 막 시작, `clear` 직후)의 앞부분이 불필요하게 잘려, "쓰인 마지막 행(또는 커서 행)"을 끝으로 하는 창을 잡도록 했다(`ui::peek::visible_rows`). 내용이 아래까지 차 있는 전체 화면 앱(vim·less·htop)은 설계와 동일하게 아래쪽 행이 우선이다.
2. **갱신 비교**: 100ms 주기 갱신에서 격자가 같으면 다시 그리지 않는다(`AppState`가 직전 복제본과 비교). 불필요한 화면 출력을 줄이려는 것이며 보이는 동작은 같다.
3. **앱 연결 방식**: `Subshell`이 메인 루프 소유라 오버레이 요청은 `Effect::ShellPeek` → 메인 루프가 `Subshell::peek()` → `AppEvent::ShellScreen{snapshot, open}` 으로 상태(`AppState.peek`)에 들어간다. 설계와 충돌하지 않는 구현 세부이다.

## 사후 변경: 기본 키 `Ctrl+\` 추가 (2026-12-22, 사용자 승인)
- 사용자가 설계 담당 추천(`ctrl+\`)을 승인해 `ShellPeek` 기본 키로 세 프로파일에 추가. 터미널이 보고하는 `ctrl+4`(0x1C)를 `ctrl+\`로 정규화(`src/input/chord.rs`), `--keytest`는 `ctrl+\ (ctrl+4)`로 표시.
- 수정한 기존 단언: `tests/peek.rs`(2e 자체 테스트)의 "기본 키 없음" 단언 → 세 프로파일 모두 `ctrl+\`. 테스트 이름도 `..._and_ctrl_backslash_default`로 변경. 다른 기존 테스트 수정 없음.
- 새 테스트: `ctrl_backslash_is_normalized_parsed_and_reaches_the_overlay_action`.
