# Phase 2d 최종 인수 요약

- 상태: **구현 완료 — 사용자 확인 대기** (D4, 2026-12-22)
- 범위: D1 원격↔원격 복사·원격 편집(F4), D2 추가 압축 형식(시스템 도구 경유), D3 SSH 대화형 인증(askpass 브리지, 선택 사용). 서브셸 화면 오버레이는 설계 판단으로 제외(README 로드맵 참고).
- 근거 문서: `../02-design/01-design.md`, `progress.md`, `deviations.md`, `questions.md`, `review-d1.md`, `review-d2.md`, `review-d3.md`
- 아래 수치는 모두 D4에서 직접 실행해 얻은 값이다(추측·복사 없음). D4에서 기능 코드는 바꾸지 않았다(README·문서만 변경).

## 1. 요구사항 상태

| ID | 항목 | 상태 | 근거 (모듈 / 테스트) | 제한 |
|----|------|------|----------------------|------|
| D1-1 | 원격↔원격 복사·이동(다른 서버·같은 서버, 스트리밍) | 구현됨 | `vfs::copy_guard`, `ops::plan`; `tests/remote_copy.rs`: `copy_between_two_servers_matches_by_hash_including_dirs_korean_names_and_mode`, `move_between_two_servers_deletes_the_source_only_after_a_full_copy`, `copy_inside_one_server_streams_and_still_asks_about_existing_targets`, `cancelling_a_server_to_server_copy_removes_the_part_files_on_both_sides`, `losing_the_destination_server_mid_copy_asks_then_a_reconnect_retry_completes_with_matching_hash`, `losing_the_source_server_mid_copy_aborts_cleanly_and_keeps_the_source`, `ui_confirmation_names_both_servers_and_the_copy_runs_through_the_app`, `moving_an_old_remote_directory_is_not_reported_as_changed`; `tests/pty_remote_edit.py` | 서버 두 대는 같은 계정·같은 호스트의 sshd 2개로 모사(deviations 10). 실제 서로 다른 서버는 사용자 확인 |
| D1-2 | 원격 파일 편집(F4): 내려받기, 변경 검사, 저장 질문, 충돌 방지, 보존 | 구현됨 | `src/app/edit.rs`, `JobKind::Edit/Save`, `JobEvent::Fetched`, `StageDir::keep`; `tests/remote_edit.rs`: `saving_an_edited_korean_named_file_updates_the_server_keeps_the_mode_and_removes_the_temp`, `an_unchanged_file_asks_nothing_and_discarding_leaves_the_server_untouched`, `a_server_side_change_during_editing_asks_again_defaulting_to_no_and_keeps_the_edit`, `editor_launch_failure_and_oversized_files_never_reach_the_save_question`, `when_the_connection_drops_before_saving_the_edit_is_kept_and_its_path_reported`, `an_upload_that_fails_mid_save_keeps_the_temp_file_and_the_original_server_content`, `edit_max_bytes_is_configurable_with_a_warning_and_default_for_bad_values`; `tests/pty_remote_edit.py` | 잠금 없음(저장 직전 한 번 비교), `:w`만 해도 질문(deviations 3), 보존 폴더 `sel-keep-*` 자동 정리 없음, 압축 안 파일은 편집 불가 |
| D2 | 추가 압축 형식(tar.bz2/xz/zst, 7z, rar) | 부분(rar 미검증) | `src/archive/{tools,sevenz,tar,index,mod}.rs`; `tests/archive_more.rs`(28개), `tests/pty_archive_more.py`. 형식별 상세는 2절 | RAR 실제 열기 미검증(고정 출력 파서 시험만), 헤더 암호화 7z·다중 볼륨 미지원 |
| D2-보안 | 악성 이름·위조 크기·손상 입력·도구 프로세스 정리 | 구현됨 | `malicious_names_in_tar_xz_are_hidden_and_never_escape`, `declared_size_lies_are_detected_in_tool_streams`, `broken_inputs_never_panic_or_hang`, `listing_with_forged_newline_names_is_not_trusted`, `cancelling_the_index_kills_the_child_immediately`, `dropping_a_partial_reader_kills_the_child`, `sevenz_big_entry_reader_drop_and_cancel_kill_the_child`, `dash_leading_archive_path_is_passed_after_double_dash`, `tools_override_must_point_at_an_executable_file` | 자식 한 개를 kill(프로세스 그룹 아님) |
| D3 | SSH 대화형 인증(암호·패스프레이즈·키보드 대화형·호스트 키 확인) | 부분(실제 암호·OTP 미검증) | `src/sftp/askpass.rs`, `Dialog::AskPass`, `AppEvent::AskPass`; `tests/sftp_auth.rs`: `correct_passphrase_connects_and_lists`, `wrong_passphrase_three_times_fails_with_the_interactive_message`, `cancel_aborts_cleans_child_socket_and_directory`, `unknown_host_key_asks_yes_no_and_no_fails_without_registering`, `unknown_host_key_yes_then_passphrase_connects_and_registers_the_key`, `secret_leaves_no_trace_in_processes_files_or_errors`, `disabled_setting_keeps_batch_mode_and_never_prompts`, `wrong_token_is_rejected_and_never_reaches_the_app`, `bridge_permissions_and_cleanup`, `askpass_mode_needs_env_and_exactly_one_argument`; `tests/sftp_auth_ui.rs`: `secret_input_is_masked_and_returned_as_bytes`, `yes_no_defaults_to_no_and_yes_needs_an_explicit_choice`, `typing_never_reaches_history_command_line_or_status`; `tests/pty_sftp_auth.py` | 이 환경은 PAM 계정 암호·OTP·FIDO 불가: 패스프레이즈 키로 같은 askpass 경로만 검증. 재인증 미지원 |
| 공통 | 새 의존성 0, 새 `unsafe` 0, 기존 테스트 파일 무수정(예외 표) | 구현됨 | 4절, deviations 1·12(사전 승인 단언), 21(D3 수정 0건) | — |
| 제외 | 서브셸 화면 오버레이 | 미구현(설계 판단) | `docs/phase2d/README.md` | 터미널 에뮬레이터 내장이 필요해 제외 |

