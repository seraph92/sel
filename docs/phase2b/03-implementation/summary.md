# Phase 2b 최종 인수 요약

- 상태: **구현 완료 — 사용자 확인 대기** (B5, 2026-12-22)
- 범위: VFS 계층(FR-18), 압축 파일 탐색(FR-10), 원격 SFTP(FR-11). PTY 서브셸은 Phase 2c.
- 근거 문서: `01-analysis/analysis.md`, `02-design/01~04`, `progress.md`, `deviations.md`, `review-b1~b4.md`
- 아래 수치는 모두 B5에서 직접 실행해 얻은 값이다(추측·복사 없음).

## 1. 요구사항 상태

모두 **구현됨**이며 부분 구현·미구현 항목은 없다. 단, "제한" 열의 사항은 설계상 범위 밖이거나 알려진 한계다(5절 참고).

### 1.1 FR-18 VFS

| ID | 상태 | 근거 (모듈 / 테스트) | 제한 |
|----|------|----------------------|------|
| FR-18a 위치 추상화 | 구현됨 | `src/vfs/mod.rs`(`Location`, `Vfs`), `PanelState::location()`; `vfs.rs`의 `panel_location`, `mirror_and_swap_carry_the_whole_location`, `last_local_and_cwd_file_path` | — |
| FR-18b 공통 인터페이스 | 구현됨 | `Vfs` 트레이트, `LocalVfs`/`ArchiveVfs`/`RemoteVfs`/MemVfs(시험); `vfs_local_listing_matches_fs_listing`, `listing_sort_dotdot_and_directories_first`, `filter_sort_marks_history_palette_work_in_nonlocal` | — |
| FR-18c 복사 일반화 | 구현됨 | `ops`의 `JobVfs`; `conflicts_work_across_vfs`, `directory_trees_move_between_vfs`, `vfs_local_jobs_equal_legacy_spawn`, `cancelled_download_leaves_no_partial_file` | 압축은 원본 전용, 원격↔원격 복사 불가(설계 Q4) |
| FR-18d 미지원 작업 안내 | 구현됨 | `msg::readonly/no_move`; `shell_search_edit_and_enter_are_blocked_with_reason`, `read_only_rejections_have_exact_messages`, `read_only_vfs_rejects_changes` | 표시 시간은 기존 규칙 3초(deviations #4) |

### 1.2 FR-10 압축

| ID | 상태 | 근거 | 제한 |
|----|------|------|------|
| FR-10a Enter 진입·`..` 나가기 | 구현됨 | `src/archive/`; `enter_cd_and_open_as_archive_open_archives`, `cd_to_archive_opens_it_and_dir_named_zip_is_a_directory`, `leaving_the_archive_restores_the_cursor_and_title_shows_badge`, `lists_nested_implicit_and_korean_names_for_every_format`; `tests/pty_archive.py` | `.tar.bz2/.xz/.7z/.rar` 미지원(안내) |
| FR-10b 열람(F3) | 구현됨 | `vfs/stage.rs`; `view_stages_a_file_and_cleans_up`, `view_limit_comes_from_config_and_errors_clean_up`, `stage_*`(vfs.rs 6건) | 64 MiB 상한(`view_max_bytes`) |
| FR-10c 해제=복사 | 구현됨 | `tar_gz_batch_is_one_scan_in_archive_order`, `extraction_applies_modes_times_and_creates_empty_dirs`, `cancelling_extraction_removes_partial_file`, `conflict_dialog_inside_batch_callback`; `pty_archive.py` | 해제 중 파일 오류의 `다시 시도`는 `건너뛰기`로 처리(deviations #12) |
| FR-10d 보안 | 구현됨 | `archive/name.rs` 단일 정규화; `zip_slip_names_are_hidden_and_never_written`, `archive_symlinks_are_skipped_and_cannot_escape`, `existing_destination_symlinks_are_not_followed`, `forged_sizes_fail_and_leave_no_partial_files`, `bombs_stop_at_limits_with_a_message`, `entry_limit_truncates_with_a_note` | 링크는 건너뜀(Q3); 디렉터리 항목이 기존 링크를 만나면 오류(deviations #13) |

### 1.3 FR-11 원격 SFTP

| ID | 상태 | 근거 | 제한 |
|----|------|------|------|
| FR-11a 연결 | 구현됨 | `src/sftp/`; `home_listing_matches_local_directory`, `names_hidden_files_and_symlinks_are_shown`, `cd_sftp_connects_and_rejects_bad_targets`, `typed_target_connects_and_invalid_input_never_leaves_the_dialog_as_an_effect`, `pty_sftp.py` | 키/에이전트 인증만 |
| FR-11b 즐겨찾기 | 구현됨 | `config.rs`; `ctrl_k_opens_the_menu_and_bookmarks_filter_by_initials`, `remote_settings_and_bookmarks_parse_with_per_item_warnings`, `bookmark_path_and_identity_are_kept_verbatim_and_targets_keep_their_own_path`, `reload_config_applies_remote_settings`, `sample_config_documents_remote_settings` | — |
| FR-11c 탐색·열람·복사·삭제·새 폴더·이름 변경·이동 | 구현됨 | `download_small_and_large_files_match_by_hash`, `upload_small_large_and_korean_names_match_by_hash_with_mode_and_mtime`, `upload_conflicts_overwrite_skip_and_replace_atomically`, `remote_mkdir_recursive_delete_rename_and_same_connection_move`, `download_move_and_upload_move_copy_then_delete_the_source`, `pty_sftp_write.py` | 원격 편집 없음, 원격↔원격 복사·다른 연결 간 이동 불가, 같은 연결 안 이동만 허용(deviations #25) |
| FR-11d 상태·끊김·재연결 | 구현됨 | `killing_the_server_marks_the_connection_lost_without_hanging`, `connection_lost_during_upload_flows_to_error_question_and_retry_succeeds_after_reconnect`, `lost_connection_shows_state_in_the_app_and_reconnect_refreshes_every_panel`, `conn_lost_marks_only_the_panels_using_that_connection_and_keeps_the_listing`, `three_consecutive_timeouts_mark_the_connection_lost`, `watch_fires_once_on_loss_and_never_on_user_close`, `closing_connections_leaves_no_ssh_processes` | 오류 대화상자 중 화면에서 재연결 불가(대화상자를 닫은 뒤 Connect) |
| FR-11e 호스트 키·인증 메시지 | 구현됨 | `connection_errors_are_translated`(인증 실패·호스트 키·알 수 없는 호스트·이름 해석), `missing_sftp_subsystem_is_reported`, `permission_errors_have_korean_messages` | 호스트 키 불일치(`known_hosts` 변조)는 ssh 메시지 해석에 의존해 실제 서버로는 수동 확인(7절 (c)) |

### 1.4 NFR

| ID | 상태 | 근거 |
|----|------|------|
| NFR-12 무영향 호환 | 구현됨 | 기존 테스트 무수정(예외: `Action::ALL` 36→39 한 줄, 승인 #1/#5, B3 시험 단언 교체 승인 #6/#22, 하네스 경쟁 조건 #14), 5만 항목 목록 128.77~129.03 ms(기준 약 129 ms, 변화 ±1%) |
| NFR-13 UI 무정지·취소 | 구현됨 | `fifty_thousand_entries_list_without_blocking_the_ui`(UI 스레드 최대 0.95 ms), `cancelling_a_connect_attempt_kills_ssh_quickly`, `cancel_interrupts_a_silent_server_within_100ms_ticks`, `cancelling_a_blocked_read_or_write_takes_effect_within_100ms`, `indexing_can_be_cancelled_quickly`, `pty_sftp.py`의 접속 중 Esc |
| NFR-14 보안 기본값 | 구현됨 | `injection_targets_are_rejected_before_ssh_runs`, 압축 보안 시험(FR-10d), `hostile_names_are_ignored`, `control_characters_in_names_are_sanitized_for_display`, 호스트 키는 시스템 ssh에 위임(우회 옵션 없음) |
| NFR-15 자원 상한 | 구현됨 | `[archive]` 4개 상한(`bombs_stop_at_limits_with_a_message`, `entry_limit_truncates_with_a_note`), `[remote] max_entries`(`endless_valid_names_stop_at_max_entries`, `endless_ignored_names_terminate`, `huge_declared_lengths_do_not_allocate_or_panic`) |
| NFR-16 한글 폭·비UTF-8 이름 | 구현됨 | `non_utf8_names_keep_raw_bytes_on_extraction`, `panel_title_and_badge_use_text_widths`, `lists_nested_implicit_and_korean_names_for_every_format`; CP949 이름은 B6에서 복원(`tests/archive_cp949.rs`), 변환 불가 이름만 원시 바이트 보존 |
| NFR-17 의존성 | 구현됨 | 직접 의존성 14개 + dev 1개(3.3절): 압축용 `zip`·`tar`·`flate2` 3개만 신규, SFTP 신규 없음 |
| NFR-18 테스트 가능성 | 구현됨 | 임시 `sshd` 통합(`sftp.rs`, `sftp_write.rs`), 가짜 서버(`sftp_fake.rs`, `sftp_write_fake.rs`), MemVfs, 압축 샘플 바이트 조립. `sshd`/`ssh-keygen`이 없으면 통합 시험은 건너뜀(이 환경에서는 모두 실행됨) |

## 2. 설계 수용 기준 체크리스트

### 2.1 P2b-01 §8 (VFS)

- [x] 1. 기존 테스트 무수정 통과(예외 위 NFR-12), clippy/fmt 통과, 새 `unsafe` 없음 — 3.1·3.3절. 단 `tests/input.rs`의 `Action::ALL` 한 줄과 deviations #6/#22/#14의 승인된 수정이 있었다.
- [x] 2. 5만 항목 로컬 성능 ±20%, 입력 반응 불변 — `tests/large_dir.py` 3회(3.2절)
- [x] 3. 셸·검색·`--cwd-file`·편집기·실행 파일 호출부가 `local_path()`를 거침 — `shell_search_edit_and_enter_are_blocked_with_reason`, `local_panel_keeps_shell_find_and_enter`, `last_local_and_cwd_file_path`. 수동: `grep -rn "local_path()" src`
- [x] 4. 허용 조합표 전 칸과 안내 문구 — `allowed_combinations_table`, `same_remote_connection_is_still_rejected`, `same_connection_move_is_allowed_but_copy_and_other_connection_moves_are_rejected`
- [x] 5. Stage 임시 파일이 정상/취소/오류/종료에서 삭제 — `stage_success_opens_pager_and_cleans_after_viewer`, `stage_cancel_removes_temp_dir`, `stage_error_removes_temp_dir`, `stage_is_removed_when_app_state_is_dropped`

### 2.2 P2b-02 §8 (압축, 15항목)

| # | 항목 | 검증 |
|---|------|------|
| 1 | zip/tar/tar.gz 목록·중첩·암묵 디렉터리·한글/공백 | `lists_nested_implicit_and_korean_names_for_every_format`, `duplicate_names_last_wins_and_directory_beats_file`, `extension_classification_and_unsupported_formats` |
| 2 | zip-slip 이름 | `zip_slip_names_are_hidden_and_never_written` |
| 3 | 압축 내 링크 탈출 | `archive_symlinks_are_skipped_and_cannot_escape` |
| 4 | 기존 대상이 링크 | `existing_destination_symlinks_are_not_followed` |
| 5 | 선언 크기 위조 | `forged_sizes_fail_and_leave_no_partial_files` |
| 6 | 폭탄 | `bombs_stop_at_limits_with_a_message`(상한을 낮춘 합성 시료) |
| 7 | 항목 수 상한 | `entry_limit_truncates_with_a_note` |
| 8 | 암호화/미지원 방식 | `encrypted_and_unsupported_methods_are_listed_but_unreadable` |
| 9 | tar.gz 배치 한 번의 스캔 | `tar_gz_batch_is_one_scan_in_archive_order` |
| 10 | 손상·불일치·빈 파일 | `corrupt_mismatched_and_empty_files_report_errors` |
| 11 | 색인 중 취소 100ms | `indexing_can_be_cancelled_quickly`, `esc_cancels_opening_and_keeps_the_location` |
| 12 | F3 Stage 후 임시 삭제 | `view_stages_a_file_and_cleans_up` |
| 13 | 읽기 전용 거절 메시지 | `read_only_rejections_have_exact_messages` |
| 14 | 색인 캐시 재사용 | `index_cache_is_shared_and_invalidated_by_changes` |
| 15 | 나가기 커서 복원 | `leaving_the_archive_restores_the_cursor_and_title_shows_badge`; `pty_archive.py` |

모든 항목이 자동 테스트로 검증된다. 축소한 항목: 6번 폭탄은 1 GiB 대신 상한을 낮춘 시료로 시험한다(설계 지침과 동일). 수동 확인(실제 대용량 압축): 7절 (b).

### 2.3 P2b-03 §9 (SFTP, 12항목)

| # | 항목 | 검증 |
|---|------|------|
| 1 | 프레이밍·퍼징 스타일 | `sftp_fake.rs`: `handshake`, `bad_handshakes_are_rejected`, `huge_declared_lengths_do_not_allocate_or_panic`, `bogus_name_count_and_truncated_attrs_are_errors`, `unknown_packet_types_and_stray_ids_are_ignored`, `short_data_replies_are_requested_again_in_order` |
| 2 | 접속·목록·한글/공백·숨김·링크 | `home_listing_matches_local_directory`, `names_hidden_files_and_symlinks_are_shown`, `symlink_entries_are_resolved_in_a_batch` |
| 3 | 다운로드(큰 파일·해시·취소·끊김) | `download_small_and_large_files_match_by_hash`, `download_with_unusual_chunk_and_window_settings`, `copy_engine_downloads_tree_skips_links_and_cancel_cleans_partial_files`, `connection_dropped_mid_read_is_an_error_not_eof` |
| 4 | 업로드(충돌·원자 교체·`.sel-part` 제거) | `upload_small_large_and_korean_names_match_by_hash_with_mode_and_mtime`, `upload_conflicts_overwrite_skip_and_replace_atomically`, `aborted_writers_and_cancelled_uploads_remove_the_part_file`, `dropping_an_uncommitted_writer_closes_and_removes_the_part_file`, `commit_uses_posix_rename_when_advertised_and_remove_then_rename_otherwise` |
| 5 | mkdir/삭제/이름 변경/이동 | `remote_mkdir_recursive_delete_rename_and_same_connection_move`, `mkdir_remove_rename_and_setmode_send_the_expected_requests` |
| 6 | 권한 오류 | `permission_errors_have_korean_messages`, `unwritable_destination_reports_a_korean_permission_error` |
| 7 | 끊김·반응·재연결 | `killing_the_server_marks_the_connection_lost_without_hanging`, `connection_lost_during_upload_flows_to_error_question_and_retry_succeeds_after_reconnect`, `lost_connection_shows_state_in_the_app_and_reconnect_refreshes_every_panel`, `pty_sftp_write.py`(끊긴 뒤에도 키 입력에 즉시 반응) |
| 8 | 인증/호스트 키/호스트 없음/서브시스템 없음 | `connection_errors_are_translated`, `missing_sftp_subsystem_is_reported` |
| 9 | 대상 문자열 주입 거절 | `injection_targets_are_rejected_before_ssh_runs`, `pty_sftp.py` |
| 10 | 악의적 서버 | `hostile_names_are_ignored`, `endless_valid_names_stop_at_max_entries`, `endless_ignored_names_terminate`, `endless_empty_name_replies_are_an_error`, `over_long_and_empty_data_are_errors` |
| 11 | 5만 항목 원격 목록 | `fifty_thousand_entries_list_without_blocking_the_ui`(3.2절) |
| 12 | 로컬 호환 | 기존 시험 전체 + `large_dir.py`(3.2절) |

수동으로만 확인 가능한 부분: 실제 원격 서버(지연·방화벽·키 형식 다양성), `known_hosts` 변조 시 호스트 키 변경 경고, 장시간 유휴 후 끊김. 7절 (c).

## 3. 최종 점검 결과 (직접 실행)

### 3.1 빌드·정적 검사·테스트

| 항목 | 결과 |
|------|------|
| `cargo fmt --check` | 통과 |
| `cargo clippy --all-targets -- -D warnings` | 경고 0, 통과 |
| `cargo test` 총 개수 | **247개 통과, 실패 0** (단위 29 + 통합 218; 이 중 Phase 1·2a는 97개로 시작해 이월, Phase 2b 신규 약 150개) |
| `cargo test` 연속 5회 | 5회 모두 247 통과/0 실패 (불안정 테스트 없음. `closing_connections_leaves_no_ssh_processes`, `no_ssh_or_sshd_process_started_by_these_tests_survives` 포함) |
| `python3 tests/pty.py` | 통과. 연속 5회 모두 통과 |
| `SEL_TEST_VIM=1 python3 tests/pty.py` | 통과. 연속 5회 모두 통과 |
| `python3 tests/pty_archive.py` | OK |
| `python3 tests/pty_sftp.py` | OK |
| `python3 tests/pty_sftp_write.py` | OK |
| `cargo build --release` | 성공 |

통합 바이너리별 개수: 단위 29, ansi 14, archive 25, background 9, config 10, exec 12, history 8, input 10, layout 6, ops 6, panel 1, readme 1, search 11, sftp 13, sftp_fake 18, sftp_ui 13, sftp_write 10, sftp_write_fake 9, sftp_write_ui 3, vfs 38, wide 1.

관찰 사항: `cargo test` 중 `sftp_write` 시험이 이미 종료된 자식에게 `kill`을 보내며 `kill: (PID): 그런 프로세스가 없음`을 stderr에 찍는 경우가 있다. 시험 종료 정리 중 이미 죽은 프로세스를 정리하려는 무해한 메시지이며 결과에 영향이 없다. 로그에 `skipped`가 나오는 두 줄은 시험 이름(`..._links_are_skipped_...`)이다. 시험이 건너뛰어진 것이 아니다.

### 3.2 성능 (release)

| 항목 | 결과 | 기준 |
|------|------|------|
| `tests/large_dir.py` 시작부터 목록 표시, 3회 | 129.03 / 128.83 / 128.77 ms | 약 129 ms ±20% (변화 약 0%) |
| 로딩 중 입력 | 0.19 / 0.21 / 0.18 ms | 0.17 ms 근처 |
| PageUp 100회 중앙값 / 95백분위 / 최대 | 0.20 / 0.30 / 0.76, 0.23 / 0.47 / 0.81, 0.21 / 0.29 / 0.35 ms | 0.20 ms 근처 |
| `tests/find_perf.py` 5만 파일 첫 결과, 질의 수정 | 128.79 ms, 0.51 ms | — |
| 필터(5만 항목, 초성 3글자, `filter_perf`) | 3.03 / 2.94 / 2.98 ms | 기록 |
| 원격 5만 항목(로컬 sshd, `fifty_thousand_entries_list_without_blocking_the_ui`) | `list()` 306 ms, 앱 경로 첫 목록 320 ms, 로딩 중 입력 63회, UI 스레드 최대 이벤트 처리 0.95 ms | UI 반응 < 50 ms |
| 압축 색인: 5만 항목 tar.gz(항목당 1 KiB 비압축성 데이터, 파일 50 MiB, 한글 경로) | 184.5 ms | 기록 |
| 압축 색인: 400 MiB 0 채운 tar.gz(압축 파일 1.8 MiB) | 36.1 ms (항목 1개 `z.bin` 419430400바이트 확인) | 기록 |

압축 색인 시간은 임시 시험(저장소에 남기지 않음)으로 `archive::open`을 release로 측정했다. 로컬 디스크 캐시에 있는 파일 기준이며, 디스크가 느리거나 압축률이 낮은 파일은 읽기 속도에 비례한다. 원격 수치는 지연이 없는 로컬 sshd 기준이므로 실제 네트워크에서는 왕복 지연에 따라 더 늘어난다(총 시간은 기록만, 설계 Q-S3).

### 3.3 의존성·unsafe·프로세스

- 직접 의존성(`cargo tree --depth 1`): anyhow, chrono, crossterm, flate2, libc, ratatui, serde, tar, thiserror, toml, unicode-normalization, unicode-segmentation, unicode-width, zip. dev: tempfile. Phase 2b에서 늘어난 것은 `zip`, `tar`, `flate2` 3개뿐이다.
- `unsafe`: 3곳(`src/exec/capture.rs` 1, `src/exec/interactive.rs` 2), 모두 `libc` 시그널/프로세스 그룹 호출. Phase 2b에서 늘리지 않았다.
- ssh/sshd 누수: 전체 테스트·pty 스크립트 실행 전후 `pgrep -a ssh`에 시작 전부터 있던 시스템 `sshd` 리스너(PID 1161)와 `ssh-agent`(PID 2526)만 있었고 시험이 만든 `ssh`/`sshd`는 0개였다(이 프로세스들은 건드리지 않았다).

## 4. 설계와 달라진 점 (deviations 요약)

| # | 요약 | 구분 |
|---|------|------|
| 1, 5 | `Action::ALL` 36→39, `tests/input.rs` 한 줄 변경 | 사전 승인 |
| 2, 7, 27 | `Vfs`/`Writer`에 기본 구현이 있는 메서드 추가(`stat_id`, `set_mode`, `home`, `prepare`, `check_readable`, `limits`, `note`, `exit_to`, `is_lost`, `server_label`) 및 스레드 로컬 취소 토큰 | 가산적 |
| 3 | 알 수 없는 mode 표시를 9칸 `---------`로 유지(로컬 화면 불변 우선) | 표시만 다름 |
| 4 | 안내 표시 시간 3초(기존 규칙) | 표시만 다름 |
| 6, 22 | B1의 임시 안내(NOT_CONNECTED)를 단언하던 `tests/vfs.rs` 두 시험, B3의 읽기 전용 거절 단언(`tests/sftp.rs` 5줄, `tests/pty_sftp.py` 한 블록)을 교체 | 설계자 승인 |
| 8 | 읽을 수 없는 항목 표시 플래그를 `mode` 24번 비트(`Entry::UNREADABLE`)로 | 구현자 판단 |
| 9, 10 | zip 내용은 지역 헤더에서 직접 읽기, tar `open_read`는 스캔 스레드+채널 | 구현자 판단 |
| 11 | `Effect::OpenArchive`에 `by_ext`, `AppEvent::OpenProgress` 추가 | 가산적 |
| 12 | 해제 중 파일 오류의 `다시 시도`는 `건너뛰기`로 처리 | 제한 |
| 13 | 디렉터리 항목이 기존 링크를 만나면 질문 없이 오류 | 안전 우선 |
| 14 | `tests/pty.py` 하네스 경쟁 조건(종료 후 stderr 읽기) 수정, 단언 불변 | 설계자 승인 |
| 15, 16, 17, 18 | `Effect::Connect`에 검증된 `ConnectSpec`, 전역 연결 레지스트리, Connect 대화상자 입력 우선 규칙, `queued` 효과·`connecting` 표시 | 구현자 판단 |
| 19 → 27 | 읽기 중 취소 지연은 B4에서 취소 토큰으로 해소 | 해소 |
| 20 | 원격 이름 방어 강화(`.`/`..`/빈 이름/1024바이트 초과 무시, 항목 상한) | 방어 강화 |
| 21, 29 | B3의 쓰기 `Unsupported` 문구 → B4에서 읽기 전용 문구 정리 | 구현자 판단 |
| 23, 24 | 재연결 시 `RemoteVfs`의 `Session`만 교체, `AppEvent::ConnLost`, 연속 시간 초과 3회를 끊김으로 | 구현자 판단 |
| 25 | **같은 연결 안의 이동만 허용**(설계 허용표는 원격↔원격 전부 거절) | 프롬프트 해석, 사용자 확인 요청 |
| 26 | 원격 `create` 권한 처리(임시 파일 `mode|0o200`, 확정 시 SETSTAT, setuid 제거) | 구현자 판단 |
| 28 | `write_all`의 `Interrupted` 무한 재시도를 피하려고 취소를 일반 오류로 반환 | 구현자 판단(결함 수정) |

B5에서 새로 기록한 deviation은 없다(기존 테스트 파일 수정 0건, 기능 코드 변경 0건).

## 5. 제한과 알려진 한계

1. 압축: `.tar.bz2`/`.tar.xz`/`.7z`/`.rar` 미지원(안내만, 의존성 승인 필요). CP949 zip 이름 복원은 **해소됨**(B6, `[archive] name_encoding`); CP949에 없는 문자가 섞인 이름은 원시 바이트 보존, 일본어·중국어 코드페이지는 미지원. 암호화 zip은 목록만. 압축 내용 수정·생성 불가.
2. 원격: 비밀번호·키보드 대화형 인증 없음, 원격 편집 없음, 원격↔원격 복사·다른 연결 간 이동 없음.
3. 오류 대화상자가 열린 동안에는 화면에서 재연결할 수 없다(닫은 뒤 `Connect`).
4. 업로드 중 연결이 끊기거나 서버가 죽으면 서버에 `.이름.sel-part` 잔재가 남을 수 있다.
5. `posix-rename@openssh.com`이 없는 서버에서는 기존 파일 삭제 후 rename이라 그 사이가 원자적이지 않다.
6. `/proc` 의존: 보기용 임시 폴더(`sel-<pid>`)의 죽은 프로세스 판별과 정리가 `/proc`이 있는 환경에서만 동작한다. 없으면 건드리지 않아 잔재가 남을 수 있다. macOS 등 `/proc`이 없는 환경은 실환경 확인이 필요하다.
7. 취소 지연: 원격 읽기/쓰기 대기 취소는 20ms 간격 확인이며 접속·목록 취소는 100ms 안이다. 시험으로 확인했다.
8. 작은 파일이 매우 많은 원격 디렉터리의 재귀 복사는 느릴 수 있다(목표 없이 측정만, Q-S3).
9. macOS와 antigravity에서의 실제 키 도달, 실제 네트워크·서버에서의 동작은 자동 시험 밖이다(7절).

## 6. 발견한 결함과 처리

B5 최종 점검에서 새로 발견한 결함은 없다. 모든 점검이 첫 실행에서 통과했고 5회 반복에서도 불안정 시험은 관찰되지 않았다. 앞선 마일스톤에서 발견·처리한 결함은 progress.md와 review-b1~b4.md에 있다(예: 종류 비교의 유형 비트 불일치, `write_all` 취소 무한 루프, `pty.py` 경쟁 조건).

## 7. 사용자 실환경 확인 절차

### (a) 신규 키 도달 (`sel --keytest --keys <프로파일>`)

진단 종료는 `Ctrl+C` 두 번 또는 `Esc` 두 번이다.

| 프로파일 | 확인할 키 → 기대 액션 |
|---|---|
| classic | `Ctrl+K` → Connect |
| mac | `Ctrl+P` 팔레트에서 `연결` 입력 후 Enter로 Connect 도달 |
| remote | `Ctrl+G` 팔레트에서 `연결` 입력 후 Enter로 Connect 도달 |

이월된 Phase 2a 키도 함께 확인한다: antigravity(remote)에서 `Ctrl+D`(QuickFilter), `F2`(Find), `Ctrl+X`(History), mac에서 `Ctrl+D`, `Ctrl+T`. 표시되지 않는 키는 `[keys]`로 다른 키에 연결하거나 `Esc` 조합·팔레트를 쓴다.

### (b) 압축 파일

1. 한글 이름의 파일을 담은 실제 `.zip`과 `.tar.gz`를 준비한다(`zip -r 테스트.zip 한글폴더`, `tar czf 테스트.tar.gz 한글폴더`). Enter로 들어가 중첩 디렉터리·한글 이름이 정상 표시되고 제목에 `[압축]` 배지가 보이는지, `..`로 나오면 커서가 그 압축 파일에 돌아오는지 확인한다.
2. 압축 안 텍스트 파일에서 `F3`로 뷰어가 열리고 종료 후 `ls $XDG_RUNTIME_DIR /tmp | grep sel-`에 임시 폴더가 남지 않는지 확인한다.
3. 반대 패널을 로컬 디렉터리로 두고 여러 항목과 폴더를 마크해 복사(`F5`)한다. 내용이 원본과 같은지, 충돌 시 대화상자가 뜨는지 확인한다. 압축 안에서 `F8`/`F6`/`F4`와 셸 명령이 이유 안내와 함께 거절되는지 확인한다.
4. 큰 `.tar.gz`(수백 MiB)에서 `압축 색인 중… N개`가 갱신되고 `Esc`로 즉시 취소되는지 확인한다.
5. 가능하면 Windows/한국어 환경에서 만든 CP949 zip으로, 이름이 올바른 한글로 보이고 해제된 파일 이름이 UTF-8 한글인지(B6에서 구현됨) 확인한다.
6. `.tar.bz2`, `.7z` 같은 미지원 형식에서 Enter 시 지원하지 않는 형식 안내가 나오는지 확인한다.

### (c) 실제 SSH 서버

1. 평소 쓰는 서버를 에이전트 또는 키로 접속 가능한 상태로 둔다. 터미널에서 `ssh 호스트`로 한 번 접속해 호스트 키를 등록한 뒤 `sel`에서 `Ctrl+K`(또는 팔레트의 `연결`)로 `user@host` 또는 `~/.ssh/config` 별칭을 입력해 접속한다. 목록과 한글·공백 파일명, 숨김 파일, 심볼릭 링크 표시를 확인한다. 즐겨찾기를 `[[remote.bookmarks]]`에 넣고 대화상자 목록에서 초성으로 고르는지도 본다.
2. 원격 파일을 로컬로 복사(다운로드), 로컬 파일을 원격으로 복사(업로드), 원격 삭제·새 폴더·이름 변경·같은 서버 안 이동을 해 본다. 큰 파일은 `sha256sum`으로 양쪽 일치를 확인하고 업로드 중 취소 후 서버에 `.이름.sel-part`가 남지 않는지 본다.
3. 전송 중 또는 유휴 상태에서 네트워크를 끊거나 VPN을 내려 끊김 표시를 확인하고, 그동안에도 키 입력(이동·탭 전환)이 즉시 반응하는지 본다. 네트워크를 복구한 뒤 오류 대화상자를 닫고 같은 대상으로 `Connect`를 다시 실행해 재연결·새로고침되는지, 오류 대화상자의 `다시 시도`가 재연결 후 성공하는지 확인한다.
4. `~/.ssh/known_hosts`에서 해당 호스트 줄을 지우거나 새 호스트로 접속해 `호스트 키를 확인할 수 없습니다. 터미널에서 'ssh …'으로 …` 안내가 나오는지(그리고 sel이 자동으로 키를 받아들이지 않는지) 확인한다. 에이전트에 키가 없을 때 `인증에 실패했습니다…ssh-add…비밀번호 인증은 지원하지 않습니다` 안내가 나오는지도 확인한다.
5. 원격에서 `F4`, 셸 명령, 찾기가 이유 안내와 함께 거절되고 반대 패널도 원격일 때 복사가 거절되는지 확인한다. 종료 후 `pgrep -a ssh`에 sel이 만든 `ssh`가 남지 않는지 확인한다.

### (d) 로컬 사용 회귀

1. 압축·원격을 쓰지 않고 평소처럼 두 패널 탐색, 복사·이동·삭제·이름 변경, 마크, 정렬, 숨김 전환, 빠른 필터, 찾기, 명령 실행과 `Ctrl+O`, 대화형 프로그램(`vim`) 실행 후 화면 복원을 확인한다.
2. 설정 파일 없이 실행해 Phase 2a 이전과 화면·키가 같은지, 5만 항목 디렉터리 목록이 체감상 느려지지 않았는지 확인한다.
3. `--cwd-file`로 종료한 뒤 셸이 활성 패널 경로로 이동하는지(압축/원격 위에서 종료하면 마지막 로컬 위치) 확인한다.
