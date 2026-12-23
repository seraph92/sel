# 구현 진행 보고

## M0

CLI와 터미널 골격 구현. 가상 터미널에서 q 무시, Ctrl+Q 종료, 화면 및 터미널 속성 복원 확인. -V와 -h 확인. 단위 테스트 0개. 후속 단계용 의존성에 Cargo 미사용 경고 있음.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 통과.

## M1

문자소 단위 폭 계산과 NFC 및 자르기 구현. §2.4 전체 사례 통과. 전역 모호폭 테스트는 별도 프로세스로 분리. 테스트 2개.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 통과.

## M2

워커 기반 목록과 단일 패널 구현. 실제 5만 파일 디렉터리에서 로딩 표시와 Ctrl+Q 응답 확인. 폭 30~100셀 스냅샷과 이전 세대 결과 폐기 검증. 테스트 3개.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 통과.

## M3

듀얼 페인 탐색, 상위 이동 시 원본 이름으로 커서 복원, 키 프로파일 3종과 자동 감지, Esc 조합, 한글 검색 팔레트, 도움말, 힌트 바, 키 진단 구현.

- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test(9개), cargo build 통과. 최종 빌드 경고 없음.
- 02-keybindings §9와 홀수 폭을 포함한 듀얼 페인 경계, 진입 실패 시 기존 목록 유지 검증.
- Linux 가상 터미널에서 세 프로파일의 Esc → 5 복사 매핑, 진단 종료와 화면 복원 확인. 3초 무입력 힌트와 --keys 우선 적용도 확인.
- macOS와 Antigravity 실제 키 전달은 사용자 확인 대기. 각각 `cargo run -- --keytest --keys mac`, `cargo run -- --keytest --keys remote` 실행. 자동 감지는 `cargo run -- --keytest`. Ctrl+C 두 번 또는 Esc 두 번으로 종료.
- 질문은 questions.md의 F2 항목 참조. M4 이후 액션은 매핑만 제공하며 실행 시 미지원으로 안내. M4 착수 전 중단.

## M3 검토

커서 질의 제거와 Dialog 열거형 복원. 잠금 버전 ratatui-core 0.1.2에서 전체 화면 생성은 원점으로 시작하고 Terminal::clear가 커서를 질의한다. crossterm의 Clear(All)로 교체해 자동 리사이즈를 유지했다. 입력 poll과 대기 없는 채널 처리를 적용했다. 무응답 PTY에서 일반 및 진단 모드 시작, 입력, 종료 코드 0과 속성 복원을 확인했다. Rust 테스트 9개. 사용자 실환경 검증에 따라 키 프로파일 유지.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 및 python3 tests/pty.py 통과.

## M4

마크와 정렬 및 숨김 전환 구현. 시간 정렬은 최신 우선이며 항목별 읽기 실패는 건너뛴다. 빈 패널 Enter는 무시한다. 숨겨진 마크도 전체 합계와 작업 대상에 포함하고 숨김 선택 개수를 표시한다. 전체 선택과 반전은 표시 목록 기준이며 전체 해제는 숨겨진 마크도 지운다. 새로고침 시 사라진 이름을 제거한다. Rust 테스트 10개.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 및 python3 tests/pty.py 통과.

## M5

작업 워커, 사전 검사, 복사·이동·삭제·이름 변경·폴더 생성과 대화상자 구현. MkDir는 04 §3.4에 따라 하위 경로도 허용하며 경로 이탈은 거부한다. Rust 테스트 15개. 실제 임시 폴더로 마크 3개 복사, 한글·공백·따옴표·달러 기호 이름, 링크 비추적, 충돌 응답, 취소 중 임시 파일 제거 및 EXDEV 모의 성공·실패 시 원본 보존을 확인했다. 기존 임시 파일은 덮어쓰지 않는다.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 및 python3 tests/pty.py 통과.

### M5 추가 검증

M6 통합 중 충돌 확인 이후 대상이 바뀌는 상황을 추가 검사했다. 복사 완료 및 이동 직전 대상의 존재, 장치·아이노드, 수정 시각과 크기를 재확인한다. 확인 중 다른 파일로 바뀌면 덮어쓰지 않고 오류 처리를 거친다. 통합 작업 트리에서 Rust 테스트 24개와 PTY 검사 통과.

## M6

