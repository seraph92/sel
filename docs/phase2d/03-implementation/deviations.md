# Phase 2d deviations

## D1

| # | 날짜 | 문서/절 | 설계 내용 | 구현 | 구분 |
|---|------|---------|-----------|------|------|
| 1 | 2026-12-22 | P2d §공통(사전 승인 단언) | 원격↔원격 거절을 단언한 기존 단언만 갱신 | 아래 "수정한 기존 단언" 표의 7곳. 모두 원격↔원격 거절(`REMOTE_TO_REMOTE`) 또는 원격 F4 거절(`msg::EDIT`)을 허용 동작으로 바꾼 것이며 다른 단언·테스트는 건드리지 않았다 | 사전 승인 |
| 2 | 2026-12-22 | P2d D1-2 편집 | 크기 상한은 `view_max_bytes`와 별개인 `[remote] edit_max_bytes` | 내려받기 작업에 `JobKind::Edit(u64)`(상한 바이트 포함)와 업로드용 `JobKind::Save`, 서버 상태 통지용 `JobEvent::Fetched`, 저장 직전 조회용 `Effect::EditCheck`/`AppEvent::EditChecked`를 가산적으로 추가했다(기존 변형·시그니처 불변) | 구현자 판단(가산) |
| 3 | 2026-12-22 | P2d D1-2 | "mtime+크기+내용 해시 중 하나라도 다르면 변경" | 문구 그대로 구현했다. 따라서 내용이 같아도 편집기가 파일을 다시 저장해 mtime 이 바뀌면(`:w`만 한 경우 등) 저장 질문이 뜬다. 내용 해시만 보는 완화는 하지 않았다 | 설계 그대로(주의 문서화) |
| 4 | 2026-12-22 | P2d D1-2 충돌 방지 | 다운로드 시점의 원격 mtime·크기 기억 | 목록 항목이 아니라 내려받기 작업이 읽기 직전에 `stat_follow`로 얻은 값을 `JobEvent::Fetched`로 받아 쓴다(링크·낡은 목록에 의한 오탐 방지) | 구현자 판단 |
| 5 | 2026-12-22 | P2d D1-2 보존 | "임시 파일을 보존하고 경로를 안내, 종료 시 정리하지 않는다" | 시작 때 `cleanup_stale`이 죽은 PID 의 `sel-<pid>-<n>`를 지우므로, 보존 시 폴더 이름을 `sel-keep-<pid>-<n>`로 바꾼다(`StageDir::keep`). 이 이름은 정리 대상이 아니다. 사용자가 직접 지운다 | 구현자 판단 |
| 6 | 2026-12-22 | P2d D1-2 | 저장 질문 `[저장] [버리기]` | 기존 확인 대화상자(`Dialog::Confirm`)를 재사용하고 버튼 이름만 결정 종류에 따라 `저장`/`버리기`로 표시한다. `Esc`·`n`은 버리기와 같다(서버 불변, 임시 삭제) | 구현자 판단 |
| 7 | 2026-12-22 | P2d D1-2 | "서버 쪽 변경 충돌 시 추가 확인(기본 아니오)" | 아니오(또는 `Esc`)이면 편집 내용을 버리지 않고 보존 경로를 안내한다(작업 손실 방지). 서버에서 파일이 삭제된 경우도 충돌로 보아 같은 질문을 한다 | 구현자 판단 |
| 8 | 2026-12-22 | P2d D1-1 확인 문구 | `A서버에서 B서버로` | 대화상자 폭(60칸) 안에서 잘리지 않도록 두 줄로 나눈다: `N개 항목을 복사하시겠습니까?` + `sftp 서버(A)에서 서버(B)로`(같은 연결이면 `sftp 서버(A) 안에서`). 로컬→원격은 기존 한 줄 문구 그대로 | 구현자 판단 |
| 9 | 2026-12-22 | P2d D1-1 같은 서버 복사 | 설계에 없음 | 식별자가 없는 원격에서 "같은 파일" 판정(`plan::same`: 종류·크기·mtime)이 다른 폴더의 같은 이름·크기·시각 파일을 같은 파일로 오판해 복사가 막히는 문제를 고쳤다. 식별자가 없을 때는 경로(정규화 포함)도 같아야 같은 파일로 본다. 로컬(식별자 있음) 동작은 불변 | 결함 수정(원격↔원격에서 처음 드러남) |
| 10 | 2026-12-22 | P2d D1-1 시험 | "서로 다른 사용자 홈 디렉터리의 임시 sshd 2개" | 같은 계정으로 sshd 를 띄우므로 사용자 홈은 같다. 서버마다 별도 포트·호스트 키·설정·**서로 다른 루트 임시 디렉터리**를 써서 서버 두 대를 모사한다(연결 레지스트리 키가 ssh 설정 경로를 포함해 별개 연결이 된다) | 제한(환경) |
| 11 | 2026-12-22 | `msg::EDIT` | "압축/원격 파일은 편집할 수 없습니다" | 원격이 편집 가능해졌으므로 문구를 "압축 파일 안의 파일은 편집할 수 없습니다. 복사한 뒤 편집하세요"로 바꿨다(시험은 상수를 참조) | 설계 반영 |

