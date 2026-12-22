# Phase 2e 질문 / 차단 사항

## Q1. 사전 승인 범위 밖의 기존 단언 2건이 깨진다 — 해결됨(A안 승인)

> 설계 담당이 A안을 승인했다. 수정 내용은 `deviations.md` 참고. 아래는 당시 기록.

설계(`01-peek.md` §3)대로 `Action::ShellPeek`(팔레트 라벨 `서브셸 화면 보기`)을 추가하면
`tests/input.rs` 외에 `tests/subshell_unit.rs` 의 기존 단언 두 곳이 반드시 실패한다.

1. `tests/subshell_unit.rs:280` — `assert_eq!(Action::ALL.len(), 40);`
   (`subshell_action_has_a_name_label_and_effect`). 액션이 41개가 되므로 실패.
   사전 승인된 것은 `tests/input.rs:53` 의 같은 단언뿐이다.
2. `tests/subshell_unit.rs:295` — 팔레트에 `서브셸`을 입력하면 `actions() == [Action::Subshell]` 이어야 하는 단언
   (`subshell_is_reachable_from_the_palette`). 새 라벨 `서브셸 화면 보기`도 `서브셸`을 포함하므로
   `[Subshell, ShellPeek]` 이 되어 실패.

프롬프트는 "기존 테스트 수정 금지, 사전 승인 단언은 `input.rs` 40→41 하나뿐"이라고 했으므로
임의로 고치지 않고 코드 변경 전에 중단했다. 코드·테스트는 변경하지 않았다.

### 선택지(결정 필요)
- A. `tests/subshell_unit.rs` 의 위 두 단언도 사전 승인(40→41, 팔레트 기대값을 `[Subshell, ShellPeek]` 로).
- B. 라벨을 `서브셸`을 포함하지 않게 변경(예: `셸 화면 보기`)하면 2번은 피할 수 있으나 설계(라벨 고정)와 달라진다. 1번(40→41)은 어느 쪽이든 피할 수 없다.

결정이 나면 구현을 시작한다.
