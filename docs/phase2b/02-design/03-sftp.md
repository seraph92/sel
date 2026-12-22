# P2b-03 원격 SFTP 설계

- 상태: **승인됨 (2026-12-22)**
- 근거: 분석 FR-11a~e, NFR-13·14·15·18. VFS 계약은 P2b-01.
- 결정(사용자): 시스템 `ssh -s sftp`로 **SFTP v3 프로토콜 직접 구현**, 새 의존성 없음, 인증은 키/에이전트(BatchMode)만.
- 환경 확인(2026-12-22): 이 PC에서 사용자 권한 `sshd`(포트 24022, `UsePAM no`, 별도 호스트키/`authorized_keys`)를 띄워 `ssh -F <cfg> -o BatchMode=yes -s host sftp`와 `sftp -b`가 정상 동작함을 확인했다(통합 테스트 가능).

## 1. 접속

### 1.1 대상 문자열
```
[ssh://|sftp://][user@]host[:port][/path]     # 또는 ~/.ssh/config 별칭 (host 자리에)
```
- 파싱 후 `Target { user: Option<String>, host: String, port: Option<u16>, path: Option<PathBuf> }`.
- **검증(옵션 주입 방지)**: `host`는 `[A-Za-z0-9._-]` 또는 `[IPv6]`만, 첫 글자는 영숫자/`[`. `user`는 `[A-Za-z0-9._-]`, 첫 글자 `-` 금지. 공백·제어문자·NUL·`@` 중복 불허. 위반 시 `접속 대상 형식이 올바르지 않습니다`. 검증 통과 후에도 ssh에는 항상 `--` 뒤 개별 인자로 전달하며 **셸을 거치지 않는다**.
- `path`는 접속 후 `REALPATH`에 전달(없으면 `.` = 홈).

### 1.2 프로세스
```
ssh -F <ssh_config?> -o BatchMode=yes -o NumberOfPasswordPrompts=0
    -o ConnectTimeout=<connect_timeout_secs> -o ServerAliveInterval=15 -o ServerAliveCountMax=3
    -o ClearAllForwardings=yes -o LogLevel=ERROR
    [-i <identity>] [-p <port>] [-l <user>] -s -- <host> sftp
```
- `Command::new("ssh")`, stdin/stdout/stderr 모두 파이프, `process_group(0)`(안전한 std API)로 앱의 프로세스 그룹과 분리. 새 `unsafe` 없음.
- `ssh`는 `PATH`에서 찾는다. 없으면 `ssh 명령을 찾을 수 없습니다(OpenSSH 클라이언트 필요)`.
- 설정 `[remote] ssh_config = "경로"`가 있으면 `-F`로 전달(테스트와 특수 환경용). 즐겨찾기의 `identity`는 `-i`(+`IdentitiesOnly=yes`). **임의 `-o` 옵션 패스스루는 제공하지 않는다**(주입 면 최소화).
- **호스트 키**: `StrictHostKeyChecking`을 앱이 바꾸지 않는다(시스템 설정 위임, NFR-14). BatchMode에서 처음 보는 호스트면 ssh가 실패하므로 §6의 안내를 표시한다.
- stderr는 별도 스레드가 마지막 4 KiB를 보관한다(오류 메시지 해석용). 접속 성공 후에도 계속 읽어 파이프가 막히지 않게 한다.

### 1.3 연결 객체
```rust
struct Conn {
    id: u64, target: Target,
    state: Mutex<State>,        // Connected(Arc<Session>) | Lost(reason)
}
struct Session {                // 한 ssh 프로세스
    child: Mutex<Child>,
    writer: Mutex<ChildStdin>,                  // 패킷 단위로 잠금
    pending: Mutex<HashMap<u32, Sender<Reply>>>, // 요청 ID → 응답 채널
    next_id: AtomicU32,
    lost: AtomicBool, home: PathBuf, ext: Extensions,
}
```
- **읽기 스레드 1개**: 패킷을 읽어 `pending`에서 ID로 찾은 채널로 전달(미등록 ID는 버림 — 취소된 요청). EOF/오류/잘못된 패킷이면 `lost`를 세우고 모든 대기 채널에 `ConnectionLost`를 보낸 뒤 종료.
- 호출 측은 요청 전송 후 `recv_timeout(100ms)` 루프로 응답을 기다리며 **취소 플래그와 전체 타임아웃(`request_timeout_secs`, 기본 30s)을 확인**한다. 취소/타임아웃이면 `pending`에서 제거(늦은 응답은 버려짐).
- `Drop`/`Disconnect`: 자식에 `kill()` + `wait()`(데드락 방지를 위해 별도 스레드), 읽기 스레드 종료 확인. 앱 종료 시 모든 연결 정리.
- 레지스트리 `Connections`(앱 소유): 정규화한 `target` 문자열 → `Arc<Conn>`. 양쪽 패널이 같은 대상에 접속하면 **연결 공유**.

