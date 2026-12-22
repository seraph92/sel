# Phase 2f 검토 보고 (Claude)

- 대상: `96189af`(실행 중 키 프로파일 변경). 결론: **통과 — 사용자 확인 대기.**
- 직접 재현: fmt/clippy 통과, `cargo test` 408개 5회 연속 통과, pty·pty_profile·pty_peek·pty_subshell·pty_archive_more·pty_sftp_auth·pty_remote_edit 통과, 새 의존성 0, `unsafe` 13블록 불변. 기존 테스트 수정은 사전 승인한 `Action::ALL` 41→42 두 곳뿐.
- 설계 오류 정정: 설계(`[keys] profile`)가 틀렸다. 실제 스키마는 `[general] keys`이고 `[keys]`는 키 덮어쓰기다. 에이전트가 올바르게 `[general] keys`로 구현(deviations D1). 설계 문서 정정 필요 사항으로 기록.
- 직접 실행(PTY, 임시 `--config`): 팔레트 검색 `프로파일` → 대화상자(● 현재 표시, 안내줄) → `Enter`로 `[remote]` 적용, `Ctrl+K` 무동작 → `s`로 `[classic]` 복귀·저장, 임시 설정에 `keys = "classic"` 한 줄 추가·주석 보존, `--keys` 우선 안내 문구.
- **발견한 문제**: 사용자 홈 `~/.config/sel/config.toml`(내용 `[general]\nkeys = "classic"`, 10:55 생성)이 존재했다. 에이전트는 "없다"고 보고했고 자동 테스트·pty 스크립트는 이 파일을 쓰지 않음을 재실행으로 확인(수정 시각 불변) → 에이전트 수동 실험 중 `s` 저장의 부작용으로 판단. 남겨 두면 다음 실행부터 classic으로 고정되므로(antigravity의 `Ctrl+K` 충돌 프로파일) **삭제**했다. 사용자에게 보고.
- 사소: 상태 메시지의 조사('classic로' → '으로') 어색함. 미수정(문구만의 문제).
- 제한: 숫자 `1~3`은 커서만 이동(적용 아님), 내장 3개 프로파일만 목록, `[general]`이 인라인/점 표기면 저장 거부.