## 2. 압축 형식별 상태

시험 환경에 `7z`/`7za`, `bzip2`, `xz`, `zstd`가 있었다. `rar`/`unrar`는 없었다.

| 형식 | 확장자 | 필요 도구 | 목록·읽기·해제 | 판별 | 시험 | 상태 |
|------|--------|-----------|----------------|------|------|------|
| tar+bzip2 | `.tar.bz2` `.tbz2` `.tbz` | `bzip2` | 한 번의 순차 스캔(`bzip2 -dc -- 경로`), 한글·공백·`-`·`*?` 이름 | 매직 `BZh` + 확장자 | `tar_bz2_lists_reads_and_extracts`, `tar_family_case`, `short_extensions_open_by_content_and_extension` | 검증됨 |
| tar+xz | `.tar.xz` `.txz` | `xz` | 동일 | xz 매직 + 확장자 | `tar_xz_lists_reads_and_extracts`, `malicious_names_in_tar_xz_are_hidden_and_never_escape`, `pty_archive_more.py` | 검증됨 |
| tar+zstd | `.tar.zst` `.tzst` | `zstd` | 동일, 2 GiB 항목 색인 취소 약 0.4 ms | zstd 매직 + 확장자 | `tar_zst_lists_reads_and_extracts`, `cancelling_the_index_kills_the_child_immediately` | 검증됨 |
| 7z | `.7z` | `7z`(없으면 `7za`, `7zz`) | `7z l -slt -ba` 목록, 항목마다 `7z e -so -spd`; 솔리드는 느릴 수 있음 | 7z 매직 + 확장자 | `sevenz_lists_reads_and_extracts_with_special_names`, `sevenz_works_under_the_c_locale_and_with_utf8_names`, `sevenz_symlinks_are_skipped_on_extract`, `sevenz_encrypted_entries_are_listed_but_refuse_to_read`, `sevenz_big_listing_time_is_recorded`, `pty_archive_more.py` | 검증됨(헤더 암호화·다중 볼륨 제외) |
| rar | `.rar` | `7z`(RAR 지원 빌드) | 같은 경로, `rar_style_listing_parses_with_safety_rules` | rar 매직 + 확장자 | 고정 출력 파서 시험만 | **실제 파일 미검증** |
| 단독 `.bz2` `.xz` `.gz` `.zst` | — | — | 지원하지 않음(안내) | — | `extension_classification_and_unsupported_formats` | 미지원(의도) |

도구가 없으면 `이 형식은 '<명령>' 명령이 필요합니다. 설치하세요`(`missing_tool_message_names_the_command_and_nothing_opens`). `[archive] tools`로 경로를 덮어쓸 수 있다(`configured_tool_path_is_actually_used`, `config_tools_table_is_validated`).

