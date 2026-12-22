# Phase 2a 구현 진행 보고

## A0 리팩터링 기반

- 화면의 21개 역할을 Theme에 정의했다. AppState에서 패널·명령줄·대화상자·출력으로 전달하고 독립 키 진단에도 같은 테마 선택을 적용했다. 무색 처리는 mono에서 결정하며 스타일 값 비교를 제거했다.
- PanelState.source에 전체 목록을 보관하고 entries에는 표시 인덱스만 둔다. 표시된 마크 다음에 가려진 마크를 처리하는 순서와 합계를 유지했다. 기존 테스트는 접근 방식만 변경했다. Action과 Dialog, 의존성, unsafe는 변경하지 않았다.
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test(36개 통과, 실패·무시 0개), cargo build, python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py, cargo build --release 통과.
- snapshot과 layout 6개 통과. 세 프로파일의 색상·무색 총 6개 조합으로 기존 릴리스와 변경 후 PTY의 첫 화면과 커서 이동·마크·도움말·출력 전환·종료 출력 바이트를 대조해 차이가 없었다.

### 5만 항목 측정

Linux 로컬 120×30 PTY, release, tests/large_dir.py, 단위 ms. 최종 빌드의 단독 실행은 MVP M7 기록 대비 모든 항목이 ±20% 이내다.

| 지표 | MVP M7 기록 | A0 최종 단독 | 변화 |
|---|---:|---:|---:|
| 첫 목록 | 135.04 | 128.22 | −5.1% |
| 로딩 중 입력 | 0.16 | 0.19 | +18.8% |
| PageUp 100회 중앙값 | 0.22 | 0.19 | −13.6% |
| 95백분위 | 0.29 | 0.31 | +6.9% |
| 최대 | 0.67 | 0.71 | +6.0% |

추가로 변경 직전과 A0의 바이너리를 번갈아 실행했다. 매번 새 디렉터리를 만든 5회씩의 중앙값은 표 순서로 기존 133~136ms 범위의 첫 목록을 포함해 134.71 / 0.21 / 0.20 / 0.31 / 0.80, A0 128.53 / 0.18 / 0.19 / 0.43 / 0.71이었다. 95백분위 편차가 커서 동일한 5만 파일에 스크립트의 measure를 각각 12회 교차 실행했다. 중앙값은 기존 134.20 / 0.19 / 0.20 / 0.41 / 0.755, A0 128.675 / 0.18 / 0.19 / 0.31 / 0.745였다. 반복 측정에서 95백분위는 양 방향으로 변동했고 일관된 지연 증가는 관찰되지 않았다.

### 미구현/제한

A0는 필터를 적용하지 않는다. A1의 기존 테스트 기대값 변경 금지와 액션 추가 요구가 충돌해 A1·A2 구현 전 확인 대기 중이다.

## A1 설정 로더와 키 덮어쓰기

사용자가 승인한 두 예외를 반영했다. profiles는 기존 32개 액션과 새 4개 모두를 검사한다. 3종 힌트 바는 2번 찾기 슬롯만 교체하고 나머지 9개를 기존 화면과 대조했다. README의 실제 키 표도 맞췄다.

- 설정 파일 탐색과 항목별 파싱, 한글 진단, 키 합성, 실행 중 설정 다시 읽기, --config·--init-config·--check-config 구현. CLI나 SEL_CONFIG로 명시한 경로가 없으면 오류를 알린다. 명시하지 않은 경우 XDG 및 홈의 기존 파일을 찾는다.
- 오류가 있는 파일로 시작할 때는 기본값을 쓰고 다시 읽을 때는 기존 값을 보존한다. 경고만 있는 경우 해당 항목만 제외한다. 키 해제와 고정 키 보호, Esc 숫자, 오타 제안, 기존 문자열 힌트, 새 힌트와 실제 셀 표시를 검증했다.
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test 42개(기존 36개 포함), cargo build, python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py, cargo build --release 통과.
- tests/large_dir.py 단독 측정에서 첫 목록 130.29ms, 로딩 중 입력 0.41ms, PageUp 100회 중앙값 0.19ms, 95백분위 0.56ms, 최대 0.84ms.

