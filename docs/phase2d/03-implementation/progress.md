# Phase 2d 진행 기록

## D1 원격↔원격 복사, 원격 편집(F4) — 완료 (2026-12-22)

### 변경
- `vfs::copy_guard`: 원격↔원격 거절 제거(같은 연결 이동=서버 rename, 그 외=스트리밍 중계 + 이동은 복사 성공 항목만 원본 삭제). 엔진은 이미 일반화되어 있어 가드와 문구만 바꿨다. `plan`/`copy`의 "같은 파일" 판정이 식별자 없는 원격에서 오판하던 것을 경로 비교로 보강(deviations 9).
- 확인 대화상자: 원본·대상이 모두 원격이면 `sftp 서버(A)에서 서버(B)로`(같은 연결은 `안에서`) 두 줄.
- 원격 편집: `src/app/edit.rs`(상태 기계), `JobKind::Edit(u64)`/`Save`, `JobEvent::Fetched`, `Effect::EditCheck`, `AppEvent::EditChecked`, `StageDir::keep`, `[remote] edit_max_bytes`(기본 16 MiB, 잘못된 값 경고+기본값, `config.sample.toml`, `--check-config`, `ReloadConfig` 경로는 기존 `[remote]` 처리 재사용).
- README: 원격 제한 목록에서 "원격 편집 없음"/"원격↔원격 복사 불가" 제거, 사용법·주의 추가. `01-vfs.md` §3 표 정정.

### 시험
- 새 파일: `tests/remote_copy.rs`(8), `tests/remote_edit.rs`(8), `tests/pty_remote_edit.py`. 전체 `cargo test` 309개 통과(새 16개).
- 두 서버(sshd 2개) 시나리오: A→B 복사 해시 일치(디렉터리·한글 이름·권한), A→B 이동(성공 시 원본 삭제, 대상 쓰기 실패 시 원본 유지), 같은 서버 복사(충돌 질문 유지·자기 자신 복사 거절·같은 연결 이동 rename), 취소 시 양쪽 `.sel-part` 정리, 대상 서버 끊김(재시도→재연결→해시 일치), 원본 서버 끊김(중단·원본 유지), 앱 UI 확인 문구.
- 편집 시나리오: 한글 이름 저장(권한 유지·임시 삭제), 변경 없음(질문 없음), 버리기(서버 불변), 서버 쪽 변경 충돌(기본 아니오·보존 경로 안내·`y`면 덮어쓰기), 편집기 실행 오류, 크기 상한, 끊김 시 보존, 업로드 실패 시 보존, 설정 검증.
- 실제 PTY(`tests/pty_remote_edit.py`, EDITOR/VISUAL=시험용 스크립트): 서버 A→B 복사(5 MiB 해시)·이동, F4 저장/변경 없음/충돌 보존 확인.
- 게이트: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `tests/pty.py`, `SEL_TEST_VIM=1 tests/pty.py`, `pty_subshell.py`, `pty_archive.py`, `pty_archive_cp949.py`, `pty_sftp.py`, `pty_sftp_write.py` 통과. release `large_dir.py` 첫 목록 128.5~129.2ms(기준 ≈129ms).
- 프로세스 누수: 시험 뒤 `pgrep`로 sshd/ssh/sel 0개, 시험 안에서도 연결 자식·리스너 소멸 확인(`no_process_*` 시험 2개).

### 제한(미구현 포함)
- 편집기가 열려 있는 동안의 서버 쪽 변경은 저장 직전 한 번만 비교한다(잠금 없음, 비교와 업로드 사이의 짧은 틈은 남는다).
- 변경 판정은 mtime+크기+해시 중 하나라도 다르면 변경이라 `:w`만 해도 질문이 뜬다(deviations 3).
- 저장 직전 조회 중(수 ms)에 종료하면 편집 내용이 보존되지 않는다. 링크를 통해 연 파일은 링크 대상 파일을 교체한다.
- 임시 파일 보존 폴더(`sel-keep-*`)는 자동으로 지워지지 않는다.
- 한 번에 편집은 한 건. 서버 두 대는 같은 계정·같은 호스트의 sshd 2개로 모사했다(deviations 10). 서로 다른 실제 서버·실제 암호/에이전트 인증은 사용자 확인 항목.

## D2 추가 압축 형식(시스템 도구 경유) — 완료 (2026-12-22)