### 1.4 흐름
1. 사용자가 `Connect`(§7) 또는 `cd sftp://…`로 대상 입력 → `Effect::Connect{panel, target, gen}`.
2. 워커: 대상 검증 → ssh 기동 → `INIT(v3)`/`VERSION`(확장 `posix-rename@openssh.com` 기록) → 시작 경로 `REALPATH` → `Opened` 이벤트(성공 시 `RemoteVfs`).
3. 패널은 `Location{ vfs: remote, path }`로 `LoadDir`.
4. 접속 대기 중 `Esc` 취소 → 자식 kill.

## 2. 프로토콜 (SFTP v3, draft-ietf-secsh-filexfer-02)

패킷: `u32 길이(BE) | u8 타입 | 본문`. 문자열 = `u32 길이 + 바이트`. 요청 ID는 u32.

| 타입 | 값 | 용도 |
|------|----|------|
| INIT/VERSION | 1/2 | 핸드셰이크(버전 3만 허용) |
| OPEN/CLOSE/READ/WRITE | 3/4/5/6 | 파일 |
| LSTAT/FSTAT/SETSTAT/FSETSTAT | 7/8/9/10 | 속성 |
| OPENDIR/READDIR | 11/12 | 목록 |
| REMOVE/MKDIR/RMDIR | 13/14/15 | 변경 |
| REALPATH/STAT/RENAME/READLINK | 16/17/18/19 | 경로 |
| EXTENDED | 200 | `posix-rename@openssh.com` |
| STATUS/HANDLE/DATA/NAME/ATTRS | 101~105 | 응답 |

- STATUS 코드: OK 0, EOF 1, NO_SUCH_FILE 2, PERMISSION_DENIED 3, FAILURE 4, BAD_MESSAGE 5, NO_CONNECTION 6, CONNECTION_LOST 7, OP_UNSUPPORTED 8 → `io::ErrorKind`(NotFound, PermissionDenied, …)와 한국어 메시지로 매핑.
- OPEN pflags: READ 1, WRITE 2, CREAT 8, TRUNC 0x10, EXCL 0x20.
- 속성 플래그: SIZE 1, UIDGID 2, PERMISSIONS 4, ACMODTIME 8, EXTENDED 0x80000000(확장 속성은 읽고 **버린다**).
- `SYMLINK`(20)은 구현하지 않는다(OpenSSH와 인자 순서가 표준과 달라 위험). 링크 생성이 필요한 복사는 건너뛴다(P2b-01 §3).
- 형식 판별: `permissions & 0o170000` — `0o040000` 디렉터리, `0o100000` 일반, `0o120000` 링크, 그 외 Other. 링크는 `READLINK`로 대상 표시, `STAT`(링크 따름)으로 `target_is_dir`/`broken` 결정(링크 수가 많으면 **파이프라인 배치**로 한꺼번에 요청).
- **방어적 파싱**: 패킷 길이 상한 4 MiB(초과 시 연결 오류), 문자열/배열 길이는 남은 바이트 이내인지 검사, 알 수 없는 타입·ID는 무시/오류로 처리하되 패닉 금지. 서버가 보낸 이름은 `/`나 NUL을 포함하면 해당 항목 무시(경로 이탈 방지). 파일명은 바이트열 `OsString`, 표시는 `sanitize_display`.

## 3. 연산 구현 (`RemoteVfs: Vfs`)