### 미구현/제한

QuickFilter, Find, History는 키와 안내만 제공한다. commands·search·history 설정은 파싱 및 교체만 하며 각 기능은 이후 단계 범위다. 사용자 테마 적용은 A2에 진행한다.

## A2 테마

- 내장 light와 21개 역할의 사용자 설정, base 상속, 점 표기와 인라인 표 병합, 이름·인덱스·RGB 색과 네 가지 속성을 지원한다. 같은 속성은 인라인 표를 우선한다. 색 변환 후 panel·cursor_active·dialog의 글자색과 배경색이 같으면 해당 역할을 상속 전 값으로 복원하고 경고한다.
- --theme, SEL_THEME, general.theme 순으로 적용한다. NO_COLOR 또는 TERM=dumb이면 mono를 강제한다. TestBackend의 실제 셀과 설정 재적용, 오류 시 기존 테마 유지, RGB 5종의 3단계 변환을 검증했다.
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test 45개(기존 36개 포함, 실패·무시 0개), cargo build, python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py, cargo build --release 통과. 사용자 테마로 무색 검사를 실행했고 NO_COLOR를 제거한 추가 PTY 실행도 통과했다.
- tests/large_dir.py 5만 항목에서 첫 목록 129.12ms, 로딩 중 입력 0.17ms, PageUp 100회 중앙값 0.19ms, 95백분위 0.34ms, 최대 0.75ms.

### 미구현/제한

ANSI 16색 변환은 고정 RGB 기준표를 사용하므로 터미널에서 조정한 실제 팔레트와 다를 수 있다. 실제 사용자 터미널의 색과 키 전달은 확인 대기 중이다. QuickFilter·Find·History는 안내만 제공한다. A2에서 중지하고 A3 이후는 진행하지 않았다.

## 0단계

사용자 승인에 따라 remote History와 profiles의 해당 기대값을 Ctrl+X로 변경했다. 도움말과 팔레트는 같은 키맵의 labels를 사용한다. README 키 표 및 ANSI 색 대응과 설정 샘플을 정정했다. fmt·clippy·Rust 45개·일반 및 Vim PTY 모두 통과했다. release 5만 항목 첫 목록 128.67ms, 입력 0.28ms, PageUp 중앙값 0.20ms, 95백분위 0.34ms, 최대 0.76ms.

## A3 매처와 빠른 필터

NFC·스마트 케이스·초성·글롭·부정·공백 AND와 자소 경계 강조를 구현했다. 패널별 필터는 전체 목록에서 인덱스만 재계산하며 정렬·숨김 전환 시 유지된다. 정보 줄과 복사·이동·삭제 창에서 가려진 선택을 안내한다. 필터 입력 중 Esc로 해제하고 Enter 후에는 필터 키로 편집을 재개한다.

fmt·clippy·Rust 50개·일반 및 Vim PTY 통과. 60·81·120열 한글 필터와 작업 대상 표시를 확인했다. cargo test --release --test search filter_perf -- --nocapture로 한글 파일명 5만 개 전체가 일치하는 상태에서 키 처리와 재계산을 측정했다. ㅂ 3.22ms, ㄱ 추가 2.98ms, ㅅ 추가 3.47ms로 각각 목표 16ms 이내다.

### 미구현/제한

재귀 검색과 내용 검색은 A4·A5에서 구현한다.

## A4 재귀 이름 검색

명시적 스택과 심볼릭 링크 비추적, 숨김·제외 폴더 옵션, 상대 경로 질의, 상한과 오류 요약을 구현했다. 워커가 100건 또는 약 50ms마다 배치를 전송한다. 질의 변경 시 즉시 취소하고 120ms 후 새 검색을 시작한다. 파일·디렉터리의 부모로 이동해 커서를 복원하며 결과가 사라지면 가까운 상위 경로로 이동한다.