## 수정한 기존 단언(정확히)

| 파일:위치(수정 전 줄) | 수정 전 | 수정 후 | 이유 |
|-----------------------|---------|---------|------|
| `tests/vfs.rs` `allowed_combinations_table` | `let rr = vfs::msg::REMOTE_TO_REMOTE;` 및 표 항목 `(R, R, Err(rr), Err(rr)),` | `let rr` 줄 삭제, 표 항목 `(R, R, Ok(()), Ok(())),` | 원격→원격 복사·이동 허용 |
| `tests/vfs.rs` `same_remote_connection_is_still_rejected` | `assert!(s.dialog.is_none());` + `assert_eq!(status(&s), vfs::msg::REMOTE_TO_REMOTE);` | `assert!(matches!(s.dialog, Some(Dialog::Input { .. })));` | 같은 연결 복사 허용(함수 이름은 그대로 둠) |
| `tests/vfs.rs` `shell_search_edit_and_enter_are_blocked_with_reason`(F4 부분) | `assert!(key(&mut s, KeyCode::F(4)).is_empty());` + `assert_eq!(status(&s), vfs::msg::EDIT);` | F4 가 `[Effect::StartJobVfs { .. }]`를 내는지 단언하고 `(s.job, s.dialog) = (None, None);`으로 뒤이은 단언을 위해 작업 상태를 비운다 | 원격 F4 편집 허용(원격 파일 F4 는 내려받기 작업 시작) |
| `tests/sftp_write.rs` `copy_confirmation_names_the_sftp_server_and_remote_copy_rules_are_enforced` | `assert_eq!(vfs::copy_guard(&a, &other, false), Err(vfs::msg::REMOTE_TO_REMOTE));` (+주석) | `assert_eq!(vfs::copy_guard(&a, &other, false), Ok(()));` | 원격 복사 허용 |
| `tests/sftp_write_ui.rs` `same_connection_move_is_allowed_but_copy_and_other_connection_moves_are_rejected` (복사 부분) | `assert!(s.dialog.is_none());` + `assert_eq!(status(&s), vfs::msg::REMOTE_TO_REMOTE);` | `assert!(matches!(s.dialog, Some(Dialog::Input { .. })));` | 같은 연결 복사 허용 |
| 같은 함수(다른 연결 이동 부분) | 위와 같은 두 줄 | `assert!(matches!(s.dialog, Some(Dialog::Input { .. })));` | 다른 연결 사이 이동 허용 |
| 위 두 곳의 주석 | `// 복사는 거절`, `// 다른 연결 사이의 이동은 거절` | `// 복사도 허용(P2d)`, `// 다른 연결 사이의 이동도 허용(P2d)` | 주석 정정 |

archive.rs 의 `msg::EDIT` 단언(압축 F4)은 불변이다(압축 편집은 계속 불가).

## D2

