# P2b-04 구현 계획

- 상태: **승인됨 (2026-12-22)**
- 구현 주체: Codex 또는 구현 서브에이전트. 계약은 이 문서와 P2b-01~03, 그리고 `AGENTS.md`.
- 기록 위치: `docs/phase2b/03-implementation/`의 `progress.md`, `deviations.md`, `questions.md`.

## 1. 공통 규칙

1. 마일스톤 완료 조건: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `python3 tests/pty.py`, `SEL_TEST_VIM=1 python3 tests/pty.py` 통과. 로컬 성능 회귀는 `tests/large_dir.py`(release)로 확인(±20%).
2. 마일스톤마다 커밋. 측정 수치·테스트 개수를 `progress.md`에 기록.
3. 새 `unsafe` 금지. 새 의존성은 **`zip`·`tar`·`flate2` 3개만**(B2에서 추가, `default-features = false` 등 P2b-02 §2 준수). 그 외 필요가 생기면 멈추고 `questions.md`.
4. 화면 폭 계산은 `src/text`만. 사용자 대면 문자열은 한국어.
5. 기존 테스트 **파일 수정 금지**(기대값뿐 아니라 컴파일되는 형태도 유지, P2b-01 §0). **사전 승인된 예외**: `Action::ALL` 길이 36→39(`Connect`, `Disconnect`, `OpenAsArchive` 추가)와 그에 따른 profiles 테스트의 노출 개수. `deviations.md`에 기록하고 그대로 진행한다. 이외의 기대값 변경은 코드 변경 전에 기록하고 멈춰서 보고한다.
6. 설계와 다르게 해야 하면 코드 전에 `deviations.md`에 기록하고 보고, 모호하면 `questions.md`.
7. 구현하지 못한 것은 `progress.md`에 `미구현/제한`으로 정직하게 적는다.
8. ⛳ 표시 마일스톤 완료 시 멈추고 보고서를 쓰고 사용자 확인을 기다린다.

## 2. 신규 액션·키·설정

| 액션 | classic | mac | remote | 비고 |
|------|---------|-----|--------|------|
| `Connect` | `ctrl+k` | 팔레트 | 팔레트 | 모든 프로파일에서 `cd sftp://…`도 가능 |
| `Disconnect` | 팔레트 | 팔레트 | 팔레트 | |
| `OpenAsArchive` | 팔레트 | 팔레트 | 팔레트 | 확장자와 무관하게 내용(매직)으로 열기 |

- `Action::ALL` 39개, 모든 프로파일에서 팔레트로 도달 가능, 충돌/금지 chord 검사 통과.
- README 키 표(`tests/readme.rs`의 `documented_keys_match_profiles`)에 classic `Connect` 행 추가.
- 설정 섹션 `[archive]`, `[remote]`, `[[remote.bookmarks]]`는 `src/config.sample.toml`(주석 처리)과 `--check-config`, `ReloadConfig`에 반영한다.

## 3. 마일스톤

### B0. VFS 리팩터링 (동작 불변) — P2b-01 §1~3, §6
- `src/vfs/{mod.rs, local.rs}` 신설: `Vfs` 트레이트, `VfsRef`, `Location`, `Caps`, `Cancel`, `ListOut`, `Writer`, `LocalVfs`.
- `PanelState`에 `vfs/pending_vfs/previous_vfs/last_local` 필드 **추가**(기존 `cwd/pending/previous` 타입 유지), `fs::listing`의 정렬·`..`을 `vfs::finish_listing`으로 옮기고 기존 `listing::list/spawn`은 그것을 쓰는 로컬 래퍼로 유지. `Entry`는 변경 없음(알 수 없음 = 센티넬 값).
- `ops`의 일반 엔진이 `JobVfs`를 받게 하고 기존 `spawn/spawn_with`는 로컬 래퍼로 유지, `Effect::StartJobVfs` 추가.
- `PanelState::local_path()`를 로컬 전용 호출부(exec/search/cwd_file/편집기/RunFile)에 적용.
- 이 마일스톤에는 **새 사용자 기능이 없다.** 기존 92개 테스트(기대값 불변)와 성능이 합격 기준.
- 수용: P2b-01 §8의 1~3.

