# Phase 2e 검토 보고 (Claude)

- 대상: `1ae2709`(서브셸 화면 오버레이 ShellPeek, 자체 VT 에뮬레이터 `src/vt/`). 결론: **통과 — 사용자 확인 대기.**
- 직접 재현: fmt/clippy 통과, `cargo test` **395개 5회 연속 통과**, pty·pty_peek·pty_subshell·pty_archive_more·pty_sftp_auth·pty_sftp·pty_remote_edit 통과, 새 의존성 0, `unsafe` 13블록 불변(`src/subshell.rs`의 1건은 주석), 잔재 프로세스 0.
- 기존 테스트 수정: 사전 승인한 3곳(`tests/input.rs:53`, `tests/subshell_unit.rs:280`·`:295`)만. 차단 보고 후 설계 담당이 A안으로 승인(범위 확장은 `deviations.md`에 기록).
- 직접 실행(PTY): 서브셸 미실행 시 안내 문구, 서브셸에서 한글 출력·명령을 낸 뒤 패널에서 팔레트 `서브셸 화면 보기`로 오버레이 표시 확인, 아무 키로 닫힘·패널 불변, 서브셸 종료·sel 종료 정상.
- 제한: 읽기 전용(입력은 `Ctrl+]`), 마우스·스크롤백·전체 VT 호환 없음, 전체 화면 앱은 위쪽 약 5행이 잘림, 기본 키 바인딩 없음(`[keys]`로 지정), zsh/fish 미확인.
- 한계로 남는 설계 선택: 셸을 항상 에뮬레이터로 렌더링하는 완전 합성은 구현하지 않음(실제 터미널 중계 유지).
