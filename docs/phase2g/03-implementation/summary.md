# Phase 2g 요약 — 클라이언트 OS별 remote 키 세트와 키 도달 점검 모드

## 변경 내용
- 프로파일 `remote-win`, `remote-mac` 추가(`profiles/*.toml`, 각 바인딩에 근거 주석). 기존 `classic`/`mac`/`remote`는 이름·키 불변.
- 예약 키 추정 표를 코드 상수로 둠(`src/input/reserved.rs`: `WINDOWS`, `MAC` + 접두 규칙). `tests/remote_sets.rs`가 두 프로파일이 해당 표의 키를 쓰지 않음을 강제하고, 표가 실제로 키를 걸러냄(기존 `remote`는 Windows 표 위반)도 확인.
- 프로파일 변경 대화상자 5개 항목(`1~5`), `--keys`/`SEL_KEYS`/`[general] keys`/저장/`-h` 사용법에 새 이름 반영.
- 점검 모드 `sel --keytest --check <프로파일>`(`src/keycheck.rs`): 상태 기계 `Check`(도달/막힘/미확인, Esc 접두 800ms, 요약, 덮어쓰기 예시)와 TUI. 실제 동작은 실행하지 않는다.
- README: 프로파일 표 5열, 환경별 선택 가이드, 점검 모드 사용법, 추정의 한계.

