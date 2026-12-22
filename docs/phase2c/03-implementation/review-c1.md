# C0~C1 검토 보고 (Claude)

- 대상: `6d4ba17`(C0 PTY 계층), `e0123ec`(C1 서브셸). 구현은 서브에이전트.
- 결론: **통과.**

## 직접 재현
| 항목 | 결과 |
|------|------|
| fmt / clippy | 통과 / 통과 |
| `cargo test` | **293개** 통과(이전 264 + `pty_layer` 9 + `subshell_unit` 20), 실패 0 |
| pty.py 3회 / vim / pty_subshell / pty_archive / pty_archive_cp949 / pty_sftp / pty_sftp_write | 모두 통과 |
| 기존 테스트 파일 수정 | `tests/input.rs` 1줄(`Action::ALL` 39→40, 사전 승인)뿐. 삭제된 줄도 그 1줄만 |
| 새 의존성 | 0 |
| unsafe | `src/pty.rs` **10블록**(SAFETY 주석), 기존 `src/exec/` 3곳 불변. `src/subshell.rs`의 `unsafe` 문자열은 주석. 규칙(`AGENTS.md`) 확장 범위 안 |
| 프로세스 잔재 | 테스트 후 sel/셸/ssh/sleep 잔재 없음 |
| **직접 실행한 서브셸 세션(PTY)** | `Ctrl+]`로 일반 화면 진입(`?1049l`)·`echo $((6*7))` 출력 확인, 셸에서 `cd /tmp` 후 복귀 시 패널 제목 `/tmp`, 환경변수 `SELFOO` 유지, `exit 7` → 패널 복귀와 `서브셸이 종료되었습니다(종료 코드 7)`, 다시 `Ctrl+]` → **새 PID**(663991→664035)·환경변수 초기화, sel 종료 코드 0, **termios 시작 값과 동일**, 잔재 0 |

## 메모
- 설계 외 `unsafe`(`fcntl` 2, `poll`, `read`)는 중계 루프에 필요해 같은 파일에 추가(#3) — 수용.
- Q-C1-1(`last_local` 해석): 활성 패널이 비로컬이면 cd 주입·패널 이동을 하지 않고 `last_local`만 갱신 — 설계 §4 의도와 일치, 수용.
- 시나리오 11~15는 설계 요구 10항목에 더한 추가 검증(입력 분리, 설정 적용, 출력 재생, 시작 실패, 터미널 소멸 시 고아 0)이며 통과.
- 알려진 제한: sel 자신이 SIGTERM/SIGKILL을 받으면 raw 모드 미복원(기존 동작과 동일, 셸에는 PTY 닫힘으로 SIGHUP), zsh/fish 미확인(환경에 없음), 비Linux에서 셸→패널 cwd 동기화 없음.
