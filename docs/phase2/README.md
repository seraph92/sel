# sel — Phase 2 문서

- 범위(사용자 결정, 2026-12-21): **Phase 2a** = FR-09 검색·필터 + FR-12 설정·테마·키 + 사용성 보완 묶음.
- 제외(2b 이후): FR-10 압축 탐색, FR-11 원격 SSH/SFTP, PTY 서브셸 `Ctrl+O`. (2b에서 VFS 계층을 먼저 설계. SFTP는 **시스템 ssh/sftp 활용** 방침 확정.)

| 단계 | 위치 | 상태 |
|------|------|------|
| 분석 | `01-analysis/analysis.md` | 승인됨 (2026-12-21) |
| 설계 | `02-design/` | 승인됨 (2026-12-21) |
| 구현 | `03-implementation/` | 시작 전 |

MVP(Phase 1) 문서는 `docs/01-analysis`, `docs/02-design`, `docs/03-implementation`에 있으며 Phase 2a는 그 **계약을 유지**한 채 확장한다 (설정 파일이 없으면 MVP와 동일하게 동작해야 함).

## 확정된 기본값 (P1~P6)

설정 파일 `~/.config/sel/config.toml` / 내용 검색 포함(A5, 연기 가능) / 히스토리 기본 저장(0600) / 테마 색 16·256·`#rrggbb`(자동 강등) / 캡처 실행 시 색 유도 기본 켬 / 백그라운드 프로세스가 남은 채 종료 시 확인 후 종료(프로세스는 유지).

## Phase 2a 종료

- 2026-12-22 사용자 승인으로 Phase 2a(A0~A9)를 종료한다.
- 검토 기록: `03-implementation/review-a2.md`, `review-a5.md`, `review-a9.md`. 요약: `03-implementation/summary.md`.
- 최종 상태: 테스트 92개, fmt·clippy·PTY 통과, 미구현 요구사항 없음.
- 이월: Phase 2b(FR-10 압축 파일, FR-11 SFTP, PTY 하위 셸 Ctrl+O), antigravity `Ctrl+D`·`F2` 도달 확인.

## Phase 2b·2c·2d 종료

- 2026-12-22 사용자 승인으로 Phase 2b(VFS·압축·SFTP·CP949), Phase 2c(PTY 서브셸), Phase 2d(원격 복사·편집, 추가 압축 형식, SSH 대화형 인증)를 종료한다. 요약: `docs/phase2b/03-implementation/summary.md`, `docs/phase2c/03-implementation/summary.md`, `docs/phase2d/03-implementation/summary.md`.
- 종료 시점 상태: 테스트 395개(5회 연속 통과), fmt·clippy·PTY 스크립트 통과, 새 의존성은 2b의 `zip`·`tar`·`flate2`뿐, `unsafe` 13블록(`src/pty.rs` 10, `src/exec/` 3).
- 종료와 별개로 **이 개발 환경에서 검증하지 못해 이월하는 항목**: 실제 `.rar` 열기, 실제 계정 암호·OTP·FIDO 인증, 서로 다른 실제 서버 두 대 사이의 복사, zsh·fish 서브셸, `--keytest`로 `Ctrl+]`·`Ctrl+K`·antigravity `Ctrl+D`/`F2` 도달 확인, 한글 이름 zip/tar.gz·CP949 zip 실물 확인.
- 미해결 관찰: `home_listing_matches_local_directory` 1회 실패(재현 안 됨), `closing_connections_leaves_no_ssh_processes` 완화만 하고 근본 원인 미확정.
- Phase 2e는 아래 별도 절에서 종료한다.

## Phase 2e·2f·2g 종료

- 2026-12-22 사용자 승인으로 Phase 2e(서브셸 화면 오버레이, 기본 키 `Ctrl+\`), Phase 2f(실행 중 키 프로파일 변경), Phase 2g(`remote-win`·`remote-mac` 프로파일, `sel --keytest --check`)를 종료한다. 요약: `docs/phase2e/03-implementation/summary.md`, `docs/phase2f/03-implementation/summary.md`, `docs/phase2g/03-implementation/summary.md`.
- 종료 시점 상태: 테스트 424개(5회 연속 통과), fmt·clippy·PTY 스크립트 통과, 새 의존성 없음, `unsafe` 13블록 불변. 사용자 홈 `~/.config/sel/`은 비어 있음(2f 작업 중 생긴 잔재 파일은 삭제함).
- 이월(사용자 환경에서 확인): `sel --keytest --check remote-win|remote-mac`로 각 PC의 키 도달 확인(예약 키 표는 설계자의 추정이므로 결과에 따라 키 조정), 앞선 이월 항목(실제 `.rar`, 계정 암호·OTP·FIDO, 서버 두 대 사이 복사, zsh·fish, 한글 이름 압축 실물 확인).
- 미해결 관찰은 그대로: `home_listing_matches_local_directory` 1회 실패, `closing_connections_leaves_no_ssh_processes` 완화만 하고 근본 원인 미확정.
- 설계 정정 기록: 2f 설계의 `[keys] profile`은 오류였고 실제 저장 위치는 `[general] keys`(구현이 올바름). 2g 설계의 `remote-win` 구두점 키 `.`·`/`는 명령 입력과 겹쳐 `#`으로 대체하고 `/`는 제거함.