- cd와 이전 경로 복귀, 명령 캡처, 출력 스크롤과 Ctrl+O, 명령 취소 및 실행 중 종료 확인 구현. 표준 라이브러리의 process_group(0)과 io::pipe를 사용해 자식 그룹을 분리하고 두 출력의 기록 순서를 유지한다.
- 출력 채널은 16개 청크로 제한했다. 로그는 10,000줄과 8 MiB 한도를 함께 적용한다. UTF-8 경계, ANSI CSI·OSC 제거, 탭, CR 덮어쓰기를 검증했다.
- 대화형 실행은 입력을 정지하고 화면을 양보한다. Drop 가드로 시그널 처리기 및 터미널을 복원하고 새 전체 화면 버퍼로 다시 그린다. Terminal::clear는 사용하지 않는다.
- cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 통과. Rust 24개 통과, 실패 0개. SIGINT·SIGTERM 무시 명령의 4초 후 SIGKILL과 취소 종료를 확인했다.
- Linux에서 SEL_TEST_VIM=1 python3 tests/pty.py 통과. 시작·키 진단·Vim 복귀·특수문자 파일 보기와 편집 및 실행·셸 시작 실패 복귀를 확인했다. Vim 자체 커서 질의는 테스트 실행 옵션으로만 끄고 sel의 질의가 없는지 검사했다.

### 미구현/제한

- M6 범위의 알려진 미구현 항목 없음. 실제 macOS와 Antigravity에서 이번 변경은 미검증이다. EXDEV는 Renamer로 모의했다.
- 숨김 마크도 작업에 포함된다. 삭제는 영구 삭제다. 대상 변경을 재검사하지만 최종 검사와 rename 사이 외부 변경까지 원자적으로 차단하지는 않는다.
- 대화형 출력은 실행 요약만 기록한다. 편집기와 뷰어 설정은 공백으로 분리한다. 개행이 없는 매우 긴 비ASCII 출력은 줄바꿈 계산 때문에 화면 갱신이 느릴 수 있다.
- M7 미착수. 사용자 확인 대기.

### 직접 확인

cargo run -- --keys classic 왼쪽경로 오른쪽경로 로 실행한다. echo 한글 실행 후 Ctrl+O로 패널과 출력을 오가고 sleep 10은 Ctrl+C로 중단한다. vim을 열고 :q로 복귀한다. 임시 디렉터리의 한글 파일을 F5로 복사하고 Tab으로 이동해 복사본을 F8로 삭제한다. 종료는 Esc 다음 0이다.

## M6 검토

G1 대화형 실행 판정과 G2 내장 cd 범위 수정. ! 실행은 종료 후 Enter 대기, REPL은 인자가 있으면 캡처한다. 한 인자 경로만 내장 처리하며 복합 명령은 셸에 맡긴다. Rust 테스트 26개 통과.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 및 python3 tests/pty.py 통과.

## M7

화면 마감과 대용량 입력 응답 검증. Rust 테스트 32개. 정보 줄과 3초 상태, 한글·이모지 커서 편집과 수평 스크롤, 160회 의사난수 리사이즈와 최소 크기 복구, 프로파일별 도움말, OS 오류 한국어화를 검증했다. NO_COLOR와 TERM=dumb에서 PTY 출력의 색상 제어 코드가 없는지 확인했다.

Linux 로컬 120×30 PTY, release 빌드에서 python3 tests/large_dir.py로 빈 파일 50,000개를 만들었다. 생성 시간을 제외하고 프로세스 시작부터 첫 파일 출력까지 135.04ms, 로딩 중 Z 입력부터 표시까지 0.16ms였다. 마지막 항목에서 PageUp 100회 입력부터 갱신 프레임의 커서 표시까지 중앙값 0.22ms, 95백분위 0.29ms, 최대 0.67ms였다. SSH 지연은 포함하지 않았다.

미구현/제한 — 개행 전 자동 추적은 마지막 두 행과 새 청크를 재계산한다. streaming_tail에서 전체 줄바꿈과 비교했다. 크기 변경, 로그 상한 초과로 앞부분 제거, 수동 스크롤과 긴 줄 완성 시 전체 재계산 비용은 남는다.

cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build 및 python3 tests/pty.py 통과.

## M8

README에 설치, 실행, 옵션, 프로파일별 단축키, 명령 실행 규칙과 제한을 반영했다. 키 표를 실제 Keymap과 대조하는 테스트를 추가했다. summary.md에 FR 12개와 NFR 5개의 상태 및 설계 수용 기준 23개를 기록했다.

