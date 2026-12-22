# sel MVP 최종 인수 보고서

2026-12-21 · M8 구현 및 Linux 검증 완료 · 사용자 확인 대기

Phase 1 기능 8개와 비기능 요구 5개를 구현했다. Phase 2 기능 4개는 이번 범위에서 제외했다. 구현 상태와 실환경 검증 범위는 구분한다. 특히 최신 빌드의 macOS 및 Antigravity 동작은 사용자 확인이 남았다.

## 최종 점검

Linux 로컬 환경에서 Rust 1.100.1로 실행했다. PTY 스크립트는 저장소 루트에서 디버그 바이너리를 사용한다.

| 검사 | 결과 |
|---|---|
| `cargo fmt --check` | 통과 |
| `cargo clippy --all-targets -- -D warnings` | 통과 |
| `cargo test` | 33개 통과, 실패 0개, 무시 0개 |
| `cargo build` | 통과 |
| `python3 tests/pty.py` | 통과. 커서 위치 무응답, 진단, 무색 모드, 도구 인자, 실행 실패 복귀, 강제 대기와 Python 출력 확인 |
| `SEL_TEST_VIM=1 python3 tests/pty.py` | 통과. 실제 Vim을 열고 종료한 뒤 화면, raw 입력, 종료 시 터미널 속성 확인 |
| `cargo build --release` | 통과. 실행 파일은 `target/release/sel` |

Rust 테스트는 라이브러리 1개, exec 10개, input 7개, layout 6개, ops 6개, panel·readme·wide 각 1개다. PTY 및 성능 스크립트는 별도 실행이다.

## 요구사항 상태

모듈 경로는 `src/` 기준이다. 테스트 이름은 `cargo test 이름`으로 찾을 수 있다.

| ID | 요구사항 | 상태 | 구현 및 확인 근거 |
|---|---|---|---|
| FR-01 | 듀얼 페인과 Tab | 구현됨 | app, ui/panel · navigation, profiles, PTY에서 Tab 전환 확인 가능 |
| FR-02 | 디렉터리 탐색과 커서 복원 | 구현됨 | app, fs/listing · navigation, cd_history_and_failure |
| FR-03 | 이름·크기·수정 시각·권한 | 구현됨 | fs/entry, fs/perm, ui/cmdline · snapshot, info_and_status |
| FR-04 | 복사·이동·삭제·이름 변경·폴더 생성 | 구현됨 | ops, app/jobs, ui/dialog · marked_copy_and_link_delete, moves, safety, conflict_replies |
| FR-05 | 실행·편집·셸 명령 | 구현됨 | exec, app/commands · execution_modes, simple_cd_only, interactive_modes_and_paths, tests/pty.py |
| FR-06 | Ctrl+O 출력 기록 전환 | 구현됨 | exec/output_log, ui/output_view · capture_and_toggle, output_scroll_and_follow |
| FR-07 | NC/MC 계열 키 | 구현됨 | input/keymap, profiles/classic.toml · prefix_fallback_and_literal_input, documented_keys_match_profiles |
| FR-08 | 환경별 키와 대체 입력 | 구현됨 | input/profile, keytest, profiles 디렉터리 · profiles, detection, help_uses_profile |
| FR-09 | 파일 검색·필터 | 미구현(Phase 2) | 팔레트 검색은 액션에만 적용한다. 파일 검색은 후속 범위다. |
| FR-10 | 압축 파일 탐색·해제 | 미구현(Phase 2) | 현재 fs/listing은 로컬 디렉터리를 읽는다. |
| FR-11 | 원격 파일 연결·즐겨찾기 | 미구현(Phase 2) | remote는 키 프로파일이다. 내장 SSH/SFTP 연결과 즐겨찾기는 후속 범위다. |
| FR-12 | 사용자 테마·단축키 파일 | 미구현(Phase 2) | ui/theme은 고정이고 input/profile은 내장 TOML만 읽는다. |
| NFR-01 | 한글과 문자소, 셀 단위 배치 | 구현됨 | text, ui · contract, wide, snapshot, cursor_and_scroll, streaming_tail |
| NFR-02 | 응답성과 변경분 렌더링 | 구현됨 | main, fs/listing, ops, exec/capture, ui/panel · tests/large_dir.py, cancel_copy, cancel_group |
| NFR-03 | Linux·macOS·IDE 터미널 호환 | 구현됨 | input/profile, keytest, exec/interactive · detection, tests/pty.py. M3 사용자 키 검사 외 최신 macOS·Antigravity 실환경은 미검증 |
| NFR-04 | 단일 바이너리 | 구현됨 | Cargo.toml, input/profile의 내장 키맵, release 빌드. 셸·편집기·뷰어는 사용자 환경 도구 사용 |
| NFR-05 | 삭제·덮어쓰기 확인 | 구현됨 | app/jobs, ops/copy · marked_copy_and_link_delete, conflict_replies, changed_target_requires_new_approval |

## 설계별 수용 기준

### 02 키 바인딩 §9

