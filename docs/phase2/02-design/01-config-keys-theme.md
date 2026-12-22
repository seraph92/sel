# P2-01. 설정 · 키 덮어쓰기 · 테마 설계 (FR-12a~d)

- 상태: **승인됨 (2026-12-21)**
- 호환 원칙: 설정 파일이 없거나 비어 있으면 MVP와 **바이트 단위로 같은 화면·같은 키**(NFR-06).

---

## 1. 설정 파일 위치와 우선순위

경로 결정 순서(첫 번째로 존재하는 것): ① `--config <경로>` ② `$SEL_CONFIG` ③ `$XDG_CONFIG_HOME/sel/config.toml` ④ `~/.config/sel/config.toml`. 파일이 없으면 정상(기본값 사용). 경로가 명시(①②)됐는데 파일이 없으면 오류로 알린다.

값 우선순위: **CLI 옵션 > 환경변수 > config.toml > 자동 감지/기본값**. 해당 항목: 키 프로파일(`--keys` > `SEL_KEYS` > `general.keys` > 자동 감지), `ambiguous_wide`(`--ambiguous-wide` > config), 테마(`SEL_THEME` > `general.theme`).

## 2. 스키마

```toml
# ~/.config/sel/config.toml — 모든 항목은 선택 사항
[general]
keys = "mac"                  # classic | mac | remote
theme = "default"             # default | mono | light | [theme.<이름>]의 이름
ambiguous_wide = false

[keys]                        # 선택한 프로파일 위에 덮어쓰기. "<chord>" = "<action>" | "none"
"ctrl+y"  = "copy"
"f5"      = "none"            # 프로파일의 기본 바인딩 해제

[keys_when_cmdline_empty]     # 명령줄이 비었을 때만 유효한 키 (문자 키용)
"m" = "toggle_mark"

[theme.mine]                  # 사용자 정의 테마. base에서 상속하고 바꿀 역할만 적는다
base = "default"
panel.fg = "white"            # 역할.속성 = 값
panel.bg = "#0b2a5b"
cursor_active = { fg = "black", bg = "bright_cyan", bold = true }
dir = { bold = true }

[commands]
interactive = ["glow", "k9s"]      # 대화형 판정 목록에 추가 (FR-17)
interactive_remove = ["watch"]     # 기본 목록에서 제거
force_color = true                 # 캡처 실행에 CLICOLOR_FORCE/FORCE_COLOR 설정 (03 문서)

[search]
exclude_dirs = [".git", "node_modules", "target"]
max_results = 10000
content_max_bytes = 8388608        # 내용 검색에서 건너뛸 파일 크기 상한 (8 MiB)

[history]
persist = true
max_entries = 1000
```

- 알 수 없는 키/섹션은 **경고**(오타 방지)로 표시하고 무시한다. 잘못된 **값**은 해당 항목만 무시하고 경고한다(NFR-07).
- TOML 문법 오류로 파일 전체를 못 읽으면 전부 기본값으로 시작하고 오류(줄·열 포함)를 보여준다.

## 3. 구조 (코드 계약)

```rust
// src/config.rs (신규)
pub struct Config {
    pub keys_profile: Option<String>,
    pub theme: Option<String>,
    pub ambiguous_wide: Option<bool>,
    pub user_keys: Vec<(String /*chord*/, String /*action|none*/)>,
    pub user_keys_empty: Vec<(String, String)>,
    pub themes: Vec<ThemeSpec>,            // 사용자 정의
    pub commands: CommandsConfig,          // interactive, interactive_remove, force_color
    pub search: SearchConfig,
    pub history: HistoryConfig,
}
pub struct Loaded { pub config: Config, pub warnings: Vec<ConfigIssue> }
pub struct ConfigIssue { pub path: String /*예: keys."ctrl+y"*/, pub message: String, pub fatal: bool }
pub fn config_path(cli: Option<&Path>, env: &Env) -> Option<PathBuf>;
pub fn load(path: Option<&Path>) -> Loaded;   // 절대 패닉하지 않음, 항상 Config 반환
```

