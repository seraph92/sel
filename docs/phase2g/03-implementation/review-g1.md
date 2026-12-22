# Phase 2g 검토 보고 (Claude)

- 대상: `205bc2c`(remote-win / remote-mac, `--keytest --check`) + 검토 중 수정. 결론: **통과 — 사용자 확인 대기.**
- 직접 재현: fmt/clippy 통과, `cargo test` 424개 5회 연속 통과(수정 후 1회 재확인), pty·pty_keycheck·pty_profile·pty_peek·pty_subshell 통과, 새 의존성 0, `unsafe` 13블록 불변. 기존 테스트 수정은 사전 승인한 3줄(`profile_switch.rs` 2, `readme.rs` 1)뿐. 사용자 홈 `~/.config/sel/`은 작업 전후 비어 있음(2f에서 정리한 이후 생성된 파일 없음).
- 에이전트 질문에 대한 결정: remote-win의 `.`(숨김 전환)·`/`(찾기)는 명령 첫 글자(`./run.sh`, `/bin/ls`)와 겹쳐 **제 설계 결함**. `/` 제거(찾기는 `F2`/`Esc 2`), 숨김 전환은 `#`으로 이동. 실제 입력으로 `./x`·`/bin`이 명령줄에 들어가고 `#`이 숨김 파일을 전환함을 PTY로 확인. README 3곳 정정.
- 한계(설계자 추정): 예약 키 표는 이 Linux 환경에서 검증 불가. F2~F4(remote-win)와 확인되지 않은 Ctrl 키(remote-mac)의 도달은 사용자 PC에서 `sel --keytest --check <프로파일>`로 확정.