### 변경
- 새 모듈 `src/archive/tools.rs`(도구 탐색·`[archive] tools` 덮어쓰기·자식 프로세스 관리: `ToolReader`가 표준 출력을 `Read`로 노출, 취소 감시 스레드가 10ms 안에 `kill`, EOF/오류/`Drop`에서 `kill`+`wait`, 표준 오류 꼬리 2 KiB를 오류 문구에 포함, 표준 입력은 닫음), `src/archive/sevenz.rs`(`7z l -slt -ba` 파서·`7z e -so` 항목 읽기).
- `tar.rs`: gzip 자리를 일반화한 `Comp`(Plain/Gz/Tool). `bzip2|xz|zstd -dc -- <절대경로>` 표준 출력을 기존 tar 읽기기에 연결해 색인·`read_batch`(한 번의 순차 스캔)·취소·`Verified` 크기 방어를 그대로 재사용.
- `index.rs`: `Format`에 `TarBz2/TarXz/TarZst/SevenZip`, `ArcEntry.raw`(7z에 넘길 원래 이름). `mod.rs`: 확장자 표·매직 바이트 판별(bzip2 `BZh`, xz, zstd, 7z, rar)·`open_in_with_tools`(기존 시그니처 유지)·7z는 항목마다 열기. `.tar.bz2/.tar.xz/.7z/.rar` 미지원 안내 제거(단독 `.bz2/.xz/.gz`만 미지원).
- 설정: `[archive] tools = { bzip2/xz/zstd/7z = "경로" }`(경고+기본값, `--check-config`·`ReloadConfig`는 기존 경로, `config.sample.toml`). README 형식 표·도구 요구 사항·제한 갱신.
- 새 의존성 0, 새 `unsafe` 0.

### 시험
- 새 파일 `tests/archive_more.rs`(28개), `tests/pty_archive_more.py`. 전체 `cargo test` 338개 통과(실패 0). 기존 단언 수정 2곳(deviations 12 표 참조).
- 형식별: tar.bz2/tar.xz/tar.zst 각각 한글·공백·`-`로 시작·`*?` 이름 목록/읽기/복사(해제)/큰 파일 해시/빈 폴더/링크 건너뜀/한 번의 스캔(`stream_opens`=1), 짧은 확장자(`.tbz2 .tbz .txz .tzst`)·내용 판별(`OpenAsArchive` 경로)·확장자 불일치 오류, 색인 캐시 재사용. 7z: 한글·공백·대시·와일드카드 이름 목록/읽기/복사, C 로케일에서도 UTF-8 이름, 링크(`-snl`) 건너뜀, 암호화 항목 `!`+읽기 시 `암호화된 항목은 지원하지 않습니다`, 헤더 암호화는 즉시 `암호로 보호된 목록…` 오류. RAR: `7z l -slt` 고정 출력 파서 시험(폴더/파일/암호화/링크/장치/`..`/절대 경로).
- 도구 부재: `[archive] tools`를 없는 경로로 지정 시 4개 도구 모두 `이 형식은 '<명령>' 명령이 필요합니다. 설치하세요`. 지정 경로가 실제로 쓰이는지(가짜 xz 래퍼 호출 기록에서 `-dc -- <경로>` 확인).
- 보안(악성 샘플): tar+xz 로 `../`, `a/../../`, 절대 경로, `C:\`, 개행 이름, 밖을 가리키는 심볼릭 링크 아래 항목을 직접 조립 — 안전하지 않은 항목은 숨김 문구로 알리고 해제해도 목적지 밖에 새 파일이 없음. 7z 목록 위조(개행으로 가짜 속성·가짜 항목, 이어지는 줄, 빈 줄 분할)는 고정 출력 시험으로 항목과 다음 항목까지 숨김. 선언 크기 위조(끊긴 tar)·손상 입력(절단·비트 반전·잡음·빈 파일·tar 아닌 내용; xz/bz2/zst/7z/rar)은 패닉·정지 없이 오류. 도구 실패 시 표준 오류 꼬리가 오류에 포함됨.
- 성능·취소: 2 GiB 단일 항목 tar.zst 색인 도중 취소 → 취소 후 색인 종료까지 약 0.4 ms(기준 100ms), 자식 소멸 확인. 큰 항목 리더를 읽다 `drop`/일괄 읽기 중 취소해도 자식 즉시 종료. 7z 6,060개 항목(60폴더×100파일) 색인 약 129 ms, 솔리드 7z 마지막 항목 읽기 약 11 ms(작은 항목).
- 실제 PTY(`tests/pty_archive_more.py`): `.tar.xz`와 `.7z`를 진입/목록/폴더 이동/F3 보기(0700 임시 삭제)/복사(폴더·빈 폴더·파일 해제, 링크 1개 건너뜀 요약)/나가기/`--cwd-file`까지 통과.
- 게이트: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`(338), `tests/pty.py`, `SEL_TEST_VIM=1 tests/pty.py`, `pty_subshell.py`, `pty_archive.py`, `pty_archive_cp949.py`, `pty_archive_more.py`, `pty_sftp.py`, `pty_sftp_write.py` 통과. release `large_dir.py` 첫 목록 128.6~129.8 ms(기준 ≈129ms).
- 프로세스 누수: 시험마다 임시 디렉터리 경로를 표식으로 `pgrep -af`로 확인(자식 0). 종료 후 `xz/bzip2/zstd/7z/sel` 프로세스 0개(기존 시스템 sshd·ssh-agent 는 시험과 무관).

