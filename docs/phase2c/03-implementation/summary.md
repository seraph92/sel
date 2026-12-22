# Phase 2c 최종 인수 요약

- 상태: **구현 완료 — 사용자 확인 대기** (C2, 2026-12-22)
- 범위: PTY 서브셸(FR-19a~d). `Ctrl+]`로 진짜 셸을 터미널의 일반 화면에서 열고 다시 패널로 돌아온다.
- 근거 문서: `01-analysis/analysis.md`, `02-design/01-subshell.md`, `02-implementation-plan.md`, `progress.md`, `deviations.md`, `questions.md`, `review-c1.md`
- 아래 수치는 모두 C2에서 직접 실행해 얻은 값이다(추측·복사 없음). C2에서 기능 코드는 바꾸지 않았다.

## 1. 요구사항 상태

| ID | 상태 | 근거 (모듈 / 테스트) | 제한 |
|----|------|----------------------|------|
| FR-19a 전환 키 | 구현됨 | `Action::Subshell`, `KeyChord` 정규화(`src/input/`), 세 프로파일 `ctrl+]`, `tests/readme.rs`; `every_profile_binds_ctrl_bracket_to_subshell`, `ctrl_bracket_is_normalized_from_ctrl_5`, `pushed_back_ctrl_bracket_normalizes_like_a_real_key`, `user_key_overrides_accept_ctrl_bracket_and_keep_reserved_keys`, `subshell_is_reachable_from_the_palette`, `subshell_action_has_a_name_label_and_effect`, `documented_keys_match_profiles`; `pty_subshell.py` t1 | `Ctrl+]`가 터미널에 닿지 않는 환경은 `--keytest`로 확인 후 `[keys]`/팔레트(사용자 환경 확인 필요) |
| FR-19b cwd 동기화 | 구현됨(Linux) | `src/subshell.rs`(`cd_command`, 복귀 동기화), `Pty::cwd`(`/proc`); `cd_command_quotes_and_rejects_control_characters`, `a_quoted_cd_runs_in_a_real_shell_for_hostile_names`, `cwd_reads_the_proc_link_and_follows_cd`, `done_event_moves_only_a_local_active_panel`; `pty_subshell.py` t3 | 비Linux는 셸 → 패널 동기화 없음. 활성 패널이 비로컬이면 cd 주입·패널 이동 생략(deviations #10). 셸 내장 `read` 대기 중에는 한가하다고 판단 |
| FR-19c 수명 | 구현됨 | `Subshell::{enter,tick,shutdown}`/`Drop`, `Pty::hangup_and_reap`; `hangup_and_reap_cleans_the_whole_session`, `hangup_and_reap_kills_a_shell_that_ignores_sighup`, `done_event_shows_messages_and_errors`, `quit_asks_only_when_the_subshell_is_busy`; `pty_subshell.py` t6, t7, t8, t15 | `nohup`으로 HUP 를 무시시킨 다른 작업 그룹은 강제 종료하지 않음(deviations #5) |
| FR-19d 작업 제어 | 구현됨 | `Pty::{resize,signal_foreground,foreground_pgrp,is_idle}`, 중계 루프의 100ms 크기 확인; `window_size_is_applied_and_resized`, `foreground_group_and_idle_follow_the_running_command`; `pty_subshell.py` t4(Ctrl+C/Ctrl+Z/fg), t5(창 크기), t9(vim/less 재그림) | 전체 화면 앱은 `SIGWINCH` 재그림에 의존 |
| NFR-19 무영향 | 구현됨 | 기존 테스트 247개 무수정 통과(예외: `tests/input.rs`의 `Action::ALL` 39→40 한 줄, 사전 승인 #2), `tests/pty.py`·`SEL_TEST_VIM=1`·`large_dir.py`·`find_perf.py` 기준 이내(3절) | — |
| NFR-20 안전 | 구현됨 | 새 `unsafe` 10블록 모두 `src/pty.rs`에 있고 각 블록에 SAFETY 주석(4절). 새 의존성 0. 고아 프로세스 0(`pty_subshell.py` t7/t8/t15, 3.4절) | `AGENTS.md` unsafe 규칙 문구 확장(deviations #1, 사전 승인) |
| NFR-21 터미널 복원 | 부분 | `ScreenGuard`(`Drop`), 복귀 시 raw 재적용·모드 해제 시퀀스; `pty_subshell.py`의 모든 시나리오가 종료 후 `termios` 전체를 시작값과 비교, t8(셸 SIGKILL 두 화면), t15; 셸 종료·셸 신호·중계 오류·패닉은 복원 | **sel 프로세스 자신이 SIGTERM/SIGKILL 을 받으면 raw 모드 미복원**(기존 동작과 동일, 시그널 처리기 도입은 설계 범위 밖, deviations #14). 셸에는 PTY 닫힘으로 SIGHUP 전달 |

## 2. 설계 수용 기준 체크리스트 (P2c-01 §5)

`tests/pty_subshell.py`는 실제 `target/debug/sel`을 PTY 하네스에서 구동한다. 아래는 모두 통과(3.1절의 5회 반복 포함).

| # | 항목 | 검증 방법 (시나리오 함수) |
|---|------|---------------------------|
| 1 | `Ctrl+]` → `echo` → `Ctrl+]` → 패널 | `t1_enter_command_return`: 원시 바이트 `?1049l`/`?1049h`, 출력 `42`, 복귀 시 모드 해제 시퀀스 순서, 화면 해석기로 패널 제목, raw 유지, 같은 셸 PID |
| 2 | 환경변수·히스토리 유지 | `t2_state_persists`: `export` 후 복귀·재진입, `history`, 위 화살표 |
| 3 | cwd 양방향 동기화 | `t3_cwd_sync`: 셸 `cd /tmp` → 패널 제목, 패널 이동(공백·`'`·한글) → 진입 후 `pwd`, 한가하지 않으면 미주입 |
| 4 | Ctrl+C/Ctrl+Z/fg | `t4_job_control`: `/proc` 상태 T→S, sleep 만 종료, sel/셸 생존 |
| 5 | 창 크기 | `t5_resize`: TIOCSWINSZ → `stty size`, 패널 화면 중 변경도 다음 진입에 반영 |
| 6 | exit/Ctrl+D → 새 셸 | `t6_exit_and_restart`: 종료 코드 안내, PID 변경, 환경변수 초기화 |
| 7 | 종료 흐름 | `t7_quit`: 한가한 셸 + `sleep &`는 확인 없이 종료, 포그라운드 작업은 확인 → 아니오 유지 → 예 종료, 잔재 0 |
| 8 | 셸 SIGKILL | `t8_shell_killed`: 서브셸·패널 화면 두 경우, `신호 9` 안내, raw 유지, `termios` 복원 |
| 9 | less / vim | `t9_fullscreen`: 실행 → `Ctrl+]` → 패널 → 재진입 시 재그림 → 정상 종료 |
| 10 | `SEL_SUBSHELL` 거절 | `t10_nested`: 화면 전환·기동 없음, 서브셸 안에서 실제 sel 의 팔레트 `서브셸` 거절 |
| 11 | (추가) `Ctrl+]` 앞/뒤 바이트 분리 | `t11_pushback_and_prefix`, 단위 `switch_byte_scan_handles_every_position`, `pushed_back_bytes_become_panel_keys` |
| 12 | (추가) `[subshell]` 설정 | `t12_config`, 단위 `subshell_config_defaults_and_parsing`, `invalid_subshell_values_warn_and_keep_defaults`, `reload_applies_subshell_settings_to_the_next_visit`, `sample_config_documents_subshell_settings` |
| 13 | (추가) 패널 화면 중 출력 보관·재생 | `t13_buffer_replay`, 단위 `ring_buffer_keeps_the_newest_bytes_within_the_limit`, `ring_buffer_limit_matches_buffer_kib` |
| 14 | (추가) 셸 시작 실패 | `t14_start_failure`, 단위 `spawn_failure_is_an_error_and_leaves_nothing` |
| 15 | (추가) 터미널(마스터) 소멸 시 고아 0 | `t15_terminal_vanishes` |

셸별 확인(`smoke_shell`): bash 5, dash(`/bin/sh -i`) 통과. **zsh, fish 는 이 환경에 설치되어 있지 않아 확인하지 못했다**(사용자 확인 절차 6절).

## 3. 최종 점검 결과 (직접 실행)

### 3.1 빌드·정적 검사·테스트

| 항목 | 결과 |
|------|------|
| `cargo fmt --check` | 통과 |
| `cargo clippy --all-targets -- -D warnings` | 경고 0, 통과 |
| `cargo test` 총 개수 | **293개 통과, 실패 0** (C1 시점 293개와 같음: Phase 2b 이후 B6 `archive_cp949` 등 추가분 + C0 `pty_layer` 9 + C1 `subshell_unit` 20, 바이너리별 합은 아래) |
| `cargo test` 연속 5회 | **5회 모두 293 통과 / 0 실패**(여섯 번째로 바이너리별 개수를 볼 때도 통과). 불안정 시험 관찰 없음. `closing_connections_leaves_no_ssh_processes`, `no_ssh_or_sshd_process_started_by_these_tests_survives`, `pty_layer`의 셸 정리 시험 포함 |
| `python3 tests/pty_subshell.py` | 통과(종료 코드 0). **연속 5회 모두 통과**(셸별 확인 bash/dash 포함) |
| `python3 tests/pty.py` | 통과. 연속 5회 모두 통과 |
| `SEL_TEST_VIM=1 python3 tests/pty.py` | 통과(종료 코드 0) |
| `python3 tests/pty_archive.py` / `pty_archive_cp949.py` / `pty_sftp.py` / `pty_sftp_write.py` | 모두 `OK`(종료 코드 0) |
| `cargo build --release` | 성공 |

바이너리별 개수: 단위(lib) 32, ansi 14, archive 25, archive_cp949 14, background 9, config 10, exec 12, history 8, input 10, layout 6, ops 6, panel 1, pty_layer 9, readme 1, search 11, sftp 13, sftp_fake 18, sftp_ui 13, sftp_write 10, sftp_write_fake 9, sftp_write_ui 3, subshell_unit 20, vfs 38, wide 1 = 293.

### 3.2 성능 (release)

| 항목 | 결과 | 기준 |
|------|------|------|
| `tests/large_dir.py` 시작부터 목록 표시, 3회 | 129.41 / 129.10 / 129.05 ms | 약 129 ms ±20% (변화 약 0%) |
| 로딩 중 입력 | 0.18 / 0.18 / 0.20 ms | 0.17~0.21 ms 근처 |
| PageUp 100회 중앙값 / 95백분위 / 최대 | 0.19 / 0.28 / 0.74, 0.19 / 0.33 / 0.70, 0.23 / 0.29 / 0.74 ms | 0.20 ms 근처 |
| `tests/find_perf.py` 5만 파일 첫 결과, 질의 수정 | 128.26 ms, 0.49 ms | 2b: 128.79 ms, 0.51 ms |

서브셸을 쓰지 않을 때 성능 변화는 없다(NFR-19).

### 3.3 의존성·unsafe

- 직접 의존성(`cargo tree --depth 1`): anyhow, chrono, crossterm, flate2, libc, ratatui, serde, tar, thiserror, toml, unicode-normalization, unicode-segmentation, unicode-width, zip(14개, 2b와 동일). dev: tempfile. **Phase 2c에서 새 의존성 없음.**
- `unsafe` 블록 총 **13개**: `src/pty.rs` 10(신규), `src/exec/` 3(기존 불변). 4절 표 참조. `src/subshell.rs`에는 없다.

### 3.4 프로세스 누수

테스트·pty 스크립트 실행 전후와 마지막에 `ps -eo pid,args`에서 `target/(debug|release)/`, `sleep 3`, `sshd_config`, `sel-pty`, `ssh ` 를 검색해 **0개**였다. 시스템의 기존 `sshd`·`ssh-agent`는 이 작업과 무관하며 건드리지 않았다. 하네스는 자신이 띄운 PID 만 정리한다.

## 4. unsafe 블록 표

| 위치 | 목적 |
|------|------|
| `src/pty.rs:42` | `fcntl(F_GETFD/F_SETFD)`로 마스터 fd 에 `FD_CLOEXEC` 설정 |
| `src/pty.rs:51` | `fcntl(F_GETFL/F_SETFL)`로 마스터 fd 를 논블로킹으로 설정 |
| `src/pty.rs:80` | `libc::openpty`로 마스터/슬레이브 쌍과 초기 winsize 생성 |
| `src/pty.rs:90` | `openpty`가 돌려준 fd 를 `OwnedFd`로 소유 이전(`from_raw_fd`) |
| `src/pty.rs:107` | `Command::pre_exec`: 자식에서 `setsid`와 `ioctl(TIOCSCTTY)`(제어 터미널 지정) |
| `src/pty.rs:133` | `kill`로 셸/작업 그룹에 신호 전달(이 프로세스가 시작한 셸과 그 그룹에만) |
| `src/pty.rs:165` | `ioctl(TIOCSWINSZ)`로 창 크기 반영 |
| `src/pty.rs:170` | `tcgetpgrp`로 포그라운드 프로세스 그룹 조회(한가함 판정) |
| `src/pty.rs:264` | `poll`로 stdin/마스터 읽기·쓰기 대기(100ms 단위 중계 루프) |
| `src/pty.rs:290` | `read`로 fd 0 원시 읽기(`std::io::stdin` 내부 버퍼가 바이트를 삼키지 않게) |
| `src/exec/capture.rs:25` | (기존) 프로세스 그룹에 `kill` |
| `src/exec/interactive.rs:36` | (기존) SIGINT 처리기 원복 |
| `src/exec/interactive.rs:63` | (기존) 대화형 실행 중 SIGINT 무시 |

설계 §1 목록(5~7블록)보다 `fcntl` 2, `poll`, `read`가 더 있다(deviations #3).

## 5. 설계와 달라진 점 (deviations 요약)

| # | 요약 | 구분 |
|---|------|------|
| 1 | `AGENTS.md` unsafe 규칙을 "libc 의 프로세스·시그널·터미널(PTY) 호출, `src/pty.rs`와 `src/exec/` 안에서만"으로 확장 | 사전 승인 |
| 2 | `tests/input.rs` `Action::ALL` 길이 39→40 한 줄 | 사전 승인 |
| 3 | unsafe 호출 목록 확장(`fcntl`, `poll`, `read`) | 구현자 판단 |
| 4 | cd 주입을 모든 제어 문자가 있는 경로에서 거부(설계: 개행/NUL) | 더 엄격 |
| 5 | 종료 정리: 셸 그룹은 SIGHUP+SIGCONT 후 200ms 뒤 SIGKILL, 같은 세션의 다른 그룹은 SIGHUP+SIGCONT 만 | 구현자 판단 |
| 6 | crossterm 의 `ctrl+5`(0x1D)를 `ctrl+]`로 정규화(alt/shift 동반 시 제외) | 구현자 판단 |
| 7 | 종료 확인은 기존 `QuitBackground` 흐름 재사용, `AppState.subshell_busy` 추가 | 구현자 판단 |
| 8 | `AppEvent::SubshellExited` 대신 `AppEvent::SubshellDone{message, sync}` | 구현자 판단 |
| 9 | 0x1D 뒤 바이트를 키 이벤트로 변환해 되돌림, 해석 불가 시퀀스는 버림 | 제한 |
| 10 | `last_local` 은 활성 패널의 것으로 해석(Q-C1-1) | 해석 |
| 11 | 복귀 뒤 항상 `Clear(All)`(중첩 거절·시작 실패 경로의 글자 섞임 수정) | 결함 수정 |
| 12 | 단위 시험을 `tests/pty_layer.rs`, `tests/subshell_unit.rs`에 둠 | 구현자 판단 |
| 13 | `Action::Subshell` 을 `Action::ALL` 맨 끝에 추가 | 구현자 판단 |
| 14 | sel 자신이 SIGTERM/SIGKILL 을 받으면 raw 미복원 | 제한(문서화) |

C2에서 새로 기록한 deviation 은 없다(기존 테스트 파일 수정 0건, 기능 코드 변경 0건).

## 6. 제한과 알려진 한계

1. 패널 화면 동안 셸이 낸 출력은 재진입 때 한꺼번에 재생된다. `buffer_kib` 를 넘은 앞부분은 버려져 재생이 이스케이프 시퀀스 중간에서 시작할 수 있다.
2. 전체 화면 앱(vim, less, htop)은 `SIGWINCH` 재그림에 의존한다. 재그림에 응하지 않는 프로그램은 화면이 어긋날 수 있다.
3. 비Linux(`/proc` 없음)에서는 셸 → 패널 cwd 동기화가 없다.
4. 패널 오버레이(창 겹침)는 없다. 항상 전체 화면 전환이다.
5. sel 이 SIGTERM/SIGKILL 을 받으면 raw 모드가 복원되지 않는다(`reset`/`stty sane` 필요). 셸은 SIGHUP 을 받는다.
6. 한가함 판정은 포그라운드 프로세스 그룹 기준이라 셸 내장 `read` 대기 중에도 `cd` 를 주입할 수 있다.
7. 0x1D 뒤 같은 입력 덩어리의 바이트 중 해석하지 못하는 시퀀스는 버려진다.
8. zsh, fish 는 이 환경에 없어 확인하지 못했다. macOS/antigravity 에서의 `Ctrl+]` 도달은 사용자 확인 사항이다.
9. 이 환경에서 시험은 Linux 의 bash/dash 로만 했다.

## 7. 발견한 결함과 처리

- C1 중 발견·수정: 새 ratatui 터미널이 화면 전환 없는 경로에서 이전 글자와 섞임(deviations #11), 메인 루프의 `subshell_busy` 가 셸 종료 뒤에도 남을 수 있던 문제(수정 완료).
- C2 최종 점검에서 새로 발견한 결함은 **없다.** 모든 점검이 첫 실행에서 통과했고 5회 반복에서도 불안정한 시험은 관찰되지 않았다.

## 8. 사용자 실환경 확인 절차

1. **키 도달**: `sel --keytest --keys <classic|mac|remote>` 에서 `Ctrl+]` 를 눌러 `ctrl+] (ctrl+5)` 로 표시되는지 확인한다. macOS 터미널과 antigravity(remote)에서 특히 확인하고, 표시되지 않으면 `[keys]` 로 다른 키를 연결하거나 팔레트(`서브셸`)를 쓴다.
2. **기본 전환**: `Ctrl+]` 로 셸에 들어가 `echo hi`, `export X=1` 후 `Ctrl+]` 로 패널에 돌아왔다가 다시 들어가 `echo $X` 와 히스토리(위 화살표)가 유지되는지 확인한다.
3. **cwd 동기화**: 패널에서 다른 디렉터리로 이동한 뒤 진입하면 셸 `pwd` 가 같은지, 셸에서 `cd` 하고 복귀하면 활성 패널이 그 디렉터리로 바뀌는지 확인한다. `sleep 30` 실행 중 진입하면 `cd` 가 입력되지 않는지도 본다.
4. **실제 대화형 프로그램**: 셸에서 `vim`, `less`, `htop` 을 실행하고 `Ctrl+]` 로 패널에 갔다가 다시 들어가 화면이 다시 그려지는지, 정상 종료 후 프롬프트가 돌아오는지 확인한다. 패널 화면 동안 낸 출력(`sleep 3; echo done` 후 곧바로 `Ctrl+]`)이 재진입 때 보이는지도 본다.
5. **작업 제어와 창 크기**: `sleep 100` 에 `Ctrl+C`, `Ctrl+Z` 후 `fg`, 터미널 창 크기를 바꾼 뒤 `stty size`/`vim` 이 새 크기를 따르는지(서브셸 화면 중과 패널 화면 중 양쪽) 확인한다.
6. **다른 셸**: bash 외에 zsh, fish 가 있으면 `[subshell] shell = "zsh"` (또는 `fish`)로 진입·복귀·`cd` 동기화·`exit` 안내를 확인한다(이 환경에서는 미확인).
7. **셸 종료**: `exit` 또는 `Ctrl+D` 후 패널에 `서브셸이 종료되었습니다(종료 코드 N)` 가 보이고 다시 `Ctrl+]` 하면 새 셸(환경변수 초기화)인지 확인한다. 다른 터미널에서 셸을 `kill -9` 했을 때도 패널로 복귀하고 터미널이 정상인지 본다.
8. **sel 종료**: 서브셸에서 `sleep 100` 을 포그라운드로 실행한 채 패널로 돌아와 종료하면 확인 문구가 뜨는지, 한가한 셸이면 바로 종료되는지, 종료 후 `ps` 에 셸·`sleep` 잔재가 없는지 확인한다.
9. **중첩 거절**: 서브셸 안에서 `sel` 을 실행해 `Ctrl+]` 를 누르면 `이미 서브셸 안에서 실행 중입니다` 로 거절되는지, 서브셸 밖에서 실행한 sel 은 정상인지 확인한다.
10. **회귀**: 서브셸을 쓰지 않고 평소 사용(탐색, 복사, `Ctrl+O` 출력, `vim` 실행 후 복원, 5만 항목 디렉터리 속도)에 이전과 차이가 없는지 확인한다.
