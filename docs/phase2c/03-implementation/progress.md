# Phase 2c progress

## C0. PTY 계층 — 완료

- `src/pty.rs`: `spawn`(openpty + setsid + TIOCSCTTY, `SEL_SUBSHELL=1`, 마스터 CLOEXEC·논블로킹), `Pty::{resize, foreground_pgrp, shell_pgrp, is_idle, signal_foreground, try_wait, cwd, hangup_and_reap}`, `shell_args`, 중계용 래퍼 `wait_readable/wait_writable/read_fd`. 터미널(raw, 화면)을 전혀 건드리지 않는다.
- 새 시험 `tests/pty_layer.rs` 9개: 생성+출력+환경, winsize 반영과 resize, `is_idle`/`foreground_pgrp`(sleep 중 거짓, 시그널 후 참), `hangup_and_reap`의 세션 정리(포그라운드·백그라운드), HUP 무시 셸 강제 종료, `/proc` cwd 추적, 셸 인자 선택, 실패 경로, 마스터 fd 플래그.
- 시험이 띄운 셸은 `Guard`의 `Drop`이 정리한다. 반복 실행 후 `sleep 3xx` 잔재 0 확인.
- 설계와 다른 점: deviations #1(AGENTS.md 문구), #3(unsafe 호출 목록 확장), #5(세션 정리 방식).

## C1. 서브셸 상태 기계와 중계 — 완료

- `src/subshell.rs`: 상태 기계(None/Running; 종료는 안내 후 None), 읽기 스레드(보이는 동안 즉시 출력, 아니면 `RingBuf`에 보관·오래된 것부터 버림), `enter()`(중첩 거절, 기동, 한가할 때 cd 주입, 일반 화면 전환, 재진입 시 재생+SIGWINCH, 중계 루프, 복귀), `tick()`(한가함 감지·패널 화면 중 셸 종료 감지), `shutdown()`/`Drop`(sel 종료 시 정리). `ScreenGuard`가 어떤 경로에서도 대체 화면+raw 재적용+모드 해제 시퀀스를 복원한다.
- 입력/액션: `Action::Subshell`(팔레트 `서브셸`, 세 프로파일 `ctrl+]`), `KeyChord`가 `ctrl+5`(0x1D)를 `ctrl+]`로 정규화(문자열 파서·`[keys]` 덮어쓰기 포함), `--keytest`는 `ctrl+] (ctrl+5)`로 표시. 고정 키/금지 chord 목록 불변, 힌트 바 불변, README 키 표·서브셸 절 추가.
- 설정 `[subshell]`(shell, cd_on_enter, sync_cwd, buffer_kib 64~16384): 잘못된 값은 경고+기본값, `config.sample.toml` 주석, `--check-config`, `ReloadConfig`(shell/buffer_kib 는 다음 기동부터).
- 종료 확인: `AppState.subshell_busy`(메인 루프가 `tick`으로 갱신), 한가하지 않으면 확인 문구 `서브셸에서 실행 중인 작업이 있습니다. 종료하면 중단됩니다`(기존 확인에 덧붙임/단독).
- 비로컬 패널: 진입은 되고 cd 주입은 생략(활성이 로컬일 때만), 복귀 동기화는 비로컬 활성 패널을 건드리지 않고 `last_local`만 갱신. `/proc`이 없으면 `cwd()`가 `None`이라 동기화를 조용히 생략.

### 시험

| 구분 | 내용 | 결과 |
|------|------|------|
| `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` | | 통과 |
| `cargo test` | 29개 시험 묶음 합계 **293개 통과, 0 실패**(C0 시작 전 기준 264개 → +29: `pty_layer` 9, `subshell_unit` 20) | 통과 |
| `python3 tests/pty.py`, `SEL_TEST_VIM=1 python3 tests/pty.py` | | 통과(종료 코드 0) |
| `pty_archive.py`, `pty_archive_cp949.py`, `pty_sftp.py`, `pty_sftp_write.py` | | 통과 |
| `python3 tests/pty_subshell.py` | 통합 10항목(15개 시나리오 함수 + 셸별 확인), 연속 3회 모두 통과 | 통과 |
| release `tests/large_dir.py` 3회 | 첫 목록 129.09 / 129.19 / 129.90 ms, 로딩 중 입력 0.17~0.26 ms, PageUp 중앙값 0.19~0.21 ms | 기준 약 129 ms 대비 변화 약 0% |

### 통합 시나리오 10항목 (tests/pty_subshell.py, 실제 target/debug/sel + PTY 하네스)

