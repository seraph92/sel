# Phase 2f 요약 — 실행 중 키 프로파일 변경

## 요구사항 상태
| 항목 | 상태 |
|---|---|
| 액션 `SwitchProfile`(`키 프로파일 변경`), 기본 키 없음, 팔레트로 도달 | 완료 |
| 선택 대화상자(현재 `●`, `↑↓`/`1~3`/`Enter`/`s`/`Esc`) | 완료 |
| 즉시 적용(사용자 `[keys]` 유지, 접두 초기화, 상태줄·메시지, 경고 표시) | 완료 |
| `ReloadConfig` 뒤 override 유지, 저장 시 해제 | 완료 |
| 저장(최소 줄 편집·검증·원자 교체·권한 유지·파싱 불가 거부) | 완료(저장 키는 `[general] keys`, deviations D1) |
| `--keys`/`SEL_KEYS` 안내 문구 | 완료 |
| 사용자 정의 프로파일 목록 | 비범위 |

## 저장 규칙
`[general]` 표의 `keys = "이름"` 한 줄만 수정. 없으면 `[general]` 머리글 아래 추가, `[general]`이 없으면 끝에 추가, 파일이 없으면 상위 디렉터리와 함께 생성. 주석·다른 항목·CRLF 보존, 권한 유지, 심볼릭 링크는 대상 파일 수정, 같은 디렉터리 임시 파일 후 rename, 쓰기 전 파싱 검증(다른 값 불변 확인). 파싱 불가 파일은 쓰지 않고 오류 대화상자.

## 최종 점검
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` 통과.
- `cargo test` 5회 반복: 매회 408개 통과·실패 0(새 `tests/profile_switch.rs` 12개 포함).
- PTY: pty.py, `SEL_TEST_VIM=1` pty.py, pty_subshell, pty_peek, pty_archive, pty_archive_cp949, pty_archive_more, pty_sftp, pty_sftp_write, pty_sftp_auth, pty_remote_edit, pty_profile 모두 통과.
- 성능(릴리스 `large_dir.py`): 목록 첫 표시 128.91 ms(기준 ≈129 ms), 로딩 중 입력 0.17 ms, PageUp 중앙값 0.20 ms.
- 사용자 `~/.config/sel/config.toml`: 시험 전후 동일(이 환경에는 파일 없음; pty_profile.py 가 존재 시 해시 비교). 모든 저장 시험은 임시 디렉터리.
- 잔재: 시험이 만든 프로세스 0(남아 있는 sshd 는 시스템 리스너).

## 사용자 확인 절차
1. Antigravity Remote 등에서 `Esc 9`(또는 `F9`) → `키 프로파일` 검색 → Enter.
2. `remote`/`mac` 선택 후 `Enter`로 키가 도달하는지(`sel --keytest`) 확인.
3. 마음에 들면 같은 방법으로 `s`를 눌러 저장하고, 재실행 시 `[general] keys`가 반영되는지 확인(`--keys`/`SEL_KEYS`가 있으면 그쪽이 우선).