| Vfs 메서드 | 구현 |
|------------|------|
| `list` | `OPENDIR` → `READDIR` 반복(`NAME` 응답의 이름·속성 사용, long name 무시) → `CLOSE`. `.`/`..` 제외. `max_entries`(기본 200,000) 초과 시 중단하고 `note="항목이 많아 일부만 표시"`. 취소 확인 매 응답마다 |
| `stat` / `stat_follow` | `LSTAT` / `STAT` |
| `canonical` | `REALPATH` |
| `open_read` | `OPEN(READ)` → **파이프라인 리더**(§4.1) |
| `create` | 임시 이름 `.<이름>.sel-part`로 `OPEN(WRITE|CREAT|TRUNC)`(mode 적용) → **파이프라인 라이터**(§4.2). `commit`: 모든 응답 확인 → `CLOSE` → mtime `SETSTAT`(best-effort) → 최종 이름으로 rename(`posix-rename@openssh.com` 있으면 사용, 없으면 대상이 있을 때 `REMOVE` 후 `RENAME`). 중단/Drop: `CLOSE` + `REMOVE` |
| `mkdir` / `remove_*` / `rename` | `MKDIR`(mode) / `REMOVE`,`RMDIR` / 위 rename 규칙 |
| `readlink` | `READLINK` |
| `symlink` | Unsupported |
| `caps` | write, remove, rename, mkdir = true, exec = false |

디렉터리 재귀 삭제·복사는 작업 엔진이 `list` 기반으로 처리한다(원격 `rm -r` 같은 서버 명령은 쓰지 않는다).

## 4. 처리량·견고성

### 4.1 읽기 파이프라인
- 청크 `read_chunk_kib`(기본 32 KiB), 동시 요청 창 `inflight`(기본 8). 오프셋 순서대로 응답을 소비한다.
- **부분 응답 처리**: 응답 길이가 요청보다 짧고 EOF가 아니면, 부족분(`offset+len`부터 `요청-len`)을 다시 요청해 순서를 유지한다.
- EOF(STATUS 1)를 받으면 그 이후 오프셋의 응답은 EOF이거나 무시한다. 파일 크기를 속성으로 알면 그 이후 오프셋은 요청하지 않는다(알 수 없으면 EOF까지).
- 취소 시 미완료 요청은 `pending`에서 제거하고 핸들을 `CLOSE`.

### 4.2 쓰기 파이프라인
- 같은 크기·창으로 `WRITE`를 연속 전송하고 응답(STATUS)은 비동기로 회수한다. 실패 응답이 오면 **다음 `write`/`commit`에서 오류**로 보고한다(그 이후 데이터는 보내지 않음). `commit`은 창이 빌 때까지 기다린다.
- 대용량 업로드 중 메모리는 `inflight × 청크`로 제한된다.

### 4.3 UI 무정지
- 모든 SFTP 호출은 워커/작업 스레드에서만 실행한다(UI 스레드는 채널 수신만). 연결 객체는 `Send + Sync`.
- 목록 응답이 느릴 때 패널은 `loading`(기존 표시)을 유지하고 `Esc`로 취소할 수 있다. 취소는 100ms 이내 `Opened/DirLoaded` 무효화(generation) + 소켓 대기 해제.

### 4.4 끊김과 재연결
- `Lost` 상태가 되면(읽기 스레드 종료, 타임아웃 연속, 쓰기 실패) 해당 연결을 쓰는 모든 패널에 알림 이벤트 `ConnLost{conn, reason}`: 패널 `error`에 `연결이 끊겼습니다: <이유>` 표시(목록은 마지막 상태 유지, 회색 처리 없음), 진행 중인 작업은 오류 질문 흐름(재시도/건너뛰기/중단)으로 이어진다. 재시도는 **재연결 후**에만 성공한다.
- 재연결: `Connect` 액션을 같은 대상으로 다시 실행하면 레지스트리가 새 `Session`으로 교체하고 이 연결을 쓰는 패널을 `LoadDir`로 새로고침한다. 자동 재연결은 2b에서 하지 않는다(안내: `Ctrl+K`/팔레트 `연결`로 다시 연결).
- `Disconnect`: 활성 패널의 원격 연결을 닫고 그 연결을 쓰는 모든 패널을 **마지막 로컬 위치**(`last_local`)로 되돌린다.
- 앱 종료 시 원격 작업이 진행 중이면 기존 진행 작업 종료 확인 흐름을 따른다. 종료되면 모든 `ssh` 자식을 정리한다.