| # | 날짜 | 문서/절 | 설계 내용 | 구현 | 구분 |
|---|------|---------|-----------|------|------|
| 12 | 2026-12-22 | P2d §공통(사전 승인 단언) | 이번 단계가 의도적으로 바꾸는 동작의 기존 단언만 갱신 | 아래 "D2에서 수정한 기존 단언" 표의 2곳. `.7z`/`.rar`/`.tar.bz2`가 "미지원"이던 단언을 새 지원에 맞게 바꾼 것이며 다른 단언은 건드리지 않았다 | 사전 승인 |
| 13 | 2026-12-22 | P2d D2 `[archive] tools` | 설정 키 `tools`(table) | `ArchiveConfig`는 `Copy`이고 기존 시험이 구조체 리터럴로 만들어 필드를 추가할 수 없어(동결 시그니처) `Config.archive_tools`(별도 필드)에 두고, 설정 적용 시(`Settings::apply`, 시작·`ReloadConfig`) 전역 `archive::tools::set_global`로 반영한다. 압축을 여는 시점의 표를 `ArchiveVfs`가 복사해 보관하므로 이미 열린 압축에는 변경이 반영되지 않는다(name_encoding과 같은 규칙) | 구현자 판단 |
| 14 | 2026-12-22 | P2d D2 도구 값 검증 | 경로 문자열만, 인자 불가 | 빈 문자열·제어 문자는 거절, 공백이 든 값은 그 경로가 실제 파일일 때만 허용(`"xz -T4"` 같은 인자 붙임 거절). 실행은 항상 `Command::new(경로)`라 인자로 해석되지 않는다. 지정 경로가 존재하지 않거나 실행할 수 없으면 PATH 로 되돌아가지 않고 `이 형식은 '<명령>' 명령이 필요합니다` | 구현자 판단 |
| 15 | 2026-12-22 | P2d D2 7z 이름 인자 | `7z e -so -y -- <파일> <내부경로>` | 여기에 `-spd`(와일드카드 해석 끄기)를 더했다. 7z 는 내부 경로의 `*`·`?`를 와일드카드로 해석하므로 이름에 그런 글자가 있으면 다른 항목이 함께 나올 수 있다 | 보안 보강 |
| 16 | 2026-12-22 | P2d D2 개행 이름 | "개행 포함 이름은 해당 항목을 안전하지 않은 항목으로 제외" | 구현 + 보강: 이름의 개행이 `-slt` 목록을 속여 가짜 속성·가짜 항목을 만들 수 있으므로, 이어지는 줄·중복 속성·불완전 항목이 보이면 그 항목과 **바로 다음 항목**까지 숨긴다(`안전하지 않은 항목 N개 숨김`에 합산) | 보안 보강 |
| 17 | 2026-12-22 | P2d D2 목록 헤더 암호화 | 설계에 없음 | 목록까지 암호화된 7z 는 `7z l`이 암호를 물으므로(표준 입력은 닫아 둠) `암호로 보호된 목록을 가진 압축은 지원하지 않습니다`로 실패시킨다 | 구현자 판단(설계 공백) |
| 18 | 2026-12-22 | P2d D2 7z 읽기 | 항목마다 자식을 띄우는 기본 `read_batch` | 기본 구현 대신 7z 전용 분기에서 취소 토큰을 자식 감시에 연결(일괄 읽기 도중 취소 시 즉시 kill). 동작은 항목마다 자식 하나로 같다 | 구현자 판단 |
| 19 | 2026-12-22 | P2d D2 시험 | 7z 악성 이름 시험은 "가능한 범위" | `7z a`가 `..`·절대 경로·개행 이름을 만들지 못해(스스로 정리함) 악성 이름은 tar+xz 로 실제 샘플을 검증하고, 7z 쪽은 `7z l -slt` 고정 출력 문자열 파서 시험(`../`, 절대 경로, 개행 위조)으로 검증했다 | 제한(환경) |
| 20 | 2026-12-22 | P2d D2 7z 링크 | 링크는 건너뜀 | `7z a -snl`로 만든 링크는 `lrwxrwxrwx` 속성으로 보여 링크로 분류·건너뛴다. `-snl` 없이 만든 7z 는 링크를 따라가 일반 파일로 저장되므로 링크가 아니다(도구 동작) | 도구 동작 |

## D2에서 수정한 기존 단언(정확히)

| 파일:위치 | 수정 전 | 수정 후 | 이유 |
|-----------|---------|---------|------|
| `tests/archive.rs` `extension_classification_and_unsupported_formats` | 미지원 목록 `("a.7z", ".7z"), ("a.rar", ".rar"), ("a.tar.bz2", ".tar.bz2"), ("a.xz", ".xz"), ("a.gz", ".gz")` | `("a.bz2", ".bz2"), ("a.xz", ".xz"), ("a.gz", ".gz")` | `.7z`·`.rar`·`.tar.bz2`가 지원 형식이 됨(`unsupported_message(".7z")` 문구 단언은 순수 문자열 함수라 그대로) |
| `tests/archive.rs` `enter_cd_and_open_as_archive_open_archives` | `write(.., "x.7z", b"7z\xbc\xaf\x27\x1c")`, `cursor_to(.., "x.7z")`, 상태 `지원하지 않는 압축 형식입니다(.7z)` | `x.xz`(`\xfd7zXZ\x00`), `cursor_to(.., "x.xz")`, 상태 `지원하지 않는 압축 형식입니다(.xz)` | Enter 시 미지원 안내를 확인하는 시험이므로 계속 미지원인 단독 `.xz` 로 대체 |

