# P2g 설계 — remote-win / remote-mac 키 세트

## 1. 선택 원칙 (신뢰도 높은 순)
1. **명령줄이 비었을 때의 문자 키**(`[keys_when_cmdline_empty]`): `? / = . , ; @ ~` 같은 **구두점 한 글자**. 호스트가 문자 입력을 가로채는 일은 없다(수정자 없음). 단, 명령줄 입력과 겹치지 않도록 이미 있는 `+ - *` 규칙과 같은 방식으로 명령줄이 비었을 때만 동작. 도움말·찾기·필터·숨김 파일·패널 교환·히스토리·연결처럼 **안전한 동작**에 쓴다.
2. **`Esc` + 숫자**(기존 에뮬레이션, 모든 프로파일 공통 유지): `Esc 1`~`Esc 0` = F1~F10. 터미널에서 Alt+숫자와 같은 바이트이므로 가로채기 위험이 가장 낮다. 복사·이동·삭제·종료처럼 **파괴적 동작은 반드시 이 경로를 유지**한다.
3. **제어 문자 구두점**: `Ctrl+]`(서브셸), `Ctrl+\`(오버레이) — 사용자가 도달을 확인함.
4. **F 키**: 아래 예약 표에서 제외한 키만 사용.
5. **Ctrl+문자**: 플랫폼별 예약 표를 통과한 것만, 마지막 수단.
6. `Alt+문자`는 쓰지 않는다(Windows 메뉴 막대 포커스, macOS Option 문자 입력).

## 2. 예약 키(피할 것) — 추정
### Windows 클라이언트 (OS + Chrome 계열 + antigravity/VS Code 계열)
- **OS**: `Win+*`, `Alt+Tab`, `Alt+F4`(창 닫기), `Alt+Space`, `Ctrl+Esc`, `Ctrl+Shift+Esc`, `Alt+Esc`, `PrintScreen`; 한글 IME `Shift+Space`·`Ctrl+Space`·오른쪽 Alt(한/영).
- **브라우저(Chrome 계열)**: `Ctrl+N/T/W`(+Shift)·`Ctrl+Tab`·`Ctrl+1~9`·`Ctrl+PageUp/Down`(페이지가 가로챌 수 없는 예약 키), `F5`, `Ctrl+R`, `F11`, `F12`, `F7`(캐럿 브라우징), `Ctrl+F/G/H/J/D/E/K/L/O/P/S/U/B`, `Alt+←/→/Home/D/F/E`, `F6`, `F1`(도움말).
- **antigravity/VS Code 계열**: `F1`(명령 팔레트), `Ctrl+P`, `Ctrl+Shift+P`, `Ctrl+B`, `Ctrl+J`, `Ctrl+K`(코드 chord, 사용자 확인: 대화 검색), `Ctrl+E`, `Ctrl+G`, `Ctrl+L`(채팅/한 줄 선택), `Ctrl+I`, `Ctrl+W`, `Ctrl+Shift+*`, `` Ctrl+` ``, `F5`~`F11`(디버그), `Ctrl+Tab`, `Ctrl+F4`. 터미널에 포커스가 있어도 `terminal.integrated.commandsToSkipShell` 기본 목록에 있는 키는 셸에 가지 않는다.
- 결론: **Windows에서는 Ctrl+문자 전부가 사실상 예약**이라고 가정한다. 허용 후보: 구두점 문자 키, `Esc`+숫자, `F2`, `F3`, `F4`, `F8`(터미널 포커스에서 디버그 단계 키가 셸로 가는지는 확인 대상), `Ctrl+]`, `Ctrl+\`.
### macOS 클라이언트
- **OS**: `Cmd+*`(대부분 IDE/브라우저가 소비), `Ctrl+Space`(입력 소스), `Ctrl+←/→/↑/↓`(Mission Control·Spaces), `Ctrl+F1~F8`(키보드 탐색), `Ctrl+F2/F3`, `Cmd+Tab`, `Cmd+Space`; `F1~F12`는 기본이 미디어 키라 `Fn`이 필요(기능키 없는 맥).
- **브라우저/IDE**: 단축키 수정자가 주로 `Cmd`이므로 `Ctrl+문자`는 터미널로 대체로 도달. 예외 추정: `Ctrl+Tab`, `Ctrl+G`(VS Code 줄 이동), `Ctrl+K`(antigravity 대화 검색 — 사용자 확인), `` Ctrl+` ``(터미널 토글), `Ctrl+-`, `Ctrl+Shift+-`, `Ctrl+A/E/B/F/N/P`(편집기 Emacs 키 — 터미널 포커스에서는 셸로 감).
- 결론: macOS에서는 **Ctrl+문자 위주**(기존 mac 프로파일 방식)를 쓰되 `Ctrl+K`, `Ctrl+G`, `Ctrl+Space`, 방향키 조합은 피한다. F 키는 `Fn` 필요하므로 쓰지 않는다(`Esc`+숫자로 대체). Option(Alt) 문자 키 금지.