fmt·clippy·Rust 54개·일반 및 Vim PTY 통과. release에서 tests/find_perf.py로 500개 폴더 × 100개 파일을 검색했다. 120×30 PTY에서 키 입력부터 첫 결과까지 대기 포함 128.24ms, 첫 결과 직후 한글 입력이 표시될 때까지 0.46ms였다. release cancel_tree는 3천 파일 중 첫 배치 수신 후 취소부터 스레드 종료 확인까지 8.165µs였다.

### 미구현/제한

내용 모드 전환은 A5에서 연결한다. 취소 시간은 로컬 파일시스템 측정이며 운영체제에서 지연되는 파일 접근 자체를 강제로 중단하지 않는다.

## A5 내용 검색 완료, 사용자 확인 대기

Tab으로 이름과 내용을 전환한다. 일반 파일만 대상으로 설정 크기와 첫 8KiB의 NUL을 검사하고 BufReader로 줄마다 읽는다. 깨진 UTF-8은 대체 문자로 처리한다. 같은 줄의 AND 조건, 파일당 20줄 상한, 일치 부분을 포함한 최대 80셀 문맥과 강조를 구현했다. 취소는 매 줄 확인하고 1천 줄마다 진행 상황 전송 시간도 확인한다.

- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test 57개(기존 45개 포함), cargo build, python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py, cargo build --release 통과.
- cargo test --release --test search -- --nocapture 10개 통과. 한글 5만 항목 필터 ㅂ 3.02ms, ㄱ 추가 3.70ms, ㅅ 추가 3.08ms. 첫 배치 후 취소부터 스레드 종료 확인까지 이름 3천 파일 5.29µs, 내용 1천 파일 22µs. 60·79·100·160열의 내용 결과 폭과 100열의 실제 강조 셀을 검증했다.
- release tests/find_perf.py 5만 파일 첫 이름 결과 128.87ms, 검색 중 질의 수정 0.48ms. tests/large_dir.py 첫 목록 130.01ms, 입력 0.23ms, PageUp 중앙값 0.20ms, 95백분위 0.36ms, 최대 0.68ms.
- release remote PTY에서 도움말·팔레트 양쪽의 ctrl+x 표시, F2 → Tab → ㅂㄱㅅ 내용 검색 → 보고서가 있는 파일로 Enter 이동과 종료를 추가로 확인했다.

### 미구현/제한

실제 macOS 및 IDE의 키 전달은 사용자 확인이 필요하다. 줄 단위 처리이므로 줄바꿈 없는 파일은 한 줄 크기만큼 메모리를 사용한다. 지연된 파일시스템 호출이나 긴 단일 줄 처리 중 취소는 다음 확인 시점까지 지연될 수 있다. UTF-8 이외 인코딩 변환과 편집기 줄 이동은 지원하지 않는다. A6 이후는 진행하지 않았고 히스토리는 키와 안내만 제공한다.

## 0단계 A3~A5 검토 반영 (Claude 대행 구현)

Codex 사용량 소진으로 이후 구현은 Claude 코딩 subagent가 prompt.txt에 따라 대행한다.

- [B1] 정보 줄 문자열은 소스(`src/ui/cmdline.rs`)에 이미 `선택 N개 중 M개 가려짐`으로 공백이 있었고 기존 테스트 `concealed_copy`가 60·81·120열에서 이 문자열을 검증한다. 검토 보고의 `개가려짐`은 PTY 화면 재구성 과정에서 생긴 표시 차이로 판단하며 코드 변경은 없다.
- [B2] 복사의 두 번째 확인 대화상자(`…복사하시겠습니까?`)에 가려진 마크가 있으면 `가려진 항목 포함` 줄을 대상 경로 앞에 추가했다(`src/app/jobs.rs`). 이동은 두 번째 확인 단계가 없다(설계 그대로). 테스트 `concealed_copy_confirmation_and_empty_query`가 있음/없음을 검증한다.
- [B3] 필터 입력 중 질의를 모두 지우면 필터가 종료되는 동작을 그대로 확정했고 같은 테스트가 검증한다. README에는 A9에서 반영한다(메모).
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test 58개(기존 57개 포함) 통과.

