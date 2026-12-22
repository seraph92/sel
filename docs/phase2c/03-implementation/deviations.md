# Phase 2c deviations

| # | 날짜 | 문서/절 | 설계 내용 | 구현 | 구분 |
|---|------|---------|-----------|------|------|
| 1 | 2026-12-22 | AGENTS.md unsafe 규칙, P2c-01 §1 | `unsafe`는 libc 시그널/프로세스 그룹 호출에 한정 | 프롬프트 지시에 따라 문구를 "libc 의 프로세스·시그널·터미널(PTY) 호출에 한정하고 `src/pty.rs` 와 `src/exec/` 안에서만"으로 고쳤다. `src/exec/`의 기존 3곳은 불변 | 사전 승인(프롬프트) |
| 2 | 2026-12-22 | P2c-02 공통 규칙 | `Action::ALL` 길이 단언 39→40 | `tests/input.rs`의 `assert_eq!(Action::ALL.len(), 39)` 한 줄만 40으로 수정. 그 밖의 기존 테스트 파일 수정 없음 | 사전 승인 |
| 3 | 2026-12-22 | P2c-01 §1 unsafe 목록(openpty, pre_exec, TIOCSWINSZ, tcgetpgrp, kill) | 5~7블록 | 목록의 호출 외에 중계 루프에 필요한 `fcntl`(FD_CLOEXEC, O_NONBLOCK), `poll`(stdin/master 대기, 100ms 단위), `read`(fd 0 원시 읽기: `std::io::stdin`의 내부 버퍼가 바이트를 삼키지 않게)가 같은 `src/pty.rs` 안에 안전한 래퍼로 추가된다. 모듈 제한(`src/pty.rs`)은 지킨다. 블록 목록은 최종 보고에 모두 적는다 | 구현자 판단(필요한 libc 호출이 목록보다 많음) |
| 4 | 2026-12-22 | P2c-01 §4 cd 주입 | 개행/NUL이 있는 경로는 주입하지 않는다 | 개행·NUL뿐 아니라 모든 제어 문자(0x00~0x1F, 0x7F)가 있는 경로를 거부한다. 따옴표 안의 Ctrl+C(0x03) 등이 tty 에서 해석되어 줄을 깨뜨리는 것을 막기 위함. 거부해도 진입은 되고 cd 만 생략 | 구현자 판단(더 엄격) |
| 5 | 2026-12-22 | P2c-01 §2 종료 정리 | `SIGHUP→(200ms)SIGKILL 그룹, wait` | 셸 프로세스 그룹에는 설계대로 SIGHUP+SIGCONT 후 200ms 뒤 SIGKILL 한다. 같은 세션의 다른 작업 그룹(`sleep 100 &` 등)에는 SIGHUP+SIGCONT 만 보낸다(`/proc`에서 세션 ID로 찾음, Linux). 터미널을 닫을 때와 같은 의미이며 `nohup`으로 HUP 를 무시하게 한 작업까지 강제 종료하지는 않는다 | 구현자 판단 |
| 6 | 2026-12-22 | P2c-01 §3 chord | `ctrl+]`(별칭 `ctrl+5`)를 파서에 추가 | `KeyChord::normalize`에서 crossterm 의 `ctrl+5`(0x1D)를 `ctrl+]`로 정규화, 문자열 파서도 `ctrl+5`를 `ctrl+]`로 받는다(정규 표기는 `ctrl+]`). 단, alt/shift 가 함께 있는 `ctrl+5`는 바꾸지 않는다 | 구현자 판단 |
| 7 | 2026-12-22 | P2c-01 §2 종료 확인 | 한가하지 않으면 기존 종료 확인 대화상자 흐름에 문구 추가 | 기존 `Decision::QuitBackground`(프로세스를 죽이지 않고 앱만 종료)를 재사용한다. 서브셸 정리는 종료 시 `Drop`이 하므로 대화상자 결정 종류를 새로 만들지 않는다. 서브셸이 한가하지 않고 실행 명령·백그라운드도 없을 때는 새 확인을, 있을 때는 기존 확인 문구에 한 줄을 덧붙인다. 한가함 여부는 메인 루프가 `AppState.subshell_busy`로 알려 준다(`AppState`에 필드 추가, 가산적) | 구현자 판단 |
| 8 | 2026-12-22 | P2c-01 §2 이벤트 | `AppEvent::SubshellExited{code}` | 읽기 스레드가 이벤트를 보내지 않고 메인 스레드가 직접 종료를 감지한다(중계 루프 100ms 주기와 메인 루프의 `try_wait`). 앱에는 `AppEvent::SubshellDone{message, sync}` 하나를 추가(가산적) | 구현자 판단 |
| 9 | 2026-12-22 | P2c-01 §2 입력 되돌림 | 0x1D 뒤 바이트를 패널 입력 큐 앞쪽에 되돌린다 | crossterm 에는 입력 주입 API 가 없다. 되돌릴 바이트를 직접 키 이벤트로 변환(`bytes_to_events`: UTF-8 문자, 제어 키, Enter/Tab/Backspace, Esc, 방향·Home/End/PgUp/PgDn/Delete/F1~F4 CSI/SS3, Alt+문자)해 `AppEvent::Input`으로 먼저 처리한다. 해석하지 못하는 시퀀스는 버린다 | 구현자 판단(제한) |
| 10 | 2026-12-22 | P2c-01 §4 | 활성이 비로컬이면 `last_local`만 갱신 | "last_local"을 활성 패널의 `last_local`로 해석한다(진입 때 cwd 로 쓰이는 값). 어떤 패널도 이동하지 않는다 | 해석(질문 Q-C1-1) |
| 11 | 2026-12-22 | P2c-01 §2 복귀 | 복귀 시 대체 화면 복원 + 전체 재그림 | 실제 화면 전환이 없었던 경로(중첩 거절, 시작 실패)에서도 메인 루프가 새 ratatui 터미널(빈 화면 가정)을 만들므로, 이전 패널 글자가 남아 새 글자와 섞였다(시험 중 발견). 방문 뒤에는 항상 화면을 지우고(`Clear(All)`) 새로 그린다 | 구현자 판단(결함 수정) |
| 12 | 2026-12-22 | P2c-01 §5 단위 시험 | `src/pty.rs`, `src/subshell.rs` 안의 단위 시험 | 기존 `tests/` 구조와 "새 시험은 새 파일" 규칙에 맞춰 `tests/pty_layer.rs`(C0)와 `tests/subshell_unit.rs`(C1)에 둔다. 공개 함수(`cd_command`, `scan_switch`, `RingBuf`, `bytes_to_events`, `pick_shell`, `is_nested`, `exit_message`)로 같은 항목을 검증한다 | 구현자 판단 |
| 13 | 2026-12-22 | P2c-01 §3 | `Action::Subshell` 위치 | `Action::ALL`의 맨 끝(`OpenAsArchive` 뒤)에 추가한다. 기존 시험(`tests/readme.rs`, `tests/input.rs`)이 앞쪽 순서에 의존하므로 | 구현자 판단 |
| 14 | 2026-12-22 | P2c-01 §2 터미널 복원(시그널) | 어떤 경로(셸 종료, 패닉, 시그널)에서도 복원 | 정상 전환·셸 종료·셸 SIGKILL·중계 오류·패닉(`ScreenGuard`의 `Drop` + 기존 패닉 훅과 `Restore` 가드)은 복원된다. **sel 프로세스 자신이 SIGTERM/SIGKILL 등을 받는 경우**는 기존 동작(시그널 처리 없음)과 같아 raw 모드가 복원되지 않는다. 그 경우에도 PTY 마스터가 닫혀 셸에는 SIGHUP 이 전달된다(고아 셸 없음, 시험 15). 시그널 처리기를 새로 넣는 것은 설계 범위 밖이라 하지 않았다 | 제한(문서화) |