- `Config`는 시작 시 한 번 로드해 `AppState.config`에 보관한다. `ReloadConfig` 액션이 다시 로드해 키맵·테마·commands·search·history 설정을 **즉시 교체**한다. 로드 실패 시 현재 설정을 유지하고 이유를 보여준다.
- 시작 시 경고/오류가 있으면 첫 화면 위에 **`Dialog::Error`**(기존 열거형)로 한 번 요약 표시. 닫으면 정상 사용.

## 4. 키 덮어쓰기

### 4.1 합성 순서

`공통 고정 키` → `프로파일 [keys]` → `사용자 [keys]`(같은 chord는 사용자 값이 이김, `none`이면 그 chord 제거). `keys_when_cmdline_empty`도 같은 규칙.

```rust
impl Keymap {
    pub fn from_toml(profile: &str) -> Result<Self>;                         // MVP, 변경 없음
    pub fn with_user(self, user: &[(String,String)], empty: &[(String,String)]) -> (Self, Vec<ConfigIssue>);
}
```

### 4.2 검증 (위반 항목은 무시 + 경고)

| 규칙 | 메시지 예 |
|------|-----------|
| 알 수 없는 액션 이름 | `keys."ctrl+y": 알 수 없는 액션 'cpy' (copy를 의미하나요?)` — 가장 가까운 이름 제안(편집 거리 ≤ 2) |
| chord 문법 오류 | `keys."ctrl+": 잘못된 키` |
| **고정 키** 재정의/해제 시도: `ctrl+o`, `esc`, `enter`, `tab`, `up/down/pageup/pagedown/home/end`, `backspace`(문자 삭제 전용), `ctrl+pageup`(상위 이동), `ctrl+c` | `고정 키는 변경할 수 없습니다` |
| 금지 chord(`ctrl+i/m/h/j/[`) | `터미널에서 다른 키와 구분되지 않아 사용할 수 없습니다` |
| 사용자 표 안의 chord 중복 | TOML이 이미 거부 (파싱 오류) |
| 프로파일에서 `quit`/`open_palette`를 모두 제거해 접근 불가가 됨 | **경고만**: `종료 키가 없습니다. Esc 0 또는 팔레트를 사용하세요` (Esc+숫자·팔레트는 고정 보장 대상이 아님 → §4.3) |

### 4.3 접근성 보장

`Esc` + 숫자(classic F키 표)는 사용자가 바꿀 수 없다. `Esc 9`(팔레트)와 `Esc 0`(종료)은 항상 동작하므로 어떤 사용자 설정으로도 종료·팔레트에 도달 가능하다.

### 4.4 힌트 바를 키에서 파생

MVP는 프로파일 TOML이 힌트 문자열을 직접 가진다(`slots`). 사용자가 키를 바꾸면 힌트가 어긋나므로 변경:

- 프로파일 `[hints]`는 **슬롯별 액션**을 가리킨다: `slots = ["help","find","view","edit","copy","move","mk_dir","delete","open_palette","quit"]`. 표시 문자열은 `<키 레이블><액션 짧은 이름>`으로 **현재 키맵에서 생성**(해당 액션의 첫 번째 chord, classic은 `1`~`10`처럼 F키는 번호).
- **정정(A1, 사용자 승인):** 신규 `Find` 슬롯(2번)은 MVP 화면과 달라질 수밖에 없다. 화면 동일 조건은 **2번 슬롯을 제외한 9개**에 적용한다 (classic/remote `2찾기`, mac `^F찾기`; 기존 mac/remote 2번 `^R이름`은 `Rename` 키로 유지).
- 하위 호환: 기존 문자열 `slots`도 허용(액션 이름으로 해석 실패 시 그대로 표시). 내장 3종 프로파일은 새 형식으로 이전하고 **화면 결과는 MVP와 동일**해야 한다(스냅샷 테스트).
- 액션에 바인딩이 없으면 슬롯은 `-`로 표시.

### 4.5 신규 액션과 기본 키 (Phase 2a)