| # | 항목 | 검증 방법 | 결과 |
|---|------|-----------|------|
| 1 | Ctrl+] → `echo` → Ctrl+] → 패널 | 원시 바이트 `?1049l`/`?1049h`, 출력 `42`, 복귀 시 `?1000l ?1002l ?1006l ?2004l`+`\x1b[0m` 순서, 화면 해석기로 패널 제목, termios raw 유지, 반복 진입 시 같은 셸 PID | 통과 |
| 2 | 환경변수/히스토리 유지 | `export FOO` 후 복귀·재진입, `history`, 위 화살표 | 통과 |
| 3 | cwd 동기화 양방향 | 셸 `cd /tmp` → 패널 제목, 패널 이동(공백·`'`·한글 경로) → 진입 시 `pwd`, 한가하지 않으면 cd 미주입 | 통과 |
| 4 | Ctrl+C/Ctrl+Z/fg | `/proc` 상태(T→S), sleep 만 종료, sel/셸 생존 | 통과 |
| 5 | 창 크기 | TIOCSWINSZ → `stty size`, 패널 화면 중 변경도 다음 진입에 반영 | 통과 |
| 6 | exit/Ctrl+D → 새 셸 | `종료 코드 3/0` 안내, PID 변경, 환경변수 초기화 | 통과 |
| 7 | 종료 흐름 | 한가한 셸 + `sleep &`: 확인 없이 종료, 잔재 0 / 포그라운드 작업: 확인 → 아니오 유지 → 예 종료, 잔재 0 | 통과 |
| 8 | 셸 SIGKILL | 서브셸 화면과 패널 화면 두 경우, `신호 9` 안내, raw 유지, 종료 후 termios 가 시작 때와 동일 | 통과 |
| 9 | less / vim | 실행 → Ctrl+] → 패널 → Ctrl+] 재진입 시 SIGWINCH 재그림(본문 재출력) → 종료 후 정상 | 통과 |
| 10 | `SEL_SUBSHELL` 거절 | 화면 전환·셸 기동 없음 + 서브셸 안에서 실제로 실행한 sel 의 팔레트 `서브셸` 거절 | 통과 |

추가 시나리오: 11 앞/뒤 바이트 분리(Ctrl+] 앞은 셸, 뒤는 패널 명령줄), 12 `[subshell]` 설정(shell/cd_on_enter/sync_cwd), 13 패널 화면 중 출력 보관·재생, 14 셸 시작 실패 오류 대화상자, 15 중계 중 터미널(마스터)이 사라져도 고아 0.

### 셸별 확인

| 셸 | 결과 |
|----|------|
| bash 5(`/usr/bin/bash`) | 진입/명령/복귀/셸 cd → 패널/패널 이동 → 셸 `pwd`/`exit 5` 안내/터미널 복원/잔재 0 통과(위 10항목 전체도 bash) |
| dash(`/bin/sh`, `-i`) | 같은 흐름 통과(`tests/pty_subshell.py`의 셸별 확인) |
| zsh | 이 환경에 설치되어 있지 않아 **건너뜀** |
| fish | 이 환경에 설치되어 있지 않아 **건너뜀** |

### 터미널 복원 / 프로세스 누수 점검

- 모든 시나리오가 종료 후 `termios` 전체를 시작 값과 비교(`finish()`), 중계 중에는 `ICANON`/`ECHO` 꺼짐(raw 유지)을 확인한다. 화면은 마지막에 `?1049l`+커서 표시.
- 각 시나리오가 띄운 sel 의 자손 PID(셸, sleep, less, vim 등)를 기록해 종료 후 모두 사라졌는지 확인하고, 하나라도 남으면 실패(그 PID 만 강제 정리). 전체 실행 후 `ps`로 `target/*/sel`, `sleep 3xx`, `sel-pty-*`, `sshd_config`, `less/vim` 잔재를 검색해 0개 확인. 기존 시스템 sshd(PID 1161)는 이 작업과 무관하다.
- 단위 시험(`pty_layer`)의 셸은 `Guard`의 `Drop`이 정리하며 반복 실행 후 `sleep 3xx` 잔재 0.

### 구현 중 발견한 결함

- 새 ratatui 터미널(빈 화면 가정)이 화면 전환 없는 경로(중첩 거절·시작 실패)에서 이전 글자와 섞임 → 방문 뒤 항상 `Clear(All)`(deviations #11).
- 메인 루프의 `subshell_busy`가 셸이 중계 중 끝난 뒤에도 남을 수 있었음 → 실행 중이 아닐 때 거짓으로 초기화.

### 미구현/제한

- 시그널로 sel 자신이 죽는 경우 raw 모드 복원 없음(기존 동작과 동일, deviations #14).
- 패널 오버레이 없음(설계 제외), 비Linux cwd 동기화 없음, 보류 출력은 한 번에 재생, 한도(`buffer_kib`) 초과분은 버려져 재생 시작이 이스케이프 시퀀스 중간일 수 있음.
- 0x1D 뒤 바이트를 키 이벤트로 되돌릴 때 해석하지 못하는 시퀀스는 버림(deviations #9).
- zsh/fish 는 설치되어 있지 않아 실제 확인하지 못함.
- C2(반복 검증, summary.md, 사용자 확인 절차)는 범위 밖이라 진행하지 않았다.
