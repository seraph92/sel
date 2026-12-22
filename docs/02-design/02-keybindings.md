# 02. 키 바인딩 설계 (FR-07, FR-08, NFR-03)

- 상태: **승인됨 (2026-12-21)**
- 결정 반영: Option-as-Meta를 요구하지 않음 (Q3), antigravity remote는 IDE 내장 xterm.js 계열로 가정 (Q2), 프로파일은 자동 감지 + `--keys` 수동 지정 (Q4)

---

## 1. 구조

```
KeyEvent ──▶ KeyChord(정규화) ──▶ [Esc-prefix 처리] ──▶ Keymap(프로파일) ──▶ Action
                                          │
                              매핑 없음 + 수정자 없는 문자 ──▶ 명령줄 입력
```

- 프로파일은 `profiles/*.toml` 데이터다. 키를 바꾸려고 코드를 고치지 않는다.
- 모든 프로파일은 **공통 키맵**(§2) 위에 **프로파일 전용 키맵**(§3)을 덮어쓴다.
- 모든 액션은 **명령 팔레트**(§5)로도 호출할 수 있다. 어떤 터미널에서 어떤 키가 막혀도 기능에 접근할 수 있음을 보장한다.

## 2. 공통 키 (모든 프로파일, 고정)

| 키 | 액션 | 비고 |
|----|------|------|
| `↑` `↓` | CursorUp / CursorDown | |
| `PgUp` `PgDn` | PageUp / PageDown | |
| `Home` `End` | CursorHome / CursorEnd | 명령줄에 글자가 있으면 명령줄 커서 이동 |
| `Enter` | Enter | 명령줄에 글자가 있으면 명령 실행 |
| `Tab` | SwitchPanel | |
| `Backspace` | 명령줄이 비어 있으면 GoParent, 아니면 글자 삭제 | |
| `Ctrl+O` | ToggleOutput | **요구사항 고정** |
| `Esc` | 대화상자 닫기 / 명령줄 지우기 / Output 뷰 닫기 | |
| `Esc` → `1`…`9`,`0` | F1…F10과 동일 (§4) | Meta 없이 어디서나 동작 |
| `Ctrl+C` | 진행 작업/명령 취소. 아무것도 없으면 무시 (종료하지 않음) | raw mode에서 키로 수신 |
| 수정자 없는 문자 / 한글 | 명령줄 입력 (mc 방식) | 키맵에 매핑이 없을 때만 |

> `Insert`는 ToggleMark의 **공통 보조 키**로도 등록한다 (키보드에 있으면 쓸 수 있도록).
> `Ctrl+I`(=Tab), `Ctrl+M`(=Enter), `Ctrl+H`(=Backspace), `Ctrl+J`(=LF), `Ctrl+[`(=Esc)는 터미널에서 구분되지 않으므로 **어떤 프로파일에서도 바인딩 금지**.

## 3. 프로파일별 매핑표

`—`는 직접 키 없음(팔레트 또는 Esc-prefix 사용).

| 액션 | **classic** (nc/mc) | **mac** (Fn 불필요) | **remote** (IDE 터미널) |
|------|---------------------|---------------------|-------------------------|
| Help | `F1` | `Ctrl+G` | `Esc` `1` |
| OpenPalette | `F9`, `Ctrl+P` | `Ctrl+P` | `Ctrl+G` |
| View | `F3` | `Ctrl+V` | `F3` |
| Edit | `F4` | `Ctrl+E` | `F4` |
| Copy | `F5` | `Ctrl+Y` | `Ctrl+Y` |
| Move | `F6` | `Ctrl+X` | `F6` |
| Rename (제자리) | `Shift+F6` | `Ctrl+R` | `Ctrl+R` |
| MkDir | `F7` | `Ctrl+N` | `F7` |
| Delete | `F8` | `Ctrl+K` | `F8` |
| Quit | `F10` | `Ctrl+Q` | `F10` |
| ToggleMark | `Insert`, `Ctrl+T` | `Ctrl+S` | `Insert`, `Ctrl+S` |
| MarkAll | `+` (명령줄 비었을 때) | `Ctrl+A` | `Ctrl+A` |
| UnmarkAll | `-` (명령줄 비었을 때) | `Ctrl+U` | `Ctrl+U` |
| InvertMarks | `*` (명령줄 비었을 때) | — | — |
| SwapPanels | `Ctrl+U` | `Ctrl+W` | — |
| MirrorPanel | `Alt+O` | — | — |
| Refresh | `Ctrl+R` | `Ctrl+L` | `Ctrl+L` |
| ToggleHidden | `Alt+.` | `Ctrl+B` | `Ctrl+B` |
| SortByName / Size / Time | `Ctrl+F3` / `Ctrl+F5` / `Ctrl+F6` | 팔레트 | 팔레트 |
| ReverseSort | — | 팔레트 | 팔레트 |
| ToggleOutput | `Ctrl+O` | `Ctrl+O` | `Ctrl+O` |

