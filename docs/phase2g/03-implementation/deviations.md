# Phase 2g 설계와 달라진 점

## D1. 사전 승인된 기존 단언 수정(정확히 3곳)
| 파일:줄 | 이전 | 이후 | 이유 |
|---|---|---|---|
| tests/profile_switch.rs:104 | `assert_eq!(m.items.len(), 3);` | `assert_eq!(m.items.len(), 5);` | 프로파일 변경 대화상자 목록 3→5개 |
| tests/profile_switch.rs:132 | `assert_eq!(sel(&s), 2);` | `assert_eq!(sel(&s), 3);` | 위쪽 끝(0)에서 `Down`을 3번 누른 위치. 목록이 3개일 때는 끝(2)에서 멈췄고 5개이면 3 |
| tests/readme.rs:4 | `["classic", "mac", "remote"].map(...)` | `["classic", "mac", "remote", "remote-win", "remote-mac"].map(...)` | README 키 표가 5열이 되어 새 프로파일도 같은 방식으로 일치 검사(행 형식 자체는 그대로) |

- `Action::ALL` 길이(42)는 늘리지 않았다(새 액션 없음). 그 밖의 기존 테스트 파일은 수정하지 않았다.
- 대화상자의 `1~3` 안내를 단언한 기존 테스트는 없었다(`↑↓/1~3 선택` 문자열은 src/ui/dialog.rs 에만 있었고 `1~5`로 바꿨다).

## D2. 키 설정 경고 "종료/팔레트 키가 없습니다"는 프로파일이 원래 가졌던 동작에만
- 설계는 이 경고를 다루지 않는다. 그러나 `remote-win`은 종료·팔레트에 직접 키가 없고(`Esc 0`/`Esc 9`만) 기존 로직(`Keymap::with_user`)은 키가 없으면 무조건 경고하므로 `--check-config`와 매 실행마다 의미 없는 경고가 나왔다.
- 변경: 사용자 덮어쓰기를 적용하기 **전에** 프로파일이 그 동작을 가지고 있었던 경우에만 경고한다. classic/mac/remote/remote-mac은 원래 키가 있으므로 동작이 같다(기존 tests/config.rs 통과).

## D3. 힌트 바의 Esc 숫자 대체 표시
- `remote-win`/`remote-mac`에서 직접 키가 없는 슬롯은 `-` 대신 `Esc5복사`처럼 Esc+숫자를 표시한다(`name`이 `remote-`로 시작할 때만). 설계의 "힌트 바 슬롯이 해당 프로파일 키를 표시"를 만족하기 위함이며 classic/mac/remote 및 사용자가 키를 `none`으로 지운 경우(`-`)는 불변이다.

## D4. 점검 모드 세부(설계 §4 해석)
- 막힘 표시는 `Enter` 또는 `Tab`(설계 문구 그대로). 중간 종료는 `Ctrl+C` 두 번이며 확인하지 못한 항목은 요약에 `미확인 K개`로 표시한다(설계에 없는 보강).
- 종료 후 보고(요약 + `[keys]`/`[keys_when_cmdline_empty]` 덮어쓰기 예시)는 대체 화면 안에서 보이고, 동시에 대체 화면을 떠난 뒤 표준 출력에도 남겨 복사할 수 있게 했다(파일 저장 없음).
- 알 수 없는/없는 프로파일 이름, `--keytest` 없는 `--check`는 종료 코드 1과 `사용법` 오류 메시지(대화형 화면 진입 전).
- `Esc` 접두 항목은 앱과 같은 800ms 만료 규칙을 쓴다. 터미널이 `Esc`+숫자를 `Alt+숫자` 하나로 보고하는 경우도 도달로 인정한다(같은 바이트).
- 점검 대상은 프로파일 TOML이 선언한 바인딩이다(내장 고정 키 `ctrl+o`, `tab`, `ctrl+pageup` 등과 사용자 `[keys]` 덮어쓰기는 제외).

## D5. 구현 구조
- 새 공개 API(동결 시그니처 불변): `input::profile::{NAMES, source}`, `input::reserved`, `input::keymap::{Declared, function(pub), Keymap::declared}`, `keycheck`. `app::profile::NAMES`는 `input::profile::NAMES`를 가리킨다.
- `config`의 프로파일 이름 검사(`[general] keys`, `SEL_KEYS`/`--keys`, `save_keys_profile`)는 `profile::NAMES`를 단일 근거로 쓴다.
