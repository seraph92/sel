# 01. 아키텍처 설계

- 상태: **승인됨 (2026-12-21)**
- 근거: `docs/01-analysis/analysis.md` (요구사항 ID FR/NFR 참조)
- 대상 독자: 구현 담당 Codex. 이 문서의 **모듈 경계·타입·규칙은 구현의 계약**이다. 바꿔야 할 사정이 생기면 임의로 바꾸지 말고 보고한다.

---

## 1. 설계 원칙

1. **상태 갱신은 순수하게**: `update(state, event) -> Vec<Effect>` 형태로 부수효과(파일 I/O, 프로세스, 터미널)를 `Effect`로 분리한다. 그래야 터미널 없이 단위 테스트가 가능하다.
2. **UI 스레드는 블로킹 금지** (NFR-02): 디렉터리 읽기, 파일 작업, 명령 실행은 모두 워커 스레드에서 수행하고 채널로 결과를 받는다.
3. **키 입력은 액션으로 변환** (FR-07/08): 렌더링·로직은 키를 모르고 `Action`만 안다. 키 → 액션은 프로파일(데이터)이 결정한다.
4. **문자열 폭은 한 곳에서** (NFR-01): 화면에 문자열을 그리는 모든 코드는 `text` 모듈을 통해서만 폭 계산·자르기·정렬을 한다. `str::len()`, `chars().count()`로 레이아웃을 계산하는 것을 금지한다.
5. **경로는 `OsString`/`PathBuf`로 보관**, 표시할 때만 변환한다 (비 UTF-8 파일명, macOS NFD 대응).

## 2. 의존성 (Cargo.toml)

버전은 구현 시작 시 `cargo add`로 최신 안정 버전을 받아 고정한다.

| crate | 용도 |
|-------|------|
| `ratatui`, `crossterm` | TUI 렌더링 / 입력 |
| `unicode-width`, `unicode-segmentation`, `unicode-normalization` | 폭, grapheme, NFC |
| `serde`, `toml` | 프로파일(키맵) 파싱 (내장 TOML) |
| `anyhow`, `thiserror` | 오류 처리 (앱 경계 / 라이브러리 경계) |
| `chrono` | 수정 시각 포맷 (로컬 타임존) |
| `libc` | 권한 문자열, 프로세스 그룹 시그널 |
| dev: `tempfile` | 파일 작업 테스트 |

`clap`은 쓰지 않는다. CLI 옵션이 4개뿐이라 수동 파싱으로 충분하다 (§7).

## 3. 모듈 구성

```
src/
├── main.rs            # CLI 파싱, 터미널 초기화/복원, 이벤트 루프 구동
├── app.rs             # AppState, update(), Effect 정의 (순수 로직 중심)
├── action.rs          # Action enum (모든 사용자 의도)
├── event.rs           # AppEvent enum (입력 + 워커 결과 통합)
├── input/
│   ├── mod.rs
│   ├── chord.rs       # KeyChord 정규화 ("ctrl+y" 파싱/표현)
│   ├── keymap.rs      # Keymap: KeyChord -> Action, Esc-prefix 처리
│   └── profile.rs     # 프로파일 로드/자동 감지 (profiles/*.toml 내장)
├── fs/
│   ├── mod.rs
│   ├── entry.rs       # Entry (파일 한 줄 정보)
│   ├── listing.rs     # 디렉터리 읽기(워커), 정렬, 숨김 필터
│   └── perm.rs        # mode -> "rwxr-xr-x"
├── ops/
│   ├── mod.rs         # Job, JobEvent, 워커 구동
│   ├── plan.rs        # 사전 스캔(개수/바이트 합계), 자기 자신 안으로 복사 검사
│   ├── copy.rs
│   ├── remove.rs
│   └── mv.rs          # rename 시도 → EXDEV 시 copy+remove
├── exec/
│   ├── mod.rs         # 실행 모드 판정 (Capture / Interactive)
│   ├── capture.rs     # 출력 캡처 실행 (워커)
│   ├── interactive.rs # alt screen 이탈 후 직접 실행 (메인 스레드)
│   └── output_log.rs  # 출력 링버퍼 (Ctrl+O 뷰어의 데이터)
├── text/
│   └── mod.rs         # 폭 계산/자르기/패딩/정규화 (NFR-01의 유일한 창구)
├── ui/
│   ├── mod.rs         # draw(frame, &AppState)
│   ├── theme.rs       # 색 상수 (MVP는 고정 1종)
│   ├── panel.rs       # 패널 위젯
│   ├── output_view.rs # Ctrl+O 출력 뷰
│   ├── cmdline.rs     # 명령줄 + 힌트 바
│   └── dialog.rs      # 확인/입력/진행/충돌/오류/도움말/팔레트
└── keytest.rs         # --keytest 진단 모드
profiles/
├── classic.toml
├── mac.toml
└── remote.toml        # include_str!로 바이너리에 내장
```

