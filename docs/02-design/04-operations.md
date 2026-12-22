# 04. 파일 작업 · 명령 실행 · Ctrl+O 상세 설계 (FR-04, 05, 06, NFR-05)

- 상태: **승인됨 (2026-12-21)**
- 결정 반영: Ctrl+O는 **A+B 혼합** (Q1), 뷰어/편집기는 `$EDITOR`/`$PAGER` 연동만 (Q5), 휴지통 없음 (Q6), 다중 선택 포함 (Q7)

---

## 1. 대상 항목 결정 규칙

작업 대상 = 활성 패널에서 **마크된 항목이 있으면 그 전부**, 없으면 **커서 항목 하나**. 커서가 `..`이면 작업 불가(상태줄에 "상위 디렉터리 항목에는 사용할 수 없습니다"). 대상 디렉터리(Copy/Move) 기본값 = 반대 패널의 cwd.

## 2. 작업 모델

```rust
pub enum JobKind { Copy, Move, Delete }
pub struct JobSpec {
    pub kind: JobKind,
    pub sources: Vec<PathBuf>,          // 절대 경로
    pub dest: Option<PathBuf>,          // Copy/Move: 대상 디렉터리 (단일 항목 + 경로가 존재하지 않는 이름이면 "새 이름"으로 해석)
}
pub enum JobEvent {
    Planned  { files: u64, dirs: u64, bytes: u64 },
    Progress { done_files: u64, done_bytes: u64, current: PathBuf },
    AskConflict { src: PathBuf, dst: PathBuf, src_meta: MetaBrief, dst_meta: MetaBrief },
    AskError    { path: PathBuf, error: String },
    Done  { summary: JobSummary },       // 성공/건너뜀/실패 개수
    Cancelled { summary: JobSummary },
}
pub enum JobReply {
    Overwrite, OverwriteAll, Skip, SkipAll, Rename(OsString), Cancel,   // 충돌
    Retry, SkipError, SkipAllErrors, Abort,                               // 오류
}
```

- 작업은 **동시에 1개**만 실행한다 (UI 단순화). 진행 중 새 작업 시도 시 "작업이 진행 중입니다" 메시지.
- 워커는 `Arc<AtomicBool>` 취소 플래그를 파일 단위·청크(1 MiB) 단위로 확인한다.
- 질문(`AskConflict`/`AskError`)을 보낸 뒤 워커는 응답 채널에서 **블로킹 대기**하고, UI는 대화상자를 띄운다.
- 작업 완료/취소 후 영향받은 패널(양쪽)을 새로고침하고, 커서는 가능하면 같은 이름 위로 복원한다.

### 2.1 사전 스캔 (`plan`)

실제 작업 전에 원본 트리를 순회해 파일/디렉터리 수와 총 바이트를 계산하고 `Planned`로 보고한다 (진행률 분모). 심볼릭 링크는 **따라가지 않는다**. 스캔 중에도 취소 가능. 읽기 불가 항목은 `AskError`.

### 2.2 안전 검사 (실행 전, 위반 시 즉시 오류 대화상자)

1. **자기 자신/하위로 복사·이동 금지**: `dest`(정규화)가 어떤 `source` 디렉터리의 자기 자신이거나 하위이면 거부 ("디렉터리를 자기 자신 안으로 복사할 수 없습니다").
2. 원본과 대상이 같은 파일(`dev`+`ino` 동일)이면 거부.
3. 대상 디렉터리가 존재하지 않거나 디렉터리가 아니면 거부 (단일 항목 새 이름 지정 케이스 제외).
4. 파일명에 `/` 또는 NUL 포함 입력 거부 (Rename/MkDir).

## 3. 작업별 동작

### 3.1 Copy (F5 / 대상 입력 대화상자 → 확인)

- 일반 파일: 대상 디렉터리에 같은 이름으로 복사. **임시 파일**(`.<이름>.sel-part`)에 쓴 뒤 `rename`으로 완성 (중간 실패 시 반쪽 파일이 대상에 남지 않도록). 실패/취소 시 임시 파일 삭제.
- 메타데이터: 권한(mode)과 수정 시각을 보존. 소유자는 보존하지 않음.
- 디렉터리: 재귀 복사. 디렉터리 권한은 **내용 복사 후** 설정 (읽기 전용 디렉터리 복사 실패 방지).
- 심볼릭 링크: **링크 자체를 복사** (대상 내용을 복사하지 않음).
- 특수 파일(소켓, FIFO, 장치): 건너뛰고 요약에 "건너뜀"으로 집계 (오류 아님).
- 충돌(대상 존재): `AskConflict`. 디렉터리 vs 디렉터리 충돌은 **병합**(내용 단위로 계속 충돌 검사). 파일 vs 디렉터리 등 종류가 다르면 덮어쓰기 불가 → 오류로 처리.
- `OverwriteAll`/`SkipAll`은 해당 작업 동안 유지.