최종 점검에서 cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test(33개 통과), cargo build, python3 tests/pty.py, SEL_TEST_VIM=1 python3 tests/pty.py, cargo build --release 모두 통과했다.

### 미구현/제한

Phase 2의 FR-09~12는 미구현이다. 최신 macOS·Antigravity 실환경 및 실제 교차 장치 이동은 미검증이다. 백그라운드 출력 연결, ANSI 제거, 긴 출력 재계산, 영구 삭제와 최종 rename 직전 변경 가능성은 summary.md와 README에 기재했다. M8에서 중단하고 사용자 확인을 기다린다.

## M8 이후 Backspace 연속 입력 수정

마지막 글자를 지운 뒤 반복 입력이 상위 이동으로 바뀌지 않게 했다. 키 해제 신호가 없는 경우 연속 입력마다 600ms 대기 시간을 갱신한다. 세 프로파일 및 명시적 Repeat·Release를 검사했다. 릴리스 PTY에서 한글 두 글자 입력 후 50ms 간격으로 Backspace를 16회 보내고 pwd로 경로 유지를 확인했다. fmt, clippy, Rust 테스트 35개, tests/pty.py, 릴리스 빌드 통과.

## M8 이후 MC 방식의 상위 이동

사용자 승인으로 이전 600ms 예외를 제거했다. Backspace는 문자 삭제 전용이며 상위 이동은 Ctrl+PgUp 또는 ..에서 Enter로 실행한다. 세 프로파일을 검사했다. fmt, clippy, Rust 테스트 36개, 릴리스 빌드 통과. 기존 PTY 검사 중 외부 도구 복귀 시 raw 모드 검사가 한 차례 실패했으며 재실행은 통과했다. 별도 릴리스 PTY에서 삭제 후 800ms 뒤 Backspace를 눌러 경로 유지, Ctrl+PgUp으로 상위 이동을 pwd로 확인했다.

## M8 이후 내장 뷰어

F3의 기본 동작을 읽기 전용 내장 뷰어로 바꿨다. 줄 번호, 줄 바꿈, 가로 이동, 검색과 강조, 위치 이동, 인코딩 전환, 16진수 보기, 줄 단위 구문 강조를 지원한다. 64 KiB를 넘는 줄은 문자 경계에서 나눈다. 외부 페이저는 `[viewer]`의 `internal = false`로 선택한다.

`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`(441개 통과), `cargo build --release --locked` 통과. PTY에서 로컬·SFTP·ZIP·tar.gz의 내장 뷰어와 외부 페이저, Vim 연동을 확인했다. 화면 전환 시 커서 위치 질의를 제거했고 이전 InsertName 추가로 달라진 동작 수를 테스트에 반영했다.

## FR-12 테마 선택 화면

기존 3종에 프리셋 10종을 추가했다. 팔레트에서 `theme` 또는 `테마`를 검색하거나 설정에서 `T`를 눌러 선택한다. 키보드와 마우스로 내장 및 사용자 테마를 미리 보고 Enter로 저장한다. Esc로 취소하거나 저장에 실패하면 기존 테마를 유지한다.

16색·256색·트루컬러의 역할별 전경과 배경 구분, 무색 모드, 실제 터미널에서 영문·한글 선택 화면과 재시작 후 복원을 확인했다. 기존 패턴 선택 대화상자에 맞춰 관련 테스트에 Enter 입력을 추가했다. 포맷, Clippy, 전체 테스트 449개, 릴리스 빌드와 프리셋 13종의 설정 검사를 통과했다.

## Windows x64 네이티브 지원

Windows 빌드에서 로컬 파일 작업, 드라이브 전환, 명령 실행, 내장 뷰어, 테마와 ZIP 탐색을 사용할 수 있게 했다. GitHub Actions에 Windows MSVC 검사와 릴리스 ZIP·SHA-256 생성을 추가했다. Windows의 셸과 SFTP 인증 차이는 `docs/windows.md`에 기록했다.

Linux에서 포맷 검사, 전체 Clippy, 테스트 449개를 통과했다. Windows GNU x64 실행 파일을 크로스 빌드하고 Wine에서 라이브러리·Windows·뷰어·테마·업데이트 테스트 48개를 통과했다. 배포용 실행 파일로 터미널에서 패널과 F3 본문 표시, 정상 종료를 확인했다. Windows MSVC 대상의 컴파일 검사와 Clippy를 통과했다. 실제 Windows 호스트 실행과 GitHub 배포 및 자체 업데이트는 아직 검증하지 않았다.
