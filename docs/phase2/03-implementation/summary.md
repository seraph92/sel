# Phase 2a 최종 검증과 인수 보고

- 작성: Claude 코딩 subagent (Codex 사용량 소진으로 0단계와 A6~A9를 대행 구현)
- 기준 문서: `docs/phase2/02-design/01~04`, MVP 계약(`docs/02-design/`)
- 상태: **A9 완료, 사용자 확인 대기**

## 1. 최종 점검 결과

| 항목 | 결과 |
|---|---|
| `cargo fmt --check` | 통과 |
| `cargo clippy --all-targets -- -D warnings` | 통과(경고 0) |
| `cargo test` | **92개 통과**, 실패 0, 무시 0 (아래 주 참고) |
| `python3 tests/pty.py` | 통과 |
| `SEL_TEST_VIM=1 python3 tests/pty.py` | 통과 |
| `cargo build --release --locked` | 통과 |
| 새 의존성 / 새 `unsafe` | 없음(`Cargo.toml` 무변경) / 없음(3곳 그대로: `exec/interactive.rs` 2, `exec/capture.rs` 1) |

주: 92는 `cargo test -- --list`의 테스트 수다. `tests/config.rs`의 한 테스트가 자기 자신을 자식 프로세스로 다시 실행하므로 `cargo test` 출력의 합계는 중복 집계되어 더 크게 보인다. 구성은 lib 단위 5, ansi 14, background 9, config 8, exec 12, history 8, input 10, layout 6, ops 6, panel 1, readme 1, search 11, wide 1이다. 이 세션 시작(A5 검토 시점) 57개에서 35개가 늘었다(0단계 1, A6 8, A7 15, A8 11).

### 측정 수치 (release, Linux 로컬 120×30 PTY, 최종 빌드)

| 항목 | 목표 | 측정 |
|---|---|---|
| 5만 항목 첫 목록(`tests/large_dir.py` 3회) | MVP 135.04 ms ±20% | 128.51 / 128.76 / 130.30 ms |
| 로딩 중 입력 | — | 0.18 / 0.18 / 0.36 ms |
| PageUp 100회 중앙값 / 95백분위 / 최대 | 중앙값 MVP 0.22 ms ±20% | 0.18~0.20 / 0.31~0.47 / 0.65~0.74 ms |
| 5만 파일 재귀 검색 첫 결과(`tests/find_perf.py` 2회) | < 300 ms | 128.09, 128.01 ms |
| 검색 중 질의 수정 반응 | < 50 ms | 0.47, 0.46 ms |
| 5만 항목 필터 재계산 `ㅂ` / `ㄱ` / `ㅅ` | ≤ 16 ms | 3.04 / 3.31 / 2.99 ms |
| 검색 워커 취소(이름 3천 파일 / 내용 1천 파일) | ≤ 100 ms | 14.6~26.8 µs 수준(`cancel_tree`, `cancel_content`) |
| 개행 없는 1 MiB 한글 스트리밍, 32 KiB 청크당 처리+그리기(초반 / 후반 평균) | 입력량에 비례해 늘지 않음 | 0.487 / 0.473 ms |
| 같은 출력 스크롤 1회+그리기 중앙값 | — | 0.131 ms(MVP 33.8 ms) |
| `sleep 2 &` → `종료 코드 0` 전이 | 약 0.3~0.5 s | 317.0 ms |
| 일반 명령(`echo a; echo b`) 종료 | 지연 증가 없음 | 15.5 ms(유예 없음) |

## 2. 요구사항 상태

상태는 구현됨 / 부분 구현 / 미구현이다. '실환경 확인 대기'는 코드와 자동 검증은 끝났고 사용자 터미널에서 직접 확인할 항목이 남았다는 뜻이다.