## A6 명령 히스토리

- `src/history.rs`: `$XDG_STATE_HOME/sel/history`(없으면 `~/.local/state/sel/history`) 한 줄 한 명령 저장. 디렉터리 0700, 파일 0600(생성 시). 실행한 명령은 append하고 공백으로 시작한 명령, 직전과 같은 명령, 빈 줄은 기록하지 않는다. `cd` 내장 처리와 `!` 접두 원문도 기록한다. 종료 시 파일이 `2 × max_entries`줄을 넘으면 파일을 다시 읽어 최근 `max_entries`개를 임시 파일 + rename으로 압축한다. 쓰기·읽기 실패는 상태 줄에 한 번만 경고하고 이후에는 조용하다.
- `history.persist=false`이면 파일을 읽거나 쓰지 않고 메모리에서만 유지한다. `max_entries`와 `persist`는 시작 및 `ReloadConfig`(`Settings::apply`)에서 즉시 반영한다. 저장 경로는 `AppState::new`가 아니라 `main`이 `set_path`로 지정하므로 테스트는 실제 홈을 건드리지 않는다.
- `Dialog::History(Menu)`: 최근 순 목록, 질의로 `search::matcher`(부분 문자열·초성·글롭·부정) 필터링, ↑↓·PageUp/Down 선택, Enter는 명령줄에 채우고 닫기(실행 안 함), Esc 닫기, Delete는 선택 항목을 메모리와 파일에서 즉시 제거(임시 파일 + rename). 명령줄에 글자가 있으면 초기 질의로 쓴다. 렌더링은 `src/ui/history.rs`.
- tests/pty.py는 실제 홈의 히스토리를 쓰지 않도록 `XDG_STATE_HOME`을 임시 디렉터리로 지정하고, 새 검사로 PTY에서 실행한 명령이 0600 파일에 기록되고 공백 시작 명령이 빠지는지 확인한다(기대값 변경 없음, 검사 추가).
- 테스트 8개 추가(`tests/history.rs`): XDG 경로, append·권한 0600/0700·기록 규칙·한글 복원과 초성·글롭 검색, persist=false 무접촉, 압축 경계와 임시 파일 정리, 쓰기 실패 경고 1회, 팝업 선택이 명령줄만 채우고 실행하지 않음, Delete의 파일 즉시 반영, 설정 다시 읽기 반영.
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test 66개(기존 57개 + 0단계 1개 + A6 8개), python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py 통과.

### 미구현/제한

다른 세션이 추가한 항목은 다음 실행에서 보인다(설계상 실시간 공유 없음). 팝업의 일치 부분 강조는 하지 않는다. 같은 명령이 여러 번 있을 때 Delete는 선택한 위치의 한 줄만 지운다. `persist`를 껐다가 다시 켜면 꺼져 있던 동안의 명령은 파일에 기록되지 않는다. 종료 시 압축 경고는 대체 화면에서 출력되어 보이지 않을 수 있다.

## A7 ANSI 색 출력과 출력 뷰 성능