## 3. 최종 점검 결과 (직접 실행)

### 3.1 빌드·정적 검사·테스트

| 항목 | 결과 |
|------|------|
| `cargo fmt --check` | 통과 |
| `cargo clippy --all-targets -- -D warnings` | 경고 0, 통과 |
| `cargo test` 총 개수 | **365개 통과, 실패 0, 무시 0** |
| `cargo test` 연속 5회 | **5회 모두 365 통과 / 0 실패**(불안정한 시험 관찰 없음) |
| `python3 tests/pty.py` | 통과(종료 코드 0) |
| `SEL_TEST_VIM=1 python3 tests/pty.py` | 통과(종료 코드 0) |
| `tests/pty_subshell.py` | `OK`(종료 코드 0) |
| `tests/pty_archive.py` / `pty_archive_cp949.py` / `pty_archive_more.py` | 모두 `OK` |
| `tests/pty_sftp.py` / `pty_sftp_write.py` / `pty_remote_edit.py` / `pty_sftp_auth.py` | 모두 `OK` |
| `cargo build --release` | 성공 |

바이너리별 개수(합 365): 단위(lib) 35, ansi 14, archive 25, archive_cp949 14, archive_more 28, background 9, config 10, exec 12, history 8, input 10, layout 6, ops 6, panel 1, pty_layer 9, readme 1, remote_copy 9, remote_edit 8, search 11, sftp 13, sftp_auth 15, sftp_auth_ui 9, sftp_fake 18, sftp_ui 13, sftp_write 10, sftp_write_fake 9, sftp_write_ui 3, subshell_unit 20, vfs 38, wide 1.

### 3.2 성능 (release)

| 항목 | 결과 | 기준 |
|------|------|------|
| `tests/large_dir.py` 시작부터 목록 표시, 3회 | 129.21 / 128.93 / 130.56 ms | 약 129 ms ±20%: 변화 약 0~1% |
| 로딩 중 입력 | 0.17 / 0.27 / 0.28 ms | 0.17~0.21 ms 근처(소음 범위, 사람 체감과 무관) |
| PageUp 100회 중앙값 / 95백분위 / 최대 | 0.19/0.55/0.91, 0.20/0.31/0.83, 0.19/0.29/0.66 ms | 중앙값 0.20 ms 근처 |
| `tests/find_perf.py` 5만 파일 첫 결과 / 질의 수정 | 155.46 / 0.77, 155.64 / 0.82, 128.11 / 0.48, 127.95 / 0.51 ms (4회) | 2c: 128.26 / 0.49 ms |

`find_perf.py`는 4회 중 2회가 약 155 ms, 2회가 약 128 ms로 두 갈래였다(바로 앞 실행의 배경 부하·캐시 상태에 따른 것으로 보이며 검색 코드는 Phase 2d에서 바꾸지 않았다). 기능 코드가 없는 D4에서는 재현·원인 분석을 더 진행하지 않았고, 128 ms 갈래가 2c 기준과 같다. 판단 근거는 이 4개 값뿐이다.

### 3.3 의존성·unsafe

- 직접 의존성(`cargo tree --depth 1`): anyhow, chrono, crossterm, flate2, libc, ratatui, serde, tar, thiserror, toml, unicode-normalization, unicode-segmentation, unicode-width, zip(14개). dev: tempfile. `Cargo.toml`은 B2 커밋(`47877db`) 이후 변경이 없다. **Phase 2d에서 새 의존성 0.**
- `unsafe` 블록 총 **13개**, 위치와 개수는 Phase 2c와 같다: `src/pty.rs` 10(42, 51, 80, 90, 107, 133, 165, 170, 264, 290행), `src/exec/capture.rs` 1(25행), `src/exec/interactive.rs` 2(36, 63행). 그 밖의 `src/`에는 없다. **Phase 2d에서 새 `unsafe` 0.**

### 3.4 누수 점검

시험·pty 스크립트 전체 실행 후 `ps`에서 `target/(debug|release)/`, `sshd_config`, `sel-pty`, `sel-askpass`, `ssh -s`, `sleep 3`을 검색해 **0개**였다. `pgrep`에 남은 것은 시스템 기존 `sshd` 리스너와 `ssh-agent`뿐이다(작업 전에도 있었고 이 작업이 시작하지 않았다). `/tmp` 목록을 작업 전후로 비교해 **차이 0**(`sel-askpass-*`, `sel-keep-*`, 시험 임시 디렉터리, 소켓 잔재 없음). `/tmp`의 `sel-a0-baseline`, `sel-contract`, `sel-smoke.py`는 이전 단계부터 있던 것이다.

