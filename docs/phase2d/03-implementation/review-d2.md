# D2 검토 보고 (Claude)

- 대상: `a8cb7c9`(tar.bz2/xz/zst, 7z, rar — 시스템 도구 경유). 결론: **통과.**
- fmt/clippy 통과, `cargo test` 338개 5회 연속 통과, pty·pty_archive·pty_archive_cp949·pty_archive_more·pty_sftp·pty_subshell 통과. 새 의존성 0, `unsafe` 13블록 불변, 자식 프로세스 잔재 0.
- 기존 테스트 수정: `tests/archive.rs` 2곳(미지원 형식 목록에서 7z/rar/tar.bz2 제거, 안내 문구 대상을 `.xz`로) — 의도된 동작 변경 범위.
- 직접 확인: 악성 tar.xz(`../`, `a/../../`, 절대 경로, 밖을 가리키는 링크+그 아래 항목)를 `--evil.tar.xz`(대시로 시작하는 파일명)로 UI에서 열어 `안전하지 않은 항목 3개 숨김`·충돌 제외 안내 확인, 목적지·`/tmp`에 새 파일 없음.
- 제한: 실제 `.rar` 열기는 샘플 생성 도구가 없어 미검증(사용자 확인 항목, Q-D2-1). 솔리드 7z는 느릴 수 있음. 헤더 암호화 7z·다중 볼륨 미지원.