- `OutputLog`를 `StyledLine { text, runs }` / `Run { start, style }` / `AnsiStyle { fg, bg, attrs }`로 바꿨다(`src/exec/output_log.rs`). SGR 0·1·2·4·7·22·24·27·30–37·38;5;n·38;2;r;g;b·39·40–47·48;5;n·48;2;r;g;b·49·90–97·100–107을 반영하고 지원하지 않는 값(3·9 등)과 콜론 하위 매개변수는 그 값만 무시한다. `?`·`>` 접두가 붙은 CSI와 그 외 CSI·OSC·ESC 시퀀스는 상태 기계로 소비해 버린다. CSI 매개변수 버퍼는 128바이트로 제한한다. 시퀀스는 청크와 UTF-8 경계 어디서 끊겨도 상태를 이어 간다. 줄이 바뀌어도 스타일은 이어지고 `finish()`(명령 시작·종료·메모 기록)에서 리셋한다.
- 색 강등은 이미 구현된 `Depth`(`src/ui/theme/color.rs`)를 재사용한다. 공개 메서드 `basic`, `indexed`, `rgb`를 추가했고 `Depth`를 공개했다. SGR 30–37·90–97과 38;5;0–15는 항상 이름 색이다. 무색 모드는 `Theme.color` 필드(mono는 false)로 판정해 렌더링 시 색만 버리고 굵게·흐리게·밑줄·반전은 유지한다. NO_COLOR·dumb는 mono를 강제하므로 같은 경로를 탄다.
- `wrap_styled`와 `StyledLine::slice`: 줄바꿈은 `text::wrap_ranges`(기존 `text::wrap`과 같은 규칙, 단위 테스트로 일치 검증)로 바이트 구간을 구하고 구간마다 스타일을 잘라 낸다. 문자소 중간에서 시작하는 스타일 구간은 다음 문자소 경계로 미룬다. `\r` 덮어쓰기는 runs도 비운다. 메모리 한도는 text 바이트 + runs 수 × 16 근사로 계산하며 `limits`의 의미는 그대로다.
- 렌더링: `src/ui/output_view.rs`가 구간마다 `Style`을 만들어 그린다. 기본은 `theme.output`이다. 구간 텍스트는 그릴 때 NFC로 정규화한다(줄바꿈은 원문 기준이며 한글 조합형·완성형의 셀 폭이 같다).
- 성능: 확정 줄별 시각 행 수 캐시, 미완성 줄의 행 구간 증분 캐시(끝 두 행만 재계산), 방금 확정한 줄의 행 구간 이관 캐시를 둔다. 폭이 바뀔 때만 캐시를 버리고, 행 수 전체 계산은 스크롤 위치가 필요한 시점(추적 해제·스크롤·크기 변경)에 한 번만 한다. 추적 중인 화면은 끝부분만 계산한다. `visual_lines`·`window`는 문자열을 돌려주는 호환 API로 유지해 MVP 테스트를 수정하지 않았다(새 `styled_window`, `visual_len` 추가).
- `commands.force_color`(기본 true): 캡처 실행 시 `CLICOLOR_FORCE=1`, `FORCE_COLOR=1`을 설정하고 `NO_COLOR`가 이미 있으면 설정하지 않으며 false이면 환경을 건드리지 않는다(`capture::color_env`, `capture::spawn_with`). `RunCapture`의 필드를 바꾸지 않으려고 `main`이 `state.config`를 읽어 `spawn_with`에 넘기므로 ReloadConfig가 다음 실행부터 즉시 반영된다. 기존 `capture::spawn`은 환경을 건드리지 않는 형태로 남겨 테스트 호출을 유지했다.
- MVP의 `ESC (B` 같은 중간 바이트 ESC 시퀀스는 `B`가 화면에 남던 문제가 있어(`tput sgr0`가 흔히 출력) 중간 바이트 다음 한 문자까지 소비하도록 보정했다. 텍스트 기대값을 바꾸는 테스트는 없다.
- `text::wrap_tail`·`TailCache`는 새 캐시로 대체되어 삭제했다.
- 테스트: 기존 MVP 출력 테스트(`ansi_and_utf8`, `limits`, `streaming_tail`, `capture_and_toggle`, `output_scroll_and_follow`)는 한 줄도 수정하지 않고 통과한다. `tests/ansi.rs` 14개와 `wrap_ranges_matches_wrap` 1개를 추가했다: 빨강/보통 셀 스타일(TestBackend), 256색·트루컬러와 3단계 강등, 속성과 미지원 값, 청크 1~7바이트 분할, 줄 이어짐과 리셋, 미지원 CSI 숨김, `\r` runs 비움, 한글 구간 보존과 분해형 한글 경계, mono 테마, 메모리 한도, force_color 환경(`printf`로 실제 확인), 실제 `printf` 명령의 셀 색, 무작위 증분/전체 줄바꿈 비교(30회), 1 MiB 스트리밍 성능. tests/pty.py에는 NO_COLOR·dumb에서 색 SGR 없이 굵게만 나오는지 검사를 추가했다.
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test 81개(기존 57개 + 0단계 1개 + A6 8개 + A7 15개), python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py 통과.