### 제한(미구현 포함)
- **RAR 실제 열기는 검증하지 못했다**(샘플 생성 도구 없음). 고정 출력 파서 시험만 했다. 실제 `.rar` 열기는 사용자 확인 항목(Q-D2-1). 설치된 7z 가 RAR 을 지원하지 않으면 도구 오류 문구가 보인다.
- 솔리드 7z 는 항목 하나를 읽을 때도 앞쪽을 풀어야 해서 느릴 수 있고, 다중 복사는 항목마다 `7z`를 실행한다(tar 계열처럼 한 번의 스캔이 아님).
- 헤더 암호화 7z 는 열지 않는다. 다중 볼륨·중첩 압축 미지원. 단독 `.zst`/`.bz2`/`.xz`는 미지원.
- 도구 프로세스는 프로세스 그룹 단위가 아니라 자식 한 개를 죽인다(셸 래퍼 `exec` 방식인 7z·xz 등은 문제없음; 자식을 더 만드는 비표준 래퍼는 고아가 될 수 있음).
- tar 계열은 색인 때 스트림 끝(전체 무결성)까지 읽지 않고 tar 종료 표시에서 멈춘다(그 뒤 손상은 읽기 때 드러남).
- `[archive] tools` 변경은 이미 열린 압축에는 반영되지 않는다(새로 여는 압축부터).

## D3 SSH 대화형 인증(askpass 브리지) — 완료 (2026-12-22)

### 변경
- 새 모듈 `src/sftp/askpass.rs`(안전한 코드만): `Bridge`(0700 임시 디렉터리 + 0600 Unix 소켓 + `/dev/urandom` 16바이트 hex 1회용 토큰, 동시 프롬프트 1개, 토큰 불일치는 무응답 종료, 버리면 소켓·디렉터리 삭제), askpass 모드 `maybe_run`/`run`(환경변수 `SEL_ASKPASS_SOCK`·`SEL_ASKPASS_TOKEN`이 있고 인자가 정확히 1개일 때만; 설정·히스토리·TUI 없음), 응답 `Vec<u8>` + `wipe`(0 덮어쓰기, 최선의 노력).
- `session::connect_with`/`sftp::connect_with`: 켜진 접속에서만 ssh 환경에 `SSH_ASKPASS=<sel>`, `SSH_ASKPASS_REQUIRE=force`, 소켓·토큰을 주고 `BatchMode`·`NumberOfPasswordPrompts=0`을 빼고 `NumberOfPasswordPrompts=3`을 쓴다(`ConnectTimeout` 유지). 꺼져 있으면 기존 경로와 동일(`connect`는 시그니처 불변, ssh 인자 동일).
- 설정 `[remote] interactive_auth`(기본 false), 즐겨찾기 `interactive`(deviations 22), 잘못된 값 경고+기본값, `config.sample.toml`, `ReloadConfig`·`--check-config`는 기존 경로. 오류 표에 대화형 분기(`인증에 실패했습니다: 입력한 암호/응답이 올바르지 않습니다`, P2b-03 §6 갱신).
- 앱: `AppEvent::AskPass`, `Dialog::AskPass`(`src/app/askpass.rs`, `src/ui/dialog.rs`). 마스킹 입력(`●`), 예/아니오(기본 아니오, 명시적 예만 yes), 안내. 접속 중 패널에 `(인증 대기)`. 다른 대화상자가 열려 있으면 대기열, 접속이 끝난 질문은 버림. 메인 루프는 막히지 않는다(질문은 이벤트, 응답은 채널).
- README 대화형 인증 절·설정·제한 갱신. 새 의존성 0, 새 `unsafe` 0.