### B1. MemVfs + 위치 UI + 가드 — P2b-01 §4~5, §7
- 테스트 전용 `MemVfs`, 허용 조합 표 검사, 비로컬 가드와 안내 메시지, `cd` 확장(VFS 내 해석), 패널 제목/배지 표시, `last_local`/`--cwd-file`, `Stage` 작업과 임시 디렉터리 관리.
- 새 액션 3개를 `Action`/프로파일/팔레트/README에 추가(동작은 아직 "준비 중" 대신 B2/B3에서 연결; B1에서는 `OpenAsArchive`/`Connect`/`Disconnect`가 `이 기능은 아직 연결되지 않았습니다` 안내만 한다).
- 수용: P2b-01 §8의 4~5. ⛳ **사용자 확인**(리팩터링 회귀가 없는지, 로컬 사용 감각이 그대로인지).

### B2. 압축 파일 — P2b-02
- 의존성 3개 추가, `src/archive/{mod.rs, index.rs, zip.rs, tar.rs, name.rs}`, `OpenArchive`/`Opened` 이벤트, 색인 진행·취소, `read_batch`(tar 순차), 복사(해제) 규칙, Stage 연결(F3), `[archive]` 설정, `OpenAsArchive` 액션, 읽기 전용 거절 메시지.
- 수용: P2b-02 §8의 1~15. ⛳ **사용자 확인**.

### B3. SFTP 프로토콜·연결·탐색 — P2b-03 §1~4(읽기), §5~7(연결 UI)
- `src/sftp/{mod.rs, wire.rs, session.rs, vfs.rs, target.rs}`, `Connect` 대화상자(즐겨찾기 포함), `cd sftp://`, 목록/stat/읽기(F3 Stage, 다운로드 복사), 오류 해석표, `tests/common/sshd.rs` 통합 테스트 인프라, 가짜 서버(악의적 응답) 테스트.
- 수용: P2b-03 §9의 1, 2, 3, 6(읽기 쪽), 8, 9, 10, 11.

### B4. SFTP 쓰기·작업·끊김 — P2b-03 §3(쓰기), §4.2, §4.4
- 업로드, mkdir/삭제/이름 변경/이동, 원자적 교체, 끊김·재연결·`Disconnect`, 종료 정리.
- 수용: P2b-03 §9의 4, 5, 6, 7, 12. ⛳ **사용자 확인**(실제 SSH 서버로 확인).

### B5. 최종 검증과 문서
- README(압축·SFTP 사용법, 설정, 보안 주의, 알려진 제한 — CP949 이름, 비밀번호 인증 없음, 원격 편집 없음, 원격↔원격 없음), `docs/phase2b/03-implementation/summary.md`(요구사항 FR-10, FR-11, FR-18, NFR-12~18 상태표와 수용 기준 체크리스트), 최종 점검 기록, 사용자 실환경 확인 절차. ⛳ **사용자 확인**.

## 4. 사용자 실환경 확인 포인트(예정)

- B1: 기존 로컬 사용 전반(이동·복사·삭제·검색·히스토리), 두 패널 교환.
- B2: 실제 zip/tar.gz(한글 이름 포함, 가능하면 CP949 zip으로 제한 동작도) 탐색·복사·F3.
- B4: 평소 쓰는 SSH 서버(키/에이전트 설정 상태)에 접속, 다운로드/업로드/삭제/끊김(네트워크 끊기) 동작, 호스트 키 미등록 시 안내문.

## 5. 위험 대응 요약

| 위험 | 대응 |
|------|------|
| B0가 로컬을 깨뜨림 | B0는 새 기능 없이 회귀 테스트·성능으로만 합격 판정, B1에서 사용자 확인 |
| `read_batch`와 충돌 대화상자의 상호작용(스트림이 열린 채 대기) | B2 테스트 9번과 충돌 시나리오 테스트(덮어쓰기/건너뛰기/중단) |
| 통합 테스트 환경 의존(`sshd`) | 없으면 건너뛰기 + 가짜 서버/프레이밍 단위 테스트가 핵심 로직 방어 |
| 일정 | 마일스톤 단위로 ⛳ 확인, 필요하면 B4를 분할 |
