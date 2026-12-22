# B6 검토 보고 (Claude) — CP949 이름 복원

- 대상: `e6215c1`. 결론: **통과.**
- 직접 재현: fmt/clippy 통과, `cargo test` **264개**(5회 연속 통과), `pty.py`(일반/vim)·`pty_archive`·`pty_archive_cp949`·`pty_sftp`·`pty_sftp_write` 통과, 테스트 후 ssh/sshd 잔재 없음, 새 의존성·unsafe 0.
- **변환표 독립 검증**: `tools/gen_cp949.py` 재생성 결과가 커밋된 `src/archive/cp949.rs`와 동일하고, 표의 23,940개 값을 Python `cp949` 코덱과 전수 비교해 **불일치 0건**.
- 기존 테스트 파일 수정 없음(새 파일 2개). 설계와 달라진 점 #30~#32(설정 필드를 `Config`에 둠, zip의 UTF-8 플래그 미노출로 플래그 인자 false, 기존 진입점은 Utf8 고정 + `*_with_encoding`)는 기존 테스트 보호를 위한 합리적 선택이라 수용.

## 검토자가 처리한 사항
1. **간헐 실패 원인 후보 확정 및 완화**: `closing_connections_leaves_no_ssh_processes`가 전체 테스트 중 2회 실패했다. 연결 레지스트리 키에는 테스트별 고유 `ssh_config` 경로가 들어 충돌이 아니었고, 부하(CPU 4코어 점유) 속 14회 반복으로는 재현되지 않았다. `tests/common/sshd.rs`의 `free_port()`가 포트를 열었다 닫은 뒤 sshd가 바인드하는 구조라 병렬 테스트가 같은 포트를 받아 서로의 sshd를 자기 것으로 오인할 수 있었다. 같은 프로세스에서 이미 배정한 포트를 다시 주지 않게 수정(deviations #33). 수정 후 전체 5회 연속 통과. **근본 원인을 확정한 것은 아니므로** 관찰 항목으로 유지한다.
2. `.gitignore`에 `__pycache__/`, `*.pyc` 추가.