## 3. 프로파일 정의 규칙
- `remote-win`: 1·2·3 위주, F 키는 `f2 find`, `f3 view`, `f4 edit`만 후보. 복사/이동/삭제/종료/새폴더/이름 변경/팔레트는 **`Esc`+숫자**와 구두점 문자가 아닌 안전한 보조 키가 없으면 **Esc+숫자만** 허용(Ctrl+문자 사용 안 함). 팔레트(`Esc 9`)는 어느 프로파일에서나 도달해야 하므로 필수. 구두점 후보(명령줄 비었을 때): `?` help, `/` find, `=` quick_filter, `.` toggle_hidden, `,` swap_panels, `;` history, `@` connect. 필요한 모든 동작이 `Esc`+숫자 또는 팔레트로 도달 가능해야 한다(`키 프로파일 변경`도 팔레트에서).
- `remote-mac`: 기존 `mac`을 기반으로 하되 `ctrl+k`(delete)→`Esc 8`만(삭제는 Ctrl 단축키 없음), `ctrl+g`(help)→`?`(명령줄 비었을 때), `ctrl+p`는 antigravity 예약이므로 팔레트는 `Esc 9`와 `ctrl+o`가 아닌 **`Esc 9` 단독**(필요 시 `ctrl+]` 등 기존 키 유지), 나머지 Ctrl+문자는 예약 표를 통과한 것만(예: `ctrl+y` copy, `ctrl+x` move, `ctrl+r` rename, `ctrl+n` mk_dir, `ctrl+d` quick_filter, `ctrl+t` history — 이전 사용자 확인으로 `ctrl+x/e/t/n` 도달). 힌트 바는 해당 프로파일 키로 표시.
- 각 프로파일은 `description`에 대상 환경을 적고, **각 키 바인딩마다 근거(주석)** 를 달아 어떤 예약 키를 피했는지 남긴다. 한 키가 두 동작에 중복되면 안 되고, `[keys]` 금지·고정 키 규칙(`ctrl+o`/`esc`/`enter`/`tab` 등)을 지킨다.
- 모든 동작(`Action::ALL`)은 팔레트 또는 `Esc`+숫자로 도달 가능해야 한다.

## 4. 키 도달 점검 모드 `sel --keytest --check <프로파일>`
- 해당 프로파일의 **고유 키 바인딩 목록**(힌트 바 슬롯 + 구두점 키 + Esc 에뮬레이션)을 순서대로 보여 주고 `이 키를 누르세요: ctrl+y (복사)`처럼 안내한다. 정상 도달하면 `도달` 기록 후 다음으로. 호스트가 가로채 도달하지 않는 키는 `Enter`(또는 `Tab`)로 `막힘` 표시(안내문에 명시). 끝나면 요약(`도달 N개 / 막힘 M개: …`)과 **막힌 키 목록을 `[keys]` 덮어쓰기 예시로 출력**하고 `키 점검 결과 저장` 경로 안내(파일 저장은 하지 않고 화면 출력만 — 사용자가 복사).
- 점검 중에는 실제 동작을 실행하지 않는다(키 진단 전용). `Esc` 접두 에뮬레이션 항목은 두 키를 연달아 눌러 확인.
- 대상 프로파일 이름이 없거나 알 수 없으면 사용법을 출력.

## 5. 수용 기준
- 새 테스트(`tests/remote_sets.rs` 등): 프로파일 로드, 금지/중복/고정 키 위반 없음, 모든 `Action`이 팔레트 또는 Esc+숫자로 도달 가능, **예약 키 목록(코드에 상수 표로 두고 프로파일이 그것을 쓰지 않음을 검사)**, 구두점 키는 명령줄이 비었을 때만 동작·명령줄에 글자가 있으면 문자로 입력됨, 힌트 바 슬롯이 해당 프로파일 키를 표시, 프로파일 변경 대화상자에 두 프로파일이 보이고 선택 가능, `--keys remote-win/remote-mac` 및 `SEL_KEYS` 로 로드, 점검 모드 단위 테스트(상태 기계: 도달/막힘/요약 문자열), `readme` 키 표 일치, 기존 `remote`·`classic`·`mac` 불변.
- PTY: `pty_keycheck.py` — 점검 모드를 실제로 돌려 전체 도달 시 `막힘 0개`, 일부를 Enter로 건너뛰면 요약에 그 키가 나오는지 확인.
- 기존 모든 게이트(fmt, clippy, cargo test 5회, 기존 pty 전부, 첫 목록 ≈129ms) 통과.
- README: 프로파일 표(3→5개), 환경별 선택 가이드(Windows+antigravity=`remote-win`, macOS+antigravity=`remote-mac`, 기존 `remote` 의미), 점검 모드 사용법, 예약 키 추정의 한계 명시.
