# Phase 2b deviations

| # | 날짜 | 문서/절 | 설계 내용 | 문제 | 제안 | 결정 |
|---|------|---------|-----------|------|------|------|
| 1 | 2026-12-22 | P2b-01 §6, P2b-04 §1 | Action::ALL 길이 36 | 새 액션 3개 추가로 39 | 사전 승인(설계 명시) | 승인됨 |
| 2 | 2026-12-22 | P2b-01 §1 | `Vfs`/`Writer` 트레이트 메서드 목록 | 로컬↔로컬 작업의 동작을 이전과 완전히 같게 유지하려면 dev/ino 비교, 디렉터리 권한을 내용 복사 후 적용, 임시 파일 확정 직전 대상 재검증이 필요한데 §1 시그니처만으로는 표현할 수 없다. 또한 `cd`(인자 없음)는 "그 VFS의 시작 위치"를 알아야 한다 | **기본 구현이 있는 메서드만 추가**한다(§1 시그니처는 그대로, §1대로만 구현한 VFS도 컴파일된다): `Vfs::stat_id`(기본: id 없음), `Vfs::set_mode`(기본: Unsupported), `Vfs::home`(기본 `/`), `Writer::prepare`(기본 no-op). 로컬만 재정의 | 구현자 판단(가산적, 호출 규칙 불변) — 확인 요청 |
| 3 | 2026-12-22 | P2b-01 §1.2 | 알 수 없는 `mode` 정보 줄 표시 `----------`(10칸) | 기존 정보 줄은 `permissions(mode)`로 9칸(`rwxr-xr-x`)을 표시한다. 로컬 화면 불변이 우선이라 10칸으로 바꿀 수 없다 | mode 0은 기존 함수 그대로 `---------`(9칸)로 표시. uid/gid 센티넬은 `?:?` | 구현자 판단(표시만 다름) |
| 4 | 2026-12-22 | P2b-01 §4 | 안내는 상태 줄 메시지(2초 표시) | 기존 `AppState::message`는 3초 표시이고 기존 테스트가 이 경로를 쓴다. 새 안내도 같은 함수를 쓰므로 3초 | 표시 시간은 기존 규칙(3초)을 따른다 | 구현자 판단(표시 시간만 다름) |
| 5 | 2026-12-22 | P2b-04 §1-5 | `Action::ALL` 길이 36→39 | `tests/input.rs`의 `assert_eq!(Action::ALL.len(), 36)`을 39로 변경(사전 승인 예외, #1). 이 한 줄 외에 기존 테스트 파일 수정 없음 | 실행함 | 승인됨(#1) |
| 6 | 2026-12-22 | P2b-02 §6/§3.1, P2b-04 §1-5, prompt 규칙 | B2는 `cd <압축>`과 `OpenAsArchive`의 B1 안내('아직 연결되지 않았습니다')를 실제 동작으로 대체한다 | 기존 `tests/vfs.rs`의 `cd_to_archive_or_sftp_is_announced_not_connected`(`cd a.zip` → 효과 없음 + NOT_CONNECTED)와 `new_actions_are_announced_and_reachable`(팔레트에서 `OpenAsArchive` 선택 → NOT_CONNECTED)가 B1의 임시 동작을 단언한다. 설계대로 구현하면 이 두 테스트는 반드시 실패한다. 테스트 파일 수정은 금지(승인된 예외는 Action::ALL 한 줄뿐) | 테스트를 고치지 않고 **구현은 설계대로** 진행하며 이 두 테스트의 실패를 그대로 보고한다. 필요한 최소 수정안: (a) `cd a.zip` 단언을 `[Effect::OpenArchive{..}]` 효과로, (b) `OpenAsArchive` 선택 시 안내 단언을 제외(Connect/Disconnect만 유지) | **사용자 결정 필요**(테스트 수정 승인 여부)
| 7 | 2026-12-22 | P2b-01 §1 | `Vfs` 트레이트 메서드 목록 | B2의 해제 상한·읽기 전 검사·완료 요약 안내·압축 나가기를 §1 시그니처만으로는 엔진이 알 수 없다 | **기본 구현이 있는 메서드만 추가**(#2와 같은 방식): `Vfs::check_readable`(기본 Ok), `Vfs::limits`(기본 None, `ArchiveConfig`), `Vfs::note`(기본 None), `Vfs::exit_to`(기본 None). 동결 시그니처 불변 | 구현자 판단(가산적) |
| 8 | 2026-12-22 | P2b-02 §6 | 읽을 수 없는 항목은 이름 앞 `!`와 `theme.broken` | `Entry` 구조체 리터럴이 동결(필드 추가 불가)이라 표시용 플래그를 실을 곳이 없다 | `Entry::UNREADABLE`(= `mode`의 24번 비트)를 표시 플래그로 쓰고, `ui/panel.rs`가 `@`(링크)와 같은 방식으로 `!`를 앞에 붙여 그린다. 권한 표시·종류 비교는 하위 비트만 보므로 영향 없음. `Entry`/`EntryKind`에 `Clone` 파생 추가 | 구현자 판단 |
| 9 | 2026-12-22 | P2b-02 §4 | zip: `ZipArchive::by_index` 어댑터 | `ZipFile`이 아카이브를 빌려 쓰므로 `Box<dyn Read + Send>`로 돌려줄 수 없다 | 목록·메타는 `zip` 크레이트(중앙 디렉터리 해석)로 얻고, 내용은 중앙 디렉터리가 알려 준 지역 헤더 위치에서 직접 읽는다(저장/deflate, `flate2`, 체크섬은 `flate2::Crc`). 선언 크기+1 `Verified` 래퍼는 spec대로 적용. 새 의존성 없음 | 구현자 판단 |
| 10 | 2026-12-22 | P2b-02 §4 | tar `open_read`: 스트림을 열어 건너뛴 뒤 항목 리더 반환 | tar 항목 리더도 스트림을 빌려 쓴다 | 별도 스레드가 스캔하고 64 KiB 조각을 `sync_channel(4)`로 넘기는 리더를 돌려준다. 리더를 버리면 스레드가 중단된다 | 구현자 판단 |
| 11 | 2026-12-22 | P2b-01 §2 | `Effect::OpenArchive { panel, path, gen }`, `AppEvent::Opened` | 진행 표시·`OpenAsArchive`(내용 기준)에 필드/이벤트가 더 필요 | `OpenArchive`에 `by_ext: bool` 추가, 진행용 `AppEvent::OpenProgress { panel, gen, count }` 추가. 기존 이벤트·효과 모양은 불변 | 구현자 판단(가산적) |
| 12 | 2026-12-22 | P2b-02 §5 | 충돌/오류 대화상자 재사용 | 압축 해제 중 오류 대화상자의 `다시 시도`는 이미 소비한 스트림을 다시 열 수 없다 | 해제 중 파일 오류에서는 `다시 시도`를 `건너뛰기`로 처리한다(나머지 선택지는 동일). 계획 단계 오류(읽기 전 검사)는 기존대로 재시도 가능 | 구현자 판단(제한) |
| 13 | 2026-12-22 | P2b-02 §3.3 | 기존 대상이 심볼릭 링크이면 충돌 규칙(덮어쓰기 질문 → 링크 자체를 교체) | 파일 항목에는 그대로 구현. 디렉터리 항목이 기존 링크를 만나면 질문 없이 `종류가 달라 덮어쓸 수 없습니다` 오류(링크를 따라가지 않음) | 디렉터리는 링크를 교체하지 않는다(안전 우선) | 구현자 판단 |

## #6 결정 (설계자, 2026-12-22)
승인. `tests/vfs.rs`는 B1에서 새로 만든 파일이고, 두 테스트는 B1의 **임시 안내** 동작을 단언했다. 설계가 B2/B3에서 실제 동작으로 대체하라고 한 부분이므로 설계 충돌이 아니라 설계자(Claude)의 사전 정정 누락이다. 수정 범위는 해당 단언뿐: `cd a.zip`은 `Effect::OpenArchive`를 기대하고, `new_actions_*`는 팔레트 도달 가능성만 검증한다. B3에서 `Connect`/`Disconnect`/`cd sftp://`가 실제 동작이 되어도 이 테스트가 다시 깨지지 않도록 임시 안내(NOT_CONNECTED) 단언은 모두 제거했다. **같은 이유의 B3~B4 수정은 사전 승인**(임시 안내를 단언하는 B1 테스트에 한함, 다른 테스트는 불가).

## #14 tests/pty.py 하네스 경쟁 조건 수정 (설계자 승인, 2026-12-22)
`check()`가 `?1049l` 마커를 읽자마자 반환해, 종료 뒤 stderr로 나오는 `--cwd-file` 경고를 놓치는 간헐적 실패(B0~B2에서 3회 관찰)가 있었다. 단언은 그대로 두고 프로세스 종료 후 남은 출력을 읽도록만 고쳤다. 수정 후 연속 10회 통과.

## B3 구현 중 기록 (구현자, 2026-12-22) — 코드 작성 전 기록

| # | 문서/절 | 설계 내용 | 구현 | 구분 |
|---|---------|-----------|------|------|
| 15 | P2b-01 §2, P2b-03 §1.4 | `Effect::Connect { panel, target, gen }` | 새 효과라서 기존 시그니처는 없다. `target`을 문자열 대신 이미 검증한 `ConnectSpec { target: Target, identity: Option<PathBuf> }`로 싣는다(즐겨찾기의 identity·path를 함께 전달하려면 필요). 문자열 검증은 UI에서 ssh 실행 이전에 끝난다. `Effect::Disconnect { id }`를 추가(연결 레지스트리에서 닫기) | 구현자 판단(가산적) |
| 16 | P2b-03 §1.3 | 레지스트리는 앱 소유 `Connections` | 실행기(`main.rs`)와 워커 스레드가 공유해야 하므로 `sftp` 모듈의 프로세스 전역 레지스트리(`Mutex<HashMap<String, Arc<RemoteVfs>>>`)로 둔다. 키는 `user@host:port` + identity 경로의 정규화 문자열 | 구현자 판단 |
| 17 | P2b-03 §7 | Connect 대화상자 Enter: 목록에서 선택하면 즐겨찾기, 목록이 비었거나 입력이 대상 형식이면 입력값 | 두 조건이 겹칠 때(예: 입력 `dev`가 즐겨찾기 이름이자 ssh 별칭) 모호하다. 규칙: 사용자가 ↑↓/Tab으로 목록을 직접 고르지 않았고 입력이 올바른 대상 형식이면 입력값, 그 외 목록이 있으면 선택된 즐겨찾기, 목록이 비었으면 입력값(형식 오류 시 안내) | 구현자 판단(해석) |
| 18 | P2b-01 §2 | `act()`는 효과 하나만 돌려줌 | Disconnect처럼 패널 둘을 동시에 되돌리는 경우가 있어 `AppState`에 `queued` 효과 목록을 추가하고 `update`가 함께 내보낸다. `PanelState`에 `connecting: Option<String>`(접속 중 표시용) 추가 | 구현자 판단(가산적) |
| 19 | P2b-03 §3 | `RemoteVfs::open_read`는 취소 가능 | `Vfs::open_read`/`Read::read`에는 취소 토큰이 없다. 작업 엔진이 읽기 호출 사이에 취소를 확인하므로 한 번의 읽기 대기(최대 `request_timeout_secs`) 동안은 취소가 늦어질 수 있다. 목록·접속은 100ms 안에 취소된다 | 제한(동결 시그니처) |
| 20 | P2b-03 §8-4 | 서버 이름은 `/`·NUL 포함 시 무시 | 추가로 `.`/`..`, 빈 이름, 1024바이트 초과 이름도 무시(메모리 상한), 한 목록에서 무시된 항목을 포함해 `max_entries + 10000`개를 넘게 받으면 중단(무한 NAME 방어) | 구현자 판단(방어 강화) |
| 21 | P2b-03 §3 | 쓰기 메서드 | B3 범위 밖이므로 `create/mkdir/remove/rename`은 `Unsupported`(한국어 사유 포함) 반환, `caps` 쓰기 계열 전부 false. `error::describe`가 사유 문구가 있는 `Unsupported`를 그대로 보여 주도록 한 줄 추가. `msg::readonly(Remote)` 문구를 `읽기 전용 연결입니다(쓰기는 아직 지원하지 않습니다)`로 구체화 | 구현자 판단 |

## B4 구현 중 기록 (구현자, 2026-12-22)

| # | 문서/절 | 설계 내용 | 구현 | 구분 |
|---|---------|-----------|------|------|
| 22 | P2b-01 §0 (기존 테스트 수정 금지) | B3의 읽기 전용 거절을 단언하는 시험은 수정하지 않음 | B4가 의도적으로 쓰기를 켜므로 B3 시험 2곳의 읽기 전용 단언만 교체했다(설계자 사전 승인 범위: "B4가 대체하는 읽기 전용 거절 단언 1건"). (1) `tests/sftp.rs` `names_hidden_files_and_symlinks_are_shown` 끝의 5줄(`caps` 쓰기 계열이 false이고 `mkdir`이 `Unsupported`이며 메시지에 "읽기 전용" 포함)을 `caps` 쓰기 계열 true·exec false 단언 1줄로 교체. (2) `tests/pty_sftp.py`의 "읽기 전용: 삭제/새 폴더/이름 변경" 블록(F8/F7 후 '읽기 전용 연결입니다' 기대)을 "대화상자가 열리고 Esc로 닫으면 원격 파일 불변" 확인으로 교체. 그 밖의 기존 테스트 파일은 수정하지 않았다 | **사전 승인 범위 적용**(보고 필요) |
| 23 | P2b-03 §1.3 | 재연결: "레지스트리가 새 `Session`으로 교체" | 연결 객체를 `RemoteVfs`(같은 VFS ID)로 두고 그 안의 `Session`만 교체한다(`RemoteVfs.session: Mutex<Arc<Session>>`, `rebind`). 이유: 진행 중 작업(오류 질문 대기)과 두 패널이 잡고 있는 `VfsRef`가 그대로 새 세션을 써야 "재시도는 재연결 후에만 성공"이 성립한다. `RemoteVfs::session()`은 `&Arc<Session>`에서 `Arc<Session>`(복제)으로 바뀌었다(시험 호출 `.session().pid()`는 그대로 컴파일). 사용자가 `Disconnect`한 연결은 레지스트리에서 지우므로 새 연결(새 ID)이 된다 | 구현자 판단 |
| 24 | P2b-03 §4.4 | 끊김 알림 `ConnLost{conn, reason}` | `AppEvent::ConnLost { id: VfsId, reason }` 추가. 세션에 `watch(hook)`(세션당 1회 등록, 사용자가 닫은 경우 미호출)을 두고 `spawn_connect`가 등록한다. 연속 시간 초과(요청 시한을 3번 연속 넘김)는 끊김으로 본다 | 구현자 판단 |
| 25 | P2b-01 §3 허용 조합표 | 원격→원격은 같은 연결이어도 거절 | 프롬프트의 "같은 연결 내 이동(rename)"에 따라 **같은 연결 안의 이동(F6)만 허용**하고 서버 쪽 `rename`으로 처리한다. 복사와 다른 연결 사이의 이동은 기존 문구(`REMOTE_TO_REMOTE`)로 거절한다. 기존 시험(`allowed_combinations_table`은 서로 다른 ID, `same_remote_connection_is_still_rejected`는 복사)은 그대로 통과 | 프롬프트 해석(설계 표와 다름, 확인 요청) |
| 26 | P2b-03 §3 | 원격 `create`의 mode | 임시 파일은 `(mode & 0o777) \| 0o200`으로 열고 최종 권한·mtime은 `commit`의 SETSTAT(best-effort)으로 적용. 디렉터리 권한은 `Vfs::set_mode`(SETSTAT)로 내용을 채운 뒤 적용(기존 엔진 호출). setuid 등은 제거 | 구현자 판단 |
| 27 | Vfs 트레이트(동결) | 시그니처 불변 | 기본 구현이 있는 메서드 `is_lost()`, `server_label()`과 스레드 로컬 취소 토큰(`vfs::set_current_cancel/current_cancel`)을 추가했다. 작업 스레드(`ops::spawn_engine`)가 시작할 때 토큰을 지정하면 원격 읽기·쓰기 대기가 20ms 간격으로 취소를 확인한다(#19 제한 해소) | 구현자 판단(가산적) |
| 28 | — | `Write::write_all` 취소 | `write_all`은 `Interrupted`를 무한 재시도하므로 원격 라이터는 취소를 `Interrupted`가 아닌 오류("작업 취소")로 돌려준다(엔진이 `stopped`로 구분). 구현 중 이 무한 루프를 한 번 만나 고쳤다 | 구현자 판단 |
| 29 | `msg::readonly(Remote)` | `읽기 전용 연결입니다(쓰기는 아직 지원하지 않습니다)` | 원격이 쓰기 가능해졌으므로 `읽기 전용 연결입니다`로 줄임(`MemVfs` 읽기 전용 시험은 함수 값을 비교하므로 영향 없음) | 구현자 판단 |

## B6 구현 중 기록 (구현자, 2026-12-22) — 코드 작성 전 기록

| # | 문서/절 | 설계 내용 | 구현 | 구분 |
|---|---------|-----------|------|------|
| 30 | prompt B6 설정 | `[archive] name_encoding`을 `ArchiveConfig`에 두는 것이 자연스럽다 | 기존 `tests/archive.rs`(수정 금지)가 `ArchiveConfig { max_entries, .. }`를 **필드 전체 나열 리터럴**로 만들어 비교한다(1721행). 필드를 추가하면 그 시험이 컴파일되지 않는다. 따라서 `ArchiveConfig`는 그대로 두고 `Config.archive_name_encoding: NameEncoding`을 따로 둔다(설정 파일 키는 계약대로 `[archive] name_encoding`). `archive::open`/`open_in`의 기존 시그니처도 그대로(기본 `Auto`)이고, 모드를 받는 `open_with_encoding`/`open_in_with_encoding`을 추가했다. `spawn_open`도 기존 시험이 7개 인자로 호출하므로 그대로 두고 `spawn_open_with_encoding`(main.rs가 사용)을 추가했다 | 구현자 판단(기존 시험 보존) |
| 31 | prompt 이름 해석 | `decode_entry_name(raw, utf8_flag, mode)` | `zip` 크레이트 9가 일반 목적 비트(UTF-8 플래그)를 공개 API로 노출하지 않는다. zip은 `utf8_flag=false`로 호출하고 "유효한 UTF-8이면 변환 안 함" 규칙(2번째 조건)에 맡긴다. 플래그가 켜졌는데 UTF-8이 아닌 비정상 이름만 달라지며(auto에서 cp949 시도) 실무상 무시할 수 있다. 함수 인자는 계약대로 유지(tar는 항상 false) | 제한(공개 API 부재) |
| 32 | prompt B6 기본값 `auto` | 기본 동작은 `Auto` | 기존 `tests/archive.rs::non_utf8_names_keep_raw_bytes_on_extraction`(수정 금지)이 `archive::open`(모드 지정 없음)으로 CP949 이름 `b"\xb0\xa1\xb3\xaa.txt"`를 열어 원시 바이트 보존을 단언한다. 따라서 **모드 없는 기존 진입점(`open`, `open_in`, `spawn_open`)은 `Utf8`(변환 안 함)로 고정**하고, 앱은 설정(`archive_name_encoding`, 기본 `Auto`)을 `*_with_encoding` 경로로 넘긴다. 사용자가 보는 기본 동작은 계약대로 `auto`다 | 구현자 판단(기존 시험 보존) |

## #33 tests/common/sshd.rs 포트 경쟁 완화 (설계자 승인, 2026-12-22)
`free_port()`가 포트를 열었다 닫은 뒤 sshd 가 바인드하므로, 병렬 테스트가 같은 포트를 받아 서로의 sshd 에 붙는 경쟁 가능성이 있었다(전체 테스트 중 `closing_connections_leaves_no_ssh_processes`가 2회 간헐 실패, 부하 반복 14회에서는 재현 안 됨). 같은 프로세스에서 이미 배정한 포트를 다시 주지 않도록 고쳤다. 단언은 불변. 근본 원인을 확정하지는 못했다(가능성 높은 후보로서의 완화).
