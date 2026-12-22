# Phase 2f 설계와 달라진 점

## D1. 저장 위치: `[keys] profile` 대신 `[general] keys`
- 설계(01-switch-profile.md "저장")는 설정 파일 `[keys]` 표의 `profile = "<이름>"` 한 줄을 고치라고 했다.
- 실제 설정 파서(`src/config.rs`)에서 프로파일 이름은 `[general] keys = "classic|mac|remote"`이고, `[keys]` 표의 모든 항목은 "키 = 액션" 덮어쓰기로 해석된다. `[keys] profile = ...`을 쓰면 다음 실행에서 `keys."profile"`이 잘못된 키 경고를 내고 프로파일은 바뀌지 않아 기능이 성립하지 않는다.
- 변경: 저장은 `[general]` 표의 `keys = "<이름>"` 한 줄을 고친다(그 외 최소 수정·원자 교체·권한 유지·검증 규칙은 설계 그대로). README, 테스트, 문구도 이에 맞췄다.
- 설계 문서 자체는 수정하지 않았다(계약 문서). 이 항목이 정정 근거이다.

## D2. 숫자 키 `1~3`은 이동만 한다
- 설계 "위/아래/숫자 1~3로 이동·선택"의 "선택"을 커서 이동으로 해석했다(적용은 Enter 또는 s). 숫자 뒤에 `s`를 눌러 저장하는 흐름이 가능하도록 하기 위함이다. questions.md Q1 참고.

## D3. 사전 승인된 기존 단언 수정(정확히 2곳)
| 파일:줄 | 이전 | 이후 | 이유 |
|---|---|---|---|
| tests/input.rs:53 | `assert_eq!(Action::ALL.len(), 41);` | `assert_eq!(Action::ALL.len(), 42);` | `SwitchProfile` 액션 추가 |
| tests/subshell_unit.rs:280 | `assert_eq!(Action::ALL.len(), 41);` | `assert_eq!(Action::ALL.len(), 42);` | 동일 |

- 새 라벨 `키 프로파일 변경` 때문에 결과가 달라진 팔레트 검색 단언은 없었다(전체 `cargo test`에서 다른 실패 0).
- 그 밖의 기존 테스트 파일은 수정하지 않았다. `tests/readme.rs`는 코드 변경 없이 README 키 표의 새 행(`| 키 프로파일 변경 | — | — | — |`)을 요구해 README를 갱신했다.

## D4. 기타 구현 결정(계약 위반 아님)
- `AppState`에 공개 필드 `profile_override`, `config_path`, `keys_forced` 추가(`AppState::new` 시그니처 동결 유지, 기본값으로 초기화; `main`이 설정).
- `Keymap`에 공개 필드 `description` 추가(대화상자 설명용; `Keymap::from_toml` 등 동결 시그니처 불변).
- `Settings::apply(reload=true)`는 `profile_override`가 있으면 새로 읽은 사용자 `[keys]`를 그 프로파일 위에 적용한다.
