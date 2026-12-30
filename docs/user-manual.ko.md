# sel 사용자 매뉴얼 (v1.0.0)

[English](user-manual.md) | [한국어](user-manual.ko.md) · [README로 돌아가기](../README.ko.md) · [Windows 안내](windows.md) · [릴리즈 노트](releases/v1.0.0.md)

**sel — Shell Explorer & Launcher**(`v1.0.0`)의 모든 기능, 단축키, 설정 방법과 활용 팁을 정리한 매뉴얼입니다.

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
12. [미리보기](#미리보기)
13. [이동 기록과 로컬 즐겨찾기](#이동-기록과-로컬-즐겨찾기)
14. [탭 및 일괄 이름 변경](#탭-및-일괄-이름-변경)
15. [백그라운드 전송과 SSH 설정](#백그라운드-전송과-ssh-설정)
16. [폴더 비교와 선택 동기화](#폴더-비교와-선택-동기화)
17. [Git과 디스크 사용량](#git과-디스크-사용량)
18. [확장 도구 사용법](#확장-도구-사용법)

---

## 설치 및 업데이트

### 원격 한 줄 설치 (Linux · macOS)

Rust나 빌드 도구 없이 GitHub Releases에서 현재 OS/아키텍처(`Linux x86_64/aarch64`, `macOS arm64/x86_64`) 바이너리를 받아 SHA-256 검증 후 설치합니다.

```sh
curl -fsSL https://raw.githubusercontent.com/seraph92/sel/main/install.sh | bash
```

- `root`이거나 `/usr/local/bin`에 쓰기 권한(또는 `sudo`)이 있으면 `/usr/local/bin`에 설치합니다.
- 일반 사용자는 `~/.local/bin`에 설치하고, `PATH`에 없으면 `~/.profile`에 `export PATH="$HOME/.local/bin:$PATH"`를 중복 없이 추가합니다.
- 로컬 클론 내부에서 `./install.sh`를 실행하면 `cargo build --release --locked`로 소스 빌드합니다.
- 인자(`./install.sh /원하는/경로`)나 `SEL_INSTALL_DIR` 환경변수로 설치 경로를 지정할 수 있습니다.

### Windows x64

[GitHub 릴리스](https://github.com/seraph92/sel/releases)에서 `x86_64-pc-windows-msvc.zip`을 받아 압축을 풀고 Windows Terminal의 PowerShell에서 `.\sel.exe`를 실행합니다. 명령 셸(`cmd.exe`), 드라이브 전환, 기본 편집기(메모장), SFTP 인증 차이, 자체 업데이트 안내는 [Windows 사용 안내](windows.md)를 참고하세요.

### 자체 업데이트 및 롤백

```sh
sel update            # 최신 릴리즈 확인 후 업데이트
sel update --check    # 업데이트 가능 여부만 확인
sel update --list     # GitHub에 게시된 릴리즈 버전 목록 출력 (-l)
sel update v1.0.0     # 특정 과거/지정 버전으로 교체 및 롤백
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
restore_tabs = false          # true: 정상 종료 시 로컬 탭을 다음 실행에 복원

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

### 자동 전송 창 최적화

`read_chunk_kib`와 `inflight`가 기본값(`32` KiB, `8`)일 때 `sel`은 SFTP `FXP_INIT`/`FXP_VERSION` 핸드셰이크에서 기준 RTT를 측정하고 안전한 `128 KiB` 청크로 전송 창을 자동 확장합니다.

| 측정 RTT | 환경 예시 | 청크 크기 | 동시 요청 (`inflight`) | 전송 창 |
|---|---|---|---|---|
| `< 5 ms` | localhost / LAN | `128 KiB` | `16` | `2 MiB` |
| `5 ~ 40 ms` | 근거리 WAN | `128 KiB` | `32` | `4 MiB` |
| `>= 40 ms` | 고지연 WAN | `128 KiB` | `64` | `8 MiB` |

`config.toml`에서 `read_chunk_kib`(`4..=128`)나 `inflight`(`1..=32`)를 직접 지정하면 해당 값을 우선합니다.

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

## 미리보기

패널에서 Alt+V(classic, mac, remote) 또는 팔레트의 미리보기를 실행하면 커서가 멈춘 뒤 반대편에 폴더 목록 또는 파일 앞부분을 표시합니다. 한 번 더 누르면 원래 패널로 돌아옵니다. Tab으로 기준 패널을 바꿀 수 있습니다. 원래 패널 경로는 유지되므로 복사·이동 시 대상 경로를 확인하세요.

일반 파일은 SFTP와 압축 파일 내부에서도 최대 64 KiB를 읽습니다. 텍스트는 뷰어의 인코딩과 구문 강조 설정을 따르며, 바이너리로 감지하면 16진수로 표시합니다. 링크와 특수 파일은 자동으로 열지 않습니다. 전체 파일을 보려면 F3을 누르세요.

## 이동 기록과 로컬 즐겨찾기

- Alt+←와 Alt+→로 패널별로 최근 100개 위치를 오갑니다. 다른 파일시스템으로 전환하면 해당 패널의 기록이 초기화됩니다.
- Alt+B로 로컬 즐겨찾기를 열고 Insert로 현재 폴더를 추가합니다. 문자를 입력해 검색하고 Enter로 이동하거나 Delete로 목록에서만 삭제합니다. 연결 대화상자의 Alt+B는 기존 SFTP 즐겨찾기입니다.
- remote-win과 remote-mac에서는 Esc 9로 팔레트를 열고 동작 이름을 검색하세요.
- 팔레트의 오류 로그에서 최근 7일 중 기록이 있는 날짜를 고르고 Enter를 누르세요. 뷰어의 /로 본문을 검색합니다.

## 탭 및 일괄 이름 변경

- Alt+N은 현재 위치에 새 탭을 엽니다. Alt+J와 Alt+K는 다음·이전 탭으로 전환하고 Alt+W는 현재 탭을 닫습니다. 패널 제목에 탭 번호가 표시됩니다. 팔레트에서도 사용할 수 있습니다.
- 설정 파일의 [general]에 `restore_tabs = true`를 쓰면 정상 종료 시 로컬 경로를 저장합니다. 원격과 압축 탭은 마지막 로컬 위치로 복원합니다. 시작 인자로 경로를 지정한 쪽은 복원하지 않습니다.
- 로컬 일반 파일을 표시하고 Insert로 선택한 뒤 팔레트에서 일괄 이름 변경을 엽니다. Ctrl+U로 규칙을 비울 수 있습니다. `{name}`은 확장자 없는 이름, `{upper}`와 `{lower}`는 대소문자 변환, `{ext}`는 확장자, `{n}`과 `{003}`은 순번과 세 자리 순번입니다. 결과를 확인하고 Enter 두 번으로 적용합니다. 기존 파일과 충돌하거나 하드 링크를 지원하지 않으면 중단합니다.

## 백그라운드 전송과 SSH 설정

복사·이동 진행 화면에서 B를 누르면 탐색을 계속할 수 있습니다. 추가 복사·이동은 순서대로 실행합니다. Alt+T 또는 팔레트의 전송 대기열로 돌아와 속도와 대기 건수를 확인합니다. 오류가 나면 재시도할 수 있습니다. 취소를 확인하면 대기열도 비웁니다. 종료 요청 시 먼저 전송 취소를 확인하고 작업이 멈춘 후 다시 종료합니다.

연결 화면은 지정한 SSH 설정 파일 또는 ~/.ssh/config의 구체적인 Host 별칭을 [SSH]로 표시합니다. 패턴과 Include 내부의 별칭은 자동으로 나열하지 않습니다. 직접 입력한 별칭까지 포함하여 연결 옵션은 OpenSSH가 해석합니다.

## 폴더 비교와 선택 동기화

팔레트의 폴더 비교 및 동기화는 활성 패널을 원본으로, 반대편을 대상으로 사용합니다. 양쪽에 있는 폴더는 재귀적으로 읽고, 같은 크기의 일반 파일은 내용을 비교합니다. SFTP에서는 비교를 위해 양쪽 파일을 끝까지 읽을 수 있습니다. Esc로 중단할 수 있습니다.

- + 원본에만 있음, - 대상에만 있음, ≠ 내용 변경, = 동일, ! 종류가 다르거나 지원하지 않음
- Insert 또는 Space로 +, -, ≠ 행을 선택합니다. 한쪽에만 있으면 없는 쪽으로, 양쪽에 있으면 활성 패널 A에서 B로 복사합니다. ≠ 행에서 R은 B에서 A로 복사합니다. A는 누락 항목 전체, N은 누락 항목과 수정 시간이 더 최신인 쪽을 선택하고 C는 선택을 비웁니다. N은 수정 시각이 같거나 불명확한 변경 파일을 제외합니다. 한쪽에만 있는 폴더를 고르면 숨김 파일을 포함해 하위 트리 전체가 대상입니다.
- Enter로 복사 방향과 건수를 검토하고 확인합니다. 기존 파일은 충돌 대화상자를 거치며 대상 전용 항목은 삭제하지 않습니다.
- 양쪽 커서를 각각 2 MiB 이하의 일반 파일에 놓고 팔레트에서 파일 차이 보기를 선택하면 원본(-)과 대상(+)의 다른 줄이 표시됩니다. 줄 정렬은 인접한 16줄을 기준으로 하며 최대 5만 줄을 표시합니다.

## Git과 디스크 사용량

팔레트에서 Git을 검색하면 현재 로컬 디렉터리를 기준으로 브랜치와 파일 상태, 작업 트리 변경, 스테이징 변경, 최근 커밋 100개를 조회할 수 있습니다. git 실행 파일이 필요합니다. 각 조회는 최대 4 MiB 또는 5만 줄을 표시합니다.

디스크 사용량은 현재 폴더의 하위 항목을 논리적 크기가 큰 순으로 정렬합니다. 숨김 파일을 포함하고 링크와 특수 파일을 따라가지 않습니다. 하드 링크는 각 경로별로 집계하므로 실제 디스크 점유량과 차이가 날 수 있습니다. 원격 위치에서는 하위 디렉터리를 순회합니다. Esc로 중단합니다.

조회 화면에서는 ↑↓, PgUp·PgDn, Home·End로 이동하고 ←→로 긴 행을 확인합니다. 미리보기에서는 지원하는 로컬 압축 파일의 루트 목록도 표시합니다. 이 경우 파일 본문의 64 KiB 제한과 별도로 기존 압축 색인 설정이 적용됩니다.

## 확장 도구 사용법

모든 프로파일에서 Esc 9를 누르고 아래 영문 식별자 또는 화면의 동작 이름을 검색합니다. classic에서는 F9도 사용할 수 있습니다.

| 동작 | 사용법 |
|---|---|
| `cycle_layout`, `size_unit` | 좌우 → 상하 → 단일 순으로 전환합니다. 크기는 활성 패널에서 자동 → B → KiB → MiB → GiB 순입니다. |
| `duplicate_tab`, `reopen_tab` | 위치와 마크를 복제하거나 패널별로 최근 닫은 탭 10개를 역순으로 복원합니다. 종료하면 닫은 탭 기록이 사라집니다. |
| `complete_path` | 명령줄에서 커서 앞의 공백으로 구분된 마지막 경로를 완성합니다. classic, mac, remote에서 Alt+I를 누르고 후보를 골라 Enter를 누릅니다. 로컬 경로를 사용합니다. |
| `edit_keys` | ↑↓ 또는 PgUp·PgDn으로 동작을 선택하고 `alt+g` 같은 키 이름을 입력한 뒤 Enter로 [keys]에 저장합니다. 같은 키의 기존 동작을 교체합니다. 고정 키는 보호합니다. |
| `recent_files` | 최근 로컬 보기·편집 경로 100개를 저장합니다. 검색 후 Enter로 보기, F4로 편집, Del로 목록에서 삭제합니다. |
| `copy_name`, `copy_path`, `copy_relative` | 선택한 항목을 줄별로 복사합니다. 상대경로 기준은 sel 프로세스의 작업 폴더이며 비로컬 항목은 이름을 사용합니다. Linux는 wl-copy, xclip 또는 xsel, macOS는 pbcopy, Windows는 PowerShell을 사용합니다. |
| `checksum` | 로컬 일반 파일의 SHA-256 값을 표시합니다. sha256sum, shasum 또는 Windows PowerShell이 필요합니다. |
| `create_zip`, `create_tar` | 로컬 항목을 선택하고 출력 이름을 입력합니다. Enter 두 번으로 생성합니다. 기존 파일을 덮어쓰지 않습니다. 링크와 특수 파일은 거부하며 하드 링크 지원이 필요합니다. |
| `trash`, `restore_trash` | Enter 두 번으로 sel 전용 휴지통에 이동하거나 선택한 경로로 복원합니다. 같은 파일시스템에서만 동작합니다. 원래 위치에 다른 파일이 있으면 복원을 중단합니다. F8은 기존 영구 삭제입니다. |
| `activity`, `error_search` | 최근 7일의 파일 작업 이력과 오류를 검색합니다. 하루 마지막 4 MiB, 전체 최대 1만 줄을 보여줍니다. Ctrl+Y로 선택 행을 복사합니다. SFTP 연결 오류에서 Ctrl+R을 누르면 연결 화면에 호스트를 채웁니다. 확인 후 Enter로 접속합니다. |
| `git_panel`, `git_stage`, `git_unstage` | 활성 로컬 패널에 현재 브랜치와 파일 상태를 표시하거나 숨깁니다. 두 번 전환하면 다시 조회합니다. 선택 경로의 스테이징 또는 해제는 Enter 두 번으로 확인합니다. 폴더는 하위 경로까지 적용됩니다. |
| `file_diff` | 서로 다른 줄을 좌우로 표시합니다. 왼쪽은 활성 패널의 파일입니다. |

복사·이동 진행 창에서 P로 일시 정지·재개합니다. 처리 중인 입출력이 끝나고 다음 작업 단위에서 멈춥니다. 대기 중인 전송은 ↑↓로 선택하고 +와 -로 순서를 앞뒤로 바꿉니다. Del은 선택한 요청만 대기열에서 뺍니다.

일괄 이름 변경은 `{date}`(연-월-일), `{time}`(시분초), `replace:원본=>수정`을 지원합니다. `re:(\d+)=>[\1]`은 Python 3 정규식으로 숫자를 대괄호로 감쌉니다. Enter로 검토 결과를 생성한 다음 한 번 더 눌러 확정합니다.

이미지 미리보기는 Python 3과 Pillow로 로컬 PNG·JPEG·GIF·BMP·WebP의 첫 프레임을 터미널 색상 블록으로 표시합니다. 최대 16 MiB, 3,200만 화소, 처리 시간 6초입니다. 압축 목록은 기존 형식별 해제 도구를 사용합니다.

휴지통, 최근 파일과 파일 작업 이력은 XDG_STATE_HOME/sel 또는 ~/.local/state/sel 아래 trash, recent_files.toml, activity에 저장됩니다. 경로 정보가 기록되며 휴지통은 자동으로 비워지지 않습니다.
