# Windows x64 사용 안내

Windows 10·11의 Windows Terminal에서 사용하도록 만든 네이티브 실행 파일입니다. WSL이나 별도 Rust 설치 없이 ZIP을 풀고 실행할 수 있습니다.

## 실행

압축을 푼 폴더에서 PowerShell을 열고 실행합니다. 두 경로를 주면 왼쪽과 오른쪽 패널이 각각 해당 폴더에서 시작합니다.

```powershell
.\sel.exe
.\sel.exe --theme tokyo-night "$HOME" "C:\Windows"
```

- `Tab`으로 패널을 바꾸고 `Enter`로 폴더에 들어갑니다. `..`에서 `Enter`를 누르면 상위 폴더로 갑니다.
- 명령줄에 `D:`를 입력하면 D 드라이브 루트로 이동합니다. `cd /d "D:\작업 폴더"`처럼 경로를 직접 입력해도 됩니다.
- `F3`은 내장 뷰어, `F4`는 편집기, `F5`는 복사, `F6`은 이동, `F7`은 폴더 생성, `F8`은 삭제, `F10`은 종료입니다. 편집기는 `VISUAL`, `EDITOR`, 메모장 순으로 선택합니다.
- `F9`에서 `theme`을 검색하면 테마를 고를 수 있습니다. 한국어는 `F9` → `settings` → `Enter` → `L` → `2` → `Enter`로 선택합니다.
- 기본 설정 파일은 `%USERPROFILE%\.config\sel\config.toml`입니다. `--config`, `SEL_CONFIG`, `XDG_CONFIG_HOME`도 지원합니다. TOML에서 역슬래시가 포함된 경로는 작은따옴표로 감싸세요.

## 플랫폼별 동작

- 명령줄은 `cmd.exe` 문법을 사용합니다. `Ctrl+O`로 출력 기록을 엽니다. 외부 명령의 한글 출력이 깨지면 sel을 시작하기 전 같은 콘솔에서 `chcp 65001`을 실행하고 해당 명령이 UTF-8을 출력하는지 확인하세요.
- `Ctrl+]`은 대화형 셸을 열며 `exit`로 패널에 돌아옵니다. Unix의 PTY 상주, 셸 화면 미리보기, 셸 디렉터리 동기화는 지원하지 않습니다.
- SFTP는 Windows OpenSSH의 `ssh.exe`와 공개키 또는 ssh-agent를 사용합니다. 먼저 터미널에서 대상 서버에 접속해 호스트 키를 확인하세요. Windows 빌드는 앱 내부 비밀번호·키 암호 입력을 지원하지 않습니다.
- 파일 권한 표시는 읽기 전용 속성과 실행 파일 확장자로 추정합니다. 새 파일은 상위 폴더의 Windows ACL을 상속하며 Unix 권한 비트는 복제하지 않습니다. 심볼릭 링크 생성은 Windows 설정과 권한에 따라 거절될 수 있습니다.
- 압축 또는 SFTP 항목 중 Windows 예약 장치명, 끝이 공백이나 점인 이름, 경로 구분자나 콜론이 포함된 이름, 문자 변환에 실패한 이름은 건너뜁니다.
- 자체 업데이트에는 `curl.exe`, Windows PowerShell과 쓰기 가능한 설치 폴더가 필요합니다. Windows ZIP이 제공되는 릴리스에 한해 동작합니다.

## 소스에서 빌드

Rust stable MSVC 툴체인과 Visual Studio C++ 빌드 도구를 설치한 뒤 저장소 루트에서 실행합니다.

```powershell
cargo test --locked --lib --test windows --test viewer --test theme_picker --test update
cargo build --release --locked
.\target\release\sel.exe
```

기존 Unix 전용 통합 테스트는 Linux에서 실행합니다. Windows CI에서는 위 테스트와 실행 파일의 버전 출력을 검사합니다.