### 3.2 Move (F6)

- 대화상자 대상 입력값 해석:
  - 기존 디렉터리 → 그 안으로 이동.
  - 존재하지 않는 경로이고 **원본이 1개**면 → 그 경로로 **이동 + 이름 변경**.
  - 원본이 2개 이상인데 대상이 존재하지 않으면 거부.
- 같은 파일시스템이면 `fs::rename`. `EXDEV`(교차 장치)이면 **Copy 수행 → 성공한 항목만 원본 삭제**. 복사 중 실패한 항목은 원본을 절대 지우지 않는다.
- 충돌 처리는 Copy와 동일.

### 3.3 Rename (제자리 이름 변경)

- Input 대화상자에 현재 이름(NFC 아닌 **원본 이름 그대로**를 편집 가능한 문자열로 변환)을 채워 편집. 비 UTF-8 이름이면 lossy 변환 대신 **거부**하고 "이 이름은 UTF-8이 아니어서 Move로 이름을 바꾸세요" 안내 (원본 바이트 보존 문제).
- 대상 이름이 이미 존재하면 덮어쓰지 않고 오류 (Rename은 충돌 질문 없음).
- 동일 이름이면 아무 일도 하지 않음. 성공 후 커서를 새 이름으로 이동.

### 3.4 MkDir (F7)

- Input 대화상자. 단일 이름 외에 `a/b/c` 형태는 **중간 디렉터리도 생성**(`create_dir_all`). 이미 있으면 오류. 성공 후 커서를 새 디렉터리로 이동 (`a/b/c`면 최상위 `a`).

### 3.5 Delete (F8) — 파괴적 작업 (NFR-05)

- Confirm 대화상자: `N개 항목을 삭제하시겠습니까?` + 처음 몇 개 이름(최대 5개, 한글 폭 맞춤), 디렉터리가 포함되면 "하위 항목까지 모두 삭제됩니다" 경고. **기본 포커스는 `아니오`**.
- 휴지통 없음(Q6) — 영구 삭제임을 문구에 명시.
- 심볼릭 링크는 링크만 삭제 (대상 비추적). 디렉터리는 깊이 우선 후위 삭제. 읽기 전용 파일/디렉터리는 오류 대화상자(`재시도/건너뛰기/중단`)로 처리 — 자동으로 권한을 바꾸지 않는다.
- 비어있지 않은 디렉터리 삭제는 Confirm을 한 번 더 요구하지 않는다(첫 Confirm에 경고 포함).

## 4. 명령 실행 (FR-05, FR-06)

### 4.1 실행 모드 판정

명령줄에서 `Enter`, 또는 파일 위에서 `Enter`(실행 파일), `View`, `Edit`로 외부 프로세스를 띄운다. 모드는 두 가지다.

| 모드 | 방식 | 언제 |
|------|------|------|
| **Capture (B)** | stdout+stderr를 파이프로 받아 `OutputLog`에 누적. stdin은 `/dev/null`. | 기본값 |
| **Interactive (A)** | TUI를 일시 중단(raw off, alt screen 해제)하고 자식에게 터미널을 직접 넘김. 종료 후 복귀. | 아래 조건 중 하나 |

Interactive 조건 (우선순위 순):
1. 명령줄이 `!`로 시작 (`!`는 제거 후 실행) — **사용자 명시 강제**. 출력이 터미널로 직접 나가 복귀 시 사라지므로 **`pause_after = true`** (M6 검토 G1에서 확정).
2. 명령의 첫 단어(경로 제외 basename)가 **대화형 목록**에 있음: `vi vim nvim nano emacs less more most man top htop btop ssh sftp tmux screen mc sel python python3 node irb ipython psql mysql sqlite3 fzf watch`. (REPL 계열 `python python3 node irb ipython psql mysql sqlite3`은 **인자 없이 단독 입력했을 때만** 대화형이고, `python3 -c ...`, `python3 script.py`처럼 인자가 있으면 Capture로 실행한다 — M6 검토 G1에서 확정. 그 외 목록은 인자와 무관하게 대화형. MVP에서는 목록 고정, Phase 2에서 설정 가능.)
3. `View`/`Edit` 액션 (`$PAGER`/`$EDITOR`).
4. 실행 권한이 있는 파일 위에서 `Enter` (프로그램을 직접 실행) — 이 경우 **종료 후 `Enter를 누르면 돌아갑니다` 프롬프트**를 보여준다 (`pause_after = true`). 출력이 곧바로 지워지는 것을 막기 위함.

### 4.2 셸 해석