`Action`에 추가: `QuickFilter`, `Find`, `History`, `ReloadConfig` (총 36개). `Action::ALL`·팔레트에 모두 노출.

| 액션 | classic | mac | remote |
|------|---------|-----|--------|
| QuickFilter | `ctrl+s` | `ctrl+d` | `ctrl+d` |
| Find | `ctrl+f`, `f2` | `ctrl+f` | `f2` |
| History | `alt+h` | `ctrl+t` | `ctrl+x` |
| ReloadConfig | 팔레트 | 팔레트 | 팔레트 |

- `Esc 2`(classic F2) = `Find`. `function()` 표에 `2 => Find` 추가.
- 충돌 점검: 기존 3개 프로파일의 모든 chord와 겹치지 않음. 겹침/금지 검사는 기존 `profiles` 테스트가 자동으로 보장해야 한다.
- ⚠️ MVP와 같은 가정: IDE 터미널(`remote`)에서 `ctrl+d`, `ctrl+x`, `f2`가 호스트에 가로채이지 않는지는 **`--keytest` 실환경 검증 필요**(검증 결과로 `profiles/remote.toml`만 수정).
- **정정(A2 검증 결과, 사용자 확인):** antigravity remote에서 `Alt+H`는 호스트가 가로채 도달하지 않았다. 후보 `Ctrl+X/E/T/N`은 모두 도달하므로 remote의 History는 **`ctrl+x`**로 변경한다(remote에서 이동은 `F6`이므로 충돌 없음). classic의 `alt+h`는 Alt가 정상 전달되는 일반 터미널용이라 유지.
- 힌트 바 2번 슬롯: classic/remote는 `2찾기`, mac은 `^F찾기`.

## 5. 테마

### 5.1 역할(semantic role) 목록

`Theme`는 아래 역할마다 `Style`(fg, bg, bold, underline, reverse, dim)을 가진다. 코드는 색 상수를 직접 쓰지 않고 `theme.role` 로만 참조한다.

| 역할 | 용도 (MVP 상수) |
|------|-----------------|
| `panel` | 일반 항목·테두리 (PANEL) |
| `panel_title_active` | 활성 패널 제목, 힌트 홀수 칸 (ACTIVE) |
| `cursor_active` / `cursor_inactive` | 커서 줄 (ACTIVE / INACTIVE) |
| `dir`, `link`, `broken`, `exec` | 항목 종류 |
| `mark` | 선택 항목 |
| `dialog`, `dialog_title`, `dialog_selected` | 대화상자 |
| `info`, `cmdline`, `hint_odd`, `hint_even` | 정보 줄·명령줄·힌트 바 |
| `output`, `output_title` | 출력 뷰 |
| `error` | 오류 강조 |
| `filter_bar` | 필터/찾기 입력 표시 (신규) |
| `match_highlight` | 검색 결과 일치 부분 (신규) |

### 5.2 구조

```rust
// src/ui/theme.rs (재작성)
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Role(pub ratatui::style::Style);
pub struct Theme { pub panel: Style, pub cursor_active: Style, /* … 5.1의 모든 역할 … */ }
impl Theme {
    pub fn builtin(name: &str) -> Option<Theme>;         // "default" | "mono" | "light"
    pub fn from_spec(spec: &ThemeSpec, base: &Theme) -> (Theme, Vec<ConfigIssue>);
    pub fn mono() -> Theme;                              // NO_COLOR/dumb용: 색 없음, 반전·굵게만
}
```

- `AppState.theme: Theme`를 두고 UI 함수는 `s.theme`를 읽는다. **`terminal_style()`의 스타일 값 비교 방식(`style == BROKEN` 등)은 삭제**하고, 무색 모드는 `Theme::mono()` 로 일원화한다.
- `NO_COLOR` 설정 또는 `TERM=dumb`이면 사용자 테마와 무관하게 `mono`를 사용(색 끄기 우선). 이 규칙은 MVP의 `pty.py` 무색 검사를 계속 통과해야 한다.
- 내장 `default`는 MVP의 색과 **동일**(NFR-06). `light`는 밝은 배경 터미널용 새 팔레트: 흰 배경 계열 + 어두운 글자, ANSI 16색만 사용.
- 상속: `base`(기본 `default`)에서 시작해 사용자가 적은 역할·속성만 덮어쓴다. 존재하지 않는 역할 이름은 경고.

