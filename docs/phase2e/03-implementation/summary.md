# Phase 2e 요약 — 서브셸 화면 오버레이

## 요구사항 상태
| 항목 | 상태 |
|---|---|
| 자체 VT 에뮬레이터 `src/vt/`(의존성·unsafe 없음) | 완료 |
| 서브셸 읽기 스레드 연동(릴레이 후 `feed`, 시작·크기 변경 때 `resize`) | 완료 |
| `ShellPeek` 액션·팔레트 `서브셸 화면 보기`·기본 키 `Ctrl+\`(2026-12-22 사용자 승인 추천안, `ctrl+4` 정규화) | 완료 |
| 오버레이 UI(읽기 전용, 100ms 갱신, 아무 키로 닫기, `Ctrl+]` 전환) | 완료 |
| README(사용법·제한) | 완료 |
| 단위/퍼징/통합 시험 | 완료 |
| 오버레이에서 셸 입력, 마우스, 스크롤백, 전체 VT 호환 | 비범위(제한) |

## 지원 시퀀스
- 제어: `\r \n \b \t`(BEL·SO·SI 무시), VT/FF는 `\n`과 같음, CAN/SUB 로 시퀀스 취소.
- 인쇄: UTF-8(상태 유지 디코더, 잘못된 바이트는 U+FFFD), 폭은 `src/text` 로 계산(2칸 문자는 뒤 칸 연속 표시, 줄 끝에 걸리면 줄바꿈), 자동 줄바꿈(DECAWM, 지연 줄바꿈).
- CSI: `A B C D E F G H f J K L M P @ X S T d e a ` r s u`, `?h/?l`(25 커서, 7 자동 줄바꿈, 47/1047/1049 대체 화면), SGR(0~9, 22~29, 30~37, 38;5;n, 38;2;r;g;b, 39, 40~47, 48…, 49, 90~97, 100~107).
- ESC: `7 8 D E M c = >`, 문자집합 지정(`( ) * + - . / # 공백 %`)은 한 바이트 소비(`(0` 은 ASCII 선 그리기 근사).
- OSC 0/1/2 제목(BEL/ST 종료, 4 KiB 상한), DCS/APC/PM/SOS 는 끝까지 무시.
- 한도: 행 ≤ 500, 열 ≤ 1000, 매개변수 16개·값 65535 상한.
## 미지원
마우스·키보드 모드, DECOM/DECSCNM 등 대부분의 DEC 모드, DA/DSR 응답, 스크롤백, 결합 문자 표시(폭 0 버림), G1~G3·SO/SI 문자집합, 영역 밖 줄 삽입·삭제(무시), 크기 변경 때 재배치(왼쪽 위 보존).

## 성능(릴리스, 이 환경)
- 에뮬레이터 처리량: 색·한글이 섞인 일반 출력 약 180 MB/s, ASCII 약 300 MB/s(목표 ≥ 50 MB/s). `cargo test --release --test vt throughput -- --nocapture`.
- 오버레이 갱신(스냅샷 + 상태 갱신 + 200x50 그리기) 최대 약 0.6 ms (`tests/peek.rs::overlay_refresh_event_time_is_small`).
- `large_dir.py`(릴리스): 목록 첫 표시 128.62 ms(기준 ≈129 ms), 로딩 중 입력 0.18 ms, PageUp 중앙값 0.20 ms·최대 0.98 ms.

## 최종 점검
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` 통과.
- `cargo test` 5회 반복: 매회 394개 통과·실패 0(이후 시험 1개 추가 → 395개, 1회 재확인).
- PTY: pty.py, `SEL_TEST_VIM=1` pty.py, pty_subshell, pty_archive, pty_archive_cp949, pty_archive_more, pty_sftp, pty_sftp_write, pty_sftp_auth, pty_remote_edit, pty_peek 모두 통과.
- 퍼징: 임의 바이트 100만 바이트 이상 + 크기 변경 섞기 무패닉(격자·커서·2칸 문자 불변식 검사), 임의 분할 입력 200회 결과 동일.
- 잔재: 시험이 만든 sel/셸/ssh/sshd/vim/less/htop 프로세스 0.

## 사용자 확인 절차
1. `sel --keytest` 로 `Ctrl+\\`(`ctrl+\\ (ctrl+4)`로 표시)가 도달하는지 확인. 도달하지 않으면 `~/.config/sel/config.toml` 의 `[keys]` 에 `"f12" = "shell_peek"` 같은 다른 키를 지정. 팔레트(`F9`/`Esc 9`)에서 `서브셸 화면 보기` 로도 열 수 있다.
2. `Ctrl+]` 로 서브셸에 들어가 `echo hi`, `ls --color`, `vim` 을 실행한 뒤 `Ctrl+]` 로 패널에 돌아와 오버레이를 열어 화면이 맞는지 본다.
3. 셸에서 `sleep 3; echo late` 실행 직후 패널로 나와 오버레이를 열어 둔 채 `late` 가 키 입력 없이 나타나는지 본다.
4. 아무 키로 닫히는지, 오버레이에서 `Ctrl+]` 가 서브셸로 전환하는지, 서브셸이 없을 때 안내가 나오는지 확인한다. 사용하는 셸(zsh·fish)과 터미널 크기 변경도 확인한다.
