# sel 사용자 매뉴얼

[English](user-manual.md) | [한국어](user-manual.ko.md) · [README로 돌아가기](../README.ko.md)

**sel — Shell Explorer & Launcher**의 모든 기능, 단축키, 설정 방법과 활용 팁을 정리한 매뉴얼입니다.

## 목차

1. [설치 및 업데이트](#설치-및-업데이트)
2. [명령줄 옵션](#명령줄-옵션)
3. [탐색, 선택 및 마우스 조작](#탐색-선택-및-마우스-조작)
4. [키 프로파일](#키-프로파일)
5. [설정 파일](#설정-파일)
6. [테마와 내장 뷰어](#테마와-내장-뷰어)
7. [빠른 필터와 재귀 검색](#빠른-필터와-재귀-검색)
8. [명령 실행, 출력 화면 및 히스토리](#명령-실행-출력-화면-및-히스토리)
9. [압축 파일 탐색](#압축-파일-탐색)
10. [원격 SFTP (즐겨찾기 · 최근 접속)](#원격-sftp-즐겨찾기--최근-접속)
11. [서브셸 및 화면 오버레이](#서브셸-및-화면-오버레이)

---

## 설치 및 업데이트

### 원격 한 줄 설치 (권장)

Rust나 빌드 도구 없이 GitHub Releases에서 현재 OS/아키텍처(`Linux x86_64/aarch64`, `macOS arm64/x86_64`) 바이너리를 받아 SHA-256 검증 후 설치합니다.

```sh
curl -fsSL https://raw.githubusercontent.com/seraph92/sel/main/install.sh | bash
```

- `root`이거나 `/usr/local/bin`에 쓰기 권한(또는 `sudo`)이 있으면 `/usr/local/bin`에 설치합니다.
- 일반 사용자는 `~/.local/bin`에 설치하고, `PATH`에 없으면 `~/.profile`에 `export PATH="$HOME/.local/bin:$PATH"`를 중복 없이 추가합니다.
- 로컬 클론 내부에서 `./install.sh`를 실행하면 `cargo build --release --locked`로 소스 빌드합니다.
- 인자(`./install.sh /원하는/경로`)나 `SEL_INSTALL_DIR` 환경변수로 설치 경로를 지정할 수 있습니다.

### 자체 업데이트 및 롤백

```sh
sel update            # 최신 릴리즈 확인 후 업데이트
sel update --check    # 업데이트 가능 여부만 확인
sel update --list     # GitHub에 게시된 릴리즈 버전 목록 출력 (-l)
sel update v0.2.0     # 특정 과거/지정 버전으로 교체 및 롤백
sel update --force    # 동일 버전이어도 강제 재설치
```

대화형 TUI 시작 시 백그라운드에서 짧은 타임아웃(`--connect-timeout 2 --max-time 4`)으로 최신 버전을 조회합니다. 오프라인 환경에서도 실행이 지연되지 않으며, 새 버전이 있으면 확인 모달에서 승인 즉시 다운로드·SHA-256 검증·교체 후 같은 터미널에서 `exec()`로 재시작합니다.

### 소스 빌드

Rust 2024 에디션 지원 툴체인이 필요합니다.

```sh
cargo build --release --locked
cargo install --path . --locked
```

---

## 명령줄 옵션

`sel [옵션] [왼쪽경로 [오른쪽경로]]`

| 옵션 | 설명 |
|---|---|
| `update [--check\|--list\|-l\|--force\|<VERSION>]` | 자체 업데이트 및 특정 버전 교체/롤백 |
| `--keys <프로파일>` | `classic`, `mac`, `remote`, `remote-win`, `remote-mac` 지정 |
| `--lang ko\|en` | UI 언어 지정 (`SEL_LANGUAGE` 또는 `[general] language`) |
| `--theme <이름>` | 테마 지정 (`SEL_THEME` 또는 `[general] theme`) |
| `--config <경로>` | 설정 파일 지정 |
| `--check-config` | 설정 검사 후 경고·오류 출력 |
| `--init-config` | 주석이 달린 설정 예제 파일 생성 |
| `--cwd-file <경로>` | 정상 종료 시 활성 패널 경로를 파일에 기록 (`SEL_CWD_FILE`) |
| `--keytest` | 수신 키 이벤트와 터미널 환경 진단 |
| `--keytest --check <프로파일>` | 프로파일 고유 키가 호스트를 거쳐 도달하는지 점검 |
| `--ambiguous-wide` | 동아시아 모호폭 문자를 2셀로 표시 |
| `-h`, `--help` | 도움말 |
| `-V`, `--version` | 버전 |

---

## 탐색, 선택 및 마우스 조작

### 키보드 탐색

- `Tab`으로 좌우 패널을 전환하고 `↑↓`, `PageUp`·`PageDown`, `Home`·`End`로 이동합니다.
- 빈 명령줄에서 `Enter`로 디렉터리 진입, 압축 파일 열기, 실행 파일 실행을 수행합니다.
- `Ctrl+PgUp` 또는 `..`에서 `Enter`로 상위 디렉터리로 이동합니다.
- `Backspace`는 명령줄 텍스트만 지우며 경로를 바꾸지 않습니다.
- **`Alt+Enter`**(`classic`) / **`Ctrl+_`**(`mac`, `remote`, `remote-mac`): 선택한(또는 커서) 폴더·파일 이름을 셸 안전 형식으로 명령줄에 넣습니다.

### 선택(마크)

- `Insert` (또는 `Ctrl+T` / `Ctrl+S`)로 커서 항목을 선택하고 다음 줄로 이동합니다.
- **`+`**: 기본값 `*`인 **패턴 선택 대화상자**를 엽니다. 바로 `Enter`면 전체 선택, `*.rs`·초성·부분 문자열 입력 후 `Enter`면 일치 항목만 선택합니다.
- **`-`**: 기본값 `*`인 **패턴 해제 대화상자**를 엽니다. 바로 `Enter`면 숨겨진 선택까지 전체 해제합니다.
- **`*`**: 표시 목록 기준으로 선택을 반전합니다.
- **삭제는 영구적입니다.** 삭제 확인의 기본값은 ‘아니오’입니다.

### 마우스 지원

- **좌클릭**: 패널 포커스 전환 + 클릭 항목으로 커서 이동
- **더블클릭** (400ms 이내): 폴더 진입 / 압축 열기 / 실행
- **우클릭**: 해당 항목으로 이동 후 선택(마크) 토글
- **휠 위/아래**: 커서가 올라간 패널(또는 출력 화면)을 3줄씩 스크롤
- **하단 기능키 바**: `1`~`10` 슬롯 클릭 시 해당 액션 실행
- **대화상자**: `[예]`/`[아니오]`, `Enter 확인`/`Esc 취소`, 충돌·오류 번호 버튼, 도움말·팔레트 목록 클릭 및 휠 스크롤 지원

> 터미널 텍스트를 드래그해 복사하려면 `Shift+드래그`(macOS Terminal은 `Option+드래그`/`Fn+드래그`)를 사용하세요.

---

## 키 프로파일

우선순위: `--keys` → `SEL_KEYS` → 설정 `[general] keys` → 자동 감지.

| 프로파일 | 권장 환경 |
|---|---|
| `classic` | 일반 Linux·SSH (NC/MC 호환, `Alt+C` 연결, `Alt+D` 끊기, `Alt+Enter` 이름 넣기) |
| `mac` | macOS 터미널 (Fn·Option 설정 불필요) |
| `remote` | VS Code·JetBrains 원격 터미널 |
| `remote-mac` | macOS 클라이언트 + Antigravity Remote |
| `remote-win` | Windows 클라이언트 + Antigravity Remote (Ctrl+문자 미사용) |

실행 중에는 팔레트(`F9` / `Ctrl+P` / `Ctrl+G` / `Esc 9`) → `키 프로파일 변경`에서 프로파일과 언어를 바꿀 수 있습니다. 모든 프로파일에서 `Esc` 후 800ms 이내 숫자(`Esc 1` 도움말, `Esc 5` 복사, `Esc 9` 팔레트, `Esc 0` 종료 등)로 `classic` 기능키를 호출할 수 있습니다.

---

## 설정 파일

탐색 순서: `--config` → `SEL_CONFIG` → `$XDG_CONFIG_HOME/sel/config.toml` → `~/.config/sel/config.toml`.

`sel --init-config`로 예제 파일을 생성하고 `sel --check-config`로 검사할 수 있습니다.

```toml
[general]
keys = "classic"              # classic | mac | remote | remote-win | remote-mac
language = "ko"               # ko | en
theme = "default"             # default | mono | light | 프리셋 또는 [theme.이름]
ambiguous_wide = false

[keys]                        # 프로파일 위 덮어쓰기: "키" = "액션" | "none"
"ctrl+enter" = "insert_name"

[keys_when_cmdline_empty]
"m" = "toggle_mark"

[commands]
interactive = ["glow", "k9s"]
interactive_remove = ["watch"]
force_color = true

[search]
exclude_dirs = [".git", "node_modules", "target"]
max_results = 10000
content_max_bytes = 8388608

[history]
persist = true
max_entries = 1000

[archive]
max_entries = 200000
max_extract_bytes = 8589934592
max_file_bytes = 4294967296
view_max_bytes = 67108864
name_encoding = "auto"        # auto | utf8 | cp949

[remote]
connect_timeout_secs = 10
request_timeout_secs = 30
read_chunk_kib = 32
inflight = 8
max_entries = 200000
edit_max_bytes = 16777216
interactive_auth = false

[subshell]
shell = ""
cd_on_enter = true
sync_cwd = true
buffer_kib = 1024
```

---

## 테마와 내장 뷰어

- `default`, `mono`, `light`와 내장 프리셋 테마를 설정/팔레트에서 미리 보고 저장할 수 있습니다.
- `NO_COLOR` 또는 `TERM=dumb`이면 자동으로 무색 모드(`mono`)로 동작합니다.
- `보기`(`F3` / `Ctrl+V` / `Esc 3`)는 인코딩 감지, 구문 강조, 검색을 지원하는 내장 뷰어로 열리며 압축/원격 임시 파일은 자동 정리됩니다.

---

## 빠른 필터와 재귀 검색

- **빠른 필터** (`classic` `Ctrl+S`, `mac`/`remote` `Ctrl+D`, `remote-win` `=`): 활성 패널 목록을 즉시 좁힙니다.
- **재귀 찾기** (`Ctrl+F` / `F2` / `Esc 2`): 하위 디렉터리의 파일 이름·내용을 비동기로 검색하며 질의 변경 시 이전 검색을 취소합니다.
- 질의 문법 (공백 구분 AND):
  - `보고` — 부분 문자열 (한글 NFC·NFD 모두 일치)
  - `ㅂㄱㅅ` — 초성 검색 (`보고서`, `분기보고서`)
  - `*.rs`, `a?c` — 글롭
  - `!초안` — 부정 제외
  - 대문자 포함 시 대소문자 구분

---

## 명령 실행, 출력 화면 및 히스토리

- 하단 명령줄에 입력하고 `Enter`를 누르면 활성 로컬 경로에서 실행하고 **출력 화면**으로 전환합니다.
- 출력 화면에서는 ANSI SGR 색 표시와 스크롤(`↑↓`, `PageUp`·`PageDown`, `Home`·`End`, 마우스 휠)을 지원합니다.
- 명령줄이 비어 있을 때 **`Enter`**, **`Esc`**, 또는 **`Ctrl+O`**로 패널 화면으로 복귀합니다. (전환 시 화면 잔상 방지를 위해 버퍼를 초기화합니다.)
- `!ls`처럼 `!` 접두를 붙이면 대화형 실행 후 `Enter`를 대기합니다.
- 내장 `cd`는 `cd`, `cd -`, `cd ~/문서`, `cd "한글 폴더"`, `cd sftp://user@host/경로`를 지원합니다.
- **히스토리** (`Alt+H` classic / `Ctrl+T` mac / `Ctrl+X` remote): `$XDG_STATE_HOME/sel/history`(0600)에 저장하며 공백으로 시작한 명령은 기록하지 않습니다.

### 종료 시 경로 전달 (`--cwd-file`)

```sh
sel() {
  local tmp; tmp="$(mktemp)" || return
  command sel --cwd-file "$tmp" "$@"
  if [ -s "$tmp" ]; then local d; d="$(cat "$tmp")"; [ -d "$d" ] && [ "$d" != "$PWD" ] && cd -- "$d"; fi
  rm -f -- "$tmp"
}
```

---

## 압축 파일 탐색

지원 압축 파일에서 `Enter`를 누르면 읽기 전용 디렉터리처럼 탐색하고 반대 패널에 복사해 해제합니다.

| 형식 | 확장자 | 필요한 명령 |
|---|---|---|
| zip, jar | `.zip` `.jar` | 없음(내장) |
| tar, tar+gzip | `.tar` `.tar.gz` `.tgz` | 없음(내장) |
| tar+bzip2 | `.tar.bz2` `.tbz2` `.tbz` | `bzip2` |
| tar+xz | `.tar.xz` `.txz` | `xz` |
| tar+zstd | `.tar.zst` `.tzst` | `zstd` |
| 7z, rar | `.7z` `.rar` | `7z` (`7za` / `7zz`) |

경로 탐색 공격 차단, 심볼릭 링크 건너뛰기, 압축 폭탄 상한, 비UTF-8 한글 압축 이름 CP949 자동 복원(`name_encoding = "auto"`)을 지원합니다.

---

## 원격 SFTP (즐겨찾기 · 최근 접속)

시스템 OpenSSH(`ssh`)를 사용하며 `~/.ssh/config`, 에이전트, `known_hosts`를 그대로 재사용합니다.

### 연결 열기 / 끊기

- `classic`: **`Alt+C`** 연결 · **`Alt+D`** 연결 끊기
- `remote-win`: **`@`** 연결
- 모든 프로파일: 팔레트에서 `연결` / `연결 끊기`, 또는 명령줄에서 `cd sftp://user@host[:포트][/경로]`

### 즐겨찾기 및 최근 접속 관리

연결 대화상자 안에서:

- **`[★]` 즐겨찾기**와 **`[최근]` 최근 접속 목록**이 함께 표시됩니다(중복 자동 제거).
- **접속에 성공한 경우에만** `$XDG_STATE_HOME/sel/recent_hosts`(0600, 최대 20개)에 저장됩니다.
- **`Enter`**: 선택한 항목 또는 입력한 주소로 접속
- **`Alt+B`**: 최근 접속 항목 또는 입력 주소를 즐겨찾기에 추가 (`config.toml` 자동 저장)
- **`Alt+R`**: 선택한 즐겨찾기 이름 변경 (`Enter` 저장, `Esc` 취소)
- **`Delete`**: 선택한 최근 접속 또는 즐겨찾기 삭제 (파일에서도 제거)

SSH 키 파일(`identity`)이나 대화형 인증(`interactive`) 등 세부 옵션은 `config.toml`에 직접 설정합니다.

```toml
[[remote.bookmarks]]
name = "개발 서버"
target = "dev@example.com:2222"
path = "/srv/app"
identity = "~/.ssh/id_ed25519"
interactive = false
```

---

## 서브셸 및 화면 오버레이

- **`Ctrl+]`**: 터미널의 일반 화면에서 진짜 셸(PTY)을 엽니다. 다시 `Ctrl+]`를 누르면 패널로 돌아오며(Linux에서 cwd 자동 동기화), 셸 상태는 유지됩니다.
- **`Ctrl+\`**: 패널 화면 위에 서브셸의 현재 화면을 읽기 전용으로 겹쳐 봅니다. 아무 키나 누르면 닫히고, `Ctrl+]`를 누르면 서브셸로 바로 전환합니다.