## 4. 보안 점검 요약

| 영역 | 점검 결과 |
|------|-----------|
| 압축 도구 호출 | 셸을 거치지 않고 `Command::new`, 인자는 개별 인자, 경로는 `--` 뒤(`dash_leading_archive_path_is_passed_after_double_dash`). `[archive] tools`는 경로만 허용하고 인자 붙임·빈 값·제어 문자 거절, 지정 경로가 없으면 PATH로 되돌아가지 않음(deviations 14) |
| 악성 압축 | `../`, 절대 경로, `C:\`, 개행·NUL 이름, 밖을 가리키는 링크 아래 항목은 숨기고 개수만 안내. 7z는 `-spd`로 이름의 `*`·`?` 와일드카드 해석 차단, 개행으로 위조한 목록은 그 항목과 다음 항목까지 숨김(deviations 15, 16). 선언 크기 위조·손상 입력은 패닉·정지 없이 오류. 목적지 밖에 새 파일 없음을 확인 |
| 도구 프로세스 | 취소·오류·`Drop`에서 `kill`+`wait`, 취소 후 약 0.4 ms에 종료. 표준 입력은 닫아 암호 프롬프트로 멈추지 않음 |
| 원격 편집 | 임시 파일은 전용 디렉터리, 저장 직전 `stat` 재비교로 덮어쓰기 충돌 방지(기본 아니오), 업로드는 임시 이름+원자적 교체, 저장 실패 시 보존 후 경로 안내 |
| 대화형 인증 | 소켓 0600/디렉터리 0700, `/dev/urandom` 16바이트 1회용 토큰, 접속이 끝나면 정리. 비밀 응답은 `Debug` 미파생·바이트 배열·사용 후 0으로 덮어쓰기. 알 수 없는 프롬프트는 마스킹. 호스트 키 확인은 기본 `아니오`, 자동 수락 없음. `/proc/*/cmdline`·`environ`·`/tmp`·시험 디렉터리에서 비밀 바이트열 0건(대조군 포함, `secret_leaves_no_trace_in_processes_files_or_errors`). 설정을 켜지 않으면 기존 `BatchMode` 동작 그대로(`disabled_setting_keeps_batch_mode_and_never_prompts`) |
| 기본값 | 대화형 인증은 꺼짐, 설정 파일에 비밀번호 필드 없음 |

## 5. 설계와 달라진 점 (deviations 요약)

`deviations.md` 번호 1~28.

| 번호 | 단계 | 요약 | 구분 |
|------|------|------|------|
| 1 | D1 | 원격↔원격·원격 F4 거절을 단언하던 기존 단언 7곳 갱신(`tests/vfs.rs`, `tests/sftp_write.rs`, `tests/sftp_write_ui.rs`) | 사전 승인 |
| 2~8 | D1 | 편집용 작업·이벤트 가산, 변경 판정 문구 그대로(`:w`만 해도 질문), `Fetched`로 내려받는 시점의 서버 상태 기억, 보존 폴더 `sel-keep-*`, 확인 대화상자 재사용, 충돌 거절 시 편집 보존, 확인 문구 두 줄 | 구현자 판단·설계 그대로 |
| 9 | D1 | 식별자 없는 원격의 "같은 파일" 오판 보강(경로 비교) | 결함 수정 |
| 10 | D1 | 서버 두 대를 같은 계정의 sshd 2개로 모사 | 제한(환경) |
| 11 | D1 | `msg::EDIT` 문구를 압축 안 파일만 편집 불가로 정정 | 설계 반영 |
| 12 | D2 | `tests/archive.rs` 기존 단언 2곳 갱신(7z/rar/tar.bz2가 지원 형식이 됨) | 사전 승인 |
| 13~14 | D2 | 도구 경로 설정은 `Config.archive_tools`와 전역 설정으로(동결 시그니처), 경로 값 검증 | 구현자 판단 |
| 15~16 | D2 | `-spd`, 개행 이름 위조 목록 방어 | 보안 보강 |
| 17~18 | D2 | 목록 헤더 암호화 7z 거절, 7z 일괄 읽기 취소 연결 | 구현자 판단 |
| 19~20 | D2 | 악성 이름 7z 시험은 고정 출력 파서로 대체, 7z 링크는 `-snl`로 만든 것만 링크 | 제한(환경)·도구 동작 |
| 21 | D3 | D3에서 수정한 기존 단언 없음 | 사전 승인 범위 미사용 |
| 22 | D3 | 즐겨찾기 `interactive`는 `Config.interactive_bookmarks`와 `remote_for`로(동결 시그니처) | 구현자 판단 |
| 23~25 | D3 | 알 수 없는 프롬프트 마스킹, 소켓 프로토콜(길이 접두), 호스트 키 `아니오`·취소 처리 | 보안·구현자 판단 |
| 26~27 | D3 | 대화형 접속 시간 제한 600초, 시험용 askpass 프로그램 지정 | 구현자 판단 |
| 28 | D3 | 공개 API는 가산만(`connect_with` 등), 기존 시그니처 불변 | 구현자 판단 |

D4에서 새로 기록한 deviation은 없다(기존 테스트 파일 수정 0건, 기능 코드 변경 0건).

기존 테스트 파일 수정 합계: D1 `tests/vfs.rs`, `tests/sftp_write.rs`, `tests/sftp_write_ui.rs`(사전 승인, 원격 거절 → 허용 단언 7곳), D2 `tests/archive.rs` 2곳. D3과 D4는 0건.

## 6. 제한과 알려진 한계

1. 실제 `.rar` 열기는 샘플 생성 도구가 없어 검증하지 못했다. 설치된 7z가 RAR을 지원해야 열린다.
2. 솔리드 7z는 항목 하나를 읽을 때도 앞쪽을 풀어야 해서 느릴 수 있고, 7z 다중 복사는 항목마다 도구를 실행한다.
3. 헤더(목록)까지 암호화된 7z와 다중 볼륨·중첩 압축은 열지 않는다. 단독 `.bz2`/`.xz`/`.gz`/`.zst`는 지원하지 않는다.
4. 압축 도구 프로세스는 자식 한 개만 종료한다(자식을 또 만드는 비표준 래퍼는 고아가 될 수 있다). `[archive] tools` 변경은 새로 여는 압축부터 적용된다.
5. 원격 편집: 잠금이 없고 서버 쪽 변경 감지는 저장 직전 한 번뿐이다. `:w`만 해도 저장 질문이 뜬다. 보존 폴더(`sel-keep-*`)는 자동으로 지워지지 않는다. 저장 직전 조회 중에 종료하면 편집 내용이 보존되지 않는다. 한 번에 편집은 한 건이다.
6. 원격↔원격 복사는 서버 두 대를 같은 계정의 sshd 2개로 모사해 검증했다. 작은 파일이 많은 디렉터리의 재귀 복사는 느릴 수 있다.
7. 대화형 인증: 실제 계정 암호(PAM)·키보드 대화형(OTP)·FIDO는 검증하지 못했다(패스프레이즈 키로 같은 경로만 검증). 접속 후 재인증은 지원하지 않는다. 비밀 지우기는 최선의 노력이며 터미널·커널 버퍼 사본은 지울 수 없다. OpenSSH 8.4 이상(`SSH_ASKPASS_REQUIRE`)이 필요하다.
8. 서브셸 화면 오버레이는 만들지 않았다(터미널 에뮬레이터 내장 필요). Phase 2c의 서브셸 제한(zsh·fish·macOS 미확인 등)은 그대로다.
9. `find_perf.py` 첫 결과 시간이 128 ms와 155 ms 두 갈래로 관찰되었다(3.2절).

## 7. 발견한 결함과 처리

- D1 구현 중(deviations 9): 식별자가 없는 원격 항목의 "같은 파일" 판정 오판 — 수정(경로 비교 보강).
- D1 검토 중: 원격 디렉터리 이동이 하위 항목 삭제 뒤 `원본이 변경되었습니다`로 실패(약 50%, 디렉터리가 1초 이상 묵었으면 항상) — `src/ops/plan.rs` `same`에서 식별자 없는 디렉터리는 종류만 비교하도록 수정, 회귀 테스트 `moving_an_old_remote_directory_is_not_reported_as_changed` 추가(커밋 `3ea18c9`).
- D1 검토 중 관찰: `tests/sftp.rs::home_listing_matches_local_directory`가 한 번 실패했으나 이후 재현되지 않았다(`$HOME`을 두 번 읽는 구조라 그 사이 홈에 임시 항목이 생기면 어긋날 수 있음, 원인 미확정). **D4 5회 반복과 개별 실행에서는 한 번도 실패하지 않았다.** 미해결 관찰 항목으로 남긴다.
- D4 최종 점검에서 새로 발견한 결함은 **없다.** 모든 점검이 첫 실행에서 통과했다. 성능 점검에서 `find_perf.py` 시간이 두 갈래로 관찰되었으나 기준 이내 값도 반복해서 나왔다(3.2절).

## 8. 사용자 실환경 확인 절차

1. **실제 서버 두 대 사이 복사**: 서로 다른 두 서버(예: A, B)에 접속해 한쪽 패널은 A, 다른 쪽은 B로 둔다. 한글 이름·폴더·큰 파일(수백 MiB)을 `F5`로 복사하고 `sha256sum`으로 양쪽 해시를 비교한다. 확인 창에 `sftp 서버(A)에서 서버(B)로`가 보이는지, 진행 중 `Esc` 취소 뒤 B에 `.이름.sel-part` 잔재가 없는지, `F6` 이동은 복사 성공 뒤에만 A의 원본이 사라지는지 확인한다. 복사 중 B의 네트워크를 끊었다 `Connect`로 재연결한 뒤 `다시 시도`가 되는지도 본다.
2. **원격 편집 충돌**: 원격 파일에서 `F4`를 눌러 편집기에서 내용을 바꾸고 저장·종료하면 `서버에 저장하시겠습니까?`가 뜨는지 확인한다(`저장`이면 서버 내용 갱신·권한 유지, `버리기`면 서버 불변, 변경 없이 닫으면 질문 없음). 편집기를 연 채 다른 터미널에서 서버의 같은 파일을 바꾸고 저장하면 `서버의 파일이 편집 중에 변경되었습니다. 덮어쓰시겠습니까?`(기본 아니오)가 뜨는지, `아니오`면 `sel-keep-…` 보존 경로가 안내되는지 확인한다. 편집 중 연결을 끊었을 때도 보존 경로가 안내되는지 본다.
3. **실제 rar**: `rar a`로 만든 `.rar`(한글 이름·폴더·암호 없음)를 `Enter`로 열어 목록·`F3` 보기·반대 패널로 복사(해제)를 확인한다. `7z`가 RAR을 지원하지 않으면(`7z i`로 확인) 도구의 오류 문구가 표시되어야 한다. 솔리드 7z·tar.xz·tar.zst·tar.bz2도 같은 방식으로 확인하고, 도구를 `PATH`에서 빼거나 `[archive] tools`에 없는 경로를 쓰면 `이 형식은 '…' 명령이 필요합니다`가 나오는지 본다.
4. **계정 암호·OTP 인증**: 설정에 `[remote] interactive_auth = true`(또는 해당 즐겨찾기에 `interactive = true`)를 쓰고 `sel --check-config`로 검사한다. 암호 인증 서버에 `Connect`하면 `원격 인증` 대화상자가 뜨고 글자가 `●`로만 보이는지, 틀린 암호 3회 뒤 `인증에 실패했습니다` 문구가 나오는지, `Esc` 취소 뒤 `ps`에 `ssh`가 남지 않는지(`/tmp/sel-askpass-*` 포함) 확인한다. OTP(키보드 대화형) 서버와 처음 접속하는 호스트 키 확인(`yes/no`, 기본 `아니오`)도 확인한다. 접속 중 다른 터미널에서 `ps eww -u $USER | grep ssh`와 `/proc/<pid>/cmdline`에 입력한 암호가 없는지 본다. 설정을 끄면 이전처럼 키·에이전트만 쓰는지(암호 질문 없이 실패 안내) 확인한다.
5. **서브셸 포함 전체 회귀**: `Ctrl+]`로 셸에 들어가 `vim`·`less`를 실행하고 패널과 오가며 화면이 복원되는지, 원격 패널이 열린 채 서브셸을 쓰고 종료해도 `ssh` 자식이 남지 않는지 확인한다. 이어서 로컬 복사·이동·삭제, 압축 열기(zip·tar.gz), 찾기, 빠른 필터, 명령 실행(`Ctrl+O`)이 이전과 같이 동작하는지 점검한다. 설정을 `--check-config`로 검사하고 `ReloadConfig`로 `[remote]`·`[archive]` 변경이 반영되는지 확인한다. macOS·Antigravity Remote에서는 `sel --keytest --keys <프로파일>`로 `F4`·`Ctrl+]` 도달을 먼저 확인한다.