### 측정 (release, 같은 장비에서 직전 커밋과 비교)

| 시나리오 | MVP(A6 커밋) | A7 |
|---|---:|---:|
| 개행 없는 1 MiB 한글 스트리밍, 32 KiB 청크당 처리+그리기(초반 8회 평균 / 후반 8회 평균) | 0.74 ms / 0.73 ms | 0.48 ms / 0.46 ms |
| 같은 출력을 보다가 위쪽 키 스크롤 1회+그리기(중앙값 / 최대) | 33.8 ms / 36.4 ms | 0.13 ms / 7.4 ms(최초 행 수 계산) |

- 추적 중 스트리밍은 MVP의 TailCache도 이미 일정했고, MVP의 실제 지연은 스크롤·크기 변경 시 전체를 다시 줄바꿈하는 경로였다. 이 경로가 입력 크기와 무관한 수준(0.13 ms)으로 줄었으므로 'MVP의 긴 비ASCII 출력 갱신 지연' 제한은 해소됐다. 폭 변경 후 첫 행 수 계산은 여전히 전체 바이트에 비례한다(1 MiB 한 줄에서 약 7 ms, 한 번만).
- tests/large_dir.py 5만 항목(3회): 첫 목록 128.48~160.74 ms(MVP 기록 135.04 대비 ±20% 이내, 첫 회는 파일 캐시가 차가운 상태), 로딩 중 입력 0.17~0.27 ms, PageUp 중앙값 0.19~0.22 ms, 95백분위 0.29~0.41 ms, 최대 0.67~0.77 ms.
- tests/find_perf.py: 5만 파일 첫 결과 128.30 ms, 검색 중 질의 수정 0.46 ms. 필터 5만 항목 재계산 ㅂ 4.00 ms, ㄱ 2.94 ms, ㅅ 2.94 ms.

### 미구현/제한

- SGR 3(기울임)·5(깜박임)·9(취소선) 등과 콜론 하위 매개변수 색(`38:2::r:g:b`)은 무시한다. 커서 이동·화면 지우기로 그리는 프로그램(진행률 막대 외의 TUI)은 지원하지 않는다.
- 스타일 구간이 문자소 중간에서 바뀌면 다음 문자소 경계로 미룬다.
- 출력 줄이 하나뿐인 거대한 확정 줄(수 MiB)을 폭 변경 직후 스크롤하면 행 수 계산에 비례하는 시간이 한 번 걸린다.
- 셸 별칭(`ls --color`)은 비대화형 `-c` 셸에서 적용되지 않아 `force_color`만으로 모든 도구가 색을 내지는 않는다.

## A8 백그라운드 명령, cwd 전달, 대화형 목록 설정화