## 5. 즐겨찾기 / 설정

```toml
[remote]
connect_timeout_secs = 10
request_timeout_secs = 30
read_chunk_kib = 32        # 4~128
inflight = 8               # 1~32
max_entries = 200000
# ssh_config = "/path/to/config"   # ssh -F

[[remote.bookmarks]]
name = "개발 서버"
target = "seraph@dev.example.com:22"
path = "/home/seraph/work"
identity = "~/.ssh/id_ed25519"      # 선택, 경로만 저장(키 내용 저장 금지)
```

- 즐겨찾기 `name`은 한글 가능, 중복은 마지막 것만 유지 + 경고. `target`은 §1.1 규칙으로 검증하며 틀린 항목은 경고 후 무시(Phase 2a 방식, `--check-config`).
- 범위 밖 값(`inflight=0` 등)은 경고 후 기본값. 비밀번호/패스프레이즈는 어떤 형태로도 저장하지 않는다.
- 배열 테이블(`[[...]]`) 파서는 `config.rs`에 새로 추가한다(항목별 경고).

## 6. 오류 메시지 해석 (stderr/종료 코드 → 한국어)

| ssh stderr(부분 문자열) | 메시지 |
|--------------------------|--------|
| `Permission denied (publickey` | `인증에 실패했습니다. 키가 에이전트에 등록되어 있는지(ssh-add), 즐겨찾기의 identity 경로가 맞는지 확인하세요. (비밀번호 인증은 지원하지 않습니다)` |
| `Permission denied` (대화형 인증 켬, P2d D3) | `인증에 실패했습니다: 입력한 암호/응답이 올바르지 않습니다` |
| `Host key verification failed` / `REMOTE HOST IDENTIFICATION HAS CHANGED` | `호스트 키를 확인할 수 없습니다. 터미널에서 'ssh <대상>'으로 한 번 접속해 키를 등록하거나 변경 내용을 확인하세요` |
| `Could not resolve hostname` | `호스트 이름을 찾을 수 없습니다` |
| `Connection refused` / `No route to host` / `timed out` | `서버에 연결할 수 없습니다(<원인 원문>)` |
| `subsystem request failed` / 즉시 EOF | `원격 서버가 SFTP를 제공하지 않습니다` |
| 그 외 | `접속 실패: <stderr 마지막 줄(제어문자 제거)>` |

원문 stderr 마지막 줄은 항상 `sanitize_display` 후 부가 표시한다(진단용).

## 7. UI

- 새 액션: `Connect`, `Disconnect`. 기본 키: **classic `Ctrl+K`**, mac·remote는 **팔레트 전용**(이 프로파일들의 `Ctrl` 글자 키는 이미 모두 쓰이거나 터미널/IDE와 충돌 위험이 크다). 대신 모든 프로파일에서 명령줄 `cd sftp://[user@]host[:port][/path]`가 동작한다.
- `Connect` → **메뉴형 대화상자**(히스토리 팝업 재사용): 위쪽 입력 줄(직접 입력: `user@host[:port][/경로]` 또는 `~/.ssh/config` 별칭), 아래 목록은 즐겨찾기(질의로 초성/부분 일치 필터). Enter: 목록에서 선택하면 그 즐겨찾기, 목록이 비었거나 입력이 대상 형식이면 입력값으로 접속. `Esc` 닫기.
- 패널 제목: `user@host:/경로`(폭 초과 시 앞쪽 생략). 정보 줄 우측 `[SFTP]`, 끊김 상태는 `[SFTP x]`(폭이 모호한 기호를 피해 ASCII만 사용, 폭 계산은 `text` 모듈).
- 원격에서 제한: P2b-01 §4 표. 원격 Enter(파일)는 안내, F3은 Stage 후 뷰어, F4 거절(`원격 파일은 편집할 수 없습니다. 복사한 뒤 편집하세요`). 2b에서 원격 편집/자동 업로드는 **제외**(분석 Q6 기본값).
- 복사 확인 대화상자에 대상 위치 종류가 드러나게 한다: `3개 항목을 sftp 서버(user@host)로 복사하시겠습니까?`.