- [x] 1. 프로파일 3종 파싱과 중복 거부 — `profiles`, `reject_bad_keys`.
- [x] 2. Ctrl+I/M/H/J/[ 금지 — `reject_bad_keys` 및 같은 파서로 내장 프로파일 로드.
- [x] 3. 전체 32개 액션 도달 — `profiles`에서 각 팔레트와 Action::ALL 일치 확인. `documented_keys_match_profiles`에서 README 표 대조.
- [x] 4. Esc → 5, 800ms 만료, Esc → x — `prefix_and_text`, `prefix_fallback_and_literal_input`.
- [x] 5. 한글 자모·음절 입력 — `prefix_and_text`, `cursor_and_scroll`.
- [x] 6. 입력 도중 +, -, * 보존 — `prefix_and_text`. 빈 입력의 선택 동작은 `marked_hidden_and_sort`.

### 03 화면 §4

- [x] 1. 한글·영문·이모지·결합문자 패널 경계 — `snapshot`, `navigation`.
- [x] 2. 열 제거와 크기 변경 — `snapshot`에서 패널 폭 30~100셀, `resize_fuzz`에서 60×12~200×60 사이 160회 및 최소 크기 미만 전환·복구.
- [x] 3. 한글 입력·삭제 커서 — `cursor_and_scroll`에서 TestBackend 커서 좌표 및 수평 스크롤 확인.
- [x] 4. 실제 5만 항목 — `cargo build --release` 후 `python3 tests/large_dir.py`. M7 측정에서 시작부터 첫 파일까지 135.04ms, 로딩 중 키 반응 0.16ms. 끝으로 이동 후 PageUp 100회 중앙값 0.22ms, 95백분위 0.29ms, 최대 0.67ms. 로컬 120×30 PTY 기준이며 파일 생성 시간과 네트워크 지연은 제외했다.
- [x] 5. NFD 한글 — `snapshot`에서 분리 자모 파일명의 NFC 표시, `contract`에서 한글 셀 폭 확인.

### 04 파일 작업과 실행 §7

- [x] 1. 마크 3개와 하위 디렉터리·링크 복사 — `marked_copy_and_link_delete`.
- [x] 2. 복사 중 취소와 임시 파일 제거 — `cancel_copy`에서 실제 임시 파일 생성 후 취소.
- [x] 3. 자기 하위로 복사·이동 거부 — `safety`에서 심볼릭 링크 경유 대상과 동일 파일 검사.
- [x] 4. 덮어쓰기·건너뛰기·각 전체 적용·취소 — `conflict_replies`. 확인 후 대상 교체는 `changed_target_requires_new_approval`.
- [x] 5. 동일 파일시스템 이동과 EXDEV — `moves`에서 아이노드 유지, 모의 EXDEV 성공과 실패 시 원본 보존 확인.
- [x] 6. 링크 삭제와 기본 ‘아니오’ — `marked_copy_and_link_delete`.
- [x] 7. 한글·공백·작은따옴표·달러 기호 파일명 — `marked_copy_and_link_delete`, `interactive_modes_and_paths`, `tests/pty.py`의 외부 도구 인자 확인.
- [x] 8. 한글 출력, Ctrl+O, 청크 경계 — `capture_and_toggle`, `ansi_and_utf8`.
- [x] 9. sleep 10 중단 — `cancel_group`, `force_stop_and_quit_confirmation`. 추가 확인은 실행 직후 Ctrl+C를 누르고 패널 전환 및 키 반응을 살핀다.
- [x] 10. Vim 종료 후 복원 — `SEL_TEST_VIM=1 python3 tests/pty.py`. 테스트에서만 Vim 자체의 커서 질의를 껐다.
- [x] 11. 8 MiB·10,000줄 제한 — `limits`. 줄바꿈 증분 계산은 `streaming_tail`.
- [x] 12. 존재하지 않는 홈 하위 경로 — `cd_history_and_failure`에서 오류와 기존 위치 유지 확인.

## 미구현/제한

- Phase 2의 FR-09~12는 미구현이다. Phase 1 내 부분 구현으로 분류한 항목은 없다.
- 백그라운드 명령이 출력 파이프를 열어 두면 닫을 때까지 실행 중으로 표시된다. 대화형 출력은 실행 요약만 남고 캡처 ANSI 색은 제거된다.
- 긴 비ASCII 출력은 개행 전 자동 추적 계산을 줄였다. 화면 크기 변경, 수동 스크롤, 긴 줄 완성 및 로그 상한에서의 재계산은 지연될 수 있다.
- 삭제는 휴지통을 거치지 않는다. 숨긴 선택도 대상이다. 최종 검사와 rename 사이의 외부 변경은 원자적으로 차단하지 않는다. 실제 교차 장치 검증은 모의 EXDEV로 대체했다.
- macOS와 Antigravity Remote에서 M3 키 진단은 사용자가 확인했다. 최신 빌드 전체 흐름의 실환경 확인은 남아 있다.

## 사용자 최종 확인 절차

1. 서로 다른 임시 폴더 두 곳을 준비한다. 한쪽에 한글·공백 파일을 만들고 `./target/release/sel --keys mac 왼쪽경로 오른쪽경로`로 실행한다. IDE에서는 `--keys remote`를 사용한다.
2. Tab으로 두 패널을 전환한다. 원본을 선택해 Ctrl+Y로 복사하고 오른쪽에서 복사본만 삭제해 본다. mac은 Ctrl+K, remote는 F8이다. 먼저 Enter만 눌러 기본 취소를 확인한다.
3. `python3 -c 'print(123)'`의 결과를 Ctrl+O로 다시 보고 `!echo 한글` 종료 후 Enter 대기를 확인한다.
4. `cd "한글 폴더"`와 `cd .. && pwd`를 비교한다. 후자는 패널 위치를 바꾸지 않는다. Vim을 열고 `:q`로 종료한 뒤 입력, 크기 변경 및 화면 복원을 확인한다.