### 시험
- 새 파일 `tests/sftp_auth.rs`(15), `tests/sftp_auth_ui.rs`(9), 단위 3개(`askpass.rs`), `tests/pty_sftp_auth.py`. 전체 `cargo test` **365개 통과**(이전 338, 새 27, 실패 0). 기존 테스트 파일 수정 0.
- 시나리오(임시 sshd, 패스프레이즈 키 + `IdentityAgent none`): 올바른 패스프레이즈 → 접속·목록, 틀린 3회 → 정확히 3번 질문 후 대화형 실패 문구, Esc/Abort → `취소`·ssh 자식·소켓 디렉터리 정리, 응답 대기 중 바깥 취소, `StrictHostKeyChecking ask`: 아니오 → 호스트 키 실패·known_hosts 비어 있음, 예 → 등록 후 패스프레이즈 접속, 토큰 불일치(빈 토큰 포함) 거절·앱에 전달 안 됨, 동시 두 번째 프롬프트 거절, 소켓 0600/디렉터리 0700(질문 도중 확인), 토큰 매번 다름, 설정 꺼짐 → 기존 BatchMode 문구·질문 0건, 켠 설정이라도 브리지 없으면 BatchMode, ssh 인자 비교(인증 옵션 외 동일), askpass 모드(바이너리 실행: 응답 출력·종료 0/1, confirm/구형 yes·no, 환경변수 없음·토큰 없음·인자 2개면 일반 실행, 앱 없음 → 종료 1), 대화상자(마스킹 12글자 → `●`×12, 입력 글자가 화면에 없음, 백스페이스, Esc/Ctrl+C, 예/아니오 기본 아니오·`y`/`n`/Tab·Enter·무시되는 글자, 프롬프트 sanitize, 히스토리·명령줄·상태에 누출 없음, `(인증 대기)` 표시·해제, 대기열·낡은 질문 제거), 설정 파싱(전역·즐겨찾기·잘못된 값 경고·중복 이름·password 거부·샘플 문구).
- 실제 PTY(`tests/pty_sftp_auth.py`): 올바른 패스프레이즈 접속, 입력 중 화면 `●`만, 틀린 3회 문구, Esc 취소, 설정 꺼짐, 호스트 키 n/y.
- **암호 흔적 검사**(검사 코드로 증명): 접속 성공 직후(ssh 가 살아 있는 동안) 모든 `/proc/<pid>/cmdline`·`environ`과 임시 디렉터리 전체·브리지 기준 디렉터리·sshd 하네스 디렉터리의 모든 파일에서 패스프레이즈 바이트열을 찾아 0건. 같은 검사 코드가 일부러 심은 값은 찾아내는 대조군 시험 포함. ssh 의 `environ`에는 `SEL_ASKPASS_SOCK`이 있으나 암호는 없고 `cmdline`에 암호·토큰 없음. 실패 경로 오류 문구에도 입력값 없음. PTY 시험은 실행마다 무작위 가짜 값을 만들어(소스·명령줄에 값이 남지 않게) 화면·`/proc`·상태 폴더·임시 폴더를 검사해 0건.
- 게이트: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`(365), `tests/pty.py`, `SEL_TEST_VIM=1 tests/pty.py`, `pty_subshell.py`, `pty_archive.py`, `pty_archive_cp949.py`, `pty_sftp.py`, `pty_sftp_write.py`, `pty_sftp_auth.py` 통과. release `large_dir.py` 첫 목록 129.8 ms(기준 ≈129ms).
- 프로세스·소켓 누수: 모든 시험 후 `sshd`/`ssh`/`sel` 프로세스와 `sel-askpass-*` 디렉터리 0개(시스템 sshd 리스너·ssh-agent 는 시험과 무관). 시험 안에서도 매 시나리오 끝에 ssh 자식·브리지 디렉터리 소멸을 단언.

### 제한(미구현 포함)
- **실제 계정 암호(PAM)·키보드 대화형(OTP)·FIDO 확인은 이 환경에서 검증하지 못했다**(패스프레이즈 키로 같은 askpass 경로만 검증). Q-D3-1.
- 응답 지우기는 최선의 노력이다. 입력 이벤트·터미널·커널 버퍼의 사본은 지우지 못한다.
- 접속이 맺어진 뒤의 재인증(rekey 중 프롬프트)은 지원하지 않는다(브리지는 접속 시도가 끝나면 닫힌다). 끊긴 연결을 다시 접속하면 새로 묻는다.
- 즐겨찾기 `interactive`는 같은 대상·identity 의 즐겨찾기 접속에만 적용(deviations 22). 접속 대기 제한은 대화형일 때 최대 600초.
- OpenSSH 8.4 미만(`SSH_ASKPASS_REQUIRE` 없음)에서는 터미널이 없을 때만 askpass 를 쓰므로 동작이 다를 수 있다(sel 은 ssh 의 표준 입력을 파이프로 연결하므로 대체로 동작하나 검증하지 않음).