- 명령줄 전체를 `$SHELL -c "<line>"` (없으면 `/bin/sh -c`)로 실행. cwd = 활성 패널의 cwd.
- **`cd` 내장 처리**: 명령줄이 `cd` 단독이거나 `cd <인자 하나>`이고 셸 메타문자(`& | ; < > ( ) $ ` + "`" + ` \ *` 및 개행)가 없을 때만 프로세스를 띄우지 않고 앱이 직접 처리한다. `cd a && ls`처럼 메타문자가 있으면 셸에 위임한다(이때 `cd`는 패널 위치에 영향이 없음, M6 검토 G2에서 확정). `cd`(홈), `cd -`(직전), `cd ~/x`, `cd <상대/절대 경로>`. 존재하지 않으면 상태줄 오류. 활성 패널 이동 후 명령줄 비움.
- 명령줄이 비어 있고 `Enter`: 커서 항목 처리(디렉터리면 진입, 실행 파일이면 4.1-4, 일반 파일이면 `$PAGER`가 아니라 **아무 동작 없음 + 힌트** — 뷰는 `View`로 명시).

### 4.3 Capture 실행 상세 (워커)

1. 자식을 **새 프로세스 그룹**으로 실행 (`pre_exec` + `setpgid(0,0)`) — 취소 시 하위 프로세스까지 종료하기 위함.
2. stdout/stderr를 **각각 리더 스레드**가 읽어 `AppEvent::CmdOutput{id, chunk}`로 전송. 하나의 파이프로 합치려면 `dup2`로 같은 파이프를 쓰게 해 **출력 순서를 보존**한다(권장: `os_pipe` 대신 `libc::pipe`/`Stdio::from(File)` 로 stderr를 stdout 파이프에 복제).
3. 종료 시 `CmdExited{id, status, signal}` 전송.
4. `Ctrl+C`(실행 중일 때): `SIGINT`를 프로세스 그룹에 전송, 2초 후에도 살아있으면 `SIGTERM`, 다시 2초 후 `SIGKILL`. 앱 종료(`Quit`) 시 실행 중이면 확인 후 동일하게 정리.
5. 동시에 캡처 명령은 **1개**만. 실행 중 새 명령 입력 시 "명령이 실행 중입니다 (Ctrl+C로 중단)".
6. 환경: 부모 환경 상속 + `TERM`은 유지, `COLUMNS`/`LINES`는 출력 뷰의 크기로 설정.
7. 명령이 TTY가 아님을 감지해 색을 끄는 경우가 일반적이므로 색 표시는 요구하지 않는다 (MVP에서 ANSI 제거).

### 4.4 Interactive 실행 상세 (메인 스레드)

```
1. 입력 이벤트 소스(입력 스레드/poll)를 정지
2. terminal.leave: disable_raw_mode → LeaveAlternateScreen → 커서 표시 (필요 시 마우스 캡처 해제)
3. Command::new($SHELL).arg("-c").arg(line).current_dir(cwd) .status()   // 상속 stdio
4. pause_after 이면 "Press Enter to return" 프롬프트 후 Enter 대기
5. terminal.enter: EnableRawMode → EnterAlternateScreen → 전체 다시 그리기(terminal.clear())
6. 입력 이벤트 소스 재개, 양쪽 패널 새로고침
```

- 이 모드에서는 출력이 `OutputLog`에 **들어가지 않는다** (터미널로 직접 감). Ctrl+O 뷰에는 `[대화형 실행: <명령> (종료 코드 N)]` 한 줄만 기록한다.
- 시그널(SIGINT 등)은 자식이 터미널 포그라운드에서 직접 받으므로 앱은 별도 처리 불필요. 단, 자식 실행 동안 앱은 SIGINT를 무시하도록 설정(복귀 후 원복)해 앱이 같이 죽지 않게 한다.
- 자식이 어떤 상태로 끝나든(패닉/시그널 포함) **반드시 5번을 수행**한다 (`defer`/Drop 가드).

### 4.5 View / Edit

- `Edit`: `$VISUAL` → `$EDITOR` → `vi` 순으로 선택. `Interactive`, pause 없음. 디렉터리 위에서는 동작하지 않음.
- `View`: `$PAGER` → `less` 순. 디렉터리 위에서는 동작하지 않음. 파일이 바이너리여도 그대로 pager에 넘긴다.
- 파일명이 공백/특수문자를 포함해도 안전하도록 `$SHELL -c`에 문자열로 합치지 않고 **인자로 직접 전달**(`Command::new(editor).arg(path)`). `$EDITOR`에 인자가 포함된 경우(`code -w`)는 공백 기준 `shell-words` 방식 분리 — MVP는 단순 공백 분리 허용.

## 5. Ctrl+O 동작 (FR-06)

```
          ┌────────── Ctrl+O ──────────┐
          ▼                            │
   ViewMode::Panels  ◀──────────▶  ViewMode::Output
```