- 보강 테스트(판정 변경 전에 추가하고 변경 전 코드에서 통과 확인): `tests/exec.rs`의 `cancel_ends_commands_holding_the_pipe`(`sleep 30 & sleep 30` 취소), `last_output_is_never_lost_and_exit_is_prompt`(`seq 1 5000` 등 마지막 출력 보존, 일반 명령 250 ms 이내 종료). 기존 `cancel_group`, `force_stop_and_quit_confirmation`은 변경 전후 모두 수정 없이 통과한다.
- 종료 판정(`src/exec/capture.rs`): 셸(직접 자식) 종료를 기준으로 한다. 셸이 끝났을 때 파이프 EOF가 이미 왔으면 유예 없이 즉시 종료한다. EOF가 아직이면 최대 300 ms(`GRACE`) 남은 출력을 계속 읽고, 그래도 파이프가 열려 있으면 `CmdExited { background: true }`를 보내 `running`을 해제한다. 취소 중에는 프로세스 그룹 전체를 끝내야 하므로 백그라운드로 넘기지 않는다. 이후 리더는 `AppEvent::BgOutput`을 보내고 같은 워커 스레드가 리더가 끝나기를 기다려 `AppEvent::BgEnded`를 보낸다(종료 알림이 항상 앞서므로 개수가 어긋나지 않는다). 종료 알림 직전에 읽은 조각이 늦게 도착하면 앱이 백그라운드 id를 보고 백그라운드 출력으로 처리한다. 이벤트 채널은 기존 크기 16 제한을 그대로 사용한다.
- 앱: `AppState.background`로 개수를 세고 정보 줄 오른쪽에 `bg:N [프로파일]`로 표시한다. 백그라운드 출력은 줄마다 `[백그라운드] ` 접두를 붙여 기록하고(색도 유지) 개행 없는 마지막 조각은 끝날 때 기록한다. 전이 시 로그에 `[백그라운드 계속]` 줄을 남기고 상태는 `종료 코드 N`이다. `Ctrl+C`는 포그라운드만 대상이다. 실행 중이 아니고 background > 0일 때 종료 키는 확인 대화상자(기본 아니오)를 거치며 승인하면 프로세스를 죽이지 않고 앱만 종료한다(`Decision::QuitBackground`). 실행 중인 명령도 있으면 기존 확인창에 백그라운드 개수를 한 줄 덧붙인다.
- `--cwd-file <경로>` / `SEL_CWD_FILE`(옵션 우선, 빈 값 무시): 앱이 끝나는 유일한 지점(`Effect::Quit`)에서 활성 패널 cwd의 원시 바이트를 개행 없이 같은 디렉터리의 임시 파일(0600) + rename으로 기록한다(`src/cwd_file.rs`). 쓰기 실패는 종료를 막지 않고 화면 복원 뒤 stderr에 `경고:`로 출력한다. 비정상 종료·패닉·keytest에서는 쓰지 않고 옵션이 없으면 아무 파일도 만들지 않는다. 같은 방식으로 히스토리 압축 경고도 화면 복원 뒤에 출력하도록 바꿨다(A6 제한 해소).
- 대화형 목록: `exec::Classifier::new(&CommandsConfig)`가 내장 28개(항상 대화형 20 + 인자 없는 REPL 8)에 `commands.interactive`를 추가하고 `interactive_remove`를 제거한다(제거 우선, REPL 대상도 제거 가능, basename 비교). `!` 접두와 REPL 인자 규칙은 그대로이고 `exec::classify`는 설정 없는 호환 함수로 유지했다. 판정은 실행 때마다 `state.config`를 읽으므로 ReloadConfig가 즉시 반영된다.
- 테스트 11개 추가: exec 2(위 보강), `tests/background.rs` 9개(전이 시간과 `bg:1` 표시와 소거, 즉시 다음 명령, 백그라운드 접두·색·마지막 조각, 일반 명령 무지연·무손실, 종료 확인과 프로세스 비종료, 6 MB 대량 출력의 채널 제한과 메모리 상한, Classifier 규칙, 설정 변경 즉시 반영, cwd 파일 원시 바이트·임시 파일 정리·실패, 늦게 온 알림 무시). tests/pty.py에는 `--cwd-file`(한글·공백 경로, 패널 전환, 환경변수, 옵션 우선, 옵션 없음, `/proc/x` 실패 경고, SIGKILL 시 기존 파일 유지)와 백그라운드(`sleep 2 &` → `bg:1` → 종료 확인) 검사를 추가했다.
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test 92개(기존 57개 + 0단계 1개 + A6 8개 + A7 15개 + A8 11개), python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py 통과.

