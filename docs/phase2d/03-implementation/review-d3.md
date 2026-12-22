# D3 검토 보고 (Claude)

- 대상: `5df7318`(SSH 대화형 인증, SSH_ASKPASS 브리지, 선택 사용). 결론: **통과.**
- fmt/clippy 통과, `cargo test` 365개 5회 연속 통과, pty·pty_sftp_auth·pty_sftp·pty_sftp_write·pty_remote_edit·pty_archive_more·pty_subshell 통과. 새 의존성 0, `unsafe` 13블록 불변. 기존 테스트 파일 수정 0(새 파일 3개만). ssh/sshd/sel 프로세스와 `sel-askpass-*` 디렉터리 잔재 0.
- 코드 직접 점검: 비밀 응답을 다루는 `AskState`·`AskAnswer`는 `Debug`를 파생하지 않아 `{:?}`로 새지 않음. 응답 경로에 로그/파일 쓰기 없음(`eprintln!`은 고정 문구 1건), 사용 후 `wipe`로 0 덮어쓰기. 소켓 0600/디렉터리 0700, 토큰 1회용(`/dev/urandom` 16바이트).
- 서브에이전트 증명: 접속 성공 직후 `/proc/*/cmdline`·`environ`·`/tmp` 전체·하네스 디렉터리에서 패스프레이즈 바이트열 0건. 같은 검사가 일부러 심은 값은 찾는 대조군 포함.
- 제한: 실제 계정 암호(PAM)·키보드 대화형(OTP)·FIDO는 이 환경에서 검증 불가(사용자 확인, Q-D3-1). 응답 지우기는 최선의 노력(터미널·커널 버퍼 사본 불가). 접속 후 재인증 미지원.