> **충돌 주의:** classic의 `Ctrl+U`는 SwapPanels, mac/remote의 `Ctrl+U`는 UnmarkAll이다. 프로파일별로 독립 정의되므로 모순은 아니나, 도움말 화면은 **현재 프로파일의 실제 키**를 표시해야 한다 (하드코딩 금지).

### 3.1 프로파일 설계 근거

- **classic**: mc 기본 키를 그대로 따른다 (FR-07). 단, 터미널이 선점하는 `F10`(GNOME Terminal 메뉴)·`F11` 등을 대비해 `Esc` `0`과 팔레트를 항상 병행 제공한다.
- **mac**: F키 없이 Ctrl 문자 조합만 사용한다. 선정 기준: ① 제어문자와 겹치지 않음 ② macOS 시스템 단축키(Ctrl+방향/숫자)와 겹치지 않음 ③ raw mode에서 신호로 변환되지 않음(`Ctrl+Z`, `Ctrl+\`는 제외). 일부는 기억하기 쉬운 니모닉이다: Cop**Y**, e**X**change/cut→Move, **K**ill→Delete, **N**ew→MkDir, **E**dit, **V**iew, **S**elect→Mark, **Q**uit.
- **remote**: IDE 내장 터미널은 `Ctrl+W`(탭 닫기), `Ctrl+T`·`Ctrl+N`·`Ctrl+P`(IDE 빠른 열기), `F1`(IDE 명령 팔레트), `F5`(새로고침/디버그), `F11`(전체화면) 등을 호스트가 가로챌 수 있다고 **가정**한다. 따라서 이들을 쓰지 않고, 보통 통과되는 `F3/F4/F6/F7/F8/F10`은 유지하며, 위험한 `F1/F5`만 Ctrl 조합과 Esc-prefix로 대체했다.
  - ⚠️ 위 가정은 실환경에서 검증되지 않았다. **`--keytest`로 실제 도달 여부를 확인하고 `remote.toml`만 수정하면 되도록** 설계했다 (데이터 주도). 구현 후 사용자가 검증할 항목으로 남긴다 (§7).

## 4. Esc-prefix (F키 에뮬레이션)

mc의 방식과 동일하게 `Esc`를 누른 뒤 **일정 시간(기본 800ms) 내에** 숫자를 누르면 F키로 해석한다.

| 입력 | 해석 | 입력 | 해석 |
|------|------|------|------|
| `Esc` `1` | F1 | `Esc` `6` | F6 |
| `Esc` `2` | F2 | `Esc` `7` | F7 |
| `Esc` `3` | F3 | `Esc` `8` | F8 |
| `Esc` `4` | F4 | `Esc` `9` | F9 |
| `Esc` `5` | F5 | `Esc` `0` | F10 |

- 해석된 F키는 **현재 프로파일의 키맵**에서 조회한다. 예: mac 프로파일에서 `Esc` `5` → `F5` → (mac에는 F5 바인딩 없음) → 대신 **F키 번호 → 액션의 고정 기본 표**(classic의 F키 매핑)로 폴백한다. 즉 `Esc`+숫자는 항상 "classic 의미"로 동작한다 (nc/mc 사용자 기대와 일치, 도움말에 명시).
- 대기 중에는 상태줄에 `Esc-` 표시. 시간 초과 또는 숫자가 아닌 키가 오면 `Esc` 단독 동작을 수행한다.
- `crossterm`이 `Alt+숫자`로 올려주는 경우(일부 터미널은 `Esc`+키를 Alt로 합성)도 동일하게 취급한다.

## 5. 명령 팔레트

- 열기: 프로파일의 `OpenPalette` 키. 모든 프로파일에서 `Esc` `9`(F9)로도 열림.
- 동작: 상단에 입력창, 아래에 **액션 이름 + 설명 + 현재 프로파일의 단축키**를 나열. 입력으로 부분 문자열 필터링(한글 포함), `↑↓`로 선택, `Enter`로 실행.
- 모든 `Action`(대화상자 전용 제외)이 등록된다. 한국어 설명을 기본으로 한다 (예: "복사", "이동", "삭제", "숨김 파일 표시 전환").
- 이 기능이 있으므로 **모든 환경에서 모든 기능이 도달 가능**하다 (위험 요소 "키 시퀀스 차이"의 최종 안전망).

## 6. 프로파일 선택

우선순위: ① `--keys` 옵션 → ② 환경변수 `SEL_KEYS` → ③ 자동 감지 → ④ `classic`.

자동 감지 규칙 (위에서부터 첫 일치):

| 조건 | 선택 |
|------|------|
| `TERM_PROGRAM=vscode` 또는 `VSCODE_*` / `ANTIGRAVITY_*` 환경변수 존재, 또는 `TERMINAL_EMULATOR`에 `JetBrains` 포함 | `remote` |
| `SSH_CONNECTION` 존재 **그리고** `TERM_PROGRAM`이 `Apple_Terminal`/`iTerm.app` 아님 | `classic` (원격 셸이면 F키가 전달될 가능성이 높음) |
| `TERM_PROGRAM` ∈ {`Apple_Terminal`, `iTerm.app`} 또는 (`cfg!(target_os="macos")`) | `mac` |
| 그 외 | `classic` |

- 감지는 어디까지나 휴리스틱이다. 선택된 프로파일 이름을 **도움말과 상태줄**에 표시해 사용자가 `--keys`로 쉽게 바꿀 수 있게 한다.
- 정확한 antigravity 환경변수 이름은 확인되지 않았다. 위 목록은 **추정**이며, 구현 시 `env`를 출력하는 `--keytest` 화면에 환경변수 중 `TERM*`, `*VSCODE*`, `*ANTIGRAVITY*`를 함께 보여주어 사용자가 확인·보고하도록 한다.

## 7. `--keytest` 진단 모드

- 화면에 수신한 키를 한 줄씩 누적 표시: `원시 이벤트 | 정규화된 KeyChord | 프로파일에서 매핑된 Action`.
- 하단에 감지된 프로파일, `$TERM`, `$TERM_PROGRAM`, 관련 환경변수 표시.
- `Ctrl+C` 두 번(또는 `q` 아닌 `Esc` 두 번)으로 종료 — 종료 키 자체가 가로채일 가능성을 고려해 **3초 입력 없음 시에도 힌트 표시**.
- 목적: 사용자가 antigravity remote / macOS에서 실행해 어떤 키가 도달하지 않는지 확인하고, 그 결과로 `profiles/*.toml`을 조정.

## 8. 프로파일 TOML 형식

```toml
# profiles/classic.toml
name = "classic"
description = "Norton/Midnight Commander 호환 (F1~F10)"

[keys]               # "<chord>" = "<action>"
"f1"        = "help"
"f3"        = "view"
"f4"        = "edit"
"f5"        = "copy"
"f6"        = "move"
"shift+f6"  = "rename"
"f7"        = "mk_dir"
"f8"        = "delete"
"f9"        = "open_palette"
"f10"       = "quit"
"ctrl+p"    = "open_palette"
"insert"    = "toggle_mark"
"alt+."     = "toggle_hidden"
# ...

[keys_when_cmdline_empty]   # 명령줄이 비어 있을 때만 유효 (문자 키가 입력과 충돌하므로)
"+" = "mark_all"
"-" = "unmark_all"
"*" = "invert_marks"

[hints]              # 하단 힌트 바 (10칸). 키 표기와 라벨
slots = ["1 도움말","2","3 보기","4 편집","5 복사","6 이동","7 새폴더","8 삭제","9 팔레트","10 종료"]
```

- 같은 `[keys]` 안에서 한 chord가 두 번 나오면 로드 실패(테스트로 검증). 한 액션에 여러 chord는 허용.
- 힌트 바 슬롯은 프로파일 키에서 **자동 생성**하는 것을 우선하고, `[hints]`는 덮어쓰기 용도다 (구현 단순화를 위해 MVP는 `slots` 직접 기입 허용).
- 하단 힌트 바 폭이 좁으면 라벨 뒷부분부터 줄인다 (03-ui-layout §5).

## 9. 수용 기준 (테스트)

1. 3개 프로파일 TOML이 파싱되고 chord 중복이 없다.
2. 금지 chord(`ctrl+i/m/h/j/[`)가 어떤 프로파일에도 없다.
3. 모든 `Action`(대화상자 전용 제외)이 **각 프로파일에서 직접 키 또는 팔레트로** 도달 가능하다 (팔레트는 전부 등록되므로 팔레트 목록 완전성 테스트).
4. Esc-prefix: `Esc,5` → Copy, `Esc` 단독 후 800ms 경과 → Esc, `Esc,x` → Esc 후 `x`가 명령줄에 입력.
5. 한글 입력(`ㅂ`, `가` 등 `Key::Char`)이 명령줄에 들어간다. 수정자 없는 문자는 매핑이 없으면 항상 명령줄로 간다.
6. 명령줄에 글자가 있으면 `+`/`-`/`*`가 액션이 아니라 입력으로 처리된다.