### 5.3 색 값 문법

| 형식 | 예 | 의미 |
|------|----|------|
| 이름 | `black red green yellow blue magenta cyan white`, `bright_*`, `gray`, `default` | ANSI 16색 / 터미널 기본색 |
| 인덱스 | `208` (0~255 정수) | 256색 |
| 16진 | `"#rrggbb"` | 트루컬러 |

- 트루컬러 지원 판정: `COLORTERM`이 `truecolor` 또는 `24bit`. 미지원이면 `#rrggbb`를 **가장 가까운 xterm-256 색**으로 변환(6×6×6 큐브 + 24 단계 회색조 중 RGB 유클리드 거리 최소). 256색 미지원(`TERM`에 `256` 없음, 기본 `xterm`/`linux` 등)이면 16색으로 한 번 더 강등.
- 속성: `bold`, `underline`, `reverse`, `dim`은 불리언.
- 표기 두 가지 모두 허용: 점 표기(`panel.fg = "white"`)와 인라인 표(`panel = { fg = "white" }`). 같은 역할에 둘 다 있으면 인라인 표가 이김.

### 5.4 가독성 가드

적용된 테마에서 `panel`, `cursor_active`, `dialog`의 **fg와 bg가 같으면** 경고 후 해당 역할을 base 값으로 되돌린다 (보이지 않는 UI 방지).

## 6. CLI 추가

```
--config <경로>      설정 파일 지정
--check-config       설정을 검증해 경고/오류를 출력하고 종료 (오류 있으면 종료 코드 1, 경고만이면 0)
--init-config        설정 파일 경로에 주석이 달린 샘플을 생성 (이미 있으면 덮어쓰지 않고 오류)
--theme <이름>       테마 지정 (SEL_THEME와 동일)
```

- `--init-config`는 디렉터리를 만들고 파일 권한 0644로 쓴다. 샘플은 §2 스키마를 주석 처리한 형태.
- `--check-config` 출력은 한 줄에 `경로: 메시지` 형식, 한국어.

## 7. 수용 기준 (테스트)

1. 설정 파일 없음/빈 파일 → MVP와 동일(단 신규 `Find` 슬롯과 `Action::ALL` 개수 32→36은 승인된 예외, 기존 32개 액션은 그대로 노출되는지 별도 검증) (기존 테스트 전체(작성 시점 36개) 무수정 통과, 키 힌트 스냅샷 동일).
2. `[keys]` 덮어쓰기와 `none` 해제 동작. 알 수 없는 액션은 경고+무시+이름 제안.
3. 고정 키·금지 chord 재정의는 무시되고 경고. `Esc 9`/`Esc 0`은 사용자 설정과 무관하게 동작.
4. 키를 바꾸면 힌트 바와 도움말·팔레트의 키 표시가 함께 바뀐다.
5. 내장 3개 프로파일에서 신규 4개 액션이 팔레트에서 선택 가능하고, 신규 기본 키가 기존 chord와 충돌하지 않는다.
6. 사용자 테마: 역할 덮어쓰기, `base` 상속, 잘못된 색 값 무시+경고, fg==bg 가드.
7. 색 변환: `#ff8800` → 트루컬러 미지원 환경에서 256색 인덱스, 16색 환경에서 16색으로 변환(표 기반 단위 테스트).
8. `NO_COLOR`/`TERM=dumb`이면 사용자 테마가 있어도 색 코드 없음 (`tests/pty.py`).
9. TOML 문법 오류 파일 → 기본값으로 시작, 오류 대화상자에 줄 번호 포함. 앱은 정상 동작.
10. `ReloadConfig`로 키·테마가 즉시 바뀌고, 잘못된 파일이면 기존 설정이 유지된다.
11. `--check-config` 종료 코드(오류 1 / 경고 0), `--init-config` 비덮어쓰기.