## 8. 보안 요약
1. 호스트/사용자/포트 검증 후 `--` 뒤 개별 인자. 임의 ssh 옵션 패스스루 없음.
2. 호스트 키 검증을 앱이 완화하지 않는다.
3. 비밀번호/패스프레이즈를 받거나 저장하지 않는다(BatchMode).
4. 서버가 준 이름·메시지는 항상 제어문자 제거 후 표시, 경로 구분자 포함 이름은 무시.
5. 패킷/문자열 길이 상한과 경계 검사로 악의적 서버에 의한 메모리 폭주·패닉 방지.
6. 원격 파일 다운로드 시 대상 경로는 사용자가 지정한 로컬 디렉터리 + **서버가 준 이름(`/` 없음 검증)**.
7. 임시 파일(`.sel-part`)은 중단 시 제거하며, 서버 쪽 잔재 가능성은 문서화.

## 9. 테스트 계획 (수용 기준)

**통합 환경**: `tests/common/sshd.rs`가 사용자 권한 `sshd`를 임시 디렉터리에서 기동(`ssh-keygen`으로 호스트/사용자 키 생성, `Subsystem sftp /usr/lib/openssh/sftp-server`(탐색 실패 시 `internal-sftp`), `127.0.0.1:<빈 포트>`, `UsePAM no`, `StrictModes no`)하고, 테스트용 `ssh_config`(별칭, `IdentityFile`, `UserKnownHostsFile`, `StrictHostKeyChecking no`)를 `[remote] ssh_config`로 주입한다. `sshd`/`ssh-keygen`이 없으면 테스트는 **건너뛴다**(`skipped` 로그, CI에서 선택).

| # | 항목 |
|---|------|
| 1 | 프레이밍 단위 테스트: 정상/조각난 입력/길이 상한 초과/잘못된 타입/문자열 경계 위반(퍼징 스타일 몇 케이스) |
| 2 | 접속 → 홈 목록, 한글·공백 이름, 숨김 파일, 심볼릭 링크 표시(`<LINK>`, 대상) |
| 3 | 다운로드: 작은 파일, 큰 파일(수십 MiB)·무결성(해시), 취소, 중간 끊김 → 임시 파일 정리 |
| 4 | 업로드: 같은 항목들, 대상 존재 충돌(덮어쓰기/건너뛰기), 원자적 교체, 중단 시 `.sel-part` 제거 |
| 5 | 원격 mkdir/삭제(폴더 재귀)/이름 변경/이동 |
| 6 | 권한 오류(읽기 불가 디렉터리, 쓰기 불가 위치) 메시지 |
| 7 | 연결 끊김(sshd 종료) → `연결이 끊겼습니다` 표시, UI 반응 < 50ms, 재연결 후 새로고침 성공 |
| 8 | 인증 실패(키 불일치) / 호스트 키 불일치 / 존재하지 않는 호스트 / SFTP 서브시스템 없음 → §6 메시지 |
| 9 | 대상 문자열 검증: `-oProxyCommand=…`, `-v@host`, 공백/제어문자/NUL이 포함된 값이 **ssh를 실행하기 전에** 거절 |
| 10 | 악의적 서버 시뮬레이션(테스트용 가짜 SFTP 서버를 프로세스 파이프로 대체: 큰 길이/잘못된 이름 `../x`·`a/b`/무한 NAME 반복) → 패닉·메모리 폭주 없음, 이름 무시 |
| 11 | 5만 항목 원격 디렉터리 목록: 첫 화면 표시 시간과 UI 반응 기록(목표: UI 반응 < 50ms; 총 시간은 기록만) |
| 12 | 로컬 호환: 원격 코드가 켜져 있어도 로컬 성능/테스트 불변 |

## 10. 열린 질문
- **Q-S1**: 비밀번호/키보드 대화형 인증 — 2b 제외. 필요하면 `SSH_ASKPASS` 연동을 2c 이후 과제로.
- **Q-S2**: 원격 편집(F4)·원격↔원격 복사 — 2b 제외(안내).
- **Q-S3**: 원격 디렉터리 재귀 복사 속도(작은 파일 다수)는 파이프라인에도 한계가 있다. 목표를 두지 않고 측정만 기록한다.