## 4. 런타임 모델 (스레딩)

```
 ┌────────────┐ crossterm::event::poll  ┌──────────────────────────┐
 │ 터미널 입력 │ ───────────────────────▶│                          │
 └────────────┘                          │   메인 스레드             │
 ┌────────────┐  mpsc::Sender<AppEvent> │   (이벤트 루프)           │──▶ 터미널 렌더링
 │ 워커 스레드 │ ───────────────────────▶│   AppState 단독 소유      │
 │ (listing,  │                          │   update() → Effects      │
 │  ops, exec)│◀── Effect 실행 ──────────│                          │
 └────────────┘                          └──────────────────────────┘
```

- **AppState는 메인 스레드만 소유**한다. 워커는 상태를 직접 건드리지 않고 `AppEvent`만 보낸다.
- 루프: `recv_timeout(≈50ms)`로 워커 이벤트를 받고, 별도로 `crossterm::event::poll(0)`으로 입력을 비운 뒤, 상태가 변했으면(dirty) 한 번 그린다. 입력용 별도 스레드를 두어 `AppEvent::Input`을 같은 채널로 보내는 구성도 허용한다 (구현 재량, 단 인터랙티브 실행 시 입력 스레드를 **반드시 멈추고** 터미널을 넘겨야 함).
- 렌더링은 dirty일 때만. ratatui의 버퍼 diff로 전송량 최소화 (NFR-02).
- 패닉 시에도 터미널이 복원되도록 panic hook에서 raw mode/alt screen 해제.

## 5. 핵심 타입 (계약)

시그니처 수준이며 필드 추가는 허용, 의미 변경은 불가.

```rust
// ---- action.rs ---------------------------------------------------------
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    // 이동
    CursorUp, CursorDown, PageUp, PageDown, CursorHome, CursorEnd,
    Enter,            // 디렉터리 진입 / 실행 / 명령줄이 있으면 명령 실행
    GoParent,         // 상위 디렉터리
    SwitchPanel,      // Tab
    SwapPanels,
    MirrorPanel,      // 반대 패널을 현재 패널 경로로 맞춤
    // 선택
    ToggleMark,       // 마크 토글 후 커서 아래로
    MarkAll, UnmarkAll, InvertMarks,
    // 파일 작업
    View, Edit, Copy, Move, Rename, MkDir, Delete,
    // 보기
    ToggleHidden, SortByName, SortBySize, SortByTime, ReverseSort, Refresh,
    // 셸
    ToggleOutput,     // Ctrl+O
    // 앱
    OpenPalette, Help, Quit,
    // 대화상자 공통(대화상자가 열려 있을 때 UI가 직접 처리, 키맵에는 노출 안 함)
}

// ---- input/chord.rs ----------------------------------------------------
/// 정규화된 키 입력. 수정자 순서는 항상 ctrl, alt, shift.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct KeyChord { pub ctrl: bool, pub alt: bool, pub shift: bool, pub key: Key }
pub enum Key { Char(char), F(u8), Up, Down, Left, Right, PageUp, PageDown,
               Home, End, Insert, Delete, Backspace, Enter, Tab, BackTab, Esc }
impl std::str::FromStr for KeyChord { /* "ctrl+y", "f5", "shift+f6", "esc" */ }

// ---- fs/entry.rs -------------------------------------------------------
pub struct Entry {
    pub name: OsString,              // 원본 (파일 조작에 사용)
    pub display: String,             // NFC 정규화 + 제어문자 치환된 표시용 이름
    pub kind: EntryKind,             // File | Dir | Symlink{ target_is_dir: bool, broken: bool } | Other
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub mode: u32,                   // unix mode
    pub is_exec: bool,
}
pub enum SortKey { Name, Size, Time }
pub struct SortSpec { pub key: SortKey, pub reverse: bool } // 디렉터리 우선은 항상 유지

// ---- app.rs ------------------------------------------------------------
pub struct PanelState {
    pub cwd: PathBuf,
    pub entries: Vec<Entry>,         // 정렬/필터 적용 후
    pub cursor: usize,
    pub scroll: usize,
    pub marked: HashSet<OsString>,   // 이름 기준 (재정렬/새로고침에 안전)
    pub sort: SortSpec,
    pub show_hidden: bool,
    pub load_gen: u64,               // 오래된 로딩 결과 무시용
    pub loading: bool,
    pub error: Option<String>,
}
pub enum ViewMode { Panels, Output }
pub struct AppState {
    pub panels: [PanelState; 2],
    pub active: usize,               // 0 | 1
    pub view: ViewMode,
    pub cmdline: CmdLine,            // text: String, cursor: usize(grapheme idx)
    pub dialog: Option<Dialog>,
    pub output: OutputLog,
    pub keymap: Keymap,
    pub job: Option<JobState>,       // 진행 중인 파일 작업(동시 1개)
    pub running: Option<RunningCmd>, // 진행 중인 캡처 명령
    pub status: Option<StatusMsg>,
    pub should_quit: bool,
    pub dirty: bool,
}

// ---- event.rs ----------------------------------------------------------
pub enum AppEvent {
    Input(crossterm::event::Event),
    DirLoaded { panel: usize, gen: u64, result: Result<Vec<Entry>, String> },
    Job(JobEvent),
    CmdOutput { id: u64, chunk: Vec<u8> },
    CmdExited { id: u64, status: Option<i32> /*signal이면 None*/, signal: Option<i32> },
    Tick,
}

// ---- app.rs: 부수효과 ---------------------------------------------------
pub enum Effect {
    LoadDir { panel: usize, path: PathBuf, gen: u64 },
    StartJob(JobSpec),
    ReplyJob(JobReply),                       // 충돌/오류 질문에 대한 사용자 응답
    CancelJob,
    RunCapture { id: u64, cmdline: String, cwd: PathBuf },
    RunInteractive { cmdline: String, cwd: PathBuf, pause_after: bool },
    KillCmd { id: u64 },
    OpenEditor(PathBuf),                      // $EDITOR, 없으면 vi
    OpenPager(PathBuf),                       // $PAGER, 없으면 less
    Quit,
}

pub fn update(state: &mut AppState, ev: AppEvent) -> Vec<Effect>;
```

