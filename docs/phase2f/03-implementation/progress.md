# Phase 2f 진행

- [x] `Action::SwitchProfile`(`switch_profile`, `키 프로파일 변경`), 기본 키 없음, 팔레트로 도달
- [x] 선택 대화상자(`src/app/profile.rs`, `src/ui/dialog.rs`): 현재 `●`, 커서 시작=현재, `↑↓`/`1~3`/`Enter`/`s`/`Esc`
- [x] 적용: 사용자 `[keys]` 유지, 대기 중 접두 초기화, 상태 메시지, 새 프로파일 경고 표시
- [x] `profile_override`: `ReloadConfig` 뒤에도 유지, 저장하면 해제
- [x] 저장: `config::save_keys_profile`(줄 단위 최소 수정, 검증, 원자 교체, 권한 유지, 심볼릭 링크 대상 수정, 파싱 불가 거부)
- [x] `--keys`/`SEL_KEYS` 지정 시 저장 안내 문구
- [x] README(키 표 행, 프로파일 절, 로드맵)
- [x] 시험: `tests/profile_switch.rs`(12개), `tests/pty_profile.py`

## 미구현/제한
- 사용자 정의 프로파일은 목록에 없다(고정 3개).
- 저장은 `[general]`이 인라인 표(`general = {…}`)이거나 점 표기(`general.keys = …`)이면 자동 수정하지 않고 거부한다.
- `[general] keys`의 값 뒤 주석은 보존하지만, 값이 따옴표 문자열이 아닌 비정상 형태이면 주석이 사라질 수 있다(검증은 통과한 경우에만 기록).
- 저장 경로는 시작 시 결정한 설정 파일(없으면 첫 후보 경로). 실행 중 설정 파일이 새로 생겨도 경로는 바뀌지 않는다.