### 측정 (release)

- `sleep 2 &`가 `종료 코드 0`으로 전이: 316.8 ms(300 ms 유예 + 폴링 15 ms), 2회 모두 316~317 ms. `bg:1`은 프로세스가 끝나는 약 2초 뒤 사라졌다. 일반 명령(`echo a; echo b`) 종료는 15.5 ms로 유예가 없다.
- tests/large_dir.py 5만 항목 3회: 첫 목록 129.38~129.81 ms, 로딩 중 입력 0.18~0.27 ms, PageUp 중앙값 0.19~0.20 ms, 95백분위 0.29~0.43 ms, 최대 0.72~1.07 ms(MVP 135.04 ms 대비 ±20% 이내). find_perf 첫 결과 128.21 ms, 질의 수정 0.48 ms. 출력 스트리밍(1 MiB 한글) 초반 0.485 ms / 후반 0.469 ms, 스크롤 중앙값 0.131 ms.

### 미구현/제한

- 백그라운드 프로세스를 죽이는 기능은 범위 밖이다(사용자가 `kill`). 종료하면 파이프가 닫혀 쓰기를 시도하는 자식은 SIGPIPE 등의 영향을 받을 수 있다. 출력을 리다이렉트해 파이프를 잡지 않는 `cmd > /dev/null &`는 일반 명령처럼 즉시 끝나고 `bg:N`에 세지 않는다.
- 백그라운드 줄은 완성된 줄(개행)에만 접두를 붙이므로 개행 없이 오래 쓰는 프로세스의 출력은 끝날 때까지 보이지 않는다. 포그라운드 명령이 줄 중간까지 출력한 상태에서 백그라운드 줄이 도착하면 그 미완성 줄 앞에 삽입된다.
- 같은 명령 id의 백그라운드 출력은 `[백그라운드]` 접두만으로 구분하며 어느 명령의 출력인지는 표시하지 않는다.

## A9 최종 검증과 인수, 사용자 확인 대기

- README를 갱신했다: 명령줄 옵션(`--theme`, `--config`, `--check-config`, `--init-config`, `--cwd-file`), 설정 파일(경로와 우선순위, 스키마, ReloadConfig), 키 덮어쓰기와 고정 키, 테마(내장 3종, 사용자 정의, 색 문법과 강등, `white`=7·`bright_white`=15), 빠른 필터(초성·글롭·부정, Backspace로 질의를 모두 지우면 종료), 찾기(이름·내용, 대화상자 전용 키, 제한), 명령 히스토리(저장 위치, 권한, 끄는 법, 공백 시작 제외), ANSI 색 출력(`force_color`와 별칭 한계), 백그라운드 명령, `--cwd-file`과 bash/zsh/fish 래퍼, 대화형 목록 설정. 해소된 MVP 제한(ANSI 제거, 백그라운드 `[실행 중]`, 긴 비ASCII 출력 지연)은 삭제·갱신하고 남은 제한을 적었다. 키 표는 바꾸지 않았고 `documented_keys_match_profiles`가 통과한다.
- `summary.md`에 요구사항별 상태 표, 수용 기준 체크리스트(테스트 이름 또는 수동 절차), 최종 점검 결과와 측정 수치, 사용자 실환경 확인 절차를 기록했다.
- 최종 점검: fmt, clippy, cargo test 92개, pty 일반·Vim, release 빌드 모두 통과. 수치는 summary.md §1.

### 미구현/제한

summary.md §4 참고. 미구현으로 남은 요구사항은 없고 부분 제한(ANSI 일부 SGR, 백그라운드 프로세스 종료 기능 없음, UTF-8 이외 내용 검색 등)과 실환경 키 도달 확인이 남아 있다. A9에서 멈추고 사용자 확인을 기다린다.