## 6. 데이터 흐름 예시

**디렉터리 진입**: `Enter` → `Action::Enter` → update: 커서가 디렉터리 → `panel.loading=true; load_gen+=1` → `Effect::LoadDir{gen}` → 워커가 읽고 정렬 → `DirLoaded{gen}` → gen이 현재와 같을 때만 적용(다르면 폐기) → dirty → 재렌더링.
커서 복원: 상위로 나갈 때는 방금 있던 디렉터리 이름에 커서를 놓는다.

**복사(F5)**: `Copy` → 마크 또는 커서 항목 수집 → 대상 입력 대화상자(기본값: 반대 패널 cwd) → 확인 → `StartJob` → 워커가 `plan` 후 진행 `JobEvent::Progress` 송신 → 충돌 시 `JobEvent::AskConflict` 후 응답 대기 → 완료 시 `JobEvent::Done` → 양쪽 패널 새로고침.

## 7. CLI

```
sel [PATH_LEFT [PATH_RIGHT]]
    --keys <classic|mac|remote>   키 프로파일 지정 (미지정 시 자동 감지)
    --keytest                     키 입력 진단 모드
    --ambiguous-wide              East Asian Ambiguous 문자를 2셀로 계산
    -h, --help   -V, --version
```

- 경로 미지정 시 좌: 현재 디렉터리, 우: 홈 디렉터리 (홈이 없으면 현재 디렉터리).
- 종료 시 마지막 cwd를 셸에 되돌려주는 기능(shell wrapper)은 MVP 제외 (Phase 2 검토 항목으로 기록만).

## 8. 설정/상태 파일

MVP는 **사용자 설정 파일을 읽지 않는다** (FR-12는 Phase 2). 프로파일은 바이너리 내장 TOML만 사용하되, 파서는 Phase 2에서 사용자 파일을 같은 포맷으로 읽을 수 있도록 `Keymap::from_toml(&str)` 형태로 작성한다.

## 9. 요구사항 추적

| 요구사항 | 담당 모듈/문서 |
|----------|----------------|
| FR-01, 02, 03 | `fs`, `ui/panel`, `app` — 03-ui-layout |
| FR-04 | `ops` — 04-operations §1~3 |
| FR-05, 06 | `exec` — 04-operations §4~6 |
| FR-07, 08 | `input`, `profiles/` — 02-keybindings |
| NFR-01 | `text` — 03-ui-layout §2 |
| NFR-02 | 런타임 모델 §4, `ops`, `fs/listing` |
| NFR-03 | `input/profile`, `keytest` — 02-keybindings |
| NFR-05 | `ops` 확인/충돌 절차 — 04-operations |