## D3

| # | 날짜 | 문서/절 | 설계 내용 | 구현 | 구분 |
|---|------|---------|-----------|------|------|
| 21 | 2026-12-22 | P2d §공통(사전 승인 단언) | 의도적으로 바뀌는 동작의 기존 단언만 갱신 | **D3에서 수정한 기존 단언은 없다.** 기존 테스트 파일은 하나도 수정하지 않았다(새 테스트는 `tests/sftp_auth.rs`, `tests/sftp_auth_ui.rs`, `tests/pty_sftp_auth.py`) | 사전 승인 범위 미사용 |
| 22 | 2026-12-22 | P2d D3 즐겨찾기 `interactive` | 즐겨찾기 항목 `interactive = true` | `Bookmark`는 테스트가 구조체 리터럴로 만들고 `ConnectSpec`도 같아서(동결 시그니처) 필드를 추가할 수 없다. 대신 `Config.interactive_bookmarks`(켠 즐겨찾기 이름 목록)와 `Config::remote_for(&ConnectSpec)`를 두어, 접속 효과를 실행할 때(`main.rs`) 같은 대상·같은 `identity`의 켜진 즐겨찾기가 있으면 그 접속의 `RemoteConfig.interactive_auth`만 켠다. 같은 대상을 대화상자에 직접 입력하거나 `cd sftp://`로 접속하면 즐겨찾기 플래그는 적용되지 않는다(전역 설정만) | 구현자 판단 |
| 23 | 2026-12-22 | P2d D3 마스킹 규칙 | `password`/`passphrase`/`verification code`가 있으면 마스킹 | 그 밖의 알 수 없는 프롬프트(예: `Enter PIN:`, 사용자 정의 키보드 대화형 질문)도 **마스킹**한다. 평문으로 보이는 입력란은 만들지 않는다(기본 안전). `(yes/no`는 예/아니오, ssh가 `SSH_ASKPASS_PROMPT=confirm`을 주면 예/아니오, `=none`이면 안내(확인 후 계속)로 처리 | 보안 보강 |
| 24 | 2026-12-22 | P2d D3 소켓 프로토콜 | `토큰\n프롬프트\n` | 프롬프트에 개행이 있어(호스트 키 확인은 여러 줄) 줄 구분으로는 안전하지 않다. `토큰\n힌트\n길이\n` + 프롬프트 바이트로 보내고 응답은 `O<텍스트>`(응답)·`N`(아니오)·`C`(취소). `힌트`는 ssh가 주는 `SSH_ASKPASS_PROMPT` 값(없으면 빈 줄)이다. 프롬프트 8 KiB·응답 4 KiB 상한 | 구현자 판단 |
| 25 | 2026-12-22 | P2d D3 호스트 키 `아니오` | "사용자가 명시적으로 yes 를 고른 경우에만 yes 전달" | 아니오(및 `Esc`)는 ssh 에 `no`(confirm 힌트면 종료 코드 1)를 돌려주고 접속은 호스트 키 실패로 끝난다. 암호 프롬프트의 `Esc`/`Ctrl+C`는 **접속 시도 전체**를 취소(`취소`)한다(응답 취소 뒤 ssh 가 다시 묻지 않도록 연결의 취소 토큰을 건다) | 구현자 판단 |
| 26 | 2026-12-22 | P2d D3 접속 시간 제한 | 설계에 없음 | 대화형 접속은 사용자가 입력하는 시간이 필요해 SFTP 핸드셰이크 제한을 `connect_timeout_secs+10`초 대신 600초로 늘린다(취소는 언제나 가능). 비활성 접속은 불변 | 구현자 판단(설계 공백) |
| 27 | 2026-12-22 | P2d D3 `SSH_ASKPASS` 프로그램 | 현재 실행 파일 | 기본은 `current_exe()`이고, 시험이 `sel` 바이너리를 가리키도록 `Interactive.program`(선택)으로 덮을 수 있다. 환경변수 덮어쓰기는 만들지 않았다 | 시험 가능성 |
| 28 | 2026-12-22 | 공개 API 가산 | 동결 시그니처 유지 | `sftp::connect_with`, `sftp::session::connect_with`, `sftp::interpret_error_in`, `sftp::askpass::*`, `AppEvent::AskPass`, `Dialog::AskPass`, `RemoteConfig.interactive_auth`(시험은 `..Default::default()` 사용)를 **추가**만 했다. 기존 `connect`·`session::connect`·`interpret_error`는 시그니처 불변이며 대화형 없이 동작한다 | 가산 |