## remote-win 키 표 (Ctrl+문자 미사용)
| 동작 | 키 | 근거 |
|---|---|---|
| 서브셸 | `Ctrl+]` | 사용자가 도달 확인 |
| 서브셸 화면 보기 | `Ctrl+\` | 사용자가 도달 확인 |
| 찾기 | `F2`, `/`(빈 명령줄), `Esc 2` | F2는 예약 표 밖. `/`는 Ctrl+F(브라우저·IDE)를 피함 |
| 보기 / 편집 | `F3` / `F4`, `Esc 3` / `Esc 4` | F3·F4는 예약 표 밖(Chrome F3 다음 찾기 가능성은 Q2) |
| 도움말 | `?`(빈 명령줄), `Esc 1` | F1(Chrome 도움말·IDE 팔레트) 회피 |
| 빠른 필터 | `=`(빈 명령줄) | Ctrl+D(북마크)·Ctrl+E 회피 |
| 숨김 파일 전환 | `.`(빈 명령줄) | Ctrl+B(사이드바) 회피 |
| 패널 교환 | `,`(빈 명령줄) | Ctrl+W(탭 닫기) 회피 |
| 명령 히스토리 | `;`(빈 명령줄) | Ctrl+H(방문 기록)·Ctrl+X 회피 |
| 연결 | `@`(빈 명령줄) | Ctrl+K(antigravity 대화 검색) 회피 |
| 전체 선택 / 해제 / 반전 | `+` / `-` / `*`(빈 명령줄) | classic 과 같은 구두점 |
| 선택 전환 | `Insert` | 고정 키 |
| 복사 / 이동 / 새폴더 / 삭제 / 팔레트 / 종료 | `Esc 5` / `Esc 6` / `Esc 7` / `Esc 8` / `Esc 9` / `Esc 0` | 파괴적 동작은 Esc+숫자만(Alt+숫자와 같은 바이트) |
| 이름 변경, 새로고침, 정렬, 연결 끊기, 압축 열기, 설정 다시 읽기, 키 프로파일 변경 | 팔레트(`Esc 9`) | 안전한 직접 키 없음 |
| 고정(모든 프로파일) | `Tab`, `Enter`, 방향/PageUp·Down/Home/End, `Ctrl+O`(출력 전환), `Ctrl+PgUp`(상위) | 변경 불가 |

힌트 바: `?도움말 2찾기 F3보기 F4편집 Esc5복사 Esc6이동 Esc7새폴더 Esc8삭제 Esc9팔레트 Esc0종료`.

## remote-mac 키 표
| 동작 | 키 | 근거 |
|---|---|---|
| 서브셸 / 화면 보기 | `Ctrl+]` / `Ctrl+\` | 도달 확인 |
| 도움말 | `?`(빈 명령줄), `Esc 1` | `mac`의 Ctrl+G(줄 이동) 제거 |
| 찾기 / 보기 / 편집 | `Ctrl+F` / `Ctrl+V` / `Ctrl+E`, `Esc 2~4` | Ctrl+E 도달 확인, 나머지는 예약 표 통과(미확인) |
| 복사 / 이동 / 새폴더 | `Ctrl+Y` / `Ctrl+X` / `Ctrl+N`, `Esc 5~7` | Ctrl+X·N 도달 확인 |
| 삭제 | `Esc 8` 만 | `mac`의 Ctrl+K(antigravity 대화 검색) 제거, 파괴적 동작 |
| 팔레트 | `Esc 9` 만 | `mac`의 Ctrl+P(빠른 열기) 제거 |
| 종료 | `Ctrl+Q`, `Esc 0` | 예약 표 통과 |
| 이름 변경 / 새로고침 | `Ctrl+R` / `Ctrl+L` | 예약 표 통과 |
| 빠른 필터 / 히스토리 | `Ctrl+D` / `Ctrl+T` | Ctrl+T 도달 확인 |
| 선택 전환 / 전체 선택 / 전체 해제 | `Ctrl+S` / `Ctrl+A` / `Ctrl+U` | 예약 표 통과 |
| 패널 교환 / 숨김 전환 | `Ctrl+W` / `Ctrl+B` | 예약 표 통과(Cmd+W가 아닌 Ctrl+W) |
| 연결 등 나머지 | 팔레트 | |

힌트 바: `?도움말 ^F찾기 ^V보기 ^E편집 ^Y복사 ^X이동 ^N새폴더 Esc8삭제 Esc9팔레트 ^Q종료`.

## 피한 예약 키(추정, `src/input/reserved.rs`)
- Windows: `Ctrl+A~Z` 전부, `Ctrl+Tab/PgUp/PgDn/숫자/\``, `Ctrl+F4`, `Ctrl+Shift+*`, `Alt+*`, `F1·F5·F6·F7·F9·F10·F11·F12`. (허용: `Ctrl+]`, `Ctrl+\`, `F2~F4`, 구두점, `Esc`+숫자.)
- macOS: `Ctrl+K`(대화 검색), `Ctrl+G`, `Ctrl+P`, `Ctrl+Space`, `Ctrl+Tab`, `` Ctrl+` ``, `Ctrl+-`, `Ctrl+방향키`, `Ctrl+F1~F8`, `Ctrl+Shift+*`, `Alt+*`, `F1~F12`(Fn 필요).
- `Win+*`, `Cmd+*`, `Alt+Tab` 같은 OS 키는 터미널로 오지 않으므로 키 문자열 표에는 없다.

## 점검 모드 사용 절차(사용자 확인 절차)
1. 사용 환경에서 `sel --keytest --check remote-win`(macOS는 `remote-mac`)을 실행.
2. 화면의 `이 키를 누르세요: ctrl+] (서브셸)` 안내대로 누른다. 도달하면 자동으로 다음 항목, 호스트가 가로채 반응이 없으면 `Enter`(또는 `Tab`)로 `막힘` 표시. `Esc 다음 N` 항목은 `Esc` 후 이어서 숫자.
3. 끝나면 `도달 N개 / 막힘 M개: …` 요약과 `[keys]` 덮어쓰기 예시가 화면과 표준 출력에 나온다. 막힌 키는 설정 파일에서 다른 키로 바꾸고, 불필요한 예시는 쓰지 않는다. 중간 종료는 `Ctrl+C` 두 번.
4. 막힘이 없으면 `[general] keys = "remote-win"`(또는 실행 중 `Esc 9` → `키 프로파일 변경` → `s`)로 저장.

## 최종 점검
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` 통과.
- `cargo test` 5회 반복: 매회 424개 통과·실패 0(새 `tests/remote_sets.rs` 16개 포함).
- PTY 통과: pty.py, `SEL_TEST_VIM=1` pty.py, pty_subshell, pty_peek, pty_profile, pty_archive, pty_archive_cp949, pty_archive_more, pty_sftp, pty_sftp_write, pty_sftp_auth, pty_remote_edit, 새 pty_keycheck.
- pty_keycheck 시나리오: remote-win(25개)·remote-mac(29)·remote(29) 전체 도달 시 `막힘 0개`; 일부를 Enter/Tab 으로 막힘 표시하면 요약과 예시에 그 키 표시; 엉뚱한 키는 진행하지 않음; `Ctrl+C` 두 번 중단 시 `미확인` 표시; 인자 오류 사용법 출력.
- 성능(릴리스 `large_dir.py`): 목록 첫 표시 135.57 ms(기준 ≈129 ms ±20% 이내), 로딩 중 입력 0.19 ms, PageUp 중앙값 0.21 ms.
- 홈 설정 불변: 시작 전·후 `~/.config/sel`은 비어 있는 디렉터리(mtime 2026-12-22 11:14:47.62 동일, 파일 0개). 모든 실행·시험은 임시 HOME/`--config` 사용.
- 잔재: 시작 전·후 `sel`/`ssh`/`sshd` 관련 프로세스 목록 동일(시스템 sshd 리스너만), 시험이 만든 프로세스 0.