| 상황 | 동작 |
|------|------|
| Panels에서 `Ctrl+O` | Output 뷰로 전환 (로그가 비었으면 안내 문구) |
| Output에서 `Ctrl+O` 또는 `Esc`(명령줄 비었을 때) | Panels로 복귀, 패널 새로고침 |
| Capture 명령 시작 | **자동으로 Output 뷰로 전환** (결과를 바로 본다). 종료 후에도 Output 뷰 유지 → 사용자가 `Ctrl+O`로 복귀 |
| Interactive 명령 종료 후 | 복귀하면 Panels 유지 (이전 `ViewMode` 그대로) |
| Output 뷰에서 명령 입력/실행 | 그대로 가능 (명령줄 유지). `cd`는 활성 패널에 적용되고 뷰는 유지 |

### 5.1 OutputLog

```rust
pub struct OutputLog {
    lines: VecDeque<String>,     // 이미 sanitize/탭 확장된 논리 줄
    partial: String,             // 개행 전까지의 미완성 줄
    max_lines: usize,            // 10_000
    max_bytes: usize,            // 8 MiB (초과 시 오래된 줄부터 제거)
    pub last_cmd: Option<String>,
    pub state: CmdState,         // Running | Exited(i32) | Signaled(i32) | None
    pub scroll: usize, pub follow: bool,
}
impl OutputLog {
    pub fn push_bytes(&mut self, chunk: &[u8]); // UTF-8 경계 걸친 바이트는 다음 청크와 합쳐 디코딩, 잘못된 바이트는 U+FFFD
    pub fn begin_command(&mut self, cmd: &str);  // 구분선 `$ <cmd>` 추가
    pub fn visual_lines(&self, width: usize) -> Vec<String>; // text::wrap 사용
}
```

- 여러 명령의 출력이 **이어서 누적**된다 (각 명령 앞에 `$ <명령>` 줄). 사용자가 `Ctrl+O` 뷰에서 이전 출력까지 스크롤해 볼 수 있다.
- UTF-8 경계 처리: 청크가 한글의 중간 바이트에서 끊겨도 깨지지 않아야 한다 (NFR-01). 테스트 필수.
- ANSI 처리: CSI(`ESC [ ... final`), OSC(`ESC ] ... BEL/ST`) 시퀀스를 상태 기계로 제거. `\r\n`→`\n`, 단독 `\r`은 현재 줄 덮어쓰기(진행률 표시 줄이 한 줄로 보이게).

## 6. 오류 처리 정책

| 상황 | 처리 |
|------|------|
| 디렉터리 읽기 실패(권한 등) | 패널 유지 + 상태줄/패널 안에 오류 표시, 이전 목록 보존. 진입 실패 시 이동하지 않음 |
| 파일 작업 중 항목 실패 | `AskError` (재시도/건너뛰기/모두 건너뛰기/중단). 요약에 실패 항목 개수 |
| 명령 실행 실패(spawn 오류) | Output 뷰에 오류 한 줄 + 상태줄 |
| 터미널 크기 변경 | `Resize` 이벤트에서 재렌더, 스크롤/커서 보정 |
| 패닉 | hook이 터미널을 복원한 뒤 메시지 출력 |

## 7. 수용 기준 (테스트)

파일 작업은 `tempfile`로 실제 디렉터리를 만들어 통합 테스트한다.

1. 마크 3개 복사: 파일/하위 디렉터리/심볼릭 링크 구조가 보존되고 링크는 링크로 복사된다.
2. 복사 중 취소 → 대상에 `.sel-part` 임시 파일이 남지 않는다.
3. 디렉터리를 자기 하위로 복사/이동 시도 → 거부된다.
4. 충돌 시 `Overwrite`, `Skip`, `OverwriteAll`, `SkipAll`, `Cancel`이 각각 기대대로 동작한다.
5. 이동: 같은 FS는 `rename`, 교차 FS(EXDEV 시뮬레이션 가능하면)는 복사+삭제이며 복사 실패 시 원본이 남는다.
6. 삭제: 심볼릭 링크 삭제가 대상 파일을 지우지 않는다. 기본 포커스가 `아니오`다.
7. 파일명에 한글·공백·`'`·`$`가 있어도 Edit/View/복사/삭제가 정상 동작한다 (셸 인젝션 없음).
8. `echo 한글` 캡처 → `Ctrl+O` 뷰에 `한글`이 정상 표시. 청크가 한글 중간에서 끊겨도 깨지지 않는다.
9. `sleep 10` 실행 중 `Ctrl+C` → 프로세스 그룹이 종료되고 UI가 즉시 응답한다.
10. `vim` 등 Interactive 실행 후 복귀 시 화면이 정상 복원되고 raw mode가 유지된다.
11. 출력이 8 MiB / 10,000줄을 넘으면 오래된 줄부터 제거되고 메모리가 한정된다.
12. `cd ~/존재하지않는경로` → 오류 메시지, 패널 위치 불변.
