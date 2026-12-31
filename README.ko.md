# sel — Shell Explorer & Launcher

[English](README.md) | **한국어**

Linux, macOS, Windows x64 터미널에서 키보드와 마우스로 두 디렉터리를 탐색하고 파일을 관리하는 Rust TUI 파일 관리자입니다.
로컬 디렉터리·압축 파일·원격 SFTP 서버를 나란히 탐색하고, ANSI 색 출력으로 셸 명령을 실행하며, `Ctrl+]`로 진짜 셸(서브셸)을 오갈 수 있습니다.

![sel 스크린샷](docs/assets/screenshot.png)

## 주요 기능 (v1.0.0)

- **듀얼 페인 탐색 · 탭 · 마우스**: 패널별 탭(`Alt+N`/`W`/`J`/`K`, 복제·닫은 탭 복원, `restore_tabs`), 디렉터리 이동 기록(`Alt+←`/`→`), 로컬 즐겨찾기(`Alt+B`), 경로 자동완성(`Alt+I`), 화면 배치 전환(좌우·상하·단일), 크기 단위 전환 및 전체 마우스 지원(클릭·더블클릭·우클릭 마크·휠 스크롤·하단 바·대화상자 버튼).
- **미리보기 · 내장 뷰어 · 테마**: 반대 패널 미리보기(`Alt+V`, SFTP·압축 루트·16진수·이미지 미리보기 — Python 3 + Pillow 필요), 인코딩 감지·구문 강조·검색을 지원하는 내장 뷰어(`F3`), 프리셋/사용자 테마(`NO_COLOR`·`TERM=dumb` 자동 대응).
- **파일 작업 & 안전 도구**: 복사·이동·이름 변경·새폴더·영구 삭제(`F8`), **휴지통 이동·복원**, **일괄 이름 변경**(템플릿·`replace:`·Python 3 `re:` 정규식, 미리보기 후 적용), **ZIP/TAR 생성**, **SHA-256 체크섬**, 클립보드 복사(이름/절대경로/상대경로), 최근 파일 목록.
- **압축 파일 탐색**: `.zip`, `.jar`, `.tar`, `.tar.gz`/`.tgz`, `.tar.bz2`, `.tar.xz`, `.tar.zst`, `.7z`, `.rar` 읽기 전용 탐색 및 안전한 해제 (한글 CP949 이름 자동 복원).
- **원격 SFTP & 전송 대기열**: 시스템 OpenSSH(`ssh`) 기반, RTT 자동 전송 창 최적화(`2`/`4`/`8 MiB`), `~/.ssh/config` 별칭 표시, 연결 화면 즐겨찾기(`Alt+B` 추가 · `Alt+R` 이름 변경 · `Del` 삭제) 및 성공한 최근 접속 목록, **백그라운드 전송 대기열**(`B` 백그라운드 · `Alt+T` 열기 · `P` 일시 정지/재개 · `+`/`-` 순서 변경 · `Del` 제외), 오류 검색 및 재연결(`Ctrl+R`).
- **폴더 비교 · 동기화 · Git · 디스크 분석**: 재귀 폴더 비교 및 양방향 선택 복사, 좌우 파일 차이 보기(최대 2 MiB), Git 브랜치·상태·diff·스테이징·커밋 이력·패널 배지, 논리적 디스크 사용량 분석(로컬·원격).
- **검색 · 명령 실행 · 서브셸**: 부분 문자열·한글 초성·글롭(`*.rs`)·부정(`!`) 빠른 필터 및 재귀 검색; 선택한 항목 이름을 명령줄에 넣기(`Alt+Enter`/`Ctrl+_`), ANSI 색 출력 화면(`Enter`/`Esc`/`Ctrl+O` 복귀), 히스토리, 진짜 PTY 서브셸(`Ctrl+]`) 및 화면 오버레이(`Ctrl+\`, Unix 전용).
- **5개 키 프로파일 · 한/영 UI · 자체 업데이트**: `classic`, `mac`, `remote`, `remote-mac`, `remote-win`, 실행 중 단축키 편집(`edit_keys`) 및 프로파일/언어 전환, `sel update`(SHA-256 검증·롤백·`exec()` 재시작).

## 빠른 설치

### Linux와 macOS

Rust나 빌드 도구 없이 `curl` 한 줄로 최신 릴리즈를 설치합니다 (`Linux x86_64/aarch64`, `macOS arm64/x86_64`).

```sh
curl -fsSL https://raw.githubusercontent.com/seraph92/sel/main/install.sh | bash
```

- `root`이거나 `/usr/local/bin`에 쓰기 권한(`sudo` 포함)이 있으면 `/usr/local/bin`, 일반 사용자는 `~/.local/bin`에 설치하고 `~/.profile`에 `PATH`를 자동 추가합니다.
- 로컬 클론 내부에서 `./install.sh`를 실행하면 `cargo build --release --locked`로 소스 빌드합니다.

### Windows x64

[GitHub 릴리스](https://github.com/seraph92/sel/releases)에서 `x86_64-pc-windows-msvc.zip`을 받아 압축을 풀고, Windows Terminal의 PowerShell에서 `.\sel.exe`를 실행합니다. 명령 셸(`cmd.exe`), SFTP 인증 차이, 직접 빌드 방법은 [Windows 사용 안내](docs/windows.md)를 참고하세요.

## 자체 업데이트 및 버전 교체

```sh
sel update            # 최신 릴리즈 확인 후 업데이트
sel update --check    # 업데이트 가능 여부만 확인
sel update --list     # GitHub 릴리즈 목록 출력 (-l)
sel update v1.0.0     # 특정 버전으로 교체 및 롤백
sel update --force    # 동일 버전이어도 강제 재설치
```

## 소스에서 빌드

Rust 2024 에디션 지원 툴체인이 필요합니다.

```sh
cargo build --release --locked
./target/release/sel
```

## 키 프로파일별 단축키

표에는 공통 키와 Esc 조합을 함께 표시했습니다. ‘—’인 액션은 팔레트(`F9` / `Ctrl+P` / `Ctrl+G` / `Esc 9`)에서 선택합니다.

| 기능 | classic | mac | remote | remote-win | remote-mac |
|---|---|---|---|---|---|
| 패널 교환 | `ctrl+u` | `ctrl+w` | — | `,` | `ctrl+w` |
| 반대 패널 경로 맞춤 | `alt+o` | — | — | — | — |
| 선택 전환 | `ctrl+t`, `insert` | `ctrl+s`, `insert` | `ctrl+s`, `insert` | `insert` | `ctrl+s`, `insert` |
| 전체 선택 | `+` | `ctrl+a` | `ctrl+a` | `+` | `ctrl+a` |
| 전체 해제 | `-` | `ctrl+u` | `ctrl+u` | `-` | `ctrl+u` |
| 선택 반전 | `*` | — | — | `*` | — |
| 보기 | `f3`, `Esc 3` | `ctrl+v`, `Esc 3` | `f3`, `Esc 3` | `f3`, `Esc 3` | `ctrl+v`, `Esc 3` |
| 이전 디렉터리 | `alt+left` | `alt+left` | `alt+left` | — | — |
| 다음 디렉터리 | `alt+right` | `alt+right` | `alt+right` | — | — |
| 로컬 즐겨찾기 | `alt+b` | `alt+b` | `alt+b` | — | — |
| 오류 로그 | `alt+q` | `alt+q` | `alt+q` | — | — |
| 새 탭 | `alt+n` | `alt+n` | `alt+n` | — | — |
| 탭 닫기 | `alt+w` | `alt+w` | `alt+w` | — | — |
| 다음 탭 | `alt+j` | `alt+j` | `alt+j` | — | — |
| 이전 탭 | `alt+k` | `alt+k` | `alt+k` | — | — |
| 일괄 이름 변경 | `alt+r` | `alt+r` | `alt+r` | — | — |
| 전송 대기열 | `alt+t` | `alt+t` | `alt+t` | — | — |
| 폴더 비교 및 동기화 | `alt+m` | `alt+m` | `alt+m` | — | — |
| 파일 차이 보기 | `alt+x` | `alt+x` | `alt+x` | — | — |
| Git 브랜치 및 상태 | `alt+g` | `alt+g` | `alt+g` | — | — |
| Git 변경 내역 | — | — | — | — | — |
| Git 스테이징 차이 | — | — | — | — | — |
| Git 커밋 이력 | — | — | — | — | — |
| 디스크 사용량 | `alt+u` | `alt+u` | `alt+u` | — | — |
| 화면 배치 전환 | `alt+l` | `alt+l` | `alt+l` | — | — |
| 크기 단위 전환 | `alt+s` | `alt+s` | `alt+s` | — | — |
| 탭 복제 | — | — | — | — | — |
| 닫은 탭 복원 | — | — | — | — | — |
| 경로 자동완성 | `alt+i` | `alt+i` | `alt+i` | — | — |
| 단축키 설정 | — | — | — | — | — |
| 휴지통으로 이동 | `alt+delete` | `alt+delete` | `alt+delete` | — | — |
| 휴지통 복원 | `alt+insert` | `alt+insert` | `alt+insert` | — | — |
| 파일 체크섬 | — | — | — | — | — |
| ZIP 압축 생성 | `alt+z` | `alt+z` | `alt+z` | — | — |
| TAR 압축 생성 | — | — | — | — | — |
| 최근 파일 | `alt+f` | `alt+f` | `alt+f` | — | — |
| 파일명 복사 | — | — | — | — | — |
| 절대경로 복사 | `alt+y` | `alt+y` | `alt+y` | — | — |
| 상대경로 복사 | — | — | — | — | — |
| 작업 이력 | `alt+a` | `alt+a` | `alt+a` | — | — |
| 오류 검색 및 재연결 | `alt+e` | `alt+e` | `alt+e` | — | — |
| Git 스테이징 | — | — | — | — | — |
| Git 스테이징 해제 | — | — | — | — | — |
| Git 패널 표시 | `alt+p` | `alt+p` | `alt+p` | — | — |
| 폴더 크기 계산 | `alt+shift+u` | `alt+shift+u` | `alt+shift+u` | — | — |
| 전체 폴더 크기 계산 | `alt+shift+s` | `alt+shift+s` | `alt+shift+s` | — | — |
| LSM 실행/설치 | — | — | — | — | — |
| RDBClient 실행/설치 | — | — | — | — | — |
| DCM 실행/설치 | — | — | — | — | — |
| 미리보기 | `alt+v` | `alt+v` | `alt+v` | — | — |
| 편집 | `f4`, `Esc 4` | `ctrl+e`, `Esc 4` | `f4`, `Esc 4` | `f4`, `Esc 4` | `ctrl+e`, `Esc 4` |
| 복사 | `f5`, `Esc 5` | `ctrl+y`, `Esc 5` | `ctrl+y`, `Esc 5` | `Esc 5` | `ctrl+y`, `Esc 5` |
| 이동 | `f6`, `Esc 6` | `ctrl+x`, `Esc 6` | `f6`, `Esc 6` | `Esc 6` | `ctrl+x`, `Esc 6` |
| 이름 변경 | `shift+f6` | `ctrl+r` | `ctrl+r` | — | `ctrl+r` |
| 새폴더 | `f7`, `Esc 7` | `ctrl+n`, `Esc 7` | `f7`, `Esc 7` | `Esc 7` | `ctrl+n`, `Esc 7` |
| 삭제 | `f8`, `Esc 8` | `ctrl+k`, `Esc 8` | `f8`, `Esc 8` | `Esc 8` | `Esc 8` |
| 숨김 파일 표시 전환 | `alt+.` | `ctrl+b` | `ctrl+b` | `#` | `ctrl+b` |
| 이름 정렬 | `ctrl+f3` | — | — | — | — |
| 크기 정렬 | `ctrl+f5` | — | — | — | — |
| 시간 정렬 | `ctrl+f6` | — | — | — | — |
| 역순 정렬 | `ctrl+f4` | — | — | — | — |
| 새로고침 | `ctrl+r` | `ctrl+l` | `ctrl+l` | — | `ctrl+l` |
| 출력 전환 | `ctrl+o` | `ctrl+o` | `ctrl+o` | `ctrl+o` | `ctrl+o` |
| 팔레트 | `ctrl+p`, `f9`, `Esc 9` | `ctrl+p`, `Esc 9` | `ctrl+g`, `Esc 9` | `Esc 9` | `Esc 9` |
| 도움말 | `f1`, `Esc 1` | `ctrl+g`, `Esc 1` | `Esc 1` | `?`, `Esc 1` | `?`, `Esc 1` |
| 빠른 필터 | `ctrl+s` | `ctrl+d` | `ctrl+d` | `=` | `ctrl+d` |
| 찾기 | `ctrl+f`, `f2`, `Esc 2` | `ctrl+f`, `Esc 2` | `f2`, `Esc 2` | `f2`, `Esc 2` | `ctrl+f`, `Esc 2` |
| 명령 히스토리 | `alt+h` | `ctrl+t` | `ctrl+x` | `;` | `ctrl+t` |
| 설정 다시 읽기 | — | — | — | — | — |
| 연결 | `alt+c` | `alt+c` | `alt+c` | `@` | — |
| 연결 끊기 | `alt+d` | `alt+d` | `alt+d` | — | — |
| 압축 파일로 열기 | — | — | — | — | — |
| 서브셸 | `ctrl+]` | `ctrl+]` | `ctrl+]` | `ctrl+]` | `ctrl+]` |
| 서브셸 화면 보기 | `ctrl+\` | `ctrl+\` | `ctrl+\` | `ctrl+\` | `ctrl+\` |
| 키 프로파일 변경 | — | — | — | — | — |
| 이름을 명령줄에 넣기 | `alt+enter` | `ctrl+_` | `ctrl+_` | — | `ctrl+_` |
| 종료 | `f10`, `Esc 0` | `ctrl+q`, `Esc 0` | `f10`, `Esc 0` | `Esc 0` | `ctrl+q`, `Esc 0` |

## 문서

- **[사용자 매뉴얼 (한국어)](docs/user-manual.ko.md)** — 전체 v1.0.0 기능, 옵션, 설정, 단축키, 확장 도구 상세 안내.
- **[User Manual (English)](docs/user-manual.md)** — Full English reference manual.
- **[v1.0.0 릴리즈 노트](docs/releases/v1.0.0.md)** · **[Windows 사용 안내](docs/windows.md)** · **[English README](README.md)**