| ID | 요구사항 | 상태 | 근거 (모듈 / 테스트) |
|---|---|---|---|
| FR-09a | 빠른 필터 | 구현됨 | `src/app/filter.rs`, `src/search/matcher.rs`, `src/ui/panel.rs` / `search::filter_navigation`, `concealed_copy`, `concealed_copy_confirmation_and_empty_query`, `filter_perf`, matcher 단위 `contract`·`original_boundaries` |
| FR-09b | 재귀 이름 검색과 결과 이동 | 구현됨 | `src/search/mod.rs`, `src/app/find.rs`, `src/ui/find.rs` / `search::tree`, `debounce_and_cancel`, `cancel_tree`, `result_focus`, `tests/find_perf.py` |
| FR-09c | 내용 검색 | 구현됨(제한: UTF-8만, 편집기 연동 없음) | `src/search/content.rs` / `search::content_rules`, `content_window`, `cancel_content` |
| FR-12a | 설정 파일 로드, 오류에 안전 | 구현됨 | `src/config.rs` / `config::paths_and_defaults`, `partial_schema`, `reload_and_diagnostics` |
| FR-12b | 키 덮어쓰기, 해제, 고정 키 | 구현됨 | `src/input/keymap.rs`(`with_user`) / `config::key_protection`, `hint_snapshots`, `input::profiles` |
| FR-12c | 테마 | 구현됨(실환경 색 확인 대기) | `src/ui/theme.rs`, `src/ui/theme/color.rs` / `config::theme_render_reload_and_priority`, `theme_invalid_items_and_contrast`, `ui::theme::color::tests::conversion_table`, pty 무색 검사 |
| FR-12d | `--check-config`, `--init-config`, `ReloadConfig` | 구현됨 | `src/main.rs`, `src/config.rs` / `config::cli_validation_and_init`, `reload_and_diagnostics` |
| FR-13 | 명령 히스토리 | 구현됨 | `src/history.rs`, `src/app/history.rs`, `src/ui/history.rs` / `tests/history.rs` 8개, pty 히스토리 검사 |
| FR-14 | ANSI 색 출력 | 구현됨(SGR 일부만, 아래 제한 참고) | `src/exec/output_log.rs`, `src/ui/output_view.rs` / `tests/ansi.rs` 14개, MVP 출력 테스트, pty 무색 검사 |
| FR-15 | 종료 시 cwd 전달 | 구현됨 | `src/cwd_file.rs`, `src/main.rs` / `background::cwd_file_writes_raw_bytes_atomically`, pty `--cwd-file` 검사 |
| FR-16 | 백그라운드 명령 | 구현됨(프로세스 종료 기능은 범위 밖) | `src/exec/capture.rs`, `src/app/commands.rs`, `src/ui/cmdline.rs` / `tests/background.rs`, `exec::cancel_ends_commands_holding_the_pipe`, pty 백그라운드 검사 |
| FR-17 | 대화형 명령 목록 설정화 | 구현됨 | `src/exec/mod.rs`(`Classifier`) / `background::classifier_uses_config`, `reload_changes_classification_immediately`, `exec::execution_modes` |
| NFR-06 | 무설정 호환 | 구현됨 | MVP 테스트 전체 통과(기대값 변경은 승인된 deviations #1~#3뿐), `config::paths_and_defaults`(설정 없음 화면 동일) |
| NFR-07 | 설정 오류는 치명적이지 않음 | 구현됨 | `config::partial_schema`, `reload_and_diagnostics`, `theme_invalid_items_and_contrast` |
| NFR-08 | 필터 지연 ≤ 16 ms | 구현됨 | `search::filter_perf`: 3.0~3.3 ms |
| NFR-09 | 검색 응답성 | 구현됨 | `tests/find_perf.py`: 첫 결과 128 ms, 질의 수정 0.47 ms, 취소 µs 수준 |
| NFR-10 | 프라이버시(0600, 끄기, 공백 시작 제외) | 구현됨 | `history::append_permissions_and_rules`, `persist_false_never_touches_files`, pty 히스토리 검사 |
| NFR-11 | 새 기능에 한글 폭·환경 호환 적용 | 구현됨(키 도달은 실환경 확인 대기) | `text` 모듈 단일 경로, `search::content_window`(폭 합 일치), `ansi::wrap_styled_keeps_korean_whole`, `incremental_layout_matches_full_layout`, `wide::wide` |

## 3. 수용 기준 체크리스트

### P2-01 §7 설정·키·테마

- [x] 1. 설정 없음/빈 파일 → MVP와 동일(`config::paths_and_defaults` 화면 비교, `config::hint_snapshots`, `input::profiles`, 기존 MVP 테스트 무수정 통과). 승인된 예외(`Find` 슬롯, 액션 36개)는 deviations #1~#2.
- [x] 2. `[keys]` 덮어쓰기와 `none`, 알 수 없는 액션의 경고·무시·이름 제안(`config::key_protection`의 `cpy`→`copy`, `reload_and_diagnostics`의 `f5='none'`)
- [x] 3. 고정 키·금지 chord 재정의 무시와 경고, `Esc 9`/`Esc 0` 동작(`config::key_protection`)
- [x] 4. 키 변경이 힌트 바와 도움말·팔레트에 반영(`config::reload_and_diagnostics`)
- [x] 5. 신규 4개 액션이 3개 프로파일에서 팔레트로 선택 가능하고 키 충돌 없음(`input::profiles`, `readme::documented_keys_match_profiles`)
- [x] 6. 사용자 테마: 역할 덮어쓰기, base 상속, 잘못된 색 경고, fg==bg 가드(`config::theme_render_reload_and_priority`, `theme_invalid_items_and_contrast`)
- [x] 7. 색 변환 256색·16색 강등(`ui::theme::color::tests::conversion_table`)
- [x] 8. `NO_COLOR`/`TERM=dumb`이면 색 코드 없음(`tests/pty.py`의 사용자 테마 검사와 컬러 `printf` 출력 검사)
- [x] 9. TOML 문법 오류 → 기본값으로 시작, 오류에 줄 번호(`config::reload_and_diagnostics`의 `2줄`, 새 상태 시작 검증)
- [x] 10. `ReloadConfig`로 키·테마 즉시 변경, 잘못된 파일이면 기존 설정 유지(`config::reload_and_diagnostics`, `theme_render_reload_and_priority`)
- [x] 11. `--check-config` 종료 코드(오류 1 / 경고 0), `--init-config` 비덮어쓰기(`config::cli_validation_and_init`)

### P2-02 §6 검색·필터

- [x] 1. 매처 §1.3 표 전부 단위 테스트(`search::matcher::tests::contract`, `original_boundaries`)
- [x] 2. 빠른 필터의 한글·초성·글롭·부정, `..` 유지, Esc/Enter/Backspace 흐름, 이동 시 해제(`search::filter_navigation`, `concealed_copy_confirmation_and_empty_query`의 Backspace 종료)
- [x] 3. 필터 + 마크: 가려진 항목이 복사·이동·삭제 확인에 포함되고 문구 표시(`search::concealed_copy`, `concealed_copy_confirmation_and_empty_query`, 0단계에서 복사 2단계 확인에도 추가)
- [x] 4. 5만 항목 필터 ≤ 16 ms: 3.0~3.3 ms(`search::filter_perf`)
- [x] 5. 재귀 검색 트리(한글·공백, 숨김, `.git`/`node_modules`, 링크 루프)(`search::tree`)
- [x] 6. 취소 후 100 ms 내 종료, 이전 id 이벤트 무시(`search::cancel_tree`, `cancel_content`, `debounce_and_cancel`)
- [x] 7. `max_results`와 `truncated`(`search::tree`)
- [x] 8. 내용 검색: 바이너리·큰 파일 건너뜀, 한글 UTF-8, 깨진 바이트 무패닉, 파일당 20줄(`search::content_rules`)
- [x] 9. 결과로 이동과 사라진 파일 처리(`search::result_focus`)
- [x] 10. 검색 중 키 반응 < 50 ms, 첫 결과 < 300 ms(`tests/find_perf.py`: 0.47 ms, 128 ms)
- [x] 11. 결과·스니펫·필터 입력줄의 폭이 대화상자 폭과 일치(`search::content_window`, `search::screen`의 폭 단언)

### P2-03 §1.3 히스토리

- [x] 1. append, 파일 0600, 디렉터리 0700(`history::append_permissions_and_rules`, `tests/pty.py`)
- [x] 2. 공백 시작·직전 중복 미기록, `persist=false`에서 파일 생성 없음(`history::append_permissions_and_rules`, `persist_false_never_touches_files`)
- [x] 3. 압축 후 최근 `max_entries`개 유지, 임시 파일 정리(`history::compaction_keeps_latest_entries`: `max_entries=5`로 축소해 검증. 1000 기본값 자체는 같은 코드 경로이며 수동 확인하려면 §5 절차 참고)
- [x] 4. 한글 명령 저장·복원·초성 검색(`history::append_permissions_and_rules`, `dialog_fills_cmdline_without_running`)
- [x] 5. 팝업 선택이 명령줄만 채우고 실행하지 않음(`history::dialog_fills_cmdline_without_running`), Delete 즉시 반영(`dialog_delete_updates_file_immediately`)

### P2-03 §2.5 ANSI 색 출력

- [x] 1. `printf '\033[31m빨강\033[0m 보통\n'`의 셀 스타일(`ansi::sgr_cells_in_output_view`, `real_command_colors_reach_cells`)
- [x] 2. 256색·트루컬러 파싱과 강등(`ansi::extended_colors_and_depth`)
- [x] 3. 청크·UTF-8 경계 분할(`ansi::chunk_boundaries_do_not_change_result`: 1~7바이트 청크)
- [x] 4. 줄 끝 스타일 이어짐과 리셋(`ansi::style_carries_over_lines_and_resets`)
- [x] 5. 미지원 CSI 숨김(`ansi::unsupported_sequences_are_hidden`), 미지원 SGR 값 무시(`attributes_and_unsupported_values`)
- [x] 6. 스타일 경계에 걸린 한글(`ansi::wrap_styled_keeps_korean_whole`)
- [x] 7. MVP 출력 테스트 의미 불변: `ansi_and_utf8`, `limits`, `streaming_tail`, `capture_and_toggle`, `output_scroll_and_follow`를 **한 줄도 수정하지 않고** 통과(`visual_lines`·`window`는 문자열 호환 API로 유지)
- [x] 8. 무색 모드에서 색 SGR 없음(`tests/pty.py`, `ansi::mono_theme_drops_colors_but_keeps_attributes`)
- [x] 9. 1 MiB 한글 스트리밍 성능(`ansi::streaming_one_mebibyte_without_newline`: 0.487 → 0.473 ms, 입력량에 무관)

### P2-03 §3.3 cwd 전달

- [x] 1. `--cwd-file`로 활성 패널 경로(한글·공백)를 개행 없이 기록(`tests/pty.py`, `background::cwd_file_writes_raw_bytes_atomically`)
- [x] 2. 패널을 바꾸고 종료하면 그 패널 경로, SIGKILL이면 파일 미변경(`tests/pty.py`)
- [x] 3. 쓰기 불가 경로(`/proc/x`)에서도 정상 종료하고 경고만(`tests/pty.py`)
- [x] 4. 옵션이 없으면 파일을 만들지 않음, 옵션이 환경변수보다 우선(`tests/pty.py`)

### P2-03 §4.4 백그라운드

- [x] 1. `sleep N &`가 약 0.3 s에 종료로 전이, `running` 해제, 즉시 다음 명령, `bg:1` 표시 후 소거(`background::background_command_detaches_and_counts`: `sleep 2`로 축소해 317 ms 전이 확인, `tests/pty.py`의 `bg:1` 검사. `sleep 3 &` 수동 절차는 §5)
- [x] 2. `(sleep 1; echo late) &`의 출력이 `[백그라운드]` 접두로 기록(`background::background_output_gets_prefix`)
- [x] 3. 마지막 출력 무손실, 정상 명령 지연 없음(`exec::last_output_is_never_lost_and_exit_is_prompt`, `background::normal_commands_finish_without_grace_or_loss`: 15.5 ms)
- [x] 4. 포그라운드 `sleep 30` + `Ctrl+C`가 MVP와 동일하게 종료(`exec::cancel_group`, `cancel_ends_commands_holding_the_pipe`, `force_stop_and_quit_confirmation`)
- [x] 5. 백그라운드가 남은 채 종료하면 확인 대화상자, 프로세스는 죽이지 않음(`background::quit_with_background_asks_and_does_not_kill`, `tests/pty.py`)
- [x] 6. 대량 출력에서 이벤트 큐 폭주 없음(`background::heavy_background_output_stays_bounded`: 6 MB, 채널 용량 16, 로그 8 MiB 이하)

### P2-03 §5 대화형 목록

- [x] 추가한 명령이 대화형, 제거한 명령이 캡처, `!` 접두·REPL 인자 규칙 유지, 제거 우선, ReloadConfig 즉시 반영(`background::classifier_uses_config`, `reload_changes_classification_immediately`, `exec::execution_modes`)

## 4. 미구현·제한·이탈 기록

### 부분 구현 또는 제한

- **ANSI**: SGR만 반영한다. 기울임·깜박임·취소선(3·5·9)과 콜론 하위 매개변수 색은 무시한다. 커서 이동·화면 지우기를 쓰는 전체 화면 프로그램은 캡처로 볼 수 없다. 셸 별칭은 `-c` 비대화형 셸에서 적용되지 않으므로 `force_color`만으로 모든 도구가 색을 내지는 않는다. 백그라운드 줄은 색을 유지하지만 줄이 완성되어야 보인다.
- **백그라운드**: 프로세스를 죽이는 기능은 범위 밖이다. 출력을 리다이렉트해 파이프를 잡지 않는 `cmd > /dev/null &`는 일반 명령처럼 끝나며 `bg:N`에 세지 않는다. 종료하면 출력 파이프가 닫혀 자식이 SIGPIPE 등의 영향을 받을 수 있다.
- **내용 검색**: UTF-8만 지원하고 결과에서 편집기를 열지 못한다. 줄바꿈 없는 거대한 파일은 한 줄 크기만큼 메모리를 쓰며 그 줄 처리 중에는 취소가 다음 확인 시점까지 지연될 수 있다.
- **히스토리**: 다른 세션과 실시간 공유하지 않는다. 팝업에서 일치 부분을 강조하지 않는다. 같은 명령이 여러 번 있으면 Delete는 선택한 위치의 한 줄만 지운다.
- **출력 뷰 성능**: 창 폭을 바꾼 직후 스크롤하면 전체 행 수를 한 번 다시 계산한다(1 MiB 한 줄에서 약 7 ms).
- **색 강등**: 16색 변환은 고정 RGB 기준표를 쓰므로 터미널에서 조정한 팔레트와 실제 색이 다를 수 있다.
- **실환경**: macOS와 antigravity 등 IDE 터미널의 신규 키 전달은 미확인이다(특히 antigravity의 `Ctrl+D`, `F2`).
- 미구현으로 남은 요구사항은 없다.

### 설계 이탈·질문 기록

- `deviations.md` #1~#3(Action 36개와 profiles 기대값 변경, 힌트 2번 슬롯, remote History `Ctrl+X`)은 모두 사용자가 승인한 기록이며 이 세션에서 새 이탈은 없다. `questions.md`에 새 질문도 없다.
- 이 세션에서 MVP 출력 테스트를 수정하지 않았으므로 prompt.txt가 허용한 '스타일 보존' 방향의 기대값 갱신은 하지 않았다.
- 설계 의도 안에서의 구현 선택(기록용): `AppEvent::CmdExited`에 `background` 필드, `BgOutput`·`BgEnded` 추가, `Theme.color` 필드, `capture::spawn_with`(기존 `spawn` 유지), `Effect::RunCapture` 필드 불변, `text::wrap_tail`·`TailCache` 삭제, `ESC (B` 같은 중간 바이트 ESC 시퀀스 소비 보정, B1은 소스에 이미 올바른 문자열이 있어 코드 변경 없음(progress.md 0단계 참고).

## 5. 사용자 실환경 확인 절차

### 5.1 신규 키 도달 (`sel --keytest --keys <프로파일>`)

진단 화면에서 아래 키를 눌러 액션 이름이 표시되는지 확인합니다. 종료는 `Ctrl+C` 두 번 또는 `Esc` 두 번입니다. 표시되지 않는 키는 `[keys]`로 다른 키에 연결하세요.

| 프로파일 | 키 → 기대 액션 |
|---|---|
| classic | `Ctrl+S` → QuickFilter, `Ctrl+F` → Find, `F2` → Find, `Alt+H` → History |
| mac | `Ctrl+D` → QuickFilter, `Ctrl+F` → Find, `Ctrl+T` → History |
| remote | `Ctrl+D` → QuickFilter, `F2` → Find, `Ctrl+X` → History |

### 5.2 설정과 테마 변경

1. `sel --init-config`로 예제를 만들고 `sel --check-config`가 통과하는지 확인합니다.
2. `[theme.mine]`에 `panel.bg = "#0b2a5b"`와 `cursor_active = { fg = "black", bg = "bright_cyan", bold = true }`를 풀고 `general.theme = "mine"`으로 둔 뒤 실행해 색이 바뀌는지 봅니다. 값을 바꾸고 팔레트(`Ctrl+P` 또는 `Esc 9`)에서 `ReloadConfig`를 실행하면 즉시 반영되어야 합니다.
3. 일부러 `[keys]`에 `f5 = "cpy"`처럼 틀린 줄을 넣고 다시 읽기를 실행해 오류 대화상자의 한글이 깨지지 않고 `copy` 제안이 보이는지 확인합니다. 문법을 깨뜨리면 기존 설정이 유지되고 줄 번호가 보여야 합니다. (A2 검토 R3)
4. `NO_COLOR=1 sel`과 `TERM=dumb sel`에서 색이 나오지 않는지, `sel --theme light`가 밝은 배경에서 읽기 좋은지 확인합니다.

### 5.3 검색과 필터 흐름

1. 한글 파일이 섞인 디렉터리에서 빠른 필터 키를 누르고 `ㅂㄱㅅ`(초성), `*.md`(글롭), `txt !메모`(부정)를 차례로 입력해 목록이 좁혀지는지 봅니다. Backspace로 질의를 모두 지우면 필터가 사라지는지 확인합니다.
2. 파일 몇 개를 선택한 뒤 필터로 일부를 가리고 정보 줄의 `선택 N개 중 M개 가려짐`을 확인합니다. `F5`로 복사를 시작해 대상 입력과 두 번째 확인 모두에 `가려진 항목 포함`이 보이는지, `F8` 삭제 확인에서 기본이 ‘아니오’인지 확인합니다.
3. 프로젝트 디렉터리에서 찾기 키로 이름을 검색하고 `Enter`로 이동합니다. `Tab`으로 내용 검색으로 바꿔 한글 문자열을 검색하고 결과 이동, `Ctrl+B`(숨김 포함), `Ctrl+E`(제외 폴더)를 확인합니다. 질의를 계속 바꾸거나 `Esc`로 닫을 때 검색이 즉시 멈추는지 봅니다.
4. 명령 히스토리: 몇 개 명령(`echo 한글` 포함)을 실행하고 History 키를 눌러 초성(`ㅎㄱ`)으로 찾습니다. `Enter`는 명령줄에 채우기만 하고 실행하지 않아야 하고 `Delete`는 항목을 지웁니다. `ls -l ~/.local/state/sel/history`가 `-rw-------`, `ls -ld ~/.local/state/sel`이 `drwx------`인지, 공백으로 시작한 명령이 파일에 없는지 확인합니다. 1000개 초과 압축은 `[history] max_entries = 5`를 설정하고 명령을 12개 실행한 뒤 종료하면 파일이 최근 5줄로 줄어드는지로 확인할 수 있습니다.

### 5.4 ANSI 색 출력 (`ls --color`가 아닌 printf)

`ls --color`는 셸 별칭이 적용되지 않아 색이 안 나올 수 있으므로 다음으로 확인합니다.

```sh
printf '\033[31m빨강\033[0m 보통 \033[1;4;32m굵은 밑줄 초록\033[0m\n'
printf '\033[38;5;208m256색\033[0m \033[38;2;255;136;0m트루컬러\033[0m\n'
printf '\033[2J\033[10;5H지워지지 않고 그냥 글자만 보임\n'
```

빨강·초록·주황이 보이고 `ESC[2J` 같은 시퀀스는 화면을 지우거나 글자로 나타나지 않아야 합니다. `NO_COLOR=1`에서는 색 없이 굵게·밑줄만 남습니다. `[commands] force_color = true`일 때 `git -c color.ui=auto diff`처럼 파이프에서는 색을 끄는 도구에도 색이 나오는지 비교해 볼 수 있습니다.

### 5.5 백그라운드 명령

1. `sleep 3 &` 실행 후 약 0.3초 안에 `[종료 코드 0]`과 `[백그라운드 계속]`이 보이고 바로 다음 명령(`echo ok`)이 실행되는지, 정보 줄 오른쪽에 `bg:1`이 보였다가 3초 뒤 사라지는지 확인합니다.
2. `(sleep 1; echo late) &` 실행 후 1초 뒤 `[백그라운드] late`가 기록되는지 확인합니다.
3. `sleep 30 &` 실행 후 종료 키를 누르면 `백그라운드 프로세스 1개가 실행 중입니다…` 확인창(기본 ‘아니오’)이 뜨는지, 승인하면 앱만 종료되고 `pgrep sleep`으로 프로세스가 남아 있는지 확인합니다(정리는 `pkill sleep`).
4. 포그라운드 `sleep 30`은 `Ctrl+C`로 바로 끝나야 합니다.

### 5.6 cwd 래퍼

1. 위 README의 bash/zsh 함수(또는 fish 함수)를 셸 설정에 넣고 새 셸을 엽니다.
2. `sel`을 실행해 다른 디렉터리(한글·공백 이름 포함)로 이동하고 활성 패널을 바꿔 가며 종료(`Esc 0`)했을 때 셸의 현재 디렉터리가 그 패널의 경로로 바뀌는지 확인합니다.
3. 쓸 수 없는 경로로 `sel --cwd-file /proc/x/cwd`를 실행해 종료 뒤 stderr에 `경고: …경로를 기록하지 못했습니다`만 나오고 정상 종료되는지 확인합니다. 옵션 없이 실행하면 어떤 파일도 만들어지지 않아야 합니다.

### 5.7 대화형 명령 목록

`[commands] interactive = ["glow"]`, `interactive_remove = ["watch"]`를 설정하고 `ReloadConfig` 후 `glow README.md`가 터미널을 넘겨받고 `watch -n1 date`가 출력 뷰에 캡처되는지 확인합니다. `!ls`는 항상 대화형이어야 합니다.
