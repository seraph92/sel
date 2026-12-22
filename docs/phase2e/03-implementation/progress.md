# Phase 2e 진행

- 완료: `src/vt/` 에뮬레이터, 서브셸 읽기 스레드 연동(`Shared.screen`, 시작 크기·`relay` 크기 변경 때 `resize`), `Action::ShellPeek`/`Effect::ShellPeek`/`AppEvent::ShellScreen`, 오버레이 UI(`src/ui/peek.rs`), README(표 행·서브셸 오버레이 절·제한), 시험(`tests/vt.rs`, `tests/peek.rs`, `tests/pty_peek.py`).
- 기존 단언 수정: `deviations.md` 참고(승인된 3곳).

## 미구현 / 제한
- 읽기 전용(오버레이에서 셸 입력 불가), 마우스 없음, 스크롤백 없음, 전체 VT 비호환.
- 오버레이 크기는 패널 영역(터미널 행 - 3)에서 테두리 2행을 뺀 크기라, 전체 화면 앱은 위쪽 약 5행이 잘려 보인다(설계의 "아래쪽 행 우선").
- 결합 문자(폭 0)는 버린다. 선 그리기(`ESC ( 0`)는 ASCII 근사. SO/SI·G1~G3 문자집합, DECOM, DECSCNM, 마우스·키보드 모드, 응답 시퀀스(DA/DSR)는 무시.
- 서브셸 PTY 크기는 서브셸 화면에 들어간 시점의 터미널 크기를 따른다(패널 화면 중 터미널 크기 변경은 다음 진입 때 반영).
- zsh·fish는 이 환경에서 확인하지 못했다(기존과 같음).
